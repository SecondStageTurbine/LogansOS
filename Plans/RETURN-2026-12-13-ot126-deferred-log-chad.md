<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 911 — Chad — OT-126 deferred HD Audio logging

**Overall: FAIL.** Reviewed exactly `00f57e2a6..3dcfc3b15` on
`claude/ot126-capture-start-lock-2`; the fetched branch tip was
`3dcfc3b15c62be8b284e8b3fd485fc6ac83b31ef`. All source line numbers below refer
to that head. RETURN branch starts from `origin/main`; only this file is changed.

Results: **1 FAIL; 2 FAIL; 3 FAIL; 4 PASS; 5 PASS; 6 FAIL; 7 PASS; 8 PASS
with the runner limitation below; 9 FAIL; 10 FAIL; 11 PASS.**

## Checks

1. **FAIL — ordinary enqueue is fixed-size and allocation-free, but printing is
   still possible under both locks.** Every existing driver print in `hda.rs`,
   `hda/capture.rs`, and `indicator.rs` now uses `hda_log!`. The active path
   formats on the stack before acquiring the queue lock
   (`kernel/src/drivers/audio/deferred_log.rs:191`), with a 160-byte UTF-8-safe
   buffer (`:52`, `:79`) and 64 static slots (`:105`, `:148`); push/pop only copy
   bytes. Ordinary flush releases its temporary guard before output (`:216`,
   `:220`). The pre-thread direct path is preserved at `:192`.

   **Counterexample A:** enqueue a line, then panic with the queue free.
   `panic_flush` acquires `q` at `:266`, prints at `:272`, and releases `q` only
   at `:278`. Thus the queue lock encloses the whole serial/screen/sink write.
   The host harness reproduced output while the queue guard was live.

   **Counterexample B:** CPU A holds `CTRL` in controller stop, publishes
   `Stopped` at `kernel/src/drivers/audio/hda.rs:1474`, but has not logged the
   final line at `:1475`. CPU B's log thread observes that state at `:1358`,
   calls `deferred_log::stop`, and clears `LOGGER` at
   `kernel/src/drivers/audio/deferred_log.rs:180`. A's final `hda_log!` now
   follows `:192`–`:194`, printing synchronously, screen included, while A still
   holds `CTRL` from `hda.rs:1452`. Quarantine similarly publishes its terminal
   state before snapshot/final logging (`hda.rs:765`). This is a shutdown race
   after the logger has run, beyond the intended pre-thread exception.

2. **FAIL — the normal queue operations are leaves; panic flush is not.**
   Levels 29 and 30 are assigned at `kernel/src/sync/mod.rs:74` and `:80`.
   The inversion cell queues in the permitted order and then tries 30 -> 29
   (`kernel/src/test_harness.rs:32601`); its verdict requires the exact
   lockdep inversion message (`:32637`). The existing checker enforces strictly
   increasing levels (`kernel/src/sync/switch_mutex.rs:79`).

   **Concrete prohibited path:** free queue + queued line ->
   `deferred_log::panic_flush` (`kernel/src/drivers/audio/deferred_log.rs:266`)
   -> `serial_println!` with `q` held (`:272`) -> panic serial printing
   (`kernel/src/drivers/console/serial.rs:178`, `:92`). That path attempts the
   progress-console lock (`kernel/src/drivers/fb/progress.rs:212`), serial lock
   (`serial.rs:98`), and sink locks
   (`kernel/src/log/block_sink.rs:589`, `:596`). Try-locks still violate the
   stated leaf/no-print discipline. Without the progress-console feature the
   serial path uses a blocking lock (`serial.rs:190`). The driver-inversion
   cell does not exercise this print nesting. Copy a line out and release the
   queue before each panic print, preserving the nonblocking queue acquisition.

3. **FAIL — terminal draining has an enqueue/shutdown race and a panic sink
   ordering gap.** Stream STOP does release the driver lock before explicit
   flush (`kernel/src/drivers/audio/hda.rs:2372`, `:2383`). The log thread has a
   terminal last pass (`:1353`). Panic uses `try_lock` and explicitly reports a
   held queue rather than waiting
   (`kernel/src/drivers/audio/deferred_log.rs:265`); test exit also only tries
   that lock (`:243`, `kernel/src/test_harness.rs:46391`). These nonblocking
   claims concern the queue, not every output/sink operation.

   **Lost-line sequence:** CPU A publishes quarantine while holding `CTRL`
   (`hda.rs:765`), enters its diagnostic's `push`, reads `LOGGER=true`
   (`deferred_log.rs:192`), and is delayed during formatting before `:199`.
   CPU B sees quarantine, stores `LOGGER=false`, drains an empty queue and
   exits (`hda.rs:1358`, `deferred_log.rs:179`). A resumes and enqueues its
   diagnostic. There is no logger left to drain it, and no subsequent STOP,
   panic, or test exit is required in production. The line remains queued
   indefinitely with no overflow/drop increment. The host harness reproduced
   this exact push/stop ordering against the source, using a paused formatter.
   Terminal publication and logger shutdown need a producer handoff that
   covers both the flag decision and final enqueue. Simply reversing the flag
   store and flush leaves an equivalent race. Item 1's direct-print race is the
   other outcome of the same unsynchronized shutdown.

   **Durable panic evidence:** with a sink and `fb-progress-console`, the panic
   handler flushes the sink at `kernel/src/panic.rs:54` **before** draining audio
   at `:58`. The audio prints then only stage bytes through
   `kernel/src/drivers/console/serial.rs:115` and
   `kernel/src/log/block_sink.rs:581`; the production handler ultimately halts
   (`panic.rs:86`) without another sink flush. Newly drained failure detail
   can therefore be absent from the persisted log even with uncontended locks.
   Move the bounded sink flush after audio's panic output.

   **Panic cell:** `kernel/src/test_harness.rs:32613` arms an expected panic
   and queues the marker after setting HOLD; the verdict at `:32643` checks
   both the panic message and `PANIC_MARKER`, which is set only after the panic
   output call (`deferred_log.rs:274`). A PASS is sound evidence that this
   marker traversed the panic print path. It proves neither queue-leaf
   discipline nor persistence. HOLD is checked only on flush entry (`:210`):
   an already-entered ordinary flush can still consume the marker, producing
   a false failure. A handshake would make its isolation claim reliable.

4. **PASS — bounded overflow is counted and exposed.** A full ring returns
   false without overwriting retained lines
   (`kernel/src/drivers/audio/deferred_log.rs:122`); both atomic counters
   increment at `:200`. Flush exchanges the per-flush counter to zero and
   prints it alongside the boot total (`:222`); the total is never reset
   (`:185`). Selector 8 returns it at `kernel/src/drivers/audio/hda.rs:2473`,
   and neo-init includes it at `userland/neo-init/src/main.rs:12355`.
   The host harness queued 66 lines, observed 64 retained plus one two-drop
   summary, then an empty second flush and a boot total still equal to two.
   The shutdown loss in item 3 is not an overflow and is consequently not
   reflected in this counter.

5. **PASS — one logger, appropriate normal scheduling and output destination.**
   The single-controller service start uses a one-shot `STARTED` guard and
   spawns one `hda-log` (`kernel/src/drivers/audio/hda.rs:1334`). Both service
   and logger sleep for `SERVICE_TICKS` and exit for `Quarantined | Stopped`
   (`:1353`, `:1393`, `:1439`); nap is timed sleep, not a yield-spin (`:1283`).
   Normal printing is off the service thread, without `CTRL` or a queue guard;
   only the short queue copy competes with service. The logger's output uses
   `print_except_progress` when the screen mirror exists
   (`kernel/src/drivers/audio/deferred_log.rs:322`;
   `kernel/src/drivers/console/serial.rs:213`), otherwise `_print` has no screen
   mirror to invoke. `audio-hda` implies `dma-isolation`
   (`kernel/Cargo.toml:439`). The initial on-screen destination announcement
   at `deferred_log.rs:170` is the documented exception. No new spawn loop or
   normal driver-lock starvation path was found. This lifecycle check does
   not clear the shutdown evidence races in items 1 and 3, or promise a hard
   deadline against arbitrarily slow serial hardware.

6. **FAIL — selector ABI is additive and packing is tested, but the reason
   table misses nonliteral quarantine arguments.** Selectors 5–8 are added
   at `kernel/src/drivers/audio/abi_logic.rs:241`; 0–4 and their behavior are
   preserved (`:534`, `:875`). Stream dispatch refuses unknown selectors;
   controller selectors validate a live stream first
   (`kernel/src/drivers/audio/hda.rs:2462`). The literal `0x0705` test is
   independent of the encoder (`tools/audio-hda-logic-tests/src/abi_tests.rs:418`).

   **Concrete failure:** a runtime verb times out after recovery has already
   been used. `Controller::verb` calls
   `quarantine(Stage::Verb(first).label())` at
   `kernel/src/drivers/audio/hda.rs:625`; `Timeout` maps to `verb-timeout`
   (`kernel/src/drivers/audio/hda_logic.rs:220`). The table at
   `abi_logic.rs:260` has no such entry, so `:281` returns 255. Selector 7
   yields `0xff05` and the verdict displays `quarantine=unknown(255)`.
   Further missed call sites are `hda.rs:638`, `:659`, `:666`, `:1182`, covering
   transport/resynchronization and ring-restart failures. The purported
   exhaustive host test only scans `quarantine("` literals
   (`tools/audio-hda-logic-tests/src/abi_tests.rs:447`), so it passes while
   excluding all these sites. A direct host check confirmed 255 for
   `verb-timeout`, `verb-rirb-overrun`, `verb-recovery-unfenced`,
   `corb-reset-timeout`, and `ring-start-timeout`.

   **Additional incoherent snapshot:** after validation releases `CTRL`,
   selector 7 separately loads state then reason (`hda.rs:2466`, `:2469`).
   Query reads Running; service stores reason 7 then Quarantined (`:764`);
   query reads reason 7 and returns `0x0704`: running with a quarantine reason.
   Sample both under the driver lock, or provide a coherent published word.

7. **PASS — verdict evidence comes from selectors for each live stream.**
   `userland/neo-init/src/main.rs:12342` queries laps lost, restarts, overruns,
   and underruns per direction; `:12355` decodes the controller word and reads
   the drop selector. Playback reads after STOP and before close (`:12432`);
   capture does so for capture and optional concurrent playback (`:12668`).
   `leg_line` writes each executed leg's verdict through `say` (`:12380`),
   without parsing a driver log. Open failure explicitly says `no stream`
   (`:12427`, `:12648`), because no valid query handle exists. The missing
   reason values/coherency are driver defects in item 6, not evidence derived
   from logs or a missing direction on the live-stream verdict line.

8. **PASS, with a limit on the runner claim — the control retains both
   correctness and a relative timing gate.** Capture churn can fire while
   playback is open (`kernel/src/drivers/audio/hda/capture.rs:489`), unlike
   the quiet-leg injection. The cell requires four capture restarts/four
   overruns, balanced evidence and cleanup, zero playback lost laps, zero
   playback restarts, and START hold below half a locally calibrated tick
   (`kernel/src/test_harness.rs:5272`). The START timer covers the locked
   closure (`kernel/src/drivers/audio/hda/capture.rs:794`); indicator show is
   separately timed outside that lock (`:760`). Calibration measures TSC
   elapsed across four tick advances (`test_harness.rs:32361`).

   This is preferable to a fixed cycle limit for a uniformly slower runner.
   The seat's reported 2.80 M against 10.44 M is about a 3.7x margin
   (`Plans/PR-BODY-2026-12-13-ot126-capture-start-lock.md:65`); I did not
   independently run that measurement. It is not a guarantee against an
   arbitrary scheduling pause inside one START: a stall exceeding that margin
   can still fail the strict gate while a later calibration is normal. No
   weakening is needed on the source evidence reviewed; a claim of universal
   immunity to runner load would exceed it. The diagnostic and comparison
   also calibrate separately (`test_harness.rs:5264`, `:5272`).

9. **FAIL — real hardware diagnostic information is lost beyond the stated
   verdict-preserving tradeoff.** Successful jack/route/indicator detail
   leaving the screen is explicit and accepted in the notes
   (`Plans/PR-BODY-2026-12-13-ot126-capture-start-lock.md:87`). However the claim
   at `:96` that failed readback still gives FAIL/quarantine is false for an
   answered but wrong value.

   **Concrete hardware sequence:** the speaker pin ignores its control write
   and answers GET_PIN_CONTROL with 0 while playback expects output enabled.
   `kernel/src/drivers/audio/codec_logic.rs:883` invokes the mismatch callback
   but returns `Ok(1)` at `:891`. `Controller::hw_start` merely adds that count
   (`kernel/src/drivers/audio/hda.rs:1977`) and writes RUN (`:1990`). The ring
   can consume every frame, STOP/close can succeed, and neo-init prints
   `verdict=ok controller=running quarantine=none(0)` despite silence.
   `report_mismatch` now queues the only node/got/want/mask line (`hda.rs:1550`),
   and the verdict selectors do not expose READBACK_MISMATCHES. On a machine
   without serial/sink, that warning disappears. This is already reproduced
   by the passing host test
   `a_readback_without_an_answer_fails_the_start_and_a_wrong_value_only_counts`
   (`tools/audio-hda-logic-tests/src/codec_tests.rs:793`, `:823`). The new log
   destination turns an existing nonfatal warning into invisible evidence.
   A transport failure during readback is fatal, but that is a different case;
   its exact quarantine reason can also be lost through item 6.

   Detailed readback fields, runtime jack sense and switch outcomes are useful
   for hardware diagnosis and are not reconstructed from laps/restarts alone.
   Even serial/sink snapshots are now truncated to 160 bytes
   (`deferred_log.rs:84`; the long register snapshot is at `hda.rs:798`), losing
   trailing register/transport/IRQ fields. That truncation is documented, but
   must be included in the diagnostic cost rather than implying all detail
   survives outside the screen.

10. **FAIL — the required bank/table/runbooks are present, but their guard and
    diagnostic claims need correction.** CP-118 is present, dated and grounded
    in this incident, with the failed approaches, discriminators, source
    principle, and a method for locating other drivers
    (`docs/concurrency-pitfalls.md:4993`, `:5000`, `:5021`, `:5027`, `:5038`).
    The notes include the required CP-3/37/71/116/118 and lock-order table
    (`Plans/PR-BODY-2026-12-13-ot126-capture-start-lock.md:77`). Both runbooks
    explain the destination change and per-leg evidence
    (`docs/runbook-baremetal-lenovo-80e3.md:240`,
    `docs/runbook-baremetal-zenbook-s14.md:73`).

    **Counterexamples:** item 9's ignored pin-control write contradicts the
    Lenovo table's `FAIL`/quarantined promise at `:269`; its instruction
    `Silent with no readback line` -> every setting took (`:272`) now directs
    an operator away from the failing route simply because the log is hidden.
    Item 6's runtime verb timeout contradicts the table's promise of a named
    quarantine reason (`:249`). Items 1–2 contradict the notes' claim that
    nothing is taken or printed under the queue lock (pitfall table at `:85`).
    These are inaccurate claims in existing required sections, not missing
    prior-art work.

11. **PASS — existing checks were not weakened by the selector-range move.**
    `queries_and_actions_reject_unknown_values` now rejects 9, the first
    unknown selector, retains rejection of `u64::MAX` and invalid actions,
    and additionally rejects controller selector 7 at queue level
    (`tools/audio-hda-logic-tests/src/abi_tests.rs:333`). The other existing
    source test was adapted to `play_inner`/`play_once` and now asserts STOP
    before evidence before close, propagation of cleanup failure on a passing
    repeat, and no inner close (`tools/audio-hda-logic-tests/src/tests.rs:1569`).
    No old lap/ledger/cleanup acceptance predicate was relaxed; churn is a new
    cell. The unexercised cases above are coverage gaps, not weakened existing
    assertions.

## Validation and limits

- Ran `git fetch origin`, read the standing dispatch and RELAY 911, the full
  notes, and the complete named diff; traced queue, panic, service, query,
  verdict, console and sink paths. `git diff --check 00f57e2a6..3dcfc3b15` passed.
- RAG health connection failed; used direct file reads.
- Ran `cargo test -p audio-hda-logic-tests`: **130 passed, 0 failed**; doc tests
  passed with zero cases. This includes the reason-table test whose literal-only
  scope misses the failures above.
- Ran temporary host harnesses using the actual deferred-log and ABI source.
  The deferred harness substituted host mutex/output adapters, instrumented
  queue-guard lifetime, and controlled formatter progress. It confirmed panic
  printing with the queue held and enqueue after the final shutdown drain;
  checked capacity/drop reset/boot total and UTF-8 truncation. The ABI harness
  confirmed the five missing reason examples return 255/`0xff05`. These are
  host control-flow reproductions, not kernel/SMP/QEMU results.
- Did not run a kernel/userland build, QEMU cells, real hardware, or a close
  gate. The 29-cell result, before/after run counts and 3.7x timing margin are
  the seat's reports, not independently reproduced here.

Cleanup: removed `.relay911-review/` (temporary harness sources and binaries), ran `cargo clean` in the worker folder, and pruned worktree metadata; no throwaway checkout/worktree or build output outside the worker folder was created.

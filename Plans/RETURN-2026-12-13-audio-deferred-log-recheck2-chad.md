<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 948 — audio deferred-log re-check, third round

**Overall: OPEN, documentation only.** Items **2, 3 and 9 CLOSED** within
the expressly narrowed panic guarantee. Item **10 OPEN**: the new PR notes
incorrectly say capture read-back mismatches were never counted before.
Successful capture batches already counted them at the baseline; this change
also counts observed mismatches in batches that subsequently fail.

Independent GPT-6-Astra source review of exactly `6fe86578f..50d5c3a90`:
`672373e58` adds the queue-held panic and overflow checks; `50d5c3a90` adds
the fixes. Fetched `origin/claude/ot126-capture-start-lock-2` equals
`50d5c3a90d2f5380a31678da5685b5e1d34358f1`, the reviewed worktree HEAD.
Read the standing dispatch, relay 948's queue line and relay 925's RETURN.
References below are at that head unless explicitly marked **baseline
`6fe86578f`**. The RETURN branch starts from fetched `origin/main`; this
RETURN is the only tracked change.

2. **CLOSED — the narrowed guarantee and the two cells are supported by
   source. “Every audio bring-up image” is accurate; “every audio image”
   without that qualification is not.**

   Audited all `audio-*` and `neo-test-audio-hda-*` feature lists, their
   transitive dependencies including defaults, and the scenario builder.
   `kernel/Cargo.toml:466` makes `audio-bringup` include
   `fb-progress-console`; `:472` makes `audio-bringup-capture` include
   `audio-bringup`. All ten bring-up scenarios inherit one of these:
   `audio_hda_bringup`, `audio_hda_bringup_laps1`,
   `audio_hda_bringup_capture`, and its `lose`, `phantom`, `lap`, `churn`,
   `overbound`, `canary` and `order` variants (`:1121`, `:1124`, `:1127`,
   `:1128`, `:1129`, `:1133`, `:1135`, `:1136`, `:1137`, `:1138`).
   Their scenario entries select those features
   (`tools/xtask/src/main.rs:7030`, `:7071`, `:7080`, `:7090`, `:7132`).
   Both documented hardware images select the corresponding bring-up
   feature (`docs/runbook-baremetal-lenovo-80e3.md:218`, `:283`). Thus none
   of the two bring-up features or ten bring-up test variants lacks it.

   The rest of the audit is explicitly outside that claim. The generic
   codec-identity, log-order, log-panic, no-IOMMU, no-VT-d, AMD-IOMMU,
   admission-failure, DMA-fault and its control, storm, playback, recovery,
   playback-arena, revoke, capture, capture-empty, capture-privacy,
   capture-stopfail and capture-scrub-revoke/kill features do **not** imply
   the progress console (`kernel/Cargo.toml:1058`, `:1064`, `:1070`,
   `:1080`, `:1087`, `:1097`, `:1104`, `:1110`, `:1118`, `:1143`,
   `:1154`, `:1159`). Capture-console does (`:1164`); audio-off builds no
   audio driver (`:1100`). Bare-metal test bundles additionally insert
   `fb-progress-console` (`tools/xtask/src/main.rs:10301`); ordinary QEMU
   test builds start with their scenario feature (`:10290`). Generic
   `audio-hda` and the playback/capture roots also lack that implication
   (`kernel/Cargo.toml:439`, `:450`, `:456`, `:460`).

   The documented boundary is real: without that feature, an interrupted
   logger holding `SERIAL` at
   `kernel/src/drivers/console/serial.rs:191` reaches the handler's first
   blocking print (`kernel/src/panic.rs:46`) before audio's flush (`:55`).
   With it, takeover and `enter_panic` run first (`:36`, `:42`); serial
   output tries the lock and falls back to raw UART (`serial.rs:92`, `:98`,
   `:106`). The deliberately broken serial-lock test control is not in any
   bring-up feature closure (`:121`). The PR's narrowed statement
   (`Plans/PR-BODY-2026-12-13-ot126-capture-start-lock.md:7`) accurately
   leaves the non-console kernel-wide behavior unfixed. This is a claim
   about avoiding lock re-entry, not a bound against failed UART hardware.

   **Queue-held panic cell:** `kernel/src/test_harness.rs:32611` calls the
   driver-lock seam while `with_queue_locked` retains the queue guard
   (`kernel/src/drivers/audio/deferred_log.rs:445`). The resulting lockdep
   panic cannot unwind it before the panic handler. `panic_flush` tries
   once, prints the held-lock diagnostic and records that branch, without
   popping any queued line (`:356`, `:359`). A failed mutex CAS returns
   before lockdep (`kernel/src/sync/switch_mutex.rs:208`, `:225`). The
   verdict requires both the exact inversion and the held-lock flag
   (`test_harness.rs:32658`). A blocking queue acquire cannot reach PASS.
   This cell does not hold the serial lock at the panic trigger, so its
   success would not prove the excluded serial-lock configuration safe.

   **Full-queue cell:** `debug_hold` publishes HOLD and waits for counted
   ordinary flushers; both ordinary entry points participate
   (`deferred_log.rs:259`, `:275`, `:394`). The cell queues its marker plus
   `CAP + 5` fillers, checks six additional boot-total drops, then panics
   (`test_harness.rs:32621`, `:32627`, `:32630`). The ring retains its first
   64 entries and rejects further pushes (`deferred_log.rs:135`); each
   rejection increments pending and total counts (`:246`). Panic output
   drops each acquired guard before printing (`:362`, `:363`, `:367`),
   prints the pending count (`:373`, `:377`), and the verdict requires
   both the printed marker and exactly six (`test_harness.rs:32666`).
   Although the count flag is stored before its print, the verdict runs
   only after `panic_flush` returns (`panic.rs:55`, `:63`); it cannot pass
   before that print finishes. These checks support the claimed overflow
   count, not a separate runtime assertion of every filler's ordering.

   Test-isolation note: the cell does not explicitly empty the queue before
   HOLD. Residual queued lines or an unrelated producer could make the
   exact-six check fail; it does not silently accept a different count.
   The normal fixture has no playback/capture client and the boot probe
   prints before queueing starts. No observed failing run is claimed here.

3. **CLOSED — the storm witness now requires the logger's print after the
   service's exit acknowledgement; the hold is bounded and test-only.**

   The service drops `CTRL` at `kernel/src/drivers/audio/hda.rs:1460`,
   publishes `SERVICE_EXITED` at `:1474`, then calls `sched::exit` at
   `:1475`. This is an acknowledgement after the last driver-lock use,
   not proof that scheduler teardown has completed. That is the revised
   contract in the queue and PR notes.

   The cell arms its gate before starting the storm
   (`kernel/src/test_harness.rs:33051`). Only the log thread calls
   `flush_logger` (`hda.rs:1392`), and only that flush recognizes the
   quarantine line for witness purposes (`deferred_log.rs:295`). It pops
   into a local buffer, releases the queue guard at the statement end
   (`:290`), waits for the exit acknowledgement (`:299`), prints (`:300`),
   then stores the witness (`:305`). A STOP's ordinary `flush` passes
   `false` (`:265`) and cannot set it. The cell requires the exit
   acknowledgement and witness value 2 (`test_harness.rs:33096`, `:33099`;
   `deferred_log.rs:408`). Relay 925's old interleaving, paused after pop
   but before output and exit acknowledgement, can no longer pass.

   No queue, driver or output lock is held across the gate wait. It makes
   at most 1,000 one-tick sleeps (`deferred_log.rs:192`); timeout still
   prints the line but stores value 1, which fails the witness. The
   service does not wait for that print, so this introduces no circular
   dependency. The bound assumes timer and scheduler progress, as does
   `sleep_ticks` (`kernel/src/sched/tick_sleep.rs:58`). All gate state,
   waiting, witness updates and service acknowledgement are under
   `neo-test` (`deferred_log.rs:182`, `:186`, `:191`, `:298`, `:303`;
   `hda.rs:1473`). It can delay this test logger and lines behind its
   quarantine line, but cannot delay a production build's logging.

9. **CLOSED — one reporting function counts each observed diagnostic
   mismatch, including one followed by a later transport failure.**

   `kernel/src/drivers/audio/hda.rs:1592` is the sole
   `READBACK_MISMATCHES.fetch_add`, adding one before storing the last
   mismatch. The discovery/readbacks path (`:1821`), route switch
   (`:1914`) and playback START (`:2020`) all use it. The former
   successful-batch increments are gone (`:1822`, `:1926`, `:2028`), so
   successful batches cannot double-count. Capture discovery uses the
   same readbacks helper (`kernel/src/drivers/audio/hda/capture.rs:267`).
   `codec_logic::run_checks` invokes the callback immediately for the
   mismatched answer, before attempting the next read
   (`kernel/src/drivers/audio/codec_logic.rs:885`, `:888`).

   The named host test
   `a_mismatch_before_a_failed_read_is_still_reported`
   (`tools/audio-hda-logic-tests/src/codec_tests.rs:832`) exercises the
   actual codec transition with a mock transport: pin-control/node 0x17
   answers 0 instead of 0x40; a later read fails; the batch returns
   `RouteFail::Transport` while the callback has counted exactly one and
   retained that exact tuple (`:867`). It also pins exactly one driver
   increment and its placement inside `report_mismatch` (`:876`, `:879`).
   This test passed in the 133-test run. It combines executable codec
   coverage with a driver source check; it does not execute kernel atomics
   on SMP. The existing route-transition source test merely follows the
   changed `Ok(_)` spelling; its commit/failure-order checks remain
   (`tools/audio-hda-logic-tests/src/tests.rs:1508`).

10. **OPEN — one false capture-history claim remains in the PR notes;
    the required pitfall entry and the other requested corrections exist.**

    **Concrete counterexample to the documentation:** at baseline
    `6fe86578f`, let capture discovery receive a mismatched pin-control
    response, followed by a successful converter-stream response matching
    its expected tag. The two checks are at baseline
    `kernel/src/drivers/audio/hda/capture.rs:251`, and `:267` calls
    `ctrl.readbacks`. Baseline `kernel/src/drivers/audio/hda.rs:1798`
    receives `Ok(1)`, and `:1799` increments the boot-total counter by one.
    Thus successful capture batches already counted mismatches. The new
    statement “mismatches, which were never counted before” at
    `Plans/PR-BODY-2026-12-13-ot126-capture-start-lock.md:23` is false.
    Correct it to say that capture mismatches are now counted even when
    a later read in the batch fails. This is a documentation correction;
    the current capture code uses the fixed central counter as item 9
    describes. No driver defect is inferred from that inaccurate history.

    The previous documentation issues are otherwise addressed: the PR
    names the narrowed panic scope (`:7`), acknowledgement/print ordering
    (`:14`), 320-byte buffer (`:76`), unconditional mismatch-count example
    (`:105`) and never-exiting logger in CP-71 (`:141`). CP-123 retains
    its dated incident, failed approaches, guards, discriminators and
    source/principle attribution (`docs/concurrency-pitfalls.md:5036`,
    `:5043`, `:5050`, `:5074`, `:5093`); its panic restriction (`:5066`)
    and revised witness (`:5080`) agree with the code. The required
    prior-art/pitfall material is present. Its reported timing and QEMU
    counts are the author's evidence, not independently reproduced here.

    The Lenovo runbook's feature selection, destination, per-leg example,
    named reason, mismatch warning and last-mismatch example agree with
    the code (`docs/runbook-baremetal-lenovo-80e3.md:218`, `:240`, `:248`,
    `:254`, `:275`, `:283`). The original observed-mismatch-then-error
    sequence no longer hides that mismatch behind a zero count. The
    runbook's zero-count diagnostic at `:278` concerns the completed
    acceptance run and checked codec settings; zero alone is not proof
    of a successful stream or an unattempted read. This round does not
    change the runbook file. The remaining requested inconsistency is
    the PR's capture-history sentence above.

Validation performed at the reviewed head: inspected workspace Cargo
configuration, then ran `cargo test -p audio-hda-logic-tests`, with Cargo
output directed only to `.relay948-review/target`: **133 passed, 0 failed;
zero doc tests**. Cargo warned about unmatched `alloc`, `compiler_builtins`
and `core` profile package specifications; the command exited successfully.
Also computed transitive feature closure from `kernel/Cargo.toml` with
Python's TOML parser, inspected all seven changed files and relevant callers,
compared the baseline capture path, and ran
`git diff --check 6fe86578f..50d5c3a90` successfully.

RAG health was unavailable (connection refused); used direct file reads.

Did not run QEMU, hardware, a kernel/userland image build, or a close gate.
The queue-held, full-queue and storm cells were source-reviewed, not executed
in this review. No additional reproduction artifacts or source edits were
created.

Cleanup: ran `cargo clean` in `.relay948-review/`, removed that clean temporary worktree and pruned its metadata after publication; no build output was created outside that worktree, and pre-existing files were left untouched.

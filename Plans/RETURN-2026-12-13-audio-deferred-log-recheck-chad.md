<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 925 — Chad — audio deferred-log re-check

**Overall: OPEN.** Item 1 and item 6 close. Counterexamples A and B close,
shutdown no longer loses a delayed enqueue, and panic/sink ordering is fixed.
Remaining issues: the panic guarantee excludes a supported feature combination;
the storm witness does not prove output after service exit; read-back counting
can omit a mismatch before a later transport error; and PR notes retain stale claims.

Reviewed exactly `3dcfc3b15..6fe86578f` on
`claude/ot126-capture-start-lock-2`, including fixes
`b34ee76aeabfa33232e5bb98cbd155aaecde2293` and pitfall update
`6fe86578fb3303d2b63eaea01ee4a5add0722d41`. The fetched branch tip equals
that final commit. Read `1f4c70443` as the merge of #231's head, not another
fix round. All source references below are at `6fe86578f`. RETURN branch
starts at fetched `origin/main`; only this RETURN is changed.

1. **CLOSED — ordinary post-probe logging cannot revert to direct printing.**
   `kernel/src/drivers/audio/hda.rs:1355` makes service start one-shot;
   `:1360` enables queueing before spawning service, logger or indicator
   threads. `kernel/src/drivers/audio/deferred_log.rs:199` is the only store
   to `LOGGER`, and stores true; no stop function or clearing store remains.
   `hda.rs:1376` loops forever without testing terminal controller state.
   Thus counterexample B's stop/clear/direct-print path is gone.

   Checked all audio print sites and startup order, including
   `kernel/src/main.rs:960`. The boot probe constructs and uses a local
   controller, logs before publishing it, and only takes `CTRL` for the final
   assignment (`hda.rs:1201`, `:1226`, `:1245`, `:1247`). Its failure logs
   likewise hold no driver guard (`:974`). The pre-service direct path
   (`deferred_log.rs:210`) and the destination announcement (`:196`) execute
   without that guard. This closure concerns ordinary logging; panic output
   is separately assessed below.

2. **OPEN — A is fixed; the broader panic-inside-logger guarantee still has
   a feature gap (P1, existing console behavior).**
   `kernel/src/drivers/audio/deferred_log.rs:302` only tries the queue,
   copies at `:306`, drops the guard at `:307`, and prints at `:311`.
   Normal flush also drops its temporary guard before output (`:244`, `:252`).
   A panic with the queue already held returns the explicit held-lock message
   (`:303`); `SwitchMutex::try_lock` does not enter lockdep after a failed
   CAS (`kernel/src/sync/switch_mutex.rs:208`). No new queue acquisition or
   recursive audio logging is hidden in the output call. A host adapter
   checked guard lifetime and the already-held-queue path.

   With `fb-progress-console`, the handler's takeover/second-panic guard
   (`kernel/src/panic.rs:36`) and `enter_panic` (`:42`) route output through
   serial try-lock/raw UART (`kernel/src/drivers/console/serial.rs:92`) and
   bounded sink staging (`kernel/src/log/block_sink.rs:581`). That closes
   the requested lock re-entry issue for this configuration.

   **Concrete remaining sequence:** build `audio-hda` without
   `fb-progress-console` (permitted by `kernel/Cargo.toml:439`; even the audio
   log cells at `:1064` do not imply the console feature). `hda-log` enters
   `out` -> `_print` and owns `SERIAL` at `serial.rs:191`. Panic while that
   guard is live. There is no compiled panic-mode switch, and the handler's
   first print (`panic.rs:46`) attempts the same blocking serial lock.
   The CPU spins on its own lock before reaching audio's flush. Calling the
   audio panic flush in that situation also uses the same blocking path.
   The queue fix cannot establish the unqualified guarantee. Make the panic
   serial path nonblocking in this supported configuration, or explicitly
   narrow the guarantee/configuration. This was source-traced, not QEMU-run.

3. **OPEN — shutdown loss and sink ordering close; the storm discriminator
   does not enforce its claimed ordering (P2).**
   The permanent logger fixes the old delayed-formatter/shutdown sequence:
   enqueue after an empty drain still has a future consumer
   (`hda.rs:1377`, `deferred_log.rs:215`). A controlled host formatter
   reproduced that sequence and the next drain printed the delayed line.
   Overflow remains the documented counted exception, assessed below.
   Audio panic output now precedes the bounded sink flush
   (`kernel/src/panic.rs:55`, `:60`).

   **Concrete witness counterexample:** service publishes Quarantined and
   queues its reason (`hda.rs:784`, `:786`), but has not reached its exit
   (`:1457`). The log thread pops that line, sets `QUARANTINE_LINE=true`
   (`deferred_log.rs:249`), and is delayed before `out` at `:252`.
   The scenario observes Quarantined and then accepts the flag
   (`kernel/src/test_harness.rs:33059`, `:33070`). Its new check has passed
   before the line was printed and before service exit. The flag also records
   any ordinary `flush`, including STOP, rather than logger identity
   (`deferred_log.rs:227`, `:346`). In this storm scenario there is no STOP
   caller, but there is still no service-exited acknowledgement or output
   completion ordering. A host output adapter confirmed the flag is already
   true on entering the output call. Publish completion after output, identify
   the logger, and arrange the witness so its required print follows an
   acknowledged service exit.

   **Panic-cell handshake: CLOSED for its actual caller.** `flush` increments
   `FLUSHERS` before testing HOLD and decrements on both return paths
   (`deferred_log.rs:230`, `:232`, `:238`). `debug_hold` publishes HOLD then
   waits out already-counted flushers (`:337`). SeqCst prevents both sides
   missing each other. The cell calls it without an audio/output lock, before
   queueing its marker (`test_harness.rs:32621`), with timer preemption already
   enabled (`kernel/src/main.rs:703`; scheduler preemption smoke at
   `kernel/src/sched/mod.rs:85`). There is no circular wait introduced here:
   an existing flush can finish; subsequent flushes return. Host orchestration
   checked waiting for an in-flight flush and leaving the marker solely to
   panic output. This assumes output and scheduling continue to make progress;
   the handshake is a spin wait, not a timeout against a wedged output device.

6. **CLOSED — reason coverage and controller-word coherence.**
   `quarantine` takes `u8` (`kernel/src/drivers/audio/hda.rs:770`). Its literal
   call sites use `reason!`, whose const assertion rejects absent entries
   (`:144`); a temporary compile-fail check using the actual macro confirmed
   E0080 for an unlisted literal. Stage sites use `stage_reason` (`:218`).
   All 20 Stage/VerbError cases map to named, unique entries in the append-only
   table (`kernel/src/drivers/audio/abi_logic.rs:307`): the host tests cover
   call forms (`tools/audio-hda-logic-tests/src/abi_tests.rs:455`), exhaustive
   variants (`:505`), reverse labels (`:531`) and uniqueness (`:537`). In
   particular verb-timeout is 23 and its quarantined word is `0x1705`.
   The controller query holds `CTRL` across both loads (`hda.rs:2508`), so
   runtime quarantine cannot interleave the old Running state with its reason.

9. **OPEN — packing, example and output length close; partial-batch counting
   remains incomplete (P2).**
   Selectors 9/10 are defined at `abi_logic.rs:251`, `:253` and dispatched
   after live-stream validation (`hda.rs:2502`, `:2515`). `report_mismatch`
   masks got/want before packing (`:1572`). The actual encoder produces
   `0x0000_0317_0000_0040`, little-endian bytes
   `40 00 00 00 17 03 00 00`, for pin-control/node 0x17/got 0/want 0x40.
   Both repository host tests (`abi_tests.rs:544`) and an independent check
   of the actual encoder and extracted neo-init formatting matched the
   example tail exactly:
   `readback_mismatches=1 last=pin-control@nid0x17:got=0x0,want=0x40`.

   The verdict uses an allocated String and `say`/`sys_write`, not the
   deferred driver's 320-byte buffer (`userland/neo-init/src/main.rs:12337`,
   `:12394`, `:12413`). A capture-tone example with that mismatch is 279 bytes
   including its single final newline. `SYS_WRITE_CHUNK=256` is a copy chunk,
   not a line limit: the syscall forwards all chunks (`kernel/src/arch/x86_64/syscall.rs:1749`,
   `:7448`). Thus the new tail is not truncated at 256 or 320. Concurrent
   writers can still interleave between chunks; there is no line-atomicity
   promise. The scenario runner contains no `audio-hda:` or `audio-bringup:`
   text predicate, so this changes no required scenario line.

   **Concrete remaining input sequence:** one read-back batch first answers
   pin-control/node 0x17 as 0 instead of 0x40, then fails the next command's
   transport. `codec_logic::run_checks` calls the mismatch callback for the
   first answer, then returns Err rather than its accumulated count
   (`kernel/src/drivers/audio/codec_logic.rs:885`, `:888`). The callback
   updates LAST_READBACK (`hda.rs:1572`), but the driver's counter increments
   only on a successful batch (`:1798`, `:1799`; likewise START at `:2006`).
   From zero, selector 9 therefore remains 0 while 10 contains the example
   mismatch. Neo-init suppresses the last mismatch because `mismatches > 0`
   is false (`main.rs:12387`). The actual host codec reproduced the callback
   followed by Err; applying the driver's success-only accumulation gives
   exactly this pair. Count each observed mismatch in the callback, avoiding
   double increments in successful callers, or preserve partial counts on
   errors. Packing itself is correct; the since-boot count contract is not.

10. **OPEN — required prior-art material exists; documentation still
    overstates the discriminator and retains old implementation text (P2).**
    The dated, incident-grounded CP-123 entry, index, failed approaches,
    discriminators and source principle are present
    (`docs/concurrency-pitfalls.md:163`, `:5036`, `:5050`, `:5091`). No missing
    prior-art section. The Lenovo read-back warning, example, reason label
    and destination changes now match the successful-batch behavior
    (`docs/runbook-baremetal-lenovo-80e3.md:248`, `:254`, `:275`).

    **Concrete inconsistencies:** log a 200-byte ASCII line after startup:
    `deferred_log.rs:62`, `:97` keep it intact, while
    `Plans/PR-BODY-2026-12-13-ot126-capture-start-lock.md:50` still says the
    stack buffer is 160 bytes. The CP-71 row at `:115` still describes direct
    printing after logger exit, although that exit no longer exists. The
    example at `:79` omits the now-unconditional mismatch count. More
    substantially, the item-3 witness interleaving above satisfies the new
    flag check without the promised post-exit print, contradicting PR notes
    `:17` and the bank's discriminator at `concurrency-pitfalls.md:5078`.
    The partial-batch input in item 9 also defeats the runbook inference
    that a zero mismatch count proves every setting took (`:278`). Update
    these claims together with the affected evidence paths.

- **NEW — CLOSED: moving the first-unknown checks from 9 to 11 weakens
  nothing.** `tools/audio-hda-logic-tests/src/abi_tests.rs:335` rejects 11,
  retains `u64::MAX` and invalid actions, and adds rejection of 7–10 at the
  queue layer. Neo-init's playback fixture checks 11 for EINVAL and 9/10 for
  zero on a clean stream (`userland/neo-init/src/main.rs:11505`). Existing
  recovery and route-order source tests only follow the new reason-call
  syntax; their ordering assertions remain. The partial-batch case above is
  uncovered behavior, not a weakened existing assertion.
- **NEW — CLOSED: overflow behavior is stated and counted.** A full ring
  rejects new lines without overwriting the oldest 64 (`deferred_log.rs:135`);
  both pending and boot-total counters increment (`:217`). Flush exchanges
  only the pending count and reports the total (`:254`); selector 8 retains
  the total (`hda.rs:2514`). The policy is documented at `deferred_log.rs:27`
  and PR notes `:66`. The host adapter queued 66 lines: 64 retained in order,
  one two-drop summary, no second summary, and boot total still two.

Validation: ran `cargo test -p audio-hda-logic-tests` at the reviewed head:
**132 passed, 0 failed**, zero doc tests. Temporary host checks used the actual
deferred-log source with std mutex/output adapters, the actual ABI and codec
logic, the actual reason macro, and extracted neo-init evidence formatting.
They checked the sequences described above, marker isolation, and UTF-8-safe
truncation. These adapters are not kernel/SMP execution. RAG health was
unavailable; used direct reads. Reviewed-file whitespace checks passed. The
full named-range check reports unrelated trailing whitespace at
`Plans/RETURN-2026-12-07-ot128-t0c-think-janus.md:4`.

Did not run QEMU, hardware, a kernel/userland build, or a close gate. Timing and
QEMU pass counts in the seat's notes remain the seat's results, not mine.

Cleanup: removed `.relay925-review/`, including temporary host-check sources/binaries and its Cargo output; ran `cargo clean` there and pruned worktree metadata. Created no build output outside the worker folder; left pre-existing files alone.

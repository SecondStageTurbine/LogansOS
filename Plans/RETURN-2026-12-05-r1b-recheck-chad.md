<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 552 — audio R1B narrow re-check (Chad)

MODEL: Codex (GPT-6). EFFORT: high.

Reviewed only `ce1bea20f0a4eeafe89a8058256c89d886878a71..175146bec281f896420c7637efbfea5d7f26cde6`
on `claude/ot126-audio-r1b`, restricted to relay-550 FAILs **1, 4, 5, 6**.
Dispatch: `Plans/DISPATCH-2026-12-05-relays-550-551-audio-r1b.md`; relay 552 supplies the
re-check range, branch and filename. RETURN branch: `codex/r1b-recheck-chad`, created from
`origin/main` at `6152dcc5cf0ecd60e7d40af0c9c90b2d809bd054`.
Read Seat O's [21:45 UTC summary on #157](https://github.com/SecondStageTurbine/LogansOS/pull/157#issuecomment-7445976919).
All implementation `file:line` references below are at **175146bec**, not this docs branch.

**Overall: FAIL remains. Items 1, 4 and 5 CLOSED/PASS; item 6 OPEN/FAIL.**

1. **CLOSED / PASS — quota refusal now returns ENOMEM.**

   `kernel/src/arch/x86_64/syscall.rs:10843` explicitly matches
   `InstallCapError::Quota`, abandons the uninstalled stream and returns ENOMEM.
   Other installation failures retain EBADF at `syscall.rs:10847`. This closes the
   original valid-cap/valid-config/insufficient-object-budget counterexample; the quota
   discriminator is produced at `kernel/src/sched/process.rs:3745`. This is source
   verification of the former result mismatch, not a fresh review of the complete ABI.

4. **CLOSED / PASS — all three previously identified integration failures are handled.**

   - Detached-slot quarantine: `kernel/src/drivers/audio/hda.rs:1471` restores a slot
     only after marking its queue FAILED and clearing staging whenever the controller
     is no longer Running. Service uses it at `hda.rs:1503`; serialized calls use it
     at `hda.rs:1600`. Descriptor-error quarantine at `hda.rs:1523` therefore no
     longer leaves the restored stream reporting RUNNING.
   - Lost-progress and underrun: both now call `stop_or_quarantine`
     (`hda.rs:1541`, `hda.rs:1561`). The helper propagates a failed RUN-clear readback
     into queue FAILED, cleared staging and controller quarantine (`hda.rs:1485`).
     Explicit STOP uses the same helper at `hda.rs:1723`.
   - Failed unmute: `hw_start` checks both the unmute result and controller state
     before the RUN write (`hda.rs:1383`, `hda.rs:1388`, `hda.rs:1392`). Its caller
     marks FAILED, clears staging, quarantines if needed and returns NoDevice
     (`hda.rs:1708`). It cannot report successful START after this failure.

   The unchanged two-period START threshold still applies at
   `kernel/src/drivers/audio/abi_logic.rs:372` and its host test passes.
   New guest assertions cover the late-pass stuck-stop/FAILED case at
   `kernel/src/test_harness.rs:4752` and the failed-unmute/no-new-start case at
   `kernel/src/test_harness.rs:51354`. Inspected these assertions; did not run QEMU.

5. **CLOSED / PASS — public close now releases both audio kinds, including slots 0/1.**

   `kernel/src/arch/x86_64/syscall.rs:7847` tries audio close before the reserved
   stdin/stdout refusals, using `is_audio` at `syscall.rs:7918`. The general close
   predicate accepts both AudioStream and AudioPlayback at `syscall.rs:7892`.
   Removal releases the stream's table reference through
   `kernel/src/sched/process.rs:3650`, `process.rs:2102`, and `process.rs:2342`;
   the last reference kills it at `kernel/src/drivers/audio/stream.rs:74`.
   `hda::open` still rejects a live competing stream (`hda.rs:1615`) and tears down
   a dead slot before replacement (`hda.rs:1619`). Thus ordinary last-handle close
   permits the next open when hardware teardown succeeds.

   The public-syscall fixture now checks a derived stream closing without REVOKE,
   continued parent usability, EBUSY, last-handle close, reopen and derived-cap close
   (`userland/neo-init/src/main.rs:11502`, `main.rs:11506`, `main.rs:11509`,
   `main.rs:11522`). These are inspected guest checks, not independently executed
   results; reserved-slot closure is verified from the syscall path.

6. **OPEN / FAIL — original revision-query case fixed, first-vendor recovery still mismatches replies.**

   The BDL portion remains closed: `program_stream` still accepts `FencedDmaAddr`
   and fences the complete list span (`kernel/src/drivers/audio/hda.rs:1322`,
   `hda.rs:1327`). For codec matching, identify now caches partial identity before
   subsequent reads (`hda.rs:620`, `hda.rs:622`, `hda.rs:624`), and recovery fences
   against it (`hda.rs:580`, `hda.rs:595`). The original revision-timeout sequence
   now passes its host regression at
   `tools/audio-hda-logic-tests/src/tests.rs:1227`.

   However, **before the first vendor answer is known**, recovery explicitly permits
   an unfenced vendor retry (`hda.rs:588`), then sends it at `hda.rs:600`.
   The fact that both vendor replies have the same value does not establish which
   command completed: the retry's own reply can remain outstanding and complete
   identify's next, different verb. `send_verb` drains only replies already present
   before posting (`kernel/src/drivers/audio/hda_logic.rs:488`); the response path
   accepts the next solicited same-codec entry without a verb tag (`hda_logic.rs:520`).

   Concrete ordered input: codec 0's first vendor query times out; rings restart;
   the unfenced vendor retry consumes the original query's late `0x1af40022`.
   Delay the retry's own vendor reply until identify posts its revision query
   (`hda.rs:623`). That query accepts `0x1af40022` as the revision instead of
   `0x00100101`. All responses are solicited, from codec 0, and in order; the idle
   drain cannot consume a response not yet delivered. This remains within the
   original item-6 requirement that replies match their outstanding verbs.

   Independently reproduced after exporting the reviewed source, by appending this
   test only to the temporary copy of `tools/audio-hda-logic-tests/src/tests.rs`:

   ```rust
   #[test]
   fn relay552_first_vendor_retry_leaks_into_revision() {
       let (mut hw, mut t) = started(); // freshly restarted rings
       let vendor_q = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
       let revision_q = verb12(0, 0, VERB_GET_PARAMETER, PARAM_REVISION_ID).unwrap();
       assert_eq!(fence_known(None, None).1, 0);
       hw.stale_first = vec![0x1af4_0022];
       hw.defer_next = true;
       hw.rint_cnt = 2;
       assert_eq!(send_verb(&mut hw, &mut t, vendor_q), Ok(0x1af4_0022));
       assert_eq!(send_verb(&mut hw, &mut t, revision_q), Ok(0x0010_0101));
   }
   ```

   Command: `cargo +nightly-2026-04-16 test -p audio-hda-logic-tests --offline
   relay552_first_vendor_retry_leaks_into_revision -- --nocapture`.
   **FAIL, exit 101:** actual `Ok(452198434)` (`0x1af40022`), expected
   `Ok(1048833)` (`0x00100101`). This exercises the production transport with the
   existing deferred-response model; the controller's recovery choice is verified
   from source, not executed as a guest. The committed source-string test at
   `tests.rs:1299` checks that the vendor exception exists, not its safety.

   Required closure: refuse recovery when synchronization cannot be established
   before identity is known, or establish a recovery protocol that proves no retry
   reply can satisfy the following command; add this delayed first-vendor case to
   the behavioral regression coverage.

Validation: RAG health at `127.0.0.1:8404` refused connection; used direct reads and
exact-symbol searches. Exported the reviewed source and fixtures to an isolated
temporary workspace with a minimal root manifest. Before adding the reproducer,
`cargo +nightly-2026-04-16 test --workspace --offline` passed **67 audio logic and
18 WAV-oracle tests** with unmodified source/tests. Then ran the added reproducer
above, which failed as described. No implementation changes are included in this
RETURN. No kernel build, QEMU, close-gate, disk reclaim or feature-off equality run
was performed. Seat O's guest/build results remain author-reported evidence.

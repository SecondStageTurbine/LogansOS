# RETURN — relay 1058: audio stack merge-up review

Reviewed the exact merge commits named by relay 1058 with `git show --remerge-diff`; reviewed the named follow-up commits and test changes where specified. The remote tips had advanced, but this review is against the named commits, not later branch tips. No reviewed commit was rewritten.

## PR #221 — `fe5a37b1e` (`claude/ot126-r1b-land`)

**Pass — retry closure and audio host checks.** At `tools/xtask/src/main.rs:15274-15298`, `neo_test_retry::run_attempts` still owns the complete attempt loop. Each attempt executes QEMU, checks the guest verdict and bare-metal log, then runs the scenario-specific host oracle. Playback and playback-arena dispatch to `host_check_audio_playback` at lines 15286-15289; recovery dispatches to `host_check_audio_recovery` at lines 15290-15291. The closure is the per-attempt argument to `run_attempts`, and an oracle `Err` propagates through the `and_then` chain as that attempt's failure. The shared retry classifier, attempt limit, retry reporting, and final failure path remain in `neo_test_retry::run_attempts` (module code retained from main); the resolution replaces the old inline loop rather than dropping its behavior.

**Pass — keep-both content and syscall numbering.** `docs/concurrency-pitfalls.md:163-164` has CP-122 and CP-125 in numeric order; the detailed CP-122 entry and CP-125 entry both remain at lines 5079-5127. `userland/libneo/src/lib.rs:57-66` retains `audio_abi`, `audio_fixture`, and main's `boot_model_logic`. `kernel/src/drivers/audio/abi_logic.rs:26-32` assigns the audio syscalls `0x1D0` through `0x1D3` and reserves `0x1D4`; `kernel/src/arch/x86_64/syscall.rs:456-465` has the adjacent clock numbers through `0x1C9` and imports the audio constants once. A repository search of the merged tree found no second `0x1D0`–`0x1D3` assignment.

## PR #222 — `76a5f1ec1` (`claude/ot126-r2a-land`)

**Pass — compile-error guards.** The audio playback/product guard and main's `sak-lock` guard both remain in `kernel/src/main.rs:35-54`; neither guard replaces the other.

## PR #223 — `c064238ab` (`claude/ot126-r3-land`)

**Pass — compile-error guards and libneo modules.** `kernel/src/main.rs:35-55` contains the playback and capture product guards plus main's `sak-lock` guard. `userland/libneo/src/lib.rs:57-72` retains the audio modules, `audio_measure`, and main's `boot_model_logic`.

**Pass — backlog row ordering.** The merged backlog retains B-31 and B-32 between B-30 and B-34, without duplicate row numbers (`docs/BACKLOG.md:33-40`).

**Fail — claimed exhaustive coverage by `b31_no_product_path_parts_the_capture_ledger_from_the_ring`.** The test's operation alphabet at `tools/audio-hda-logic-tests/src/capture_tests.rs:986-998` samples reads of 1, 240, 479, 480, and 4096 frames. It does not cover all read sizes 1 through 4096 as the backlog claim says. For example, `Read(2)` is a legal untested input. The closure search at lines 963-983 is exhaustive only over that finite chosen alphabet, so it cannot establish the stated all-read-size coverage. This is a coverage-claim failure; it does not itself show a product invariant violation.

## PR #224 — `def675746` (`claude/ot126-r3b-land`)

**Pass — both sides' capture tests retained.** The resolution closes the decimator test before the appended B-31 block (`tools/audio-hda-logic-tests/src/capture_tests.rs:870-885`). The R3B decimator response tests remain, including passband and stopband assertions at lines 870-881. The R3 scrub-source check and both B-31 tests remain at lines 1000-1037. The only source-check change is the intended `hw_stop(ctrl, cap, site)` form; no test body from either side is lost or substantively altered in the remerge resolution. I did not run the crate.

## PR #231 — `bc4c337d6`, `dd3f2fa13`, `b26649991` (`claude/ot126-cell-r3b`)

**Pass — merge resolution and follow-up net change.** Comparing the merge with its fix, `git diff bc4c337d6 b26649991` adds the named host test `b31_one_lose_control_drop_lets_a_fifth_period_into_a_full_ring` and updates the B-31 backlog row to describe that replay. The test exercises one real `CaptureQueue::debug_lose` drop after the first push, then verifies pushes `[1920, 1920, 1920, 1920, 0]` (`tools/audio-hda-logic-tests/src/capture_tests.rs:1094-1131`). The erroneous intermediate commit has conflict markers, but the fix's resulting tree is the one reviewed here.

**Pass — capture stop and re-export union.** The overrun path still calls `hw_stop_keep_staging(..., StopSite::Overrun)` and preserves staged data on a successful stop; normal stop still scrubs staging (`kernel/src/drivers/audio/hda/capture.rs:316-350,595-612`). The `hda.rs` test-only and public capture re-export union remains at `kernel/src/drivers/audio/hda.rs:143-157`.

## PR #266 — `672456b83`, `3530ab448`, `b5e631453` (`claude/ot126-codec-identity-deterministic`)

**Pass — no weakening of the codec-identity evidence condition.** The bounded wait uses the same condition later judged: normal mode waits for `rearms() > 0`, then still requires `irqs > 0 && masks > 0 && rearms > 0`; the unmasked control waits for and still requires `irqs > 0` (`kernel/src/test_harness.rs:33907-33939`). A timeout fails with the distinct `audio_hda_no_first_rearm` reason at lines 33914-33928. The four vendor reads and their exact expected codec checks remain at lines 33898-33905. In the control branch, the gate is the real IRQ itself, matching its existing message-only evidence condition; this preserves rather than weakens that verdict.

## PR #272 — `9654e9c23`, `c0f6c5c44`, `e0eeae2ca` (`claude/ot126-hda-rearm-race`)

**Pass — control composed with re-arm fix.** The unmasked control's cfg block skips the mask write while the normal path retains mask, read-back, then release-count ordering (`kernel/src/drivers/audio/hda.rs:1283-1313`). The control's skipped entry increments `UNMASKED`, and deferred enable uses `MASKS + UNMASKED` against `REARM_WANT` (`hda.rs:1417-1434`). The named host test checks that the skip appears before its credit and that both are the only handler exits from the mask (`tools/audio-hda-logic-tests/src/tests.rs:1118-1138`).

**Pass — keep-both files.** `kernel/src/drivers/pci.rs:862-880` retains both re-arm test MSI-address support and codec-identity MSI readback. The related feature declarations remain at `kernel/Cargo.toml:1121-1135`, and xtask retains the independent codec-identity and re-arm scenario entries at `tools/xtask/src/main.rs:7064-7103`.

## Prior art and execution

The audio concurrency pitfall entry is present in `docs/concurrency-pitfalls.md` (CP-122, lines 163 and 5079-5104), alongside its dated design and discriminator references. I checked the merge resolutions and source assertions, not the external prior-art claims independently.

No build, host test, or QEMU scenario was run. The reported kernel text identity with audio off and the reported three-function re-arm delta are the seat's report, not results I reproduced.

**Per-PR result:** #221 resolution clear; #222 resolution clear; #223 resolution clear except for the search-coverage claim above; #224 resolution clear; #231 resolution clear; #266 resolution clear; #272 resolution clear.

Cleanup: no throwaway checkout or build output was created, so nothing was removed.

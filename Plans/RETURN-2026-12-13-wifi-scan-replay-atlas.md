<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 914 — Wi-Fi scan replay host review

Reviewed `claude/ot131-wifi-scan-bss-note` at the requested commit `5fe3e5515` (range `ebfe4dd0a..5fe3e5515`), not a later tip.

1. **PASS — frozen old path.** `old_path.rs:2-18` names freeze `050fda2162ab` and the source files/commit. I compared `frame_bssid`, `frame_ssid`, and `frame_channel` (`old_path.rs:39-119`) with `rx_logic.rs` at that commit; their executable bodies match. The restatements match `parse_rx` tagging (main `mod.rs:2489-2503`, copy `old_path.rs:126-136`), first-sighting/cap behavior (`mod.rs:2513-2523`, copy `old_path.rs:139-149`), and candidate filter plus channel sort (`mod.rs:4086-4104`, copy `old_path.rs:151-163`).

2. **FAIL — comparison/classification can absorb unrelated regressions.** It does compare recorded BSSIDs/order, SSIDs/channels, and candidate order (`replay.rs:223-337`), and has an unclassified list. But the cause checks are sequence-wide: a good network missing from `new` is D5 whenever *any* full-table event happened (`replay.rs:224-228`); recorded order is D1 whenever *any* malformed frame happened (`replay.rs:279-286`); candidate order is D3 whenever *any* common candidate changed (`replay.rs:328-330`), or D1 for any malformed frame (`replay.rs:331-336`). For example, reorder the common candidates from a mesh and include an unrelated malformed beacon: the order difference is counted as D1. Lose a good recorded network in a sequence with an unrelated full-table event: it is counted as D5. Either real regression can therefore disappear from `unclassified`.

3. **PASS — designed sequence counts.** `replay_tests.rs:49-79` checks all ten cases against every expected class count and requires zero for unlisted classes. I ran `cargo test --manifest-path tools/wifi-scan-logic-tests/Cargo.toml`; all 34 tests passed.

4. **PASS — mutation and prefix sweeps.** `replay_tests.rs:102-149` mutates every byte to every other value for the 12 assembled sweep frames plus four fixtures, once alone and once after a good sighting; it also asserts both agreeing and differing cases. `:151-168` checks every prefix. Both tests passed. The classifier blind spot in item 2 is a limitation of what “clean” establishes, not a test failure.

5. **PASS — stated tamper tests catch their inputs.** `replay_tests.rs:171-208` tampers with candidate order, a recorded channel, a recorded network, and the malformed counter, and each produces an unclassified difference. All passed. This does not cover the unrelated-activity cases in item 2.

6. **FAIL — ignore rule passes; count-only reporting is not enforced by the replay result.** `.gitignore:61-64` ignores `wifi-captures/` at any directory depth (verified with `git check-ignore` at root and nested paths). I found no real network identity in the commit; corpus names/addresses are explicitly invented (`corpus.rs:2-6, 52-54`). However, `Report` still carries example BSSIDs and arbitrary unclassified strings (`replay.rs:75-92`), so feeding real captures through this result can expose identifiers. The note states the count-only rule (`NOTE-2026-12-13-wifi-scan-bss-layer.md:185-192`) but this code does not provide or enforce a count-only real-capture result.

7. **PASS — hardware follow-up is specified.** After “target not found, malformed > 0,” the note says the acceptance milestone is open, the frame is logged by parse-error/element shape/declared length/frame length and count, never bytes/name/BSSID, and any relaxation requires a written proposal and decision (`NOTE-2026-12-13-wifi-scan-bss-layer.md:244-261`).

8. **PASS — `open_twin` is a main-path defect worth its own fix.** The old filter matches SSID and channel only (`old_path.rs:151-163`; main `mod.rs:4086-4104`), so it will try the open twin for a WPA2 target. The configured handshake then fails for that candidate before failover can continue. Security-aware filtering is a worthwhile separate behavior fix; it is not evidence that the handshake accepts the wrong AP. The designed case and intent are explicit at `corpus.rs:248-260`.

**Execution:** host crate tests only; no QEMU or real-hardware run. Capture ignore checks covered root and nested paths. No capture data was used. The test build output was confined to the throwaway review worktree and is removed with it.

Removed the throwaway review worktree and its generated build output before finishing.

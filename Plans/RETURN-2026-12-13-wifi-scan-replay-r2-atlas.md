# RETURN 1006 — Wi-Fi scan replay re-check

Reviewed `claude/ot131-wifi-scan-bss-note` at the dispatched commit `9be3561b1` (range `5fe3e5515..9be3561b1`), not a later branch tip. Only the three named host/replay files and note were in scope.

## Check 2 — CLOSED

Each difference now requires an event tied to the affected frame/network/pair: `replay.rs:318-347` derives per-network causes; recorded-list losses require that network itself to be malformed or turned away/removed (`:349-395`); record-order inversions require one of the swapped pair to have been first recorded from a rejected frame (`:397-423`); candidate order requires one of its pair to have its own channel or position movement (`:465-503`). The note states these rules at `NOTE-2026-12-13-wifi-scan-bss-layer.md:270-281`.

Concrete mixed-cause sequence: take the `later_update` frames from `corpus.rs:172-183` (BSSID built from id 5, target SSID `home`, good sightings on channels 1 then 6), and append the malformed-DS frame from `corpus.rs:220-236` (different BSSID/id 40, malformed `[3, 2, 6]`). The first BSS's channel change is D3 at `replay.rs:359-366` because it has a later good sighting; the second BSS's old-only/malformed record is D1 at `:349-357`. They are attributed independently; the malformed frame cannot explain the unrelated channel change. The same distinction is exercised in the new D1/unrelated-event test at `replay_tests.rs:211-242`.

An unexplained difference fails: `replay_tests.rs:244-263` removes a flood-sequence BSS that was neither turned away nor removed by the new table; `replay.rs:352-357` leaves it unclassified and the test asserts the replay has an unclassified result. Independently, reversing mesh candidate order is caught at `replay_tests.rs:233-240`.

## Check 6 — CLOSED

The real-capture entry point returns `ClassCounts` only (`replay.rs:67-96`); it has seven integer fields and a compile-time size assertion (`:71-78`). Detailed address-bearing output is crate-private and documented as invented-corpus-only (`:99-21`, `:146-163`); conversion to the public count result discards examples and descriptions (`:168-175`). The count-only test confirms equality with detailed class counts and checks the debug output contains no fixture name or address (`replay_tests.rs:265-292`). Real-capture output and fixture rules are recorded at `NOTE-2026-12-13-wifi-scan-bss-layer.md:185-195`; `.gitignore:61-64` ignores `wifi-captures/` at any depth. The reviewed commit contains no capture fixture or real network identifier.

## Earlier passes retained

All six passes from relay 914 still hold:

- (1) Frozen old-path fidelity: unchanged outside the replay diff; note inventory and provenance at `NOTE-2026-12-13-wifi-scan-bss-layer.md:267-269`.
- (3) Designed cases still assert each stated class count: `replay_tests.rs:49-78`.
- (4) Mutation sweep and prefix cuts remain: `replay_tests.rs:103-169`.
- (5) All four tamper cases remain caught: `replay_tests.rs:173-209`.
- (7) Real-hardware failure follow-up continues to log frame shape only and requires a written design decision to loosen parsing: `NOTE-2026-12-13-wifi-scan-bss-layer.md:247-264`.
- (8) The `open_twin` case still records the old path selecting the open network, a pre-existing defect: `corpus.rs:238-263`; it remains a separate issue, not a replay-harness regression.

## Result and execution

**The replay is clear.** Check 2 and check 6 are closed, and all six earlier passes remain. Ran `cargo test --manifest-path tools/wifi-scan-logic-tests/Cargo.toml` at `9be3561b1`: 37 passed, 0 failed; doc tests 0. No QEMU, kernel build, or hardware run was needed or performed for this host-only re-check.

Removed the temporary review worktree and its test build output after this RETURN was pushed.

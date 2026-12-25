<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 943 — Wi-Fi scan switchover narrow re-check

Reviewed `claude/ot131-wifi-scan-switchover` at `225182494` (`cdef7385f..225182494`), the one commit named by the dispatch.

## Checklist

- **(2) Closed.** In `kernel/src/net/wifi/scan_logic.rs:255-263`, `parse_bss` obtains the first frame-control byte using `frame.first()` before checking length. An empty frame and any first byte other than beacon `0x80` or probe response `0x50` return `NotBeacon`; a beacon/probe response shorter than `FIXED_LEN` returns `TooShort`. The first-byte read is bounds-checked by `first()`. In `kernel/src/drivers/usb/mt7601u/mod.rs:2545-2551`, `NotBeacon` returns without incrementing `scan_malformed`; other parse errors increment it. Tests at `tools/wifi-scan-logic-tests/src/tests.rs:324-342` cover empty, `[0x08]`, short data (`[0x08, 0x02, 0x00]` and truncated QoS data), and every possible first byte on a one-byte frame. Only `0x80` and `0x50` are `TooShort`; the rest are `NotBeacon`.

- **(3) Closed.** `scan_seq` initializes to zero at `kernel/src/drivers/usb/mt7601u/mod.rs:5159-5164`. `record_frame` snapshots it and advances it, wrapping, before parsing at `:2543-2545`; accepted inserts use that snapshot as age at `:2553-2555`. The RX path hands frames to this function at `:2498-2502`. Thus each handed frame, including rejected frames, consumes an index. The replay uses each step's index at `tools/wifi-scan-logic-tests/src/replay.rs:218-223`. The focused test at `tools/wifi-scan-logic-tests/src/replay_tests.rs:295-333` runs good A, malformed beacon, `[0x08]`, good B; it asserts one malformed frame and ages `(A, B) = (0, 3)`, matching the driver rule.

- **Other parser accept/reject behavior and designed class counts: Closed.** Comparing the commit diff, parser logic after the type/length gate is unchanged; the only behavior change at the gate is the requested ordering for short non-beacons and empty input. `tools/wifi-scan-logic-tests/src/replay_tests.rs:51-81` still checks expected class counts for each designed case and zero unclassified differences; the complete host test run passed. The frozen `tools/wifi-scan-logic-tests/src/old_path.rs` has no diff in this commit. With the feature off, `kernel/src/drivers/usb/mt7601u/mod.rs:2505-2512` remains the existing `rx_logic` path; the change is inside the feature-gated path.

- **Prior-art requirement: present.** `Plans/NOTE-2026-12-13-wifi-scan-bss-layer.md` section 6 includes the survey, source licences, revisions/dates and what was or was not taken. It explicitly marks IWD as not read. That note's existing survey is not changed by the reviewed commit.

## Verification

Ran `cargo test --manifest-path tools/wifi-scan-logic-tests/Cargo.toml`: **39 passed**. This includes the focused parser and age tests and designed replay class-count checks. The run emitted only Cargo profile warnings for unmatched `alloc`, `compiler_builtins`, and `core` package selectors. Ran `cargo clean --manifest-path tools/wifi-scan-logic-tests/Cargo.toml` afterward; it removed the generated target artifacts (227 files, 57.7 MiB). No QEMU run was requested or performed.

Removed before finishing: generated host-crate build output via `cargo clean`; no throwaway worktree was created.

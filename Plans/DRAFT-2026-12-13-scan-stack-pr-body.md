<!-- SPDX-License-Identifier: CC-BY-4.0 -->
<!-- Draft PR body for the scan-layer stack (claude/ot131-wifi-scan-switchover). Parked here during the 2026-12-13 pause; not for merge. -->

## Summary

OT-131: a chip-independent Wi-Fi scan and BSS layer (`kernel/src/net/wifi/scan_logic.rs`), lifted out of the MT7601U
driver so that the AR9565 can share it. The MT7601U scan moves onto it behind the opt-in feature
`mt7601u-scan-logic`. With the feature off, the scan path is today's, bit for bit.

The design is `Plans/NOTE-2026-12-13-wifi-scan-bss-layer.md`. Its survey table (§4a) is the prior-art section.

- **Step 1 (host only):** `scan_logic`.
  - A pure beacon and probe-response parser checks the frame type first, then the length.
  - RSN parsing covers truncation and defaults.
  - The cipher policy matches what the handshake can complete: no TKIP group cipher, and WPA2 is refused when MFPR is
    set.
  - `BssTable<64>` holds the scan results, with wanted-network eviction that a flood of forged names can't push out.
  - Hand-laid byte fixtures in `tools/wifi-scan-logic-tests` check it.
- **Step 2, host half:** a replay harness compares a frozen copy of the old path (pinned to freeze `050fda2162ab`)
  with the new layer over a synthetic corpus.
  - It classifies every difference into D1–D6, with a cause per network.
  - It reports a count-only `ClassCounts` for real-air captures, which stay local and are never committed:
    neighbours' SSIDs and BSSIDs are personal data.
- **Step 2, the switch-over:** with `mt7601u-scan-logic` on, `record_frame`, `log_scan_drops`, `set_wanted` and the
  candidates path use `scan_logic`. Each change keeps its `cfg(not)` twin. The feature also removes the open-network
  twin defect (`Plans/NOTE-2026-12-13-mt7601u-open-twin-fix.md`).

## Reviews

| Relay | Scope | Result |
|---|---|---|
| 886 | step 1 (`d2654002c`) | FAIL: RSN truncation and defaults, cipher policy, flood eviction, malformed-frame ruling; fixed in `d802439c8` |
| 897 | `6b9857210..36492cd80` | RSN fields closed; scan compatibility vs handshake open; fixed in `6bc4d4ca3` |
| 906 | `d802439c8..6bc4d4ca3` | closed; earlier closures hold |
| 914 | replay host half (`5fe3e5515`) | five passes; FAIL check 2 (comparison could absorb unrelated regressions) and check 6; fixed in `9be3561b1` |
| 1006 | `5fe3e5515..9be3561b1` | CLEAR: checks 2 and 6 closed; all earlier passes hold; 37 host tests |
| 936 | switch-over (`cdef7385f`) | off-mode structure PASS; frame-type-before-length and per-frame age items; fixed in `225182494` |
| 943 | `cdef7385f..225182494` | CLEAR |

The returns are on main under `Plans/RETURN-2026-12-13-wifi-scan-*.md`.

## Kill-switch (Rule 1)

`mt7601u-scan-logic` is off by default. Release kernels were built with `mt7601u` and with
`neo-test-mt7601u-scan-baremetal`, on the base and on the branch:
- `.text`, `.rodata` and `.requests` are identical;
- `.data` differs only in panic line numbers.

## Interaction with #255 (dongle section A)

The two PRs touch the MT7601U driver in different places, so they merge cleanly. #255 changes `init` and
`firmware_blob`; this PR changes the scan path. A trial merge on main, #255 first, then this stack, gave:
- kernel clippy clean with default features, `mt7601u`, `mt7601u,mt7601u-scan-logic`, and
  `neo-test-mt7601u-fw-check,mt7601u-scan-logic`;
- `wifi-scan-logic-tests` 39 passed, and the `fw_check` host tests passed.

This PR is rebased on #255 once that lands, and adds one line: `--wifi-dongle` gains `mt7601u-scan-logic`, as the
dongle note §1.1 says it should.

## Evidence

- `tools/wifi-scan-logic-tests`: 39 tests.
- Default kernel clippy clean. With the feature on, clippy shows the same 33 pre-existing dead-code warnings as the
  base, all outside the touched files.
- fmt and workspace clippy clean.
- Close-gate and CI evidence to follow on the rebased head.
- Gate tier: quick. This is a driver feature, not the SMP core.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AF7X2NrcWAuSzY8qtWR7pG

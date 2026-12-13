<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 1010 — `ep_errors` network summary re-check

Reviewed exactly `f56a8fe7b..6e5e3353c` on `claude/net-summary-ep-errors`; the branch tip was `6e5e3353c` when fetched. It is the one-commit fix stacked on PR #234's head.

1. **Closed — the evidence read cannot wait on `PRIMARY`.** `cdc_ecm.rs:882-893` defines the two plain `AtomicU64`s and `summary_counts()` reads both directly, with no lock. `boot_eth0.rs:231-245` calls only that function for these counts; the rest of this path takes `EVIDENCE` at `boot_eth0.rs:255` and the independent USB seen-log lock at `mod.rs:256-258`, not the primary-device lock. `cdc_ecm.rs:643-646` increments the per-device and aggregate error counters together for bulk-OUT failures; `:648-652` does the same for TX completions; `:678-681` does so for bulk-IN failures. The interrupt/notification drain at `:688+` does not increment the aggregate error counter. The atomics are relaxed, matching the observational counter semantics.

2. **Closed — width and privacy.** `boot_eth0_logic.rs:232-270` splits the status into the unchanged field keys on two lines; the code documents maxima of 128 and 90. `tools/boot-eth0-logic-tests/src/lib.rs:452-501` formats lines for all five outcomes using max counters and attempts, longest status, and widest device fields across adapter, device-list, and empty-device cases, asserts every emitted line is at most `LINE_MAX` (170), and checks the two exact status widths. The privacy test at `:399-450` sends every emitted line for each outcome through `line_is_private`, covering both status lines as well as device and overflow-list lines. Device labels/counts are capped by `Count`; the longest fixed speed and claimed-driver strings fit the exercised widths. The remaining summary formats are bounded below 170 as well (including the `more devices` count line).

   PR #234's old single status line can reach the seat-reported 179 columns when all counters and attempts are maximal; the split in this commit closes that overflow. No other line in #234's summary output can overflow 170: device lines use bounded route/port/IDs and fixed speed/driver names, with capped decimal labels, and the remaining no-device/count lines are shorter.

3. **Closed — runbook scope and layout.** `docs/runbook-baremetal-lenovo-80e3.md:220-231` says the status takes two lines and defines `ep_errors` as errors on the two bulk data pipes, explicitly excluding the notification pipe.

**Prior-art/trap check:** the existing CDC-ECM design record, `docs/ADR-047-phase-7.5-usb-ethernet-cdc-ecm.md`, retains its endpoint trap coverage (including E2/E3 and E1–E7 gate breadcrumbs) and lock-order rationale (`:72-83`, `:97-102`). This re-check adds counters/formatting, not a new endpoint mechanism or trap.

**Execution:** reviewed source and documentation only. I did not run a build, tests, or QEMU. No RETURN-specific worktree or build output was created; nothing was removed.

**Result: the range is clear.**

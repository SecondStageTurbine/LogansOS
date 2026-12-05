<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 549 — #157 narrow re-check (Janus)

Reviewed head: `c6507c622175f485bac0b289207cd9b6240ec5e7` (fetched PR #157 head).
Dispatch: `Plans/DISPATCH-2026-12-05-relays-547-548-pr157-audio-r1a.md`,
relay 547 items 6 and 8, plus relay 548/Depak note 4, as narrowed by relay 549.
RETURN branch: `codex/pr157-recheck-janus`, based on `origin/main` at
`8741dd99f`. All source references below refer to the reviewed head, not the
RETURN branch. No other original review items were reopened.

| Check | Result |
|---|---|
| Item 6: clean stop disables MSI | **CLOSED / PASS** for the original missing-disable defect |
| Item 6: no vector installed after teardown | **OPEN / FAIL** against the dispatch's literal requirement; retained entry now has a defined safe disposition |
| Item 8: host coverage of `precheck` width > 63 | **CLOSED / PASS** |
| Depak note 4: storm requires at least two CPUs; no weakening | **CLOSED / PASS** by source comparison |

## Item 6 — MSI defect closed; literal IDT-removal requirement remains open

`Controller::stop_engines` masks `INTCTL` and, in MSI mode, calls
`pci::disable_msi` before stopping streams/rings and clearing bus mastering
(`kernel/src/drivers/audio/hda.rs:561-583`). The PCI helper clears MSI Enable
in the capability's control word and reads the bit back
(`kernel/src/drivers/pci.rs:830-836`). Both clean stop and quarantine use this
path (`hda.rs:591`, `hda.rs:1001`). Clean stop clears the published MMIO pointer
before releasing the three DMA spans (`hda.rs:1002-1006`). The clean-stop cell
now fails if MSI Enable remains set (`kernel/src/test_harness.rs:31208-31210`);
the storm cell checks the same after quarantine (`test_harness.rs:31636-31638`).
Existing bus-master, stopped-ring and allocation-balance checks remain
(`test_harness.rs:31205`, `test_harness.rs:31212-31223`).

The `0xf7` IDT descriptor is **still installed**, deliberately. The constant is
`kernel/src/drivers/audio/hda.rs:69`, and installation remains at
`kernel/src/arch/x86_64/idt.rs:341-343`. The new disposition is explicit:
keep the reserved descriptor for the kernel's lifetime rather than rewrite a
live IDT across CPUs (`hda.rs:876-885`). An interrupt after the MMIO clear
increments the IRQ counter and returns before accessing registers
(`hda.rs:886-891`); one that already loaded the old base accesses the retained
BAR mapping and uses the existing bounded acknowledgement path
(`hda.rs:892-917`). The wrapper still sends EOI (`idt.rs:1279-1281`). Thus the
original lack of an explained late-interrupt disposition is resolved.

Concrete input for the remaining literal FAIL: boot with `audio-hda`, reach
`State::Running`, and call `hda::stop()` with successful engine-stop and MSI
readbacks. It reaches `State::Stopped`, but IDT slot `0xf7` still points to
`audio_hda_interrupt_entry`. The dispatch says “no vector installed”; the
implementation instead specifies an installed inert handler after stop.
Closing that exact requirement needs either descriptor removal or an explicit
acceptance of the retained-handler contract. This RETURN does not silently
replace the dispatched requirement. Also, failed MSI-disable readback is logged
at `hda.rs:567-568`, rather than included in the returned `stopped` boolean;
the new cell assertion detects that condition, but `State::Stopped` alone is
not proof that MSI Enable read back clear.

## Item 8 — closed

`tools/audio-hda-logic-tests/src/tests.rs:846` now calls
`precheck(GOOD, true, ARENA, 64)` and requires `Err(Refusal::AddressWidth)`.
The adjacent width-63 success assertion (`tests.rs:847`) checks the boundary;
the width-zero assertion remains (`tests.rs:844`). These directly exercise
the guard at `kernel/src/drivers/audio/admit_logic.rs:153-154`.

All 38 host tests passed using the reviewed commit's unmodified test crate and
audio sources exported to an isolated temporary directory, with
`cargo +nightly-2026-04-16 test --manifest-path <export>/tools/audio-hda-logic-tests/Cargo.toml`.
As a negative control, removing only `|| addr_width_bits > 63` in that temporary
copy made `admission_precheck_refusals_in_order` fail with shift overflow at
`admit_logic.rs:153` (exit 101). The temporary mutation was restored; no source
change is included in this RETURN.

## Storm CPU guard — closed; no weakening found in the narrow change

`kernel/src/test_harness.rs:31509-31515` checks `online_cpu_count() < 2` and
calls `fail` with `audio_hda_storm_needs_2_cpus`; `fail` emits FAIL and exits
with failure (`test_harness.rs:15097-15100`). It neither skips nor passes the
cell on one CPU. The count helper is available under this feature
(`kernel/src/arch/x86_64/smp.rs:95-102`), and CI still supplies `NEO_SMP=4`
(`.github/workflows/ci.yml:578`). A local one-CPU run now fails explicitly,
which is one of the remedies Depak requested.

Compared with `a0b070deb`, the storm function only gains this precondition and
the MSI-clear assertion. Its unyielding ISR loop remains
(`test_harness.rs:31530-31535`), as do 50 byte-identical inferences and the
32-event bound (`test_harness.rs:31584-31595`), bounded quarantine wait
(`test_harness.rs:31609-31614`), ten post-quarantine inferences
(`test_harness.rs:31618-31622`), at least 1,000 storm passes
(`test_harness.rs:31628-31630`), and bus-master/mask/page/allocation/recovery
checks (`test_harness.rs:31633-31659`). No timeout, iteration count or budget
was relaxed. `hda_logic.rs`, including the three-fruitless-pass quarantine
logic at `hda_logic.rs:1149-1166`, is unchanged from the original reviewed head.
This resolves the CPU-precondition note; it does not add a fresh runtime proof.

RAG health at `http://127.0.0.1:8404/health` refused the connection; used direct
reads and exact-symbol searches. No QEMU, kernel build, close-gate or disk
reclaim was run for this docs-only relay. MSI/IDT and storm-cell conclusions
are source inspection; the host-test and width-guard negative-control results
above were independently run.

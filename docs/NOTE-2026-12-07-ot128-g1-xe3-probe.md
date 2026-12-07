<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-128 G1, the Xe3 identify-only probe (plan)

**Status:** the plan for G1 (`docs/THINK-2026-12-04-arthur-on-the-gpu.md` §6; the G0 THINK
`docs/THINK-2026-12-07-ot128-g0-xe3.md` §2, cleared by relay 704). Branch `claude/ot128-g1-xe3-probe`. No code yet.
The runbook for the run is `docs/runbook-baremetal-zenbook-s14.md` (photos are the evidence; there is no serial port).

## What G1 is for

G1 reads what the later rungs need to know about the Zenbook's GPU, and changes nothing. The GPU stays the firmware's,
and the GOP console keeps scanning out exactly as today (trap X14). The model for it is the BE211 identity probe
(OT-131 item 1, `drivers/net/iwl/mod.rs`), which already rode a Zenbook run the same way.

| What it records | Why a later rung needs it |
|---|---|
| The function at `00:02.0`: vendor and device (`8086:B0A0` expected), revision, class, subsystem | That the part is the Panther Lake `ptl_desc` part G0 planned for (G0 §1) |
| BAR0 (GTTMMADR: MMIO and GGTT) and BAR2 (the aperture): addresses, sizes, 64-bit or not | G3 maps BAR0, and `xe` needs at least 16 MiB there (`xe_mmio.c:114`) |
| PCI COMMAND (memory decode, bus master) and the power state (PMCSR) | Whether firmware left the GPU awake and decoding |
| `GMD_ID` for the primary GT (`0xd8c`) and the media GT (`0x380000 + 0xd8c`), raw and decoded (arch, release, revision) | The real IP version, not the table's (`xe_pci.c:615`-`:680` reads exactly these two, before any GT setup, without forcewake). It also tells the two GTs' MMIO bases apart (trap X8). |
| `FORCEWAKE_ACK_GT` (`0x130044`) | Whether the GT is awake as firmware left it. G3a must take forcewake itself (trap X5); this is only a reading. |
| `GGC` (`0x108040`): GGMS (GTT size; `xe` expects `0x3`, 8 MiB) and GMS (stolen size) | G3a builds the GGTT in it (`xe_ttm_stolen_mgr.c:112`-`:140`) |
| `DSMBASE` (`0x1080C0`, two 32-bit reads) | Where the stolen region starts, for G3a and for the VT-d domain in G2 |

**DMAR facts come from OT-132, not G1.** OT-132's `vtd=preflight` mode (in flight; design
`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`, line 448, the preflight) prints:
- every DMAR unit and its scope;
- every RMRR, with its range and scope;
- the GOP framebuffer's range, and whether identity covers it.

G2 needs exactly that. G0 §2 asked whether the iGPU has a graphics-dedicated unit, and where its RMRR is. The G1 run
boots that mode when OT-132 has landed. Until then, G1 adds no DMAR parsing of its own: there would be two readers of
the same table.

## What G1 touches, exactly

- **PCI config space of `00:02.0`, reads only:** IDs, revision, class, COMMAND, BAR0/BAR2 (and the upper halves),
  subsystem, and the power-management capability (by walking the capability list).
- **No BAR sizing.** Sizing writes all-ones to a BAR, and that would move the live framebuffer's BAR under the GOP
  console. The size is taken from the address alignment only where it is unambiguous, and otherwise left `unknown`.
- **Never writes COMMAND.** This is unlike the BE211 probe, which sets memory decode briefly: this device is scanning
  out the console, so G1 doesn't touch it. If memory decode is off, G1 prints `decode=off` and skips every MMIO read.
- **Five 32-bit MMIO reads** through BAR0, each from a single 4 KiB page mapped uncacheable for the read and unmapped
  after: `GMD_ID`, the media `GMD_ID`, `FORCEWAKE_ACK_GT`, `GGC`, and `DSMBASE`'s two halves.
  - No MMIO write: no forcewake request, no GGTT, no reset.
  - Every read is printed with the absolute BAR offset, so the GT it belongs to is never ambiguous (X8).
- **Never sets bus mastering, never binds, never loads firmware.** The device can start no DMA because of G1.

## I-14 (fault containment)

- **(a) Locks:** G1 has no ISR and takes no governance lock. It runs once at boot, in the same place as the BE211
  probe.
- **(b) Liveness:** a bounded sequence of config and MMIO reads, with no wait and no loop on device state.
- **(c) DMA:** none. Bus mastering is never set, so the device can't start any DMA because of G1.

## Kill-switch and build

- **Feature `xe3-probe`, default off.** Off, the module isn't compiled.
- It may be built into the Zenbook bring-up image, as `iwl-be211-probe` is: it is read-only and binds nothing. It is
  not refused with `product`.
- **The product build check:** the product kernel without the feature is byte-identical to today's (the C0/T0b method:
  release builds, a fixed build ID, panic locations stripped).
- **The screen:** its `xe:` lines are kept and printed again just above the touchpad check, like `iwl:`'s, so one
  photo holds them.

## The QEMU scenario

q35 has no `8086:B0A0`. The scenario proves three things:
- **The absent path:** `xe: absent` and nothing else.
- **The read discipline, on a stand-in device** with BAR0 MMIO (the BE211 scenario's approach): QEMU's `-device VGA`
  or `bochs-display` at a known slot. G1's read routine runs against it, forced by a test-only device-ID override. It
  must:
  - leave COMMAND exactly as it was;
  - never set bus mastering;
  - read only the five offsets, which the override path records.
- **A control** feature that writes COMMAND once must FAIL `command_changed`.

QEMU's register values mean nothing and aren't checked.

## Failure modes on the Zenbook run (blind hardware)

Every line starts `xe:`.

| # | What goes wrong | How the photo tells us |
|---|---|---|
| F1 | No function at `00:02.0`, or not class `0x03` | `xe: absent slot=00:02.0`, plus the scan's display-class functions if any are elsewhere |
| F2 | A different device ID (another Panther Lake SKU) | The ID line shows it. Everything else is still read: G0's facts hold for the whole `INTEL_PTL_IDS` list (`pciids.h:882`). |
| F3 | Memory decode off | `decode=off`, and no MMIO line. That is a finding about firmware, not a failure. |
| F4 | The device is in D3 | `pmcsr_state=D3`. MMIO reads would return all-ones, so they are skipped with `reason=d3`. |
| F5 | An MMIO read returns `0xffffffff` | Printed raw, with `allones=1`. Usually power or decode; F3/F4's lines say which. |
| F6 | `GMD_ID` decodes to something other than 30.xx | Printed raw and decoded. G0's plan assumed `xe_pci.c`'s 30.00; a different release changes the descriptor G3 starts from. |
| F7 | The media `GMD_ID` reads 0 or all-ones | The media GT may be power-gated or fused off. Compute needs only the primary GT (G0 §6), so this is recorded, not a failure. |
| F8 | `GGC` GGMS isn't `0x3` | `xe` warns and gives up on stolen memory there (`xe_ttm_stolen_mgr.c:117`). G3a's GGTT plan changes. Printed raw. |
| F9 | BAR0 under 16 MiB, or 32-bit | The BAR line shows it. `xe` refuses a BAR0 under 16 MiB (`xe_mmio.c:114`). |
| F10 | The probe hangs | The last `xe:` line names the step: `xe: begin step=<name>` goes out before each MMIO read. |
| F11 | The console stops updating after G1 | It must not (X14). The photo after G1's lines shows the console still advancing, and the touchpad check after it. |

**Captured before it's needed:** the absolute offset with every read (X8), the raw value beside every decoded one, the
power state and COMMAND before any read, and the per-step `begin` lines (F10).

## Prior art

- **Trap mining** is G0's §3 bank. G1's rows are X5, X8 and X14, used above.
- **The read sequence is `xe`'s own early probe:** `read_gmdid` (`xe_pci.c:615`), `xe_mmio_probe_early`
  (`xe_mmio.c:102`) and the stolen-memory probe (`xe_ttm_stolen_mgr.c:105`). These are read for principle: the
  registers are facts, and no code is copied.
- The offsets come from `xe`'s register headers (`regs/xe_gt_regs.h:38`-`:47`, `:648`; `regs/xe_regs.h:35`-`:40`),
  read raw at Linux `292ac9b693fa`. Those headers are MIT, so under the Q7 answer they could be borrowed per file. G1
  needs only five offsets and four fields, so it writes them as constants and cites the lines.

## Review

Contained, read-only driver code with no SMP, no syscall and no DMA: GPT-6-Luna, high, cross-family. Its gate tier is
quick. Its acceptance is the Zenbook photo; the merge bar doesn't wait for it.

## Order

G1 can be written now. Its run waits for a Zenbook window. The same window can carry three boots:
1. C0's probe image (non-product), with `xe3-probe` added;
2. OT-132's `vtd=preflight` boot;
3. the normal image, for Arthur's split.

That one window answers C0, G1 and G2's DMAR question.

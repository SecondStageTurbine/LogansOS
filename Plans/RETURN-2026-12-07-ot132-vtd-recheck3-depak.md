<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 789 — OT-132 re-check 3: census, sweep line, notice, EHCI design change (Depak)

**MODEL:** DeepSeek. This is the re-check of my relay-761 notes (`Plans/RETURN-2026-12-07-ot132-impl-recheck2-depak.md`)
on Seat R's fix round, plus a second read of the EHCI design change in `175854cdd`.

- **Reviewed head:** `e6d3176f99d7b0539c4eca0e43cc12345ff236e5` on
  `claude/ot131-ot132-vtd-in-images` (the branch tip; no later commit).
- **Range:** `8d1ee1eea334e897daa1ea4b268c5cad8b8ee89a..e6d3176f9` (2 commits: `175854cdd`, `e6d3176f9`;
  13 files, +489−715).
- **Method:** read both commits and the head files below; ran the pure host suites at the head in a
  detached worktree (`/tmp/ot132-r3`):
  `cargo test -p dma-isolation-logic-tests --features vtd -p vtd-state-logic-tests -p ehci-logic-tests`
  — **13 + 66 + 19 = 98 passed, 0 failed**.
- **Not run:** no QEMU cell, no CI run, no hardware run. The QEMU statements below are code/assertion
  reads, not a gate. Semantic code search (`http://127.0.0.1:8404/health`) was unreachable; I used
  `git show`/grep/read.

## Verdict

| # | Check | Result |
|---|---|---|
| 1 | N2/N3: quiesce-failed policy text, census `domain=`, host case | **CLOSED** (two P3 doc/assumption notes) |
| 2 | N1: bridge as forwarding path, §4.5 C non-coverage, code/text match | **CLOSED** (one P3 wording note) |
| 3 | User notice true per named device class | **CLOSED** (P3 USB4 caveat) |
| 4 | §8 V1 lines, §7 VMD row | **CLOSED** (P3 string note) |
| 5 | `175854cdd` EHCI/companions design change: cost honest, revisit concrete | **OPEN (P3, honesty)** |

The relay-761 containment findings are closed: the quiesce-failed line no longer claims an identity
mapping, the bridge is no longer called a non-DMA function and the three limits of leaving it are
stated, the notice's network overclaim is corrected, V1 quotes what a no-DMAR boot prints, and the
VMD row separates "never written" (its disks) from the config-space BME clear. Nothing in either
commit adds a DMA reach. The one open item is a disclosure/revisit-condition gap in the EHCI design
change, not a containment change.

## 1. N2/N3 — CLOSED

**The printed policy text no longer claims a domain.** `Action::QuiesceFailed::line()` is now
`dma=quiesce-failed (not driven, bus mastering off, not counted as contained)`, with the reason in
the comment (`kernel/src/drivers/vtd_policy_logic.rs:108-112`). The word "identity" is gone on every
state, and the new host assertion pins it
(`tools/dma-isolation-logic-tests/src/lib.rs:234: assert!(!QuiesceFailed.line().contains("identity"))`).

**The census `domain=` reports what was read, not the class.** On a translated boot the per-function
`domain=` is the domain id in the context entry the unit walks (`kernel/src/drivers/iommu/mod.rs:1945-1964`);
on an untranslated boot the header is `untranslated_domain()` (`:1445-1456`, printed at `:1547-1553`),
which is `physical (translation off)` on `NotDriven`/`NoIommu`, `unknown (...)` on
`Unreadable`/`RemapFailed` and on the no-outcome refusing case. The `policy=` is refined by the same
observation (`:1458-1501`), so a failed controller in the identity domain prints
`domain=identity … policy=dma=quiesce-failed (not driven, …)`, and on a non-Remapping boot the
header's `domain=physical (translation off)` / `unknown (…)` sits over the same
`policy=dma=quiesce-failed (not driven, …)`. There is no contradiction left.

**The host case for a not-driven/untranslated unit is present.** `census_policy(Isolation::NotDriven,
Observed { seen: Seen::Untranslated, quiesce_failed: true, .. })` is asserted `Some(QuiesceFailed)`,
and the same test asserts the line has no "identity"
(`tools/dma-isolation-logic-tests/src/lib.rs:224-234`). The existing `Remapping` + `Identity` and
stuck-BME (`Uncontained`) cases are above it (`:212-223`). The three suites pass 98/98 at the head.

**Notes (P3, not the N2/N3 item).**
- Design §6's quiesce-failed row still reads
  `| any USB controller whose quiesce failed (§4.1) | identity; … | same, no domain | same |`
  (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:485`). The third column's "same" still reads as
  identity on `Unreadable`/`RemapFailed`, where there is no identity domain and the census prints
  `domain=unknown` (`iommu/mod.rs:1447-1453`). The code is right; the cell should say "no domain
  (unknown)" on the refusing column. The host table itself holds the *action* row
  `[QuiesceFailed, QuiesceFailed, QuiesceFailed]` (`tools/dma-isolation-logic-tests/src/lib.rs:37-40`).
- The untranslated header's `physical (translation off)` is proved for the VT-d paths (the units were
  read and proved off, or there is no unit). On an IVRS/AMD-Vi machine, or a DMAR in an image without
  `vtd`, `outcome()` is `None`, `refuses_all_dma()` is `None` on `NotDriven`, and
  `untranslated_domain()` falls through to "physical" (`iommu/mod.rs:1445-1456`) although no unit was
  read and firmware may have left AMD-Vi translating. That assumption predates this fix round; it is
  a note on the header's scope, not on the quiesce-failed line.

## 2. N1 — CLOSED

**A bridge is a forwarding path, not a non-DMA function.** §4.5 C now says exactly that and names the
two reasons it is left (clearing every bridge would cut the display/USB4 paths; each downstream
function is enumerated and swept on its own) (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:390-394`).
The sweep's per-function line says
`a bridge: forwards for the functions below it, each swept on its own`
(`kernel/src/drivers/dma_isolation.rs:289-297`), and the hold line says
`bridges whose downstream functions are each swept, and non-requesters` (`:214-215`). The old
"not a DMA driver's function" is gone for bridges; the remaining `not a DMA requester` is used for
memory controllers, SMBus and the IOMMU function (`:296`), which is accurate.

**The three non-coverage limits are stated.** `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:396-402`:
a downstream function whose own bit won't clear (prints `UNCONTAINED`, not contained at the bridge); a
function appearing behind a bridge after the sweep (no PCI hotplug today; hotplug must sweep first);
and tunnels behind a USB4 router (left with the router). The code matches the first two: the sweep
clears `Action::sweeps()` (`kernel/src/drivers/vtd_policy_logic.rs:121-131`), writes COMMAND as a
dword and reads it back (`kernel/src/drivers/dma_isolation.rs:301-318`), and `classify()` returns
`None` only for the deny-list (`vtd_policy_logic.rs:191-192`). There is no PCI hotplug path in the
kernel (the hotplug hits are USB-only, e.g. `usb/mod.rs:90,170-182`), so "no PCI hotplug" is true.
The bridge's BME is left as firmware set it, and a bridge that will not clear is not a sweep failure:
the sweep never writes it. The stuck downstream bit is named per function and counted in the hold line
(`dma_isolation.rs:214-223, 303-317`).

**P3 wording note.** The universal "every function below a bridge is … swept on its own" (design
`:393-394`) and "each swept on its own" (code `:294`) are too broad: display and USB4 functions below
a bridge are `AsFirmware` and are **left**, not swept (`vtd_policy_logic.rs:169`, sweep branch
`dma_isolation.rs:277-300`), and a nested downstream bridge is left too. The following sentence is
true ("an unbound downstream requester has its own bit cleared"). Say "every downstream function whose
action sweeps is swept on its own; display and USB4 are left as listed above." No containment change:
the bridge forwarding a deliberately-left display/USB4 is the §6 exception, already disclosed.

## 3. The user-facing notice — CLOSED

The notice is now
`… USB, physical network and audio DMA run in the fenced arena only; storage, graphics and
paravirtual (virtio) DMA are not isolated`
(`kernel/src/drivers/dma_isolation_logic.rs:211-214`). It prints only on the states where the arena
rule applies (`dma_isolation_logic.rs:155-163`, `dma_isolation.rs:70-96`). Checking each named class
on those states (`NoIommu`/`NotDriven`):

- **USB (driven host controllers):** `Class::UsbBound` is `ArenaOnly` (`vtd_policy_logic.rs:150`),
  xHCI takes that branch (`usb/xhci.rs:2931`), and its rings/buffers come from `dma_arena`
  (`usb/xhci.rs:613-614, 530`); EHCI's E1 path is the same (`usb/ehci.rs:418-436`). Unbound quiesced
  controllers are `Halted`/`Blocked` with BME off, quiesce-failed ones are `QuiesceFailed`, so none of
  those is presented as arena-running.
- **Physical network:** the product image builds `rtl8125-dma-without-iommu`
  (`tools/xtask/src/main.rs:9215-9222`), so `Class::Rtl8125 { opt_in: true }` is `ArenaOnly`
  (`vtd_policy_logic.rs:151`) and the driver fences every buffer (`net/rtl8125.rs:382, 427`). The
  BE211 has no driver (`iommu/mod.rs:1477-1479`); the census reports it `as-firmware-left`, not
  arena-running. Virtio-net is the paravirtual row and is now named as *not isolated*, so the old
  "network" overclaim is gone.
- **Audio:** `Class::Audio` is `ArenaOnly` (`vtd_policy_logic.rs:150`); HDA's mode is
  `ArenaOnlyNoIommu`/`ArenaOnlyNotDriven` and its buffers are fenced
  (`audio/hda.rs:386-410, 414-449`).
- **Storage, graphics, paravirtual:** all are `Physical` on `NoIommu`/`NotDriven`
  (`vtd_policy_logic.rs:155`), which is exactly "not isolated"; virtio is called out as paravirtual,
  not physical, and the design's §6 paravirtual exception is the reason (`DESIGN …:490`).

**P3 caveat.** A USB4 router (`0x0c0340`) is `Class::Usb4` → `AsFirmware` on every state
(`vtd_policy_logic.rs:146, 156, 169`), and §4.5 C now says its tunnels are left as firmware set them
(`DESIGN …:402`). If a reader takes the notice's "USB" to include a USB4 router, its tunnel DMA is
not "in the fenced arena only". The design treats USB4 as its own §6 row ("USB4 routers"), so I read
the notice's "USB" as the host controllers the kernel drives; the tunnel gap is named in §4.5 C but
not in the notice. Wording-only.

## 4. §8 V1 and §7's VMD row — CLOSED

**V1 quotes lines the boot really prints.** On a no-DMAR, no-IVRS, no-IOMMU-PCI boot with `vtd` built,
`dma_isolation::init` prints
`[ kernel ] dma: isolation=no-iommu notice=true dmar=false ivrs=false iommu_pci=false vtd_built=true`
(`kernel/src/drivers/dma_isolation.rs:53-62`; `Isolation::NoIommu.name()` is `no-iommu`,
`dma_isolation_logic.rs:170`), and `iommu::init` then returns at the isolation gate with
`[ kernel ] vtd: not started (isolation=no-iommu)`
(`kernel/src/drivers/iommu/mod.rs:1008-1015`). The order is `dma_isolation::init` then `iommu::init`
(`main.rs:782, 842`). V1's quote
`dma: isolation=no-iommu notice=true dmar=false …` then `vtd: not started (isolation=no-iommu)`
(`DESIGN …:636`) is the same pair, in the same order. No `reason=` is printed on this path, as V1's
parenthetical says.

**§7's VMD row is accurate.** The row now says "never written" means its disks, and that on a refusing
state the sweep clears only the VMD function's bus-mastering bit in config space, which is not a disk
write (`DESIGN …:546`). The VMD `8086:B06F` is class `0x0104`, which `classify()` maps to
`Unclaimed`/`Refuse` on a refusing state (`vtd_policy_logic.rs:191-196, 164-171`), so the sweep writes
its COMMAND as a dword with the STATUS half zero (`dma_isolation.rs:301-318`;
`pci.rs:1360-1371`), config space only. No block path runs: `block::init` returns before the PCI
storage scan on a refusing state (`block/mod.rs:793-809`), and VMD is not driven so the NVMe behind it
is not visible (`pci.rs:259-269`). "No disk write" holds.

**P3 note.** V1's damaged-DMAR clause (and §6's storage paragraph) say the line reads
`isolation=unreadable` (`DESIGN …:636, 519-520`), but `Isolation::Unreadable.name()` is
`tables-unreadable` (`dma_isolation_logic.rs:172`); §11's T18 already calls it "V1's
`tables-unreadable` line" (`DESIGN …:769`). The main V1 quote is correct; this secondary string is
not.

## 5. `175854cdd`'s EHCI design change — OPEN (P3, honesty)

**What is right.** The mechanism is stated: on a boot whose pre-`iommu::init` state is `Remapping`,
EHCI and the UHCI/OHCI functions are never driven "on any policy branch, the not-driven fallback
included" (`DESIGN …:163-175`); `withhold_ehci` clears and reads back BME in config space before
VT-d's first write (`iommu/mod.rs:2251-2294`, called at `main.rs:824` before `iommu::init` at `:842`),
and the EHCI driver never binds (`usb/ehci.rs:408-417`). The early register quiesce is honestly
retired, and the "what it rests on" paragraph is candid that the controller is not halted, handed off
or SMI-free in the pre-VT-d window (`DESIGN …:177-181`). The `usb_ehci_vtd_fallback` cell covers the
fallback: four functions withheld, no domain, `ehci_withheld=true`, nothing bound
(`test_harness.rs:51516-51591`).

**What it gives up is understated on two axes.**
1. **The condition.** `DESIGN …:183-184` says the cost is "USB 2.0 ports behind an EHCI on a machine
   that has both an EHCI and an IOMMU this kernel drives". The code withholds whenever the pre-init
   state is `Remapping` (`iommu/mod.rs:2257-2266`), i.e. any machine the table calls `Remapping`
   before init (a DMAR with `vtd` built, no IOMMU PCI function), and
   it keeps `EHCI_WITHHELD` true "whatever VT-d's outcome" (`DESIGN …:175`). So a DMAR machine whose
   init ends `NotDriven` — the `usb_ehci_vtd_fallback` case — also loses EHCI, although it has no
   driven IOMMU. The cost paragraph's "an IOMMU this kernel drives" excludes exactly that boot. The
   boot line repeats the overstatement: `ehci: N controller(s) not driven: VT-d is enabled on this
   boot` (`usb/ehci.rs:411-414`) is false on a `NotDriven` fallback, where VT-d was attempted but is
   not enabled.
2. **The scope.** The paragraph says "USB 2.0 ports behind an EHCI". `withheld_prog_if` matches
   `0x00` UHCI, `0x10` OHCI and `0x20` EHCI (`iommu/mod.rs:2245-2248`), and the withhold loop applies
   to *every* such function, companion or not (`:2280-2292`). A UHCI/OHCI companion serves USB 1.1
   ports, and a standalone UHCI/OHCI controller is withheld too. So the loss is all ports served by
   the EHCI/UHCI/OHCI functions (USB 2.0 and the companions' USB 1.1), not only USB 2.0 behind an
   EHCI.

**The revisit condition is concrete but incomplete.** `DESIGN …:193-195` names a trigger ("a target
with both an EHCI and a driven IOMMU") and the work (full Q1–Q5 for EHCI, handoff and SMI-off
required, before the deferred bind returns). That is a concrete plan for that case. It does not fire
for the fallback target — an EHCI plus a DMAR whose init ends `NotDriven` — which the code and the
`usb_ehci_vtd_fallback` cell also cost, and it does not mention a UHCI/OHCI-only machine. Add those
two triggers (or say "any target where VT-d is attempted, including a not-driven fallback, and any
target that needs USB 1.1"), and state the cost as "all ports served by EHCI/UHCI/OHCI on that boot".
That is a doc/boot-line correction; no containment claim changes.

**Concrete input:** `usb_ehci_vtd_fallback` (`test_harness.rs:51516-51591`): VT-d attempted,
`NotDriven`, four functions withheld (`domain=None`), `ehci_withheld=true`, EHCI binds 0. Read that
boot's design paragraph (`DESIGN …:183-187`) against its own cell and the fallback is the boot the
paragraph says no target has.

## Prior-art item — PASS

The design carries §11's prior-art table with sources, revisions, licences and dates
(`DESIGN …:735-746`: Linux Intel IOMMU and `pci-quirks.c`, FreeBSD Intel IOMMU, the VT-d 4.0 and xHCI
1.2 specifications, BUILD-V), and the trap table maps T7/T8/T16 to the quiesce read-backs and
T13/T18 to the order and refusal (`:748-769`). CP-77 (bus mastering after the DMA targets are fenced)
is the applicable pitfall bank entry (`DESIGN …:682-684`). The EHCI change's own
justification is the "what it rests on" paragraph, whose honesty is item 5 above; no prior-art section
is missing.

## What I did not run

No QEMU cell (`usb_ehci_vtd_fallback`, `vtd_quiesce_fail_*`, `vtd_sweep_unnamed`, etc.), no CI run and
no hardware run. The QEMU and boot-screen statements above are code/assertion reads. The host suites
were run at the exact head and passed 98/98; the PM/Janus should run the gate cells before merge.

## Bottom line

**Four of five closed; item 5 OPEN (P3, honesty).** The relay-761 N2/N3 line contradiction and N1
bridge wording are fixed in code and design, the notice's paravirtual-network overclaim is fixed, V1
quotes the real no-DMAR pair, and the VMD row separates config-space BME from disk writes accurately.
The remaining work is the EHCI design change's cost paragraph and revisit trigger: they cover only a
machine with a driven IOMMU and only USB 2.0, while the code also withholds on a `NotDriven` fallback
and withholds USB 1.1 companions/standalone UHCI/OHCI. That is a doc/boot-line correction, not a new
DMA reach; nothing in this range is cleared for merge on the strength of this review alone — the gate
cells still have to run.

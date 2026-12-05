<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 520: re-check of the BE211 arena design, revision 2 (#176, OT-131)

**Seat:** Depak (DeepSeek). **Date:** 2026-12-05. **Branch:** `codex/pr176-arena-rev2-depak`.
**Reviewed:** `docs/DESIGN-2026-12-05-be211-dma-arena.md` at PR #176 head
`98d8365d246e159750fd414ee24d58b3bacc1af5` (base `origin/main` `69e0284cd`). The dispatch's head moved
from `5640c999` to `98d8365d` while this relay was being read; the review below is of the **current**
text, including the new §5 step 3 branch and the `NotDriven`/`NoIommu` paragraph (lines 96 and
115–117) that are not in `5640c999`.
**Inputs:** the dispatch; relay 513's RETURN (`Plans/RETURN-2026-12-05-be211-arena-design-depak.md`);
`CLAUDE.md` I-14 and J.c.'s 2026-12-05 rule; `docs/OPEN-THREADS.md` OT-132;
`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md` at the same head (§2.4 and §6); the code at
`98d8365d`; PR #172's `dma_ledger_logic` and `ledger_tests` at `071870928`.
**Branch note:** the RETURN was first committed on base `69e0284cd`; it was rebased onto `e727e58b7`
(a `Plans`-only advance of `main`) before the final push. The reviewed doc is unchanged by that rebase.
No code was changed; the only artifact is this RETURN.

## Summary

| # | Relay-513 item | Verdict | Section |
|---|---|---|---|
| 1 | Separation (Wi-Fi ↔ USB/Ethernet) | **PASS** on the `Remapping` path; **qualified** on `NotDriven`/`NoIommu` | §3 |
| 2 | Bind order and failure disposition | **FAIL** | §5 |
| 3 | Bluetooth on the same module | **PASS** (qualified: not in `DID_WIFI`; bus mastering is not off, and the note says so) | §6 |
| 4 | R11 / R12 / R13 | **FAIL** (R12; R11 and R13 pass, with residuals) | §7 |
| 5 | Size and later growth | **PASS** (with residuals) | §1, §4 |
| 6 | No new invariant | **PASS** | §9 |

The revision closes most of relay 513: P1/P2/P3 on the `Remapping` path, the enable/state check, the
RMRR data gap, the size/growth/end-guard, and the no-new-invariant claim. The remaining load-bearing
gaps are the failure disposition at **step 0**, the unchecked **context/IOTLB invalidation** at step 7,
and **R12's segment check**. The new `NotDriven`/`NoIommu` branch is the right policy application, but
its text and failure table were not updated with it: the failure table still names `DID_WIFI` for steps
8/9+, and the paragraph calls the arena-only path "bounded by c1", which c1 is not.

## 1. Separation (relay 513 item 1) — PASS on `Remapping`, qualified on `NotDriven`/`NoIommu`

**P1 (USB is identity-mapped, not `DID_FENCE`) — closed.** §3 (lines 51–53) states the precondition
exactly: today xHCI is identity and reaches everything; with OT-132 it sits in `DID_FENCE`, which maps
only `dma_arena`, disjoint from `wifi_arena`. The code still matches: `drivers::usb::init()` at
`kernel/src/main.rs:814` runs before `drivers::iommu::init()` at `:842`; `xhci::bring_up` sets bus
mastering at `kernel/src/drivers/usb/xhci.rs:624`; `iommu::init` puts every enumerated function into
identity at `kernel/src/drivers/iommu/mod.rs:450-474`; `fence_connectivity()` has no production caller.
The dependency chain (§10, lines 182–183) puts OT-132 before the loader, so the claim is correctly
conditional. Sound.

**P2 (`DID_WIFI` maps only the arena) — closed.** §3 (lines 48–50) now says `DID_WIFI` maps the arena
**plus** the RMRRs whose DMAR scope names the Wi-Fi BDF, and §9 (lines 173–175) puts the negative
control outside `arena ∪ RMRRs`. That is the runtime-correct statement and fixes the relay-513
contradiction. Sound.

**P3 (a later sweep re-points the Wi-Fi sid) — closed on the `Remapping` path.** §3 (lines 59–62) and
§5 step 7 (line 100) remove the Wi-Fi sid from `connectivity_sids`; `iommu::init` put it there at
`kernel/src/drivers/iommu/mod.rs:452,469` because the BE211 is class 0x02, and `fence_connectivity()`
(`kernel/src/drivers/iommu/mod.rs:563-577`) is the only sweep. §3 also says OT-132 deletes its
production role. Sound.

**Qualification (new in `98d8365d`): the `NotDriven`/`NoIommu` path skips step 7, so it does not remove
the sid.** §5 line 96 says those states "skip steps 4, 5 and 7"; step 7 (line 100) is where the sid is
removed. §3 (lines 59–62) and §8 (line 159) still say unconditionally that the sid is removed at bind.
On `NotDriven` the units are `TES = 0`, so a later `fence_connectivity()` re-point has no translation
effect; on `NoIommu` there is no `STATE` and the function returns 0. It is therefore **not a live DMA
hole**, but the text is now false for the arena-only path. Scope those two statements to `Remapping`,
or remove the sid defensively on the arena-only path too. The same applies to §8 line 159's "the sid is
removed from `connectivity_sids`".

**Residual (all paths): the concurrent-sweep snapshot.** `fence_connectivity()` snapshots the list
under the state lock (`iommu/mod.rs:564-570`), drops it, and re-locks per sid in `fence_source_id`
(`:531-556`). A sweep that snapshots before the `Remapping` bind's removal can still re-point the Wi-Fi
to `DID_FENCE` over `dma_arena`. There is no production caller today, and OT-132 deletes the role; if
the gate keeps it, call it before the Wi-Fi bind or do the re-point and removal under one lock. Not a
new production hole.

## 2. Bind order and failure disposition (relay 513 item 2) — FAIL

The revision adds exactly what relay 513 asked for: step 0 clears bus mastering with a read-back
(line 93); step 3 checks the isolation state and `iommu::enabled()` (line 96); there is a per-step
failure table (lines 107–113). The shape is right. Three dispositions are still not sound.

**2a. The step-0 refusal is the one failure where bus mastering is not off.** Step 0 refuses when
"bus mastering didn't clear" (line 93). The failure table puts steps 0–5 in one row with
"off (step 0)" (line 109), and line 119 says "Every refusal leaves bus mastering off." The step-0
failure is precisely the case where that is false. Concrete input: firmware leaves `COMMAND.BM=1` on
the BE211 and the clear is ignored (or the function is wedged and reads all ones); the loader refuses
at step 0, but the card is still a bus master in the identity domain (or physical DMA if VT-d is off).
It can reach memory outside `wifi_arena`, and there is no domain to stop it. The table needs a
"step 0 failed" row: **device uncontained, bus mastering set/unknown**. The loader must attempt a
function-level reset (FLR) and re-read; if it still will not clear, it must report `uncontained` and
must not claim the I-14(c2) guarantee. A refusal is not a containment when the refusal condition is
"the device would not stop DMA-ing." A BM-stuck control (the `ot90_bme_stuck` shape, `pci.rs:965-980`)
gives this a discriminator.

**2b. Step 7's invalidation is not checked.** Step 7 says "re-point the sid; invalidate" (line 100),
and refuses only if "the domain build or re-point fails." The existing `repoint`
(`kernel/src/drivers/iommu/mod.rs:657-689`) writes the context entry, calls
`invalidate_context_global` (`:276-286`) and `invalidate_iotlb_global` (`:288-300`), and returns
`true`. Both invalidators break out of their spin on timeout and return `()`; `repoint` never checks
`CCMD.ICC` or `IOTLB.IVT`. Concrete input: a unit's `CCMD.ICC` stays set (or `IOTLB.IVT` does not
clear); the context write lands, `repoint` returns true, step 9 grants bus mastering, and the unit can
still use the cached identity context. The card then DMAs outside the arena while the design records
it as `DID_WIFI`. The Wi-Fi fence must return false if the invalidation does not complete (check
`CCMD.ICC == 0` and `IOTLB.IVT == 0`), and the failure table's row 7 must say the domain is not proven
until then. A host KAT for the completion predicate gives the QEMU gate a way to exercise it (a real
vIOMMU will not wedge `ICC` on demand).

**2c. The new `NotDriven`/`NoIommu` path is not in the failure table.** Line 96 skips steps 4, 5 and 7
for `NotDriven`/`NoIommu`; step 7 is the only place `DID_WIFI` is built. The failure table's rows 8
and 9+ (lines 112–113) still say the device is in `DID_WIFI`. On the arena-only path it is in
identity: a step-8 allocation failure, a step-9 grant/kick failure, or an ALIVE timeout leaves
identity, bus mastering off (before step 9) or cleared (on a take-down), arena reserved, **no domain**.
Concrete input: a `NotDriven` Zenbook, `wifi_arena::init` succeeds, an allocation at step 8 fails; the
table says `DID_WIFI`, but no domain exists, and an implementer following the table would print a
domain state that is not real. Add a `NotDriven`/`NoIommu` row (or a column) to the table: device
identity, BM off/cleared, arena reserved, no domain.

**2d. "Bounded by c1 alone" overclaims.** The new paragraph (line 116) says the card's "DMA is bounded
by the arena discipline (c1) alone." That is not what c1 is: the code's own honesty clause says
I-14(c1) does **not** contain a misbehaving device DMA-ing wherever it likes; the arena stops the
kernel handing a bad address **to** the device, not the device inventing one
(`kernel/src/drivers/dma_arena.rs:21-25`). The policy deliberately accepts the weaker guarantee on
`NotDriven`/`NoIommu`, and line 117 correctly says full I-14 is claimed only on `Remapping`; line 116
must say the same: "the driver's addresses are c1-bounded; the device itself is not hardware-contained
on this path, and the boot says so." As written, the paragraph reads as a containment claim the
policy does not make. This is the main new wording hole from `98d8365d`.

**2e. Policy application is otherwise sound.** The new step 3 branch follows J.c.'s 2026-12-05 rule:
`NotDriven`/`NoIommu` -> arena-only with the notice; `Unreadable`/`RemapFailed` -> refuse; `Remapping`
+ `iommu::enabled()` -> steps 4–7. The `RemapFailed` refusal is fail-closed and consistent with
OT-132 §2.4 at this head. No policy objection.

**2f. Residual: clearing BM does not drain in-flight writes.** Step 0 clears the bit and reads it back,
but a posted DMA already on the PCIe fabric can still complete before step 7. The RTL8125 bind has
the same shape (`rtl8125.rs:417-424`), while the xHCI design resets the controller after clearing BM.
The Wi-Fi loader should reset the function (or state why the probe/firmware has no in-flight DMA)
before granting bus mastering. Not a new policy change, but it belongs in the step-0 row's disposition.

## 3. Bluetooth (relay 513 item 3) — PASS, qualified

**Requester ID.** A VT-d requester ID is the BDF (`kernel/src/drivers/iommu/vtd_logic.rs:252-255`), so
two functions cannot share one unless they enumerate at the same BDF. §6 (lines 124–127) checks that at
runtime and refuses an alias. Sound.

**Its domain.** `pci::iommu_class` (`kernel/src/drivers/pci.rs:93-106`) returns `Substrate` for class
0x0D, and `iommu::init` pushes only `Connectivity` and `Display` into the lists
(`iommu/mod.rs:468-472`), so Bluetooth stays in identity. §6 (lines 123–125) says so. Sound.

**Qualification: the relay-513 item's "with bus mastering off" is not true, and the revision now says
so.** §6 says "whatever bus mastering firmware left"; §3 (lines 56–58) names Bluetooth among the
identity-domain functions that can reach the Wi-Fi buffers. That is the honest answer: Bluetooth is
**not** in `DID_WIFI`, but it can reach the Wi-Fi arena through identity until OT-132's blocked-domain
step. If the checklist requires BT's bus mastering off, this fails that half; as an answer to the 513
finding (no shared requester ID/RMRR, and BT not in the Wi-Fi domain), it passes because the design
stops asserting a state it does not create.

**Shared RMRR.** §6 (lines 130–133) maps a shared RMRR into `DID_WIFI` and says the Bluetooth driver's
future domain must map it too; the negative control is outside `arena ∪ RMRRs`. Sound.

**Residual: the BDF compare only catches a duplicate enumerated BDF.** A requester-ID alias that is
not a duplicate BDF (a hidden function behind a root-complex alias) would not be caught. The VT-d
source-id *is* the BDF, so this is a platform quirk rather than a normal path; state it or add a
device-scope check. Also, on the `NotDriven`/`NoIommu` path the Wi-Fi sid stays in
`connectivity_sids` (§2c), but Bluetooth is identity there anyway, so no new BT hole.

## 4. Traps (relay 513 item 4) — FAIL (R12; R11 and R13 pass)

**R11 — PASS for the 513 data gap.** `DmarInfo` still keeps RMRRs as bare `(base, limit)` pairs
(`kernel/src/acpi/dmar.rs:33`) and the parser still has only `rmrr_base_limit`
(`kernel/src/acpi/dmar_logic.rs:191-199`), so the 513 finding was right. The revision makes scope
parsing a prerequisite and refuses an unresolved scope, and never maps an unscoped/foreign RMRR
(§7 lines 137–144). That closes the data/refusal gap. **Residual:** it does not say to keep the RMRR
**segment** (`rmrr_segment` exists at `dmar_logic.rs:180-185` but `DmarInfo` drops it), nor to check
an RMRR's alignment or overlap with `wifi_arena`, `dma_arena`, `graphics_arena`, or governance/tensor
memory. A scoped RMRR that overlaps governance memory would be mapped into `DID_WIFI` by step 7, so
the Wi-Fi could write it — the same I-14(c) concern the Section 519 checklist raises. The loader rung
should refuse an RMRR that overlaps a non-Wi-Fi arena or governance memory, and state the rounding for
an unaligned base/limit.

**R12 — FAIL.** §5 line 97 says "the function's segment is 0, and the unit covering it is known"; §7
lines 145–150 say "require segment 0 and every unit TES = 1" and then "require the covering DRHD ...
TES = 1." `pci::Device` has no segment field (`kernel/src/drivers/pci.rs:50-62`) and
`pci::enumerate_all` scans only CF8/CFC, so **every function it can see is segment 0**; the only
explicit segment check is vacuous. `DmarInfo` keeps `drhd_bases`, `drhd_include_all`, and bare
`rmrrs` (`dmar.rs:26-33`); it drops `drhd_segment` (`dmar_logic.rs:153-158`) and `rmrr_segment`
(`:180-185`). Concrete input: a DMAR with DRHD A (segment 0, scope does **not** name `00:14.3`) and
DRHD B (segment 1, scope **does** name `00:14.3`). The loader parses scopes, finds B as the covering
unit, sees B's `TES = 1`, and proceeds. The segment-0 unit that actually owns the device's requester
does not cover it, so the device's DMA is not translated. The design must keep the segment with each
DRHD/RMRR scope and require the **covering DRHD's segment to equal the device's segment (0)**, not
just "the function's segment is 0"; refuse if the segment is unknown or nonzero. Also, the QEMU
negative control is a single-unit q35 `intel-iommu` with `INCLUDE_PCI_ALL`; it is not evidence for the
R12 selection/refusal. Add a hand-laid DMAR KAT for the scope/segment selection and a refusal
scenario. This is the R12 half of the 513 finding, and the text does not close it.

**R13 — PASS.** §7 lines 151–153 name the order and the disposition (bus mastering off, no domain, no
arena). `wifi_arena::init` follows the one-shot `graphics_arena::init`
(`kernel/src/drivers/graphics_arena.rs:213-233`), so the refusal is fail-closed. Sound.

## 5. Size (relay 513 item 5) — PASS, with residuals

The revision now sizes from the **one-queue parity** row: 8800 pages, order 14, 64 MiB
(§1 lines 23–30; §4 lines 77–81). The 512-buffer row is explicitly conditional and not used
(§1 lines 29–30), and the design says a rung whose peak exceeds the arena refuses at bind, with no
runtime growth. The 4 GiB end rule is moved into the allocator's span table (lines 73–75). The
`dma_ledger_logic` at PR #172 supports the numbers: `PARITY` (`:155-161`), `PARITY_16Q` (`:162-169`),
`SMALL_RX_CONDITIONAL` (`:170-181`), `rx_buffers()` (`:147-151`); `ledger_tests.rs:22-56` asserts
8800 / 9505 / 1082 and order 14 / 14 / 11; `ledger_tests.rs:91-124` covers the end-of-arena case.
Sound.

**Residual (a): the 16-queue row's "reference upper bound."** `PARITY_16Q.rx_buffers()` is
`8192 - 1 + 16 * 6 = 8287` (`dma_ledger_logic.rs:147-151,162-169`), i.e. **one** set of N−1 buffers plus
16 ring sets and 16 × 6 allocator extras. If each of the 16 RX queues posts its own N buffers, 9505 is
not an upper bound; the row is an upper bound only under the shared-pool model the note's §5 states.
The chosen one-queue parity row is unaffected, and a larger rung would refuse at the arena's page
count; but the "reference upper bound" label should be justified or dropped.

**Residual (b): order-14 availability.** The arena is reserved after `iommu::init` (line 77), when a
64 MiB contiguous block may no longer be free. Step 6 refuses (R13), so this is a feature risk, not a
containment hole; name it in the loader dispatch so a failed reservation is not mistaken for a code
bug.

**Residual (c): the fence bounds still cover the full block.** Registering `covered − 1` pages in the
span table (`graphics_arena.rs:213-233` pattern) makes `alloc_span` (`:290-299`) unable to hand out the
last page, which is the concrete 513 case. `wifi_arena::fence` should also validate against
`covered − 1` (the graphics `fence` uses the full `GFX_ARENA_LEN`, `:253-266`); otherwise a raw
`PhysAddr` in the last page can mint a witness. PR #172's `ring_logic::check_dma`
(`ring_logic.rs:52-63`) still refuses any buffer ending on the boundary, so the device encoding is
refused; narrowing the fence is defense in depth.

## 6. No new invariant (relay 513 item 6) — PASS

A third named arena with its own `DID_WIFI` is an instance of I-14(c1) (the witness type and `fence`
gate) and I-14(c2) (the translated domain maps that arena and the scoped RMRRs). §9 (lines 166–176)
says so; §4 (lines 70–72) repeats the ADR-045 signature obligation, and §4 (lines 83–87) states the
accounting as a loader-dispatch requirement, not an invariant. The new `NotDriven`/`NoIommu` path is
the existing c1-only relaxation J.c. decided, not a new rule; line 117 correctly limits full I-14 to
`Remapping`. Sound.

**Residual: §9(a)'s "the VT-d state lock is already a leaf" is not true today.** `fence_source_id`
holds `STATE` (`iommu/mod.rs:531-556`) while `build_translated_domain` (`:175-195`) allocates frames
through `alloc_zeroed_frame` (`:113-120`) and `map_4k` (`:197-227`); `with_frame_alloc` disables
interrupts (`kernel/src/mm/mod.rs:461`). The Wi-Fi's 64 MiB domain makes that hold much longer than the
existing 128-page fence. Build the domain outside the lock (then re-check the state) or state the lock
order; this is a liveness/lock-order claim, not a new invariant.

## The dispatch's five additions: does each open a new containment hole?

| Addition | New containment hole? | Why |
|---|---|---|
| The bind order (step 0, step 3 branch, failure table) | **YES** | Step-0 refusal can leave bus mastering set (2a); step-7 invalidation can time out undetected (2b); the new `NotDriven`/`NoIommu` path's table rows 8/9+ still say `DID_WIFI` with no domain (2c); "bounded by c1 alone" overclaims (2d). |
| The BDF-alias refusal | **NO** | A VT-d requester ID is the BDF (`vtd_logic.rs:252-255`); the same-BDF check is the right runtime refusal. Residual: a hidden requester-ID alias that is not a duplicate BDF is not caught. |
| The 4 GiB guard | **NO** | The allocator/span-table fix closes the concrete `alloc_span` case; `check_dma` is the backstop. Residual: narrow the `fence` bounds too (5c). |
| The order-14 sizing | **NO** | The one-queue parity row (8800 pages) is the justified number; a larger rung refuses at the arena's page count. Residual: the 16-queue "upper bound" needs the shared-pool assumption (5a), and order-14 availability is a feature risk (5b). |
| Removing the Wi-Fi sid from `connectivity_sids` | **NO on `Remapping`; text issue on `NotDriven`/`NoIommu`** | Step 7 removes it on the domain path. The new step 3 skips step 7 on the arena-only path, so §3/§8's unconditional "the sid is removed" is false; on `NotDriven` the units are `TES = 0` and on `NoIommu` there is no `STATE`, so there is no live re-point. Scope the text or remove it defensively. |

The new `NotDriven`/`NoIommu` branch itself is **sound policy** (it follows J.c.'s rule and the
`RemapFailed` refusal is fail-closed). Its problems are the three text/table holes above, not the state
selection.

## What the loader rung must add before code

1. **Step-0 failure disposition:** on a failed BM clear, attempt an FLR and re-read; if it still will
   not clear, report `uncontained` and do not claim I-14(c2). Add a BM-stuck control.
2. **Invalidation completion:** make the Wi-Fi fence (and `repoint`) return false when `CCMD.ICC` or
   `IOTLB.IVT` does not clear; add it to the failure table; do not grant BM until confirmed.
3. **`NotDriven`/`NoIommu` table rows:** device identity, BM off before step 9 / cleared on a
   take-down, arena reserved, no domain. Update rows 8/9+ so they do not say `DID_WIFI` on that path.
4. **Scope the sid-removal text** to `Remapping`, or remove the Wi-Fi sid on the arena-only path too.
5. **c1 wording:** "the driver's addresses are c1-bounded; the device is not hardware-contained on
   `NotDriven`/`NoIommu`; the notice says so."
6. **R12:** retain `drhd_segment`/`rmrr_segment` in `DmarInfo`; require the covering DRHD's segment to
   equal the device's segment (0), its scope to name the BDF or `INCLUDE_PCI_ALL`, and its
   `GSTS.TES = 1`; refuse unknown/nonzero. Add the hand-laid DMAR KAT and the refusal scenario.
7. **R11:** retain the RMRR segment with its scope; refuse a foreign/unresolved scope; check the
   RMRR's alignment and its overlap with `wifi_arena`, `dma_arena`, `graphics_arena`, and
   governance/tensor memory.
8. **Size residuals:** justify or drop the 16-queue "upper bound"; name the order-14 availability risk;
   narrow `wifi_arena::fence` to `covered − 1` if the allocator withholds the last page.
9. **Lock order:** build the 64 MiB domain outside the VT-d state lock (or state the lock order);
   §9(a)'s "already a leaf" is not true of `fence_source_id` today.

## Scope

Docs-only review. No code, test, kernel or QEMU change; the branch adds only this RETURN, so the
push-CI paths-ignore for `Plans/**` applies and no gate is claimed. The design's recommendation to
build option B now and C at consolidation is still the right shape once the four items above (step-0,
invalidation, R12, the `NotDriven` table/text) are closed.

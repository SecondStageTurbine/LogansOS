<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 513: containment read of the BE211 DMA arena and VT-d domain (#176, OT-131)

**This is the containment read of the BE211 DMA-arena and VT-d-domain design.**

**Seat:** Depak (DeepSeek). **Date:** 2026-12-05. **Branch:** `codex/be211-arena-design-depak`.
**Reviewed:** `docs/DESIGN-2026-12-05-be211-dma-arena.md` at PR #176 head
`6e89f1d94b4b03751ccb370e4480633bfc048f6b` (base `origin/main` `34b0b550d`; the head commit is
"design note: correct the RMRR mapping claim and the accounting claim", so the text read here is the corrected one).
**Inputs:** the dispatch; `CLAUDE.md` I-14; `docs/ADR-045-phase-7.5-fenced-dma-arena.md`;
`docs/ADR-050-phase-7.5-vtd-iommu.md`; `docs/ADR-076-scanout-dma-fence.md`; ADR-077 amendment 5;
`kernel/src/drivers/{dma_arena,dma_arena_logic,graphics_arena}.rs`; `kernel/src/drivers/iommu/{mod,vtd_logic}.rs`;
`kernel/src/acpi/{dmar,dmar_logic}.rs`; `kernel/src/drivers/{pci,usb/xhci,net/rtl8125,net/rtl8125_logic}.rs`;
`kernel/src/main.rs`; PR #172's `docs/NOTE-2026-12-05-be211-groundwork.md` and
`kernel/src/drivers/net/iwl/dma_ledger_logic.rs`; and
`Plans/RETURN-2026-12-05-pr172-be211-review-jarvis.md`.

This is a read of the design text against the code it names. No code was changed; the only artifact is this RETURN.

## Summary

| # | Item | Verdict |
|---|---|---|
| 1 | Separation (Wi-Fi ↔ USB/Ethernet) | **FAIL** |
| 2 | Bind order and failure disposition | **FAIL** |
| 3 | Bluetooth E376 sharing a requester ID or RMRR | **FAIL** |
| 4 | The three traps R11/R12/R13 | **FAIL** (R11, R12; R13 passes) |
| 5 | 8 MiB sizing and later growth | **FAIL** |
| 6 | No new invariant | **PASS** |

The core choice (option B, a third named arena over a disjoint buddy block with its own `DID_WIFI` translated
domain) is the right shape and follows the graphics precedent. The failures are all in the *edges*: what the
existing boot order actually leaves in the identity domain, what the design's own RMRR injection does to the
"only the arena" claim, what happens on a failed step, and whether the RMRR-capture and read-back
discriminators can actually observe what they claim to. Those edges are exactly where a containment design is
load-bearing, so they should be closed in the text before the loader rung is dispatched.

## 1. Separation — FAIL

The card-to-others direction is sound *at the domain level*: `DID_WIFI` maps only the Wi-Fi arena, so an errant
Wi-Fi DMA outside it faults (assuming R11's RMRR additions, below). The others-to-card direction is **not** a
property of the design as written, and three concrete paths cross:

**P1 — USB is in the identity domain, not `DID_FENCE` (pre-existing production order).** The design's §1 says
"Every connectivity device then shares one VT-d fence domain (`DID_FENCE`)" (`docs/DESIGN-...:11-13`) and its
option table says cross-device reach is "none: each domain maps only its arena" (`:33`). That is not the
current boot. `drivers::usb::init()` runs at `kernel/src/main.rs:814`, **before** `drivers::iommu::init()` at
`:842`; `xhci::bring_up` sets Bus Master Enable at `kernel/src/drivers/usb/xhci.rs:624`. `iommu::init()` then
places every enumerated device, xHCI included, into the identity domain (`iommu/mod.rs:455-474`), and no later
path re-fences xHCI. `fence_connectivity()` (`iommu/mod.rs:563-577`) has **no production caller** — it is
referenced only in its own definition and a doc comment. The identity domain maps the whole 512 GiB
(`iommu/mod.rs:149-166`), including the Wi-Fi arena. So the xHCI controller can reach the Wi-Fi buffers today.
Concrete input: build the Zenbook image with `vtd` + `usb-host`; after boot, the xHCI context entry's DID is
`1` (identity), not `2` (`DID_FENCE`). The design must either (a) move the xHCI bring-up after `iommu::init()`
and fence it, or (b) state that "USB cannot reach the Wi-Fi buffers" is not true yet and name the follow-up.
The RTL8125 is fenced by its own `bind_containment` after `iommu::init()` (`main.rs:849`), so the Ethernet half
of the claim is currently the only half that holds.

**P2 — R11's RMRR identity-map widens `DID_WIFI` beyond the arena.** §3 says the domain "maps only the Wi-Fi
arena" (`:61-62`) and §4(c2) repeats "`DID_WIFI` maps only the Wi-Fi arena" (`:91`), but §5 R11 says the loader
"identity-maps [the RMRRs whose device scope names the Wi-Fi BDF] into `DID_WIFI`" (`:108-109`). A meaningful RMRR
is outside the arena by definition (it is firmware-reserved ME/radio memory), so after R11 `DID_WIFI` maps
`arena ∪ RMRRs`. That is the right runtime action — Linux does it — but the design must say so and stop claiming
"only the arena." The negative "outside the arena" control at `:125-127` must then probe an address outside
`arena ∪ RMRRs`, or a fault at an RMRR address will not fire and the test will look green for the wrong reason.

**P3 — a future `fence_connectivity()` re-points the Wi-Fi's own SID into `DID_FENCE`.** The BE211 is a network
class device (`cls 028000` in the probe's own example, groundwork note §1), so `pci::iommu_class` classifies it
`Connectivity` (`kernel/src/drivers/pci.rs:100-101`) and `iommu::init()` pushes its SID into
`connectivity_sids` (`iommu/mod.rs:469`). `fence_connectivity()` repoints every SID in that list to
`DID_FENCE` (`:563-577`). The design adds `fence_wifi_source_id` but never removes the Wi-Fi SID from
`connectivity_sids`, and the bind order does not state the relationship to `fence_connectivity()`. If a future
boot path calls `fence_connectivity()` after the Wi-Fi bind, the last writer wins: the Wi-Fi is re-pointed to
`DID_FENCE` over `dma_arena`, and its first firmware DMA (none of its buffers are in `dma_arena`) faults.
Concrete input: boot with a `fence_connectivity()` call inserted after the Wi-Fi bind; the Wi-Fi SID's context
entry is `DID=2` over `dma_arena`, not `DID=4` over `wifi_arena`.

## 2. Bind order and failure disposition — FAIL

The listed order (`:66-75`: probe verdict → arena → domain switch → fenced allocations → bus mastering + kick →
free boot image/IML to the arena) is the right *shape*, but it assumes rather than establishes its first
precondition.

**No window claim is not enforced.** CP-77 says "no bus mastering before the DMA targets are fenced" (`:66`), but
the design never clears Bus Master Enable. The probe reads and restores COMMAND (groundwork note §1: "At most two
config writes … COMMAND … written back") and "never sets" bus mastering; it does not clear it. A UEFI network
stack can leave it set. Until step 3 the function is in the identity domain (or, if VT-d is off, physical DMA
entirely), and an already-mastering card can DMA anywhere in that window. Concrete input: firmware leaves
`COMMAND.BM=1`; the card is identity-domained between step 1 and step 3; an errant descriptor in that window
reaches memory outside `wifi_arena`. The RTL8125 already has the correct pattern to copy: `bind_containment`
writes `bind_command(command)`, which clears `PCI_COMMAND_BUS_MASTER` "whatever firmware left" and grants it
separately (`kernel/src/drivers/net/rtl8125.rs:417-420`, `kernel/src/drivers/net/rtl8125_logic.rs:888-897`;
grant at `rtl8125.rs:428-435`). The Wi-Fi bind needs the same step 0: read COMMAND, write it with BM clear, read
back, and refuse if it did not clear.

**The "copy of `fence_graphics_source_id`" does not implement the stated "VT-d isn't up ⇒ refuse."** The
graphics function checks only that `STATE` exists (`iommu/mod.rs:587-591`), and `iommu::init` creates `STATE`
even when no unit reached TES (`:494-511`). So a literal copy would build the domain and return true on a
VT-d-present-but-not-translating boot. The RTL8125's `vtd_fence` checks `iommu::enabled()` first
(`rtl8125.rs:399-405`); the Wi-Fi path must do the same. Concrete input: boot where `enable_unit` returned false
on every unit (`any_enabled == false`); the literal copy writes the context entry and returns true, but the card's
DMA is physical.

**The failure disposition is not written.** The design says "On failure, refuse" for the arena (`:69`), "refuse"
for the domain (`:70-71`), and §4(b) says "Every failure … ends with the driver refusing or the device taken
down" (`:86-88`), but the dispatch's question — what happens to the **domain** and the **arena** on each
failure, and is any reachable memory returned to general use too early — is not answered per step. The safe
disposition is not obvious from the text, and the text's "8 MiB … leaves the general pool for as long as the
driver runs" (`:93`) suggests the arena could be released when the driver stops, which is the early-return
hazard if `DID_WIFI` still maps it. The loader needs a named table, at minimum:

| Failed step | Device / domain | Arena | Early return? |
|---|---|---|---|
| 1 probe verdict | identity; BM must be off (step 0) | not reserved | none |
| 2 `wifi_arena::init` | identity; BM off | not reserved | none |
| 3 `fence_wifi_source_id` | identity or `DID_WIFI`; BM off (never granted yet) | **reserved; never freed while `DID_WIFI` maps it** | none |
| 4 ledger allocation | `DID_WIFI`; BM off | reserved; partial spans returned to the arena (not the buddy) | none |
| 5 context/kick/grant | `DID_WIFI`; take the device down (clear BM) | reserved | none |

`wifi_arena::init` follows `graphics_arena::init` (`graphics_arena.rs:213-231`), which is one-shot and has no
release. That is the right invariant — the arena is a boot-time fact — but it must be stated, because "refuse"
alone does not tell an implementer not to free it on the failure path.

## 3. Bluetooth E376 — FAIL

The design says E376 is "a separate requester (fact-check correction 1)" and "stays in the identity domain with
bus mastering off … It is never added to `DID_WIFI`" (`:77-79`). The fact is correct; the design does not turn it
into a check or answer the shared-RMRR case the dispatch asks about.

**Requester ID.** A VT-d requester ID is the BDF (`vtd_logic::source_id` = `(bus<<8)|(device<<3)|function`,
`vtd_logic.rs:252-255`). Two distinct PCI functions cannot share one: the function number is part of the ID. So
the answer is "no, not if the two enumerated BDFs differ" — but the design asserts that from a citation rather
than a runtime comparison. Add: the loader reads both BDFs (Wi-Fi E340, BT E376) and refuses to switch the
Wi-Fi if they are equal (a firmware alias would put BT in `DID_WIFI` and contradict "never added"). Concrete
input: a platform that exposes both functions at the same devfn; the design has no refusal path.

**RMRR.** This is the case that can genuinely be shared. An RMRR's device scope can name a range of buses and
paths covering both CNVi functions (or the whole `00:14.x` root port). Then: the Wi-Fi domain must map that
RMRR range (R11), and the BT's eventual translated domain must map the same range or its firmware faults. The
design says "never added to `DID_WIFI`" but does not say what a shared RMRR means: the range is firmware-reserved
for both functions, so it is legitimately in both domains, and the negative control must exclude it. It also
doesn't say what happens to BT if it is moved out of identity later. Concrete input: one DMAR RMRR whose device
scope covers `00:14.3` and E376; identity-mapping it only into `DID_WIFI` is correct for Wi-Fi, but BT's later
domain must repeat it, and the RMRR is now a shared range that the "only its own buffers" wording does not
describe.

**The "identity domain" claim is also not guaranteed by the classifier.** If E376 enumerates as a network-class
function, `pci::iommu_class` puts it in `connectivity_sids` (`pci.rs:100-101`, `iommu/mod.rs:469`), and a
`fence_connectivity()` call moves it to `DID_FENCE`, not identity. `DID_FENCE` is still out of `DID_WIFI`, so the
containment requirement ("stays out of the Wi-Fi domain") holds — but the design's stated *domain* does not.
State the actual domain E376 lands in, or exclude it explicitly.

## 4. The three traps — FAIL (R11, R12; R13 PASS)

**R11 (RMRR for the Wi-Fi function) — FAIL.** The action ("print the RMRRs whose device scope names the Wi-Fi
BDF, and identity-maps them into `DID_WIFI`", `:108-109`) is the right runtime behavior, but the design does not
have the data to do it and does not say "refuse" when it cannot. `dmar_logic::rmrr_base_limit` extracts only
`(base, limit)` (`kernel/src/acpi/dmar_logic.rs:191-199`); `DmarInfo` stores
`rmrrs: Vec<(u64, u64)>` (`kernel/src/acpi/dmar.rs:33`) with **no device scope**. The DRHD device scope is not
parsed either (only `drhd_segment` at `dmar_logic.rs:153` and `drhd_include_pci_all`; `iommu::init` ignores both).
So the loader cannot tell "the RMRR for 00:14.3" from "the RMRR for another device." Concrete input: a DMAR with
two RMRRs, one scoped to `00:14.3` and one to `00:16.0` (ME); `DmarInfo` gives the loader two anonymous
`(base, limit)` pairs. Mapping both into `DID_WIFI` exposes the ME's reserved range to the Wi-Fi card; mapping
neither faults the Wi-Fi firmware. The design's discriminator (a VT-d fault after the switch) is a *symptom*
that only fires after the firmware has already faulted — not a capture. The loader rung must first extend
`dmar_logic`/`DmarInfo` to parse the RMRR (and DRHD) device-scope entries, then map only the scopes naming the
Wi-Fi BDF, and **refuse with a named line** when a scope cannot be resolved. The design should say that, and
the QEMU/negative control must probe outside `arena ∪ RMRRs`.

**R12 (the function under a unit we don't drive) — FAIL.** The premise is already not quite the code: `iommu::init`
programs the **same** root table into every unit (`iommu/mod.rs:486-492` calls `enable_unit(unit,
root_table_phys)` for all), so "the one translation was enabled on" is not a thing; there are as many driven
units as DMAR lists. The real failure cases are: a unit whose `enable_unit` returned false (TES=0), a unit in a
different PCI segment (the code ignores `drhd_segment`), or a device not enumerated. The proposed discriminator —
"`fence_wifi_source_id` reads back the context entry and refuses on a mismatch" (`:112`) — cannot see any of
them. `repoint` writes the context entry into the shared root table and returns true unconditionally in the
normal path (`iommu/mod.rs:657-689`); reading it back reads the memory we just wrote, so it always matches.
Concrete input: a DMAR with a second DRHD/segment covering `00:14.3`, or a unit whose SRTP/TES never set;
`repoint` writes, the read-back matches, `fence_wifi_source_id` returns true, and the function's DMA is physical
or walked by a different unit. The discriminator must be hardware/scope based, not a memory read-back: per-unit
`GSTS.TES` for the unit that covers the BDF, the DRHD segment match, and a DRHD device scope (or
`INCLUDE_PCI_ALL`) that names the function — refusing if any is unknown. The design's QEMU stand-in fault is the
right *gate* evidence, but it is a test, not the runtime refusal the trap asks for.

**R13 (late reservation fails from fragmentation) — PASS.** The refusal line names the order (`:113-115`), the
fix is an earlier reservation, and the arena is a one-shot boot-time fact. One addition: the refusal should also
state that the device is left BM-off and no domain/arena exists, so the failure is visibly fail-closed.

## 5. Size — FAIL

The design takes the ledger's `first_rungs` table (`:15-20`) and rounds 1077 pages to order 11 (8 MiB). The
table is the right *source*, but the number is not final: Jarvis's review item 4
(`Plans/RETURN-2026-12-05-pr172-be211-review-jarvis.md`) records that `Config::SMALL_RX`'s 512-buffer count is
an unverified premise (firmware may reject a 512-entry completion ring), and that the 8192 parity total is not a
complete Linux peak because the fact-check records additional RX-pool allocator buffers. The design quotes
1077/8795 as if settled; it should carry the caveat and state the count the 8 MiB is actually sized for.

That said, the arithmetic has real headroom: 8 MiB = 2048 pages, and 1077 pages is the conditional peak, so a
reconciled count up to 2048 pages still fits (2047 if the block ends on a 4 GiB line). The failure is what
happens beyond it:

- **Parity does not fit.** `dma_ledger_logic::place` with the `PARITY` items (`dma_ledger_logic.rs:141-147`) and
  an 8 MiB arena returns `TooSmall { need_pages: 8795, have_pages: 2048 }`. "Parity (order 14) only if R5 fails
  on silicon" (`:52-53`) therefore cannot be a runtime switch: `wifi_arena::init` is one-shot (it follows
  `graphics_arena::init`, which refuses a second init and has no growth path). If R5 fails, the next boot must
  reserve order 14 (64 MiB) before the driver runs; the design should say that, and should say the boot must be
  re-provisioned rather than the driver retrying a larger arena.
- **A later rung that needs more than 8 MiB has no path.** Association adds a TX queue (`:22`) and the parity
  config is 8795 pages. The design should state the arena's maximum supported peak (2048 pages) and that a rung
  above it refuses at bind, with the order-14 boot as the only remedy until consolidation C.
- **The 4 GiB guard is a simulation, not the allocator.** `dma_ledger_logic::place` withholds the last page when
  the arena ends on a 4 GiB line (`dma_ledger_logic.rs:276-303`), but `wifi_arena::init` (copied from
  `graphics_arena::init`, `graphics_arena.rs:213-231`) has no such guard, and `wifi_arena::alloc_span` (copy of
  `graphics_arena.rs:290-306`) can hand out the last page. Concrete input: arena
  `[0xFFFF_FFFF_0000_0000 - 8 MiB, 0x1_0000_0000)`; `alloc_span(1)` returns offset 2047 pages; a 4 KiB buffer
  there ends exactly at 4 GiB and `ring_logic::check_dma` refuses it. The design's "withheld" guarantee is not
  implemented in the code that will allocate; the guard must live in `init` (reserve `covered - 1` when the
  block ends on the line) or in `alloc_span` (never return the last page), not only in the ledger simulation.

## 6. No new invariant — PASS

A third named arena with its own `DID_WIFI` is an **instance** of I-14(c1) (the witness type + `fence` gate) and
I-14(c2) (the translated domain mapping only that arena), not a new cross-cutting rule. The per-device domain is
the same mechanism ADR-050 established for connectivity and ADR-077 amendment 5 extended to graphics, with one
more domain id; the invariant ledger is unchanged, and the design says so (`:97-98`). Option C (per-device
arenas) would be the consolidation, and the design correctly defers it. The "each DMA-mastering device gets its
own arena + domain" pattern is a *design pattern*, not a new invariant; it becomes load-bearing only when C
formalizes it.

Two obligations belong to the same I-14 row and should not be lost:

- **The c1 single-gate seam.** The witness type is necessary, not sufficient. ADR-045's MAJOR-2 carry is exactly
  this: `DmaBuffer::physical_addr()` stays `pub`, so the system-wide property requires every Wi-Fi
  descriptor-programming function to take the Wi-Fi witness and never a raw `PhysAddr` (grep-assertable at the
  loader gate). The design's "a Wi-Fi buffer can't be handed to the USB path" (`:47-49`) is a type-level
  intention until that signature discipline is a gate obligation. This is not a new invariant; it is I-14(c1)'s
  existing obligation repeated for the new path.
- **The accounting claim.** The design now says the loader finds out how the graphics arena is accounted "and
  does the same, or says why it can't; this note doesn't claim either way" (`:93-96`). That is honest, but the
  visible precedent is thin: the graphics arena's `used_pages` has no caller outside the gate harness, and the
  `mem-quota` feature accounts process/tensor charges (`kernel/src/ai/tensor.rs`), not the buddy block the
  graphics/Wi-Fi arenas remove from the general pool. So "do the same" may be "nothing." The loader rung must
  either register the reservation with whatever the residency/quota path actually reads, or state that the
  8 MiB is simply unavailable to the buddy allocator and that is the accounting. This is a new cross-cutting
  *requirement*, not a new invariant — keep it out of I-14 and track it on the loader dispatch.

## What the loader rung must add before code

1. **Step 0:** clear `COMMAND.BUS_MASTER` at bind, read it back, refuse if it will not clear; grant only at step 5
   (the RTL8125 `bind_containment`/`grant_bus_master` pattern, `rtl8125.rs:417-435`,
   `rtl8125_logic.rs:888-897`).
2. **The per-step failure table** in §2, including "the arena is never freed while `DID_WIFI` maps it" and "the
   device is BM-off on every refusal."
3. **Parse DMAR device scopes and segments** (`dmar_logic` currently has only `rmrr_base_limit` and
   `drhd_segment`; `DmarInfo` has only bare `(base, limit)` RMRRs and `drhd_include_all`), then use them for R11
   and R12; refuse with a named line when a scope cannot be resolved.
4. **R12's runtime check** must be per-unit TES + segment + device scope, not a memory read-back; keep the
   stand-in hardware negative control as the gate.
5. **Exclude the Wi-Fi SID from `connectivity_sids`** and state the order against `fence_connectivity()`
   (`pci.rs:100-101`, `iommu/mod.rs:469,563-577`).
6. **Reconcile the ledger counts** before fixing the size; define the >2048-page growth path (order 14 at boot,
   no runtime growth) and implement the 4 GiB last-page guard in `wifi_arena::init`/`alloc_span`, not only in
   `place`.
7. **Fix or scope the xHCI identity gap** (`main.rs:814` vs `:842`, `xhci.rs:624`); until then, the "USB cannot
   reach the Wi-Fi buffers" claim is not true.
8. **BT:** read both BDFs, refuse an alias, and handle a shared RMRR in both the Wi-Fi and BT domains.

## Scope

Docs-only review. No code, no test, no kernel/QEMU change; the branch adds only this RETURN, so the push-CI
paths-ignore for `Plans/**` applies and no gate is claimed. The design is worth building on option B once the
eight items above are in the loader dispatch; none of them changes the recommendation to take B now and C at
consolidation.

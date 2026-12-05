<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 530: re-check of the BE211 arena design, revision 3 (#176, OT-131)

**Seat:** Depak (DeepSeek). **Date:** 2026-12-05. **Branch:** `codex/pr176-arena-recheck-depak`.
**Reviewed:** `docs/DESIGN-2026-12-05-be211-dma-arena.md`, revision 3, at the dispatch head
`5e926f5128a0179cb8b51183063473d9e00b608b` (base `origin/main` `effc4ccb0`; the dispatch at
`Plans/DISPATCH-2026-12-05-relays-529-530-pr176-rev-recheck.md`). While this relay was being read the
PR branch moved to `a4faca54e` ("OT-132 note: one review table for relays 519 and 520"); that commit
only moves the relay-520 row table out of arena §11 into OT-132 §12, and changes no arena-note text
outside §11. The substantive citations below are to `5e926f51`; the §11/§12 mapping is cited at both
heads.
**Inputs:** the dispatch; relay 520's RETURN (`Plans/RETURN-2026-12-05-pr176-arena-rev2-depak.md`);
relay 513's RETURN (`Plans/RETURN-2026-12-05-be211-arena-design-depak.md`); the arena note at
`5e926f51`; the OT-132 note (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`, revision 2) at the same
head and its §12 at `a4faca54e`; `CLAUDE.md` I-14 and J.c.'s 2026-12-05 rule; the code at `5e926f51`;
PR #172's `dma_ledger_logic`/`ledger_tests` at `071870928`.
**Branch note:** the RETURN is committed on `effc4ccb0`; no code is changed, so the `Plans/**`
paths-ignore applies and no gate is claimed.

## Summary

| # | Relay-520 item | Verdict | Section |
|---|---|---|---|
| 1 | Separation, and the `connectivity_sids` scoping | **CLOSED** | §1 |
| 2a | Step 0 can leave bus mastering on | **CLOSED** (FLR + uncontained row); FLR verification residual | §2a |
| 2b | Step 7's invalidation is not checked | **PARTLY CLOSED** — the check is added, but the "left not present" failure state is false after the new entry is written | §2b |
| 2c | No arena-only failure rows | **CLOSED** | §2c |
| 2d | "Bounded by c1 alone" overclaims | **CLOSED** | §2d |
| 2e | Policy application | **CLOSED** (unchanged, still sound) | §2e |
| 2f | Clearing BM does not drain in-flight DMA | **CLOSED** (FLR / idle-MAC quiesce, else refuse); no-FLR residual | §2f |
| 3 | Bluetooth | **CLOSED** (PASS stands; the alias/scope cases are now in arena §6) | §3 |
| 4 | R11 residual: segment, alignment, overlap | **CLOSED**; the `wifi_arena` half of the step-5 check is prospective (preflight covers it) | §4 |
| 4 | R12: the segment check is vacuous; no KAT | **CLOSED**; the KAT's expected *layer/state* needs naming | §4 |
| 5a | The 16-queue row is not a general upper bound | **CLOSED** | §5a |
| 5b | Order-14 availability is a feature risk | **CLOSED** | §5b |
| 5c | The fence covers the withheld page | **CLOSED**; say whether the withholding is conditional | §5c |
| 9 | The VT-d state lock is not a leaf | **CLOSED** | §9 |
| — | The new step 0 (FLR) and the "uncontained" row | **SOUND**; no new containment window; four text/order residuals | §10 |

The "Section" column is this RETURN's section; note sections are cited as "arena §n" or "OT-132 §n".

**Overall: the revision closes the relay-520 design findings.** The only substantive correction is
**2b's failure-state claim** (and the same claim in OT-132 §4.3, which the arena note delegates to).
The new `NotDriven`/`NoIommu` table, the uncontained row, the covering-DRHD selection, the sid removal
on every path, the `covered − 1` fence, and the 16-queue relabel are the right shapes. **No new
containment hole is opened.** The residuals below are text/order fixes for the loader rung, not
reasons to keep the design open.

## 1. Separation and the `connectivity_sids` scoping (relay 520 item 1) — CLOSED

The revision fixes the qualification precisely.

- **The sid is removed on every path, and at step 0.** §3 (lines 64–69) and §5 step 0 (line 103) say
  the Wi-Fi sid is removed from `connectivity_sids` at step 0, "arena-only included, under the VT-d
  state lock when `STATE` exists". Step 0 is **before** the step-3 branch, so the removal covers
  `Remapping`, `NotDriven`, `NoIommu`, and the `Unreadable`/`RemapFailed` refusal. That is the
  correct scoping: the old text said unconditionally "the sid is removed at bind", while step 7 (the
  only re-point) was skipped on the arena-only path.
- **The "when `STATE` exists" qualifier is exact in the code.** `connectivity_sids` is a field of
  `VtdState` (`kernel/src/drivers/iommu/mod.rs:102`), and `STATE` is
  `SwitchMutex<Option<VtdState>>` (`:108`). `iommu::init` sets `STATE` even when no unit enables
  (`:494-504`), so the list exists on `NotDriven` and the step-0 removal runs there; on `NoIommu`
  `iommu::init` never ran and there is no list (`:370`). The qualifier is not hiding a no-op.
- **The snapshot race is retired at the source.** OT-132 deletes `fence_connectivity()` (arena §3,
  lines 64–65; OT-132 §2), so there is no production list sweep to race. If the gate keeps it for its
  own scenario, arena §3 says it runs before any Wi-Fi bind; the gate is single-threaded, so the
  snapshot cannot straddle a bind. That is adequate for the gate-only role.
- **Residual (text):** "The only writer of the Wi-Fi context entry is the Wi-Fi bind" (line 68)
  ignores `iommu::init`'s initial identity entry and the gate's sweep. The intended meaning (no other
  writer *after* the bind) is clear from the preceding sentence, but the sentence should say it.

No hole: on `NotDriven` the units are `TES = 0` and on `NoIommu` there is no `STATE`, so the old
unconditional claim was never a live re-point; the revision makes the text true and removes the sid
defensively on the path that skips step 7.

## 2a. Step 0's bus-mastering refusal (relay 520 item 2a) — CLOSED

The revision adds exactly the disposition relay 520 asked for.

- §5 step 0 (line 103): read COMMAND, write it with bus mastering clear, read back; if it will not
  clear, issue an FLR when the function advertises one (PCIe DevCap), wait 100 ms, write and read
  back again; if bus mastering is still set (or there is no FLR and it will not clear), the state is
  **uncontained**.
- The uncontained state is in both failure tables (lines 125, 137) and is named explicitly (lines
  143–146): `wifi: UNCONTAINED: bus mastering would not clear (bdf, command=…)`, the boot never
  claims I-14(c2) for the function, and the arena is not reserved (step 0 runs before step 6). That
  is the honest answer: a refusal is not a containment when the refusal condition is "the device
  would not stop DMA-ing".
- The FLR is the right instrument: it resets the function's DMA state, and the 100 ms wait plus the
  re-read is the spec's FLR completion window. A function that reads all ones, or has no FLR and
  ignores the clear, is correctly left uncontained rather than wrongly reported as refused-and-off.
- The BM-stuck control relay 520 suggested (`ot90_bme_stuck`, `pci.rs:965-980`) is not named, but the
  row plus the printed `command=…` gives a discriminator. The loader dispatch should name the
  control.

The FLR-verification residual is in §10 (it belongs to the new step 0, not to 2a's disposition).

## 2b. Step 7's checked invalidation (relay 520 item 2b) — PARTLY CLOSED

The right mechanism is adopted, but the failure-state claim is wrong.

**What is now right.** §5 step 7 (line 110) builds `DID_WIFI` outside the VT-d state lock, then
re-checks the state under it and re-points with OT-132 §4.3's checked update: write P=0, invalidate
the context cache and IOTLB on **every** unit, write the new entry, invalidate again, and return
`Err` if any invalidation does not complete. That closes the live case from relay 520: a unit whose
invalidation times out no longer gets a granted bus master on the strength of a `repoint` that
returned true. The existing `repoint` (`iommu/mod.rs:657-689`) has exactly the defect (both
invalidators break out of their spin and return `()`), so the design change is the right one.

**What is still wrong — the "left not present" state.**

OT-132 §4.3 says: "On any timeout `repoint` returns `Err(unit, which)`: the entry is left **not
present** (step 1), so the device's DMA faults." Arena §5 step 7 (line 110), the `Remapping` failure
row (line 129), and the arena §11 row `2b` (at `5e926f51`; OT-132 §12 row `520-2b` at `a4faca54e`) repeat
it. That is false for a timeout **after** the new entry is written.

Concrete case: the first invalidation (after the P=0 write) completes; step 3 writes the new P=1
entry pointing at `DID_WIFI`; the second IOTLB invalidation times out on unit *k*. `repoint`
returns `Err`, but the context entry in memory is the new **present** `DID_WIFI` entry, and unit
*k*'s IOTLB may still hold identity translations. The bind refuses and bus mastering stays off
(step 0), so there is **no live DMA** — the containment conclusion survives. But the design's stated
failure state is not the state the sequence creates: an implementer retrying on "the entry is not
present" would trust a property that is not true, and a postmortem reading the failure table would
be told the card's DMA faults when it would in fact translate through `DID_WIFI` (with a possibly
stale IOTLB outside it).

**Fix (one of):**
1. On a step-4 timeout, clear P again and re-invalidate; if that also times out, record "entry
   present/unknown, IOTLB unconfirmed, bus mastering off, never grant". Split the failure row into
   "timeout before the new entry" (not present, DMA faults) and "timeout after" (present/unknown,
   unconfirmed IOTLB, BM off).
2. Or state that `repoint` performs the rollback-to-not-present on **every** timeout, and add the
   second-invalidation case to the KAT.

The host KAT for the completion predicate (OT-132 §9) should include both timeout positions, not
only "the helper returns timeout". This is the only piece of relay 520 that is not closed.

## 2c. The arena-only failure rows (relay 520 item 2c) — CLOSED

The second table (lines 133–141) is the right answer. On `NotDriven`/`NoIommu` steps 4, 5 and 7 do
not run, so there is never a domain; the table's rows now say "identity, or physical" and never
`DID_WIFI`:

- step 0 BM won't clear: set/unknown, not reserved;
- steps 0 (quiesce)–2: off, not reserved;
- step 6: off, not reserved;
- step 8: off, reserved, partial spans returned to the arena;
- step 9+: cleared, reserved.

That is consistent with the actual code path: `iommu::init` sets `STATE` even with no unit enabled,
so `NotDriven` can still have the identity domain and no `DID_WIFI`; `NoIommu` has neither. The
"no domain on any row" claim is correct.

**Residual (completeness):** neither table has a row for the step-3 `Unreadable`/`RemapFailed`
refusal, because that state is neither `Remapping` nor `NotDriven`. Step 3 and OT-132 §6 name the
disposition (refused, bus mastering off, no arena), and the general sentence after the tables ("Every
other refusal leaves bus mastering off") covers it. Not a hole; a sentence would close the table.

## 2d. The c1 wording (relay 520 item 2d) — CLOSED

§5 "What arena-only means" (lines 148–152) now says exactly what c1 is: the addresses *the driver*
hands the card are arena-bounded by the witness type and `fence`; **the card itself is not
hardware-contained**; c1 stops the kernel giving it a bad address, not the card inventing one
(`dma_arena.rs:21-25`); the boot says so with the notice; full I-14 is claimed only on `Remapping`.
That removes the overclaim. The arena §11 row (OT-132 §12 row `520-2d`) matches.

## 2e. Policy application (relay 520 item 2e) — CLOSED (unchanged)

The step-3 branch still follows J.c.'s 2026-12-05 rule: `NotDriven`/`NoIommu` -> arena-only with the
notice; `Unreadable`/`RemapFailed` -> refuse; `Remapping` -> steps 4–7. The removal of the redundant
`iommu::enabled()` conjunct is correct: OT-132 §3 makes `iommu::enabled()` "every unit `TES = 1`",
which `Remapping` already requires. No policy objection.

## 2f. The quiesce (relay 520 item 2f) — CLOSED

§5 lines 115–119 add the missing disposition:

- after the clear, if FLR is advertised, issue it, wait 100 ms, read COMMAND back;
- without FLR, the probe's line-5 bits (`mac-clk`, `init-done`) must read the MAC as not
  initialised; if the MAC is up and there is no FLR, refuse;
- the FLR path resets the function's DMA state, so it covers the in-flight write that the BM clear
  does not drain.

That is a sound answer to relay 520's residual: FLR where available, a probe-proven idle MAC where
not, refusal otherwise. The no-FLR branch is an argument about the MAC not running, not a proof that
an already-posted write has left the fabric; the note should say that (a posted write from a UEFI
driver that started the MAC would already have been issued, and the BM clear does not cancel it).
The FLR branch is the one that actually drains/reset it; the no-FLR branch is the residual risk the
design accepts by refusing an up MAC. The new step-0 verification residual is in §10.

## 3. Bluetooth (relay 520 item 3) — CLOSED (PASS stands)

The revision keeps the PASS and adds the two residuals:

- **Non-duplicate alias.** arena §6 (lines 158–161) says a requester ID that aliases through a bridge or a
  root-complex quirk would not be caught by the BDF compare; on the Zenbook both CNVi functions are
  integrated endpoints on bus 0, where the source ID is the BDF; step 4's scope match is the second
  check; a DMAR whose scope for the BDF is a bridge path that cannot be walked refuses at step 5.
- **The shared RMRR** is still mapped into `DID_WIFI` and into the future Bluetooth domain, and the
  negative control probes outside `arena ∪ RMRRs`. Unchanged and correct.
- **The honest domain statement** (identity, BM as firmware left it, until OT-132's later blocked
  step) is unchanged and correct. The code still matches: `pci::iommu_class` returns `Substrate` for
  class `0x0D` (`pci.rs:93-106`), and `iommu::init` pushes only `Connectivity`/`Display`
  (`mod.rs:468-472`).

No new BT hole. The alias residual is a platform-quirk statement, and the second check covers the
Zenbook's bus-0 integration.

## 4. R11 and R12 (relay 520 item 4) — CLOSED, with two text residuals

### R11 — CLOSED

§7 R11 (lines 178–186) and §5 step 5 (line 108) now do what relay 520 asked:

- OT-132's parse keeps each DRHD's **segment**, `INCLUDE_PCI_ALL` and scope, and each RMRR's
  **segment**, scope and range (`DmarInfo` today drops them: `dmar.rs:26-33`; the extractors exist at
  `dmar_logic.rs:153-158,180-185`). The arena note depends on OT-132 §5, which states the keep.
- The loader maps only the RMRRs whose scope (segment and BDF) names the Wi-Fi function; it refuses
  an unresolved scope; it never maps an unscoped or foreign RMRR.
- OT-132 §5's preflight covers alignment (`rmrr_sanity_check`), identity coverage (below 512 GiB),
  the usable-RAM/reserved conflict (it reserves the frames or refuses `Unreadable`), and the
  segment. A scoped RMRR that overlaps `dma_arena`, `graphics_arena`, `wifi_arena` or allocator
  memory is refused.
- The overlap with `wifi_arena` is **prospective** at step 5 (the arena is reserved at step 6), but
  OT-132 §5's reserved/allocated row is what guarantees it: every RMRR's frames are reserved before
  any later arena allocation, so `wifi_arena::init` cannot overlap one. The note should cite that
  row (or re-check after step 6 and before the domain build) rather than list `wifi_arena` as if it
  existed at step 5. Not a hole.

### R12 — CLOSED (the selector is right; the KAT's expected layer needs naming)

§5 step 4 (line 107) and §7 R12 (lines 187–196) now check the **unit**, not the vacuous "the
function's segment is 0":

- the covering DRHD is the one whose **segment equals the device's** (0) and whose scope names the
  BDF, else the **segment-0** `INCLUDE_PCI_ALL` unit;
- it must exist, be unique, and read `TES = 1`; otherwise refuse;
- the KAT is a host KAT over hand-laid DMARs including my exact case — unit A: segment 0, scope
  without `00:14.3`; unit B: segment 1, scope with it — "which must refuse"; plus a QEMU refusal
  scenario. That is the right selection and the right discriminator.

**Residual — which layer "must refuse" is asserted at.** OT-132 §5's preflight maps a device scope in
a non-zero segment to `NotDriven` (`unsupported:segment`). My case has unit B in segment 1 with a
scope naming `00:14.3`, so the state is `NotDriven`; the arena step-3 branch then runs **arena-only
with the notice**, not a hard bind refusal, and step 4 is never reached. The host KAT should assert
the **selector** returns "no covering unit" (or the parse yields `unsupported:segment`); the
end-to-end scenario should assert `NotDriven` + the notice, not a step-4 refusal. If the note intends
a hard bind refusal at step 4, then the segment-1 scope must not be `NotDriven` at preflight, which
would be a policy change to J.c.'s rule. As written, "which must refuse" is ambiguous between the
selector and the bind. This matters for the KAT's expected value, not for containment: neither layer
claims c2.

**Residual — the QEMU mechanism.** "A harness-supplied DMAR" is named but not specified. OT-132 §9
names harness hooks for the state and invalidation scenarios; the loader dispatch should name the
mechanism for injecting the DMAR bytes (a test-only parse input is enough; the host KAT is the
primary evidence).

## 5a. The 16-queue row (relay 520 item 5a) — CLOSED

§1 (lines 28, 31–35) relabels the row "16 RX queues sharing one buffer pool (the reference
allocator's model)" and says explicitly it is **not an upper bound** in general: it assumes one
shared pool of N − 1 buffers plus 6 per queue; if each queue posted its own N buffers the figure
would be much larger, and a rung that wants that refuses at bind rather than growing the arena. That
is the correct statement.

The arithmetic still matches PR #172: `rx_buffers()` = 8192 − 1 + 16 × 6 = 8287
(`dma_ledger_logic.rs:147-151,162-169`), `runtime_pages` = 269 + 16 × 41 + 8287 = 9212,
`peak_pages` = 9505 (`ledger_tests.rs:38-46`). The one-queue parity row (8800 pages, order 14) is
unaffected. **Residual:** the code comment at `dma_ledger_logic.rs:162` still calls `PARITY_16Q`
"The reference driver's upper bound"; when #172 lands it should say what the note says, or the code
and design disagree in wording (the number is unchanged).

## 5b. Order-14 availability (relay 520 item 5b) — CLOSED

§4 (lines 86–88) names the risk: the arena is reserved at bind right after `iommu::init`, a 64 MiB
contiguous block may not be free, step 6 refuses (R13), and the loader dispatch names it as a
**feature risk** so a failed reservation is not read as a code bug. That is the right disposition;
it is a feature risk, not a containment hole.

## 5c. The fence bounds (relay 520 item 5c) — CLOSED

§4 (lines 80–84) extends the 4 GiB end rule to the fence: `init` registers `covered − 1` pages with
the span table, and `wifi_arena::fence` validates against the same `covered − 1` bound, so a raw
address in the withheld page cannot mint a witness. That closes the concrete case: today's
`graphics_arena::fence` uses the full `GFX_ARENA_LEN` (`graphics_arena.rs:253-266`), so a raw
`PhysAddr` in the last page mints. `ring_logic::check_dma` stays the device-side backstop.

**Residual (text):** the note describes the withholding as conditional ("if the block ends exactly
on a 4 GiB line"), then says the fence validates against "the same `covered − 1` bound". Say whether
the fence always withholds the last page (safe, costs one page) or follows the same condition (then
the condition must be stored and applied to the fence too). Either is safe; the current text can be
read both ways, and an off-by-one in the fence is exactly what this item was about.

## 9. The VT-d state lock (relay 520 item 9) — CLOSED

§9(a) (lines 213–217) now states the truth: the VT-d state lock is **not** a leaf today
(`fence_source_id` allocates domain frames under it, and the frame allocator disables interrupts);
step 7 builds `DID_WIFI`'s tables **outside** the lock, then takes it only to re-check the state and
re-point, so it is held for the update and its invalidations, not a 64 MiB build. That is the right
fix; the lock is now short and does not allocate. The claim "neither lock is taken from an ISR or
under an AI-governance lock" matches the code (`iommu/mod.rs:531-556`, `mm/mod.rs:461`).

## 10. The new step 0 (FLR) and the "uncontained" row — SOUND, no new containment window

The row is sound and the FLR is the right instrument. The device was already able to bus-master
everywhere (firmware left it on, or the clear is ignored); the row only names that state, refuses to
claim I-14(c2), leaves the arena unreserved (step 0 is before step 6), and prints the BDF and
COMMAND so the pre-bind census and the post-failure line agree on the BM state. No new memory is
exposed and no new domain is built. That is the honest answer to "a refusal is not a containment".

Four residuals, none a new window:

1. **The FLR's effect is not verified by the COMMAND.BM read-back.** On the **quiesce** path the
   clear already succeeded and BM was 0 before the FLR; on the **retry** path the table writes the
   BM-clear dword *again after* the FLR, so BM=0 can come from that write rather than the reset. In
   neither path does a read of BM=0 prove the FLR ran. If the FLR write is silently ignored — or the
   function is in D3 and the reset does not take — the design still reads BM=0 and proceeds as if the
   MAC were reset, with a possibly up MAC's in-flight DMA not reset. On a compliant device the FLR
   does reset; the point is that the check cannot tell. Read a bit the FLR returns to a known default
   (or set one before the reset), or state that a spec-compliant FLR is trusted and accept the
   residual.
2. **The FLR is issued twice on the retry path.** The table's step 0 does the FLR when the clear
   fails, then the quiesce paragraph does it again "after the clear" when it is advertised. Define
   one: the table's conditional retry, or the quiesce's unconditional post-clear reset, not both.
3. **The no-FLR quiesce reads "the probe's line-5 bits", but the identity probe is step 1.** Step 0
   would have to map BAR0 and read those two bits before the probe. That may be fine (a small MMIO
   read with BM off), but say it: step 0 maps BAR0 and reads only `mac-clk`/`init-done`, or the
   loader has an undefined order (the probe cannot move before the clear, because the probe can
   DMA).
4. **The FLR on the Wi-Fi function and the sibling Bluetooth function.** The CNVi module carries both
   functions. PCIe FLR is function-scoped, so a compliant device resets only the Wi-Fi; a device that
   resets the shared block would take Bluetooth's DMA state with it. This is a platform question for
   the Zenbook run, not a design change: note it in the runbook so the BT census line is read after
   the Wi-Fi bind.

The `NotDriven` table's "0 (quiesce)–2" plus "6" skips step 3, but step 3 is the branch into that
path; the `Unreadable`/`RemapFailed` refusal is outside both tables and is named by step 3 and
OT-132 §6. Not a hole.

## Spec citations

The arena note cites no VT-d specification section; it depends on OT-132 §4.3 (checked update) and
§5 (RMRR preflight). OT-132's source table cites Intel doc 671081 as "chapter 6 (caching and
invalidation), §9 (structures), §10.4 (registers), as the driver already cites them". That matches
the driver's existing citations: `iommu/mod.rs:25` (§9 structures, §10.4 registers),
`vtd_regs.rs:8,10,50,65` (§10.4.7 context command, §10.4.8.2 IOTLB, §10.4.14 fault recording),
`vtd_logic.rs:24,32,50,85,150,246,265` (§9.1 root, §9.3 context, §9.7 second-level, §10.4.2
capability, §3.4 source-id, §11.4.7.1 fault). The ICC/IVT completion bits the arena's step 7 turns on
are exactly those register sections. I could not fetch doc 671081 from this container, so this is an
internal-consistency check against the driver's citations, not a document check; the arena note's
items do not otherwise turn on a section number.

## What the loader rung must still fix

1. **2b failure state:** make `repoint` leave the entry not-present on *every* timeout (including
   after the new entry is written), or split the failure row into "timeout before the new entry" and
   "timeout after" (present/unknown, IOTLB unconfirmed, BM off, never grant). Update OT-132 §4.3,
   arena §5 step 7, the table row, and OT-132 §12 row `520-2b`.
2. **FLR verification:** read a reset-sensitive bit after the FLR, or state that a spec-compliant
   FLR is trusted. Define one FLR, not two.
3. **Step-0 probe order:** say that step 0 maps BAR0 and reads the line-5 bits, or move the read.
4. **R12 KAT:** assert the selector returns "no covering unit" in the host KAT; assert
   `NotDriven` + the notice end-to-end (or change the preflight mapping if a hard refusal is
   intended). Name the QEMU DMAR-injection hook.
5. **RMRR `wifi_arena` check:** cite OT-132 §5's reserved/allocated row, or re-check after step 6
   and before the domain build.
6. **Fence `covered − 1`:** say whether the withholding is conditional on a 4 GiB-ending block; if
   conditional, store and apply the same condition in `fence`.
7. **16-queue comment:** update `dma_ledger_logic.rs:162` when #172 lands so it does not call the
   row an upper bound.

## Scope

Docs-only review. No code, test, kernel or QEMU change; the branch adds only this RETURN, so the
`Plans/**` paths-ignore applies and no gate is claimed. The revision's recommendation to build option
B now and C at consolidation is still the right shape; the design is close, with 2b's failure state
the one substantive fix before the loader rung.

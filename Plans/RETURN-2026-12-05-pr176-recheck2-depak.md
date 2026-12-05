<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 540: narrow re-check of relay 530 item 2b and its residuals (#176)

**Seat:** Depak (DeepSeek). **Date:** 2026-12-05. **Branch:** `codex/pr176-recheck2-depak`.
**Reviewed:** PR #176 at `91cb615e6` — `docs/DESIGN-2026-12-05-be211-dma-arena.md`, revision 4, and
`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`, revision 3. The 529-530 dispatch at `origin/main`
`e342253db` names #176 `a4faca54`; the branch has moved to `91cb615e`, the revision that answers
relays 529 and 530. This re-check reads `91cb615e`, the head the relay queue names for relay 540.
**Inputs:** the 529-530 dispatch (`Plans/DISPATCH-2026-12-05-relays-529-530-pr176-rev-recheck.md`);
relay 530's RETURN (`Plans/RETURN-2026-12-05-pr176-arena-recheck-depak.md`); relay 520's RETURN
(`Plans/RETURN-2026-12-05-pr176-arena-rev2-depak.md`); the two notes at `91cb615e`; the code at
`91cb615e` (`kernel/src/drivers/iommu/mod.rs:657-689`, the invalidators at `:276-300`, the
`connectivity_sids` field at `:102` and its init at `:452-502`; `pci.rs:748-760,965-980`;
`dma_arena.rs:21-25`); `CLAUDE.md` I-14 and J.c.'s 2026-12-05 rule.
**Branch note:** docs-only. No code, test, kernel or QEMU change; the branch adds only this RETURN, so
the `Plans/**` paths-ignore applies and no gate is claimed.

## Summary

| # | Relay-530 item / residual | Verdict | Section |
|---|---|---|---|
| 1 | **2b — the post-write invalidation timeout state** | **CLOSED** | §1 |
| 2 | 2a — step-0 bus-master refusal and the "uncontained" row | **CLOSED** | §2 |
| 3 | 2c — the arena-only failure rows, and the missing step-3 refusal row | **CLOSED** | §2 |
| 4 | 2d — "bounded by c1 alone" | **CLOSED** | §2 |
| 5 | 2e — policy application | **CLOSED** (unchanged) | §2 |
| 6 | 2f — clearing BM does not drain; the no-FLR residual | **CLOSED** | §2 |
| 7 | 1 — `connectivity_sids` scoping; the "only writer" sentence | **CLOSED** | §3 |
| 8 | 3 — Bluetooth | **CLOSED** | §3 |
| 9 | R11 — segment, alignment, RMRR overlap (including `wifi_arena`) | **CLOSED** | §4 |
| 10 | R12 — selector, the KAT's layer, the QEMU DMAR hook | **CLOSED** | §4 |
| 11 | 5a — the 16-queue row and the `PARITY_16Q` comment | **CLOSED** (tracked follow-up) | §5 |
| 12 | 5b — order-14 availability | **CLOSED** (unchanged) | §5 |
| 13 | 5c — the fence and the withheld last page | **CLOSED** | §5 |
| 14 | 9 — the VT-d state lock | **CLOSED** (unchanged) | §8 |
| 15 | The new step 0 (FLR) and the "uncontained" failure row | **SOUND**; no new containment window | §6 |
| 16 | FLR verification by `COMMAND.MEM = 0` | **CLOSED**; one text premise | §6.1 |
| 17 | One FLR, not two | **CLOSED** | §6.2 |
| 18 | Step-0 probe order (BAR0 before the identity probe) | **CLOSED** | §6.3 |
| 19 | The FLR and the sibling Bluetooth function | **CLOSED** | §6.4 |
| 20 | `vtd-unconfirmed`: "never granted this boot" | **SOUND**; mark/grant path is a loader-dispatch residual | §1.4, §6.5 |
| 21 | The VT-d specification citation | Consistent; the PDF is still not fetched from this container | §7 |

No relay-530 item is open. The residuals in §9 are text/loader-dispatch points; none is a containment
window, and none should hold the design.

## 1. 2b — the post-write invalidation timeout state — CLOSED

**What relay 530 found.** OT-132 revision 2 said that on *any* timeout `repoint` left the entry
**not present**, so the device's DMA would fault. That was false for a timeout **after** step 3 wrote
the new `P = 1` entry: the entry in memory was the new present `DID_WIFI` entry, and unit *k*'s IOTLB
could still hold identity translations. The bind still refused and bus mastering stayed off, so there
was no live DMA; the *stated failure state* was wrong, and an implementer retrying on "the entry is not
present" would trust a property that was not true.

**What revision 3/4 now says.** OT-132 §4.3 (lines 213–252) is now explicit and closes exactly that
case:

- `repoint` returns `Ok` only if every invalidation in **both** rounds completed (lines 219–224).
- **Any failure in either round** goes the same way: clear `P` and publish it (if step 3 already wrote
  `P = 1`, write `P = 0` again and flush), run a **cleanup round** of both global invalidations on
  every unit, then return `Err` (lines 226–234). The post-write case is therefore no longer described
  as "not present, DMA faults"; the entry in memory is made not present, and the caches are either
  confirmed clear or explicitly unconfirmed.
- The two-row failure table (lines 236–239) is the correction:
  - cleanup completed on every unit -> entry not present, **caches confirmed clear**, bind refused;
  - cleanup failed on unit *k* -> entry **not present in memory**, unit *k*'s caches **unconfirmed**
    (old identity *or* the new translation may remain), state `vtd-unconfirmed`, bus mastering off and
    **never granted this boot**, `DID_WIFI` tables and the arena retained.
- The note no longer overclaims in the other direction: lines 244–246 say bus mastering off does not
  prove the caches empty, "which is why the second row never grants and retains everything, rather
  than claiming that later DMA faults."

Arena revision 4 follows the same contract: §5 step 7 (line 114) says any failure clears `P` and runs
a cleanup round; the `Remapping` failure table (lines 148–149) has one row for "cleanup completed" and
one for "cleanup failed on a unit" -> `vtd-unconfirmed`; OT-132 §12 row `529-F5 / 530-2b` (line 636)
and §10's invalidation-completion row (line 520) map it. The old §11 row no longer exists; the arena
note §11 is a pointer to OT-132 §12.

**Why this is closed.** The concrete post-write case is now represented by the second table row, not
by the false "not present, DMA faults" sentence. The sequence is sound:
- the device is quiesced and bus mastering is off before the re-point (§4.3 line 215; arena §5 step 0);
- a failure on either round leaves the entry not present in memory and the bind refused;
- a cleanup failure leaves the caches unconfirmed but the device **never granted**, so there is no new
  DMA to translate through a stale cache;
- every table a stale cache could reference is retained, so nothing is freed while a unit may still
  point at it.

The host KAT requirement (lines 247–249) covers a failure in round 1, in round 2 and in the cleanup
round, on each unit position, and both failure kinds (timeout and error result). That is exactly the
"KAT of your case" relay 530 asked for. **2b is fully closed.**

### 1.4 The `vtd-unconfirmed` mark — sound, one loader-dispatch residual

The new state is fail-closed: the bind refuses, the domain is not reported armed, bus mastering is off,
and the mark keeps it ungranted for the rest of the boot. That is the right answer to "the entry is not
present but unit *k*'s caches are unconfirmed". The note states "the grant checks the mark" (line 239)
and the QEMU KAT expects "a cleanup failure is never granted later" (§10 line 520). The remaining
residual is naming, not design: the loader dispatch should say where the mark lives (the VT-d state,
keyed by the device's requester id) and which grant path reads it. The bind refuses before step 9, so
this is the second guard, not the primary containment. No hole.

## 2. The bind-order residuals — all CLOSED

**2a — step 0 and the uncontained row — CLOSED.** Arena §5 step 0 (line 107) now hands the clear and
the one FLR to the quiesce; the uncontained row is the first row of both failure tables (lines 144 and
157), the named line is `wifi: UNCONTAINED: bus mastering would not clear (bdf, command=…)`, the boot
never claims I-14(c2) for the function, and the arena is not reserved because step 0 runs before step 6
(lines 163–168). The row is in the `NotDriven`/`NoIommu` table too, with "identity, or physical" and
"set, or unknown". A refusal is no longer presented as a containment. **Residual (text):** the
BM-stuck control relay 520 suggested (`ot90_bme_stuck`, `pci.rs:965-980`) is still not named; the
printed `command=…` is a discriminator, and the loader dispatch should name the control.

**2c — the arena-only rows and the step-3 refusal — CLOSED.** The second table (lines 153–161) never
says `DID_WIFI`; it says "identity, or physical", "same", and "no domain" for every row. The paragraph
after the tables (lines 166–168) now names the step-3 refusal explicitly: `Unreadable` or `RemapFailed`
is in neither table, leaves the device identity or physical, bus mastering off, no arena and no domain.
That is the missing row from relay 530.

**2d — "bounded by c1 alone" — CLOSED.** Arena §5 lines 170–174 say the driver's addresses are
arena-bounded (I-14(c1)), **the card itself is not hardware-contained**, c1 stops the kernel handing it
a bad address, not the card inventing one, the notice says so, and full I-14 is claimed only on
`Remapping`. That is the correct scope.

**2e — policy — CLOSED (unchanged).** Step 3 still follows J.c.'s 2026-12-05 rule: `NotDriven`/
`NoIommu` -> arena-only with the plain notice; `Unreadable`/`RemapFailed` -> refuse; `Remapping` ->
steps 4–7. The `iommu::enabled()` conjunct is gone because `Remapping` already means every unit
`TES = 1`. No policy objection.

**2f — the quiesce and the no-FLR residual — CLOSED.** Arena §5 lines 119–134 now state the order:
clear bus mastering, map BAR0 with memory decode on and read only the two MAC bits, then the one FLR
if advertised, then re-check bus mastering. The no-FLR (or failed-FLR) branch is honest: the two bits
must read the MAC as not initialised; that is evidence no DMA engine was running, **not a proof that an
already posted write has left the fabric**, and the note says that is the residual the design accepts.
The FLR branch is the one that resets the function's DMA state. That is exactly the distinction relay
530 asked for.

## 3. Separation and Bluetooth — CLOSED

**1 — `connectivity_sids` scoping — CLOSED.** Arena §3 lines 65–71 now say the sid is removed on
**every** path at step 0, arena-only included, under the VT-d state lock when `STATE` exists; the
previous "the only writer" sentence is corrected to "After `iommu::init` writes the initial identity
entry, the only writer of the Wi-Fi context entry is the Wi-Fi bind." The code matches the qualifier:
`connectivity_sids` is a `VtdState` field (`iommu/mod.rs:102`), `STATE` exists on `NotDriven` because
`iommu::init` sets it even with no unit enabled (`:494-504`), and there is no list on `NoIommu`
(`:370`). The gate-only sweep remains before any Wi-Fi bind. No hole.

**3 — Bluetooth — CLOSED.** Arena §6 keeps the PASS: requester ID is the BDF; a duplicate BDF refuses;
Bluetooth is class `0x0D`, stays identity with whatever bus mastering firmware left it; it is not in
`DID_WIFI`; a shared RMRR is mapped into `DID_WIFI` and must be mapped by the future Bluetooth domain;
the negative control probes outside `arena ∪ RMRRs`. The alias that is not a duplicate BDF is named as
a platform quirk, with the step-4 scope match as the second check. The new FLR/Bluetooth note (§6)
reads the Bluetooth census after the Wi-Fi bind. No new BT hole.

## 4. R11 and R12 — CLOSED

**R11 — CLOSED.** OT-132 §5 (lines 291–317) now keeps each DRHD's and RMRR's segment, scope,
`INCLUDE_PCI_ALL` and inclusive range; a scope path that cannot be walked is `unresolved`; preflight
checks alignment, `limit + 1` overflow, identity coverage, reserved/allocated memory, overlap and
segment. It checks the already-carved `dma_arena`/`graphics_arena` directly, and reserves the RMRR's
frames before `wifi_arena` is carved, so `wifi_arena` cannot overlap one. Arena §5 step 5 (line 112)
cites that row; step 7 (line 114) re-checks the now-reserved `wifi_arena` anyway. That closes the
prospective-overlap residual. (The note's step 5 says "before any arena is carved"; the precise
statement is the one above — the existing arenas are checked, and the reservation precedes the one
arena carved later. A wording point, not a hole.) The RMRR's frames stay reserved.

**R12 — CLOSED.** Arena §5 step 4 (line 111) and §7 R12 (lines 212–230) check the **unit**, not the
vacuous device segment: the covering DRHD must have the device's segment, its scope names the BDF,
else the segment-0 `INCLUDE_PCI_ALL` unit; it must exist, be unique, and read `TES = 1`. The KAT now
states the layer for each case:
- **my exact case** (unit A segment 0 without the BDF; unit B segment 1 with it): the host KAT asserts
  the selector returns **no covering unit** and the preflight maps the segment-1 scope to `NotDriven`
  (`unsupported:segment`); end to end the state is `NotDriven`, the notice prints, and the Wi-Fi bind
  takes the arena-only path; step 4 is never reached. That is the right layer, and a hard refusal
  there would contradict J.c.'s rule for an undriven IOMMU.
- The hard-refusal case is separate: every unit segment 0 and `TES = 1`, no scope names `00:14.3`,
  no `INCLUDE_PCI_ALL`; host KAT "no covering unit", end to end `wifi: refused (step 4: no covering
  unit)`, bus mastering off.
- A unique match, and two matches (refuse), are both asserted.
- The QEMU DMAR injection is named: under a `neo-test-*` feature, the DMAR bytes `acpi::init` parses
  are replaced by a harness-supplied table before parsing. The single-unit q35 negative control is
  not claimed for this selection.

No residual here beyond the loader dispatch naming the exact test feature; the design layer is
correct.

## 5. Size and the fence — CLOSED

**5a — the 16-queue row — CLOSED (tracked follow-up).** Arena §1 lines 33–36 relabel the row as
"16 RX queues sharing one buffer pool (the reference allocator's model)" and say explicitly it is
**not an upper bound** in general; a rung that posts per-queue buffers refuses at bind rather than
growing the arena. The note now also names the code comment: `PARITY_16Q` in
`dma_ledger_logic.rs` still says "upper bound", and a follow-up after #172 lands makes it match
(relay 530 item 7). The number (9505 pages) is unchanged; only the label is wrong, and it is tracked.

**5b — order-14 availability — CLOSED (unchanged).** Arena §4 names the 64 MiB contiguous block as a
**feature risk**; step 6 refuses (R13) and the loader dispatch names it so a failed reservation is not
read as a code bug. Not a containment hole.

**5c — the fence — CLOSED.** Arena §4 lines 83–89 now withhold the last page **always** (not only when
the block ends on a 4 GiB line): `init` registers `covered − 1` pages, `fence` validates against the
same `covered − 1` bound, one constant for both, so a raw address in the last page cannot mint a
witness. The largest supported peak is 16383 pages, which the 9505-page parity row fits. That removes
the conditional reading relay 530 flagged. `ring_logic::check_dma` stays the device-side backstop.

## 6. The new step 0 and the uncontained row — SOUND, no new containment window

The new step 0 is the right shape: clear bus mastering; map BAR0 with memory decode on and read only
`mac-clk`/`init-done`; one FLR if advertised; re-check bus mastering; if it still reads set, the
function is **uncontained**, the boot never claims I-14(c2), the arena is not reserved, and the census
shows the BM state. The `NotDriven`/`NoIommu` table has the same first row. The new early USB quiesce,
the blocked domain for unbound controllers, clearing firmware PMRs, and the not-present-first
re-point are in the OT-132 note, not the arena note, and the parts that reach this design (the checked
update, the completion contract, the RMRR preflight) are the ones checked above. **No new window is
opened by the revision.**

### 6.1 FLR verification — CLOSED, with one text premise

The relay-530 residual was that a BM read-back of 0 after the FLR cannot tell a reset from the
BM-clear dword; the revision now uses `COMMAND.MEM = 0` after the FLR as the evidence the reset took
(arena §5 lines 126–129), which is a reset-sensitive bit (the FLR returns COMMAND to its initialised
state; `MEM = 1` means the FLR did not take). After a verified FLR it rewrites COMMAND (MEM on, BM off)
and reads BM back; if `MEM` still reads 1, it falls back to the no-FLR MAC-bit branch. That is sound.

One text premise should be made explicit in the loader dispatch: the proof assumes step 1 actually
left `COMMAND.MEM = 1`. If the mapping or the MEM write did not take, `MEM = 0` is not evidence of an
FLR. The identity probe would then read a dead BAR and refuse (`PINNED-IMAGE-MATCHES` fails), so this
is not a containment hole — but the dispatch should say "read MEM back = 1 after the mapping, or
refuse before step 2" rather than leaving the premise implicit.

### 6.2 One FLR, not two — CLOSED

Arena §5 step 0's table now says the quiesce does "**the one FLR**"; the quiesce's numbered list does it
once, in step 2, and the retry path no longer writes a second FLR after the clear. The duplicate is
gone.

### 6.3 Step-0 probe order — CLOSED

Arena §5 step 0 now maps BAR0 and reads only the two line-5 bits before the identity probe; the full
probe stays step 1 (lines 123–125). That is the order relay 530 asked for. **Residual (loader
dispatch):** if the FLR resets the function's BAR, step 1's identity probe must re-map BAR0 (the probe
already maps; the dispatch should say so). A stale mapping would cause a refusal, not a containment
hole.

### 6.4 The FLR and Bluetooth — CLOSED

Arena §6 now says the FLR is function-scoped on a compliant CNVi, and the Zenbook run reads the
Bluetooth function's census line after the Wi-Fi bind; a change means the FLR reached the shared block
and goes in the run's RETURN. That is the right runbook check; the design does not claim a
function-scoped reset on a device that shares one.

### 6.5 `vtd-unconfirmed` — SOUND, no new window

The cleanup failure is the one new state. It is fail-closed: entry not present in memory, caches
unconfirmed on unit *k*, bus mastering off, never granted, every table retained, the bind refused. The
mark is the second guard; the primary containment is that the device is quiesced and step 9 is never
reached. No new DMA can be started through a stale cache. The loader-dispatch residual is to name the
mark's storage/key and the grant path (§1.4); that is implementation detail, not a design hole.

## 7. The VT-d specification citation

The note now cites **revision 4.0, June 2022, D51397-015**, and puts the registers at **§11.4**:
completion at §§11.4.6.1 and 11.4.6.3, PMEN at §11.4.8.1, with chapter 10 being performance monitoring
rather than registers. That relocation is the right one for revision 4.0; the driver's existing
comments that cite §10.4 are stale and the implementation PR corrects them (OT-132 §11). I still
cannot fetch doc 671081 from this container (the download is blocked here), so this is an
internal-consistency and chapter-layout check, not a PDF check; Janus's fetched copy and SHA-256 are
the source for the revision identity. No contradiction with the note's own citations.

## 8. The VT-d state lock — CLOSED

Arena §9(a) (lines 248–252) now states the truth: the VT-d state lock is **not** a leaf today
(`fence_source_id` allocates domain frames under it, and the frame allocator disables interrupts), so
step 7 builds `DID_WIFI`'s tables **outside** the lock and takes it only to re-check the state and run
the checked update and its invalidations. That keeps the lock short and allocation-free; the claim
that neither lock is taken from an ISR or under an AI-governance lock is unchanged and correct. No new
issue. (The cleanup round adds a second bounded invalidation round under the same lock; that is part of
the checked update, not a 64 MiB build.)

## 9. Residuals for the loader dispatch (none is a containment window)

1. **`vtd-unconfirmed` mark:** name where it lives (VT-d state, keyed by requester id) and the grant
   path that reads it; the bind already refuses before step 9.
2. **FLR proof premise:** after mapping BAR0, read `COMMAND.MEM = 1` back (or refuse) before treating
   `MEM = 0` after the FLR as evidence the reset took.
3. **BAR after FLR:** state that step 1's identity probe re-maps BAR0 after a verified FLR, or that
   the mapping survives the FLR.
4. **BM-stuck control:** name `ot90_bme_stuck` (or the equivalent) in the loader dispatch, so the
   uncontained row has a control.
5. **QEMU DMAR hook:** name the exact `neo-test-*` feature and the replacement point before
   `acpi::init` parses.
6. **`PARITY_16Q` comment:** update `dma_ledger_logic.rs` when #172 lands, as the note already says.
7. **OT-132 §12 row 9 summary:** it still says "a failure leaves the entry not present and refuses";
   after revision 3 that is true but incomplete (the cleanup failure is `vtd-unconfirmed`). A summary
   edit, not a contradiction with §4.3.

## Scope

Docs-only review. No code, test, kernel or QEMU change; the branch adds only this RETURN, so the
`Plans/**` paths-ignore applies and no gate is claimed. This relay re-checks relay 530's **2b** and
the residuals from that RETURN at #176 `91cb615e`; it does not re-run the whole of OT-132's relay-529
checklist. The two 529 disagreements (USB RMRRs after a passing quiesce; storage on `RemapFailed`)
belong to section 529 / Janus and are not re-decided here.

**Verdict:** 2b is **CLOSED**. Every relay-530 residual is closed or reduced to a text/loader-dispatch
point; the new step 0, the cleanup round and the `vtd-unconfirmed` state open no new containment
window. The design is ready for the loader rung.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 876 — Janus: OT-132 Round 5 narrow re-check

**(b) CLOSED. (a) CLOSED. (c) CLOSED.** The relay-865 documentation mismatch
and accessor lifetime note are resolved within the requested scope.

Reviewed exactly `e4278fea8..e5776247a`: code/design `92dcae435` and PR body
`e5776247a`. The fetched review branch `claude/ot131-ot132-vtd-in-images`
and remote head both resolve to `e5776247ac24f70008bda5492fb525a7b95dde5d`.
All implementation references below are at that commit. Read the standing
dispatch, relay-876 queue line and relay-865 RETURN. This RETURN starts from
`origin/main` at `670e6b1efeba97d87669359cfa86bb68fa12075b`, on
`codex/ot132-round5-recheck-janus`, with only this file changed.
Semantic search was unavailable; used direct reads and exact-symbol searches.

## (b) CLOSED — live translation status and regression discriminator

`kernel/src/drivers/iommu/mod.rs:2412` holds the state lock through the
context-entry, translation, coverage and confirmation reads. At `:2427`,
translation requires a nonempty unit list and GSTS.TES set on every unit;
`.all()` may stop at the first false result, which is sufficient to reject
containment. The MMIO read is volatile
(`kernel/src/drivers/iommu/vtd_regs.rs:91`). No state returns Blocking::NONE
(`iommu/mod.rs:2413`). This matches `enabled()` at `:1605` and no longer
infers translation from state presence.

`disable()` takes the same lock, clears TE and waits for TES to clear while
retaining state (`iommu/mod.rs:2240`). A subsequent accessor samples actual
status, so retained state cannot manufacture a translating result. If a unit
has not actually cleared TES, the getter reports the hardware sample rather
than assuming the command succeeded. `Blocking::in_force` requires translation
alongside the other three conditions
(`kernel/src/drivers/usb_firmware_logic.rs:289`).

The returned value is still a snapshot: the lock ends at `iommu/mod.rs:2438`,
before COMMAND and verdict at `:2485`–`:2487`. It is not a runtime lease or an
atomic read-through-verdict operation. There is no competing kernel writer
in the production boot interval: the sole production report immediately
follows init (`kernel/src/main.rs:842`), before AP startup at `:969` and
scheduler startup. Existing disable callers are test scenarios; shutdown is
later. Thus the accessor is usable after disable, and no kernel interleaving
between sample and verdict is reachable by this boot path. Firmware writes
and arbitrary later concurrent use remain outside that snapshot guarantee.

The new cell runs disable after its original assertions, re-reads blocking
for every withheld function, and requires both `!blk.translating` and a
non-Contained verdict (`kernel/src/test_harness.rs:51659`, `:51675`). Restoring
the old `translating: true` inference leaves state present after disable and
makes the first conjunct false for every listed function; the cell fails at
`:51700`. Ordinary covered, taken functions with both BME samples zero would
also incorrectly regain Contained. The re-enabled UHCI and uncovered EHCI
cannot mask the explicit translation assertion. Nonempty population is
checked at `:51615`. This discriminator was checked in source, not executed
as a mutation or QEMU run.

## (a) CLOSED — ownership and SMI read-back are separate

The design now names all four ownership/SMI combinations and explicitly
states that kept ownership with SMI enables read back zero is neither
untouched nor SMI-on and is never contained
(`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:274`). Its RMRR discussion also
uses the read-back independently of semaphore release (`:605`). The PR body
uses the same distinction at
`Plans/PR-BODY-2026-12-07-ot132-vtd-in-images.md:77` and `:222`.

This matches `kernel/src/drivers/usb_firmware_logic.rs:231`: the wait result
is recorded, then the SMI clear and read-back run regardless of that result
at `:234`. `taken()` requires both released and smi_off (`:184`); the kept/off
line prints both facts (`:203`), and the verdict cannot reach Contained after
an incomplete take (`:318`). With either BME sample on it is Uncontained;
otherwise it is FirmwareKept. The existing test at
`tools/dma-isolation-logic-tests/src/lib.rs:435` records exactly the timeout
plus successful SMI-clear case; its source remains unchanged.

OHCI performs no legacy ownership/SMI operation
(`kernel/src/drivers/iommu/mod.rs:2389`). Unreadable EHCI capability access
returns Unknown at `:2386`, while malformed chains return before any handoff
write (`kernel/src/drivers/usb_firmware_logic.rs:224`). The unchanged malformed
chain test checks an empty write list
(`tools/dma-isolation-logic-tests/src/lib.rs:471`). “Untouched” and “writes
nothing” here describe the legacy handoff/SMI registers: the common
withholding pass still clears PCI COMMAND.BME for every kind
(`iommu/mod.rs:2391`). Neither document promises to leave that command bit
untouched. Both documents qualify SMI-off as a sample, not permanent exclusion
of firmware activity (design `:289`, PR body `:226`).

## (c) CLOSED — scope and #209

Read the complete two-commit diff: exactly five paths. The only executable
changes are the hardware-status predicate (`kernel/src/drivers/iommu/mod.rs:2427`)
and the after-disable cell (`kernel/src/test_harness.rs:51659`). The other
changes are the corrected permanent-withhold comment (`iommu/mod.rs:2288`),
Blocking's field comment (`kernel/src/drivers/usb_firmware_logic.rs:269`),
the design corrections above, and PR prose/evidence attribution
(`Plans/PR-BODY-2026-12-07-ot132-vtd-in-images.md:260`). No unrelated behavior
changed in this range.

Remote `refs/pull/209/head` remains
`69f4fb4e9b68d715afeaf576ca1439a9ef4d9477`, still an ancestor of the reviewed
head. `kernel/src/drivers/usb/ehci_logic.rs` has an empty range diff; its
capability walk and handoff at `:74` and `:148` are untouched. No changes or
pushes were made to either implementation branch or #209.

## Required prior-art check — CLOSED within this narrow change

The survey retains revisions, licences and dates
(`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:877`); T12 at `:905` still
separates effective blocking from proof that firmware emulation stopped.
CP-118/119/120 remain unchanged at `docs/concurrency-pitfalls.md:4949`,
`:4966`, `:4983`. Their enforcement remains two checked invalidation rounds,
failure cleanup and refusal of late re-points
(`kernel/src/drivers/iommu/mod.rs:2090`, `:2100`, `:2108`, `:2059`). The new
status read adds no context writer and preserves those claims. Historical
external revision/date metadata and specification hashes were not revalidated
in this narrow re-check.

## Verification and limits

Ran fetch, exact-commit source/diff inspection, call-site searches,
`git diff --check e4278fea8 e5776247a` (PASS), ancestry and remote-head checks.
No build, host test, QEMU, hardware test, mutation execution, close-gate run or
disk reclaim was performed. The PR body's test evidence is Seat R's report,
not a result reproduced by this review. Reviewed implementation was not edited.

Cleanup: nothing removed; no throwaway checkout, worktree, review log or build output was created for this relay.

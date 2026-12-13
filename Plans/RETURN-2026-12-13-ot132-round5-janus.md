<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 865 — Janus: OT-132 Round 5

**Changes required: R4-3 remains OPEN for one documentation mismatch.**
R4-1 is CLOSED for the actual boot reporting path, with the lifetime limitation
below; R4-2 and items 4–6 are CLOSED. No new reachable boot-path race found.

Reviewed exactly `dc22decf6..e4278fea8`: `296fa7660` (code) and `e4278fea8`
(design/PR body). The fetched review branch
`claude/ot131-ot132-vtd-in-images` was at
`e4278fea88b0db572fa644137cfa72dd2d0d42a4`.
References below are at that head. Read the standing dispatch, relay-865
queue line and relay-843 RETURN. This RETURN branch starts at `origin/main`,
`6bf11f8a322e21a6a8ce092650adbf1662712d85`, and changes only this file.
Semantic search was unavailable; used direct reads and exact-symbol searches.

## R4-1 — CLOSED for the current boot path; getter lifetime note

`kernel/src/drivers/iommu/mod.rs:2410` takes the state lock, walks the root
entry to the actual context table, requires both present bits and DID_BLOCKED,
and reads coverage and unconfirmed membership from that same state.
`kernel/src/drivers/usb_firmware_logic.rs:288` requires all four Blocking
fields. Its verdict at `:313` additionally requires a completed take and BME
zero at both samples. The production caller uses this result at
`kernel/src/drivers/iommu/mod.rs:2475`; an unreadable COMMAND is treated as
BME on at `:2477`.

Each missing **Blocking** condition alone gives NotDriven when the take
completed and both samples are zero. The test at
`tools/dma-isolation-logic-tests/src/lib.rs:518` checks each separately.
The other missing conditions deliberately have their more specific outcomes:
an incomplete take gives FirmwareKept (`usb_firmware_logic.rs:317`), and
either BME sample on gives UNCONTAINED (`:314`). They do not literally print
the NotDriven verdict, and none is counted as contained.

The exact relay-843 sequence now works: successful take, both samples zero,
successful init, uncovered requester, stored DID_BLOCKED entry. Coverage is
false at `iommu/mod.rs:2426`, so the line says `domain=blocked (no unit
covers it) -> not driven by this kernel ...`; the contained count is not
incremented. The census snapshots the uncovered bit at `:1987`, substitutes
an Other policy input at `:1997`, and appends `vtd-uncovered` at `:2024`.
`kernel/src/drivers/vtd_policy_logic.rs:286` consequently downgrades Blocked
to BmeOff. The stored domain may still print blocked; that is not a claim
that its mapping is effective. Likewise the summary retains a contained
counter label even when zero; “no contained” means no positive verdict.

**Can state change between read and verdict?** The lock ends when `blocking`
returns (`iommu/mod.rs:2429`), before COMMAND and the verdict (`:2476`). It
does not make that whole sequence atomic. Nevertheless the sole production
call is immediately after init at `kernel/src/main.rs:842`, before driver
bring-up, the census (`:941`), and AP startup (`:969`). No concurrent kernel
state writer runs in this interval. Context changes after AP startup are
refused by `iommu/mod.rs:2059`. This closes the alleged boot-path interleaving;
it does not exclude SMM writes or make samples continuous monitoring.

**Lifetime note, not a demonstrated boot failure:** `blocking` sets
`translating: true` from state presence (`iommu/mod.rs:2424`), rather than
reading GSTS.TES as `enabled()` does (`:1614`). At this boot call, state is
published only after successful all-unit enable (`:1382`, `:1277`, `:1285`),
so the inference holds. It is not a valid general runtime getter: the
existing `disable()` clears TE but retains STATE (`:2240`). Init success,
then disable, then another blocking/verdict query could therefore claim
containment from stale translation evidence. No current boot reporter takes
that sequence; disable callers are later test scenarios, and shutdown is
later still. Before reusing this accessor after boot, read translation status
under the lock or explicitly enforce/document its boot-only lifetime.

## R4-2 — CLOSED

No release path remains. The latch has only its false initializer
(`kernel/src/drivers/iommu/mod.rs:2290`) and the true store in the early pass
(`:2360`); the false store and Withheld.released/Verdict::Released paths are
removed. `kernel/src/drivers/usb/ehci.rs:411` returns before bring-up whenever
that latch is set, regardless of final isolation outcome. The surviving
`Take::Ehci.released` means firmware semaphore release, not release to E1.
Boots that never attempted VT-d retain the existing E1 admission path.

The fallback cell requires every ordinary function to have BME zero, no
domain, no translating state, and NotDriven
(`kernel/src/test_harness.rs:51641`). The separately selected re-enabled UHCI
must be UNCONTAINED (`:51639`). Bound count must be zero and the latch must
remain set (`:51678`); translation must also read off (`:51681`). This removes
relay-843's newly reachable BME-before-halt transition. The stale latch
comment at `iommu/mod.rs:2288` still mentions clearing it on fallback; that
comment should be updated, but no such store exists.

## R4-3 — OPEN: unsuccessful handoff and SMI read-back remain conflated in prose

The detection and timeout corrections are CLOSED. The design explicitly
limits detection to a bit set when sampled, including the missed-between-
samples/after-census cases (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:251`).
Its timeout description at `:176` now names the uncalibrated cycle budget and
approximately four seconds at a 2.5 GHz TSC. That matches
`kernel/src/drivers/iommu/mod.rs:454` and `:2311`; it is a timeout allowance,
not a mandatory wait after the semaphore clears. The PR body makes both
qualifications at `Plans/PR-BODY-2026-12-07-ot132-vtd-in-images.md:64` and `:71`.

**Remaining concrete mismatch:** design `:273` says an incomplete EHCI take
leaves its SMIs untouched, and `:590` says a controller whose take did not
complete keeps its SMIs. The PR body repeats the latter at `:221` (also `:77`).
That is false even without any subsequent firmware action.

Concrete sequence: an EHCI exposes a valid legacy capability, BIOS-owned
stays set through the bounded wait, and USBLEGCTLSTS accepts the clear and
reads zero. `kernel/src/drivers/usb_firmware_logic.rs:231` records the failed
release but still executes the write and read at `:234`. The result is
`Take::Ehci { released: false, smi_off: true, ... }`: not taken (`:184`), yet
its SMI enables were touched and read off. The existing test
`tools/dma-isolation-logic-tests/src/lib.rs:435` exercises precisely this
case and passed in this review. Production even prints `firmware=KEPT ...
smi=off` (`usb_firmware_logic.rs:203`).

Describe EHCI semaphore ownership and SMI read-back independently. OHCI
registers are untouched; unknown EHCI capability state is unknown; a timeout
with SMI-off read-back is neither untouched nor SMI-still-on. This is a
documentation correction, not a request to alter the conservative verdict.

The withheld-RMRR bullet now correctly distinguishes stored blocking from
effective coverage (`design:580`), removes the driver-release claim (`:594`),
and qualifies emulation by kind/read-back. Its failed-take sentence at `:590`
still needs the correction above. T12 itself is corrected (`:886`): it names
the withheld exception and does not equate a blocked entry with stopped
firmware emulation.

## 4. Production-wiring discriminator — CLOSED by source check; compiled

The five-EHCI seam adds the final EHCI to the actual uncovered set
(`kernel/src/drivers/iommu/mod.rs:1439`). The harness calls production
`blocking`, then the shared verdict (`kernel/src/test_harness.rs:51622`), and
requires both `!blk.covered` and NotDriven (`:51644`). Removing the production
coverage lookup makes the first assertion false; omitting coverage from
Blocking::in_force makes the verdict assertion false. Either sets `ok=false`
and reaches the failure at `:51678`.

This is a real wiring discriminator, beyond the host test's supplied
booleans. It injects a coverage classification, not a physical DMAR scope
change. I compiled this cell but did not execute QEMU or a mutation run.
The census marker was verified in source; this harness does not independently
assert the emitted census text.

## 5. Scope and #209 — CLOSED

Read the complete two-commit diff: exactly seven paths, confined to the
containment getter/census, release removal, associated cells/host tests,
EHCI admission comment, design and PR body. Representative enforcement is
`iommu/mod.rs:2410`, `usb_firmware_logic.rs:313`, `test_harness.rs:51622` and
`usb/ehci.rs:404`. No other tree changes occur in this range.

`69f4fb4e9` is still an ancestor, and the remote `refs/pull/209/head` still
resolves to `69f4fb4e9b68d715afeaf576ca1439a9ef4d9477`. Its changed file,
`kernel/src/drivers/usb/ehci_logic.rs`, is untouched by these two commits;
the walk and handoff at `:74` and `:148` remain unchanged. The PCI helpers,
EHCI host tests and concurrency-pitfall file also have empty range diffs.
I made no changes or pushes to either implementation branch or #209.

## 6. Pitfalls and prior art — CLOSED within the changed design

The required survey, licences and revision/date columns remain present at
`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:858`. CP-118/119/120 remain at
`docs/concurrency-pitfalls.md:4949`, `:4966`, `:4983`. Their mechanisms still
match the source: two checked invalidation rounds (`iommu/mod.rs:2090`),
failure cleanup and unconfirmed tracking (`:2108`), and the late-writer
refusal (`:2059`). No new present-entry rewrite or post-AP writer was added.

The revised T12 explicitly separates withholding from successful quiesce
(`design:886`); removing the EHCI fallback release is consistent with the
principle that ownership handoff is not a halt. Rechecked that distinction
against [Linux's USB PCI quirks source](https://raw.githubusercontent.com/torvalds/linux/master/drivers/usb/host/pci-quirks.c):
EHCI SMI clearing and controller halt are separate operations, and OHCI
ownership uses MMIO. This also supports R4-3's remaining correction. No
third-party code was copied. Historical Linux/FreeBSD revision-date metadata
and the previously checked specification hash were not independently
revalidated in this round; the unchanged survey is not new hardware evidence.

## Verification and limits

- `cargo test -p dma-isolation-logic-tests -p ehci-logic-tests -p vtd-state-logic-tests --features vtd`: **20 / 71 / 19 passed**.
- `cargo test -p dma-isolation-logic-tests` without vtd: **8 passed**.
- Kernel `cargo check -Zjson-target-spec --features vtd,dma-isolation,usb-ehci,neo-test-usb-ehci-vtd-five`: **PASS**.
- Same kernel check with `neo-test-usb-ehci-vtd-fallback` replacing the five-EHCI feature: **PASS**.
- `git diff --check dc22decf6 e4278fea8`: **PASS**; ancestry, changed-path and remote #209-head checks passed.

No QEMU execution, hardware run, full image build, rollback comparator,
close-gate run or disk reclaim was performed. No seat-reported result is
presented as my own. The changes under review were not edited.

Cleanup: ran cargo clean in the relay's detached `.relay-865-review` worktree, removed that worktree and its review logs, and pruned worktree metadata; no build output was created outside the worker folder.

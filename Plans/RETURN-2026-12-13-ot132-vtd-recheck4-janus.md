<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 843 — Janus: OT-132 fourth re-check

**Verdict: changes required.** The restack is accounted for; F10, the xHCI
exit-table addition, and the duplicate capability-walk rule are closed.
F6's narrower firmware trust claim is acceptable, but its implementation
still overstates containment for an uncovered requester. The fallback
release follows the revised policy, but reopens an unsafe BME-before-halt
transition through E1. The RMRR correction is present; some unconditional
firmware/SMI claims remain false.

Reviewed exactly `8a9691dbb..dc22decf6` (commits `29d3c1e5c`, `7597b3a07`,
`dc22decf6`) on `claude/ot131-ot132-vtd-in-images`, plus restack `8a9691dbb`
against `e6d3176f9` and prerequisite `69f4fb4e9`. The fetched branch tip was
`dc22decf6fa437ed1379c9c750be8e3c9a8d4da7`. Unless explicitly stated
otherwise, implementation file:line references are at that head.
Read the standing dispatch and relay-843 queue line. This RETURN branch
starts at `origin/main`, `606b06777`; only this report is committed.
Semantic search was unavailable; used direct reads and exact-symbol searches.

## 0. Restack — CLOSED, with two additional documentation changes recorded

Checked all 54 paths changed by `69f4fb4e9..8a9691dbb`: 41 are byte-identical
to round-three head `e6d3176f9`. To distinguish inherited changes from
restack edits, also constructed Git's three-way merge of the old head and
#209, using their common ancestor `9e6182627`. Against that complete merged
tree, only five paths differ:

- `kernel/src/drivers/pci.rs`: resolve the nearby capability-doc conflict
  by preserving both changes, and pass `extent::HEADER_AND_CONTROL` to
  `find_capability` in `msi_and_msix_off` (restack line 1573; reviewed-head
  line 1571). Four bytes cover the header and the control word at +2.
- `kernel/src/drivers/usb/ehci_logic.rs`: remove exactly the obsolete
  116-line confirmed-handoff section. #209's bounded walk and byte-write
  handoff remain at lines 74 and 148.
- `tools/ehci-logic-tests/src/lib.rs`: retain #209's handoff-test module
  byte-for-byte (`:1033`), remove the old confirmed-handoff tests, and retain
  round-three deferred tests byte-for-byte (`:1245`). Independently compared
  the other four old test modules too; each is unchanged.
- `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`: additionally correct the
  pitfall numbering from proposed CP-114–116 to actual CP-118–120 (restack
  line 683). This is a documentation correction beyond the named two removals.
- `Plans/PR-BODY-2026-12-07-ot132-vtd-in-images.md`: additionally introduce
  the 176-line restack PR draft. It was not present at the old head.

Thus literal whole-file equality with only the named exceptions would be
inaccurate: #209's inherited changes and these two documentation changes
also exist. No unexplained implementation difference remains. This check
also accounts for inherited Cargo, RTL8125, harness and xtask changes;
they are not silently attributed to the three round-four commits.

## 1. F6 — CLOSED in mechanism and trust model; OPEN in containment reporting

**Closed mechanisms.** `kernel/src/main.rs:824` withholds before `iommu::init` at `:842`.
The new code is gated by `vtd`, independently of either USB driver
(`kernel/src/drivers/mod.rs:64`). `kernel/src/drivers/iommu/mod.rs:2306` reads EECP through an already
memory-decoded BAR; the ownership writes themselves are config-space
operations, not operational-register writes.

`kernel/src/drivers/usb_firmware_logic.rs:223` requests OS ownership with one byte at +3,
waits for BIOS-owned to clear, clears USBLEGCTLSTS enables, then reads them
back (`:230`, `:231`, `:234`, `:235`). Its adapter calls #209's real byte
write (`kernel/src/drivers/iommu/mod.rs:2283`, `kernel/src/drivers/pci.rs:1054`); it does not echo the BIOS byte.
Timeout does not force-clear BIOS ownership. UHCI clears and reads LEGSUP
at `kernel/src/drivers/usb_firmware_logic.rs:245`; OHCI explicitly has no config-space take
(`:214`). Failed/unknown takes are excluded from Contained (`:296`), and
feed the census's firmware-kept row (`kernel/src/drivers/iommu/mod.rs:2501`,
`kernel/src/drivers/vtd_policy_logic.rs:268`). Host tests exercise successful take, timeout,
stuck SMI enables, unknown/absent capability, UHCI and OHCI.

`build_identity` creates an empty DID_BLOCKED root and selects it for
withheld functions before enabling translation (`kernel/src/drivers/iommu/mod.rs:1320`,
`:1333`, `:1248`). For a covered requester on successful startup this removes
round three's identity-then-block interval. The after-init report reads
COMMAND again (`:2441`), and census reads it again (`:1985`); a set bit
produces UNCONTAINED (`kernel/src/drivers/usb_firmware_logic.rs:293`,
`kernel/src/drivers/vtd_policy_logic.rs:289`). The old saved-readback-as-current defect is closed.

I accept the stated trust boundary: this is not a promise to withstand
arbitrary SMM writes. “Not driven by this kernel” is true for unreleased
functions; EHCI's gate is at `kernel/src/drivers/usb/ehci.rs:411`, and no companion driver was
introduced. Successful config-space handoff is useful hardening, not a
permanent exclusion of SMM. BME reads are snapshots, not a DMA drain.

**OPEN R4-1 — P2: a blocked table entry is counted as containment without
requester coverage.** `kernel/src/drivers/iommu/mod.rs:1301` records `coverage_gaps()` but does
not fail init for gaps. `build_identity` puts *every* enumerated withheld
function into DID_BLOCKED, including a gap. `context_domain` (`:1929`)
only reads table memory; it does not consult `uncovered`. The predicate
at `:2443` consequently equates machine Remapping plus DID_BLOCKED with
“blocked in force.” The fallback re-point is skipped because DID already
equals 4 (`:2435`), bypassing the coverage refusal in `repoint` (`:2038`).

Concrete sequence: a valid DMAR describes a working unit covering some
requesters but no unit covering an enumerated EHCI/UHCI. Its take succeeds
and both COMMAND reads show BME=0. Init succeeds for the described units,
records this SID uncovered, and creates its unused DID_BLOCKED context.
`withheld_after_init` nevertheless prints `domain=blocked -> contained`
and increments the contained count. The census also derives Blocked from
that memory entry (`:1962`, `kernel/src/drivers/vtd_policy_logic.rs:286`). No unit is proven to
translate this requester's DMA; this fails the new claim even without any
subsequent firmware write. A later BME grant would have no demonstrated
blocked-domain protection.

Require proven covering-unit membership, successful translation and the
absence of an unconfirmed update when deriving “blocked in force”; preserve
the distinction between a stored DID and effective protection in the census.
Add an uncovered withheld-controller case. Existing tests pass a ready-made
`blocked_in_force` boolean (`tools/dma-isolation-logic-tests/src/lib.rs:518`), so
they do not discriminate this production wiring error. This is a source
finding, not a claimed hardware reproduction or observed corruption.

The design's detection language also needs the qualifications in item 4.

## 2. EHCI release on NotDriven/NoIommu — policy CLOSED; transition safety OPEN

The release is narrowly selected by `Action::ArenaOnly`
(`kernel/src/drivers/iommu/mod.rs:2399`, `kernel/src/drivers/vtd_policy_logic.rs:165`), marks only EHCIs released,
and clears their latch (`kernel/src/drivers/iommu/mod.rs:2422`). Companions remain withheld.
EHCI independently checks ArenaOnly (`kernel/src/drivers/usb/ehci.rs:420`). Unreadable and
RemapFailed cannot release/bind. For an attempted DMAR boot, the NotDriven
outcome follows teardown and all-unit failure-path readback
(`kernel/src/drivers/iommu/mod.rs:1165`, `:1258`); no-IOMMU boots normally never enter the
withhold pass. This is consistent with revised design §§4.1/6 and I-14's
existing c1-only exception. It is intentionally different from round three's
sticky never-bind policy, not a regression against the *new* policy table.

**OPEN R4-2 — P2: releasing to E1 does not establish an arena-only transition.**
The newly reachable attempted-VT-d fallback calls `bring_up`, which sets
BME at `kernel/src/drivers/usb/ehci.rs:502`, before the handoff at `:534`, halt/reset at `:540`,
and arena schedule installation at `:598`. The early withholding pass
deliberately never halted or replaced the old schedules. Clearing legacy
SMI enables and BIOS-owned does not itself establish HCHalted.

Concrete sequence: firmware leaves a running EHCI with its old schedule
outside the driver's arena. The early pass takes ownership and clears BME
but leaves operational registers untouched. Unsupported SAGAW makes init
end NotDriven with translation proven off. The release permits E1, whose
first BME grant makes the retained schedule eligible to issue physical DMA
before E1 reaches halt/reset. No new SMI and no malicious firmware action
is necessary. If the early take timed out, release still happens; E1's later
forced handoff is also not evidence that firmware released it
(`kernel/src/drivers/usb/ehci_logic.rs:157`).

This ordering is inherited E1 behavior, but round four restores access to
it after an attempted VT-d boot; round three refused the bind entirely.
Matching an older image establishes compatibility, not the safety of this
transition. Keep the allowed c1 fallback, but preserve BME-off through
handoff/halt/reset and initialization of safe arena targets, with refusal
cleanup, before granting it. At minimum the claimed safety must explicitly
exclude this retained-schedule interval; “the driver then owns it” is not
proved after an unsuccessful take. CP-77 (`docs/concurrency-pitfalls.md:123`)
is relevant here. The fallback cell checks final bound count/domain
(`kernel/src/test_harness.rs:51622`, `:51667`), not an initially running firmware
schedule or the ordering of this grant. No new failing hardware run is claimed.

## 3. F10 complete relocation tables — CLOSED

`scripts/ot132-killswitch-recipe.sh:103` records every RELA entry, including
type, symbol, signed addend, target and section name; `:113` also records
REL entries. Lists preserve order and duplicates. Full-list equality at
`:120` is required for success at `:219`, independently of Location
classification. The R_X86_64_64 retarget case is explicitly in the self-test
(`:186`); type, symbol, duplicate-count and order controls remain.

Ran the actual embedded self-tests and the unchanged complete comparator
on independently constructed ELF64 pairs. R_X86_64_64 addend retarget,
RELATIVE retarget plus line change, ordinary-data change, duplicate
relocation and symbol change each correctly exit 1. Identical relocations
with only a Location line change exit 0. These exercise ELF parsing as well
as tuple comparison. The relay-788 acceptance defect is closed. I did not
repeat the full two-image rollback build or adopt the seat's build result
as my own.

## 4. xHCI exit row and RMRR evidence — CLOSED in additions; documentation OPEN

**xHCI row closed.** Design `:425` adds A2b, including first-match selection,
blocking controller 1 before rejecting controller 0, and the absence of an
armed guard. It matches `kernel/src/drivers/usb/xhci.rs:631`, `:639`, `:646`, `:2970`. The row
labels its evidence a code read rather than inventing a two-controller test.

**Original RMRR contradiction closed.** `kernel/src/drivers/iommu/mod.rs:906` now reports each
named USB controller, prioritizes withheld at `:920`, and describes blocking
conditionally on translation rather than claiming the controller stays
identity. Design §5 adds the withheld exception at `:553`, explains the lost
firmware keyboard service, and keeps the frames reserved (`:551`). This
matches the initial-table change for covered requesters on successful init.
R4-1's coverage qualification applies to effective RMRR blocking too.

**OPEN R4-3 — P2 documentation: the universal SMI/firmware claims exceed
the explicitly limited mechanism.** Design `:250` says legacy emulation
on any withheld controller is lost because its SMI enables are cleared;
`:558` repeats the premise, and `:566` says fallback companions have SMIs
off. Concrete counterexample: enumerate an OHCI, attempt VT-d, and end
NotDriven. Production records `Take::Ohci` without touching its MMIO
ownership/emulation registers (`kernel/src/drivers/iommu/mod.rs:2365`); its SMI enables were
not cleared. A UHCI whose readback stays on is another explicit code path
(`kernel/src/drivers/usb_firmware_logic.rs:245`). BME=0 does not establish SMI-off or prohibit
firmware from continuing CPU-driven emulation. Use per-kind/per-readback
conditions; state which service may be lost, rather than guaranteeing all
firmware emulation stopped. R4-2 also qualifies `:565`'s unconditional
“driver then owns” sentence.

Likewise design `:238`–`:241` promises detection of a firmware write between
reads. A BME set followed by a clear before the next sample leaves both
samples zero; a set after the final census has no later observer here.
The implementation correctly reports a set bit **when sampled**, but does
not detect every intervening or subsequent re-enable. Narrow the text;
this is not a request to enforce isolation against SMM.

Low-priority precision note: the wait is finite but is not an actual
one-second upper bound. `kernel/src/drivers/iommu/mod.rs:454` budgets 10,000,000 TSC cycles/ms;
`:2289` uses that for the 1000-ms take. At a 2.5-GHz TSC the timeout is
about four seconds, not design `:176`'s “up to 1 s.” Describe the conservative
uncalibrated bound accurately or use a calibrated time source.

## 5. Duplicated capability walk — CLOSED

`kernel/src/drivers/usb_firmware_logic.rs:107` and `kernel/src/drivers/usb/ehci_logic.rs:74` have identical bodies
after normalizing only the equivalent u8-to-usize conversion. Both reject
unaligned/below-0x40 pointers and cycles, bound traversal to 48 dwords, and
accept a legacy capability only when its eight bytes fit, through 0xf8.
A non-legacy header can be read at 0xfc; a legacy header there is refused.
That distinction is correct and shared by both copies.

The firmware tests cover 0xfc rejection, 0xf8 acceptance, no writes on a
malformed chain, and a loop (`tools/dma-isolation-logic-tests/src/lib.rs:471`).
#209's retained tests additionally cover misalignment and full-space loops
(`tools/ehci-logic-tests/src/lib.rs:1185`, `:1228`). Both suites pass. An independent
actual-function check of all 256 starting offsets also passes. Keeping the
copy is an acknowledged dependency choice, not a rule mismatch.

## 6. Remaining relay-788 items, regressions and prior art

The earlier closures remain within their reviewed scope, except for the
new paths identified above:

| Earlier item | Result and enforcing source rechecked |
|---|---|
| F1 RTL failed-fence fallback | CLOSED: `kernel/src/drivers/net/rtl8125.rs:418`, `:476`, `:483`; no ArenaOnly conversion of a driven fence failure |
| F2 vtd=off; F3 detailed DMAR failure | CLOSED: `kernel/src/drivers/iommu/mod.rs:1182`, `:1258`, `:1067`; prove off or refuse, never relabel damaged DMAR absent |
| F4 coverage | CLOSED for checked re-point (`kernel/src/drivers/iommu/mod.rs:2038`); new initial-table containment reporting bypass is R4-1 |
| F5 noncoherent publication | CLOSED: `kernel/src/drivers/iommu/mod.rs:1212`, `:262`; new blocked root uses the same flushed zero-frame allocator |
| F7 early xHCI evidence | CLOSED: `kernel/src/drivers/usb/quiesce.rs:265`, `:296`; readable handoff/SMI/halt checks retained |
| F8 eligible xHCI cleanup | CLOSED: `kernel/src/drivers/usb/xhci.rs:646`, `:3051`, `:3065`, `:3077`; guard, readable halt, block attempt and retained buffers unchanged |
| F9 STATE allocation and exit guard | CLOSED: `kernel/src/drivers/iommu/mod.rs:233`, `:1606`, `:2179`; fixed snapshot before Vec collection, only wrapper uses raw STATE lock; `kernel/src/test_harness.rs:45627` checks before success exit |
| Policy table, refusal sweep and F11 configurations | CLOSED: `kernel/src/drivers/vtd_policy_logic.rs:148`, `kernel/src/drivers/dma_isolation.rs:163`, `kernel/src/main.rs:857`; policy tests pass with/without vtd and the no-EHCI build passes |
| Four withholding cells | Predicates retained and updated (`kernel/src/test_harness.rs:51575`): require recorded early take/off, expected count, bound count, final domains and injected re-enable classification; all four compile. QEMU and round-three mutation probes were not rerun |
| Checked re-point and late-write refusal | CLOSED: `kernel/src/drivers/iommu/mod.rs:2033`, `:2062`, `:2083`, `:2105`; two checked rounds, cleanup and permanent unconfirmed record retained |

The required prior-art survey, licences, dates and trap bank are present
in design `:828`–`:862`, and CP-118–120 remain in
`docs/concurrency-pitfalls.md:4949`. Rechecked the relevant principles against
the [Intel EHCI 1.0 specification, §§2.1.7–2.1.8 and 5.1](https://www.intel.com/content/dam/www/public/us/en/documents/technical-specifications/ehci-specification-for-usb.pdf)
and [Linux's PCI USB quirks implementation](https://raw.githubusercontent.com/torvalds/linux/master/drivers/usb/host/pci-quirks.c).
The ownership protocol coordinates firmware/OS access; it is not a halt or
DMA-drain proof. Linux separately halts EHCI after handoff, and its UHCI
legacy-status mask agrees with this change. No third-party code was copied.
The survey's exact historical Linux/FreeBSD revision-date metadata was not
independently reverified in this round. Its generic T12 “quiesce only” row
at `:856` should also name §5's newly explicit withholding exception; the
source principle does not prove firmware emulation has stopped on every
fallback. This is part of the documentation qualification above, not a
missing prior-art section.

## Verification and limits

- `cargo test -p dma-isolation-logic-tests -p ehci-logic-tests -p vtd-state-logic-tests -p pci-logic-tests --features vtd`: **20 / 71 / 19 / 33 passed**, respectively.
- `cargo test -p dma-isolation-logic-tests` without vtd: **8 passed**.
- `cargo test -p xtask vtd_`: **2 passed**.
- Kernel `cargo check -Zjson-target-spec --features vtd,dma-isolation,usb-ehci,audio-hda,virtio-accel,accel-intel,power-quiesce`: **PASS**.
- Kernel check with `vtd,dma-isolation` and neither USB driver: **PASS**.
- Separate kernel checks for `neo-test-usb-ehci-vtd`, `neo-test-usb-ehci-vtd-five`, `neo-test-usb-ehci-vtd-fallback`, `neo-test-vtd-ehci-no-driver`: **all PASS**.
- Comparator self-tests, six independent ELF pairs, 256-offset capability check and restack comparisons described above: **PASS**.
- `git diff --check 8a9691dbb dc22decf6`: **PASS**.

No QEMU, silicon, full rollback image build, close-gate run or disk reclaim
was performed. No result from the seat's report is represented as an
independent run. The implementation branch was not changed.

Cleanup: removed the relay's detached `.relay-843-review` worktree, its generated probes/logs and Cargo output, and pruned worktree metadata; no output was created outside the worker folder.

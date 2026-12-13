<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 788 — Janus: OT-132 VT-d re-check 3

**Verdict: FAIL.** F6 is **OPEN** for firmware ownership across the BME-off
readback; the kernel's never-bind and driver-independent withholding changes
are **CLOSED**. Item 2's requested cell discriminator is **CLOSED**. F9 is
**CLOSED** within the now-documented detector scope. F10's relay-760
retargeted-RELATIVE counterexample is **CLOSED**, but the requested identical
relocation-table check is **OPEN**. Item 5 is **OPEN**: the previously reported
xHCI exit-table omission remains, and the new withholding path contradicts
the existing EHCI RMRR report/design.

Reviewed exactly `8d1ee1eea334e897daa1ea4b268c5cad8b8ee89a` through
`e6d3176f99d7b0539c4eca0e43cc12345ff236e5`, the two commits `175854cdd` and
`e6d3176f9` on `claude/ot131-ot132-vtd-in-images` (13 files, +489/-715).
The stack still contains `0e9223e1d82c0feb82c58146284bbc24221893df`.
**All implementation file:line references below are at `e6d3176f9`.**
Seat K's scope parser is not re-reviewed here.

Fetched and read the standing dispatch and relay-788 queue line. The RETURN
branch is `codex/ot132-vtd-recheck3-janus`, started from `origin/main` at
`a9ed8e581bf9e1396968b1d8b9f9acd7d29394ba`. Implementation reads and tests used
a detached worktree at the named head. Only this RETURN is committed.
RAG `127.0.0.1:8404/health` refused the connection; used direct reads and
exact-symbol searches.

## 1. F6 — withholding, binding and firmware: OPEN in part

**CLOSED: enumeration, ordering, the fallback latch, and the driver gate.**
`kernel/src/main.rs:824` calls `iommu::withhold_ehci` before `iommu::init`
(`:842`) and `block_withheld_ehci` (`:843`). The call needs only `vtd`, not
`usb-host` or `usb-ehci`. The withhold gate at
`kernel/src/drivers/iommu/mod.rs:2258` matches init's isolation gate at
`:1012`: a pre-init `Remapping` boot attempts VT-d; other classifications
return before VT-d writes. Without `dma-isolation`, the withhold is
unconditional, also preceding init.

The latch is set at `iommu/mod.rs:2266` before enumeration and never cleared.
The uncapped full PCI enumeration (`pci.rs:113`, `iommu/mod.rs:2280`) visits
all enumerated class `0c/03`, prog-if `00/10/20` functions, including standalone
UHCI/OHCI functions, not just same-slot companions or four driver candidates.
At `:2284` each COMMAND is read, BME is cleared if set, and COMMAND is read
again; all-ones is failure, not off. `pci.rs:1368` writes a dword with the
STATUS half zero. This happens before even the firmware-TE teardown at
`iommu/mod.rs:1164`, not merely before installing the new root.

`usb/ehci.rs:410` checks the sticky `ehci_withheld()` before arena setup or
`bring_up`; the only remaining call to `bring_up` is `:442`, with its BME
grant at `:500`. Thus the old early-failure → NotDriven → ArenaOnly bind
resurrection is gone. `init_after_iommu` and its call are removed. A
NotDriven result, `vtd=off`, preflight stop, detailed-DMAR rejection or late
startup failure cannot clear the latch. No kernel bind path for a withheld
EHCI was found. The cap of four now limits only the driver's refusal count;
it does not limit the early pass or blocking. No UHCI/OHCI driver bind was
introduced.

**CLOSED: table-selected blocked-domain attempt and honest failure handling.**
`vtd_policy_logic.rs:144`, `:154`, `:168` select Blocked on Remapping and
BmeOff otherwise for UsbWithheld. `iommu/mod.rs:2304` consumes that action;
`:2310` attempts every recorded function's checked `block_source_id`, even
if the early BME readback failed. There is no driver/cap/RMRR filter here.
`block_source_id` allocates its empty table before STATE (`:1883`), then
uses the existing checked re-point (`:1903`, `:2013`). The printed domain
comes from `context_domain`, and a failed block prints partial isolation
(`:2317`). A table entry readback is not proof that an invalidation which
failed nevertheless completed.

**OPEN, high priority: firmware can restore BME; a successful one-time
readback does not establish the claimed no-DMA interval or fallback.**
No handoff, SMI disable, halt, reset, or other ownership exclusion is done
by `withhold_ehci` (`:2251`, `:2284`). The design's argument at
`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:177` assumes BME remains off
while acknowledging that firmware still owns and programs the controller.
It does not establish that assumption.

Concrete permitted sequence, with no kernel driver bind:

1. Firmware owns an EHCI (`BIOS Owned=1`, `OS Owned=0`), has active legacy
   USB schedules, and has enabled its legacy SMI sources.
2. `withhold_ehci` clears COMMAND.BME and reads zero (`iommu/mod.rs:2286`,
   `:2288`); its recorded `off=true` is accurate at that instant.
3. A subsequent SMI enters the still-owning firmware's USB handler. It
   restores/enables PCI bus mastering while servicing/reinitializing its
   controller. Nothing in this path revoked its ownership or prevents that
   config write. This is an allowed firmware-owner action, not an assertion
   that the named laptops have such a handler.
4. On the success branch, DMA can resume before the blocked re-point:
   firmware translation is turned off at `:1164`, then the kernel builds
   and enables identity at `:1224`/`:1241`, and only after init returns does
   `main.rs:843` block the requester. On the fallback branch (e.g. unsupported
   SAGAW or `vtd=off`), `:1270` returns with no kernel translation state and
   `:2304` declines to block. The firmware-owned controller can then DMA
   physically for the remainder of the boot, despite the EHCI driver
   correctly refusing to bind.

This is particularly relevant to the actual operation being used: EHCI
1.0 §2.1.8 defines an SMI source for writes to PCI COMMAND; §5.1 leaves a
BIOS owner free to configure and use the controller. See the
[Intel EHCI specification, Table 2-4 and §5.1](https://www.intel.com/content/dam/www/public/us/en/documents/technical-specifications/ehci-specification-for-usb.pdf).
The inference is that the kernel's COMMAND readback cannot exclude a later
firmware config write. The triggering SMI need not run before the readback.

Therefore **leaving firmware as owner with BME off is sound only while BME
actually stays off**, not as the unconditional boot/fallback guarantee in
§4.1. After a successful, covered blocked-domain update, a later ordinary
BME grant is contained by VT-d. That does not protect the preceding interval,
a failed/uncovered block, or the NotDriven branch. Keep the approved
never-drive policy, but establish firmware exclusion or another durable
containment prerequisite before relying on it. A second transient BME
readback alone does not fix this sequence. Add a firmware-reenable
interleaving discriminator, including the NotDriven branch.

Other explicitly uncontained cases, not new independent findings:

- If COMMAND stays set or unreadable at `:2289`, the boot records failure
  and continues. A stuck-on requester can DMA before blocking and on the
  unblocked fallback. The code reports UNCONTAINED; it cannot force broken
  hardware to obey the clear.
- An uncovered requester (`repoint`, `:2018`), allocation failure or failed
  invalidation may not end blocked. These are reported partial, not proof
  of isolation. With BME staying zero they issue no new DMA; with the
  firmware restoration above they can remain exposed.
- BME clear is not a drain of transactions already issued. This design
  deliberately removed the halt; no in-flight DMA drain is established by
  its config-space readback.

The per-function line at `:2316` also prints the **saved** early `off` flag,
not current COMMAND. In the sequence above it can print `bme=0` after
firmware restored it. The later census does read current COMMAND
(`:1965`); the early observation should be labelled as such rather than
used as evidence of current BME.

## 2. Withholding cells and retirement of nofence: CLOSED for the requested check

The four scenarios are wired in `kernel/Cargo.toml:2545`, `:2549`, `:2552`,
`:2555`, dispatched at `test_harness.rs:6345`, registered in
`tools/xtask/src/main.rs:8466`, and given intel-iommu plus their respective
PCI topology at `:18987` and `:19346`. The no-driver feature does not depend
on `usb-ehci`. The fallback seam removes SAGAW-39 at `iommu/mod.rs:1094`
after the early withhold.

The shared predicate (`test_harness.rs:51525`) requires:

- exactly 4, 5, 4, or 1 PCI functions and matching recorded observations
  (`:51530`, `:51544`);
- each recorded BME-off and before-VT-d flag, fresh BME=0 and DID_BLOCKED
  (or no domain on fallback), `:51545`–`:51561`;
- zero bound EHCIs and the sticky withheld flag (`:51585`);
- translation disabled on fallback (`:51588`).

Removing the withhold call leaves an empty list and a false latch, so
**all four fail**, even if QEMU's initial BME was already zero and removing
the call also removes its BME-on seam. Removing just the production clear
while leaving the seam records `off=false` and leaves BME set, also failing.
The five-device case requires all five blocked, not just the fifth.

Executed a host probe compiling the **actual extracted** `withhold_ehci`,
blocking/getter routines and `run_ehci_withheld` predicate for each feature,
with mock PCI/config/domain services. All four baselines exited 0; all four
with the withhold invocation omitted exited 1. This verifies the predicates
against that mutation, not a QEMU boot or firmware ownership behavior.
All four real kernel scenario configurations also compile successfully.

Retiring `usb_ehci_vtd_nofence` is appropriate for the approved never-bind
policy: its production deferred fence/grant/schedule path has been deleted,
so its unfenced running-EHCI comparison no longer applies. Pure E11 tests
remain (66 EHCI host tests pass); the non-driven-IOMMU EHCI path and its
`usb_ehci_iommu` cell remain. The xHCI real-DMA fence/fault assertion remains
at `test_harness.rs:51667`, `:51723`. The new cells do not prove firmware
cannot restore BME, nor do these fixtures exercise OHCI hardware. Those
limits are not cured by retaining the retired nofence scenario.

## 3. F9 — lock acquisition, allocation and success-exit guard: CLOSED

`grant_allowed` and `grant_allowed_or_untranslated` now use `lock_state`
(`iommu/mod.rs:1587`, `:1596`); their fixed-set lookups allocate nothing.
`shutdown_plan` uses the wrapper at `:2164`, copies into a fixed MAX_UNITS
array, releases the guard at `:2170`, and only then collects the Vec
(`:2171`). Init refuses more than MAX_UNITS (`:1141`), so the bounded
snapshot does not silently truncate a successfully installed state.
The only raw `STATE.lock()` remaining in this module is the wrapper itself
(`:233`).

Re-ran the relay-760 shutdown allocation probe using the head's unchanged
extracted `shutdown_plan`, an instrumented host allocator and mock lock:
`units=1 allocations while STATE held=0 detected=0`. This closes the
previous actual allocation under an untracked raw lock. The earlier four
repairs stay intact: fixed unconfirmed set (`:128`, `:2085`), no missing-bus
allocation (`:2031`), fixed graphics SID copy (`:1734`), and pre-sized census
rows allocated outside STATE (`:1931`–`:1953`). Domain construction remains
outside the re-point lock. No new allocating STATE critical section was
found in the range.

The shared exit now checks the count **before writing success to the exit
port**, including callers that print PASS themselves rather than calling
`pass` (`test_harness.rs:45583`). Nonzero emits FAIL and writes EXIT_FAILURE
at `:45598`, then halts; it cannot fall through to success. The runner also
requires the success exit status (`tools/xtask/src/main.rs:23815`), so a
prior PASS line cannot mask this failure.

Design §4.5 E (`:420`–`:439`) now accurately distinguishes global heap
allocations from `with_frame_alloc` **entry**, and documents pre-entered
closures, cached slabs, arena spans, other CPUs, and a hypothetical raw-lock
bypass. It counts rather than panics. The actual hooks remain
`mm/heap.rs:126` and `mm/mod.rs:468`; holder matching is
`iommu/mod.rs:247`. This is not a claim to observe every frame/span/slab
allocation, nor a global ban on unrelated CPUs allocating. The old
counterexamples to that broader claim remain possible and are now expressly
outside the detector's stated coverage.

Scope note: §4.5 E's parenthetical “every cell” should be read as the VT-d
cell suite. Unrelated Q7c fault-success helpers still write the success
port directly (`test_harness.rs:13869`, `:13884`); their named configurations
do not enable VT-d. They are not evidence that every arbitrary combined
`neo-test` feature configuration has the invariant.

## 4. F10 — effective Location pointers and relocation equality: OPEN in part

**CLOSED: the original relay-760 retargeted-RELATIVE case.**
`scripts/ot132-killswitch-recipe.sh:123`/`:124` now consult separate relocation
maps for zero-stored file pointers and reject unequal effective pointers.
Both maps are retained at `:175`, and map equality contributes to failure
at `:178`. The self-test at `:162` contains the retargeted file pointer plus
line change and rejects it. Executed the unchanged comparator against the
same independent ELF pair retained from relay 760: **exit 1**, relocation
maps DIFFER, bad Location word at offset 16. The ordinary-data 1→2 pair
also exits 1; a line-only pair with identical RELATIVE relocations exits 0.

**OPEN, medium priority: this compares a filtered dictionary, not identical
relocation tables.** `elf()` only records SHT_RELA entries whose low r_info
is R_X86_64_RELATIVE (`:98`–`:104`). Other relocation types are silently
ignored; full r_info, ordering and duplicate entries are not compared.
`same_relocs = ra == rb` therefore does not enforce the queue's explicit
requirement that relocation tables be identical.

Executed counterexample with the actual, unchanged Python comparator:

1. Start with two ELF64 files with identical `.text`, `.rodata`, `.requests`
   and `.data`. `.rodata` contains `src/a.rs` followed by `src/b.rs`.
2. Each has a `.rela.dyn` entry at data VMA `0x4000`, type R_X86_64_64
   (`r_info=1`, symbol 0), for the zero-stored file pointer. Give the base
   addend `0x2000` and head addend `0x2008`. No stored-data byte changes.
3. Their raw relocation table bytes differ and their absolute relocation
   results name different source strings. The comparator prints
   `relocations: base=0 head=0 identical`, `.data ... differing bytes=0`,
   and **exits 0**.

This is a comparator acceptance defect, not a claim that the actual rollback
build emitted that relocation type. Compare the complete relocation tables
(including type/symbol/addend/target) or explicitly validate a supported-only
format and reject every unsupported entry before comparing its complete
records. Retain both the retargeted-RELATIVE and non-RELATIVE controls.

## 5. Remaining relay-760 items and regression scan: OPEN for documentation/evidence

**Still OPEN: the xHCI exit table omission already reported in relay 760.**
The table at design `:349`–`:362` is unchanged. Without `xhci-silicon`, let
controller 0 fail early quiesce and controller 1 quiesce successfully.
`usb/xhci.rs:631` selects controller 0 via first PCI match (`:673`), blocks
controller 1 at `:639`, and returns when `vtd_bind::arm` rejects controller 0
(`:646`, `:2978`). A quiesced controller exists, so this is not literally
A2's “no quiesced controller to choose”; it is a pre-guard selected-controller
rejection. Add the missing row. The code safely refuses that bind; the
remaining defect is the claim of an exhaustive table, not missing eligible
bind cleanup.

**New reporting/design regression: a withheld EHCI's RMRR is reported kept
in identity, then the controller is blocked.** Present a well-formed,
reserved RMRR scoped only to an EHCI, with working VT-d covering that SID.
The EHCI branch of `usb/quiesce.rs:133` records no quiesced outcome.
`iommu/mod.rs:905` therefore makes `all_quiesced=false`, and `:919` prints
`kept (a named controller did not quiesce: it stays identity)`. After success,
`main.rs:843` calls the unconditional table-selected block at
`iommu/mod.rs:2310`; DID_BLOCKED maps no RMRR. This line is now false.
Design §5 (`:465`–`:473`) also still requires confirmed quiescence before
retiring a USB RMRR, while the approved new §4.1/§6 explicitly blocks these
unhanded-off devices. Reconcile the policy text and per-RMRR evidence with
the new withholding decision and its firmware limitation. Frames remain
reserved; this is not a claim that the allocator frees them.

**The other earlier closures remain CLOSED, within their previous scope:**

| Item | Enforcement re-checked at this head |
|---|---|
| F8 and (d), eligible xHCI bind cleanup | `usb/xhci.rs:646` arms before arena/BAR exits; `:3051` requires readable HCH; `:3065` attempts blocking despite stuck BME; `:3066` reads the domain; `:3077` retains buffers when BME is not off. Code unchanged. |
| (a), grants derive from policy | HDA `audio/hda.rs:387`; Intel GPU `accel/accel_intel.rs:391`; virtio accel `accel/virtio_accel.rs:308`; xHCI blocked-row `usb/xhci.rs:2961`; EHCI now has the extra sticky refusal at `usb/ehci.rs:410`. No new production grant in withholding. |
| (b), represented policy matrix | `vtd_policy_logic.rs:139`; host oracle includes UsbWithheld's Blocked/BmeOff/BmeOff row and census observations (`tools/dma-isolation-logic-tests/src/lib.rs:42`, `:252`); 13 tests pass with vtd. |
| (c), refusal sweep and order | `dma_isolation.rs:163` includes Unknown; `vtd_policy_logic.rs:121` includes BmeOff in sweep actions; `main.rs:857` precedes block/net/USB and later grants. The range changes bridge explanation, not its preserved action or downstream enumeration. |
| F1, RTL failed-fence fallback | `net/rtl8125.rs:426`, `:483`, unchanged. |
| F2, run-entry vtd=off | `iommu/mod.rs:1158`, `:1178`, `:1254`: firmware teardown and proven-off outcome precede fallback. |
| F3, detailed DMAR rejection | `iommu/mod.rs:1060`, `:1072`: Unreadable before register work. |
| F4, enumerated requester coverage | `iommu/mod.rs:1380` and `:2018`: coverage gaps still refuse re-point. No wider scope-parser claim. |
| F5, noncoherent zero publication | `iommu/mod.rs:1205`, `:262`: flush mode before table construction; whole zero frame published. |
| F7, early xHCI evidence | `usb/quiesce.rs:265`, `:296`: handoff/SMI outcome and readable-HCH check unchanged apart from line movement. |
| F11, host feature configurations | dma-isolation tests pass both with and without vtd. |
| Checked re-point and late-write refusal | `iommu/mod.rs:2014`, `:2042`–`:2086`: late refusal, P-clear, two checked rounds, cleanup and fixed unconfirmed set retained. |

Relay 761's notice change correctly names physical versus paravirtual network
DMA (`dma_isolation_logic.rs:212`), and its failed-quiesce census line no
longer claims identity on an untranslated boot (`vtd_policy_logic.rs:108`).
No additional implementation regression was found in the two-commit diff
beyond the issues above. This is bounded source/build/host-test evidence,
not a silicon or QEMU pass.

## Prior art

The required survey and trap bank are present in design §11 (`:735`–`:769`),
with revisions, licences and dates. Its xHCI handoff/SMI-disable/halt principle
is still reflected in the unchanged xHCI path. I inspected the available
[Linux PCI USB quirks source](https://raw.githubusercontent.com/torvalds/linux/master/drivers/usb/host/pci-quirks.c):
its EHCI disable path also requests handoff, disables legacy SMIs and halts;
it does not substantiate the new one-time BME-only ownership argument.
The exact Linux revision named in the survey was unavailable through the
web tool, so I do not claim independently verified commit-date metadata
for it. Intel EHCI §2.1.8/§5.1 supports the firmware-ownership concern in
item 1. No third-party code was copied into the repository.

## Verification performed here

- `cargo test -p dma-isolation-logic-tests --features vtd`: **13 PASS**;
  without vtd: **8 PASS**.
- `cargo test -p vtd-state-logic-tests`: **19 PASS**.
- `cargo test -p ehci-logic-tests --features vtd`: **66 PASS**.
- `cargo test -p xtask vtd_`: **2 PASS**.
- From `kernel/`, `cargo check -Zjson-target-spec --features
  vtd,dma-isolation,usb-ehci,audio-hda,virtio-accel,accel-intel,power-quiesce`:
  **PASS**.
- `cargo check -Zjson-target-spec --features vtd,dma-isolation` (neither
  USB host nor EHCI driver built): **PASS**.
- Each of the four named EHCI scenario feature configurations, separately,
  with `cargo check -Zjson-target-spec --features <scenario-feature>`:
  **PASS**.
- Actual-function host probe of withholding plus the four shared predicates:
  **4 baselines PASS, 4 omitted-withhold mutations FAIL**. Mock hardware and
  domain services; not QEMU and not a bind/SMI simulation.
- Actual extracted shutdown snapshot with an independently instrumented
  host allocator: **zero allocations while STATE held**.
- Actual recipe Python self-tests: **PASS**. Independent line-only ELF:
  **PASS**; ordinary-data and retargeted-RELATIVE ELF pairs: **correctly
  FAIL**; changed non-RELATIVE relocation pair: **incorrectly PASS**.
- `bash scripts/ot132-killswitch-recipe.sh 0e9223e1d
  /tmp/janus-ot132-killswitch-788`: **PASS**. Actual image-A rollback
  settings; `.text` (1,612,293 bytes), `.rodata` (195,632 bytes) and
  `.requests` (384 bytes) identical. `.data` has 132 differing bytes in
  116 classified Location records. Independently compared **complete raw
  relocation sections**, not just the recipe's filtered maps: identical
  `.rela.dyn` (52,632 bytes; 2,193 entries), with identical data/rodata VMAs.
  Thus the remaining F10 acceptance gap is not an observed relocation
  difference in this actual rollback pair.
- `git diff --check 8d1ee1eea e6d3176f9`: **PASS**.

This worker has neither `qemu-system-x86_64` nor `xorriso`; no independent
QEMU or silicon run is claimed. No close-gate run, disk reclaim or change
to the implementation branch was performed.

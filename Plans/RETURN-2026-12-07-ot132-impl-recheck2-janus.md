<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 760 — Janus: OT-132 implementation re-check 2

**Verdict: FAIL — F6, F9 and F10 remain OPEN.** F8's reported cleanup defects
are CLOSED. The policy-consumer changes (a), refusal sweep (c), and eligible
xHCI bind-exit cleanup (d) pass, with the table omission identified below.
The previously closed findings stay closed within their previous scope (e).

Reviewed all eight commits in
`7495b9063b3ecc6d37288246365ecafdb8f5a03f..8d1ee1eea334e897daa1ea4b268c5cad8b8ee89a`,
18 files, +1379/-251, on `claude/ot131-ot132-vtd-in-images`. The stack still
contains the unchanged `0e9223e1d82c0feb82c58146284bbc24221893df` base.
**All implementation file:line references are at `8d1ee1eea`.** Read design
§4.5 first at `88608229b`, then its subsequent EHCI narrowing, the relay-724
RETURN, and the implementation/callers. This does not reopen Seat K's scope
parser review.

Fetched and read the dispatch exactly as requested. Its old design-review
RETURN names are superseded by this queue line's explicit relay-760 names.
Checked out `codex/ot132-impl-recheck2-janus` from `origin/main` at
`846aa7f41`; inspected and tested the implementation in a detached worktree.
Only this RETURN is committed. RAG :8404 refused the health connection;
inspection used named files and exact-symbol searches.

## F6 — EHCI before VT-d: OPEN

The original cap and late register-work defects are substantially fixed.
`main.rs:819` runs quiesce before `iommu::init` at `:837`.
`kernel/src/drivers/usb/ehci.rs:381` enumerates every EHCI without `take(4)`;
`defer` at `:617` runs the config-space BME/companion quiesce first, then
`:633` calls the new register phase. That phase maps the BAR (`:421`),
enables memory decode, runs `legacy_handoff_confirmed` (`:431`), writes
USBINTR=0 (`:433`), clears RS/ASE/PSE through `ehci_logic::stop`
(`ehci_logic.rs:763`), and accepts HCHalted only from a non-all-ones final
USBSTS (`ehci.rs:436`). The handoff helper actually reads back ownership
and SMI enables (`ehci.rs:1085`, `:1101`). This is real early register work,
not just the earlier config-only deferral.

On the successful Remapping path, halted controllers enter DEFERRED;
`init_after_iommu` splits off those beyond four before the arena check and
attempts their table-selected blocked re-point (`ehci.rs:706`, `:712`),
printing the domain read back (`:720`). Failed halts are excluded from that
list (`:641`). A failed re-point is reported as `blocked=false`, not proof
of blocking. The five-controller cell checks all five early BME/halt/time
observations and the fifth controller's BME/domain
(`test_harness.rs:51517`, `:51542`).

Three residuals prevent closure:

1. **Early failure is not sticky across the NotDriven fallback.** Start with
   a valid DMAR and an EHCI whose BME clears but whose early USBSTS remains
   readable with HCHalted=0. `defer` records it and prints “never driven”
   (`ehci.rs:634`, `:641`), without adding it to DEFERRED. Make VT-d take a
   proven-off NotDriven outcome, for example the supported `vtd=off` run
   entry (`iommu/mod.rs:1175`, `:1251`). Later `ehci::init` enumerates the
   controllers again (`ehci.rs:499`), selects `Plan::Run` (`:525`), and calls
   `bring_up(..., None)` (`:567`) without consulting EARLY_QUIESCE. That
   path **grants BME before its next handoff/halt** (`:861`). If the halt
   now succeeds it even binds the controller previously declared “never
   driven”; if it still fails, the grant already happened. Preserve the
   early failed/UNCONTAINED exclusion on every later policy branch. This
   is independent of whether the arena-only policy itself is allowed.

2. **The stated handoff narrowing is not acceptable as a quiescence proof.**
   At `88608229b`, §4.5 D required BIOS release and SMI-off readbacks before
   VT-d's first write. At the reviewed head the paragraph explicitly
   preserves E12's RMRR-only refusal. The code records the early verdict
   but checks only `halted` (`ehci.rs:633`, `:641`); its later
   `handoff_verdict` refuses only when `rmrr_scoped` is true
   (`ehci_logic.rs:949`, `ehci.rs:904`). Concrete case: no scoped RMRR,
   BIOS ownership and an SMI enable remain set after the attempted handoff,
   but BME=0 and HCHalted=1 read back. The controller is accepted as
   deferred, roots change, and a later bind can grant BME despite the same
   unconfirmed handoff. An SMI handler still owning the controller can
   reprogram/restart it; the absence of a reserved-memory descriptor is
   not evidence that firmware released it or cannot do so. In particular,
   before the later fence there is an identity interval. Rejecting only
   scoped RMRRs does not establish the early firmware-exclusion claim.
   Require the relevant handoff/SMI postconditions before calling this a
   passing quiesce; keep failures distinct from quiesced unbound devices.
   The five-controller cell prints `handoff` but omits it from `all_ok`
   (`test_harness.rs:51520`), so it cannot reject this case.

3. **“Every EHCI” still depends on building its driver.** In a kernel with
   `vtd,dma-isolation,usb-host` but without `usb-ehci`, present an EHCI with
   firmware BME=1 and a valid DMAR. The EHCI arm merely logs
   (`usb/quiesce.rs:132`); the actual call is gated on `usb-ehci` (`:171`).
   VT-d then writes registers with no EHCI early quiesce. There is no sweep
   on a successful Remapping state. The feature is independent
   (`kernel/Cargo.toml:2383`); the safety claim must either be implemented
   independently of driver binding/build availability or explicitly
   narrowed. A driver cap is now correctly separated from safety coverage;
   the driver feature gate is not.

These are source-path counterexamples, not reported hardware reproductions.
Add a failed-early-halt → NotDriven cell and a failed-handoff cell; the
five-successful-controller cell does not exercise either transition.

## F8 and (d) — xHCI failure guard: CLOSED for eligible bind exits

`kernel/src/drivers/usb/xhci.rs:639` blocks unbound quiesced controllers
before the arena check. `:646` arms the selected quiesced controller's guard
in `init`, before arena failure (`:658`) and BAR mapping (`:682`). The
guard survives `bring_up` and every returned error. It is disarmed only
after the running controller and its owned buffers have been installed
(`:872`, `:887`).

Cleanup now uses the same unreadable-aware predicate as Q4 for both polling
and the final halt read (`:3051`, `:3052`). An unreadable register prints
`halted=unreadable`, not “yes.” Before operational registers have been
touched, `halted=q4` explicitly denotes the previous early halt (`:3047`),
not a fresh MMIO read. COMMAND, MSI/MSI-X are cleared and checked (`:3059`);
the blocked re-point is attempted even if BME is stuck (`:3065`). The
printed domain comes from `context_domain` (`:3066`, `:3098`), including
none/fence/identity after an unsuccessful update. Stuck/unknown BME retains
all held buffers (`:3077`), and failed blocking prints partial isolation.
These fixes close every specific relay-724 F8 counterexample.

The guard cannot force broken hardware to halt or invalidate successfully.
Closure means the required attempt, truthful evidence, and failure handling
are present; it does not mean every hardware failure physically ends halted
and blocked. `context_domain` reads the table entry (`iommu/mod.rs:1906`),
not a stale hardware cache; a failed checked invalidation remains a failure.

The A1–A12 comparison is:

| Design row | Code at the reviewed head |
|---|---|
| A1, no controller | `xhci.rs:640`; no selected requester to guard. |
| A2, no eligible controller | Silicon selector filters by passing quiesce (`xhci_silicon.rs:139`); `xhci.rs:639` blocks the other passing outcomes. The actual no-controller message does not distinguish “none quiesced.” |
| A3, other quiesced controllers | `xhci.rs:2842`: table action, checked block, actual domain printed. Runs before arena/BAR exits. |
| A4, arena missing | `:658`, with guard already alive. |
| A5, BAR failure | `:682`, same guard, Q4 halt evidence. |
| A6, BME won't clear | `:688` → `:2912`; guard, including blocked attempt despite stuck BME. |
| A7, halt/reset/CNR/not-halted failure | `:742`, `:754`, `:761`, all return through guard. |
| A8, policy/fence refusal | `:770` → `:2929`, `:2943`, guard. |
| A9, grant refusal | `:772` → `:3118`, guard. |
| A10, DMA allocation/address failures | `:775`–`:823`; every handed-out buffer is held by the guard before subsequent fallible steps. The halted injection is `:853`. |
| A11, run timeout/failure after RS | `:858`, `:861`, `:866`; guard has the operational-register address. |
| A12, success | Controller installed at `:872`, guard disarmed at `:887`. Port enumeration thereafter is runtime work, not another fallible controller bind. |

**The table misses an exit:** `vtd_bind::arm(dev) == None`, returning at
`xhci.rs:647` / `:2978`. Without `xhci-silicon`, `find_xhci` chooses the first
PCI match (`:673`), not the first quiesced match. With controller 0 failed
and controller 1 successfully quiesced, controller 1 is blocked, then arm
rejects controller 0. A quiesced controller exists, so this is not literally
A2's “no quiesced controller to choose”; neither is it A6's post-arm BME
failure. Add that row (selected controller not quiesced/missing outcome).
It is a safe pre-bind rejection: the failed controller is intentionally
left in its early state/identity, never granted, and should not be forcibly
treated as a quiesced unbound controller. **The claim that the table
enumerates every exit is OPEN as documentation; eligible-bind cleanup is
CLOSED.**

The three cleanup cells now require halt evidence as well as BME=0,
DID_BLOCKED and zero USB devices (`test_harness.rs:52275`, `:52297`), covering
arena failure, failure while halted and failure after RS. Their predicates
were inspected, not run in QEMU here.

## F9 — no allocation under STATE and a complete guard: OPEN

**All four previously named sites are fixed:**

| Relay-724 site | Enforcement |
|---|---|
| Missing bus context table | `iommu/mod.rs:2028` refuses instead of allocating. |
| First unconfirmed insertion | Fixed `SidSet` (`:128`, `:153`), inserted at `:2083`; overflow makes membership fail closed (`:149`). |
| Graphics SID clone | Fixed-array copy at `:1731`, no heap clone. |
| Census enumeration | PCI enumeration and row capacity allocated before `lock_state` (`:1928`, `:1929`, `:1931`); pushes cannot exceed the reserved device count. Printing occurs afterward. |

`lock_state` does record the holder CPU (`iommu/mod.rs:232`); heap alloc
calls `note_allocation` (`mm/heap.rs:126`), and entry to `with_frame_alloc`
does too (`mm/mod.rs:468`). `test_harness::pass` fails a nonzero counter
(`test_harness.rs:15312`). The implementation counts, rather than panicking
in the allocator as the last sentence of design §4.5 E still says.

**Yes, this guard can miss allocations, including one existing real path.**

* `shutdown_plan` still uses **raw `STATE.lock()`**, then collects a Vec
  under that guard (`iommu/mod.rs:2157`–`:2160`). On a translated boot with
  at least one unit, invoke the power-quiesce snapshot
  (`drivers/quiesce.rs:65`). The allocation happens with STATE held but
  STATE_HOLDER remains `u32::MAX`; `note_allocation` therefore records zero
  (`iommu/mod.rs:247`). This is in image A's power feature dependency
  (`tools/xtask/src/main.rs:9285`, `kernel/Cargo.toml:498`). An executed host
  probe used the **unchanged extracted** `shutdown_plan` and
  `note_allocation`, a mock lock and an independently instrumented global
  allocator: `units=1 allocations while STATE held=1 detected=0`.
  `grant_allowed` and `grant_allowed_or_untranslated` also still use raw
  STATE locks (`:1582`, `:1592`), though their present bodies do not allocate.
  Route all acquisitions through the wrapper and build the shutdown Vec
  outside the critical section.
* The frame hook counts **entry to the allocator closure**, not each frame
  allocation. `BuddyAllocator::allocate_blocks` and `allocate_frame` have no
  hook (`mm/frame.rs:539`, `:633`). Concrete missed sequence in an in-module
  test: enter `with_frame_alloc` with no STATE holder, then acquire
  `lock_state`, then use the supplied allocator to allocate a frame. The
  only note ran before STATE was acquired. Two frame allocations inside one
  closure are also counted as one entry; a free/read-only closure is
  counted despite allocating nothing. This is a useful conservative lock
  entry detector, not the claimed per-allocation counter.
* Cached slab allocations return `Box::from_raw` without visiting the
  global heap hook (`mm/slab.rs:575`, `:607`). Populate a magazine before
  taking STATE, then allocate from it while holding STATE: no new heap or
  frame call records that allocation. Direct arena-span allocation likewise
  has no hook (`drivers/dma_arena.rs:163`). These are coverage limits, not
  allegations that the repaired four sites currently call these paths.

**Other CPUs:** an allocation by CPU 1 while CPU 0 holds STATE is deliberately
not counted (`iommu/mod.rs:248`). That is appropriate for detecting allocation
*by the lock holder*, rather than forbidding unrelated allocation everywhere.
A later CPU 1 holder acquired through `lock_state` is recorded as CPU 1;
the detector is not BSP-only. It is not a global “no CPU allocated while
STATE was locked” proof, and the raw shutdown path bypasses it on any CPU.

**Not every VT-d cell checks the count.** `run_usb_ehci_vtd`, including its
no-fence twin, prints PASS and calls `debug_exit(EXIT_SUCCESS)` directly
(`test_harness.rs:51675`). `debug_exit` has no allocation check (`:45591`).
Concrete discriminator: cause one counted allocation under `lock_state`
during that cell, then allow its normal device assertions to pass. The
counter is nonzero, but the cell still succeeds. Put the invariant at the
shared success-exit boundary or make every applicable cell use `pass`.

## F10 — kill-switch comparison: OPEN, with the original counterexample fixed

The recipe now fails a non-location initialized-data difference:
`scripts/ot132-killswitch-recipe.sh:107` classifies every differing four-byte
word, requires an aligned 24-byte record with a printable `.rs` string,
equal stored pointer/length fields, and positive line/column values; `:172`
feeds failure into the exit code. The original value-changing counterexample
is explicitly a self-test (`:143`, `:144`). Those self-tests passed here.
An independent ELF pair with identical text/rodata/requests and an ordinary
`.data` value changed from 1 to 2 now correctly exits **1**, bad offset 24.

However, the “other fields identical” check does not compare the effective
file pointers in the two ELFs. `elf(head)` discards its relocation map
(`:162`); `location_only` resolves pointers only with **base** relocations
(`:119`, `:166`). Comparing sixteen raw zero-containing bytes at `:126`
does not compare a relocated pointer's value.

Executed counterexample using the recipe's actual, unchanged Python
comparator:

1. Assemble/link two ELF64 files with identical `.text`, `.rodata` and
   `.requests`. Put both `src/a.rs` and `src/b.rs` in the same `.rodata`.
2. Give `.data` one aligned record `{stored_file=0, len=8, line=10, col=5}`.
   A RELATIVE relocation resolves its file pointer to `src/a.rs`.
3. In the second ELF change the relocation addend to `src/b.rs` and change
   line 10 to 12. Stored file/length bytes remain identical, but the record's
   effective **file field changed** as well as its line.
4. The comparator prints `differing bytes=1, all inside 1 panic Location
   line/column fields` and exits **0**.

This is narrower than the old wholesale `.data` exemption, but still violates
the requested exception. Resolve and compare each candidate record's file
field using **each ELF's own** addresses and relocations; reject changed
effective pointer/length or changed non-location relocation targets. Add
this relocation-changing pair alongside the existing self-test. The probe
does not claim that the reviewed build itself changed such a relocation.

## (a), (c), and (e)

**(a) CLOSED for relay 724's policy-consumer findings.** HD Audio now dispatches
on the action to choose remapped versus arena mode (`audio/hda.rs:387`);
state only supplies the arena/refusal reason. Intel acceleration has a
separate `Gpu` row (`vtd_policy_logic.rs:127`, `:138`) and requires Fence
before its existing hardware-containment proof and BME grant
(`accel/accel_intel.rs:391`, `:401`, `:429`). GOP Display remains separate.
Both unbound xHCI and its guard use `blocked_row`'s table lookup
(`usb/xhci.rs:2843`, `:2961`, `:3064`). Virtio acceleration checks the
Paravirtual action before BME (`accel/virtio_accel.rs:308`, `:318`); the
new cell checks the real consumer's refusing-state probe outcome, no ready
queue and BME=0 (`test_harness.rs:52365`).

The existing grants still derive from admission: block and virtio-net
(`block/mod.rs:801`, `net/mod.rs:51`), RTL8125 (`net/rtl8125.rs:426`, `:476`),
xHCI's fence immediately preceding its grant (`usb/xhci.rs:770`, `:772`),
and EHCI's Run/Defer selection (`usb/ehci.rs:474`) plus the deferred fence
verdict (`:770`). Hardware-proof checks can only further refuse. F6's
early-failure resurrection remains a separate missing hardware-history
check; its policy action really is ArenaOnly, not a bypass of the table.
The old direct xHCI BME helper is compiled only without vtd (`:683`).

**(c) CLOSED for the specified deny-list and order.** Unknown now runs the
sweep (`dma_isolation.rs:162`); `Action::sweeps` covers every action saying
BME must be off (`vtd_policy_logic.rs:111`). Classification defaults to
Unclaimed, including the former class-0x12 gap (`:188`); only the specified
bridges, memory controllers, SMBus and IOMMU-function exceptions return
None (`:176`). Display and USB4 remain explicit preserved rows. The sweep
names every preserved function and its BME (`dma_isolation.rs:278`), clears
only the COMMAND BME bit, and reads back stuck/all-ones as UNCONTAINED
(`:301`, `:303`). It still runs before block, net, USB, EHCI deferred bind,
RTL, HDA and acceleration (`main.rs:851`, `:852`, `:865`, `:867`, `:901`,
`:908`, `:918`, `:959`). The classifier KAT and Unknown policy rows pass.
As in relay 724, leaving Display/USB4 as firmware set them is the approved
preservation exception, not proof those functions are DMA-contained on a
refusing state. No new universal isolation claim is inferred from it.

**(e) CLOSED, retaining relay 724's qualifications.**

| Previously closed item | Re-checked enforcement |
|---|---|
| F1 RTL fallback after failed fence | `net/rtl8125.rs:426` only ArenaOnly falls back; failed fence refuses, grant checks unconfirmed at `:483`. |
| F2 run-entry vtd=off | Firmware teardown precedes the skip verdict; failure/readback still feeds outcome (`iommu/mod.rs:1175`, `:1251`). |
| F3 detailed DMAR rejection | Missing parsed units refine to Unreadable before register access (`iommu/mod.rs:1060`, `:1072`). |
| F4 enumerated requester coverage | `coverage_gaps` still derives the uncovered list (`iommu/mod.rs:1377`); repoint refuses it before context writes (`:2015`). No broader parser claim. |
| F5 noncoherent zero publication | Flush mode is set before table creation (`iommu/mod.rs:1202`), and `alloc_zeroed_frame` still publishes the whole zero page (`:262`). |
| F7 early xHCI capability/halt evidence | Incomplete/unreadable handoff rejected (`usb/quiesce.rs:278`); Q4 accepts only readable HCH (`:309`). This closure concerns early quiesce, as before. |
| F11 host configurations | Both dma-isolation host configurations pass again, including RemapFailed decoding only with vtd. |
| Checked re-point and late phase | Same P-clear → checked round 1 → high/low-P publication → checked round 2 → P-clear/cleanup algorithm (`iommu/mod.rs:2038`); late refusal precedes writes (`:2011`). Fixed-size results retain the unit loop (`:654`); unconfirmed overflow fails closed. |
| Boot order and test-only mutations | Early init remains before DMA drivers/AP startup (`main.rs:819`, `:837`, `:967`). New injections remain scenario-feature gated (`usb/xhci.rs:654`, `:852`, `:865`; `usb/quiesce.rs:162`; `iommu/mod.rs:1051`). No scenario feature was added to image A. |

The represented policy matrix, relay-724 (b), also remains CLOSED: the host
oracle now includes Gpu and UsbQuiesceFailed and passes. This run did not
repeat the previous 66-mutant experiment; that earlier count must not be
presented as a mutation test of the expanded matrix.

## Verification performed here

* `cargo test -p dma-isolation-logic-tests --features vtd`: **13 PASS**;
  without the feature: **8 PASS**.
* `cargo test -p vtd-state-logic-tests`: **19 PASS**.
* `cargo test -p ehci-logic-tests --features vtd`: **66 PASS**.
* `cargo test -p xtask vtd_`: **2 PASS**.
* From `kernel/`, `cargo check -Zjson-target-spec --features
  vtd,dma-isolation,usb-ehci,audio-hda,virtio-accel,accel-intel,power-quiesce`:
  **PASS**.
* Actual-function shutdown allocation probe: **miss reproduced** (one
  allocation while locked, detector zero). This was a host mock of the lock
  and allocator environment, not a kernel execution.
* Actual recipe comparator self-tests: **PASS**; independent ordinary-data
  ELF negative control: **correctly FAIL**; changed relocated file-pointer
  ELF negative control: **incorrectly PASS**.
* `git diff --check 7495b9063 8d1ee1eea`: **PASS**.
* `bash scripts/ot132-killswitch-recipe.sh 0e9223e1d
  /tmp/janus-ot132-killswitch-760`: **PASS**. Actual image-A rollback build
  settings; raw `.text` (1,612,293 bytes), `.rodata` (195,632 bytes), and
  `.requests` (384 bytes) identical. `.data` has 132 differing bytes in 116
  classified location records. Independently checked the actual pair's
  relocation maps: **identical, 2,193 entries each**, with identical data
  and rodata VMAs. Thus the F10 comparator gap is a demonstrated recipe
  weakness, not a hidden relocation difference in this observed rollback.

This worker has neither `qemu-system-x86_64` nor `xorriso`. No independent
QEMU or silicon run is claimed. The scenario assertions were reviewed;
their existence and host-test success do not cover the open sequences.

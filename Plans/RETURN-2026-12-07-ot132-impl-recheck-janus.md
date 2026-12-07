<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 724 — Janus: OT-132 implementation re-check

**Verdict: FAIL — changes still required.** Relay-706 F1–F5, F7 and F11
are closed for the cases reported there. **F6, F8, F9 and F10 remain open,
with substantial partial fixes.** The nominal policy matrix passes; the
universal claims about its consumers, the refusal sweep and xHCI failure
exits do not.

Reviewed `7d101b326bf42b418951d7ec04ac1c2175523323..7495b9063b3ecc6d37288246365ecafdb8f5a03f`,
all six named commits, 26 files, +1754/-306, still stacked on
`0e9223e1d82c0feb82c58146284bbc24221893df`. All implementation line numbers
below refer to **7495b9063**, including unchanged callers needed to check
the new universal claims. This does not reopen Seat K's scope-parser review.

Fetched and read
`Plans/DISPATCH-2026-12-05-relays-519-520-pr176-ot132-design.md` from
`origin/main`, then used relay 724's explicit RETURN filename and branch.
The RETURN branch was checked out from `origin/main` at `512f1b364`;
implementation inspection/builds used a detached worktree at the reviewed
head. Only this RETURN is committed. RAG :8404 was connection-refused;
discovery used the named files and exact-symbol searches.

## Relay 706, F1 through F11

“Old-code discriminator” below names the observable predicate that rejects
the previous behavior, with the same input/injection. The QEMU predicates
were inspected, **not executed here**; local executions are separately
identified in the verification section.

| Finding | Status at this head | Enforcement and discriminator against the old code |
|---|---|---|
| **F1 — RTL8125 fallback after failed fence** | **CLOSED** | `kernel/src/drivers/net/rtl8125.rs:419` takes the table action: only `ArenaOnly` selects physical fallback; a failed `fence_source_id` becomes `Fence::Refuse` at `:439`, and `bind_containment` turns that into a blocked mode at `:469`. `grant_bus_master` checks the unconfirmed mark at `:483` through `iommu/mod.rs:1420`. The refusing states cannot reach arena-only via the opt-in. `test_harness.rs:52080` injects round-1 failure, then round-1 plus cleanup failure, with opt-in true; `:52096` requires **no grant and BME=0**, and `:52100` requires the permanent unconfirmed mark. Old containment returned ArenaOnly and granted. This cell tests the real consumer using a stand-in PCI function, not an emulated RTL8125 chip. |
| **F2 — `vtd=off` without proven-off readback** | **CLOSED** | The early return is gone. `iommu/mod.rs:973` reads every unit, `:1044` disables firmware TE/QIE, `:1064` records the skip, and `:1140` runs `failure_path`. That path reads GSTS twice and PMEN (`:612`); the outcome receives those readbacks (`:1142`). The run-only token gate is `:865`. `vtd_off_firmware_te` installs firmware-like TE before isolation init (`main.rs:776`, `test_harness.rs:51778`); `test_harness.rs:52117` requires NotDriven/Disabled **and actual TES=0**. Old code reported NotDriven while TES stayed 1. The host state KAT also requires RemapFailed when a skipped unit remains on (`tools/vtd-state-logic-tests/src/lib.rs:322`). |
| **F3 — rejected detailed DMAR parse leaves Remapping** | **CLOSED** | `iommu/mod.rs:923` obtains the parsed unit list and filters empty lists; missing/unusable parsed DMAR records `outcome(Unreadable, ...)` at `:953` and refines isolation at `:961`. No register address is taken from the rejected parse. `vtd_dmar_unparsable`, `test_harness.rs:52146`, requires **Unreadable, zero block devices, firmware BME initially present, and final storage BME=0**. The old missing-cache return left Remapping and allowed block init. The cell forces the parsed result to None; it is an outcome-wiring test, not a malformed-byte parser test. |
| **F4 — production fences ignore DRHD coverage** | **CLOSED for the reported enumerated requesters** | DRHD bytes are retained for vtd builds (`acpi/dmar.rs:50`). `coverage_gaps`, `iommu/mod.rs:1260`, feeds each unit's segment/include-all/resolved scopes into `covering_unit` at `:1292`; `repoint` refuses an enumerated uncovered SID before context writes (`:1827`). Nonzero/missing DRHD segments refuse startup at `:1036`. `vtd_uncovered` injects an xHCI coverage gap (`:1300`); `test_harness.rs:52170` requires **BME=0, identity entry unchanged, zero USB devices**. Old code fenced and granted that requester. Segment-position host KATs are `tools/vtd-state-logic-tests/src/lib.rs:437`. This closes the original false fence proof, not a claim that an identity-table entry proves coverage for every function in the census. |
| **F5 — unpublished zero tables on ECAP.C=0** | **CLOSED** | The common capability result sets `FLUSH_NEW_FRAMES` before table construction (`iommu/mod.rs:1091`); `alloc_zeroed_frame` flushes every cache line of the zeroed page and fences before returning (`:166`). This covers sparse roots/contexts, the blocked root (`:1710`), and queue/status pages (`:578`). The existing `vtd_unbound_usb_blocked` cell now requires **zeroed > 0 and flushed == zeroed**, including the empty blocked root (`test_harness.rs:52313`), in addition to its DMA-fault leg. Old code had no whole-frame publication; restoring that omission while retaining the counters fails this predicate. This is publication-path evidence, not a simulation of stale RAM on a real non-coherent unit. |
| **F6 — EHCI early path actually runs late** | **OPEN, partially fixed** | `usb/quiesce.rs:162` now calls `ehci::defer_early` before VT-d; the existing EHCI cell checks `deferred_before_vtd` at `test_harness.rs:51486`. That temporal predicate fails on the old order. However, the early scan stops after four controllers (`ehci.rs:387`, cap `:79`), and its work is config-only (`:553`); halt/handoff still occur after remapping/fencing (`:798`, `:807`). See the concrete residual below. |
| **F7 — incomplete capability walk/all-ones halt accepted** | **CLOSED for early Q1–Q5** | `usb/quiesce.rs:268` rejects a stopped walk through `legacy_evidence`; `:269` rejects an unreadable legacy register, and `:300` uses `halted(...) == Some(true)`. Q5 still runs after any failure (`:229`). The new host KATs `tools/vtd-state-logic-tests/src/quiesce.rs:7` and `:17` require **incomplete walk => Handoff failure** and **USBSTS=0xffffffff => no halt evidence**. Old Q2/Q3 skipped the incomplete walk and old Q4 treated all ones as HCH=1. The new bind-failure guard has a separate recurrence of the all-ones test; that remains F8 below. |
| **F8 — chosen xHCI has no failure cleanup** | **OPEN, partially fixed** | `xhci.rs:647` arms a guard, and held Arc clones keep buffers alive through cleanup (`:734`, `:2886`). On the injected post-grant failure, the guard clears/readbacks BME and tries the blocked re-point (`:2938`, `:2955`); stuck BME retains the buffers and prints UNCONTAINED (`:2941`). The new cell requires **BME=0 and DID_BLOCKED** at `test_harness.rs:52194`, which the old path fails. But pre-guard exits leave the chosen requester identity, and halt evidence is still unsound on one guard path. Details below. |
| **F9 — allocation under STATE** | **OPEN, partially fixed** | Fence/graphics construction now drops STATE before allocating (`iommu/mod.rs:1478`, `:1504`); blocked-root construction is outside it (`:1708`), and invalidation results are fixed arrays (`:523`). An allocator-under-lock discriminator would now pass those ordinary construction/round paths and fail the old ones. It still fails on `repoint`'s context allocation (`:1840`), first unconfirmed-mark insertion (`:1907`), graphics SID cloning (`:1560`), and translated census enumeration (`:1760`). See concrete sequence below. No allocation-under-lock runtime guard/test was added. |
| **F10 — insufficient kill-switch recipe** | **OPEN, partially fixed** | The recipe now uses the actual dev/opt-3/one-CGU/UB-check settings (`scripts/ot132-killswitch-recipe.sh:37`) and raw .text/.rodata/.requests equality (`:80`); differing immediates fail (`:56`). This removes the old release-profile and erased-constant defects. Independently running it against `0e9223e1d` passes at this head. But **all .data differences remain non-failing** (`:86`), without proving they are panic locations. The executed counterexample below is still accepted. |
| **F11 — vtd host configuration fails** | **CLOSED** | `tools/dma-isolation-logic-tests/src/lib.rs:284` includes RemapFailed in both sweeps; `:303` expects code 5 to decode to it only with vtd. Locally the old source's exact round-trip test fails with exit 101 (RemapFailed vs Unknown), while the head's vtd configuration passes all 12 tests. The non-vtd configuration passes all 8. |

## Concrete residuals in the original findings

### F6 — early BME cleanup is capped and does not implement Q2–Q4

Boot a `vtd,dma-isolation,usb-ehci` kernel with five EHCI functions and
firmware BME=1 on all five. The early PCI enumeration sees them, but
`ehci::find_all` takes only four (`kernel/src/drivers/usb/ehci.rs:375`, `:387`).
`quiesce_all` only logs its EHCI branch (`usb/quiesce.rs:132`). The fifth
function therefore retains BME through `main.rs:837` / VT-d's firmware-TE
disable and new-table enable. There is no refusal sweep on the successful
Remapping state. A driver binding cap must not cap the early safety sweep.

For the first four, the original late-BME window is fixed. But
`ehci::defer` deliberately performs **no handoff or register write** (`:553`);
`ehci_logic::quiesce_for_defer` only clears EHCI/companion BME (`:1045`).
With firmware's schedule running and legacy ownership/SMIs still set,
VT-d changes roots before the later confirmed handoff/halt at `ehci.rs:798`
and `:807`. This does not establish the early halted/SMI-disabled condition
or the posted-request argument promised by design §4.1 (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:158`,
`:161`, `:169`). A BME=0 readback proves the narrower condition only.

Required discriminator: all five BME readbacks before the first VT-d write,
plus EHCI halt/handoff/interrupt readbacks before that write. The new
`deferred_before_vtd` predicate establishes timing for the capped config-only
path; it does not establish those postconditions.

### F8 — uncovered exits and a false halt readback

On a Remapping boot, successfully quiesce and select xHCI, then exhaust the
DMA arena before `xhci::init`. `block_unbound` excludes the selected BDF
(`kernel/src/drivers/usb/xhci.rs:2781`); the arena failure returns at `:620`,
before any guard exists. The selected but unbound controller stays identity
with BME=0. Similarly, a BAR-map failure at `:638` precedes the guard at
`:647`. Both violate the requested blocked-on-bind-failure condition, even
though early quiesce still prevents new DMA. Cover these exits too.

After the guard is armed, let bring-up fail and let operational MMIO become
unreadable while config space still responds. The guard's HCH poll at
`:2935` treats **0xffffffff as halted**, exactly the evidence rejected in
the fixed early Q4. If HCH remains zero instead, it can also proceed with
`halted=Some(false)`; it makes no halt-success requirement. A successful
BME clear and blocked re-point establish containment, not that the
controller halted. If BME is stuck, the guard correctly retains buffers and
reports UNCONTAINED, but returns before a blocked re-point (`:2952`). If
the re-point fails it correctly reports partial isolation; the suffix
“still identity” at `:2966` is not generally true after an earlier successful
fence or a failed checked update that cleared P.

`vtd_xhci_bind_fail` injects at `:810`, **before setting Run** at `:816`, and
its assertion reads only BME/domain/device count (`test_harness.rs:52185`).
It therefore closes the ordinary post-grant cleanup example, but cannot
prove the arena/map exits, cleanup of a running controller, or truthful halt
evidence. Add these discriminators; use the same unreadable-aware predicate
as early Q4. On proven-off/no-IOMMU boots the expected condition is halted
and BME=0, with no blocked domain to claim.

### F9 — first unconfirmed failure still allocates inside the lock

Boot with one covered requester and an arena, then fail round 1 and cleanup
on its first fence. `fence_source_id` holds STATE from
`kernel/src/drivers/iommu/mod.rs:1467` through `repoint`. The initially empty
`unconfirmed` Vec (`:1175`) grows at `:1907` while that guard remains held.
This is the exact failure path that must publish the permanent grant ban.
The new RTL8125 cell exercises that logical path, but has no lock/allocation
oracle. Independently, a successful translated boot always reaches census,
which calls allocating `pci::enumerate_all` at `:1760` under the guard from
`:1754`. `narrow_graphics` clones its Vec under STATE at `:1560`, and the
unplaced-bus branch still allocates a context frame under it at `:1840`.

Preallocate bounded bookkeeping/context resources or reject an unplaced
requester, and snapshot/enumerate outside STATE. An allocator assertion while
STATE is held must stay quiet on **success and failure**, including the
first unconfirmed mark. This remains the design §4.3 allocation-scope
violation; no deadlock is inferred.

### F10 — actual comparator still accepts a behavioral data change

Executed the Python comparator extracted unchanged from the head's recipe
on two assembled ELFs. Both have identical code that reads `value` from
`.data` and exits with it, identical rodata and requests; one initializes
`value` to 1, the other to 2. Execution exits **1 vs 2**. The comparator prints
`.data: base=4 head=4 differing bytes=1 (reported, not a failure: source locations)`
and exits **0**. That byte is an application value, not a source location.

The real paired rollback build at this head has identical .text (1,612,293
bytes), .rodata (195,632) and .requests (384), and 109 differing .data bytes.
That is good evidence for the executable-code rollback. It does not prove
those 109 bytes are all permitted metadata. Design §9 still permits only
panic Location differences (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:518`).
Classify/validate permitted location records and fail other initialized-data
changes; don't exempt the entire section. The real .text SHA-256 was
`02c0fbcd3ac70a17949cfa2cfd1bc09ac5bdd44b6125b8d2b300c0e03c3ec922`.

## New structure: the five requested checks

### (a) All grants derive their policy from the table — OPEN

The current storage/net normal-boot entry points read the table before
probing (`block/mod.rs:798`, `net/mod.rs:48`); RTL8125's fence, xHCI's fence
and EHCI's plan consume its action (`rtl8125.rs:423`, `xhci.rs:2860`,
`ehci.rs:421`). Hardware proof checks such as “did the fence complete?”
appropriately remain outside the state/class matrix.

The literal “no second local decision” claim is nevertheless false:

- **HD Audio** uses the table only for an early Refuse filter
  (`audio/hda.rs:388`), then the existing full isolation-state match at
  `:396` independently chooses remapped vs either arena mode and repeats
  the refusals. Today it agrees with the table. For a concrete structural
  discriminator, change only Audio/Remapping from Fence to ArenaOnly: after
  the table filter, this driver still chooses remapped admission. The cell
  KAT catches that table edit, but does not prove the consumer derives its
  selected mode from the action. Dispatch on that action, with state used
  only to name the arena-only reason.
- **Unbound xHCI** chooses blocked vs no action by `iommu::enabled`, not
  `action(state, UsbUnbound)` (`xhci.rs:2777`); the failure guard makes the
  same independent choice (`:2954`). These happen to agree on ordinary
  current states; they are still local policy branches.
- **Intel acceleration** keeps its separate `containment_armed` decision
  before granting BME (`accel/accel_intel.rs:384`, `:412`); it never consumes
  this table. Its hardware containment guard remains valuable and should
  not be replaced by a nominal Display/Identity action. Separate GOP
  preservation from new GPU work in the policy if “every DMA driver” is the
  intended scope.
- **virtio acceleration** has a real bypass: with
  `vtd,dma-isolation,virtio-accel`, decide Unreadable or RemapFailed and
  present a matched device with the four required vendor capabilities.
  Block/net refuse, but `main.rs:959` → `ai/mod.rs:131` →
  `accel/mod.rs:362` → `pci.rs:423` still calls
  `accel/virtio_accel.rs:257`, which unconditionally grants BME at `:302`
  and can configure a queue at `:340`. Neither the table nor the refusing
  state is consulted. The census/fault hold is even earlier (`main.rs:940`).
  This driver is not in image A's current feature list; it is an existing
  optional path that defeats the new universal claim, not a new image-A
  regression. Give it an explicit class/policy and a refusing-state cell.

### (b) The matrix and a single wrong cell — CLOSED for the represented matrix

`vtd_policy_logic.rs:90` matches design §6's nominal class rows:
USB/EHCI bound Fence/ArenaOnly/Refuse, quiesced unbound
Blocked/Halted/Halted, USB4 AsFirmware throughout, both RTL opt-in rows,
Wi-Fi, paravirtual/storage, GOP display, audio and unclaimed functions.
For USB4/unclaimed on Remapping, AsFirmware preserves BME while the initial
context is identity; it does not mean physical DMA. Display narrowing and a
failed quiesce are additional hardware/driver conditions, not proved by a
nominal class cell. PIO rows need no DMA action.

`Unknown` selects exactly the same column as Unreadable/RemapFailed
(`:106`, `:111`), including their explicit Display/USB4 exceptions.
The host oracle has independent literal expectations for 11 class variants
and all six states (`tools/dma-isolation-logic-tests/src/lib.rs:31`, `:47`).
I compiled the real oracle against temporary copies of the real policy,
changed **one state/class result at a time** to a different action, and ran
`policy::the_design_table_cell_by_cell`: baseline passes; **all 66 single-cell
mutants fail**. This is stronger evidence than merely observing a green KAT.
It proves the represented matrix, not classifier completeness or consumer
use; (a) and (c) are counterexamples to those stronger claims.

### (c) Refusal sweep order, completeness and preservation — OPEN overall

**Order and known-class operation pass:** `main.rs:851` calls the sweep
before block (`:852`), net (`:865`), USB (`:867`), EHCI deferred bind (`:901`),
RTL8125 (`:908`), audio (`:918`), and accelerator init (`:959`). For a
classified Refuse function, `dma_isolation.rs:265` reads COMMAND, writes
only COMMAND with BME cleared at `:270`, and reads it back at `:271`;
stuck/all-ones readback is UNCONTAINED (`:272`). An initially zero bit is
already a readback and needs no write. The shared dword helper preserves
decode and writes zero to the STATUS half. The filter at `:262` leaves
table-allowed functions untouched; the host classifier KAT explicitly
checks display, USB4 and bridges are excluded (`tools/dma-isolation-logic-tests/src/lib.rs:123`).

Two completeness failures remain:

1. **Unknown skips the sweep.** `refuses_all_dma` adds a local
   `s != Isolation::Unknown` exception (`dma_isolation.rs:170`). With an
   undecided state and storage COMMAND.BME=1, `hold_if_refusing` returns at
   `:204`, although the table says Refuse and block init refuses. Firmware
   BME remains 1. Normal boot should decide a state first, so this is a latent
   fail-closed gap, but it contradicts the explicit undecided-state promise
   added to design §6 at `:351`.
2. **Unclaimed is not a complete fallback.** `classify` returns None for
   entire unlisted classes (`vtd_policy_logic.rs:147`), and None bypasses
   the sweep (`dma_isolation.rs:262`). Present a DMA-capable function with
   class `0x12`, no kernel driver, and firmware BME=1; choose RemapFailed.
   It is the design's “any other DMA-capable function no driver binds” row,
   but it remains bus-mastering without UNCONTAINED. The narrow current
   classifier tests do not cover it. Preserve the explicit infrastructure
   exceptions, but do not equate an unknown class with an incapable master.

An executed host probe used the **unchanged extracted**
`refuses_all_dma`, `hold_if_refusing` and `strip_bus_mastering` functions,
the actual policy/Isolation modules and fake PCI config access. It read back:

```text
Unreadable, storage, initial BME=1   -> final BME=0
RemapFailed, storage, initial BME=1 -> final BME=0
Unknown, storage, initial BME=1     -> final BME=1
RemapFailed, class 0x12, BME=1      -> final BME=1, no stuck function reported
```

**Display and USB4:** leaving their config unchanged is exactly the reviewed
§6 exception and avoids intentionally cutting scanout/firmware tunnels. It
is safe as a **preservation policy**, not proof of DMA isolation on a
refusing state. Unreadable can hide firmware translation; RemapFailed says
one unit is not proven off. A firmware-active display or USB4 requester may
still bus-master through unknown tables, and USB4 tunnel traffic is not
contained by this sweep. Therefore **no universal memory-safety/I-14(c2)
claim is justified for them**. The table and summary now disclose the
exception; accepting it remains the stated design policy. Likewise, a stuck
bit is an explicit uncontained condition, not a successful refusal.

### (d) xHCI failure guard leaves halted and blocked on every exit — OPEN

F8 above gives the arena/map exits, the unreadable/failed halt poll, and
blocked-repoint failure. The new guard handles the common post-grant path
and preserves buffer lifetimes for stuck BME, but the single new cell proves
only BME/domain cleanup after a failure injected while still halted. It
does not justify “every exit.”

### (e) Relay-706 passes retained — CLOSED, with the same qualifications

- **Boot order:** ACPI/table classification still precede early quiesce and
  VT-d (`main.rs:768`, `:782`, `:819`, `:837`); ordinary driver starts remain
  after it, and AP bring-up remains after `note_aps_starting` (`:967`). EHCI
  early cleanup is an improvement, with the F6 residual stated separately.
- **Checked re-point:** the common algorithm still clears P, performs
  checked round 1, writes high then low/P, performs checked round 2, and
  clears P plus cleanup on failure (`iommu/mod.rs:1862`). Every live context
  writer still calls it; `set_context` is used only by initial identity
  construction (`:1192`). The result vectors became bounded arrays without
  dropping a live unit: init refuses more than eight units (`:1027`).
  The first unconfirmed mark still blocks the existing xHCI/RTL grants;
  its allocation is F9, not a lost invalidation check. All-unit failure
  position/round KATs still pass.
- **Late re-point:** `repoint` still checks the AP phase before context
  writes (`:1823`); `late_repoint_refused` retains the product behavior and
  the separately compiled no-arming test (`:1447`). Domain construction can
  precede this refusal, but no late context entry is changed. The product-refusal cell still checks false plus DID=1
  (`test_harness.rs:52055`). **Correction to relay 706:** this cell does not
  compare both raw context words; the unchanged-entry proof here is the
  source ordering. No stronger raw-entry discriminator is claimed.
- **Test seams:** `INJECT_*` and the normal late-guard arming bypass remain
  neo-test gated (`iommu/mod.rs:504`, `:1440`); failed-completion injection
  still occurs after the real hardware round (`:559`). All six new scenario
  features include `neo-test` (`kernel/Cargo.toml:2566`), and are registered
  as the named cells (`tools/xtask/src/main.rs:8575`). The firmware-TE,
  unusable-DMAR, coverage-gap and missing-fb mutations are gated by their
  exact scenario features (`main.rs:776`, `:831`; `iommu/mod.rs:943`,
  `:1300`). The xHCI forced failure is a feature-constant branch (`xhci.rs:810`)
  whose false product value has no failure effect. No scenario feature is
  added to the product list. QEMU's timeout seam still models a failed
  reported completion, not a genuinely wedged multi-unit fabric.
- **Rollback:** new driver actions remain vtd-gated, and the independent
  product-shaped rollback builds retain raw code/rodata/requests equality
  against the stacked base. F10 limits the initialized-data proof, not this
  observed equality. Fault draining remains bounded and process-context;
  no new ISR or governance-lock caller was introduced.

## Verification performed here

- `cargo test -p dma-isolation-logic-tests --features vtd`: **12 PASS**;
  without the feature: **8 PASS**. Independently compiled old source's
  round-trip KAT: **expected FAIL**, exit 101.
- `cargo test -p vtd-state-logic-tests`: **19 PASS** (including the
  added missing-framebuffer outcome row).
- `cargo test -p ehci-logic-tests`: **66 PASS**; with `--features vtd`:
  **66 PASS**. `cargo test -p xtask vtd_`: **2 PASS**.
- Independent 66-cell mutation sweep: **baseline PASS; 66/66 mutations
  rejected**. Actual-function fake-PCI sweep probe: the two open cases in
  (c) reproduced. These were host probes, not hardware runs.
- `cargo xtask image-kernel-build`: **PASS**, image A's actual configuration.
  From `kernel/`, `cargo check -Zjson-target-spec --features
  vtd,dma-isolation,usb-ehci,audio-hda,virtio-accel,accel-intel`: **PASS**,
  covering the optional driver paths discussed above.
- `bash scripts/ot132-killswitch-recipe.sh 0e9223e1d /tmp/janus-ot132-killswitch-724`:
  **PASS on its declared raw-section criterion**, results above. Actual
  comparator's non-location .data negative control: **incorrectly PASS**,
  despite executions exiting 1 vs 2.
- `git diff --check 7d101b326..7495b9063`: **PASS**.
- This worker has neither `qemu-system-x86_64` nor `xorriso`; **no QEMU or
  silicon runs performed here**. Seat R's reported 38 cells at four CPUs
  under QEMU 10.2.3 and 8.2.2 are reported evidence, not independent runs
  by Janus. Their green result does not cover the concrete residuals above.

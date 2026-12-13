<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 761 — OT-132 fix round 2: containment re-check (Depak)

**MODEL:** DeepSeek. **This is the second-reader containment re-check of Seat R's relay-724/725
fix round, not the mechanics review.** Janus covers the mechanics (relay 760). Read the named
dispatch from `origin/main` (`Plans/DISPATCH-2026-12-05-relays-519-520-pr176-ot132-design.md`);
as for relay 725, its section 520 is the earlier BE211-arena design read, so the task text is the
relay-761 queue line.

- **Reviewed head:** `8d1ee1eea334e897daa1ea4b268c5cad8b8ee89a` on
  `claude/ot131-ot132-vtd-in-images`.
- **Range:** `7495b9063b3ecc6d37288246365ecafdb8f5a03f..8d1ee1eea` (8 commits, 18 files, +1379−251;
  still stacked on `0e9223e1d82c0feb82c58146284bbc24221893df`, unchanged).
- **Design:** `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md` §4.5 (new, `88608229b`), §6, §7, §8;
  I-14 (`docs/complexity-governance.md:85`); CP-77/CP-118..120.
- **Method:** read the range and the full head files; ran the pure host suites at the head in a
  detached worktree (`/home/logans/workers/depak-ot132`):
  `cargo test -p dma-isolation-logic-tests --features vtd -p vtd-state-logic-tests -p ehci-logic-tests`
  — **13 + 66 + 19 = 98 passed, 0 failed**. **No QEMU cell, CI run or hardware run was performed
  here.** The QEMU statements below are code/assertion reads; the PM/Janus should run the gate.

## Verdict

**OPEN, narrow.** The relay-725 containment failures are closed in the paths they named: the
refusal sweep is a deny-list, and the BE211, the stuck bit and the graphics domain now print what
holds. Four truth/wording items remain, **none a new DMA reach**:

1. **N2/N3 (P2, screen truth).** A quiesce-failed USB controller's census line still says
   `identity` on every state, including the boots where there is no identity domain
   (`iommu-not-driven`, `no-iommu`) or the domain is `unknown` (`tables-unreadable`,
   `remap-failed`). The same line's `domain=` field says `physical`/`unknown`, so the line
   contradicts itself on the preflight/refusing evidence boots.
2. **N1 (P2, disclosure/assumption).** Of the four exemptions, SMBus, the memory controller and
   the IOMMU function are safe (none is a DMA requester); **a bridge is not a "non-DMA function"**
   — its Bus Master Enable gates its forwarding of downstream memory requests to its primary bus.
   The sweep leaves bridges as firmware set them, so the exemption is safe only while every
   downstream function is enumerated and swept (and none appears later), and it forgoes using the
   bridge to contain a stuck downstream bit. The boot calls the bridge "not a DMA driver's
   function" and the hold line groups it under "non-DMA functions"; neither is an accurate
   statement of what a bridge with BME=1 can do.
3. **Residual (P3, notice).** The new notice's "USB, network and audio DMA run in the fenced arena
   only" is false for a paravirtual NIC on a `no-iommu`/`iommu-not-driven` boot: §6 puts
   virtio-net in `Physical`, and it never uses `dma_arena`. The old storage/graphics overclaim is
   fixed; the word "network" is still broader than the arena.
4. **Residual (P3, design §8).** The `vtd=off` sentence is corrected. §8 V1 is not: it expects
   `isolation=no-iommu reason=no-iommu-table`, which no boot prints. A no-DMAR boot prints
   `dma: isolation=no-iommu notice=true dmar=false …` and `vtd: not started (isolation=no-iommu)`;
   `iommu::init` returns at the isolation gate before recording an outcome, so
   `Reason::NoIommuTable` is never recorded. §4.5 E also says the allocators "panic" when `STATE`
   is held; they count and the cell fails instead (no panic).

## N1 — the refusal sweep is a deny-list

**Deny-list and completeness: CLOSED.** `classify()` returns `None` only for
`(0x05, _)` memory controllers, `(0x06, _)` bridges, `(0x0c, 0x05)` SMBus and `(0x08, 0x06)` an
IOMMU function (`kernel/src/drivers/vtd_policy_logic.rs:158-190`, arms at `:176`, `_ =>
Some(Class::Unclaimed)` at `:188`). Every other class is a table row, and on the refusing states
`action()` maps it to `Refuse` (`:149-156`) unless it is display or USB4 (`AsFirmware`). The sweep
clears exactly `Action::sweeps()` = `Refuse | Halted | Blocked | QuiesceFailed`
(`:109-116`; `kernel/src/drivers/dma_isolation.rs:267-295`), writes COMMAND once as a dword with
STATUS half 0 and reads it back (`:297-318`). The old allow-list hole is gone.

**Each left function is named: PASS.** Every non-swept function prints its own BDF, class and the
BUS-master bit that was left (`dma_isolation.rs:282-295`); the hold line counts them and how many
have BME on (`:214-223`). The reason text for a deny-listed function is
`not a DMA driver's function` (`:289-292`); see the bridge point below.

**The four exemptions.**

- **Memory controller (`0x05`), SMBus (`0x0c05`), IOMMU function (`0x0806`): safe.** None initiates
  memory traffic as a PCI requester; their BME bit is not the control that matters. The IOMMU's
  translation is governed by TE/failure-path, not by this bit, so leaving it is not a new reach.
- **Bridge (`0x06`): OPEN (P2, disclosure/assumption), not a new reach on a fully enumerated
  boot.** A PCI-to-PCI bridge is not a requester, but its Bus Master Enable gates whether it
  forwards downstream memory requests to its primary bus. With BME=1 the bridge will forward DMA
  from any downstream function whose own BME is set. The sweep clears every enumerated downstream
  function's BME, so on a normal boot nothing is forwarded; the exemption is safe only under the
  unstated assumptions that `pci::enumerate_all()` covers every present function (it scans all
  256 buses: `kernel/src/drivers/pci.rs:113-131`) and nothing is hot-added after the sweep. It also
  means the sweep does **not** use the one lever that would contain a downstream function whose
  BME is stuck. The design's "non-DMA deny-list (bridges, …)" (`DESIGN … ot132:344-348`) and the
  hold line's "non-DMA functions" (`dma_isolation.rs:215`) are too strong; a bridge is a
  forwarding path, not a non-DMA function. Fix direction: say "bridges left as firmware set them
  (forwarding; downstream functions above)" and state the enumeration/no-hotplug assumption in
  §4.5 C/§6; or clear bridges on a refusing state except the path to the display/USB4 the design
  deliberately keeps. (Clearing every bridge would also cut the display/USB4 path, which is why
  this is a stated trade, not a free fix.)

**Display and USB4: PASS.** Display is `Identity` on `Remapping`, `Physical` on
`NotDriven`/`NoIommu`, `AsFirmware` on the refusing states (`vtd_policy_logic.rs:126-143`,
`:149-155`), matching §6 (`DESIGN … ot132:414-426`). USB4 is `AsFirmware` in all three columns; its
domain stays identity (`build_identity` placed it) and the kernel does not start or stop it, which
is the design's "identity (not quiesced)" / "as firmware left it" behaviour. The census prints
`domain=identity` and `policy=dma=as-firmware-left (not started or stopped)` for it. The design's
"real remaining gap" (`DESIGN … ot132:507-508`) is stated, not newly hidden.

**The new cell and host cases: PASS.** The host test `the_sweep_is_a_deny_list`
(`tools/dma-isolation-logic-tests/src/lib.rs:133-177`) asserts swept for NPU `0x12` (`:152`),
HECI/ISH `0x07` (`:153`), Thunderbolt NHI `0x0880` (`:155`), LPSS `0x0c80` (`:156`) and the
unclassified `0x0000` (`:157`), and not swept for the bridge, SMBus, IOMMU function and memory
controller (`:160-164`). The new cell `vtd_sweep_unnamed`
(`kernel/src/test_harness.rs:52337-52363`) uses QEMU's `pci-serial` (class `0x0700`) with the
`neo-test-vtd-sweep-unnamed` seam setting BME (`kernel/src/drivers/dma_isolation.rs:192-201`),
runs on the forced DMAR-parse failure, and requires `bme=0` and `before_block≠0`
(`test_harness.rs:52354`). QEMU registration: `tools/xtask/src/main.rs:8645`, `:9169`, `:19002`;
feature `kernel/Cargo.toml:2587`. The cell covers `0x07`; `0x12`/`0x0880`/`0x0c80` are host cases
only, which is acceptable (QEMU has no such functions).

## N2, N3 — the census `policy=` column

**Source: PASS.** `policy()` now builds `Observed { class, driver_built, quiesce_failed, seen, bme }`
and calls `census_policy()` (`kernel/src/drivers/iommu/mod.rs:1459-1501`, `:1488-1495`);
`seen_of` reads the context entry actually walked (`:1509-1517`), `quiesce_failed` reads the
early-quiesce outcome (`:1482-1486`), and `bme` is `pci::command` read now (`:1962-1964`).
`census_policy()` refines the class for no driver, failed quiesce and blocked USB, then refuses a
`Fence` row whose entry is not the fence domain and flags BME on where the row says off
(`vtd_policy_logic.rs:225-247`).

**The BE211 with no driver: PASS.** `classify(0x02,0x80, vendor 0x8086)` is `Class::Wifi`
(`vtd_policy_logic.rs:183`); `driver_built` is hard-coded false for it
(`iommu/mod.rs:1477-1479`, the probe binds nothing), so `census_policy` substitutes `Unclaimed`
(`:231-232`). On `Remapping` with the identity domain and BME off the line reads
`domain=identity bme=0 policy=dma=as-firmware-left (not started or stopped)`. That is exactly
true: no BE211 driver is built, the probe adds memory decode only, and the kernel neither starts
nor stops the function. The design's §7 "identity until its bind" (`DESIGN … ot132:478`) is the
same state. Host case: `…/lib.rs:199-202`. If firmware left BME on, the same line prints
`bme=1` (the census tells the truth about the bit); the design's "bus mastering off until its
bind" is then a property the kernel has not enforced, but the line does not lie.

**A quiesce-failed xHCI: OPEN (P2) on the non-Remapping boots; PASS on `Remapping`.**
`Class::UsbQuiesceFailed` exists, is its own §6 row (`vtd_policy_logic.rs:23-26`), and
`action()` returns `QuiesceFailed` for it on every state (`:122-124`, `:152`). On `Remapping`
with the identity domain and BME off the census reads
`domain=identity bme=0 policy=dma=quiesce-failed (identity, bus mastering off, not counted as
contained)` — exactly true. With BME stuck on the `:243-245` check returns `Uncontained`
(`dma=UNCONTAINED …`) — also true. **But** on `iommu-not-driven`/`no-iommu` (the
`vtd=preflight` and `vtd=off` evidence boots) `census_untranslated` prints
`domain=physical (translation off)` (`iommu/mod.rs:1542-1557`, `untranslated_domain` `:1442-1452`)
while the policy is still `QuiesceFailed` and its line still says `identity`; on
`tables-unreadable`/`remap-failed` the header says `domain=unknown (…)` and the line still says
`identity`. `action()` ignores the state for this class, and `census_policy` sets the class before
it looks at `seen` (`vtd_policy_logic.rs:229-235`), so the "identity" claim is not conditioned on
the domain actually read. The design itself says "same, no domain" for `NotDriven`/`NoIommu`
(`DESIGN … ot132:416`), and on a failing state it is unknown.
**Concrete input:** boot `vtd=preflight` (or `vtd=off`) on a machine with a second xHCI whose
early quiesce failed (the existing `neo-test-vtd-quiesce-fail-*` seam; `test_harness.rs:52421`).
The census line is `domain=physical (translation off) … policy=dma=quiesce-failed (identity, bus
mastering off, …)`; a `vtd_remap_failed` boot prints `domain=unknown (a unit may translate …) …
policy=… identity`. The line is false in both. Fix direction: give `QuiesceFailed` a
no-domain/unknown variant for `Seen::Untranslated`/`Seen::Other`, and add a host case
`census_policy(NotDriven, failed with Seen::Untranslated)` (the host test has only the
`Remapping`/identity and stuck cases, `…/lib.rs:208-222`).

**A stuck bit: PASS.** A swept class with BME on where the row says off returns
`Action::Uncontained` (`vtd_policy_logic.rs:243-245`) and prints
`bme=1 policy=dma=UNCONTAINED (bus mastering on where it must be off)`; the sweep's per-function
line and the hold's `UNCONTAINED on N` name the same function (`dma_isolation.rs:303-317`,
`:214-223`). Host case: `…/lib.rs:214-222`.

**The graphics domain: PASS.** `Seen::Graphics` returns `Action::Graphics`
(`vtd_policy_logic.rs:236-238`) and prints `domain=graphics … policy=dma=graphics (narrowed
graphics domain)` (line `:104`). `seen_of` maps `DID_GRAPHICS` (`iommu/mod.rs:1509-1517`). Host
case: `…/lib.rs:224-226`. The early return before the BME check is right here: BME on in a
translated graphics domain is the accelerator's grant, not an uncontained identity bit.

**N3 (the row): PASS.** The table has `Class::UsbQuiesceFailed` and the host `DESIGN` row
`[QuiesceFailed, QuiesceFailed, QuiesceFailed]` (`…/lib.rs:35-39`), so the row is no longer
missing; the false "identity" wording on the untranslated boots is the N2 item above.

## N4 — virtio-accel reads the table

**PASS.** `virtio_accel::probe_pci` reads `action(state, Class::Paravirtual)` and returns
`ProbeError::Dma` for every action that does not grant BME, **before**
`pci::enable_memory_and_bus_mastering` (`kernel/src/drivers/accel/virtio_accel.rs:299-318`). On
`Unreadable`/`RemapFailed`/`Unknown` that is `Refuse`; on `NoIommu`/`NotDriven` the paravirtual row
is `Physical` and it may grant, as §6 says. The new cell `vtd_virtio_accel_refused`
(`test_harness.rs:52365-52392`) forces the DMAR-parse failure, finds the QEMU
`vhost-user-test-device-pci` (`virtio-id=41`; `xtask:8653`, `:18866`, `:19391`), and requires
`state=Unreadable`, `seen`, `!probe_ok`, `!queue_ready`, `bme=0`; feature
`kernel/Cargo.toml:2590`. The probe runs after the sweep (`accel::init` via `ai::init`,
`main.rs:959`, after `hold_if_refusing` `:851`), so the `bme=0` is the sweep's doing and the cell
would fail if the probe granted again. **Test-strength note (P3):** the cell does not assert the
specific `ProbeError::Dma` (or that all four config regions were present), so a probe that failed
earlier for a config reason would also pass it; the code is the evidence, and the existing
`virtio_accel_identity_roundtrip` proves the device normally probes. The check is
`cfg(all(vtd, dma-isolation))`; a `vtd`-only test build has no table check, which is not a shipped
configuration (the run image has both).

## 706 F9 — no allocation under the state lock

**CLOSED, with a documentation nit.** `lock_state()` records the holder (`STATE_HOLDER`,
`iommu/mod.rs:195-239`), and `note_allocation()` counts a heap or frame allocation made on the
holder CPU (`:242-256`). The global heap calls it (`kernel/src/mm/heap.rs:122-127`) and
`with_frame_alloc` calls it (`kernel/src/mm/mod.rs:466-468`); every vtd cell's `pass()` fails on a
nonzero count (`test_harness.rs:15307-15317`). The four sites named in relay 725 are fixed:
`repoint` refuses a bus with no context table instead of allocating one (`iommu/mod.rs:2010-2034`),
`block_source_id` builds the blocked root outside the lock (`:1879-1895`), `ensure_fence_domain`
and `ensure_graphics_domain` build outside (`:1649-1707`), and the census rows are sized/read before
the lock (`:1925-1948`). The unconfirmed set and graphics sids are fixed arrays (`SidSet`,
`:128-166`; `:1724-1736`).

Can the guard miss an allocation? **Another CPU: no.** The `SwitchMutex` has one holder; an
allocation on another CPU is not "under `STATE`", and the per-CPU check is the right predicate.
**A path the counter does not see: only in principle.** A direct `BuddyAllocator` call outside
`with_frame_alloc` (the boot-only `mm/inference_stack.rs:94`) or a slab object taken from an
existing slab would not be counted; no current `STATE`-held path uses either. The two allocators
the design names are covered. **Nit:** design §4.5 E says the allocators "panic if `STATE` is
held" (`DESIGN … ot132:362-370`); the code counts and the cell fails, which is the safer choice
(a panic while holding the lock would deadlock). Correct the sentence.

## Residuals

**The notice says exactly what the arena covers: CLOSED for the specified correction, P3 wording
caveat.** `NOTICE` now reads "… USB, network and audio DMA run in the fenced arena only; storage
and graphics DMA are not isolated" (`kernel/src/drivers/dma_isolation_logic.rs:212-214`). That
fixes relay 725's storage/graphics overclaim and the separate scope line is gone. But on a
`no-iommu`/`iommu-not-driven` boot a paravirtual NIC's DMA is `Physical`, not arena
(`vtd_policy_logic.rs:135-143`; §6 `DESIGN … ot132:421`), and an unbound network function is
`AsFirmware` (`:426`). **Concrete input:** QEMU q35 with `vtd`+`dma-isolation`, no `intel-iommu`,
and a virtio-net: the notice claims network DMA is in the fenced arena only, while
`action(NoIommu, Paravirtual) = Physical` and `virtio_net` never calls `dma_arena`. Recommend
"physical USB, network and audio" (or exclude the paravirtual row). Not a containment change.

**The hold line prints a reason on a table-unreadable boot: CLOSED.** On an ACPI-root/FADT/child
unreadable boot `iommu::init` returns at the isolation gate (`iommu/mod.rs:1009-1015`) and
`outcome()` is `None`, so `hold_if_refusing` uses #171's fallback
"tables-unreadable (ACPI root, FADT or a child table)" (`dma_isolation.rs:209-212`); on a
checksum-valid DMAR whose parse yields no DRHD, `iommu::init` records the outcome
(`iommu/mod.rs:1058-1070`) and `reason_text` prints `tables-unreadable`. Neither is `-`. The hold
line carries it (`dma_isolation.rs:214-223`).

**Design §8: PARTLY CLOSED.** The `vtd=off` sentence at `DESIGN … ot132:529` now matches the code:
`iommu::init` reads every unit, turns firmware TE/QIE off, and the failure path proves every unit
off before `NotDriven`/`disabled-at-boot` (`iommu/mod.rs:1172-1177`, `failure_path`). **Open
(P3):** V1 at `DESIGN … ot132:567` still expects `isolation=no-iommu reason=no-iommu-table`. On a
no-DMAR boot the code prints `dma: isolation=no-iommu notice=true dmar=false ivrs=false iommu_pci=
false vtd_built=true` (`dma_isolation.rs:53-62`) and `vtd: not started (isolation=no-iommu)`
(`iommu/mod.rs:1011-1013`); it never prints `reason=no-iommu-table`. `Reason::NoIommuTable` is
only built by the pure `outcome()` (`vtd_state_logic.rs:384`) and is never recorded because
`iommu::init` returns before calling `outcome()` on a non-`Remapping` class. **Concrete input:** a
no-DMAR machine (or QEMU with `vtd`+`dma-isolation` and no `intel-iommu`), normal boot; there is
no `reason=no-iommu-table` line. Fix V1 or record the outcome before the early return. Also the
§4.5 E "panic" sentence above.

**Additional (P3, design/code mismatch): the sweep writes VMD.** §7 lists VMD `8086:B06F` as
"substrate; never written (the Zenbook rule)" (`DESIGN … ot132:477`). The sweep classifies class
`0x0104` (RAID/VMD) as `Unclaimed` (`vtd_policy_logic.rs:188`), which is `Refuse` on a refusing
state (`:154`), so `strip_bus_mastering` writes its COMMAND (`dma_isolation.rs:301`); the host
test explicitly asserts `swept(0x01,0x04,…)` (`…/lib.rs:145`, labelled "RAID (VMD)"). **Concrete
input:** Zenbook VMD `8086:B06F`, `tables-unreadable` boot: the sweep prints
`refused: bus mastering 1 -> 0` for the VMD, contrary to "never written". Decide: deny-list the
VMD (and the other never-written substrates) or correct §7; no containment regression (storage is
refused), but the design and code disagree.

## (b) The refusing states: what can still DMA after the sweep, and what the boot says

The refusing states are `tables-unreadable`, `remap-failed` and an undecided state
(`dma_isolation.rs:163-169`; `hold_if_refusing` runs before block init, `main.rs:851`). After the
sweep:

- **Cleared and read back:** every function whose action is `Refuse`, `Halted`, `Blocked` or
  `QuiesceFailed` — storage (AHCI/NVMe/VMD/RAID), virtio-blk, net (virtio-net, the RTL8125, the
  BE211, any NIC), audio, USB xHCI/EHCI, and every `Unclaimed` function (NPU, ISH/HECI,
  Thunderbolt NHI, LPSS, other PCH) (`vtd_policy_logic.rs:109-116`,
  `dma_isolation.rs:267-318`). A bit that will not clear is `UNCONTAINED` and named; the hold line
  counts it. The iGPU is **display**, so it is in the left list below; the GPU-new-work row is not
  a `classify()` row, and the accelerator refuses on a refusing state (`accel_intel.rs:389-400`).
- **Left alone:** display (iGPU scanout), USB4 routers, and the deny-list (bridges, memory
  controllers, SMBus, the IOMMU function) (`dma_isolation.rs:278-295`). Their per-function lines
  print `left as firmware set it … bme=<read>`; the hold line counts them and how many have BME on
  (`:214-223`).
- **What that permits:** display and USB4 with BME=1 can reach whatever the current translation
  permits. On `remap-failed` a unit may still translate with firmware tables the kernel did not
  build; on `tables-unreadable` the units were not read, so the reach is unknown; if the failure
  path proved every unit off, the reach is physical (all RAM). A bridge with BME=1 forwards any
  downstream function that still has BME set (a stuck one is already `UNCONTAINED`).
- **Does the boot say so?** It says the state and reason (`dma: isolation=<state> reason=<reason>
  …`), the census `domain=unknown (…)`/`physical (translation off)`, and per function `bme=` plus
  `UNCONTAINED` where the bit would not clear. It does **not** say in words that a left display or
  USB4 with BME on can reach memory, and it calls a bridge "not a DMA driver's function" / "non-DMA
  functions", which is a forwarding path. So: **the boot names which functions are left and their
  BME bit, but not the reach, and the bridge wording is wrong.** That is the N1 bridge item and
  the remaining disclosure gap; the stuck-bit case is disclosed correctly.

## What passes (so the verdict is scoped)

- The deny-list and the old NPU/ISH/Thunderbolt/LPSS hole; the `0x07` QEMU cell and the
  `0x12`/`0x07`/`0x0880`/`0x0c80` host cases.
- The BE211 `as-firmware-left` line; the stuck-bit `UNCONTAINED` line; the graphics-domain line;
  the quiesce-failed row's existence and its `Remapping` truth.
- virtio-accel's table read and the new cell; 706 F9's four sites, the per-CPU counter and the
  per-cell check.
- The notice's storage/graphics correction; the hold reason; §8's `vtd=off` correction; the
  `vtd=off` TE/QIE-prove-off path.

## Bottom line

**OPEN, narrow. Not cleared for the §6 "the boot says exactly what holds" claim until the
quiesce-failed census line is made state-aware (N2b) and the bridge exemption is stated as a
forwarding path (N1b); §8 V1 and the notice's "network" (and §4.5 E's "panic") are P3
corrections.** None of these is a new DMA reach: the allow-list hole and the BE211/stuck/graphics
false lines from relay 725 are closed, and the failing-state clears/read-backs hold. The host
suite passes 98/98 at `8d1ee1eea`; the QEMU cells are read, not run here, so the gate still has
to run them (the new cells need QEMU 10.2 for `vhost-user-test-device-pci`; `pci-serial` is
portable).

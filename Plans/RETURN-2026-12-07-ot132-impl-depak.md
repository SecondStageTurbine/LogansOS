<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 707 — OT-132 implementation: second-reader containment read (Depak)

**MODEL:** DeepSeek. **This is the second-reader containment read of Seat R's OT-132 implementation (VT-d on in
the product image), not the mechanics review.** Janus covers the mechanics (relay 706); this read asks what a
device can still reach and whether the boot says so.

- **Reviewed head:** `7d101b326bf42b418951d7ec04ac1c2175523323` on `claude/ot131-ot132-vtd-in-images`.
- **Range:** `0e9223e1d82c0feb82c58146284bbc24221893df..7d101b326` (15 commits, 34 files, +4360−215).
- **Base:** `0e9223e1d` (Seat K's cleared DMAR scope work rebased onto `main` `9e6182627`); reviewed only above it.
- **Design:** `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`; `docs/DESIGN-2026-12-05-be211-dma-arena.md`;
  I-14 in `docs/complexity-governance.md:85`; CP-77 and CP-118..120 in `docs/concurrency-pitfalls.md`
  (`:123`, `:4949-4993`).
- **Dispatch:** the relay-707 line in `Plans/RELAY-QUEUE.md`. The path that line names,
  `Plans/DISPATCH-2026-12-05-relay-513-be211-arena-design.md`, is the relay-513 design read and does not contain
  this task; the 707 task text is the queue line. No 707 dispatch exists on `origin/main` at this read.
- **Method:** read the range, the full head files below, the two designs, I-14 and the pitfalls. Ran the two pure
  host suites: `cargo test -p vtd-state-logic-tests -p dma-isolation-logic-tests` — **22 passed** (8 + 14), 0
  failed. **No QEMU cell, CI run or hardware run was performed on this branch** (branch-only; no PR or CI yet);
  the QEMU statements below are code/assertion reads, not observed runs.
- **Verdict: FAIL (containment).** The successful `Remapping` path is largely right, but the
  `tables-unreadable` / `remap-failed` refusal set is incomplete and two boot lines claim more than the code
  delivers. A storage controller, an EHCI controller and (on those states) the RTL8125 can still bus-master.

## Verdict by check

| # | Check | Verdict |
|---|---|---|
| 1 | State table per driver class, and the screen/`dma_isolation` line | **FAIL** — RTL8125 (F1), storage/EHCI bus mastering (F2/F3), a parse-failed DMAR (F14), and the census/hold lines (F4/F5). Normal rows are right. |
| 2 | RMRR preflight, framebuffer coverage, D2 | **FAIL (narrow)** — RMRR rows pass; the §5 segment row is not enforced for DRHD units/scopes (F6); D2 is stricter and loses no containment but loses the reserve path (F10); unknown framebuffer is not refused (F12). |
| 3 | Failed/unbound controller cannot DMA; UNCONTAINED when not guaranteed | **FAIL** — storage and EHCI keep firmware BME on the refusal states (F2/F3); xHCI block failure and post-grant errors are not surfaced (F7). |
| 4 | `vtd=preflight` / `vtd=off` selection; `--vtd-menu` + persistent image | **PASS, with caveats** — entries are explicit, timeout 5, `--vtd-menu` refuses `--persist-mib`; but any `vtd` build honours the token (F11). |
| 5 | I-14: fault/storm/errant DMA vs governance; `vtd`-off fallback | **FAIL as a claim; PASS for the fault-drain path and kill-switch** — on the refusal states the refusal set is incomplete (F1–F3); the fault path itself takes no governance lock and is bounded (F13). |
| 6 | What QEMU cannot show; no overclaim; Zenbook proof | **FAIL because the lines overclaim, not because the cells do** — the cells are honest about one unit at VER 1.0 and injected state; the boot lines F1/F2/F4/F5/F14 say more than the cells. The Zenbook must show the list below. |

---

## Check 1 — the state table and what each driver class may do

The pure state machine is sound for the normal rows: `dma_isolation_logic::decide` classifies the tables
(`kernel/src/drivers/dma_isolation_logic.rs:122-146`), `vtd_state_logic::outcome` refines only a `DMAR` row
(`kernel/src/drivers/iommu/vtd_state_logic.rs:375-405`), and the host KATs cover every row. `Remapping` really
means every unit `TES = 1` (`iommu/mod.rs:1132-1142`); a partial enable never becomes `Remapping`
(`iommu/mod.rs:1005-1030`). On `Remapping`, storage is identity and graphics is identity unless the accel
narrowing is armed, as design §6/§7 says. That is unrestricted, and the design says so; the census is the
per-device truth.

The failure rows are where the driver table and the lines part company:

- **`Remapping`:** xHCI fence at bind (`kernel/src/drivers/usb/xhci.rs:708-717`, `vtd_bind` at `:2780-2841`);
  RTL8125 fence at bind (`kernel/src/drivers/net/rtl8125.rs:399-415`, `:425-431`); audio fence
  (`kernel/src/drivers/audio/hda.rs:380-394`); storage/graphics identity. As designed.
- **`NotDriven` / `NoIommu`:** xHCI arena-only with the notice; RTL8125 arena-only only with the product opt-in;
  audio arena-only; storage physical. As designed (and the notice wording issue in F12).
- **`Unreadable` / `RemapFailed`:** the table says every DMA driver refuses. In code, **RTL8125 does not** (F1),
  **storage keeps firmware BME** (F2), and **EHCI is refused without clearing BME** (F3). The census and the hold
  line then claim the opposite (F4/F5).

### F1 (P1) — RTL8125 still binds arena-only and grants bus mastering on `Unreadable` / `RemapFailed`

`main.rs` calls `drivers::net::rtl8125::init()` unconditionally after `net::init()` (`kernel/src/main.rs:903-904`).
`net::init()` returns early on the refusing states (`kernel/src/drivers/net/mod.rs:45-49`), but that does not stop
the RTL8125 path.

- `vtd_fence` returns `false` for **every** state except `Remapping` (`kernel/src/drivers/net/rtl8125.rs:399-415`).
- `bind_containment` then calls `logic::containment(arena, fenced, opt_in)` (`:425-431`).
- The product image carries `rtl8125-dma-without-iommu` (`tools/xtask/src/main.rs:9120-9121`), so `opt_in` is
  true; `containment` returns `ArenaOnly` for `fenced == false` (`:856-870`), and `grant_bus_master` sets BME for
  `ArenaOnly` (`:436-443`, called at `:1191`).

On `RemapFailed` a unit may still translate with firmware tables the kernel neither built nor validated; on
`Unreadable` a damaged DMAR can hide the same. The card's arena addresses can be rejected or translated elsewhere,
and the card itself is not in a domain. This is exactly the design §6 row "RTL8125: refused" and it is not what the
code does. It is also the path the boot line names as "every other DMA driver refused" (F4).

**Concrete input:** boot a product image on a machine with an RTL8125 and a checksum-valid DMAR whose late enable
step fails (`RemapFailed`), or whose DMAR checksum is bad (`Unreadable`). `net: dma refused` appears, then
`rtl8125: ... dma=arena-only bme=1`; the card has BME and no domain. Fix by checking `refuses_all_dma()` (or the
state) before the opt-in branch, or by not calling `rtl8125::init()` after `net::init()` refused.

### F2 (P1) — storage on `Unreadable` / `RemapFailed` keeps firmware's BME

`block::init()` returns immediately on those states (`kernel/src/drivers/block/mod.rs:794-801`) without clearing
Bus Master Enable on any AHCI/NVMe function. The design's "storage DMA is refused" (`DESIGN ... §6`) and CP-77's
"read BME as firmware's leftover, never as zero" (`docs/concurrency-pitfalls.md:123`, `:3624-3643`) both call for
a clear-and-read-back. A UEFI/BIOS that left BME set on an NVMe or AHCI controller leaves it DMA-capable under a
unit that may still be translating with unknown tables.

The QEMU cells cannot catch this: `vtd_remap_failed` asserts only `bme == before_block()`
(`kernel/src/test_harness.rs:51900-51924`), and `vtd_unreadable` the same (`:51838-51856`). Both pass with BME
**on**; neither asserts zero. The pass lines say "storage=refused" and the hold line says "storage and every other
DMA driver refused" (`kernel/src/drivers/dma_isolation.rs:173-191`), but no driver cleared the bit.

**Concrete input:** a machine whose firmware leaves AHCI BME set, booted with the `vtd_remap_failed` cell's state.
`block: dma refused` prints; `pci::command(ahci) & 0x4` is still 1; the controller can DMA. Fix: clear and read
back BME for every storage function before returning, and assert 0 in both cells.

### F3 (P1) — EHCI on the refusing states, and EHCI BME-stuck on `Remapping`, are not UNCONTAINED

EHCI is deliberately not in the early quiesce (`kernel/src/drivers/usb/quiesce.rs:132-139`, D4). Its own path
checks `isolation_plan` before `defer` (`kernel/src/drivers/usb/ehci.rs:395-418`). On `Unreadable`/`RemapFailed`
the added `isolation_verdict` arm returns `Err` (`kernel/src/drivers/usb/ehci_logic.rs:911-925`), and
`ehci::init` prints `not driven` and returns (`ehci.rs:405-414`) **without clearing BME**. The controller keeps
whatever firmware left, in identity, while the screen says it is not driven — no `UNCONTAINED`.

On `Remapping`, `defer` does clear BME first (`ehci_logic.rs:1055-1075`); if the clear fails it returns
`EhciBmeStuck`, logs `bme=stuck` (`ehci.rs:505-520`), and still does not use the `UNCONTAINED` wording or set a
census flag. A controller whose BME will not clear is the definition of the uncontained row.

**Concrete input:** a Lenovo-style EHCI with firmware BME set, booted `RemapFailed`/`Unreadable`; or a
`Remapping` boot where the BME clear reads back 1. The line is `ehci: ... not driven: isolation=...`, not
`UNCONTAINED`; the controller can still DMA. Fix: clear BME before every refusal and read it back; on a stuck bit,
print `UNCONTAINED` and show `bme=1` in the census.

### F4 (P1) — `census` says "every function physical" on states where a unit may still translate

`census` early-returns whenever `STATE` is `None` with
`vtd: census: translation not on, every function physical` (`kernel/src/drivers/iommu/mod.rs:1490-1497`).
`STATE` is written only at the end of a successful init (`:1025-1045`). On `RemapFailed`, `iommu::outcome` itself
records a unit left `TES = 1`; on `Unreadable` no unit was read. The line is false on both, and it is the line a
photo of a failed boot will show. It should say `UNCONTAINED`/unknown and print the last unit readback (or no
claim at all), not "every function physical".

The same early return also means the `vtd=preflight` boot prints **no per-function census**; design V4 relies on
that census as the next-boot discriminator (`DESIGN ... §8.4 V4`, line 480). The preflight lines (framebuffer,
RMRRs) are printed, but the per-function list is not. On `RemapFailed`/`Unreadable`, `fault_hold`'s `poll_faults`
also returns 0 without reading any unit (`poll_faults` returns early when `STATE` is `None`,
`iommu/mod.rs:1646-1651`), so the hold can print `faults=0 polls=300` while a unit is still translating.

### F5 (P2) — the refined `dma:` line drops `reason=`; the hold line overstates

`iommu::init` prints the reason on the preceding `vtd: state=... reason=...` line
(`kernel/src/drivers/iommu/mod.rs:1012-1019`), but `record_vtd` prints
`dma: isolation=<state> (after vtd init) notice=<bool>` with no reason (`kernel/src/drivers/dma_isolation.rs:138-142`).
Design §8.1 asks for `dma: isolation=<state> reason=<reason>`. For `preflight-only`/`disabled-at-boot` the reason
exists only on the `vtd:` line, and for `Unreadable` (init not run) there is no reason at all.

The hold line `storage and every other DMA driver refused` (`dma_isolation.rs:173-191`) is false while F1/F2/F3
are open. It should name which drivers refused and which did not (or be emitted only after they are all cleared).
The `NOTICE` string itself (`kernel/src/drivers/dma_isolation_logic.rs:206-207`) says "device DMA runs in the
fenced arena only" on `NotDriven`/`NoIommu`; storage and graphics are physical there, so it overstates the
fallback. If the sentence is meant as "connectivity DMA", say so; otherwise it is another line that does not say
exactly what the drivers do.

### F14 (P1) — a DMAR that parses to no DRHD leaves `dma_isolation = Remapping` with no translation

`DmarInfo::parse` returns `None` for a checksum-valid DMAR with no DRHD (`kernel/src/acpi/dmar.rs:122-124`), and
`acpi::init` only logs it and leaves the DMAR cache empty (`kernel/src/acpi/mod.rs:246-270`). `dma_isolation::init`
still sees the intact DMAR signature, and `decide` returns `Remapping` for DMAR + `vtd`
(`kernel/src/drivers/dma_isolation.rs:41`, `dma_isolation_logic.rs:131-139`). `iommu::init` then gets
`with_dmar() == None`, prints `vtd: no DMAR — ...`, and returns **without** recording an outcome or refining the
state (`kernel/src/drivers/iommu/mod.rs:848-857`). Drivers see `Remapping`; `refuses_all_dma()` is `None`, so
storage/net probe; the RTL8125 sees `Remapping` but `iommu::enabled()` is false and falls to arena-only. No
translation is on. The screen says `dma: isolation=remapping`, then `vtd: no DMAR`, and the census says every
function physical (F4).

**Concrete input:** a checksum-valid DMAR whose DRHD list is absent (or whose host-width/flags parse fails). The
boot reaches the desktop with `dma_isolation = Remapping` and no translation. Fix: in the `with_dmar() == None` /
empty-DRHD branch, set `OUTCOME` and `record_vtd(NotDriven or Unreadable)` with a reason and print it; a DMAR that
cannot produce a unit must never leave the state `Remapping`.

---

## Check 2 — RMRR preflight, framebuffer, D2

**The RMRR rows themselves pass.** `rmrr_range` uses a checked `limit + 1`, page alignment and ordering
(`kernel/src/acpi/dmar_scope_logic.rs:72-83`); `preflight` refuses a non-zero segment, a range above
`IDENTITY_END` (512 GiB), an arena overlap, and a usable-RAM overlap
(`dmar_scope_logic.rs:133-163`). `rmrr_preflight` maps a `Conflict` to `Init::RmrrConflict` -> `Unreadable`
(`iommu/mod.rs:752-768`), and a USB RMRR is retired only when every named controller is `quiesced`
(`:727-749`). The identity domain maps the low 512 GiB, so a below-512-GiB RMRR for an identity device is mapped
anyway; a fenced device's domain maps only the arena, and a blocked domain is empty, so neither can use its RMRR
to reach kernel or model memory. That is the right containment direction. **Qualification:** identity devices
(storage, iGPU, audio on `NoIommu`/`NotDriven`) can reach all memory by design, not just their RMRR; the design
says so, and the census is the only per-device statement. The phrase "a device with a reserved region can't use it
to reach kernel or model memory" is true only for the fenced/blocked devices.

### F6 (P1) — the §5 segment row is only enforced for RMRRs, not for DRHD units/scopes

`DmarInfo` keeps `drhd_bases` and `drhd_include_all`, but no DRHD segment and no DRHD device scopes
(`kernel/src/acpi/dmar.rs:38-43`, `:90-94`); the pure `covering_unit` exists (`dmar_scope_logic.rs:38-50`) but has
no kernel caller. `iommu::init` maps every `drhd_bases` entry without checking its segment (`iommu/mod.rs:866-918`).
Design §5 wants every DRHD's segment and scope kept and a scope in another segment refused as
`unsupported:segment` (`DESIGN ... §5`, lines 292-309). A segment-1 unit is therefore installed with a root table
built from segment-0 enumeration; a segment-1 function that shares a BDF with an enumerated segment-0 function
gets the identity entry, and one that does not gets no entry. The first can reach memory. This is also the data
source the BE211 arena's R12 step 4 needs (`DESIGN ... be211 ... §7 R12`), so the arena's "scope parse arrives with
OT-132" claim is only partly delivered.

### F12 (P3) — a missing framebuffer response is not refused

A known framebuffer range above `IDENTITY_END` is refused before any `TE` write with
`Unsupported::FbAboveIdentity` (`iommu/mod.rs:636-648`), which fails closed by not enabling translation and ending
`NotDriven`; that is right. A **missing** Limine framebuffer is only logged (`:649-651`) and the boot continues,
so the check does not fail closed when the response is absent (F12). On the Zenbook the response is expected; a
headless machine has no screen to protect, but a Limine-response bug would enable translation with an unchecked
fb.

### F10 (P2) — D2 loses the design's reserve-and-continue path

The design says a usable-RAM RMRR whose frames are free is reserved and the boot continues; the
implementation treats *any* usable-RAM overlap as `UsableAllocated` because it cannot tell a free frame from an
allocated one (`iommu/mod.rs:624-629`, `:702-708`), so the preflight returns `rmrr-conflict` -> `Unreadable`. This
loses **no containment** (it fails closed), but it loses the design's reserve-and-continue path: a machine whose
firmware placed an RMRR in usable RAM but at free frames now refuses storage/net and may not reach the desktop.
The pure `UsableFree` row still exists and is tested (`tools/vtd-state-logic-tests/src/scopes.rs:222-234`), but the
kernel never returns it. The arena design's step 5 still says OT-132 reserves those frames
(`DESIGN ... be211 ...` line 112); that is not true of this code. If D2 is the intended policy, say so in the
arena doc and drop the reserve sentence; if not, implement the reservation.

---

## Check 3 — a controller that fails to quiesce, or nothing binds

The xHCI path is good: the early quiesce runs Q1–Q5, Q5 always runs as cleanup, the three outcomes are recorded,
`UNCONTAINED` is printed when BME will not clear or COMMAND reads all ones
(`kernel/src/drivers/usb/quiesce.rs:225-236`, `quiesce_logic.rs:103-118`, `:200-207`), and only `Quiesced` may bind
(`xhci.rs:2780-2793`). On `Remapping`, a quiesced unbound xHCI is moved to the blocked domain before the chosen
bind (`xhci.rs:615-619`, `:2739-2752`), and the test re-enables BME and sees a fault (`test_harness.rs:52078-52127`).
That part passes.

The check fails on the other controllers:

- **Storage:** `block::init` refuses but leaves BME as firmware left it (F2).
- **EHCI:** on `Unreadable`/`RemapFailed` it refuses without clearing BME; on `Remapping` a BME-stuck clear is
  logged but not `UNCONTAINED` (F3).
- **RTL8125:** on `Unreadable`/`RemapFailed` it binds `ArenaOnly` and grants BME (F1).
### F7 (P2) — unbound xHCI block failure and post-grant bind errors are not surfaced

- **Unbound xHCI block failure.** `block_unbound` prints `blocked=false` but no `isolation: partial` or
  `UNCONTAINED` (`xhci.rs:2739-2752`), and `block_source_id` can fail (`iommu/mod.rs:1444-1465`). A quiesced xHCI
  whose blocked re-point fails stays in identity with BME off; it cannot DMA now, but the blocked-domain
  guarantee is absent and the screen does not say so. The same happens when `dma_arena::init` fails: `xhci::init`
  returns at `xhci.rs:610-614`, before `block_unbound` at `:618-619`; the unbound controllers stay identity, BME
  off, with no `partial` line.
- **Post-grant bind failure.** D1 grants BME immediately after the fence (`xhci.rs:708-717`), before the
  DCBAA/rings/ERST allocations (`:719-767`). Any allocation or run-time error after the grant returns from
  `bring_up` without clearing BME; on `NotDriven`/`NoIommu` there is no hardware fence, so the only assurance is
  the reset state. The screen says `xhci: bring-up failed`, not `UNCONTAINED`, and the census does not show the
  bit. On `Remapping` the fence still bounds it to the arena; on the arena-only states it does not.

**D1 itself:** on `Remapping` the grant-after-fence ordering is containment-safe (the context entry is the empty
fence domain before BME; the controller is halted/reset). It is a deliberate CP-77 exception (grant before rings)
and should be recorded as such. On `NotDriven`/`NoIommu` the grant is before rings with no domain; the HCRST/HCH
state is the only guard, and `bring_up` checks `HCRST = 0`/`CNR = 0` (`xhci.rs:697-707`) but not `HCH = 1` after
the reset. That is a residual for a real controller that leaves reset with HCH clear.

---

## Check 4 — `vtd=preflight` / `vtd=off` and `--vtd-menu`

**PASS, with caveats.** The two entries are built only by `iso --vtd-menu`
(`tools/xtask/src/main.rs:12651-12659`, `:13442-13496`): the existing entry, then the same body with
`cmdline: vtd=preflight` and `vtd=off`, timeout 5 so the menu shows. The kernel parses exactly those tokens from
the boot command line (`kernel/src/drivers/iommu/mod.rs:798-807`), and both paths print their choice:
`vtd=off on the boot entry: not started` / `vtd=preflight ... stopping before TE`, then
`state=NotDriven reason=preflight-only|disabled-at-boot` and the notice. They cannot be selected silently by the
image builder: the product image's feature list does not add the menu, and the default entry is the first
(normal) one.

### F11 (P3) — the entries are explicit, but the parser is not run-image-only

Caveats:

- The parser is compiled into **any** `vtd` image, not only the `--vtd-menu` run image. A hand-edited product
  `limine.conf` can add `vtd=off`; the boot then prints the line and raises the notice, so it is not silent, but
  it is not a run-image-only capability.
- `--vtd-menu` refuses `--persist-mib` in `write_limine_conf` (`tools/xtask/src/main.rs:30384-30396`), with a
  test (`:32873-32890`); that is the persistent-image case Seat R states. No other persistent-image form exists
  in this builder.
- `vtd=preflight` turns off firmware-left `TE` and `QIE` before it stops (`iommu/mod.rs:922-939`), then leaves
  translation off for that boot. That is a deliberate diagnostic boot, but it means the preflight boot is *less*
  protected than the firmware state it found; the `preflight-only`/notice lines say so. It also does not print the
  per-function census (F4), which V4 uses as the next-boot discriminator.

---

## Check 5 — I-14: fault / storm / errant DMA, and the `vtd`-off fallback

**The fault path itself passes.** `poll_faults` takes the VT-d state lock and calls `process_faults`, which is
bounded at `MAX_FAULTS_PER_DRAIN` (64) per unit, reads/clears records with RW1C, and records the last sid/addr/reason
in atomics (`kernel/src/drivers/iommu/mod.rs:568-598`, `:1644-1688`). It takes no AI-governance lock, has no ISR
caller, and `fault_hold` polls from process context with a poll count (`:1665-1689`). A fenced device's fault is
therefore a hardware block plus a bounded drain, not a governance stall.

**The fallback with `vtd` off is structurally unchanged.** Every new kernel action is inside `cfg(feature = "vtd")`
(or a function only vtd code calls): the main-order block (`kernel/src/main.rs:809-834`), the `dma_isolation`
refinement and refusals (`dma_isolation.rs:124-217`), the block/net early returns (`block/mod.rs:795-800`,
`net/mod.rs:46-50`), the RTL8125 state check (`rtl8125.rs:403-409`), the USB quiesce module (`usb/mod.rs:66-73`),
the PCI helpers (`pci.rs:1355-1388`), and the DMAR segment fields (`acpi/dmar.rs`). The `dma-isolation` variant
`RemapFailed` is `cfg(vtd)` (`dma_isolation_logic.rs:63-64`). The host suites build without `vtd` and pass. So
the fenced-arena fallback on a `vtd`-off image is the previous layer, as designed.

**But I-14 as a containment claim fails on the refusing states.** I-14(c2) is only claimed where the hardware
translates and the device is fenced; on `Unreadable`/`RemapFailed` the design says every DMA driver refuses. It
does not (F1/F2/F3). A storage or EHCI controller left with BME on, under a unit that may still translate with
firmware tables, is exactly an errant-DMA path into governance memory. The boot line says the opposite (F4/F5).
That is a FAIL of the check as stated, even though the fault-drain machinery and the `vtd`-off fallback pass.

### F13 (note) — the kill-switch recipe normalises more than addresses

`scripts/ot132-killswitch-recipe.sh:44-47` replaces **every** `0x…` immediate with `H`, not only addresses; a
changed numeric constant in `.text` would not be seen. `.rodata` is hashed, so strings are compared. The structural
`cfg` argument above is the stronger evidence; the recipe is not a proof that constants are unchanged.

---

## Check 6 — what QEMU cannot show, and what the Zenbook run must show

The cells are honest about their own limits. None claims multi-unit, real firmware, or a real VER-6 unit:

- **One unit, VER 1.0.** QEMU's `intel-iommu` reports one unit at VER 1.0, so the register invalidation path is
  what runs. `neo-test-vtd-invalidate-timeout-qi` forces `Interface::Queued` when `ECAP.QI` is set
  (`iommu/mod.rs:885-892`), which exercises the queued code but not a real major-version-6 unit. The Zenbook must
  print `inv=` per unit; if any unit is `>= 6`, the queued path is the one the run exercises, otherwise queued
  remains forced-cell only.
- **No real firmware-left state.** `ot132_seam_firmware_translation` builds a local root table and sets TE in QEMU
  (`test_harness.rs:51723-...`); `vtd_remap_failed` skips turning unit 0 off (`iommu/mod.rs:997-1002`). These are
  injections, not firmware. The Zenbook must print `gsts`/`pmen` per unit *before* the first write; only a run
  where firmware actually left TE/PMR on proves those paths on silicon.
- **No multi-unit hardware.** `OT132_TWO_XHCI` is two USB controllers, not two IOMMU units
  (`tools/xtask/src/main.rs:9079-9084`); the multi-unit positions are host KATs only
  (`tools/vtd-state-logic-tests/src/lib.rs` intersect/repoint/outcome). The Zenbook's per-unit lines are the
  hardware proof; a one-unit failure cannot be shown unless the machine has several units and one fails.
- **No RTL8125 or EHCI on the Zenbook.** The QEMU cells do not model either, and the Zenbook has neither. F1/F3
  are therefore not falsifiable by the §8 run; they need the AMD main PC (RTL8125) / a Lenovo (EHCI) or a new cell.
- **No silicon negative control.** The out-of-arena xHCI and stale-IOTLB faults are QEMU cells
  (`vtd_usb_fence`, `vtd_stale_iotlb`); the Zenbook fault hold can only show `faults=0`, not that an errant DMA
  would fault. The design says this (`DESIGN ... §8`, lines 488-489).

**The Zenbook run must show, in this order:**

1. Per unit, before its `TE` write: `base`, `ver`, `cap`, `ecap`, `gsts`, `pmen`, `inv=reg|qi`; after: `TES=1`,
   `fsts` clean. All units, not just unit 0.
2. The framebuffer range and `identity-covered=true`; every RMRR's range/segment/scope and disposition; the USB
   RMRR `retired after quiesce` only for controllers that read back quiesced, `kept` otherwise.
3. Q2–Q5 per xHCI, no `isolation: partial`/`UNCONTAINED`; the second xHCI `blocked=true` and BME=0; the census
   shows it `domain=blocked`.
4. `dma: isolation=remapping reason=-` (or the refined line with the reason) and **no notice**.
5. `xhci: fenced sid=… did=2 inv=ok`; a USB keyboard/mouse works; the AX88179 leases if attached.
6. The fault hold: `faults=0 overflow=0` after `polls=300`, no fault on any sid. Any fault is V5/V6/V9 and the
   named controller's DMA is refused on the next build until explained.
7. The census matches design §7: storage identity, iGPU identity (or graphics when narrowing), BE211 identity
   until its bind, Bluetooth identity, USB4 identity, second xHCI blocked; BME as read now.
8. The `vtd=preflight` entry shows the preflight lines before any `TE`, `state=NotDriven reason=preflight-only`,
   the notice, and (if V4 is to work) the per-function census; the `vtd=off` entry shows
   `reason=disabled-at-boot` and the notice. Neither writes the internal NVMe.

Because F1/F2/F3 are not exercised by this run, a green §8 run cannot clear them; they need code fixes and
cell/hardware coverage.

---

## Additional finding (not one of the six, but it affects the next lane)

### F8 (P2) — `fence_connectivity()` / `connectivity_sids` were not deleted

Design §2 says `fence_connectivity()` is deleted, or kept only for the gate scenario that uses it; arena §5 step 0
says the Wi-Fi sid is removed from `connectivity_sids`. The function is still present (`iommu/mod.rs:1221-1235`)
and `build_identity` still pushes every `IommuClass::Connectivity` sid, including the BE211 (`:1060-1075`). It has
no caller today (grep finds only the definition), so this is not a current reach. But the precondition the arena
design relies on is unmet: if a future boot path calls `fence_connectivity()` after the Wi-Fi bind, the last writer
re-points the Wi-Fi to `DID_FENCE`, not `DID_WIFI`, and the arena's step 0 removal is defeated. Delete it or
exclude the Wi-Fi sid before the loader dispatch.

### F9 (P3) — `clear_pmr` does not check `EPM` on the success path

`clear_pmr` writes `EPM = 0` and waits only for `PRS = 0` (`iommu/mod.rs:355-362`). If the write does not clear
`EPM` but `PRS` reads 0, it returns true; `enable_all` returns `Ok` (`:1122-1126`) and `outcome` says `Remapping`
(`vtd_state_logic.rs:382-384`). The design says PMRs off on the success path. This is an over-isolation (a blocked
region), not a reach hole, but it makes the state claim false; read `PMEN` back and require `EPM = 0`, else
`startup-failed:pmr`.

---

## What passed (so the fail is scoped)

- `vtd_state_logic::outcome` every-row KAT (`tools/vtd-state-logic-tests/src/lib.rs:211-320`), the capability
  intersection, `proven_off`, both completion contracts and the re-point rollback; `dma_isolation` decision table.
  22 host tests pass.
- The checked re-point shape (not-present first, two rounds, cleanup, `vtd-unconfirmed`) and `grant_allowed`
  (`iommu/mod.rs:1559-1642`); the xHCI bind refuses on the failure states and grants after the fence on
  `Remapping` (`xhci.rs:2780-2841`).
- xHCI Q1–Q5, the three outcomes, `UNCONTAINED` for BME stuck, and the blocked unbound controller
  (`quiesce.rs:225-236`, `xhci.rs:2739-2752`).
- Audio clears BME before `admit` and refuses `Unreadable`/`RemapFailed` (`hda.rs:735-743`, `:380-394`).
- The RMRR range/coverage/arena/segment checks and the USB-retire-after-quiesce rule
  (`iommu/mod.rs:630-771`; `dmar_scope_logic.rs:133-163`).
- `--vtd-menu` and its persistent-image refusal; the late-re-point product cell (`iommu/mod.rs:1170-1181`,
  `test_harness.rs:51995-52010`); the pure queued/register completion predicates.
- The `vtd`-off structural fallback: all new kernel actions are `cfg(vtd)`; the host suites build without it.

## Bottom line

The successful path is close: on a `Remapping` boot the xHCI and RTL8125 are fenced, audio is fenced, and the
fault drain is bounded. The failure states are not. On `tables-unreadable` / `remap-failed`, storage and EHCI can
keep firmware's bus mastering, and the RTL8125 binds arena-only and grants it; the boot's census/hold lines say
they cannot. A checksum-valid DMAR with no DRHD even leaves `dma_isolation = Remapping` with no translation (F14).
Fix F1–F3, F14 (the state) and F4/F5 (the state lines) before the branch can claim the design's §6 table. The
Zenbook run then proves the successful multi-unit/queued/fault-hold path; it cannot prove F1/F3, which need their
own cells or hardware.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 725 — OT-132 fix round: second-reader containment re-check (Depak)

**MODEL:** DeepSeek. **This is the second-reader containment read of Seat R's OT-132 fix round, not the
mechanics review.** Janus covers the mechanics (relay 724); this read asks what a device can still
reach, and whether the boot says so.

- **Reviewed head:** `7495b9063` on `claude/ot131-ot132-vtd-in-images`.
- **Range:** `7d101b326..7495b9063` (6 commits, 26 files, +1754−306; still stacked on `0e9223e1d`).
- **Base:** `0e9223e1d` (Seat K's cleared DMAR scope work rebased onto `main`); reviewed only above it.
- **Design:** `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`; `docs/DESIGN-2026-12-05-be211-dma-arena.md`;
  I-14 in `docs/complexity-governance.md:85`; CP-77 and CP-118..120 in `docs/concurrency-pitfalls.md`.
- **Dispatch:** the relay-725 line in `Plans/RELAY-QUEUE.md`. That line names
  `Plans/DISPATCH-2026-12-05-relay-513-be211-arena-design.md`; I ran it as instructed, and it is the
  relay-513 BE211 arena-design read, not this task (the same mis-spec as relay 707). The task text is
  the 725 queue line.
- **Method:** read the range, the full head files below, both designs, I-14 and the pitfalls. Ran the
  pure host suites at the head (worktree detached at `7495b9063`):
  `cargo test -p dma-isolation-logic-tests --features vtd -p vtd-state-logic-tests -p ehci-logic-tests`
  — **12 + 66 + 19 = 97 passed**, 0 failed. **No QEMU cell, CI run or hardware run was performed here**
  (this worker has no `qemu-system-x86_64` or `xorriso`); the “38 cells at 4 CPUs under QEMU 10.2.3 and
  8.2.2” is Seat R's report, not independently reproduced by this read. The QEMU statements below are
  code/assertion reads.

## Verdict

**FAIL (containment), narrow.** All fourteen relay-707 findings are closed at this head. Ten of the
eleven relay-706 items are closed; **706 F9** (allocation under the VT-d state lock) remains open on one
path. The new one-table structure is a real improvement, but it has two containment/screen gaps that the
six new cells do not exercise:

1. **N1 (P1):** the refusal sweep's `classify()` is an allow-list. DMA-capable functions in classes it
   does not name — the Zenbook's NPU (`0x12`), ISH/HECI (`0x07`), and a Thunderbolt `0x08/0x80` — are
   skipped, so on `tables-unreadable`/`remap-failed` firmware-left bus mastering on them is not cleared.
   The hold line then says only display and USB4 were left. Concrete input below.
2. **N2 (P2):** the census `policy=` column is derived from the class, not from what actually bound or
   is in the domain. On `Remapping` it prints `dma=fenced` for the BE211 (no driver; identity) and for a
   quiesce-failed xHCI (identity); on a refusing state a stuck BME prints `bme=1 policy=dma=refused (bus
   mastering off)`. The `domain=`/`bme=` fields are truthful, but the `policy=` column is not “exactly
   what the table grants and no more”.

The remaining items are narrow and fixable; the successful path, the refusing-state clear/read-back,
the checked re-point, the DMAR/segment/framebuffer refusals and the kill-switch recipe all hold.

## Relay 707 findings, F1–F14

Status at `7495b9063`. “Closed” means the finding's concrete failure no longer reproduces by code read
and, where named, its cell.

| # | Finding | Status | Evidence at this head |
|---|---|---|---|
| F1 | RTL8125 bound arena-only and granted BME on `Unreadable`/`RemapFailed` | **Closed** | `vtd_policy_logic.rs:90-114` (RTL Remapping `Fence`, refusing column `Refuse`); `rtl8125.rs:423-429` (table), `448-471` (`Refuse` → `DmaMode::Blocked`), `476-489` (`bus_master_allowed` + `grant_allowed_or_untranslated`); cell `test_harness.rs:52070-52103` asserts `granted=false bme=0` and the unconfirmed cleanup. |
| F2 | Storage kept firmware BME on the refusing states | **Closed** | `block/mod.rs:793-808` returns before `scan_storage_devices`; `dma_isolation.rs:186-227` runs the sweep before block init (`main.rs:920-922` order); `dma_isolation.rs:244-290` clears and reads back each refused function; cells `test_harness.rs:51949-51986` (`vtd_remap_failed`), `:51895-51917` (`vtd_unreadable_*`) and `:52133-52149` (`vtd_dmar_unparsable`) assert `storage_bme=0` with `before_block() != 0`. |
| F3 | EHCI on the refusing states, and a stuck EHCI bit, were not UNCONTAINED | **Closed** | `ehci.rs:470-490` refuses with “bus mastering cleared before VT-d / by the refusal sweep”; `:587-603` prints `UNCONTAINED (bus mastering won't clear)` on `EhciBmeStuck`; `:397-407` runs the early E11 clear before `iommu::init`. The census label for a stuck bit is **N2**, not this finding's clear/read-back. |
| F4 | Census said “every function physical” where a unit may translate | **Closed** | `iommu/mod.rs:1325-1336` (`untranslated_domain` returns `unknown (a unit may translate …)` or `unknown (the tables couldn't be read)`); `:1371-1392` prints that domain per census; `:1935-1953` prints `faults=unknown` instead of a zero count when `STATE` is `None`. |
| F5 | `dma:` line dropped `reason=`; hold line overstated | **Closed, with a wording residual** | `dma_isolation.rs:140-145` prints `dma: isolation=… reason=… (after vtd init)`; `:175-178` corrects the arena-only scope to USB/network/audio and says storage/graphics are not isolated; `:211-218` prints the cleared/already-off/UNCONTAINED counts and the display/USB4 exception. Residual: the `NOTICE` string itself (`dma_isolation_logic.rs:206-207`) still says “device DMA runs in the fenced arena only”; the following `arena_scope_line` corrects it, but the first sentence is broad. Also, on a table-unreadable boot `OUTCOME` is `None`, so the hold's `reason=` prints `-` rather than a reason. |
| F6 | The §5 segment row was enforced only for RMRRs, not DRHD units/scopes | **Closed** | `vtd_state_logic.rs:540-545` (`segments_supported`); `iommu/mod.rs:1033-1040` refuses a unit not on segment 0; `:1260-1318` builds coverage gaps; `repoint` refuses an uncovered sid (`:1825-1833`); cell `vtd_uncovered` `test_harness.rs:52152-52173`. |
| F7 | Unbound-xHCI block failure and post-grant errors were not surfaced | **Closed** | `xhci.rs:2787-2800` moves quiesced-unbound controllers to blocked **before** the arena check and prints `isolation: partial … still identity` on a failed block; `:2910-2988` `FailGuard` halts, clears BME/MSI/MSI-X, reads BME back, blocks on a translating boot, prints `UNCONTAINED` and retains buffers if the bit will not clear; `:697-707` refuses a controller not halted after reset; cell `vtd_xhci_bind_fail` `test_harness.rs:52176-52197`. |
| F8 | `fence_connectivity()` / `connectivity_sids` were not deleted | **Closed** | No `fn fence_connectivity` exists at this head (`git grep` finds only Plans/docs); `build_identity` (`iommu/mod.rs:1183-1215`) only counts connectivity and never re-points by list. |
| F9 | `clear_pmr` did not check `EPM` on the success path | **Closed** | `iommu/mod.rs:386-394` clears and then requires both `PMEN.PRS=0` and `PMEN.EPM=0`; `vtd_state_logic.rs:549-553` (`pmr_off`); host test `pmrs_off_needs_both_bits_clear`. |
| F10 | D2 (any RMRR in usable RAM refused, nothing reserved) was not stated | **Closed** | `DESIGN … ot132:307` states it as built; `DESIGN … be211:112` removes the old “reserves every RMRR's frames” sentence; code `iommu/mod.rs:768-772` classifies **any** usable overlap as `UsableAllocated`, and `dmar_scope_logic.rs:157-160` returns `Conflict`, mapped to `Init::RmrrConflict` → `Unreadable` (`iommu/mod.rs:833`). |
| F11 | The `vtd=` parser was not run-image-only | **Closed** | `iommu/mod.rs:866-885` honours the token only under `cfg(feature = "vtd-boot-menu")` and prints the ignored line otherwise; `kernel/Cargo.toml:393-396`; xtask adds the feature only when `ISO_VTD_MENU` is set (`tools/xtask/src/main.rs:9301-9304`). |
| F12 | A missing framebuffer response was not refused | **Closed** | `iommu/mod.rs:711-717` prints `framebuffer unknown … not enabling` and returns `Unsupported::FbUnknown` before any `TE`; host KAT `tools/vtd-state-logic-tests/src/lib.rs:253-258`; cell `vtd_fb_unknown` `test_harness.rs:52200-52227`. |
| F13 | The kill-switch recipe normalised more than addresses | **Closed** | `scripts/ot132-killswitch-recipe.sh:33-41` builds with image A's dev/opt-level/codegen-unit/UB settings and the same `NEO_BUILD_ID`; `:46-58` keeps immediates and displacements and self-checks `mov $1` vs `mov $2`; `:78-88` requires byte-identical `.text`, `.rodata` and `.requests`, and reports `.data` (explained as line/location records). |
| F14 | A DMAR that parses to no DRHD left `dma_isolation = Remapping` | **Closed** | `iommu/mod.rs:919-963`: the parse result is filtered on non-empty `drhd_bases`; the `else` records `Unreadable` through `st::outcome` and `record_vtd`; cell `vtd_dmar_unparsable` `test_harness.rs:52133-52149` asserts `state=tables-unreadable`, `block_devices=0`, `storage_bme=0`. |

## Relay 706 findings, F1–F11 (the numbers the fix commits name)

| # | Finding | Status | Evidence at this head |
|---|---|---|---|
| F1 | RTL8125 grants DMA after a failed fence | **Closed** | Same as relay-707 F1; `vtd_rtl8125_fence_fail` cell. |
| F2 | `vtd=off` declared `NotDriven` without proving firmware translation off | **Closed** | `iommu/mod.rs:1044-1058` turns firmware `TE`/`QIE` off first; `:1061-1067` records `Skipped(Disabled)`; `failure_path` (`:595`) proves every unit off; `vtd_state_logic.rs:224-232`; cell `vtd_off_firmware_te` `test_harness.rs:52106-52127` asserts `TES=0`. Design §8's sentence that the entry “skips `iommu::init`” (`DESIGN … ot132:447`) is stale: the code runs the read/disable/prove-off path. |
| F3 | A checksum-valid DMAR that fails the detailed parse left `Remapping` | **Closed** | Same as relay-707 F14; `iommu/mod.rs:919-963`; cell `vtd_dmar_unparsable`. |
| F4 | Production fencing never consumed the DRHD coverage decision | **Closed** | `segments_supported` and `coverage_gaps` above; `repoint` refuses an uncovered sid (`iommu/mod.rs:1825-1833`); cell `vtd_uncovered`. |
| F5 | The blocked domain was not published to non-coherent units | **Closed** | `alloc_zeroed_frame` (`iommu/mod.rs:155-178`) flushes **every 64-byte line** of a new table frame when any unit is non-coherent, before the frame is published; `FLUSH_NEW_FRAMES` set at `:1090-1092`. |
| F6 | EHCI's existing early path ran after VT-d (D4) | **Closed** | `ehci.rs:397-407` `defer_early` is called from `quiesce::quiesce_all` (`quiesce.rs:159-162`), which runs at `main.rs:828-830`, before `iommu::init` at `:833`; `defer` clears BME and reads it back. |
| F7 | An incomplete xHCI capability walk was recorded as quiesced | **Closed** | `quiesce.rs:261-268` feeds `caps.stop.is_none()` to `legacy_evidence`; `quiesce_logic.rs:146-154` returns `Err(Step::Handoff)` for an incomplete walk; `:162-170` treats an all-ones `USBSTS` as no proof of halt. Both still run Q5, so the outcome is `Failed`, never `Quiesced`. |
| F8 | A failed chosen xHCI had no bind-failure cleanup | **Closed** | `FailGuard` `xhci.rs:2910-2988`; `block_unbound` before the arena check `:2787-2800`; not-halted-after-reset refusal `:697-707`; cell `vtd_xhci_bind_fail`. |
| F9 | Allocation still occurs under the IOMMU state lock | **Open (narrow)** | `repoint` still calls `alloc_zeroed_frame()` while `STATE` is held when a bus has no context table: `iommu/mod.rs:1837-1842`, called under `fence_source_id` (`:1463-1472`), `identity_source_id` (`:1805-1812`) and `block_source_id` (`:1707-1729`). `invalidate_round` is fixed (fixed `RoundResult`, no `Vec`), and `ensure_fence_domain` now builds outside the lock, but this one allocation path remains. It is unreachable for an `enumerate_all` sid today because `build_identity` creates a context table for every enumerated bus; it becomes reachable for a sid on a bus that appears after enumeration. Concrete input: call `identity_source_id(sid)` for a sid whose bus has no context table; the frame allocator runs under `STATE`, contrary to design §4.3. No deadlock is claimed; the lock-scope contract is violated. |
| F10 | The kill-switch recipe was not an image-A equivalence proof | **Closed, with a `.data` residual** | The recipe now uses image A's dev settings and keeps immediates (`scripts/ot132-killswitch-recipe.sh:33-58`), requires raw `.text`/`.rodata`/`.requests` equality (`:78-86`), and reports `.data`. `.data` differences are not proved to be only panic locations; the structural `cfg(vtd)` allow-list remains the primary argument. |
| F11 | The newly advertised VT-d host configuration failed a test | **Closed** | `tools/dma-isolation-logic-tests/src/lib.rs:295-307` now includes code 5 and asserts `RemapFailed` under `vtd`, `Unknown` without it; the full host run above passes 12 tests with `--features vtd`. |

## New findings

### N1 (P1) — the refusal sweep skips DMA-capable classes it does not name

`strip_bus_mastering` clears only functions for which `classify()` returns `Some`, and only when the
table says `Refuse`:

- `vtd_policy_logic.rs:123-149`: `classify` maps `(0x01, …)`, `(0x02, …)`, `(0x03, …)`, `(0x04, …)`,
  `(0x0c, 0x03)`, `(0x0d, …)`, and **`_ => None`** (`:147`). A processing accelerator (`0x12`), simple
  communication / ISH / HECI (`0x07`), system peripheral (`0x08`), Thunderbolt `0x08/0x80`, and other
  serial-bus functions are `None`.
- `dma_isolation.rs:262-264`: `if class.is_none_or(…) { continue; }` — a `None` function is never
  cleared, never counted, never printed.
- `dma_isolation.rs:211-218` then prints “every class the table refuses has bus mastering cleared on
  …, already off on …, UNCONTAINED on …; display and USB4 left as firmware set them”. The NPU/ISH/HECI
  are neither refused nor named.

Design §6's last row is explicit: “any other DMA-capable function no driver binds … bus mastering
cleared (refusal sweep)” (`DESIGN … ot132:344`). The Zenbook table lists
“NPU, ISH, audio, HECI/ME, SMBus, SPI, other PCH functions” as no-driver functions
(`DESIGN … ot132:399`). The NPU and ISH/HECI are DMA-capable; SMBus/SPI are not. The allow-list
therefore leaves exactly the kind of function the row is for.

**Concrete input:** a Zenbook with firmware leaving Bus Master Enable set on the NPU
(class `0x12`) or the ISH/HECI function (class `0x07`), booted with a checksum-damaged DMAR
(`tables-unreadable`) or with a unit that will not clear (`remap-failed`). `hold_if_refusing` sweeps
storage, net, audio, USB and the classes it knows; the NPU/ISH is skipped (`classify → None`), its
COMMAND still has bit 2 set, and the hold line says only display and USB4 were left. The unit may still
translate with firmware tables (`remap-failed`) or the tables are unreadable, so the NPU can DMA to
whatever those tables permit — kernel or model memory in the worst case. The `vtd_remap_failed` /
`vtd_unreadable_*` cells do not catch it: their seam sets BME only on storage (`dma_isolation.rs:189-200`)
and `storage_bme()` counts only AHCI/NVMe/class 0x01.

**Fix direction:** sweep by the design's deny-list (display and USB4 left alone; known non-DMA bridges/
SMBus excluded) rather than a class allow-list, or make `classify` return `Class::Unclaimed` for every
DMA-capable class it does not explicitly know. Add a host case for `0x12` and `0x07`, and a QEMU cell
that sets BME on a fake class-0x12/0x07 function and asserts `bme=0` after the sweep.

### N2 (P2) — the census `policy=` column says more than the kernel did

The census prints `domain=` from the hardware context entry (truthful) and `policy=` from
`action(state, classify(dev))` (`iommu/mod.rs:1341-1366`, `:1783-1801`). That is not the function's
state:

- **BE211 on `Remapping`.** `classify(0x02, 0x80, vendor 0x8086)` → `Class::Wifi` (`vtd_policy_logic.rs:140`),
  and `action(Remapping, Wifi)` → `Fence` (`:94`), so the census prints
  `domain=identity … policy=dma=fenced`. No BE211 driver is built in image A (`iwl-be211-probe` is not
  in `PRODUCT_IMAGE_KERNEL_FEATURES`; it is only a probe that binds nothing), and design §7 says the
  BE211 is “identity until its bind” (`DESIGN … ot132:396`). The line claims a containment the kernel
  has not established.
- **A quiesce-failed xHCI on `Remapping`.** The design's §6 row says “identity; bus mastering off, or
  uncontained; not counted as contained”. The table has no such class: `classify` returns `UsbBound`,
  the census sees `blocked=false`, and prints `policy=dma=fenced` while `domain=identity`. The separate
  `isolation: partial` line is correct, but the census column contradicts it.
- **A stuck BME on a refusing state.** `strip_bus_mastering` counts `stuck` and prints `UNCONTAINED`
  (`dma_isolation.rs:272-277`), but the later census has no stuck flag: it prints `bme=1 policy=dma=refused
  (bus mastering off)` (`iommu/mod.rs:1782-1801`). The hold line is right; the census column is wrong.
- **The iGPU under narrowing.** `classify` → `Display`, `action(Remapping, Display)` → `Identity`, while
  the actual domain may be `DID_GRAPHICS` (`domain=graphics`). Not in image A (no `accel-intel` in the
  product list), but a vtd+gfx test build prints `domain=graphics policy=dma=identity`.

**Fix direction:** make `policy` use the actual bound/quiesce/domain state: `-` or `dma=identity` for a
function with no driver, a `quiesce-failed`/`identity` line for the failed USB controller, `UNCONTAINED`
when `action==Refuse` but `bme=1`, and the graphics row when the context entry is `DID_GRAPHICS`. Add a
host test for the census mapping, not only for `action()`.

### N3 (P3) — the one table has no row for a quiesce-failed USB controller

Design §6 lists “any USB controller whose quiesce failed” as its own row (identity; BME off or
uncontained; not counted). `Class` has `UsbBound`/`UsbUnbound`/`Usb4` only (`vtd_policy_logic.rs:14-40`),
and the host `DESIGN` table has no such row (`tools/dma-isolation-logic-tests/src/lib.rs:31-43`). The
nearest row, `UsbBound`, says `Fence` on `Remapping`, which is false for a failed controller. This is
the table-completeness half of N2; fix them together.

### N4 (P3) — a second path decides for itself: virtio-accel

The shipped image gates virtio-net/virtio-blk through the table (`net/mod.rs:43-55`, `block/mod.rs:793-808`),
but `virtio_accel::probe_pci` calls `pci::enable_memory_and_bus_mastering(dev)` unconditionally
(`kernel/src/drivers/accel/virtio_accel.rs:302`) and never reads `dma_isolation::state()` or
`vtd_policy_logic`. It is not in image A (`virtio-accel` is a test feature), so this is not a shipped
reach; it is a path that would grant BME on `Unreadable`/`RemapFailed` if the feature is ever added. The
iGPU path is conservative but also decides from `iommu::enabled()` rather than the table
(`graphics_arena.rs:173`, `accel_intel.rs:412`); it only grants on a proven domain, so no reach is added.

## (a) What the `dma:` line, the census `policy=` column and the hold line say

- **The machine-wide `dma:` line is accurate.** `record_vtd` prints `isolation=<state> reason=<reason>`
  (`dma_isolation.rs:140-145`); on the refusing states it says `tables-unreadable` / `remap-failed`, and
  the census header says `domain=unknown (a unit may translate …)` or `unknown (the tables couldn't be
  read)` (`iommu/mod.rs:1325-1336`). That is the right “unknown where the kernel can't know”.
- **The census `policy=` column is not accurate for the cases in N2.** It is a class lookup, not the
  function's actual state. On the Zenbook `Remapping` boot the BE211 line reads
  `domain=identity … policy=dma=fenced`; a quiesce-failed xHCI reads `domain=identity … policy=dma=fenced`;
  a stuck bit reads `bme=1 policy=dma=refused (bus mastering off)`. The line's own `domain=`/`bme=`
  fields contradict the `policy=` field, so a careful photographer can see it, but the column itself
  fails the “exactly what the table grants and no more” test.
- **The hold line is accurate for the classes it sweeps, and incomplete for the ones it does not.**
  It prints the cleared/already-off/UNCONTAINED counts and the display/USB4 exception
  (`dma_isolation.rs:211-218`). It does not name the NPU/ISH/HECI (N1), so it says “only display and
  USB4” when more functions may still have BME. On a stuck BME it says `UNCONTAINED on <n>` and the
  per-function sweep line names the BDF (`:279-287`), which is good.
- **Residual:** on a table-unreadable boot `OUTCOME` is `None`, so the hold's `reason=` prints `-`
  rather than a reason (`dma_isolation.rs:206-209`); the state line is still clear. The `NOTICE` string
  itself still says “device DMA runs in the fenced arena only” (`dma_isolation_logic.rs:206-207`); the
  following `arena_scope_line` (`dma_isolation.rs:175-178`) corrects it to USB/network/audio, but the
  first sentence is broad.

## (b) The refusing states: what is left able to DMA

**Not just display and USB4.** On `tables-unreadable` and `remap-failed` the sweep clears the classes
`classify` knows (`dma_isolation.rs:262-264`), but not:

- the NPU (`0x12`), ISH/HECI (`0x07`), a Thunderbolt `0x08/0x80` controller, or any other DMA-capable
  class outside the allow-list. These keep firmware's BME. This is N1.
- **Display** (`Class::Display → AsFirmware`, `vtd_policy_logic.rs:114`) and **USB4** (`Class::Usb4 →
  AsFirmware`) are left as the design says. A faulty or attacker-controlled display or USB4 router with
  BME on can reach whatever the current translation permits: on a `RemapFailed` boot a unit may still
  translate with firmware tables the kernel neither built nor validated, so it may reach all RAM; on a
  `Unreadable` boot the kernel has not read the units, so it cannot bound the reach either. If the
  failure path proved every unit off, the reach is physical (all RAM). The design accepts this, but it
  means these are not “contained”; they are deliberate residuals.
- **Does the screen tell the person?** Partly. The hold line says “display and USB4 left as firmware set
  them”; the census prints `bme=` and `policy=dma=as-firmware-left` for them. It does **not** say they can
  reach memory or call them uncontained, and on a `RemapFailed`/`Unreadable` boot the census header's
  `domain=unknown` is the only statement of the unknown reach. A person who reads the hold line sees
  “left alone”, not “can reach everything”. That is a disclosure gap, not a new containment decision.
- **The design names no other class as left alone**; the implementation leaves the unclassified classes
  by omission, not by design. That is the containment FAIL.

## (c) `vtd=` tokens and the `--vtd-menu` image

**PASS, with a builder caveat.**

- The kernel honours `vtd=preflight`/`vtd=off` only under `cfg(feature = "vtd-boot-menu")`
  (`iommu/mod.rs:866-885`); otherwise it prints `boot entry asks …: ignored` and starts VT-d normally.
- The feature exists at `kernel/Cargo.toml:393-396`; xtask adds it only when `ISO_VTD_MENU` is set
  (`tools/xtask/src/main.rs:9301-9304`), and `ISO_VTD_MENU` is set only by `iso --vtd-menu`
  (`:12707-12721`), which requires `--product-kernel` or `--with-model`.
- `--vtd-menu` and `--persist-mib` are refused together in `write_limine_conf`
  (`:30456-30461`): “both write the boot menu”; no persistent image is produced. This is the only
  persistent form in the builder (the design says so, and the xtask test `vtd_menu_adds_two_entries`
  covers the menu shape).
- **Caveat:** `vtd-boot-menu` is an ordinary compile-time feature. A hand-built kernel, or
  `iso --product-kernel --features vtd-boot-menu`, can add it without `--vtd-menu`; that image is a
  boot witness, not the run image, and the `--persist-mib` refusal is attached to the `--vtd-menu`
  path, not to the feature. The builder's `--vtd-menu` image is therefore both token-enabled and
  non-persistent; a deliberately hand-built feature combination is outside that guarantee.

## (d) D2: any RMRR in usable RAM is refused, nothing reserved

**PASS on the stated policy, and no containment is added.**

- The design states it in both places: `DESIGN … ot132:307` (the D2 row: “an RMRR that overlaps usable
  RAM at all is refused … nothing is reserved”) and `DESIGN … be211:112` (step 5: “as built, deviation
  D2: it reserves nothing, it refuses”). The old reserve sentence is gone.
- The code matches: `iommu/mod.rs:768-772` returns `Memory::UsableAllocated` for **any** overlap with a
  usable range; `dmar_scope_logic.rs:157-160` returns `Conflict`; `iommu/mod.rs:833` maps it to
  `Init::RmrrConflict`; `vtd_state_logic.rs:405-408` makes that `Unreadable`.
- **Containment cost:** none that the design's own model counts. The RMRR's device is either an
  identity device (which already reaches all RAM) or a fenced/blocked device (whose domain never maps
  the RMRR), and on the refusal the DMA drivers are refused and the units are proven off by the failure
  path. The frames are not reserved, so the kernel may later allocate them; that does not add a reach
  for a device that was already identity, and the devices that could use an RMRR are the ones design §5
  keeps in identity. The real cost is availability: a machine whose firmware put an RMRR in free usable
  RAM boots `Unreadable` and refuses storage/network instead of continuing.
- **One wording nit:** `untranslated_domain` labels an `RmrrConflict` `Unreadable` as “a unit may
  translate with tables this kernel didn't build” (`iommu/mod.rs:1327-1329`), which is not the reason
  for D2 (the tables and memory map disagree). It is still an unknown/physical-safe statement, but not
  the precise cause.

## (e) What the Zenbook run must show

The design's list (`DESIGN … ot132:436-479`) is the authority. In order:

1. Per unit before its `TE` write: `base`, `ver`, `cap`, `ecap`, `gsts`, `pmen`, `inv=<reg|qi> enabling`;
   after: `TES=1`, `fsts` clean. **All units**, not just unit 0.
2. The framebuffer's physical range and `identity-covered=true`; every RMRR's range/segment/scope and
   disposition; the USB RMRR “retired after quiesce” only for controllers that read back quiesced,
   “kept” otherwise; the common AGAW/coherence.
3. Q2–Q5 per xHCI, no `isolation: partial`/`UNCONTAINED`; the unbound xHCI `blocked=true` and BME=0;
   the census shows it `domain=blocked`.
4. `dma: isolation=remapping reason=-` (the refined line) and **no notice**.
5. `xhci: fenced sid=… did=2 inv=ok`; a USB keyboard/mouse works; the AX88179 leases if attached.
6. The fault hold: `faults=0 overflow=0` after `polls=300`, no fault on any sid. Any fault is V5/V6/V9;
   the named controller's DMA is refused on the next build until explained.
7. The census matches design §7: storage identity, iGPU identity, BE211 identity until its bind,
   Bluetooth identity, USB4 identity, second xHCI blocked; BME as read now.
8. The `vtd=preflight` entry shows the preflight lines before any `TE`, `state=NotDriven
   reason=preflight-only`, the notice, **and the per-function census** (the new `census_untranslated`
   prints it; that is V4's next-boot discriminator). The `vtd=off` entry shows
   `vtd=off on the boot entry: proving every unit off`, every unit `TES=0`, then `reason=disabled-at-boot`
   and the notice. Neither writes the internal NVMe.

**This round added to the photographed evidence:**

- the census `policy=` column, and the requirement that it agree with `domain=`/`bme=` — currently it
  does not in the N2 cases, so the photo must be read with that caveat;
- on a refusing boot, the hold line with `cleared=`, `already_off=`, `UNCONTAINED=` and the
  display/USB4 sentence, plus the per-function `dma: … refused: bus mastering 1 -> 0` / `UNCONTAINED`
  lines (`dma_isolation.rs:211-218`, `:279-287`);
- the `UNCONTAINED` line for a stuck EHCI (`ehci.rs:587-603`) or a stuck xHCI (`xhci.rs:2910-2988`);
- the `framebuffer unknown … not enabling` line and `reason=fb-unknown` if the Limine response is
  missing (`iommu/mod.rs:711-717`; QEMU cell `vtd_fb_unknown`);
- the `vtd=` ignored line on a non-run image (`iommu/mod.rs:879-882`), and the `vtd=off`/`preflight`
  proof lines on the run image;
- the `faults=unknown (no unit under this kernel's control: …)` hold line on a refusing boot
  (`iommu/mod.rs:1935-1953`).

**What the run cannot show:** an errant xHCI DMA outside the arena faulting (QEMU cells only); a real
multi-unit machine with one failed unit; a real RTL8125/EHCI (the Zenbook has neither); the NPU/ISH
sweep (N1) — those need a QEMU cell or the AMD main PC/Lenovo. A green §8 run cannot clear N1/N2.

## What passes (so the fail is scoped)

- The successful `Remapping` path: xHCI/RTL8125/audio fence, storage/display identity, the checked
  re-point and its completion contract, the unbound blocked controller, the fail-guard cleanup.
- The refusing-state storage/EHCI/xHCI clear-and-read-back and the `UNCONTAINED` wording for the classes
  the sweep knows; the six new cells are wired and assert `bme=0` where they claim it.
- The DMAR parse/segment/framebuffer refusals, D2, the `vtd=` gating and the persistent-image refusal.
- The one-table host KAT (66 cells) and the 97 host tests above.
- The kill-switch recipe's image-A settings and its immediate-preserving comparator.

## Bottom line

The fix round closes the fourteen relay-707 findings and ten of the eleven relay-706 items. The
successful path is in good shape. The failure states still leave DMA-capable functions outside the
table's class list (N1), and the new census `policy=` column reports a containment that the kernel has
not established for the BE211, a quiesce-failed xHCI and a stuck BME (N2). Fix N1 and N2 before the
branch claims the design §6 table; N3 (the missing quiesce-failed USB row) and 706 F9 (the remaining
allocation under the state lock) are narrow follow-ons. Add a QEMU cell for an unclassified class-0x12/
0x07 function and a host test for the census mapping, so the gate can catch both.

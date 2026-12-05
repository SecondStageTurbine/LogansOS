<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 519 — #176 OT-132 design review (Janus)

Reviewed **`5640c999c5da0fa36c491a177bc28c320daad36c`**, not the subsequently moving PR branch.
Dispatch: `Plans/DISPATCH-2026-12-05-relays-519-520-pr176-ot132-design.md`, Section 519.
RETURN branch: `codex/pr176-ot132-design-janus`, based on
`origin/main` **`16af4965bb948597198e0245348eee0a04c789b9`**.

**Verdict: FAIL — revise the design before the implementation dispatch.** Two checklist items pass;
eight fail. These are design findings, not complaints that the proposed code has not been written.
All design and code line references below are at the reviewed head, except the explicitly identified
settled policy on the RETURN base. `OT132` below means
`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`; `Arena` means
`docs/DESIGN-2026-12-05-be211-dma-arena.md`.

The dispatch's policy is binding: `iommu-not-driven` permits the fenced arena with a plain notice;
`tables-unreadable` refuses. `CLAUDE.md:816-823` on the RETURN base records it. OT132 §6 is answered,
not an open decision. This review does not ask J.c. to decide it again.

- [x] **1. Order — PASS as a design requirement.**

  OT132 §2.1 (`:33-40`) explicitly puts init before **every** DMA-capable driver and publishes its
  outcome before bind. That universal requirement includes storage, even though the examples omit it.
  The concrete insertion point must be before `drivers::block::init()` (`kernel/src/main.rs:799`),
  not merely immediately before net (`:812`). Block init calls the storage scan
  (`kernel/src/drivers/block/mod.rs:793-795`), which dispatches virtio-blk, AHCI and NVMe probes
  (`kernel/src/drivers/pci.rs:205-255`). They grant BME at
  `kernel/src/drivers/block/virtio_blk.rs:285`, `ahci.rs:149`, and `nvme.rs:145`; NVMe actually submits
  Identify DMA at `nvme.rs:195-210`, and AHCI calls Identify at `ahci.rs:227`.

  Thus those three are the concrete drivers that can DMA before any domain exists in the **current**
  order, or in an implementation that moves init only before net. Applying §2.1 literally fixes that
  on the common entry path used by the named machines; `vtd`-off/no-IOMMU paths intentionally have no
  hardware domain. Make the storage insertion explicit in the revision. Identity versus arena
  assignment for virtio-net is a separate failure in item 5.

- [ ] **2. xHCI hand-over — FAIL: timeout and surviving state are not specified safely.**

  The main order in OT132 §2.2 (`:50-60`) is useful: identity during handoff, BME clear plus read-back,
  reset, fence, rings, then the only BME grant. But “wait ... as today” (`:53`) does not establish BIOS
  release. The generic handoff returns `()` even when its verdict is `bios-owned`
  (`kernel/src/drivers/usb/xhci.rs:801,819-829`). The silicon handoff **forces** ownership after its
  500-ms timeout and also returns `()` (`kernel/src/drivers/usb/xhci_silicon.rs:413,430-451`). Neither
  gives bring-up a success/failure result. A BIOS that never releases is a concrete case in which the
  inherited path proceeds to reset and later re-grants BME without demonstrated firmware quiescence.

  HCRST does not justify “nothing from the BIOS's schedule survives” as a complete ownership argument.
  PCI configuration, including COMMAND and MSI configuration, survives; USB legacy ownership/SMI
  registers survive too. Intel's [xHCI 1.2 specification, May 2019, §§4.22.1, 4.23.1, 5.4.1](https://www.intel.com.br/content/dam/www/public/us/en/documents/technical-specifications/extensible-host-controler-interface-usb-xhci.pdf)
  documents those reset boundaries. Clearing BME also is not proof that previously issued DMA has
  drained. The current halt/reset code is at `xhci.rs:661-679`; MSI is configured later at `:740-742`.
  State the halt, quiescence/drain, reset-completion and legacy-SMI read-back obligations, and whether
  unsuccessful handoff is a refusal or a separately justified recovery. Do not equate a forced bit
  write with BIOS acknowledgement. The specification's §4.21.2 recommends verifying HCHalted before
  clearing BME; the revision should account for that ordering too.

  **Windows:** firmware-left BME can DMA outside the *eventual arena* from entry through the identity
  handoff until BME is cleared. §2.2 deliberately retains that window; it is within the active identity
  domain, not a bypass of that domain. The unbound second xHCI retains identity reach indefinitely
  (`OT132:67-69`). After the intended fence, stale cached identity translations remain another possible
  window if invalidation fails but bind still grants BME (item 9). After a successful, completed fence
  and reset there should be no new OS-programmed out-of-arena window; that conclusion needs the missing
  completion checks, not just a context-entry read-back.

- [x] **3. Isolation state / several units — PASS for the stated state predicate.**

  OT132 §3 (`:130-135`) requires init success **and TES on every DRHD**, classifies partial enable as
  `NotDriven`, and publishes the result before binds with no later upgrade. For two units with
  TES `[1,0]`, the specified state is therefore not `Remapping`. This corrects the baseline's
  `any_enabled` aggregation (`kernel/src/drivers/iommu/mod.rs:486-511`) and `enabled()`'s `.any(...)`
  (`:514-524`). The device actions for that state still need item 4's corrections.

  This pass does not mean TES proves the tables are usable on every unit. The existing driver derives
  AGAW, coherence and 1-GiB-page support from unit 0 only (`iommu/mod.rs:412-429`), then installs the
  shared root on all units. The revision should require compatible capabilities/coherence across the
  full unit set before claiming usable remapping, and abort before TE on an incompatible set.

- [ ] **4. Failure behaviour — FAIL: stale policy, lost state distinctions, and an unchanged bypass.**

  OT132 §§2.2–2.4 (`:62-65,83-96,110-123`) and §7 (`:219-226`) disagree with the dispatch's settled
  policy and with one another. The AMD row says refused, the following paragraph keeps today's AMD
  path, and the failure table refuses USB on all `NotDriven` results. The proposed `NotDriven` refusal
  gate would encode the obsolete policy. A main-PC IVRS boot is the concrete contradictory input.

  | Class in the note | What the note says | Required disposition of the design |
  |---|---|---|
  | xHCI / USB | `NotDriven` refused; AMD exception elsewhere | One consistent arena-with-notice path for the settled undriven case; `Unreadable` refuses. A driven device whose fence fails still refuses. |
  | EHCI | “same bind order” only (`:71-72`) | State its undriven/absence/Unreadable outcomes explicitly, including firmware-left BME on refusal. |
  | RTL8125 | Existing opt-in table (`:115`) | Preserve the named opt-in policy, but prevent its existing any-unit test from overriding the all-unit decision. |
  | BE211 | Refuse (`:116`; Arena §5 step 3) | A deliberately remapping-only first rung may conservatively refuse; say that this is its rung prerequisite, not an I-14 ban on the settled arena fallback. |
  | PS/2 / I2C PIO | Unaffected (`:117`) | Sound for non-DMA operation. |
  | NVMe/VMD / GOP | “unaffected” (`:118`) | State the actual partial-enable disposition: successful units retain identity translation and failed units may remain physical; do not imply rollback that is not specified. Include the omitted QEMU classes (item 5). |

  A second concrete case is two units, one enabled, with RTL8125 behind the failed unit. Its unchanged
  `vtd_fence` checks only `iommu::enabled()` (`kernel/src/drivers/net/rtl8125.rs:399-405`);
  `bind_containment` turns that result into its DMA mode (`:417-423`). Merely fixing the global state
  does not make this path consume it. Specify the all-unit/state check at that consumer too.

  Finally, §2.4 (`:100-110`) says **every** false result, including `no DMAR`, makes `NotDriven`;
  §2.3's Lenovo/QEMU rows instead say `NoIommu`. Preserve the authoritative table classification:
  neither DMAR nor IVRS is not the same as unreadable tables. Otherwise a damaged-table boot can be
  relabelled as undriven and take the relaxed fallback once the policy is corrected. Absence,
  ambiguity, unsupported hardware, failed startup and failed per-device fence need separate outcomes.

- [ ] **5. Identity list / blocked-domain next step — FAIL.**

  OT132 §4 (`:145-155`) names the important known Zenbook functions, including the second xHCI,
  USB4, Bluetooth, iGPU and VMD. Its “other PCH functions” is not an auditable exhaustive census,
  and it supplies **no q35 inventory**, despite naming q35 boot paths in §2.3.

  Concrete omissions are virtio-blk and virtio-net; AHCI and NVMe also appear in the scenario-dependent
  q35 configurations (`tools/xtask/src/main.rs:17664-17716,17733-17751`). Virtio-net is especially
  consequential: the classifier marks **all** network-class devices connectivity
  (`kernel/src/drivers/pci.rs:90-108`), but its probe grants BME at `net/virtio_net.rs:177` and sets
  DRIVER_OK at `:237` without the new bind fence. Moving init earlier leaves it in identity, contrary
  to §2.1's “each one ... fences itself”. Specify whether it is an explicit trusted exception or is
  being converted, with the matching buffer policy; do not silently include it in a claim of fenced
  connectivity. Name the exact new q35 USB scenario's devices/options as well.

  The next step (`OT132:162-167`) is not yet coherent with §2.2: at init, the xHCI driver has not bound,
  so an “unbound connectivity” sweep would block the very BIOS DMA that the handoff requires to remain
  identity-mapped. Specify a staged handoff/quarantine transition and required firmware mappings.
  Also give the actual predicate: today's `iommu_class` includes network and USB host classes only,
  not a general Thunderbolt/USB4 or Bluetooth category. Arena §6 (`:123-125`) explicitly says class-0x0D
  Bluetooth is substrate today yet expects that same future step to block it. Without an explicit
  expansion it stays identity-mapped. A runtime BDF/domain/BME census, including these exceptions,
  would make the proposed boundary reviewable.

- [ ] **6. RMRRs — FAIL: no scoped preservation or overlap policy for USB.**

  OT132 §2.2 (`:51-58`) relies on identity covering firmware RMRRs; §5 V5 (`:191`) then forbids mapping
  an RMRR into shared `DID_FENCE` and treats a fault there as unfinished handoff. That is not a rule for
  honouring **every** device's RMRRs. The baseline only records unscoped `(base,limit)` pairs
  (`kernel/src/acpi/dmar.rs:30-33,55-58`); its pure parser says a scoped device's inclusive range MUST
  remain identity-mapped (`kernel/src/acpi/dmar_logic.rs:187-190`). Identity covers only low 512 GiB
  (`iommu/mod.rs:145-166`), and `fence_source_id` builds an arena-only domain (`:536-555`).

  **Concrete cases:** a valid RMRR for the bound xHCI outside `dma_arena` disappears at step 5; an RMRR
  above 512 GiB is absent even before handoff; a scoped RMRR overlapping governance RAM cannot be
  mapped without defeating containment. An RMRR shared by USB and another function also cannot be
  indiscriminately inserted into every connectivity device's shared domain.

  Require scope/segment resolution, inclusive-range validation and reservation before allocation;
  choose scoped per-device mappings or a documented, proven retirement/refusal path. Define the
  action for overlap with either arena and with governance/tensor memory (refuse conflicting
  containment; never broaden access to governance). Arena §§5,7 (`:98-100,133-146`) discusses Wi-Fi
  scope handling but has no overlap rule either, and §10 (`:178-182`) schedules scope parsing **after**
  OT-132, so that future loader work cannot supply USB's missing prerequisite.

- [ ] **7. Zenbook V1–V9 proof run — FAIL overall; the disk restriction is sound.**

  OT132 §5 chooses the right screen-capable image, but it does not make every promised observation
  available. The authoritative target runbook confirms no serial
  (`docs/runbook-baremetal-zenbook-s14.md:23`) and the progress mirror stops when another renderer
  takes over (`:65-83`). Reference that runbook explicitly and specify the evidence holds.

  | Mode | Assessment of its named discriminator |
  |---|---|
  | V1 | PASS for a visible `no DMAR` line; FAIL as a conclusive explanation of firmware setup without distinguishing unreadable tables. |
  | V2 | PASS for the logged capability rejection; “USB refused meanwhile” needs the settled-policy correction in item 4. |
  | V3 | PASS as a proposed discriminator if GSTS/fault registers are actually added; print unit base/index so multiple-unit evidence is attributable. |
  | V4 | FAIL: a hung enable cannot print its subsequent fault-status line. Existing `unit base set` is printed **after** `enable_unit` returns (`iommu/mod.rs:488-491`). Specify pre-enable per-unit breadcrumbs, bounded phase waits, and a recovery/next-boot discriminator if execution cannot continue. |
  | V5 | FAIL: a fault outside the arena does not uniquely mean SMM; it could be an escaped descriptor or a required RMRR. Print the address, scoped RMRR membership, ownership/SMI state and phase, with refusal rather than just extending the wait. |
  | V6 | FAIL: an address alone does not name a live allocation; provide an allocation/range lookup and phase evidence to distinguish it from firmware DMA. |
  | V7 | FAIL: an enable/capability/allocation failure can legitimately produce `NotDriven` without V1–V3. The revised table needs explicit failure reasons and the correct fallback outcome. |
  | V8 | FAIL: a black panel cannot display the framebuffer address or fault record being requested. Capture the framebuffer physical range and map coverage **before** TE, and provide a preflight refusal or controlled rollback/reboot comparison on the same available channel. |
  | V9 | FAIL: no production poll/report/hold mechanism is named. A nonzero counter also does not uniquely mean an address above 512 GiB; wrong/missing contexts and per-unit capability mismatches can fault too. |

  V5/V6/V9 and the “fault counter stays at 0” pass condition have a common gap: fault MSI is masked
  (`kernel/src/drivers/iommu/mod.rs:303-305`); the software counter increments only when records are
  processed (`:330-351`). At this head `poll_faults` (`:693-701`) is called only by test-harness paths,
  for example `kernel/src/test_harness.rs:17684-17691`, not by the product hold. Add bounded polling
  with visible count/SID/address/reason/overflow reporting during the hold. An unpolled zero proves
  nothing. Define when the hold starts and ends, before the compositor hides its evidence.

  **No internal NVMe writes: PASS.** OT132 §4 (`:151`) explicitly forbids them; §5 uses image A rather
  than a disk-sink bundle. The runbook (`:26-63`) prohibits provisioning a sink on the internal drive
  and documents the write guard. With VMD enabled, the code only reports the hidden disk
  (`kernel/src/drivers/pci.rs:259-274`). Retain those restrictions while fixing observability: an
  internal NVMe log sink is not a permissible answer to V4 or V8.

- [ ] **8. Kill-switch / previous-layer equality — FAIL: assertion without a proof recipe.**

  OT132 §§2.3,7 (`:78-80,219-227`) asserts unchanged feature-off behaviour, but names no paired build,
  byte comparison or feature-off regression oracle. The existing module being compiled out is only
  part of the claim: boot order, xHCI, the state finalisation and feature composition also change.
  Current init and ACPI calls are gated (`kernel/src/main.rs:758-765,841-842`); preserve equivalent
  guards around every new action.

  **Concrete case:** add `vtd` to `desktop` as §2.3 proposes. `--no-default-features --features desktop`
  still enables it through that explicit feature; it is not a way to build the same image with VT-d
  disabled. `desktop` composes `product`, not vice versa (`kernel/Cargo.toml:157-167,249-263`), and
  image A explicitly selects desktop (`tools/xtask/src/main.rs:8520-8521`). State exactly which image
  feature list/profile is the rollback build and what “previous layer” means after #171.

  Specify pinned toolchain/profile/inputs and a feature-off comparison against that previous layer
  (accounting for `NEO_BUILD_ID`, printed at `kernel/src/main.rs:660-664`), plus the same boot/USB/storage
  outputs and gates. A no-DMAR runtime return is not bit-for-bit feature-off proof; it executes extra
  discovery/logging. Neither equality nor a runtime rollback run was performed by this design review.

- [ ] **9. Invalidation / other CPUs / pitfall bank — FAIL.**

  OT132 §7 (`:221-223`) cites CP-77 and says “No cross-CPU code.” CP-77 covers BME/ring ordering
  (`docs/concurrency-pitfalls.md:3623-3644`); it does not establish VT-d table publication, cache
  invalidation completion, or serialisation with later context writers. The baseline does hold the
  leaf state lock for fence/repoint (`iommu/mod.rs:531-555`), publish table edits, then invalidate
  context followed by IOTLB (`:657-688`). Those are useful mechanisms, not sufficient completion proof.

  **Concrete failure:** prime an identity translation, then hold CCMD.ICC or IOTLB.IVT set through the
  spin budget. Both helpers return `()` after exhaustion (`iommu/mod.rs:276-298`); `repoint` still
  returns `true` (`:683-688`). xHCI step 5 can therefore succeed and step 6 grant BME with an old
  identity translation still cached. The proposed negative control must cover this stale-cache case,
  not only a fresh translation miss. Context entries also have two separate live stores (`:679-681`),
  so require a quiesced requester and a spec-backed publication sequence, not a CPU mutex alone.

  Add pitfall-bank rows/consultation and discriminators for at least:

  | Class | Required guard and discriminator |
  |---|---|
  | Context/page-table publication and cache visibility | Specify coherent/noncoherent writes and present-bit transition; prime an old mapping and show the post-transition out-of-domain request faults. |
  | Context then IOTLB completion, including multiple units | Return checked completion/failure for each unit; inject each timeout and assert BME stays off and the domain is not reported armed. State the required in-flight DMA drain semantics. |
  | Other CPU/context writers and state publication | Name all writers (including identity restore, graphics and later Wi-Fi), their lock and bind/AP phase; race conflicting transitions in a controlled gate, or enforce and assert a boot-only phase that makes them impossible. |

  AP bring-up currently follows these probes (`kernel/src/main.rs:884` onward), so the initial bind
  can be single-CPU; that does not make DMA or IOMMU caches synchronous. Deleting the connectivity
  sweep (§2.1) removes one writer, not all invalidation/ordering obligations. This item requests a
  design amendment; no pitfall-bank or kernel files are changed in this RETURN-only lane.

- [ ] **10. Prior art / licences / dates — FAIL: required section absent.**

  OT132 has no prior-art/trap-mining section, source/licence/freshness table, or source-to-trap mapping.
  V1–V9 is a symptom bank, not a documented VT-d bring-up survey. The old BUILD-V THINK
  (`Plans/THINK-2026-06-13-phase-7.5-build-V-vtd-iommu.md:17-43`) cites sources and stale-IOTLB/RMRR
  traps, but OT132 does not adopt and revalidate that material for early init, multi-unit Panther
  Lake and xHCI handoff. The driver comments cite Intel and Linux
  (`kernel/src/drivers/iommu/mod.rs:25-28`); comments without pinned revisions, licences and checked
  dates do not satisfy this dispatch item either.

  **Concrete missing trap:** the existing silent invalidation-timeout success in item 9 has no V-row
  or completion discriminator. The handoff/reset-survival issue in item 2 is another source-backed
  omission. Add the applicable Intel VT-d/xHCI sections and reviewed Linux/BSD or other primary
  implementations with exact revisions, licence, last-commit date/date checked, what is used only
  for principle, and each trap's gate/screen discriminator. There is no evidence of newly borrowed
  source code in this docs-only change; this finding does not allege unlicensed copying.

Validation: read both complete design notes and the cited source at the pinned head; inspected the
current policy and the prior VT-d THINKs; checked Intel's xHCI reset/handoff specification above
(accessed 2026-12-05; paraphrase only, no source copied). The local semantic-search health request
to `127.0.0.1:8404` returned connection refused, so discovery used direct reads/exact searches.
The staged RETURN passed `git diff --cached --check`. No kernel changes, hardware runs, QEMU runs
or CI claims are part of this design-only RETURN.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 733 — OT-128 G1 probe design (Atlas)

**Verdict: FAIL / revise the design before implementing the hardware path.** This is a design read, not a code review or a hardware clearance. No kernel code, build, QEMU run, close-gate run, or disk reclaim was performed.

- Reviewed `docs/NOTE-2026-12-07-ot128-g1-xe3-probe.md` at `claude/ot128-g1-xe3-probe`, commit `c27fb7af4d1ecf254bfd29756610e79f5b1c7d36`. All **NOTE** line references below mean that exact blob, whose change is docs only.
- RETURN branch: `codex/ot128-g1-probe-design-atlas`, based on `origin/main` at `517477ad78ecc7c2fe9706658ae66aadeaeb579d`.
- Ran the requested fetch/show. The named dispatch is relay 636, for M1d/M1e/M1h, with a different branch and RETURN. Relay 733's actual instructions are in `Plans/RELAY-QUEUE.md:571` and the user's message; those agree and govern this review and delivery.
- RAG health at `127.0.0.1:8404` refused connection (curl exit 7); used direct file reads and pinned upstream sources instead.

## Eight requested verdicts

| Item | Verdict | NOTE section and finding |
|---|---|---|
| 1. Reads only; no read side effects on this generation | **FAIL** | “What G1 touches, exactly,” lines 36–46, specifies only device reads. But “What G1 is for,” line 20, selects the pre-Meteor-Lake ACK address; the cited source does not establish its semantics on PTL. The all-register no-clear/no-latch/no-wake requirement is not established. |
| 2. Safe, defined values without forcewake/power changes; distinguish unavailable values | **FAIL** | Lines 19–22, 88–91 and “Prior art,” lines 103–105. Early Linux reads are useful evidence, but do not prove all five observations under unchanged firmware power conditions. D3 skipping is right; D0 with gated GTs, unreadable PM state, and unavailable versus real zero/all-ones are unresolved. |
| 3. Firmware BARs, decode/range checks, explicit refusal | **FAIL** | Lines 38–41 correctly prohibit sizing/COMMAND writes and skip on decode off. There is no pre-MMIO BAR range validation or refusal for an unknown/invalid extent. Alignment cannot supply an exact BAR size. |
| 4. Read-only, bounded mappings | **FAIL** | Lines 42–43 specify uncached 4 KiB mappings and unmapping, but never read-only page permissions. The intended page bounds can be enumerated; mapping ownership, collision handling and failure cleanup are unstated. |
| 5. No governance lock, new IRQ, or probe-caused DMA | **PASS (design scope)** | “I-14,” lines 48–53, together with lines 36–46. No governance transaction, ISR/IRQ registration, interrupt-enable write, DMA queue, firmware load or bus-master-enable write is in the proposed path. This is not a claim that firmware scanout or existing bus mastering ceases. |
| 6. F1–F11 observable and conclusive | **FAIL** | “Failure modes,” lines 79–98. Most raw observations are visible, but F9 cannot determine an unknown BAR size; F10 covers MMIO reads only; F11's static-photo acceptance is underspecified. Detailed row verdicts below. |
| 7. Feature-off unchanged kernel and QEMU negative control | **FAIL overall; kill-switch PASS as a proposed check** | “Kill-switch and build,” lines 55–63, is a sound design-level comparison. “The QEMU scenario,” lines 65–77, neither guarantees a COMMAND-writing control changes COMMAND nor independently detects all forbidden writes; the selected BAR0 is framebuffer RAM. |
| 8. Pinned offsets; no GPL code copied | **PASS** | “Prior art,” lines 100–108, pins Linux `292ac9b693fa`; the two named register headers are MIT at that pin. The NOTE contains prose/register facts, not copied driver implementation. An accurately cited old register can still be wrong for PTL (items 1–2). |

## 1–2. Register semantics and power conditions

I downloaded and read the Linux sources at full commit **`292ac9b693fa0ccb541abb54c60a8507507ce364`**, rather than relying on the prior G0 RETURN. The following separates what the source actually supports from what remains unproved.

| Observation | Pinned evidence | Result for this design |
|---|---|---|
| Primary `GMD_ID`, `0x000d8c` | `xe_gt_regs.h:38–47`; `read_gmdid`, `xe_pci.c:663–678`, reads it directly. | Supports a plain early identification read without a GT forcewake request in that function. No clear/latch operation appears in that access. Does not prove a meaningful result with PCI/device power unavailable. |
| Media `GMD_ID`, `0x380d8c` | `xe_gt_regs.h:11–17` supplies the media GSI offset; `xe_pci.c:671–674` adds it. `handle_gmdid`, lines 733–735, explicitly accepts absent/fused-off media when its decoded version is zero. | Same early-read evidence. A zero version can be legitimate absence; it is not proof of a powered-down media GT. |
| Claimed ACK, `0x130044` | `xe_gt_regs.h:648` defines the legacy symbol, **but `xe_force_wake.c:52–59` selects `FORCEWAKE_ACK_GT_MTL` for graphics version >= 12.70**. That register is `0x0dfc` at `xe_gt_regs.h:50`. | **Wrong generation selection.** PTL graphics is 30.00 (`xe_pci.c:181`), so the cited driver uses `0x0dfc`. A definition of the legacy address is not a PTL access/side-effect guarantee. |
| `GGC`, `0x108040` | `xe_regs.h:35–37`; integrated stolen detection reads it at `xe_ttm_stolen_mgr.c:112`. | Supports a direct configuration-value read, with GGMS in bits 7:6 and GMS in 15:8. That function does not request forcewake around the read. |
| `DSMBASE`, `0x1080c0` and `0x1080c4` | `xe_regs.h:39–40`; `xe_ttm_stolen_mgr.c:78` reads it in **`detect_lmembar_dgfx`**, not the integrated path cited by the NOTE. | Offset and two-dword mechanism are sourced. The integrated path at lines 105–175 does not read DSMBASE; its use on PTL under these exact power conditions needs a generation-specific basis. |

Sources: [register/GT headers](https://github.com/torvalds/linux/blob/292ac9b693fa0ccb541abb54c60a8507507ce364/drivers/gpu/drm/xe/regs/xe_gt_regs.h), [device register header](https://github.com/torvalds/linux/blob/292ac9b693fa0ccb541abb54c60a8507507ce364/drivers/gpu/drm/xe/regs/xe_regs.h), [early identification](https://github.com/torvalds/linux/blob/292ac9b693fa0ccb541abb54c60a8507507ce364/drivers/gpu/drm/xe/xe_pci.c#L615), [forcewake selection and ACK polling](https://github.com/torvalds/linux/blob/292ac9b693fa0ccb541abb54c60a8507507ce364/drivers/gpu/drm/xe/xe_force_wake.c#L45), [stolen-memory paths](https://github.com/torvalds/linux/blob/292ac9b693fa0ccb541abb54c60a8507507ce364/drivers/gpu/drm/xe/xe_ttm_stolen_mgr.c#L64).

**Concrete item-1 failure:** take the expected `8086:b0a0`, decode enabled, PMCSR D0. Following NOTE line 20 reads `BAR0+0x130044` and labels it GT wake acknowledgment. The pinned PTL-capable implementation selects `BAR0+0xdfc`. Thus the proposed register list is not established as five known, side-effect-free PTL registers. I am not asserting that the old address actually clears or wakes anything; its PTL semantics are unproved. Replace it with the generation-correct register and cite each register's read behavior (including any latch or implicit-wake behavior), or omit accesses whose safety cannot be established.

There are **five logical register observations but six 32-bit loads/six distinct offsets**, because DSMBASE has two halves. Correct NOTE lines 42–43 and 74; explicitly include `0x1080c4`, the read order, and the rule for joining/masking the result. Linux's `xe_mmio.c:274–290` explains why 64-bit MMIO register reads use 32-bit transfers. Do not silently replace the bounded pair with a generic retrying counter-read loop. [Pinned MMIO implementation](https://github.com/torvalds/linux/blob/292ac9b693fa0ccb541abb54c60a8507507ce364/drivers/gpu/drm/xe/xe_mmio.c#L274).

**Concrete item-2 failure:** decode is on and PMCSR says D0, but the media read yields zero. NOTE F7 permits both power gating and fusing, and supplies no discriminator between them. It must report `media=unavailable-or-absent` rather than claim either cause or a measured power state. Similarly, ACK=0 is a sampled acknowledgment value, not proof of every GT/engine power state. The wrong legacy ACK makes even that sample's interpretation unreliable.

Also, “Linux early probe does this” is not evidence that Linux leaves firmware's PCI state untouched: `__xe_pci_probe`, `xe_pci.c:1207–1225`, enables the PCI device and sets bus mastering before later MMIO discovery. Do **not** copy those changes into G1. The evidence is for individual register access, not equivalence of the full preconditions. `xe_mmio_read32` also has a conditional write workaround through `mmio_flush_pending_writes` (`xe_mmio.c:149–159,222–236`); copying that accessor would violate this probe's contract. G1 needs its own explicitly read-only accessor.

The power policy needs these outcomes before any MMIO:

- Accessible, valid PMCSR D3hot: print raw/state and skip; never attempt MMIO to discover what it returns.
- D3cold/unresponsive config: report unavailable/absent configuration. PMCSR cannot be assumed readable to distinguish this from an absent function.
- Missing/malformed/unreadable PM capability, or other non-D0 state: an explicit skip/unknown outcome unless a cited PTL guarantee permits the access. Never silently substitute D0.
- D0 with internal GT gating: cite which registers remain accessible and valid without forcewake; report indeterminate observations as indeterminate. If that guarantee is unavailable, omit/skip the affected read.

NOTE F4's universal “MMIO reads would return all-ones” is not established by its sources. Nonresponse is not a portable promise of a particular CPU-visible value. `xe_force_wake.c:119–123` treats all-ones ACK as unreliable MMIO, not a unique diagnosis of D3. The Linux [PCI power documentation, lines 85–112](https://github.com/torvalds/linux/blob/292ac9b693fa0ccb541abb54c60a8507507ce364/Documentation/power/pci.rst#L85) distinguishes D3hot from power-removed D3cold and describes configuration access in D1–D3hot. These are different from internal GT gating while PCI remains D0. Keep the safe skip; remove the unconditional returned-value claim.

## 3–4. BAR validation and mapping

**Concrete item-3 failure:** BAR0 contains a nonzero, 16-MiB-aligned memory base `0x80000000`, decode is on, PMCSR is D0, and the actual resource extent is unknown. Both a 1-MiB BAR and a 16-MiB BAR can have that programmed base; alignment alone cannot distinguish them. The planned media read reaches `base+0x380d8c`, beyond the smaller resource. NOTE lines 38–43 allow `size=unknown` and supply no rule refusing that read. A printed F9 line after the fact is not a range guard.

State the pre-read checks and failure line: supported vendor/PTL identity, memory BAR/type encoding, nonzero/non-all-ones base, address-width and checked-add/page-end arithmetic, and an authoritative non-destructive extent/platform-layout basis covering every requested page. Refuse MMIO with a named reason if any required check is unknown or invalid. BAR2 is observation only; never map its aperture, stolen memory, or the framebuffer for G1. Keep the existing decode-off skip and no sizing/reprogramming rule.

On main, `kernel/src/drivers/pci.rs:678–686` (`map_bar_region`) does not validate the extent. Its “validated” counterpart at lines 700–706 calls `bar_size`, which **writes** the BAR and COMMAND (`:595–665`). Neither helper meets G1's complete contract as-is. Read their implementations before choosing a mapping path.

**Concrete item-4 failure:** an implementation following the NOTE can map an uncached page as writable and still satisfy its literal mapping wording. In fact the BE211-style helper leads to `kernel/src/mm/mod.rs:524–532`, which sets `PageTableFlags::WRITABLE`; it also changes an existing leaf's flags at `:566–580`. Thus “uncacheable” does not imply “read-only.”

For the NOTE's current offsets, the only page-relative spans needed are:

| BAR0-relative page | Accesses |
|---|---|
| `[0x000000,0x001000)` | primary GMD_ID at `0xd8c`; corrected PTL ACK at `0xdfc` also fits here |
| `[0x380000,0x381000)` | media GMD_ID at `0x380d8c` |
| `[0x130000,0x131000)` | legacy ACK at `0x130044` — remove when correcting that access |
| `[0x108000,0x109000)` | GGC; DSMBASE low and high |

Specify a supervisor, read-only, NX, UC mapping for only those verified pages, volatile aligned 32-bit loads, and cleanup on every exit. State how an existing mapping is handled without changing its cache type/permissions or unmapping someone else's mapping. The exact requested endpoint for the media load is `0x380d90`; page mapping requires the verified resource to cover through `0x381000`. A generic writable HHDM helper plus a const pointer is insufficient for the requested page-permission guarantee.

## 5. Fault containment

PASS for the three properties requested, at design level. This is a once-at-boot observational path; no governance operation, GPU IRQ enable or DMA submission is designed. “No DMA” here means **no additional DMA caused by G1**: firmware may already have COMMAND.BME=1 and display scanout is active. Preserve it, print it, and do not treat an initial BME=1 as probe misconduct.

The boot location modeled on BE211 is outside any surrounding governance guard (`kernel/src/main.rs:852–859`); its config-PM walker can be bounded (`kernel/src/drivers/pci.rs:1056–1076` caps traversal at 48). This does not certify future code: mapping/logging helpers and the exact call placement still need code review. “A finite sequence of reads” is not a hardware completion-time guarantee; a wedged MMIO transaction can still prevent progress. Keep any mapping, evidence-buffer or print lock out of the actual device-load interval. This qualification matters to F10 and does not require enabling an IRQ, resetting, or waking this device.

## 6. F1–F11 evidence

PASS below means a conclusive observation of the stated symptom, not a unique root-cause diagnosis from a sentinel value. The runbook's live framebuffer mirror can show normal kernel prints before the final summary (`docs/runbook-baremetal-zenbook-s14.md:65–79`; `kernel/src/drivers/console/serial.rs:177–205`). Saved lines reprinted later cannot rescue a hang before that reprint.

| Row / NOTE line | Verdict | Discriminator or concrete failing case |
|---|---|---|
| F1 / 85 | **PASS** | `absent slot=00:02.0` plus any other display functions establishes the expected slot/class was not found. It does not distinguish physical absence from inaccessible config. |
| F2 / 86 | **PASS** | Raw vendor/device identity shows a different SKU. Restrict continued MMIO to the supported PTL set; a different arbitrary display device is not covered by that statement. |
| F3 / 87 | **PASS** | `decode=off` plus skipped MMIO is explicit. Make the skip explicit in the record rather than infer it solely from missing lines. |
| F4 / 88 | **PASS for readable D3hot** | `pmcsr_state=D3` and `reason=d3` establish the skip. D3cold/unreadable config cannot be assigned this row from PMCSR; that gap and the all-ones claim fail item 2. |
| F5 / 89 | **PASS for observation** | Named absolute offset, raw `ffffffff`, `allones=1`. This conclusively records the sample, not whether power, decode, a bad address or nonresponse caused it. |
| F6 / 90 | **PASS** | Raw GMD_ID and decoded arch/release/revision expose departure from the planned 30.xx. Apply decoding only to values admitted as valid; an unavailable sentinel is not a new IP descriptor. |
| F7 / 91 | **PASS for observation** | Media zero/all-ones is visible. Preserve the stated ambiguity; do not report fused-off or power-gated as established fact (item 2). |
| F8 / 92 | **PASS** | Raw GGC exposes GGMS bits 7:6 differing from 3; print decoded GGMS alongside it. This is a layout finding, subject to first validating the MMIO sample. |
| F9 / 93 | **FAIL** | A 32-bit type is observable, but `size=unknown` cannot show whether BAR0 is under 16 MiB. Concrete case: the aligned base and two possible sizes in item 3 yield the same config observations. Print `extent=unknown, mmio=skipped`; never claim an exact size from base alignment. |
| F10 / 94 | **FAIL as a whole-probe discriminator** | `begin` before each MMIO read is good for a stall in that load. A stall/fault in the PM capability traversal or page mapping before the first MMIO `begin` has no named probe step under the stated rule. Emit visible `begin/end` around config discovery, capability walk, validation, map, each actual dword read and unmap, plus a terminal complete/skip/fail record. Bound the walk. A last step localizes a stall; it does not alone prove the GPU caused it. |
| F11 / 95 | **FAIL as written** | A single static photo of G1's lines and the touchpad prompt is consistent with freezing immediately after drawing that prompt. It does not show continued updates. Specify an observable post-probe change (e.g. an input-driven counter/change with before/after photos or a short video), and completion ordering. A black/frozen panel is a failed/inconclusive run requiring the last visible evidence and a normal-image control, never a successful probe. |

## 7. Kill-switch and QEMU

**Kill-switch: PASS as a design and future acceptance test, not a result already obtained.** Default-off exclusion plus the baseline-vs-candidate product ELF byte comparison at NOTE lines 57–61 is sound. Gate module inclusion, call site, retained evidence/summary and any new helper behavior. Use the same toolchain, inputs/features, paths and fixed build-ID/panic-location policy on both sides; do not remove differing executable bytes as “normalization.” There is no implementation here with which to run that comparison.

**QEMU: FAIL. Concrete escaped control:** read COMMAND=`c`, write COMMAND=`c` once, compare final COMMAND to `c`. This violates “never writes COMMAND” yet cannot produce `command_changed`. A transient forbidden write followed by restore likewise escapes a before/after oracle; setting BME transiently is not disproved by its final value. A routine's own offset log also cannot detect an unrecorded extra load or a store outside that routine.

Define two different proofs: (a) zero attempted config/MMIO writes, independently observed at the access boundary, including same-value/restored writes; (b) preserved raw PCI state. Specify a control that changes a supported writable COMMAND bit on a disposable QEMU fixture, with restoration delayed until after the checker, and require the exact `command_changed` failure. Also require a same-value or restored-write control to fail the zero-write checker. Controls and identity/BDF overrides must be test-only; none runs on the console-owning PTL device.

The proposed fixture is not BAR0 register MMIO: QEMU `VGA` registers BAR0 as VRAM at `hw/display/vga-pci.c:253` and its register MMIO at BAR2, lines 255–270. `bochs-display` creates RAM at `hw/display/bochs-display.c:282–283`, exposes it in BAR0 at line 295 and register MMIO in BAR2 at line 296. I read these at QEMU **`1774f2209b91274da1b83294a08ae1ab08995cd6`**: [VGA](https://github.com/qemu/qemu/blob/1774f2209b91274da1b83294a08ae1ab08995cd6/hw/display/vga-pci.c#L253), [bochs-display](https://github.com/qemu/qemu/blob/1774f2209b91274da1b83294a08ae1ab08995cd6/hw/display/bochs-display.c#L282).

VRAM can exercise address arithmetic and PCI-state comparison, but cannot independently enforce a register-read allowlist. Choose an instrumented fixture/access backend which covers all six dword offsets and reports extra reads/writes; alternatively explicitly limit the VRAM scenario's claim and supply the independent discipline test. Define the test-only BDF override too: changing just the device ID does not place the stand-in at the real probe's fixed `00:02.0`. Preserve real validation in the path under test, or test any intentionally bypassed guards separately. Require decode-off, unavailable-PM and bad/unknown-BAR cases to produce a terminal skip and **zero** MMIO accesses. QEMU cannot validate PTL power or register semantics.

## 8. Provenance and scope

PASS for the requested provenance/no-GPL-copy check. The reviewed commit adds only the 122-line NOTE. Both named headers carry MIT SPDX identifiers at line 1; constants/field facts are cited to a fixed commit. No GPL implementation is reproduced in the NOTE or this RETURN. Keep that per-file discipline during implementation. Add the missing precise citations for `MEDIA_GT_GSI_OFFSET` (`xe_gt_regs.h:11–17`), the corrected ACK (`:50` and `xe_force_wake.c:52–55`) and DSMBASE's upper-dword access convention. These precision fixes do not erase the separate hardware-selection/power failures.

Before a new design read, close the wrong-ACK selection, per-register read/power guarantees or explicit omissions, BAR preflight/refusal, read-only mapping ownership, F9–F11 evidence gaps, and independent QEMU write/offset controls. The existing no-COMMAND-write, no-sizing, no-forcewake, no-power-transition, no-new-DMA constraints should remain intact.

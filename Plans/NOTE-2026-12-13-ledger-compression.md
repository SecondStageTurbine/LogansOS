<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: the I-14…I-18 ledger compression, before and after

**Status:** a docs-only Rule-4 consolidation rung, PM-approved (2026-12-13) as the prerequisite for any I-19. **Seat:** R.
**File changed:** `docs/complexity-governance.md`: §1 rows I-14…I-18, and one audit-log entry.

**The rules this followed (the PM's):**
- compression only: no invariant relaxed, strengthened, merged with a change of scope, or dropped;
- every guard and discriminator pointer kept;
- the identifiers I-14…I-18 unchanged, so every citation in code, tests and docs still resolves.

**What moved:** dates, approvals and provenance went from the invariant column to "Stated where", and repeated phrasing was removed.

**What did not:** every guard column is kept. I-17's and I-18's guard columns are unchanged, and I-14's lost only the relaxation clause that moved into the statement.

**How much it saved:**
- I-14: 852 → 759 characters;
- I-15: 372 → 371 characters;
- I-16: 384 → 376 characters;
- I-17: 891 → 866 characters;
- I-18: 1117 → 1027 characters.
- Total: 3616 → 3399 (−6%).

**Why it is modest:** most of these rows' length is guard and discriminator detail, which this rung must keep.
A shorter ledger would mean moving those lists into the ADRs, and that is outside "compression only". The table is still 18 rows, one per line.

## I-14

**Before:**

| I-14 | **Subsystem fault containment** (PL, 2026-06-10). A connectivity-driver fault (interrupt storm, firmware crash, errant DMA) **cannot mutate or stall I-1…I-13**: governance stays live if a driver dies. Device DMA isolation (c2) holds on a machine with an IOMMU we drive; a machine with **no IOMMU at all**, or one we **don't drive**, gets the arena check (c1) only, with a notice (PL, 2026-12-04 and 2026-12-05). | ANSPEC §9.12, ADR-039 (a, b); ADR-045 (c1); ADR-050 (c2) | No-AI-lock-in-IRQ assertion; the interrupt-storm governance scenario; the fenced DMA arena + `FencedDmaAddr` gate; VT-d fence domains + `vtd_fence`; the machine-wide isolation state (`drivers/dma_isolation_logic.rs`) + the `dma_isolation_*` and `audio_hda_*` cells. Proven (ADR-039/045/050); (c2) relaxed for an absent or undriven IOMMU only (see the 2026-12-04 note). |

**After:**

| I-14 | **Subsystem fault containment.** A connectivity-driver fault (interrupt storm, firmware crash, errant DMA) **cannot mutate or stall I-1…I-13**. Device DMA isolation: (c2) on a machine with an IOMMU we drive; (c1), the arena check alone, with a notice, on a machine with no IOMMU or one we don't drive. | PL 2026-06-10; (c1)-only relaxation PL 2026-12-04 and 2026-12-05 (the 2026-12-04 note below); ANSPEC §9.12, ADR-039 (a, b); ADR-045 (c1); ADR-050 (c2) | No-AI-lock-in-IRQ assertion; the interrupt-storm governance scenario; the fenced DMA arena + `FencedDmaAddr` gate; VT-d fence domains + `vtd_fence`; the machine-wide isolation state (`drivers/dma_isolation_logic.rs`) + the `dma_isolation_*` and `audio_hda_*` cells. Proven (ADR-039/045/050). |

**Meaning check:**

- The vectors (interrupt storm, firmware crash, errant DMA) and "cannot mutate or stall I-1…I-13": kept verbatim.
- Dropped: "governance stays live if a driver dies", a restatement of "cannot stall".
- (c2) with a driven IOMMU, and (c1) with a notice with no IOMMU or an undriven one: kept. They moved from the guard column's "(c2) relaxed … only" into the statement, with the 2026-12-04 note pointer kept in Stated where.
- Every guard named: kept. "Proven (ADR-039/045/050)": kept.
- PL 2026-06-10 and the 2026-12-04/-05 dates: moved to Stated where.

## I-15

**Before:**

| I-15 | **File handles are first-class capabilities** (2026-06-19). Derived, granted or inherited file handles carry a **subset of the parent's** `FileRights`; `DERIVE`/`GRANT` gate them as for every handle kind. | ADR-061; `sched/file_cap_logic.rs` | The `FileRights`↔`CapRights` mapping oracle; the exhaustive child⊆parent sweep; `file_cap_derive_grant` at NEO_SMP=4. |

**After:**

| I-15 | **File handles are first-class capabilities.** Derived, granted or inherited file handles carry a **subset of the parent's** `FileRights`; `DERIVE`/`GRANT` gate them as for every handle kind. | 2026-06-19; ADR-061; `sched/file_cap_logic.rs` | The `FileRights`↔`CapRights` mapping oracle; the exhaustive child⊆parent sweep; `file_cap_derive_grant` at NEO_SMP=4. |

**Meaning check:**

- Unchanged, except that its date (2026-06-19) moved to Stated where.

## I-16

**Before:**

| I-16 | **Cross-CPU actions gate on explicit readiness, never visibility** (2026-07-18, OT-59 #2). A TLB shootdown or IPI targets a CPU only once it has signalled ready, never because it is merely published. | OT-59; CP-8/CP-17; `mm/tlb_shootdown.rs` | `shootdown()` intersects with `shootdown_ready_cpus_mask()`; `swapgs_irq_ring3` and the two-CPU `from_ring3` probe at NEO_SMP=4. |

**After:**

| I-16 | **Cross-CPU actions gate on explicit readiness, never visibility.** A TLB shootdown or IPI targets a CPU only once it has signalled ready, never because it is merely published. | 2026-07-18, OT-59 #2; CP-8/CP-17; `mm/tlb_shootdown.rs` | `shootdown()` intersects with `shootdown_ready_cpus_mask()`; `swapgs_irq_ring3` and the two-CPU `from_ring3` probe at NEO_SMP=4. |

**Meaning check:**

- Unchanged, except that its date and OT-59 #2 moved to Stated where.

## I-17

**Before:**

| I-17 | **No disk that isn't ours is written** (the write guard, private-repo PR #85/#88; the Zenbook rule). Every block write goes through `GuardedDevice`, and lands only inside an extent a sealed, valid marker claims on space no partition table allocates; a table we cannot believe allocates the whole disk. OT-87 R3 relaxes it by one rule, re-proven: a LogansOS-typed GPT partition, not marked INCOMPLETE, whose first block is a sealed NEOFSv1 superblock that fits it arms exactly that partition. | CLAUDE.md (the Zenbook rule); `drivers/block/write_guard_logic.rs`, `gpt_logic.rs` | `tools/block-guard-logic-tests` (`windows_gpt_disk_never_arms`, the Janus F1 / R1 tables, the R3 partition-rule and §4.4-oracle KATs, the differential KAT against the pre-R3 guard); `block_write_guard` and its guard-off control; xtask's refusal of a guard-off bare-metal image; `vm_one_disk_two_boot`. |

**After:**

| I-17 | **No disk that isn't ours is written.** Every block write goes through `GuardedDevice` and lands only inside an extent a sealed, valid marker claims on space no partition table allocates; a table we cannot believe allocates the whole disk. One exception (OT-87 R3, re-proven): a LogansOS-typed GPT partition, not marked INCOMPLETE, whose first block is a sealed NEOFSv1 superblock that fits it, arms exactly that partition. | the write guard (private-repo PR #85/#88); CLAUDE.md (the Zenbook rule); `drivers/block/write_guard_logic.rs`, `gpt_logic.rs` | `tools/block-guard-logic-tests` (`windows_gpt_disk_never_arms`, the Janus F1 / R1 tables, the R3 partition-rule and §4.4-oracle KATs, the differential KAT against the pre-R3 guard); `block_write_guard` and its guard-off control; xtask's refusal of a guard-off bare-metal image; `vm_one_disk_two_boot`. |

**Meaning check:**

- Every clause kept:
- through `GuardedDevice`;
- only inside an extent a sealed, valid marker claims on unallocated space;
- an unbelievable table allocates the whole disk;
- the R3 rule with all four conditions: LogansOS-typed GPT, not INCOMPLETE, a sealed NEOFSv1 first block, fits; arms exactly that partition.
- "relaxes it by one rule, re-proven" became "One exception (OT-87 R3, re-proven)". PR #85/#88 moved to Stated where. Guard column unchanged.

## I-18

**Before:**

| I-18 | **A process's frames never exceed any limit on its account chain** (OT-61 C2.2, A2, behind `mem-quota`). Every buddy frame a charged `Pmap` owns (PML4, tables, leaves) and every Atrium buffer a process creates is charged to its memory account before it is allocated, and released when freed; a charge over any limit up the chain is a local `ENOMEM`. A budgeted process allocates no tensor storage. **Extended by OT-61 C2.2b (behind `obj-quota`):** the same chain also bounds its kernel-heap objects (handles, spawns, threads, in bytes of declared weight, `ENOMEM`/`EAGAIN` locally). | ADR-078 (A2); `docs/DESIGN-2026-10-27-ot61-c2.2-mem-quota.md`, `docs/DESIGN-2026-10-29-ot61-c2.2b-object-budget.md`; `mm/mem_account_logic.rs` | `tools/mem-account-logic-tests` (one KAT per charging path, the cross-thread hammer, the `SYS_MEM_INFO` byte oracle); `mem_quota` at NEO_SMP=4 (local trip, neighbour unaffected, exit 137 only in the child, nested limit, tensor `EPERM`, root account back to 0 with no underflow); CP-89, CP-90; `obj_quota` (the object counter's channel and spawn trips, root back to its count). |

**After:**

| I-18 | **A process never exceeds any limit on its account chain.** Frames (`mem-quota`): every buddy frame a charged `Pmap` owns (PML4, tables, leaves) and every Atrium buffer it creates is charged before allocation and released when freed; over a limit is a local `ENOMEM`; a budgeted process allocates no tensor storage. Kernel-heap objects (`obj-quota`): handles, spawns and threads, in bytes of declared weight, on the same chain; over a limit is a local `ENOMEM`/`EAGAIN`. | OT-61 C2.2 (A2) and C2.2b; ADR-078; `docs/DESIGN-2026-10-27-ot61-c2.2-mem-quota.md`, `docs/DESIGN-2026-10-29-ot61-c2.2b-object-budget.md`; `mm/mem_account_logic.rs` | `tools/mem-account-logic-tests` (one KAT per charging path, the cross-thread hammer, the `SYS_MEM_INFO` byte oracle); `mem_quota` at NEO_SMP=4 (local trip, neighbour unaffected, exit 137 only in the child, nested limit, tensor `EPERM`, root account back to 0 with no underflow); CP-89, CP-90; `obj_quota` (the object counter's channel and spawn trips, root back to its count). |

**Meaning check:**

- Frames: every charging subject kept (PML4, tables, leaves, Atrium buffers), plus "charged before allocation, released when freed", the local `ENOMEM`, and "no tensor storage" for a budgeted process.
- Objects: handles, spawns, threads, bytes of declared weight, the same chain, local `ENOMEM`/`EAGAIN`.
- The heading now names the whole account chain (frames and objects) rather than frames only. That is the row's existing extended meaning ("Extended by OT-61 C2.2b … the same chain also bounds"), not a change of scope. **Reviewer: confirm.**
- Provenance (C2.2, C2.2b) moved to Stated where. Guard column unchanged.

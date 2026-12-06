<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 608: OT-128 M1 design read (Jarvis)

**Verdict: FAIL as a build specification.** The model-region direction is reasonable, but the note does not yet
establish safe admission, ownership, teardown or a discriminating mapping gate. This is a design review, not a
claim that an unimplemented region has reproduced a kernel failure.

Reviewed `docs/NOTE-2026-12-06-ot128-m1-large-models.md` at
`5ad07ec93727d2dce60dfb07bbfd7e88b2fe5a33` (called **NOTE** below). The fetched topic branch was already at
`449a331d0acff77fe1015dc446e6ca1e24207959`; its NOTE is byte-identical to the requested commit. Its later pure-rule
implementation is outside this review. Source citations below refer to the requested `5ad07ec93` tree.

Read the requested dispatch from `origin/main` and relay 608 in `Plans/RELAY-QUEUE.md` at
`55ceb774208b7d54b74ced5e7c28d4101b454bba`. The queue supplies this relay's scope, branch and RETURN filename;
the dispatch supplies pass/fail, concrete failure inputs and the docs-only/no-close-gate/no-disk-reclaim rules.

| Point | Result | NOTE section |
|---|---|---|
| 1. Region cannot starve reserve or deadlock reclaim | **FAIL** | The plan: M1a/M1b/M1e |
| 2. Admission is race-free against allocation | **FAIL** | The plan: M1b; Tests and gate: Host |
| 3. OpenFile size cannot be lied to | **FAIL** | The plan: M1b |
| 4. Feature off equals today | **FAIL as written** | M1c; Tests and gate: Kill-switch; Order |
| 5. CP-4/5/8/62/91/111 identify the right classes | **PASS for class selection**, with scopes below | Tests and gate: Review |
| 6. Multi-block QEMU scenario detects wrong mappings | **FAIL as specified** | Tests and gate: QEMU |

## 1. FAIL — reserve, reclaim and region lifetime need a contract

NOTE M1a/M1b (`docs/NOTE-2026-12-06-ot128-m1-large-models.md:28`, `:36`) budgets the file length, but allocation
consumes whole buddy blocks. An order-16 block really costs 65,536 frames, not its used payload
(`kernel/src/mm/frame.rs:539`). Mapping also needs page-table frames; loader bookkeeping and forward scratch need
headroom. The note has not defined which of these costs its reserve covers, nor how fragmentation is refused and
partial allocations are rolled back. Sufficient free pages do not imply sufficient order-16 blocks.

**Concrete reserve input:** file length `256 MiB + 4096`, free frames `131073`, reserve `65536` frames. File pages
are `65537`, exactly `free - reserve`, so a payload-only budget admits it. Two order-16 blocks cost `131072`
frames, leaving **one** frame, before page-table overhead. The reserve has been consumed even without a race.

The reference to an “I-2 reclaim floor” at NOTE `:38` is inaccurate: I-2 is disabled-policy equivalence
(`docs/complexity-governance.md:73`), not a numerical host-memory reserve. Specify the reserve's units, source,
checked context/KV sizing and worst-case CPU fallback/reclaim requirement. Accelerator eviction allocates host
storage before freeing the old device storage (`kernel/src/ai/evict.rs:225`, `kernel/src/ai/tensor.rs:372`), so
“reclaim will free memory” cannot justify first consuming the memory needed to perform that migration. Separate
already-committed heap capacity from additional buddy demand; spare buddy pages do not enlarge today's fixed heap.

**Concrete lock schedule permitted by the missing contract:** A holds `FRAME_ALLOC` to make admission atomic, then
calls a mapping helper that allocates a page-table frame through `with_frame_alloc`, or calls reclaim that allocates
host tensor storage through it. A re-enters the same mutex: debug panic or release deadlock
(`kernel/src/mm/mod.rs:451`, `kernel/src/ai/tensor.rs:450`). Another forbidden schedule is A waiting for a shootdown
under that IF-off lock while target B spins IF-off for it. “Unload unmaps and frees” (NOTE `:33`) does not establish
an ordering that excludes these schedules.

Required design: short allocator transactions, preallocated bookkeeping, no I/O/reclaim/map helper that re-enters
the allocator inside them, and no shootdown wait or final blocking drop under allocator/global mapping/governance
locks. On unload or rollback: detach ownership, clear mappings under mapping serialization, release that lock,
complete the required invalidation, then return the original blocks with their exact orders. Keep tables alive
until walkers cannot reach them. The existing user-unmap ordering is a useful local precedent
(`kernel/src/mm/pmap.rs:954`, `:972`, `:979`, `:984`), not a ready-made kernel-region API.

Two additional M1a decisions are necessary:

- **Actual weight ownership.** NOTE `:34` says tensor views borrow the region “as they borrow from the Vec today.”
  Today `Model` stores arena keys, not the input Vec (`kernel/src/ai/model.rs:55`); a fresh weight is copied into
  its own buddy allocation (`:147`, `:154`, `:476`; `kernel/src/ai/tensor.rs:196`, `:446`). Merely replacing the
  staging buffer retains that second full allocation. If tensors become region-backed, each independently retained
  tensor must pin its backing region, including dedup across models and in-flight minted Arcs. **Concrete lifetime
  input:** mint a weight with `mint_weight_named` (`model.rs:345`), drop the last Model, then read the surviving
  tensor. A Model-only region owner would have unmapped its bytes. Define region-backed storage, dedup/accounting
  and migration behavior before claiming one physical weight copy or unload-on-last-use.
- **Visibility in every address space.** A 64 GiB VA reservation needs an address/layout and publication plan.
  `Pmap::new` copies the upper PML4 entries by value, sharing only their descendants, and asserts those entries
  remain fixed (`kernel/src/mm/pmap.rs:397`, `:413`, `:434`). **Concrete mapping input:** create process P, then
  first-load the region in a previously absent kernel PML4 slot. Installing that entry only in the kernel PML4
  leaves P unable to access it; constructing another Pmap also trips the debug snapshot check. Establish shared
  top-level coverage before the first Pmap, or explicitly implement safe propagation. Preserve shared ancestors
  across unload. Specify collision checks, supervisor/NX permissions, final weight immutability and VA reuse.

## 2. FAIL — a pure fits function does not reserve frames

NOTE M1b and Host (`docs/NOTE-2026-12-06-ot128-m1-large-models.md:37`, `:54`) name only
`fits(file_len, free_frames, reserve)`. They give no linearization point joining the snapshot to allocation.
`FRAMES_IN_USE` is an atomic observation, not an allocation reservation (`kernel/src/mm/frame.rs:69`); even a
free-list census under the lock is stale once the lock is released. A loader-only mutex would not serialize
ordinary tensor/page-table allocations.

**Concrete interleaving:** `free=131072`, `reserve=65536`, two loads each requiring `65536` frames (ignore mapping
overhead to isolate the race). A and B both snapshot `131072`, both pass, then each removes one block. Zero frames
remain. Equally, a non-model allocator can consume frames between one loader's check and its block acquisition.

Define checked physical cost as the sum of the actual block capacities and additional mapping resources. Under
the same allocator synchronization used by competing allocations, check available capacity and claim that entire
cost, with all-or-nothing rollback on fragmentation. An alternative reservation token must be honored by **every**
allocator path consuming that pool; an advisory loader counter is insufficient. Release the allocator before
reading/mapping, using owned blocks and reserved mapping frames, and return ownership on every error. Explicitly
decide which allocations may spend the protected governance reserve.

Add a forced-window concurrency discriminator: pause both loaders after observing capacity, race a normal
allocation too, and prove that admitted claims never exceed the spendable pool. A rejected attempt must leave no
published model, mappings, frames or reservation charge. Pure arithmetic KATs cannot establish this property.

## 3. FAIL — inode length is a better input, but needs version and read validation

NOTE M1b (`docs/NOTE-2026-12-06-ot128-m1-large-models.md:40`) correctly rejects a header/file-length mismatch.
There is already an inode-level `byte_len() -> Option<u64>` (`kernel/src/fs/mod.rs:235`), including NeoFS's stored
record length (`kernel/src/fs/neofs/inode.rs:2085`). Exposing it through OpenFile needs a fallible contract, not
blind delegation or path-based `stat_at`: rights/type checking, stale detection and an authoritative length for
the **opened inode version**. Unsupported length is not zero and must not silently select a header-sized allocation.

**Concrete stale-size input:** open a NeoFS inode at generation g, then replace/truncate it through another open
at g+1. The first inode's `record.file_size` still describes g. A naive OpenFile wrapper returning `byte_len()`
reports that obsolete size as success. Existing `validate_snapshot` rejects the stale handle instead
(`kernel/src/fs/mod.rs:429`); the new operation must preserve that behavior and check for mutation during sampling.

**Concrete load race:** size and header initially both say L; all L bytes are read; another writer appends a byte
after the last read's generation check, before load validation/publication. `validate_neom(&buffer[..L])` only
checks header size against **the buffer** (`kernel/src/ai/model_logic.rs:1089`). It cannot discover that the file
version changed or now contains L+1 bytes. Define whether loading pins an immutable version or uses a load-wide
generation snapshot and final recheck at its commit point. Per-read snapshots alone do not specify a whole-load
snapshot, especially on a shared writable OpenFile whose writer refreshes its captured generation
(`kernel/src/fs/mod.rs:585`, `:589`). Existing pinned-NeoFS check/recheck (`syscall.rs:3735`, `:3755`) must survive.

For a stable source, fill exactly the admitted length with bounded, checked reads; reject early EOF, oversize read
counts, header mismatch and an unexpected byte at EOF where the backend cannot guarantee exact logical length.
An EOF probe alone does not solve concurrent mutation. Untrusted disk metadata must never authorize unchecked
arithmetic or bypass the independent physical budget. Test smaller/larger forged headers, short reads, stale and
same-handle mutation, length overflow, unknown size and failure cleanup. Keep unknown-size streaming within a
separate fixed, enforced budget.

## 4. FAIL as written — the cap lift escapes the stated kill-switch

NOTE Kill-switch (`docs/NOTE-2026-12-06-ot128-m1-large-models.md:63`) explicitly promises the old heap load and
tiers with `model-region` off. However M1c and Order (`:43`, `:72`) describe a one-line change to the shared
`NEOM_MAX_FILE_SIZE`, without making it conditional. That constant currently gates the old header hint, parser and
streaming reader (`kernel/src/ai/model_logic.rs:38`, `:1056`, `:1089`; `kernel/src/arch/x86_64/syscall.rs:3635`).

**Concrete input:** a 96-byte v1 hint header: magic `NEOM`, version 1 at offset 4, header size 96 at offset 8,
reserved zero, `total_size=2147487744` (`2 GiB + 4096`) at offset 88. Today's `neom_total_size_hint` rejects it.
The specified unconditional 64 GiB cap makes that function accept it even with the region feature off. The old
reader can then try a correspondingly huge heap Vec. Identical 0.5B logits would not detect this changed refusal.

Gate the effective cap, region storage/admission, loader selection and heap-tier shrink together. Preserve the
old effective cap and fallback ceiling when off, and explicitly retain all existing source/tier combinations,
including boot-module and larger-model tiers. If a broad format cap is intentionally always on, retain an old
loader-specific cap and narrow the claimed parser equivalence. Verify boundary refusal and heap-policy equality
as well as logits; a small-model parity run alone proves neither resource use nor the disabled path's error behavior.

## 5. PASS — the named classes are relevant, with conditional exposure

NOTE Review (`docs/NOTE-2026-12-06-ot128-m1-large-models.md:65`) picks the right mechanisms to consult. These
are class identifications, not completed guard proofs:

| Class and bank section | Application to M1 |
|---|---|
| CP-4 (`docs/concurrency-pitfalls.md:274`) | Shootdown targeting. A shared kernel window is not private to the process loading it: cover every CPU that can cache it, including accesses under other process CR3s. Avoid assuming a user-mm mask describes kernel mappings. |
| CP-5 (`:295`) | Applies **if page-table pages are freed**: no walker may reach freed/reused tables. Leaf unmap alone does not imply freeing tables; keeping shared ancestors permanently is an option. Flush/defer before reuse, not after. |
| CP-8 (`:371`) | Reuse explicit shootdown readiness; CPU publication/registration is not readiness. Preserve a safe protocol for later CPUs entering the shared mappings. |
| CP-62 (`:2981`) | Applies at the boot-module source/reclaim boundary, not to ordinary blocks already owned by buddy. Preserve the lease, tombstone, exclusion and separate-zone admission rules if that path stays unchanged; never double-free boot-owned pages as region-owned blocks. |
| CP-91 (`:4152`) | A region's final owner can introduce a shootdown through a model/tensor drop under a global IF-off lock. Audit every last-reference path, including error rollback. |
| CP-111 (`:4820`) | General final-drop rule: detach and defer any cleanup that waits, locks or performs I/O. Applies to ModelRegion and any region-backed tensor owner, not just one explicit unload function. |

Also consult **CP-1/2/3** (`:173`, `:202`, `:254`) for lock order and cross-CPU waits, **CP-60** (`:2913`) for
panic/diagnostic placement outside `FRAME_ALLOC`, and **CP-64/74** (`:3055`, `:3515`) for long mapping/load work
with interrupts masked or on a syscall stack. They address the point-1 schedules that the six named rows alone
do not rule out. Fill the planned rows with actual guards and failing controls before implementation approval.

## 6. FAIL — endpoint/boundary sampling is necessary, not sufficient

NOTE QEMU (`docs/NOTE-2026-12-06-ot128-m1-large-models.md:57`) exercises a useful multi-block case, but specifies
neither distinct independent expected bytes nor physical-layout constraints, mapping inspection or a broken-mapper
control. “Frames came back” also does not demonstrate that stale translations were invalidated before reuse.

**Concrete escaping wrong mapping:** load a file of `256 MiB + 4096`, and swap two interior 4 KiB PTEs (pages 7 and
8), leaving the first/last pages and the two pages adjoining 256 MiB correct. File endpoints and the block-boundary
samples all pass; the interior bytes are wrong. Frame accounting also balances. A writer/reader using the same
permuted mapping can conceal even more errors; a mostly zero fixture makes aliasing harder to see.

Strengthen the scenario to force **physically nonadjacent** buddy blocks (otherwise an accidental
`first_phys + offset` mapper can pass), use distinct offset/page/block-dependent fixture bytes with expectations
computed independently of the loader, and verify the complete payload plus VA-to-expected-PA translation across
the allocated extent. Cover a partial final block and multiple boundaries. Inject a repeated-block, interior-page
swap or wrong-base mapper and require the scenario to fail.

Run under SMP with process Pmaps created **before** the first map; check access under those CR3s and on another
CPU. Populate remote translations, unload, reuse the VA for different physical blocks and independently inspect
the old blocks after reallocating/poisoning them. Assert that mappings disappear, no stale CPU access corrupts the
reused frames, the exact original blocks return and table/reservation counts reach their documented baseline.
Inject mapping and mid-read failures as well as budget refusal. The proposed host arithmetic tests complement this
gate; a symbolic >2 GiB header test and hardware acceptance remain separate evidence, not QEMU proof of a 7B load.

## Validation and delivery

RAG health at `127.0.0.1:8404` returned connection refused; discovery used direct repository reads as the dispatch
allows. Read the pinned NOTE, allocator/locking, shared Pmap, loader/parser, VFS generation, tensor/arena ownership,
eviction/migration, heap policy and the relevant pitfall-bank sections.

Ran small Python arithmetic/symbolic counterexamples: the rounded two-block charge leaves one frame; concurrent
snapshot admission leaves zero; swapping interior pages preserves all four endpoint/boundary samples while
changing an interior expected byte; the old/new cap predicates differ at `2147487744`. These check review examples,
not an M1 implementation. Confirmed the requested and fetched NOTE blobs are identical. No kernel build, QEMU,
close-gate or disk reclaim was run for this docs-only RETURN.

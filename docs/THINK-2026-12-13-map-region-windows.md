<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: MAP_REGION with interrupt windows — publication (2026-12-13, r2.1)

Seat L. Design only; docs. This is the separate design read that `THINK-2026-12-13-long-if0-syscalls.md` r3 §6 asks
for before `SYS_MAP_REGION` / `SYS_VM_MAP` gets interrupt windows. That note's primitive (`irq_window`, the held-lock
count) and its rules B1–B6 are assumed. Core memory: it changes how `pmap` publishes a user region. Line references
are to main `c19375d40` (relay 956's base). `pmap.rs` and the region syscalls are unchanged from `b51c04631`, which r1
cited.

**r2 (relay 956, Jarvis, FAIL).** What r1 got wrong, and where r2 answers it:
- r1 checked and published span by span. A conflict or allocation failure in a later span left an earlier span
  mapped after the call had failed, and freeing only the private part can't undo that. r2 has one locked **preflight**
  of every target entry, which publishes nothing and can refuse. Then comes a **publish** phase that can't fail: every
  table it might need is allocated before the lock is taken (§3, §4).
- r1 said nothing in the range is mapped before the commit, but an ELF segment inside the heap window breaks that.
  The loader fix (B-22) is now a **prerequisite**, not a side note. Preflight also checks the whole range, so a broken
  premise is refused and leaves existing mappings alone (§2).
- r1 said the commit's length doesn't depend on the region's size. That was false: it grows with the number of full
  2 MiB spans, and r1 left out the preflight reads, walks, per-frame ownership and lock waits. r2 states a bound from
  the syscall cap and makes no microsecond claim; the service leg measures it (§3).
- r1's test controls couldn't tell right from wrong on several legs. r2's legs use forced schedules, with one control
  for each leg and a matrix of the expected results (§6).
- r1's pitfall table claimed more than its tests show (§8), and its Linux row named the wrong file (§7).

**r2.1 (relay 974, Jarvis).** It closed the commit design, initial absence (once B-22 lands), the bound and the
ownership as design. Two test gaps remained, plus one wording fix; r2.1 answers them:
- **Allocation failures while the owner is being built.** New leg 10 fails each private table, scratch table and
  spare allocation by index, at the boundary geometries. Its control drops one cleanup obligation (§6).
- **Leg 5's accounting baseline.** The hook's fixture now has its own expected delta, and the call's allocations are
  tracked by identity (§6).
- **Initialize-before-publish.** A volatile write alone doesn't order ordinary initializing stores. The build must
  publish every entry through one helper whose ordering is stated (§3).

Smaller fixes: leg 3's "every page" means the payload pages (the guard stays absent); test parking keeps A Ready;
the caller audit names the thread-stack caller; and off's functional checks need their own schedule.

## 1. The schedule it must answer (relay 935 item 5)

r2 of the long-IF=0 note reserved the range under the pmap lock, then mapped it in batches of 64 pages with a window
between batches. Janus's schedule: A reserves 128 pages, maps the first 64, drops the lock and opens a window. B, a
thread in the same process, knows the base (the cursor is deterministic), so it can:
- **see the prefix:** pages 0–63 are present and zeroed, 64–127 absent;
- **unmap the prefix:** `SYS_VM_UNMAP(base, 64 pages)`. The syscall checks only that the pages are mapped
  (`pmap.rs:943–953`), not who was given them. A then maps 64–127 and returns a range with a hole;
- **reprotect the prefix:** `SYS_VM_PROTECT` likewise (`:1010–1021`);
- **force a double free:** on an out-of-memory failure after B's unmap, A's rollback must not free frames B already
  freed.

Today none of this can happen, because the whole loop runs under one pmap-lock hold (`:806–866`, `:874–927`).

## 2. Choice: the range stays absent until one commit that can't fail once it publishes

**Whole-range invisibility.** The call populates **private page tables** that no PML4 walk reaches, with windows
between batches. Then, under one pmap-lock hold with no window, it **preflights** every entry it will write and
**publishes** them. Until the publish, no page this call allocates is reachable. So, for a range that was absent:
- B's unmap and protect of any part of it fail as they do today for an unmapped range: `NotMapped`, which is `EINVAL`
  (`syscall.rs:8557`, `:8589`);
- B's read faults, and the software walk finds no leaf (`pmap.rs:1415`);
- after the publish, the range is complete.

**The premise: the reserved range is absent.** Three users take addresses from the cursor `next_mmap_va`, under the
pmap lock: `allocate_user_region` (`:820`), `_guarded` (`:884`) and the borrowed-buffer mapper (`:1211`, `:1235`). The
cursor only moves forward (`:821–828`), so an address it hands out was never handed out before. An unmap of an earlier
region leaves those addresses below the cursor, and they are never reissued. The one other way into the heap window is
the ELF loader: it checks the user-half boundary and W^X, not the window (`loader/elf.rs:172`, `:181`, `:245`). So:
- **B-22 is a prerequisite.** The loader refuses a `PT_LOAD` that overlaps `[USER_HEAP_BASE, USER_HEAP_LIMIT)`. With
  it, an address the cursor hands out was never mapped, so it also has no translation still being invalidated, and the
  no-shootdown argument (§3) holds without an outstanding-shootdown case. This design is admitted only after B-22.
- **Preflight checks the whole range anyway**, guard page included, as defence in depth. An occupied target, an
  occupied middle-span PD entry or an entry of an unexpected type makes the call **refuse** (`ENOMEM`, the cursor
  burned). It leaves every existing mapping as it was. It never erases one as rollback.
- The guarded variant's guard page (`:885–898`) is part of the reserved interval. Preflight checks it is absent; it is
  never published.

What the publish guarantees about visibility is no more than today's. Other CPUs' hardware walkers aren't excluded by
the lock or by IF=0, today (`:676–700`, `:843–851`) or here. A walker during the publish may see some of the range's
leaves and not others. That is safe here because every frame stays owned and the publish can't fail (§4). It is not a
claim that the range appears at once.

**Why not incremental publication** (FreeBSD's wiring path, §7): a reservation that unmap and protect respect, marked
"in transition" so they wait or refuse. That changes `unmap_user_range` and `protect_user`, which every mapping kind
shares. It adds a reservation table and its lifetime, and a waiter (blocking or `EBUSY`) on paths that are fail-closed
today. Invisibility changes none of them. Their existing refusal of an absent range already acts as the reservation.
The cost (§3) stays inside the two allocators.

## 3. How

**Size.** The windowed path takes at most **4096 pages**, the syscall's cap (`syscall.rs:8456`, `:8467`, `:8512`). The
public pmap functions have no cap of their own (`pmap.rs:806`, `:874`). The build lists every in-kernel caller and its
largest request (the thread-stack caller is `sched/process.rs:5373`). A caller above 4096 pages is a stop-and-ask,
not a silent size-dependent commit. Within the cap, the
span geometry has these maxima, enumerated by relay 956 for every page count 1–4096 and every starting index:
- 8 middle spans (whole 2 MiB, one PD entry each);
- 2 edge spans (head and tail, partial, sharing a PT with what lies before or after), with at most 1022 leaves
  between them;
- 9 private span PTs: 8 middle ones plus edge scratch PTs, never more than 9 together.

Across an upper-level boundary, at most **6 upper tables** can be missing: 2 PDPTs, 2 PDs and 2 real edge PTs.

**Population** (no pmap lock; a window every 64 pages):
1. compute the geometry from `base` and the page count. Allocate (quota-charged, zeroed) one private PT per middle
   span, one scratch PT per edge span, and the **spares**: one frame for each upper table the geometry *could* need,
   at most 6. The geometry can't say which tables exist (another thread may create one meanwhile), so it allocates for
   the worst case;
2. for each page: allocate the leaf frame (`alloc_user_frame`, quota-charged), zero it, and hand it to the
   **transaction owner** (§4) before its `UnmappedFrame` guard goes out of scope. Write its leaf into the span's private
   PT;
3. every 64 pages, `irq_window()`. B1–B6 hold there:
   - no lock is held (the frame allocator's lock is taken and released per frame);
   - nothing is published;
   - nothing is invalidated;
   - there is no user access;
   - there is no CPU-local state;
   - a kill is checked (§5).

**Commit** (pmap lock held, IF=0, no window). There are two phases.

*Preflight.* It reads, writes nothing, and may refuse:
1. walk to each span's position in the **live** hierarchy as it is now, not as the call saw it earlier. A sibling
   may have created a PDPT, a PD or an edge PT during a window (`map_user_locked`, `:666–693`). For each missing table,
   assign a spare;
2. check that every target is absent: each edge-span target leaf, each middle-span PD entry, the guard page, and the
   type of every entry on the way. A sibling's leaf in a shared edge PT, outside this call's range, is legitimate, and
   the call keeps it;
3. on any conflict: drop the lock and roll back (§4). Nothing was published.

*Publish.* It cannot fail; there is no allocation and no check that refuses:
1. initialize each assigned spare (zeroed when allocated) and its entries before the store that links it into its
   parent;
2. for each middle span, store its PD entry pointing at the private PT. One aligned 64-bit store publishes 512 pages;
3. for each edge span, copy the scratch PT's leaves into the live PT, one aligned 64-bit store per leaf. No bulk copy
   that could tear an entry;
4. move ownership in one step (§4);
5. drop the lock.

**Initialize-before-publish is enforced by one helper (relay 974).** A volatile write alone doesn't do it. Rust orders
volatile accesses against each other, not against the ordinary stores that zero a table, fill a leaf's frame or
initialize a spare.
- Every entry that makes something reachable is written through one `pmap` publication helper: a PD entry, an
  upper-table link, or an edge leaf.
- The helper stores the 64-bit entry as an atomic with **Release** ordering. That orders every earlier store to the
  table or frame it points at before the entry, for the compiler. On x86, ordinary stores already become visible in
  program order, and the Release store compiles to one aligned `mov`, so a walker can never see a torn entry.
- No other write, and no bulk copy, may store a live entry. The build's review checks that every live-entry store in
  the new path goes through the helper. That includes table zeroing, leaf and data initialization, and parent links;
  main's equivalents are at `pmap.rs:678`, `:687`, `:847`, `:851`.

**After the commit** (lock released, IF restored): free the scratch PTs and any unused spares, then release their
charges. None of them was ever reachable. The local flush that main does after a successful region syscall stays
(`syscall.rs:8476`, `:8525`).

**No shootdown is owed.** Every entry the publish writes was absent, and preflight checked it. With B-22, it was
never present (§2). A not-present-to-present change needs no remote invalidation: x86 caches no translation for an
absent entry. Upper-level entries other CPUs have cached still point at the same live tables, since the publish only
adds entries below them (Intel SDM vol. 3A §5.10, as relay 956 checked). This matches main's own new-region argument
(`pmap.rs:854–863`, `:917–924`).

**The commit's length.** It grows with the number of spans, which the 4096-page cap bounds:
- preflight: the walks, at most 4 levels for each of at most 10 span positions; reads of at most 1022 edge-target
  leaves, 8 middle PD entries and the guard page;
- publish: at most 6 table links, 8 PD stores and 1022 leaf stores, plus one ownership handoff;
- **the lock wait**, which spins at IF=0 (`irqsafe_mutex.rs:45–48`). It is bounded by the longest hold of the pmap
  lock by anyone else. Those holds are other rows' business (unmap and protect hold it for their whole range today),
  and the service leg counts any wait inside its gap.

None of this is claimed in microseconds. The service leg (§6) measures the commit's tail, the rollback's tail and the
lock wait against the fixed 5 ms bound.

**Cost in the common single-threaded case.**
- The same leaf frames and the same PT frames as today. The PTs that today's loop creates lazily are made here up
  front.
- Transient extras, charged to the process's quota and freed after the commit: at most 2 scratch PTs, plus the unused
  spares (at most 6). A process near its quota can therefore be refused a request that fits today. That is a real
  change of behaviour, and the build states it.
- No heap allocation. The owner's metadata is a fixed-size record within the cap: at most 9 span PTs and 6 spares. The
  private PTs record the leaf frames.
- At most 1022 extra leaf copies, plus preflight reads and the ownership handoff. Whether the caller's latency changes
  is unmeasured. The service leg records it, and r2 makes no claim about it.

## 4. Ownership, rollback, and frame identity

**One transaction owner.** A single owner, held on the syscall's stack across every window, owns:
- every private PT and scratch PT, and through them every leaf frame;
- every spare.

A leaf frame enters the owner as it is allocated: its `UnmappedFrame` guard is disarmed into the owner, so the
guard's drop doesn't free it (`pmap.rs:1497`, `:1503–1508`). Writing its address into a private PT alone doesn't
disarm the guard. The quota charge goes with the frame. Every early return (refusal, OOM, kill) passes through the
owner's rollback.

**The handoff at publish** happens once, for the whole set, not frame by frame. The leaf frames' charges are already
held, and the owner is told they now belong to the reachable tables, which `unmap_user_range` and the pmap's `Drop`
will free (`:972–989`, `:1544–1589`). There is no per-frame `mapped()` call in the commit. If the build keeps one,
those 4096 calls go in the commit's bound, and the service leg measures them.

**Rollback** (any failure before publish: a population OOM, a preflight refusal, a kill at a window). It runs
outside the lock, with interrupts on as the caller had them:
- free every leaf frame through the owner, then the private and scratch PTs, then the spares;
- release each charge *after* its free, in the order `unmap_user_range` uses (`:984–989`) and the ledger requires
  (`mem_account_logic.rs:303–324`);
- an `irq_window()` every 64 frees, so a large rollback doesn't become its own IF=0 stretch.

Nothing published is ever freed by this path, because a failure can only happen before publish. So a refusal or an
OOM leaves the quota ledger and the free-frame census exactly as they were before the call. The one exception is the
burned cursor, as today: it isn't wound back (`:828`), and the guard stays reserved. That costs address space only
and is bounded by `USER_HEAP_LIMIT`. The error is `ENOMEM`, as today (`syscall.rs:8479`, `:8529`).

**There is no failure after publish.** The publish phase has no allocation and no refusing check. There is no
cancellation and no rollback of published entries, so the unmap protocol's clear, shootdown, then free order
(`pmap.rs:954–989`) is never needed here.

**Frame identity.**
- **Across a window:** a frame is referenced only from the owner's private tables. Unmap, protect and the `Drop` walk
  follow only tables reachable from the PML4 (`:1073`, `:1544–1557`), so nothing else can free, remap or reprotect
  it. After the window, the call continues from its private tables. The only shared state it reads again is the live
  hierarchy at preflight, under the lock.
- **The pmap's lifetime:** the caller holds an `Arc<Pmap>` across the allocator call (`syscall.rs:6714–6717`,
  `:8470–8474`, `:8519–8523`), and every schedulable thread holds one (`sched/thread.rs:99`). A sibling's exit can't
  drop the pmap under A, and teardown's `release_all` (`pmap.rs:1588`) can't race A's private frees.
- **Allocator OOM** doesn't search live frames to reclaim (`frame.rs:468–475`, `:633–636`). A private frame is never
  taken back from under the owner.

## 5. Kill, the off mode, and review class

- **Kill at a window.** At each window during population (and during rollback), the call checks the process's
  force-kill flag. If it is set, the call rolls back (§4) and returns normally to `leave_syscall`. It never calls a
  raw exit while the owner holds frames. The thread ends at its syscall boundary. OT-93 keeps a thread that is Ready
  inside a syscall out of the raw kill (`scheduler.rs:1655–1665`, `:1716–1729`), so A's stack survives to run the
  rollback.
- **Kill during the commit.** A remote killer can set the flag while A is in the commit
  (`sched/process.rs:6345`): IF=0 stops local scheduling, not another CPU's store. The policy: the commit finishes.
  The range is then published and owned by the pmap, and the thread ends at its syscall boundary. Teardown frees the
  range with the rest of the address space. There is no cancellation after preflight.
- **Off** (`syscall-irq-windows` disabled): both complete existing bodies, verbatim (`pmap.rs:806–866`, `:874–927`):
  reservation before the loop, zero before map, the `?` exits, the debug-only replacement asserts, the guard placement,
  and today's failure behaviour. With quota on, a failed leaf's guard frees that leaf, but earlier leaves and created
  tables stay; without quota, likewise today's. The private-PT path exists only in the on build. Off doesn't equal the
  new rollback, and isn't claimed to.
- **Review class:** core memory (pmap publication and teardown), with the cross-family lens.

## 6. Tests

Every leg uses a forced schedule. Test hooks (test build only) hold A at a named window and release it on a signal.
"Holding" keeps A **Ready** inside its syscall: it waits by yielding at the window, never by a real park, which OT-93's
kill rules treat differently (`scheduler.rs:1660–1662`). Off has no windows, so off's functional checks use their own
schedule, without the window hook.
Each leg names the control that must fail it. The matrix at the end gives every build's expected result, so no single
control is claimed to catch every bug.

Builds:
- **on**, and **off**;
- **r2 control** (`map-region-batch-publish-control`): publishes each batch as it is made, r2's original design;
- **span-wise commit control** (`map-region-spanwise-commit-control`): checks and publishes span by span, r1's
  commit;
- **cached-tail control** (`map-region-cached-tail-control`): at commit, links its scratch PT as the tail PT using the
  absence it saw during population, instead of re-walking. A table a sibling installed meanwhile is replaced, and the
  sibling's leaf is lost;
- **no-rollback control** (`map-region-no-rollback-control`): on a kill at a window, returns without the rollback;
- **partial-owner control** (`map-region-partial-owner-leak-control`): on an allocation failure partway through
  building the owner, it forgets the last table or spare it adopted, one dropped cleanup obligation.

Legs:
1. **Prefix unmap.** A maps 16 MiB. The hook parks A at window 2, after two batches are populated. B, on another
   CPU, calls `SYS_VM_UNMAP(base, 64 pages)` and the leg records its result *before* A is released. B then parks
   until A has returned, and the leg checks all 4096 pages are present and zero before B may continue.
   - on: B's call fails `EINVAL`.
   - r2 control: B's call succeeds, and A's range has a hole. This result is forced by the schedule, not left to
     timing.
2. **Prefix protect.** The same schedule with `SYS_VM_PROTECT(base, 64 pages, PROT_READ)`.
   - on: B's call fails `EINVAL`, and every page is writable after A returns.
   - r2 control: the protect succeeds, and those pages are read-only.
3. **Absent at every window.** At each window, the hook counts the mapped pages of the whole reserved interval,
   guard included. Run it for an aligned range, a partial (skewed) range and a guarded range.
   - on: zero at every window, the number of windows taken is at least `pages / 64`, and every **payload** page is
     present after the commit. The guard page stays absent.
   - r2 control: a growing nonzero count.
   - off: no windows, so the leg doesn't apply to it. That is not evidence for this property.
4. **OOM in population.** A hook fails the 2000th **leaf** allocation (counted apart from PT and spare
   allocations).
   - on: `ENOMEM`; no page of the range mapped. While A's pmap is still pinned and other allocation is quiesced, the
     quota ledger and the free-frame census equal their pre-call values. The census compares allocation identities
     (the PFNs allocated and freed by the call), not only a net count.
   - off: the prefix stays mapped. That is today's behaviour, stated as off's expected result.
5. **Refusal at preflight.**
   - (a) A test-build hook maps a page in A's *later* edge span while A is parked at a window. B-22 forbids an ELF
     doing this, so only the hook can.
   - (b) The same at a middle-span PD entry.
   - on: `ENOMEM`; the hook's page untouched; nothing of A's range mapped.
   - **The accounting baseline (relay 974 B).** The hook's fixture allocates frames of its own while A is held: the
     page, and any table it has to create. The hook records their PFNs and charges as the fixture set, `h` frames.
     - Expected after A's refusal, with the pmap pinned and other allocation quiesced: the ledger equals the
       pre-call value plus `h`, and the free-frame set equals the pre-call set minus the fixture's PFNs.
     - Separately, every PFN A allocated (tracked by identity) is free again, and no reachable entry in A's interval
       points at one of A's frames.
     - The fixture is left as the hook made it. Its later teardown goes through the normal unmap, which keeps
       intermediate tables, so a final global comparison isn't expected to return to the pre-call value.
   - span-wise commit control: A's earlier span stays mapped after the failure.
6. **Shared tail.** First, skew the cursor (a 3-page region) so A's 16 MiB range ends partway through a PT. A
   populates and parks at a window. The leg records that A's tail PT is still absent from the live hierarchy. B then
   maps a 4 KiB region, which creates that PT and puts a leaf at an index past A's tail. A is released to commit.
   - on: preflight finds B's PT, A's leaves are copied into it, and B's leaf survives. Both ranges are present and
     zero.
   - cached-tail control: B's leaf is lost.
   A pointer to a table that was already present when A first looked is not stale: today's unmap clears leaves, not
   tables. So the control is the newly installed table, not a cached older one.
7. **Kill at a window.** A parks at window 10, after it owns private frames. CPU 1 force-kills A's process. The leg
   confirms A is Ready inside the syscall (OT-93) and resumes. Before the pmap's teardown, an observer pin on A's pmap
   holds it while the leg takes the census.
   - on: rollback done; ledger and census equal their pre-call values.
   - no-rollback control: leaked frames show in the census.
   Then the leg lets the process die and compares the final reap with a baseline taken before the process existed.
   A second variant has a sibling thread exit while A is parked.
8. **Service** (the shared contract, r3 §7). The body runs on the BSP. CPU 1 sends shootdowns spread across it, with
   the BSP in their target set.
   - on: every ACK; the largest service gap, the body's ends included, is at most **5 ms** on TCG, with batches of
     **64** pages (fixed; the bound stays fixed too); BSP ticks inside the markers; the calibrated TSC and zero skips
     (r3 §7). The leg covers a successful commit, a preflight refusal (leg 5's hook) and a 4000-page OOM rollback.
   - off: the gap must exceed the same bound, with IPIs observed inside the body. If the off body finishes under
     5 ms, or no IPI lands inside it, the run is inconclusive, not a pass.
9. **Cursor and guard.** After each failure leg, the next region starts past the burned reservation, and the guard
   page is absent. After every leg, each frame of the range is distinct and belongs to exactly one mapping.
10. **Allocation failure while the owner is built (relay 974 A).** A hook fails the *k*-th private PT, scratch PT or
    spare allocation, for every *k* the geometry has. It is run as a physical allocation failure and, separately, as
    a quota refusal. Geometries: the cursor just below a 1 GiB boundary (the next PD missing), just below a 512 GiB
    boundary (the next PDPT missing), and with partial head and tail edges. At each *k*, some earlier tables and spares
    are already in the owner.
    - on: `ENOMEM`; no entry published (no reachable entry in A's interval); with the pmap pinned and allocation
      quiesced, the ledger and the per-PFN census equal their pre-call values; the cursor is burned.
    - partial-owner control: the census shows the forgotten frame and its charge.
    - span-wise commit control (with its allocation deferred into the commit, as r1 did): its published prefix shows.

| Leg | on | off | r2 | span-wise | cached-tail | no-rollback | partial-owner |
|---|---|---|---|---|---|---|---|
| 1 prefix unmap | pass | pass (no window) | **fail** | pass | pass | pass | pass |
| 2 prefix protect | pass | pass (no window) | **fail** | pass | pass | pass | pass |
| 3 absent at every window | pass | n/a | **fail** | pass | pass | pass | pass |
| 4 OOM in population | pass | prefix mapped (today) | prefix mapped | pass | pass | pass | pass |
| 5 refusal at preflight | pass | today's assert/overwrite | — | **fail** | pass | pass | pass |
| 6 shared tail | pass | pass (one hold) | pass | pass | **fail** | pass | pass |
| 7 kill at a window | pass | n/a (no window) | — | pass | pass | **fail** | pass |
| 8 service | pass | **exceeds bound** | — | — | — | — | — |
| 9 cursor and guard | pass | pass | — | pass | pass | pass | pass |
| 10 allocation failure in the owner | pass | today's prefix | — | **fail** (deferred allocation) | pass | pass | **fail** |

A retained-translation oracle (r3 §7) isn't needed. The rollback frees only frames that were never reachable, and
the publish can't fail, so nothing that was published is freed or remapped by this change. If a later revision ever
withdraws a published entry, it needs the delayed-ACK reuse oracle and a wrong-order control, against main's
flush-before-free at `pmap.rs:979–985`.

## 7. Prior art (principle only; nothing vendored), checked 2026-12-13

| Source (pinned, fetched raw) | Licence | How it publishes a large populated mapping |
|---|---|---|
| Linux `09a36f3815fa2b8b490d085bd52abe1817fe9b25` (head 2026-12-13): the user mmap wrapper `mm/util.c:581–586` installs the VMA under the write lock, unlocks, then populates; `mm/gup.c:1943–1994` (`__mm_populate`) retakes the read lock, re-finds VMAs, **skips holes**, and with `ignore_errors` (`include/linux/mm.h:4510`) ignores population failures. `mm/mmap.c` holds other populate callers | GPL-2.0-only (`mm/mmap.c`, `mm/gup.c`) | **incremental**: the VMA is visible first and filled afterwards. A concurrent `munmap` can run between chunks; population skips what is gone. Linux accepts a partly populated, partly unmapped result. This is not private all-range publication |
| FreeBSD `fc71b89d21ee2ef577faf1854315ed46e490c81a` (head 2026-12-13): `sys/vm/vm_map.h:133` (`MAP_ENTRY_IN_TRANSITION`, `MAP_ENTRY_NEEDS_WAKEUP`); `sys/vm/vm_map.c:3579–3625` marks a wiring entry in transition before dropping the lock to fault pages in; protect waits at `:2867–2870`, delete at `:4006–4016` | BSD-3-Clause AND MIT-CMU (both files) | **a reservation the mutators respect**, on the wiring path: the entry is visible, but delete and protect wait until the transition ends. Not every FreeBSD mmap is wired eagerly |

Pins, licences and line ranges are as relay 956 fetched and checked them. Read for principle only; nothing is copied,
and no upstream contribution is proposed. Both make the mapping visible before it is populated. Neither has our
property that a mutator refuses an absent range. Main's `unmap_user_range` and `protect_user` already refuse it
(`pmap.rs:948`, `:1013`), so for a range that is genuinely fresh (B-22), keeping it absent until a commit that can't
fail gets FreeBSD's "mutators can't touch it" without its flag and waiter, and avoids Linux's partial result.

## 8. Pitfall classes

| CP / rule | Exposure | Discriminator |
|---|---|---|
| B2 (half-published) | **guarded, given B-22:** nothing is reachable before publish; preflight checks the whole range before the first store; publish can't fail | legs 1–3 (r2 control), leg 5 (span-wise control) |
| B3 (invalidation order) | **not introduced:** the rollback frees only frames that were never reachable, and nothing published is withdrawn | none needed (§6); a revision that withdraws published entries must add the oracle |
| CP-64 (long `IF=0`) | **guarded, by measurement:** batches of 64; the commit is bounded by the cap's geometry; the rollback is windowed. The lock wait is outside this design's control | leg 8, covering commit, refusal and rollback tails |
| CP-37 (a pmap guard held across an IPI wait) | **unchanged:** no shootdown, and no allocation under the lock (the spares are made before it) | code reading |
| CP-12 (slot reuse) | **guarded:** a frame belongs to the owner or to the reachable tables, never both; preflight re-walks the live hierarchy | leg 6 (cached-tail control), leg 9 |
| CP-53 (an authority with no recovery owner) | **guarded:** one owner holds every private frame, PT and spare until publish or rollback, including while it is being built | legs 4, 5, 7 and 10, with identity census, the no-rollback control and the partial-owner control |
| quota accounting (OT-61 C2.2) | **relied on:** every frame charged before allocation, released after its free; spares and scratch PTs included | ledger equality in legs 4, 5 and 7 |

## 9. For the PM

- **Prerequisite:** B-22 (the loader refuses a segment in the heap window) builds first. Without it, "the reserved
  range is absent" is not true of every process, and this design isn't admitted.
- **Then** the primitive and its equivalence acceptance (r3 §11), then this.
- **Recommended:** whole-range invisibility, with a read-only preflight and a publish that can't fail. It changes only
  the two allocators. Its costs are up to 2 scratch PTs and 6 spare tables, held only during the call, and up to 1022
  leaf copies.
- **Behaviour changes to state in the build's PR:**
  - an OOM or a refusal leaves nothing mapped, where today the prefix stays mapped;
  - a process near its quota can be refused a request that fits today, because of the transient frames.
- **Review class:** core memory, with the cross-family lens.

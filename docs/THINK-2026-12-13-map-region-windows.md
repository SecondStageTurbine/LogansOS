<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: MAP_REGION with interrupt windows — publication (2026-12-13)

Seat L. Design only; docs. This is the separate design read that `THINK-2026-12-13-long-if0-syscalls.md` r3 §6 asks
for before `SYS_MAP_REGION` / `SYS_VM_MAP` gets interrupt windows. That note's primitive (`irq_window`, the held-lock
count) and its rules B1–B6 are assumed. Core memory: it changes how `pmap` publishes a user region. Source
references are to main `b51c04631`.

## 1. The schedule it must answer (relay 935 item 5)

r2 reserved the range under the pmap lock, then mapped it in batches of 64 pages with a window between batches. Janus's
schedule: A reserves 128 pages, maps the first 64, drops the lock and opens a window. B, a thread in the same process,
knows the base (the cursor is deterministic), so it can:
- **see the prefix:** pages 0–63 are present and zeroed, 64–127 absent;
- **unmap the prefix:** `SYS_VM_UNMAP(base, 64 pages)`. The syscall checks only that the pages are mapped
  (`pmap.rs`, `unmap_user_range`'s first pass), not who was given them. A then maps 64–127 and returns a range with a
  hole;
- **reprotect the prefix:** `SYS_VM_PROTECT` likewise;
- **force a double free:** on an out-of-memory failure after B's unmap, A's rollback must not free frames B already
  freed.

Today none of this can happen, because the whole loop runs under one pmap-lock hold
(`allocate_user_region[_guarded]`).

## 2. Choice: the range stays unmapped until one short commit

**Whole-range invisibility.** The call populates **private page tables** that no PML4 walk reaches, with windows
between batches. It then **links** them under one short pmap-lock hold, with no window during it. Until the commit,
not one page of the range is mapped. So:
- B's unmap and protect of any part of the range fail as they do today for an unmapped range: `NotMapped`, which is
  `EINVAL` (`unmap_user_range` and `protect_user` both refuse a range containing an unmapped page);
- B's read faults, as on any unmapped address;
- after the commit, the range is complete.

What the commit guarantees about visibility is exactly today's: within one lock hold, with no window, the leaves
appear in order. A hardware walker never sees many stores at once, today or here, and this note doesn't claim it does.

**Why not incremental publication** (FreeBSD's way, §7): a reservation that unmap and protect respect, marked "in
transition" so they wait or refuse. That changes `unmap_user_range` and `protect_user`, which are shared with every
mapping kind. It adds a reservation table and its lifetime, and a waiter (blocking or `EBUSY`) on paths that are
fail-closed today. Invisibility changes none of them. Their existing refusal of an unmapped range is already the
reservation. The cost (§3) is local to the two allocators.

## 3. How

The range `[base, base + bytes)` is reserved by advancing `next_mmap_va` under the lock, as today. The guarded
variant keeps its guard page below `base`. Every user of the heap window takes addresses from that cursor under the
same lock: `allocate_user_region`, `_guarded`, and the borrowed-buffer mapper (`pmap.rs`, the shared-buffer map).
The other `map_user` callers map at chosen addresses:
- the test fixtures (`ABI_PROBE_VA`, `ADMISSION_KILL_VA`), outside the window;
- the ELF loader (`loader/elf.rs`), at its segments' addresses.

The loader runs on a fresh pmap before the process has any thread, so it can't race a population. But it doesn't
check its segments against the window, so an ELF that places a segment inside the window could already own a page
there. That is a pre-existing hazard: today's loop would overwrite it, caught only by a `debug_assert`. The commit's
checks (§4: every PD entry and leaf it writes must be unused) turn it into a refusal. Refusing such segments in the
loader is a separate item (§9). With that, the range is this call's alone.

Split the range at 2 MiB boundaries, the span one page table (PT) covers:
- **middle spans**, each a whole 2 MiB inside the range: no other call can have, or later get, a page in them, so
  their PT can be **built privately and linked whole** (one PD-entry store publishes 512 pages);
- **the head and tail spans**, partial: they share a PT with the region before or after, which another call may
  create or fill meanwhile. Their pages are prepared privately in a **scratch PT** and copied into the real PT at the
  commit.

**Population** (no lock held; a window every 64 pages):
1. for each span, take a PT frame (quota-charged, zeroed): the span's own for a middle span, a scratch one for the
   head and tail;
2. for each page: allocate the frame (`alloc_user_frame`, quota-charged), zero it, and write its leaf into the span's
   private PT;
3. after every 64 pages, `irq_window()`. Rules B1–B6 hold there:
   - no lock is held (the frame allocator's lock is taken and released per frame);
   - nothing is published;
   - nothing is invalidated;
   - there is no user access;
   - there is no CPU-local state;
   - a kill is checked (§5).

**Commit** (pmap lock held, no window):
1. walk to each span's PD, creating any missing upper table (PML4 or PDPT entry, or PD) as `map_user_locked` does
   today;
2. for a middle span, assert the PD entry is unused, then store it pointing at the private PT (one store, 512 pages);
3. for the head and tail, walk to the shared PT, creating it if absent. Copy the scratch PT's leaves into it (at most
   511 each), asserting each target leaf is unused. Then free the scratch PT frame;
4. mark every frame and PT frame as owned by the tables (the quota guards' `mapped()`);
5. drop the lock.

No shootdown is owed, for the same reason as today: every leaf and table entry was non-present before, and x86
caches no non-present entries.

**The commit's IF=0 length is bounded independent of the region's size:**
- at most two partial-span copies (≤ 1022 stores);
- one PD-entry store per 2 MiB (≤ 8 for 16 MiB);
- at most a few upper-table allocations.

**Cost in the common single-threaded case.**
- The same frames and the same PT frames as today. The PTs that today's loop creates lazily are created here up front.
- Two extra scratch PT frames at most, freed at the commit.
- No heap allocation: the private PTs themselves record which frames the call owns.
- The work is the same plus ≤ 1022 leaf copies.
- The calling thread's latency is about the same. Other threads on the BSP stop waiting the whole body for a tick.

## 4. Out-of-memory rollback, and frame identity across the windows

**Before the commit**, nothing is published, so the rollback owns exactly what it made:
- it walks each private PT (middle and scratch), frees every leaf frame there, then the PT frame itself;
- it releases the quota charge for each (`release_frames`), after the frees, as `unmap_user_range` orders them.

No other path can reach these frames, so a double free is impossible. An upper table created at the commit is the only
thing that can outlive a failure. It is reachable and empty, and the pmap's `Drop` walk frees it, as today.

**Every allocation that can fail happens before the commit**, except the upper tables, which are allocated under the
lock as today. A failure there rolls back everything private, and the range is left unmapped. Today, by contrast, an
OOM midway leaves the mapped prefix in the address space until the process ends.

The cursor isn't wound back on failure, as today: the reservation stays burned. That is bounded by
`USER_HEAP_LIMIT`, and the returned error is `ENOMEM`, as today.

**Frame identity.**
- **Across a window:** a frame is referenced only from a private PT. Unmap, protect and the `Drop` walk follow only
  tables reachable from the PML4, so nothing can free, remap or reprotect it. After the window, the call continues
  from its private PTs; it never re-reads anything another thread could change.
- **At the commit:** the asserts that the PD entry and each copied leaf were unused catch a broken premise (some
  other path mapped into the reserved range). Release builds treat that as an error: roll back what's still private
  and return `ENOMEM`, never overwrite a live entry.

## 5. Kill, the off mode, and review class

- **Kill.** At each window the call checks the thread's force-kill flag. If set, it rolls back (§4) and returns. The
  thread then ends at its syscall boundary (OT-93). A kill during the commit can't interleave: the lock is held at
  `IF=0`.
- **Off** (`syscall-irq-windows` disabled): `allocate_user_region` and `allocate_user_region_guarded` are today's
  single-guard loops, verbatim, failure behaviour included (the prefix left mapped on OOM). The private-PT path
  exists only in the on build. Disabled ≡ today's bodies.
- **Review class:** core memory (pmap publication and teardown), with the cross-family lens.

## 6. Tests

Every leg runs both builds. "On" must pass. "Off" must fail the service legs (the body has no window) and pass the
safety legs. A third build, the **r2 control** (`map-region-batch-publish-control`), maps each batch as it is made,
r2's design. It must fail the safety legs: that is how each safety leg shows it would catch a wrong publication.

| Leg | What it does | Pass (on) | The control that must fail |
|---|---|---|---|
| prefix unmap | a sibling thread, given the base by a test hook at the body-start marker, calls `SYS_VM_UNMAP(base, 64 pages)` in a loop while A populates 16 MiB | every unmap before A returns fails `EINVAL`; A returns success; all 4096 pages present and zero | r2 control: an unmap succeeds, and A's range has a hole |
| prefix protect | the same with `SYS_VM_PROTECT(base, 64 pages, PROT_READ)` | every protect fails `EINVAL`; every page RW after return | r2 control: a protect succeeds; pages read-only after return |
| unmapped until commit | the window hook, test build only, counts mapped pages of the reserved range from inside the call at each window | zero at every window, all after the commit | r2 control: a growing count |
| OOM midway | the process's quota set to fail at page 2000 | `ENOMEM`; zero pages of the range mapped; the quota ledger and the free-frame count equal their values before the call; no scratch or private PT left | off build: the prefix stays mapped (today's behaviour, stated, not a pass condition for off) |
| concurrent mapper | a sibling maps 4 KiB regions in a loop while A populates (so its regions share A's tail PT) | both succeed; ranges disjoint; every page of both present and zero; no commit assert fires | a control that commits the tail span without the re-walk (writes into a stale PT pointer) must lose the sibling's pages |
| kill midway | A is force-killed at a window | A's process ends; zero pages of the range mapped; the ledger and the free-frame count restored | — |
| service (the shared contract, r3 §7) | the body on the BSP; CPU 1 sends shootdowns spread across it, with the BSP in the target set | every ACK; the largest service gap, body ends included, ≤ **5 ms** on TCG (fixed here; the batch size is tuned on the off build so one batch's allocate-and-zero is under 2 ms); BSP ticks inside the markers | off build: the gap is the whole body |

A retained-translation oracle (r3 §7) isn't needed here. Nothing that was ever published is freed or remapped by this
change: the rollback frees only frames that no walk ever reached. B3 is not introduced, and the note says why rather
than adding an oracle with nothing to catch.

## 7. Prior art (principle only; nothing vendored), checked 2026-12-13

| Source (pinned, fetched raw) | Licence | How it publishes a large populated mapping |
|---|---|---|
| Linux `09a36f3815fa2b8b490d085bd52abe1817fe9b25` (head 2026-12-13): `mm/mmap.c` calls `mm_populate` after the mapping exists (`MAP_POPULATE`); `mm/gup.c` `__mm_populate` faults the range in under `mmap_read_lock`, dropping and retaking it, and re-finds the VMA each time (`find_vma_intersection`) | GPL-2.0-only (both files) | **incremental**: the VMA is visible first and filled afterwards. A concurrent `munmap` (write lock) can run between chunks; population simply stops at what is gone, and errors are ignored for `MAP_POPULATE`. Linux accepts a partly populated, partly unmapped result |
| FreeBSD `fc71b89d21ee2ef577faf1854315ed46e490c81a` (head 2026-12-13): `sys/vm/vm_map.h` `MAP_ENTRY_IN_TRANSITION` / `MAP_ENTRY_NEEDS_WAKEUP`; `sys/vm/vm_map.c` `vm_map_wire_locked` marks entries in transition, and `vm_map_delete` and `vm_map_protect` wait on that flag (`vm_map_unlock_and_wait`) | BSD-3-Clause AND MIT-CMU (both files) | **a reservation the mutators respect**: the entry is visible, but delete and protect sleep until the transition ends |

Read for principle only, from the raw files above; nothing is copied, and no upstream contribution is proposed. Both
make the mapping visible before it is populated: neither has our property that a mapping refuses mutation while
absent. Our `unmap_user_range` and `protect_user` already refuse an unmapped range, so keeping the range unmapped until
it is complete gets FreeBSD's "mutators can't touch it" without its flag and waiter, and avoids Linux's partly
populated result.

## 8. Pitfall classes

| CP / rule | Exposure | Discriminator |
|---|---|---|
| B2 (half-published) | **guarded**: nothing is published before the commit, and the commit has no window | the prefix-unmap, prefix-protect and unmapped-until-commit legs, with the r2 control |
| B3 (invalidation order) | **not introduced**: nothing published is freed or remapped | — (stated in §6) |
| CP-64 (long `IF=0`) | **guarded**: the body's `IF=0` stretches are one batch and the bounded commit | the service leg |
| CP-37 (a pmap guard held across an IPI wait) | **unchanged**: no shootdown at all, as today | code reading |
| CP-12 (slot reuse) | **guarded**: a frame is never reachable by two owners; the commit asserts each target entry is unused | the concurrent-mapper leg and its stale-pointer control |
| CP-53 (an authority with no recovery owner) | **guarded**: the rollback owns every private frame and table | the OOM and kill legs, with ledger equality |
| quota accounting (OT-61 C2.2) | **relied on**: every frame charged before allocation, released after its free | ledger equality in the OOM and kill legs |

## 9. For the PM

- **Recommended:** whole-range invisibility (§2). It changes only the two allocators, and its cost is two scratch page
  tables and ≤ 1022 leaf copies.
- **Builds after** the primitive and its equivalence acceptance (r3 §11).
- **Review class:** core memory, with the cross-family lens.
- **A side effect worth stating:** on an out-of-memory failure, the on build leaves nothing mapped. Today leaves the
  prefix mapped until the process ends. The off build keeps today's behaviour.
- **A separate item, found while checking §3's premise:** the ELF loader accepts a segment inside the heap window
  `[USER_HEAP_BASE, USER_HEAP_LIMIT)`. A later region could then be mapped over it, and today only a `debug_assert`
  catches that. It needs a backlog number from you if you want it recorded: the loader would refuse such a segment.

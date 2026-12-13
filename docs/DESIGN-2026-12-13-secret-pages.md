<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: secret pages — user memory the kernel zeroes on every way out

**Status:** design only, for a core-memory design read before any build. **Revision 3** (2026-12-13), after relay
961 (`Plans/RETURN-2026-12-13-secret-pages-design-r2-chad.md`):
- the incoming-alias guard is now a frame-**ownership** rule: the installers take move-only frame tokens, and the
  secret bit is cleared inside the allocator's free (§3.4);
- the page-table writers on `main` are listed from a stated search (§3.0);
- the retirement queue has fixed capacity reserved at creation;
- the completion promise is worded without a deadline, with a shutdown drain handshake (§3.2b);
- the tests gain a completion rendezvous, transition legs and a stalled-worker leg.
Revision 2 answered relay 953.

**Seat:** R. **Base:** `main` at `6c6004ba4`. Relay 953 found the cited paths unchanged at `6020c71e5`.
**Asked by:** the PM (2026-12-13), taking `MAP_SECRET` rather than narrowing guarantee 3 in the dongle note
(`docs/DESIGN-2026-12-13-mt7601u-lenovo-lease.md`, revision 3, `ed0e587eb`/`a4de6eaf7`, branch
`claude/ot131-mt7601u-lenovo-lease`).
- That note relies on this rung for exactly two things: its key-inventory item K1 (the PBKDF2 output) and the
  `SecretLine` buffer. Those bytes, in a secret page, must read zero before the page's frames can be reallocated,
  whichever way the WM exits.
- Its kernel-side copies (K2-K7) are that note's own wipes.
- The vault (ADR-075) and the lock screen can use this too.

**Class:** memory-manager core. The concurrency pitfall bank applies (§6), and the AAG takes a cross-family lens.

## 1. The problem, on `main` (scope as corrected by relay 953)

- **Zeroing is an allocation-site policy,** not a property of the allocator:
  - anonymous regions zero each frame before publishing it (`kernel/src/mm/pmap.rs:847`, `:910`);
  - ELF pages and the initial stack do too (`kernel/src/loader/elf.rs:219`, `:300`);
  - but the raw allocator hands out raw frames (`alloc_user_frame`, `pmap.rs:502`);
  - **a free doesn't scrub** (`kernel/src/mm/frame.rs:509`). The buddy header takes only the first 16 bytes
    (`frame.rs:84`); a canary past it survives an ordinary free.
- **Ways an owned 4 KiB user leaf leaves its address space:**
  - range unmap: clear under `inner`, unlock, shoot down, free (`pmap.rs:943`, `:966`, `:972`, `:979`, `:985`);
  - address-space destruction: `Pmap::drop` collects through `collect_pdpt`/`collect_pd`/`collect_pt`, then frees
    (`:1556`, `:1573`, `:1577`, `:1665`, `:1684`, `:1702`). **It doesn't clear PTEs**: its first pass is read-only
    (`:1539`). Its safety comes from lifetime (§3.2a);
  - replacement by `map_user`: frees the displaced owned frame **only under `mem-quota`** (`:556`, `:570`). Without
    that feature, an overwritten leaf's frame isn't freed;
  - single unmap: clears, shoots down, and returns ownership to the caller (`:710`, `:715`, `:721`, `:736`).
  - Not exits of a populated leaf:
    - `UnmappedFrame::drop` (`:1503`) frees an allocated frame that was never committed;
    - borrowed-region unmap (`:1281`, `:1304`) removes leaves whose frames this `Pmap` never owned.
- **Absent on `main`** (relay 953 confirmed each):
  - swap of anonymous pages;
  - hibernation (`SYS_POWER` is power-off and restart only, `kernel/src/acpi/power_abi.rs:45`; sleep reserved,
    `:21`);
  - a process-memory dump (panics report information, `kernel/src/panic.rs:27`, `:87`);
  - fork (spawn builds a fresh `Pmap` from an ELF and inherits handles, `kernel/src/sched/process.rs:4799`, `:4828`);
  - any syscall that shares a process's anonymous frames.
- **So:** a password in a field wiped by `Drop` survives in a freed frame when the WM aborts without unwinding
  (`userland/neo-init/src/main.rs:9277`).

## 2. Prior art (the 2026-10-27 survey rule; corrected)

Read for principle only. Linux is GPL-2.0: never copied. Commit times are the commits' own, in UTC; I read them on
2026-12-13.

| Mechanism | What it does | Licence | Pinned at | What we take |
|---|---|---|---|---|
| Linux `memfd_secret(2)` (`mm/secretmem.c`) | Removes pages from the kernel's direct map while in use (`:142`). Marks the mapping not-dumpable (`:207`). Refuses migration (`:225-229`). On free, restores the direct map and **zeroes** the page (`secretmem_free_folio`, `:229-233`). Shared mappings only (`:204-205`). **Enabled by default** (`secretmem_enable` initialised true, `:40`), subject to direct-map support (`:327`) | GPL-2.0 (SPDX) | `torvalds/linux` `09a36f3815fa`, committed 2026-12-13 02:30:45 UTC | **Zero on free, before the frame can be reused**, and refuse anything that could move or copy the page. Our default-off is this project's kill-switch rule (§3.3), not something Linux does |
| Linux `MADV_DONTFORK` / `MADV_DONTDUMP` / `MADV_WIPEONFORK` (`include/uapi/asm-generic/mman-common.h:54`, `:65`, `:69`) | Per-mapping advice: not inherited / no core dump / a fork child gets zeros | GPL-2.0 WITH Linux-syscall-note | same | A rule for every copy path; with no fork and no dumps here, those rules become "refuse" |
| Linux `init_on_free` (`mm/page_alloc.c:1318`, `want_init_on_free`) | Zero every page on free | GPL-2.0 | same | Rejected as a default: it costs every free |
| OpenBSD `MAP_CONCEAL` (`sys/sys/mman.h:63`; `sys/uvm/uvm_mmap.c:1021`, `:1131` map it to `UVM_FLAG_CONCEAL`) | An mmap flag: the mapping is left out of core dumps | BSD (file header) | `openbsd/src` `0e4e76f4286b`, committed 2026-12-13 04:29:04 UTC | Set by the owner at map time, with no privilege. A lesson in **dump exclusion**, not proof of zero-on-free |
| FreeBSD `MAP_NOCORE` / `MADV_NOCORE` (`sys/sys/mman.h:104`, `:167`) | Leave pages out of core files | BSD-3-Clause (SPDX) | `freebsd/freebsd-src` `fc71b89d21ee`, committed 2026-12-13 06:00:22 UTC | The same dump-exclusion lesson |
| libsodium `sodium_malloc` | Guard pages, `mlock`, a canary, zero on free | not checked: a lead only, no pinned source | — | — |

## 3. The design

### 3.0 Every page-table writer on `main` (the search, so it can be re-run)

At `main` `38abe4c67`, from the repository root:

```
git grep -n -E "\.set_addr\(|\.set_flags\(|\.set_unused\(|\.map_to\(|map_to_with_table_flags|update_flags\(|\.zero\(\)" -- kernel/src
git grep -n -E "as_mut_ptr::<PageTable>|new_pml4\[|pml4\[[^]]*\] *=" -- kernel/src
```

Hits in `test_harness.rs` and unrelated `.zero()` calls (tensor storage, `ai/tensor.rs:493`) are excluded. Every
remaining writer, by function:

| Function | Line(s) | What it writes | User data leaf? | Rule for secret pages |
|---|---|---|---|---|
| `Pmap::new` | `pmap.rs:432`, `:436` | zeroes a fresh PML4, copies the **kernel-half** root entries | no (the user half is zeroed) | none: copies no user leaf |
| `Pmap::map_user_locked` | `pmap.rs:678-681` (intermediate tables), `:698-699` (the leaf) | installs a user leaf, and tables on the way | **yes**: the single user-leaf install point; callers `map_user` `:561`, `allocate_user_region` `:851`, `allocate_user_region_guarded` `:914`, `map_borrowed_region` `:1261` | takes a frame token (§3.4); refuses a secret destination; asserts the bit |
| `Pmap::unmap_user_locked` | `pmap.rs:785` | clears a user leaf | removal | secret leaf → queue (via `unmap_user_range`/`drop`); `unmap_user` refuses |
| `Pmap::reflag_leaf_locked` | `pmap.rs:1061-1062` | rewrites a user leaf's flags, same frame | rewrite | keeps `SECRET_LEAF`; execute refused (protect preflight) |
| boot HHDM repair | `mm/mod.rs:311` | kernel `map_to` of RAM into the HHDM | no (kernel) | — |
| `map_kernel_mmio_page` | `mm/mod.rs:551-575` | kernel MMIO leaves and tables | no (kernel) | — |
| kernel global reflag at boot | `mm/paging.rs:107`, `:130`, `:151` | kernel leaves' GLOBAL bit | no (kernel) | — |
| boot heap | `mm/heap.rs:200` | kernel `map_to` | no (kernel) | — |
| inference stack | `mm/inference_stack.rs:102` | kernel `map_to` | no (kernel) | — |

**So the claim is scoped to user data leaves:** every user data-leaf install goes through `map_user_locked`. Kernel
mappings, including the HHDM that already aliases all RAM (`mm/mod.rs:514`), are outside it; that's §7's stated
limit. No user page-table clone or fork helper exists.

### 3.1 The flag, creation, authority and accounting

- **The leaf bit:** `SECRET_LEAF = PageTableFlags::BIT_10`. `BIT_9` is `BORROWED_LEAF` (`pmap.rs:124`); no `BIT_10`
  or `BIT_11` PTE use exists on `main`. Secret leaves are **4 KiB only**; a secret huge leaf is forbidden, and the
  teardown walkers treat one as a bug (debug assertion), not as one 4 KiB zero.
- **The frame bitmap:** `SECRET_FRAMES`, one bit per physical 4 KiB frame, atomic words, sized from the boot memory
  map. It costs 32 KiB per GiB (about 192 KiB on the Lenovo's 6 GB) and exists only with the feature on.
  - **Set** by the secret allocator after all fallible preparation (intermediate tables allocated) and immediately
    before the secret leaf is written, under the destination's `inner`. An intermediate-table failure (`pmap.rs:673`)
    happens before the bit is set, so `UnmappedFrame::drop` frees a frame that is unmarked, zeroed and never
    written.
  - **Cleared** only inside the allocator's free (`free_secret`), in the same `FRAME_ALLOC` critical section that puts
    the frame on the free list. There is no moment when the bit is clear and the frame isn't yet the allocator's.
  - It is the **second** guard (an assertion at install, and the shutdown scan). The first guard is ownership
    (§3.4).
- **Creation:** `SYS_MAP_SECRET(size) -> va`, `0x60` (claimed):
  - `size` is in bytes, a non-zero multiple of 4096, at most 16 pages; anything else is `EINVAL`;
  - each page is a freshly allocated, zeroed, `USER_DATA_RW` (user, present, writable, NX, `pmap.rs:108`) leaf with
    `SECRET_LEAF`, and its frame's `SECRET_FRAMES` bit is set **before** the leaf is published;
  - there is an unmapped guard page below (the guarded allocator's layout, `:884`).
- **Authority:** any process, for its own memory, with no capability, as for ordinary anonymous allocation
  (`syscall.rs:8466`).
- **Accounting:**
  - The memory account (I-18) is charged for each leaf and for any page-table frames, through the existing ledger
    (`pmap.rs:195`, `:490`, `:673`). The guard page has no frame and no charge.
  - On top of that, a per-process **secret count**, capped at 64. It lives in a small shared object
    (`Arc<SecretCount>`) owned by the `Pmap`.
  - The count is reserved for the whole request under `inner` before any page is allocated. It is released **only
    when a frame is actually freed** after its zero (§3.2), so a sibling can't refill the allowance while pages
    still wait to be zeroed. Queue entries hold the `Arc`, so the count outlives the `Pmap` if it must.
- **A failure part-way** (an allocation failing after some pages are published, the shape `pmap.rs:899`, `:914`
  allows):
  1. every published page keeps its leaf bit, its frame bit and its count;
  2. the call releases that prefix through the normal secret release path (§3.2: clear, shoot down, queue);
  3. it returns the unused part of the reservation and `ENOMEM`.
  Unpublished frames (`UnmappedFrame::drop`) were zeroed at allocation and never written, so they free as usual.
- **No syscall clears the bit.**

### 3.2 Zeroing: out of the interrupts-off paths, onto a queue

Revision 1 zeroed inside unmap and teardown. Relay 953 showed why that is wrong:
- a syscall body runs with interrupts masked (`syscall.rs:717`);
- releasing a lock restores the caller's IF, so "outside the locks" doesn't mean "interruptible"
  (`tlb_shootdown.rs:275`);
- a shootdown-ready CPU must ACK within the sender's deadline (CP-64: 1 ms re-poke, a 50 ms panic,
  `tlb_shootdown.rs:393`, `:420`).

Bounding the bytes didn't bound the ACK delay. So the paths that run with interrupts off now do no zeroing at all.

**The rule:** clear the PTE → drop `inner` → shoot down → **queue the frame, still owned and still charged** → a
kernel thread zeroes it with interrupts on → frees it with `free_secret`, which clears its `SECRET_FRAMES` bit and
inserts it in one `FRAME_ALLOC` section → releases its charge and its secret count.
- **The queue,** `SECRET_ZERO_QUEUE`, a fixed ring of `SECRET_PAGES_MAX` (1024) entries in static storage, with no
  allocation. It holds entries `{frame token, charge token, Arc<SecretCount>}`:
  - **Capacity is reserved at creation.** `SYS_MAP_SECRET` reserves one system-wide slot per page (the 1024 cap,
    mapped plus queued) before allocating, and refuses with `ENOMEM` when none is free. So a push never finds the
    ring full: backpressure happens at allocation, never at an unmap or an exit, which can't be refused.
  - **The charge transfers out of the `Pmap`'s ledger** into the entry's charge token when the frame is queued, so
    `release_all` (`pmap.rs:1589`) and `ChargeLedger::drop` (`mem_account_logic.rs:328`, `:338`) don't release it
    early. The account stays charged until `secret-zero` frees the frame.
  - Its lock is a leaf: nothing is acquired under it. It is taken only to push or pop one entry, with interrupts
    off for those few instructions.
  - Pushing is O(1) per page and adds no zeroing to the unmap or teardown paths.
  - The frames belong to the queue, not to any process, so a kill can't free them early.
- **The thread,** `secret-zero`, is a kernel thread, not killable. For each entry it:
  1. pops it under the queue lock;
  2. releases the lock; interrupts are on again;
  3. zeroes 4 KiB through the frame's HHDM address (`write_bytes`, then `compiler_fence(SeqCst)`);
  4. frees it with `free_secret(frame token)`: the bit is cleared and the frame inserted in one `FRAME_ALLOC`
     section;
  5. releases the charge (the CP-89 discipline: a charge travels with its frame);
  6. decrements the secret count and returns the system-wide slot.
  - Its entry precondition is asserted: interrupts are on (`secret-zero` is created with IF=1; a guard drop
    restores the caller's IF, which is never assumed).
  It parks on a wake token when the queue is empty (the CP-81 discipline: no spinning idle).
- **Where frames are queued:**
  1. `unmap_user_range`: after `pte_write_fence_and_shootdown` (`pmap.rs:979`), the secret frames are queued, and
     the ordinary frames take today's free loop (`:984`). This is reachable only where `SYS_VM_UNMAP` exists
     (§3.3).
  2. `Pmap::drop`: pass 1 marks the secret leaves. The `collect_*` helpers carry the mark out before the PTE
     storage is dropped (`:1665`, `:1684`, `:1702`). After the teardown shootdown (`:1572`) and
     `assert_pml4_not_live` (`:1536`), the secret frames are queued **outside** the allocator closure (`:1577`), and
     the rest are freed as today.
  3. `map_user` replacing a leaf: refuses a target whose current leaf is secret (`PmapError::SecretLeaf`).
  4. `unmap_user` (one leaf, frame returned to the caller): refuses a secret leaf.
- **What it costs:**
  - The interrupts-off cost added to unmap and teardown is one queue push per secret page: at most 64 short
    critical sections per process.
  - The 256 KiB of zeroing runs on `secret-zero`, interrupts on, one page between lock acquisitions. There are no
    back-to-back IF=0 sections (CP-73): the zeroing between pops is the window.
  - Frames come back later than they would today. Memory retained this way is bounded by the 1024-page system
    cap and stays charged to its account. **No erasure deadline is promised:** if `secret-zero` doesn't run, the
    frames stay owned, marked and charged, and are never reused (§3.2b).

### 3.2b The window between unmap and zero (asked for relay 961)

With the queue, a secret frame spends a while unmapped but not yet zeroed. **The promise:** unmap or exit revokes
user access; the kernel keeps the backing frame, owned and charged, until the deferred zero completes, and never
returns it for reuse before that zero. **No erasure deadline, and no wipe on a panic or a power loss, is promised.**
Revision 1's "zeroed when unmapped" is not the promise.
- **What can read it in that window:**
  - **No user mapping:** its PTEs are cleared and shot down.
  - **No new mapping:** its `SECRET_FRAMES` bit stays set until after the zero, and every install path refuses it
    (§3.4).
  - **No kernel copy:** IPC and `write_user_bytes` need a leaf to translate, and there is none.
  - The test probes exist only in test builds.
  - What remains is a kernel read through the HHDM: the same stated limit as for a mapped secret page (§7).
- **The queue is bounded.** A system-wide cap, `SECRET_PAGES_MAX = 1024` (4 MiB), counts every secret frame, mapped
  or queued. `SYS_MAP_SECRET` refuses with `ENOMEM` at the cap, so the queue never holds more than 1024 frames. With
  the per-process cap of 64, at most 16 processes can be at their limit at once.
- **Clean power-off and restart** (`SYS_POWER`, the shutdown sequence in `kernel/src/acpi/shutdown.rs`). A new
  bounded step runs right after K1, which terminates and reaps every user process but the caller's, so their secret
  frames are now queued:
  1. set `DRAINING` and wake `secret-zero`;
  2. wait, bounded (1024 pages), until the ring is empty or the bound expires;
  3. on this CPU, with interrupts on, scan `SECRET_FRAMES` and zero (not free) every marked frame not mapped in the
     kept caller; that covers any entry the worker didn't reach;
  4. log `secret-pages: drained=N zeroed=M remaining=R`.
  - The step runs before K4 stops the other CPUs (`shutdown.rs:178`), so `secret-zero` can still run.
  - The caller's own secret pages stay its responsibility. The Join card holds none at rest: K1 is wiped after each
    call, and `SecretLine` on close.
  - Like every shutdown step, it has a bound (1024 pages) and never hangs the sequence.
- **A kernel panic** runs no shutdown. Queued and still-mapped secret frames keep their bytes in RAM until power is
  lost or the frames are reused after a reboot, and the next boot hands a user frame out only after zeroing it
  (allocation-site policy, §1). A reader of RAM across a panic or a warm reboot is a physical capture: outside the
  threat boundary (§7, ADR-075).

### 3.2a Nothing writes the frame after the zero: three guards

The zero happens on `secret-zero`, after the frame left every address space and after the shootdown completed. Each
kind of writer is excluded by its own guard (relay 953 item 3):
1. **A writer at a user address** (a sibling in user mode, or a kernel `rep movsb` copy through the user address,
   `user_copy.rs:34`, `:92`, with the fault fixup at `syscall.rs:1759`):
   - Main publishes the PTE clear with a fence (`pmap.rs:1648`), invalidates locally, and waits for remote ACKs
     (`tlb_shootdown.rs:245`, `:262`, `:264`). Remotes invalidate before their release-ACK (`:362`), and the sender
     observes the ACKs with Acquire (`:400`).
   - A store issued before the invalidation is visible before that ACK. After the invalidation, the cleared PTE
     can't be refilled, so the next access faults.
   - An IF-off copy on another CPU can delay the ACK. The queueing waits for the shootdown to actually complete,
     and the timeout stays a fatal guard, not something we lean on.
2. **A kernel copy through the frame's HHDM address:**
   - These are IPC into a peer (`kernel/src/ipc/mod.rs:939`, `:951`, `:963`, `:970`, through `with_user_frame`,
     `pmap.rs:1365`, `:1371`) and `write_user_bytes` (`:1117`, `:1144`).
   - Both hold the target's `inner` from translation to the end of the copy, and unmap clears under that same
     `inner`. So a copy in progress finishes before the clear, and a later one finds no leaf.
   - The HHDM alias isn't revoked by a user-TLB flush. Lock discipline is what protects it, and the existing
     `user_copy_fault` race test (`ipc/mod.rs:986`, `:1000-1058`) shows the unmap waiting.
   - A test-build assertion checks `inner` is held in both writers.
3. **Teardown is protected by lifetime, not by a PTE clear:**
   - `Pmap::drop` doesn't clear PTEs (`:1539`). It is safe because nothing can run in that address space by then:
     - each schedulable user thread owns an `Arc<Pmap>` (`kernel/src/sched/thread.rs:99`), released at off-CPU
       reap (`:258`, `:263`);
     - process teardown is gated on the last thread (`process.rs:5160`, `:5198`, `:5219`);
     - `Drop` checks every CPU's active root before freeing (`pmap.rs:1453`, `:1466`, `:1536`).
   - During a kill, ring-0 survivors finish at a syscall boundary, and the kill completes only after the reap
     (`process.rs:6384`, `:6398`; CP-86, CP-95). Peer IPC references also keep the `Pmap` alive.
   - So a sibling writing when the kill starts **delays** destruction. It doesn't write during it.

### 3.3 Off mode, and where unmap exists

- **Off:** feature `secret-pages`, off by default.
  - `SYS_MAP_SECRET` is `ENOSYS` (the unmatched dispatch arm, `syscall.rs:1570`) in the kernel and libneo.
  - Every new item is compiled out: state, branches, refusals, the bitmap, the queue and the thread.
  - **Off ≡ today, bit for bit,** by the recipe's section comparison at image A's settings. That is an acceptance
    requirement of the build, not a result claimed here.
- **On, the cost to ordinary memory:**
  - one bit test per freed leaf the walker already holds (`pmap.rs:766`, `:1705`);
  - one bitmap read per install in `map_user_locked` (§3.4), with no lock: a word load.
- **Unmap only exists under `browser-runtime`** (`SYS_VM_UNMAP`, `syscall.rs:1169-1173`), which image A omits.
  - With `secret-pages` but without `browser-runtime`, a secret page is released **only at exit** (teardown). That
    is enough for the Join card, which keeps one page for the WM's lifetime and wipes it in place between uses.
  - With both, `SYS_VM_UNMAP` releases secret pages through §3.2's path.
  - No new unmap syscall.

### 3.4 Every other way in or out, and the rule for each

| Path | Rule |
|---|---|
| **An incoming alias:** any install of a frame not just allocated (relay 953 item 4, relay 961 item 4) | **Ownership, by type.** `map_user` and `map_borrowed_region` stop taking a raw `PhysFrame`.<br>• `map_user` takes a move-only `UserFrameToken`, minted only by the frame allocator through `alloc_user_frame` (`pmap.rs:490`, today's `UnmappedFrame`, made available in every build) or handed back by a user-leaf removal.<br>• `map_borrowed_region` takes `BorrowedFrames` minted only by the kernel buffer object that owns them (`syscall.rs:9709`'s `buffer.frames()`).<br>• No safe constructor exists from a raw PFN; the test-only `forge_for_test` is `unsafe` and gated on `neo-test`.<br>• A secret frame's token is held by its leaf while mapped, by its queue entry while queued, and consumed by `free_secret`.<br>So **no installer can hold a token for a frame that is secret, queued or free**. The check-before-set and clear-before-free windows relay 961 described need a second holder of the same frame, which ownership rules out.<br>**Second guard:** `map_user_locked` asserts the frame's `SECRET_FRAMES` bit is clear (`SecretFrame` in release builds too). The bit is cleared only inside `free_secret`, so it is set for the whole time the frame isn't the allocator's.<br>Production callers today: the ELF loader with fresh frames (`loader/elf.rs:245`, `:303`), two test helpers (`syscall.rs:3325`, `:4171`), and the Atrium buffer path. All of them can take tokens. |
| Protection change | `reflag_leaf_locked` (`pmap.rs:1060`) **keeps `SECRET_LEAF`**. `protect_user` checks the whole range before changing any leaf (`:1013`): execute on any secret page refuses the whole call (`EINVAL`) |
| Replace, single unmap | refused (§3.2, paths 3 and 4) |
| Fork, inherit | none exist; a debug assertion that only `map_secret_locked` creates `SECRET_LEAF` |
| Borrow, share, grant | refused by the bitmap check. `SYS_GRANT` moves capabilities, not pages (`syscall.rs:100`); there is no anonymous-share syscall |
| Swap, migrate, huge-page promotion or split, dump | none exist. The ledger row (§3.5) requires any future one to skip or refuse secret frames |
| DMA | no API pins a user page for a device. DMA buffers allocate their own backing (`kernel/src/drivers/block/dma.rs:70`, `:108`; the fenced arena for connectivity, `dma_arena.rs:21`). Arbitrary device DMA on a machine with no driven IOMMU is outside this guarantee (`docs/complexity-governance.md:85`) |
| Caller-requested byte copies (`SYS_WRITE`, IPC, a syscall given a pointer into the page) | allowed: the caller chose to transfer those bytes. The destinations are governed by their own contracts and are not secret (`syscall.rs:1822`, `ipc/mod.rs:916`) |
| Kernel reads through the HHDM | a stated limit (§7) |

### 3.5 The ledger, and its prerequisite

**The row (proposed I-19):**
> A frame that backs a secret page is never installed at a second mapping, never moved, swapped or dumped, and is
> zeroed before it can be reused, is never readable through any mapping while it holds secret bytes, and is
> drained by a clean shutdown; until its deferred zero completes it stays owned and charged by the kernel, and
> it is never mapped again. The kernel's HHDM alias of all RAM is the stated exception. Byte transfers the owning
> process requests are outside this row, and are governed by their own destinations.

**Its guards:** the incoming-alias refusal, the queue order, and the tests in §4.

**The prerequisite:** the ledger rule forbids an I-19 until the I-14…I-18 row prose is compressed
(`docs/complexity-governance.md:276-278`; Rule 2 at `:116`). So the build plan is:
1. **a consolidation rung first** that compresses those rows, PM-approved;
2. this rung, which adds I-19.
No row is consumed by this note.

## 4. The tests

**The freed-frame probe** (test feature `neo-test-secret-pages`):
- **Quarantine.** For a process marked for the test (armed **before** it exits), `secret-zero` puts its frames on a
  quarantine list instead of the free list, after the zero. Frames that bypass the queue go there too: the ordinary
  control page's frame on both free paths (`pmap.rs:985`, `:1579`). The quarantine keeps ownership until the probe
  releases it.
- **Generations.** Each run tags its quarantine entries with a test generation, so an earlier entry can't satisfy a
  later observation.
- **Probes:** `0xF0E SYS_TEST_SECRET_PFN(va)` returns the frame behind one of the caller's own pages.
  `0xF0F SYS_TEST_FRAME_ZERO(pfn, gen)` returns 1 if that quarantined frame reads all zero, 0 if not, and `-ENOENT`
  if it isn't in quarantine. **`ENOENT` is a failure, never a pass:** each recorded PFN must be positively found.
  Neither probe returns contents.
- **The scenario `secret_pages` (SMP=4):**
  1. A child maps a secret page and an ordinary page (`SYS_VM_MAP`), writes a canary to both, and reports both
     PFNs.
  2. It leaves in four runs:
     - (a) unmaps the secret page;
     - (b) exits;
     - (c) aborts (panic, no unwinding);
     - (d) is killed while a sibling is storing to the page in a loop.
  3. The parent waits for **retirement completion of this run's generation**: a counter that `secret-zero`
     increments as it puts each of the run's frames in quarantine. It waits until the counter equals the number of
     recorded PFNs, or a timeout expires, and a timeout is a failure. For runs (b)-(d) it first waits for actual
     `Pmap` destruction (survivors and peer pins can delay it), then for retirement. For run (a), retirement alone:
     the child stays alive until the probe is done, and then exits.
  4. **Pass:** every secret frame is found and reads zero.
  5. **Negative control:** the ordinary frame is found and still holds the canary in runs (b)-(d), which proves the
     probe sees stale bytes.
  - Run (d) doesn't claim that a live writer overlaps the teardown; §3.2a guard 3 says it can't.
- **Deterministic overlap legs**, following the CP-99 lock-held race (`ipc/mod.rs:986`):
  - **User copy:** a sibling is held inside a syscall copying into the secret page at its user address. The page
    is unmapped. The copy must take `EFAULT`, and the frame, once in quarantine, must read zero.
  - **IPC HHDM copy:** an IPC copy into the secret page holds `inner`. The unmap must wait (observed), and the
    frame must read zero after the copy and the zero.
  - In both: hold the writer, observe the boundary, then require the quarantine entry only after retirement, so a
    single early probe can't miss a late write.
- **The incoming-alias legs:**
  - **ownership, at build time:** a host test that the installers take only tokens, and a source check that
    `forge_for_test` is the only raw constructor and exists only under `neo-test`;
  - **the second guard, in every window,** with a forged token for a frame `F` (test only):
    - `F` live secret: `map_user(A, F)` in the same `Pmap` and in another, and `map_borrowed_region`, must each get
      `SecretFrame`;
    - **check-before-set:** a hook pauses the secret allocator between setting `F`'s bit and writing its leaf; a
      forged install of `F` in that window must be refused;
    - **queued, then zeroed but not yet freed:** `secret-zero` is paused before `free_secret`. A forged install must
      be refused (the bit is still set);
    - after `free_secret`: the frame is the allocator's. A forged install there is the general raw-frame bug class
      the tokens exist to prevent, so the leg checks that no safe path can reach it, not that the bit catches it;
  - after `F` is freed, an install of a freshly allocated frame must succeed.
- **The stalled worker and full capacity:**
  - `secret-zero` is held unscheduled (a test hook). Processes map secret pages and exit until the 1024-slot
    system cap is reached. The next `SYS_MAP_SECRET` must get `ENOMEM`; every exit before that must succeed, with
    no push ever refused.
  - The held frames stay owned, marked and charged (the account balance shows them).
  - When the worker resumes: every frame is zeroed into quarantine, the account returns to its starting balance,
    and all 1024 slots come back.
- **The shutdown drain:** a scripted power-off with queued frames and a held worker must log `remaining=0`, and the
  frames must read zero.
- **Refusals:**
  - execute on a secret page in a mixed range: `EINVAL`, and no leaf in the range changed;
  - sizes 0, 4095, 17 pages: `EINVAL`;
  - the 65th page: `ENOMEM`;
  - an injected allocation failure after 3 of 5 pages: `ENOMEM`, and the 3 published frames reach quarantine
    zeroed;
  - feature off: `ENOSYS`.
- **ACK latency (relay 953 item 5):**
  - CPU 0 unmaps 64 cold secret pages (with interrupts off, as the syscall runs) while CPU 1 sends a real shootdown
    to CPU 0. The send is **synchronised to the phase being measured**: a hook on CPU 0 signals "queueing started"
    (for the control build, "inline zero started"), and CPU 1 sends only then, so an early ACK can't make the control
    pass. The same is done for a 64-page ordinary unmap, and for teardown in the reaper.
  - Lock acquisition and contention on the queue lock are timed too, not only the push or pop body.
  - The test records the maximum ACK delay and the actual IF state at each point.
  - **Pass:** the secret unmap's ACK delay is within 10 µs of the ordinary unmap's.
  - **Negative control:** a test build that zeroes inline with interrupts off (`neo-test-secret-inline-zero-control`)
    must show the zero time in that delay. This proves the measurement sees it.
  - `secret-zero`'s own interrupts-off windows are measured too: each must be one push or pop, under 1 µs.
- **Host tests:** the size and cap checks, the reservation and partial-failure accounting, and the queue order as a
  pure model: a frame is zeroed only after its shootdown generation completed, and freed only after its zero.

## 5. Cost, in our units

- **Build:** a consolidation rung first (§3.5), then this rung:
  - the bit and the bitmap;
  - the syscall;
  - the four exits;
  - the install refusal;
  - the queue and the thread;
  - the probes;
  - the scenario.
  It touches the unmap, teardown and install ordering, so: the full tier (if `gate-plan` puts `mm/` in its
  full-alone set), a cross-family AAG lens on the queue and the shootdown order, and a core-memory review.
- **Run-time:**
  - for ordinary memory, a bit test on free and a bitmap load on install;
  - for secret pages, one queue push per page on the release path, and 4 KiB of zeroing per page on a thread with
    interrupts on;
  - for physical memory, the bitmap: 32 KiB per GiB.

## 6. Concurrency pitfalls consulted (`docs/concurrency-pitfalls.md`)

| Class | This change | Guard / discriminator |
|---|---|---|
| CP-37 (no shootdown or free under `inner`) | the queue push runs after `inner` is dropped and after the shootdown | the existing order; the host queue-order model |
| CP-60 (nothing freed while a root can be live; no allocator call under a panic-held lock) | queueing is after `assert_pml4_not_live` and outside the allocator closure; `secret-zero` frees with no other lock held | the existing assertions |
| CP-64 (a long IF=0 section on a shootdown-ready CPU) | no zeroing in IF=0 paths; one push per page | the ACK-latency leg and its inline-zero negative control |
| CP-73 (back-to-back IF=0 sections) | `secret-zero` zeroes with interrupts on between short pops | the window measurement in the latency leg |
| CP-81 (a service loop that spins when idle) | `secret-zero` parks on a wake token when empty | a spin counter in the test build: 0 while idle |
| CP-86, CP-95 (retire and force-kill reach every thread; kill completes at reap) | relied on for §3.2a guard 3 | the existing `threads_exit_group` and `kill_ready_in_kernel` legs; run (d) |
| CP-89 (a charge travels with its frame) | queue entries carry the charge; released after the free | the `mem_quota` account balance after run (b) |
| CP-99 (a copy holds a frame open across an unmap) | relied on for §3.2a guard 2 | the IPC overlap leg |

## 7. Not done, and why

- **Removing frames from the kernel's direct map** (Linux `secretmem`'s strongest property). The HHDM sits in
  huge-page-mapped RAM (`kernel/src/mm/mod.rs:585-589`), so splitting it per frame would need a larger design. The
  threat it covers is the kernel itself, outside ADR-075's boundary, which this design adopts.
- **Zeroing every free (`init_on_free`):** its cost lands on every free.
- **Physical capture, a debugger, VM snapshots:** out of scope, as in ADR-075.

## 8. Syscall numbers

Claimed by the PM in `PM-STATE.md` (2026-12-13), checked against every open branch:
- `0x60 SYS_MAP_SECRET`;
- `0x61 SYS_WIFI_JOIN` and `0x62 SYS_WIFI_STATUS` (the dongle note);
- `0x63-0x6F` reserved for this block.

Test-only:
- `0xF0E SYS_TEST_SECRET_PFN` and `0xF0F SYS_TEST_FRAME_ZERO`.
- `0xF0C` and `0xF0D` are Seat D's lineage and net-dial seams on open branches.

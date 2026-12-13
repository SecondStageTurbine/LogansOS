<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: secret pages — user memory the kernel zeroes on every way out

**Status:** design only, for a core-memory design read before any build. **Seat:** R. **Date:** 2026-12-13.
**Base:** `main` at `6c6004ba4`. **Asked by:** the PM (2026-12-13), taking `MAP_SECRET` rather than narrowing the
guarantee in the dongle note (`docs/DESIGN-2026-12-13-mt7601u-lenovo-lease.md`, revision 3 at `ed0e587eb`, §2.2-2.3,
branch `claude/ot131-mt7601u-lenovo-lease`). What that note needs from this rung is exactly its guarantee 3 for key
inventory item K1 (the PBKDF2 output) and the `SecretLine` buffer: those bytes, in this page, read zero once the
page's frames are freed, whichever way the WM exits. Its other copies (K2-K7, kernel-side) are that note's own
wipes, not this rung's. Wanted by the Wi-Fi Join card first; the vault (ADR-075) and the lock screen
(`userland/neo-init/src/desktop_session/lock.rs`) can use it too.
**Class:** memory-manager core (the unmap path, the address-space teardown, the frame allocator's free list). The
concurrency pitfall bank applies (§6); the AAG takes a cross-family lens.

## 1. The problem, on `main`

- A user region's frames are **zeroed when allocated** (`kernel/src/mm/pmap.rs:847`, `:910`) but **not when freed**:
  `FrameAllocator::free` (`kernel/src/mm/frame.rs:509`) puts the frame on the buddy free list, whose intrusive header
  overwrites only its first 16 bytes (`frame.rs:88-98`). Everything else the process wrote stays in the frame until
  someone allocates it again.
- A process's memory is freed in two places:
  - `Pmap::unmap_user_range` (`pmap.rs:~930-990`, used by `SYS_VM_UNMAP`): PTEs cleared under the guard, the
    guard dropped, one shootdown, then the frames freed (CP-37's order);
  - `Pmap::drop` (`pmap.rs:1517-1580`): pass 1 collects every reachable frame, a full shootdown, then pass 2 frees
    them. Process exit, a kill and a panicking process (`panic = abort` in userland, e.g. the WM at
    `userland/neo-init/src/main.rs:9277`) all end here.
  - A third: `map_user` freeing a **replaced** leaf after its shootdown (`pmap.rs:542-575`).
  - A fourth: `unmap_user` (`pmap.rs:710`) removes one leaf and hands its frame back to the caller, which frees it.
- So a password typed into a field that is wiped by `Drop` stays in a freed frame when the process dies without
  unwinding. That is the hole the dongle note's guarantee 3 needs closed.

**What exists that we don't need to add:** there is **no swap**, **no hibernation** (`SYS_POWER` has power-off and
restart only, `kernel/src/acpi/power_abi.rs:14-16`; sleep is a reserved right, never minted), **no core-dump writer**
(a kernel panic prints a message, never memory), **no fork** (`SYS_SPAWN` builds a new process from a module; a child
inherits no parent memory), and **no syscall that maps one process's anonymous pages into another**
(`SYS_INSPECT`, `sys_inspect_impl` at `syscall.rs:9241`, returns a snapshot, not memory; shared pixel buffers are
kernel-owned objects mapped as borrowed leaves, `pmap.rs:124`, `:1186-1200`). The design keeps it that way for
secret pages by rule (§3.4), not by hoping.

## 2. Prior art (the 2026-10-27 survey rule)

Read for principle only; no code is taken. Linux is GPL-2.0: never copied, only read for the design.

| Mechanism | What it does | Licence | Checked at | What we take |
|---|---|---|---|---|
| Linux `memfd_secret(2)` (`mm/secretmem.c`) | Pages are removed from the kernel's direct map while in use (`:142`), the mapping is marked not-dumpable (`VMA_DONTDUMP_BIT`, `:207`), migration is refused (`:225-229`), and on free the page is put back in the direct map and **zeroed** (`secretmem_free_folio`, `:229-233`). Only shared mappings (`:204-205`); off unless enabled (`:327`) | GPL-2.0 (file SPDX) | `torvalds/linux` `09a36f3815fa` (2026-12-12), raw | **Zero on free, inside the free path itself**; refuse what could move or copy the page; default off. Not taken: removal from the direct map (§7) |
| Linux `MADV_DONTDUMP` / `MADV_WIPEONFORK` / `MADV_DONTFORK` (`include/uapi/asm-generic/mman-common.h:54`, `:65`, `:69`) | Per-mapping advice: no core dump; a fork child gets zeros; not inherited | GPL-2.0 WITH Linux-syscall-note (uapi) | same | **Per-mapping rules for every copy path**; we have no fork and no dumps, so the rules become "refuse" |
| Linux `init_on_free` (`mm/page_alloc.c:1318`) | Boot option: zero **every** page on free | GPL-2.0 | same | Rejected as our default: the cost lands on every free; a per-page flag costs only secret pages |
| OpenBSD `MAP_CONCEAL` (`sys/sys/mman.h:63`, `sys/uvm/uvm_mmap.c:1021`, `:1131`) | An `mmap` flag: the mapping is omitted from core dumps | BSD (file header) | `openbsd/src` clone head `0e4e76f4286b` (2026-12-13) | **An mmap-time flag, set by the owner, no privilege needed** |
| FreeBSD `MAP_NOCORE` / `MADV_NOCORE` (`sys/sys/mman.h:104`, `:167`) | Exclude pages from core files | BSD-3-Clause (SPDX) | `freebsd/freebsd-src` clone head `fc71b89d21ee` (2026-12-13) | Same lesson as OpenBSD |
| libsodium `sodium_malloc` | Guard pages, `mlock`, and a canary around secret allocations; zeroed on `sodium_free` | ISC (recalled; **not checked here**) | not checked | Guard pages are already ours (`SYS_VM_MAP`'s `guard`); `mlock` is moot with no swap |

## 3. The design

### 3.1 The flag, and who may set it

- A page-table **software bit**, `SECRET_LEAF = PageTableFlags::BIT_10` (`BIT_9` is `BORROWED_LEAF`, `pmap.rs:124`;
  `BIT_10` and `BIT_11` are free on `main`). It lives in the leaf PTE, so every path that already reads a leaf (to
  free it, to replace it, to protect it) can see it without a side table.
- It is set **only at creation**, by a new syscall `SYS_MAP_SECRET(size) -> va` (number proposed in §8): fresh,
  zeroed, `USER_DATA_RW` (read, write, NX) pages with a guard page below, like `SYS_VM_MAP`'s guarded form
  (`syscall.rs:8511-8531`), with `SECRET_LEAF` on every leaf.
- **Who may call it:** any process, for itself. It only restricts the caller's own memory and costs only its own
  quota, so it needs no capability (as OpenBSD's `MAP_CONCEAL`). Bounded: `size` from 1 page to 16 pages per call
  and at most 64 secret pages per process (a counter in the `Pmap`), refused with `ENOMEM` beyond; charged to the
  process's memory account under `mem-quota` like any region.
- It can't be cleared: no syscall turns `SECRET_LEAF` off. Unmapping is the only way out, and that zeroes.

### 3.2 Where the zeroing happens

The rule for every free path: **clear the PTE → drop the guard → shoot down → zero → free.**
- Zeroing **after** the shootdown, because until every CPU has dropped its cached translation, a thread of the same
  process still running on another CPU can write through a stale TLB entry; a zero before that could be followed by
  a fresh write of secret bytes. After the shootdown no CPU maps the frame.
- Zeroing **before** the free, because once the frame is on the free list another CPU can allocate it.
- The zero writes through the HHDM mapping of the frame (the kernel owns it; it is no longer mapped in user space),
  4 KiB of `core::ptr::write_bytes` followed by a `compiler_fence(SeqCst)` so the stores can't be elided or sunk
  past the free. Outside the `Pmap` guard and outside `FRAME_ALLOC`, like the shootdown (CP-37, CP-60).

Per path:
1. **`unmap_user_range`:** `unmap_user_locked` already returns each leaf's frame; it also returns whether the leaf
   carried `SECRET_LEAF`. Secret frames are collected into the same `to_free` list with a mark; after
   `pte_write_fence_and_shootdown` and before the free loop, marked frames are zeroed.
2. **`Pmap::drop`:** pass 1's walker (`collect_pdpt` and below) records which collected leaves carried
   `SECRET_LEAF`; after the teardown shootdown (`pmap.rs:1572`) and before pass 2, those frames are zeroed. A
   borrowed leaf is never collected for freeing today (`pmap.rs:963-965`); a borrowed leaf can't be secret (§3.4).
3. **`map_user` replacing a leaf:** a secret leaf can't be replaced. `map_user_locked` refuses a target whose
   current leaf carries `SECRET_LEAF` (`PmapError::SecretLeaf`), so this path never frees a secret frame.
4. **`unmap_user` (one leaf, frame returned to the caller):** refuses a secret leaf with `PmapError::SecretLeaf`.
   A secret page leaves only through `unmap_user_range` or the teardown, the two paths that zero it.

**IF state and cost.** `Pmap::drop` can run late in process reaping; the zero pass adds at most 64 × 4 KiB per
process (256 KiB of stores), bounded by the per-process cap. It runs where the shootdown already runs, outside both
locks; no new lock is taken (§6).

### 3.2a Writers after the zero, and the interrupts-off cost (asked for relay 953)

**Can anything write the frame after the zero?** Every writer, by route:
- **A thread of the process, on another CPU, in user mode.** The PTE is cleared before the shootdown; the shootdown
  flushes that CPU's TLB, so its next store to the page faults. Its stores *before* the IPI: x86 is TSO, so the
  stores that CPU issued before taking the interrupt become globally visible before its acknowledgement store, and
  the initiator zeroes only after it has seen every acknowledgement. No such store can land after the zero.
- **A kernel copy through the user address** (`kernel/src/arch/x86_64/user_copy.rs`, one `rep movsb` through the
  process's own page tables). `rep movsb` is interruptible between iterations; after the shootdown its next
  iteration re-walks the cleared PTE and faults, and the fault-tolerant copy returns `EFAULT`. Nothing lands after
  the zero.
- **A kernel copy through the frame's HHDM address**: IPC into a peer (`kernel/src/ipc/mod.rs:941-971`, via
  `Pmap::with_user_frame`, `pmap.rs:1371`) and `Pmap::write_user_bytes` (`:1117`). Both hold the target `Pmap`'s
  `inner` lock for the whole copy; `unmap_user_range` clears PTEs under that same lock (`:943`), so such a copy has
  finished before the PTE is cleared, and a later one finds no translation. `Pmap::drop` can't overlap either: the
  copier holds a reference to the `Pmap`. (The existing `user_copy_fault` race test, `ipc/mod.rs:1000-1058`, already
  proves the unmap waits for a copy holding a frame open.)
- **The new design adds no route that writes a user frame without one of those two disciplines,** and §3.4 forbids
  DMA, sharing and borrowing for secret frames. A test-build assertion in `with_user_frame` and `write_user_bytes`
  checks the `Pmap` lock is held when they write.
- **The test:** §4's SMP=4 run has a sibling thread storing to the secret page in a loop, and a second sibling in a
  syscall whose kernel copy targets the page, while the page is unmapped or the process killed; the frame must read
  zero.

**The interrupts-off cost.** Syscall bodies run with interrupts off unless they opt in (`SYSCALL` masks IF), so
`SYS_VM_UNMAP` zeroes with interrupts off; `Pmap::drop`'s context varies.
- **Bound:** at most 64 secret pages per process (§3.1), so at most 256 KiB of stores per unmap or teardown. At the
  memory bandwidth of the slowest target here (the Lenovo's A8-6410, assume ≥ 4 GB/s for plain stores) that is
  ≤ ~64 µs, once per process lifetime at most. The same paths already wait on a cross-CPU shootdown, whose timeout
  is 500 M cycles.
- **Measured, not assumed:** the test build records TSC cycles around the zero pass and prints the maximum per run
  (`secret-pages: zero max_cycles=N pages=P`), on QEMU and on any bare-metal run that carries the feature.
- **The fallback, if a measurement exceeds 100 µs** (the PM's call): a deferred zero. Secret frames go, still owned
  and not freed, onto a per-CPU queue that a kernel thread zeroes with interrupts on and only then frees. That
  keeps "zero before free" and moves the cost out of the IF-off window, at the price of delayed reuse and one more
  thread. Not built first, because the inline bound is small and the deferred path adds a lifetime to reason about.

### 3.3 Off mode

Feature `secret-pages`, off by default. Off: `SYS_MAP_SECRET` is `ENOSYS` in the kernel and libneo, `SECRET_LEAF` is
never set, and the free paths compile the mark-and-zero step and the refusals out entirely. **Off ≡ today, bit for bit**, checked
with the recipe's section comparison at image A's settings (the method used for OT-132 and the Wi-Fi switch-over:
`.text`, `.rodata` and `.requests` identical; `.data` only panic line numbers). On: the extra work on a non-secret
free is one bit test on a leaf the walker already holds.

### 3.4 Every other way a page could leave, and the rule for each

| Path | Today | Rule for a secret page |
|---|---|---|
| Fork / inherit | none (`SYS_SPAWN` builds from a module) | stays none; any future fork or inherit path refuses or zeroes secret leaves, enforced by a debug assertion in `map_user_locked` that a `SECRET_LEAF` is only ever created by `SYS_MAP_SECRET` |
| Share / grant / borrow into another process | no syscall maps anonymous user pages across processes; `SYS_GRANT` moves capabilities, not pages; borrowed leaves are kernel-owned frames | refused: `map_borrowed_region` (`pmap.rs:1201`) and any future sharing path take only kernel-owned frames; a check that a frame being borrowed is not a secret frame is added (a per-frame mark set by `SYS_MAP_SECRET`, cleared at the zero) |
| Protection change | `SYS_VM_PROTECT` (`protect_user`, `pmap.rs:~998`) | read-only and read-write allowed; **execute refused** (`EINVAL`), even read-only-exec; the bit is preserved |
| Remap / replace | `map_user` replacing a leaf | refused (§3.2, path 3) |
| Swap, hibernate, migrate | none | stays none; a future swap or migration path must skip secret frames (the Linux `secretmem` rule, `:225-229`); written into the ledger row (§5) so the rule can't be forgotten |
| Core dump, crash collector | none; a panic prints a message, never memory | stays none for secret pages: a future dump writer must omit secret leaves (OpenBSD `MAP_CONCEAL`'s rule) |
| Kernel reads via user copy | a syscall the process itself makes, with a pointer into its own secret page (the Wi-Fi join's PMK) | allowed: the process chose to hand the bytes to that syscall; that syscall's own contract governs the copy (the TLS key-install precedent, `syscall.rs:6294`) |
| Kernel reads via the HHDM | the kernel can read any frame through its direct map | **not prevented** (§7): a stated limit, as in ADR-075's threat boundary |
| DMA | user pages are never handed to devices on `main` | a secret page must never be a DMA target; the fenced arena allocates its own frames, so no path exists; asserted where a user page could be pinned for I/O, if one is ever added |

### 3.5 The ledger

A secret page is a new cross-cutting rule, so it gets an invariant row (complexity governance rule 2): *"A frame that
held a `SECRET_LEAF` mapping is zeroed after its last translation is shot down and before it returns to the
allocator; no path copies, shares, swaps, dumps or DMAs it."* Its guard is the test in §4 and the debug assertions
above. It costs one row; the ledger's page budget is checked by the consolidation, not here.

## 4. The test: reading the freed frame

The hard part is that a frame read after it is freed might already have been reallocated, and allocation zeroes it,
so a naive probe passes even if our zero never ran. The test removes that vacuous pass:

- **Quarantine (test feature only, `neo-test-secret-pages`).** Frames freed by a process marked for the test go to a
  small quarantine list instead of the buddy free list, so nothing can reallocate them and the buddy header doesn't
  touch them. The probe reads them there; the test releases them to the allocator at the end.
- **Two test-only syscalls** in the test-only range: `SYS_TEST_SECRET_PFN(va) -> pfn` (the frame behind one of the
  caller's own pages, test builds only) and `SYS_TEST_FRAME_ZERO(pfn) -> 0 | 1 | -ENOENT` (1 if the quarantined
  frame reads all zero; `-ENOENT` if that frame isn't in quarantine). Neither returns frame contents.
- **The scenario, `secret_pages`:**
  1. A child process maps a secret page and an ordinary page (`SYS_VM_MAP`), writes a canary to both, reports both
     PFNs, and then (a) unmaps the secret page, (b) exits normally, (c) panics (abort, no unwinding), (d) is
     killed: four runs.
  2. The parent asks `SYS_TEST_FRAME_ZERO` for each PFN.
  3. **Pass:** every secret frame reads zero in all four runs. **Negative control:** the ordinary page's frame does
     **not** read zero in runs (b)-(d) (it still holds the canary), which proves the probe can see stale bytes and
     the secret result isn't vacuous.
  4. Refusals: `SYS_VM_PROTECT` to execute on a secret page is `EINVAL`; a 17-page request and the 65th page are
     `ENOMEM`; feature off is `ENOSYS`.
- **Host tests:** the per-process cap and size checks as a pure function; the zero routine's ordering is asserted
  structurally (a test-build counter that the zero for a frame runs after the shootdown generation that covered it
  and before its free).
- The scenario runs at SMP=4 so a sibling thread on another CPU is still writing to the secret page while the
  process is killed: the zero must come after the shootdown, and the probe would catch a late write (the page
  would not read zero).

## 5. Cost, in our units

- **Build:** one rung (the flag, the syscall, the four free paths, the quarantine probe, the scenario). Not SMP-core
  (no scheduler, wait-queue or lock-order change), but it touches the unmap and teardown ordering, so the AAG takes a
  cross-family lens on the shootdown-then-zero ordering, and the gate is the full tier (the memory manager is in
  `gate-plan`'s full-alone set if it touches `mm/`).
- **Run-time:** zero for non-secret memory beyond one bit test per freed leaf; 4 KiB of stores per secret page freed.
- **Dependents:** the dongle note's B (the Join card), and later the vault and the lock screen, which can move their
  password buffers onto secret pages.

## 6. Concurrency pitfalls consulted (`docs/concurrency-pitfalls.md`)

| Class | This change | Guard / discriminator |
|---|---|---|
| CP-37 (no shootdown or free under the `Pmap` guard) | the zero runs after the guard is dropped and after the shootdown | the same structure as today's free; the test-build ordering counter |
| CP-60 (nothing freed while a PML4 can be live; no allocator call under a panic-held lock) | the zero is outside `FRAME_ALLOC` and after `assert_pml4_not_live` | unchanged assertions; zeroing takes no lock |
| Stale TLB write after teardown | zero ordered after the shootdown | the SMP=4 sibling-writer run in §4 |
| Interrupts-off cost | bounded: 64 pages per process | the per-process cap |

## 7. Not done, and why

- **Removal from the kernel's direct map (Linux `secretmem`'s strongest property).** It protects against a kernel
  bug that reads arbitrary physical memory. Our HHDM sits in huge-page-mapped RAM (`kernel/src/mm/mod.rs:585-589`); removing single 4 KiB frames means splitting
  them and a global shootdown per secret page. That's a larger change with its own design read; the threat it covers
  is the kernel itself, outside ADR-075's stated boundary, which this design adopts.
- **Zeroing on free for all memory (`init_on_free`).** The cost lands on every free; a per-page opt-in covers the
  secrets we know about.
- **Physical capture, a debugger, VM snapshots:** out of scope, as in ADR-075.

## 8. Syscall numbers

`docs/SDK-ABI.md`'s range table on `main` shows **`0x56–0xFF` reserved and empty** (and `30–0x3F` reserved for base
extensions). I scanned `main`'s `syscall.rs` for every `SYS_*` constant: nothing in `0x56`–`0xFF`. I did **not** scan
open branches; the PM's claim in `PM-STATE.md` settles that.

**The block: `0x60–0x6F`, "secret memory and Wi-Fi join"** (claimed, below):

| Number | Syscall | Feature |
|---|---|---|
| `0x60` | `SYS_MAP_SECRET(size)` | `secret-pages` |
| `0x61` | `SYS_WIFI_JOIN(ssid_ptr, ssid_len, key_ptr, key_len, flags)` | the dongle image's Wi-Fi feature |
| `0x62` | `SYS_WIFI_STATUS(out_ptr, out_len)` | same |
| `0x63–0x6F` | reserved for this block | — |

**Test-only:** `0xF0E SYS_TEST_SECRET_PFN` and `0xF0F SYS_TEST_FRAME_ZERO`, never shipping. (`0xF0C` and `0xF0D`,
first proposed, are taken on Seat D's open branches: the lineage and net-dial seams.)

**Claimed by the PM in `PM-STATE.md` (2026-12-13), checked against every open branch:** `0x60`-`0x62` as above,
`0x63`-`0x6F` reserved for this block, and the two test probes `0xF0E`, `0xF0F`.

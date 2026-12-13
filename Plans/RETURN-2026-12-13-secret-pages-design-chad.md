<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 953 — secret-pages design read

**Reviewer:** Chad. **Date:** 2026-12-13. **Verdict: FAIL / revise the design before build.**

Read Seat R's `docs/DESIGN-2026-12-13-secret-pages.md` at **42cedfb56**, on
`claude/ot131-secret-pages`, against its stated main base **6c6004ba4**. This is a
design review, not an implementation review: PASS below accepts a specified
contract or a verified main fact, and does not claim the feature exists.
The RETURN branch starts at fetched `origin/main` **6020c71e5**. A path-scoped
diff confirmed that the cited memory, scheduler, IPC, x86 syscall/user-copy,
pitfall-bank, ABI and complexity-governance files did not change between those
two main revisions. All main `file:line` references below therefore apply to
the stated base as well as fetched main.

The substantive open items are incoming-frame alias prevention (4), an IF-state
and latency discriminator (5), and the invariant/survey corrections (8). The
main teardown lifetime rules already prevent a live sibling from racing
`Pmap::drop`; do not invent an early teardown to solve that case.

## 1. Main facts — PASS, with scope corrections

**Design §1.** Anonymous allocations zero each frame before publishing its
leaf: `kernel/src/mm/pmap.rs:847` and `:910`. ELF pages and the initial stack
also zero before mapping (`kernel/src/loader/elf.rs:219`, `:300`). This is
allocation-site policy, not a promise that the raw buddy allocator returns
zeroed frames: `alloc_user_frame` hands out a raw frame at
`kernel/src/mm/pmap.rs:502`. Free does not scrub data
(`kernel/src/mm/frame.rs:509`); the intrusive header occupies the first 16
bytes (`:84`). A canary outside that header survives ordinary free.

The four named classes cover removal/ownership transfer of **already mapped,
owned 4 KiB user leaves**:

- Range removal clears under `inner`, drops it, shoots down, then frees
  (`kernel/src/mm/pmap.rs:943`, `:966`, `:972`, `:979`, `:985`).
- Address-space destruction collects and frees through `collect_pdpt`,
  `collect_pd`, `collect_pt` and the final free loop
  (`kernel/src/mm/pmap.rs:1556`, `:1573`, `:1577`, `:1665`, `:1684`, `:1702`).
- Replacement captures/frees an old owned frame **under `mem-quota`**
  (`kernel/src/mm/pmap.rs:556`, `:570`). Without that feature `map_user` can
  overwrite a leaf but does not free the displaced frame. Qualify §1's wording.
- Single unmap clears, shoots down and returns ownership
  (`kernel/src/mm/pmap.rs:710`, `:715`, `:721`, `:736`).

There is also `UnmappedFrame::drop` (`kernel/src/mm/pmap.rs:1503`): it frees an
allocated frame never committed to the tables, not a fifth exit for a populated
secret leaf. New secret allocation rollback must distinguish unpublished frames
from any published prefix. Borrowed-region unmap uses the same locked leaf
removal helper and releases object pins; borrowed leaves do not transfer frame
ownership (`kernel/src/mm/pmap.rs:1281`, `:1304`).

Checked the syscall inventory and memory/loader paths: no anonymous-page swap,
hibernation, process-memory dump writer, process fork or syscall sharing a
process's anonymous backing frames was found. `SYS_POWER` accepts only power-off
and restart (`kernel/src/acpi/power_abi.rs:45`); sleep is reserved (`:21`).
Spawn builds a fresh Pmap from ELF and inherits handles, not a memory image
(`kernel/src/sched/process.rs:4799`, `:4828`). Inspect produces a structured
snapshot (`kernel/src/arch/x86_64/syscall.rs:9241`, `:9266`). Kernel panic handlers
report panic information (`kernel/src/panic.rs:27`, `:87`), not a process-memory
dump. Userland's aborting panic handler calls exit directly
(`userland/neo-init/src/main.rs:9277`). Tensor residency/migration and parallel compute “fork” terminology do not
implement anonymous-user-memory swapping or process fork.

## 2. Flag, creation, authority and accounting — PASS as a design contract

**Design §3.1, §3.4, §8.** `BIT_9` is the borrowed marker
(`kernel/src/mm/pmap.rs:124`); a source search found no `BIT_10` or `BIT_11` PTE
use. `BIT_10` is available as proposed. The existing RW bundle is user,
present, writable and NX (`kernel/src/mm/pmap.rs:108`); guarded allocation
reserves an unmapped page below the returned address (`:884`). Existing VM-map
parsing accepts protection bits, not arbitrary software PTE bits
(`kernel/src/arch/x86_64/syscall.rs:8489`, `:8511`).

Creation-only marking, fixed zeroed RW/NX leaves, a lower guard, 1–16 pages per
call, 64 per process, and no syscall clearing the marker are all explicit.
Allowing an unprivileged process to restrict its own memory is acceptable:
ordinary anonymous allocation already needs no capability
(`kernel/src/arch/x86_64/syscall.rs:8466`). Keep the same memory-account charge;
the secret-page ceiling is an additional bound, not a substitute for I-18.
Charge both owned leaves and necessary page-table frames through the existing
ledger (`kernel/src/mm/pmap.rs:195`, `:490`, `:673`), releasing charges after
frames return (`:987`, `:1587`). The guard has no backing frame to charge.

Implementation notes, not demonstrated failures: reserve/check the secret count
under Pmap mutation serialization, account a partially published allocation,
and specify when retiring pages stop counting. A sibling must not refill a
64-page allowance while those pages still await zero/free. Define the size
unit and treatment of zero/non-page-aligned bytes explicitly. Main's guarded
allocator can leave a published prefix on allocation failure
(`kernel/src/mm/pmap.rs:899`, `:914`); do not lose its secret count/mark.

The proposed `0x60–0x6F` block is empty on the reviewed main
(`docs/SDK-ABI.md:551`); `0xF0B` is already used
(`kernel/src/arch/x86_64/syscall.rs:540`). `0xF0C/D` are available there. The
PM's cross-branch number reservation remains a proposal, not verified here.

## 3. Zeroing order and concurrent writers — PASS for the two intended exits

Overall closure depends on item 4.

**Design §3.2, §6.** Clear → unlock → completed shootdown → zero through HHDM
→ allocator publication is the correct range-unmap order. Main supplies the
PTE publication fence (`kernel/src/mm/pmap.rs:1648`), local invalidation and
remote ACK wait (`kernel/src/mm/tlb_shootdown.rs:245`, `:262`, `:264`), and
remote invalidation before release-ACK (`:362`); the sender observes ACKs with
Acquire (`:400`). The zero must complete before the call that makes the frame
allocatable. The proposed non-elidable zero and compiler fence belong before
that call, outside `inner` and `FRAME_ALLOC`, as specified.

The proof needs these **three separate main guards**, not §3.2's blanket
“After the shootdown no CPU maps the frame”:

1. A sibling writing at a user VA may write before invalidation. Once the PTE
   is cleared and every relevant CPU has invalidated, it cannot refill that
   translation; another access faults. A syscall copying at a live user VA
   uses the same translation and the registered `rep movsb` fixup
   (`kernel/src/arch/x86_64/syscall.rs:1759`,
   `kernel/src/arch/x86_64/user_copy.rs:34`, `:92`). Its prefix precedes the
   completed invalidation; its remaining access faults instead of writing a
   freed frame. An IF-off copy can delay the ACK; zeroing cannot start until
   the shootdown actually completes. This is not permission to ignore timeout.
2. A remote kernel IPC copy uses an HHDM alias that is **not revoked by that
   user-TLB flush**. Main keeps the peer's `inner` lock from translation through
   the complete per-page copy (`kernel/src/mm/pmap.rs:1365`, `:1371`,
   `kernel/src/ipc/mod.rs:939`, `:951`, `:963`, `:970`). An unmapper waits for
   that copy before clearing; a later copy finds the leaf absent.
   `write_user_bytes` similarly holds `inner` across validation and HHDM writes
   (`kernel/src/mm/pmap.rs:1117`, `:1144`). Thus these copy-in/copy-out paths
   cannot retain an unprotected pointer and write after the zero.
3. **Drop does not clear PTEs.** Its first pass is read-only
   (`kernel/src/mm/pmap.rs:1539`), and invalidation alone would permit a live
   thread to refill from those PTEs. Instead each schedulable user thread owns
   `Arc<Pmap>` (`kernel/src/sched/thread.rs:99`), released at off-CPU reap
   (`:258`, `:263`); the process teardown is last-thread gated
   (`kernel/src/sched/process.rs:5160`, `:5198`, `:5219`). Drop checks every
   CPU's active root before freeing (`kernel/src/mm/pmap.rs:1453`, `:1466`,
   `:1536`). During kill, ring-0 survivors finish at a syscall boundary and
   kill completion waits for reap (`kernel/src/sched/process.rs:6384`,
   `:6398`); merely removing the process registry entry is insufficient.
   Therefore a sibling writing when kill starts delays destruction, rather
   than writing concurrently with the Drop zero pass. Peer IPC references also
   keep the Pmap alive. Cite these facts and CP-86/CP-95 in the revised note.

The HHDM continues to map RAM; main's lifetime and lock discipline prevents
legitimate writers after removal. A test must preserve that distinction.
No reallocating CPU sees the old bytes through the two intended exits if the
frame stays exclusively owned until the zero completes. Item 4 identifies the
missing enforcement of that exclusivity at another mapping API.

## 4. Other exits, copies and aliases — FAIL: incoming-frame alias is unchecked

**Design §3.2 paths 3–4, §3.4, §7.** Refusing a secret **destination leaf** on
replacement and on single unmap is specified. Refusing execution and preserving
the secret bit on RO/RW protect is also specified; the implementation must
change `reflag_leaf_locked`, which currently rebuilds the entry from supplied
flags (`kernel/src/mm/pmap.rs:1060`). Preflight a mixed protect range before
changing any leaf (`:1013`) so an executable request cannot partly succeed.

However `map_user` accepts a raw **incoming frame** and ordinary flags at
`kernel/src/mm/pmap.rs:542`; `map_user_locked` installs them at `:696` without
requiring a fresh/exclusively owned frame. Checking only the target's old
SECRET bit does not prevent a fresh unmarked alias. The proposed assertion
that only the new syscall *creates SECRET leaves* is satisfied by an alias
whose flags omit SECRET. The proposed per-frame mark is checked for borrowing,
but no such incoming-frame check is specified for this mapper.

**Concrete API-level sequence:** create secret VA S backed by F; call
`map_user(A, F, USER_DATA_RW)` on a fresh A (in the same or another Pmap); unmap
S; complete its shootdown and zero F; a CPU using A writes F; F is returned to
the allocator with those bytes, or an ordinary A teardown later frees F without
the secret marker. A flush does not remove A's still-present PTE. This is a
missing kernel-API refusal, **not a claim that a current user syscall accepts
an arbitrary PFN**. Existing production loader callers use freshly allocated
frames (`kernel/src/loader/elf.rs:245`, `:303`); no current production caller
was found supplying an anonymous frame from another Pmap. The API nevertheless
exists and must be included in the design's claimed no-alias guard.

**Required correction:** check source ownership/secret-frame metadata at every
generic frame-install entry, with an explicit authorized creation path for the
secret allocator. Specify synchronization and lifetime of that metadata through
zero and allocator publication. Keep a secret frame from being reinstalled as
an ordinary or borrowed leaf. Exercise a fresh-destination alias refusal, not
only replacement of S.

Other paths checked:

- `map_borrowed_region` accepts raw frame slices and object pins, installs
  `BORROWED_LEAF` at a fresh cursor (`kernel/src/mm/pmap.rs:1201`, `:1259`). Its
  proposed per-frame refusal is necessary. Current buffer-map callers take
  frames from a kernel buffer object (`kernel/src/arch/x86_64/syscall.rs:9709`).
  Grant transfers capability authority (`:100`); it is not an anonymous-page
  grant. There is no general anonymous-share/remap syscall.
- Teardown's `collect_pdpt/pd/pt` helpers must propagate the secret mark before
  PTE storage is discarded (`kernel/src/mm/pmap.rs:1665`, `:1684`, `:1702`).
  PDPT/PD huge-leaf branches exist (`:1673`, `:1691`), but current user allocation
  installs only 4 KiB leaves (`:645`); no user promotion/split/migration path was
  found. State secret huge leaves are forbidden; do not interpret a future huge
  leaf as just one 4 KiB zero. Kernel MMIO mapping/huge-page handling is separate
  (`kernel/src/mm/mod.rs:574`, `:590`).
- Main explicitly **copies** user bytes through syscalls and IPC
  (`kernel/src/arch/x86_64/syscall.rs:1822`, `kernel/src/ipc/mod.rs:916`). These
  are authorized byte copies, not physical sharing, and §3.4 permits them.
  Their destinations are not automatically secret. Kernel HHDM reads and copies
  that the process requests remain a stated threat-boundary limit.
- No user-page pin-to-device API was found. DMA buffers allocate their own
  backing (`kernel/src/drivers/block/dma.rs:70`, `:108`). The connectivity arena
  is not the explanation for **every** device: its own module excludes older
  GPU/NVMe/AHCI/virtio callers (`kernel/src/drivers/dma_arena.rs:21`). Their
  independent DMA-buffer ownership also avoids user secret frames. This does
  not promise protection from arbitrary device DMA where no driven IOMMU exists
  (`docs/complexity-governance.md:85`).

## 5. Interrupt and lock cost — FAIL: bytes bounded, ACK latency unguarded

**Design §3.2 “IF state and cost”, §5, §6.** PASS for explicitly putting the
additional 0–64 page zero pass outside `inner` and `FRAME_ALLOC`. Main's range
free loop is outside the former (`kernel/src/mm/pmap.rs:972`, `:984`); Drop's
zero insertion must precede the allocator closure (`:1577`). It must not be
slid inside that closure while implementing the mark loop.

FAIL for treating 256 KiB as a sufficient IF-off discriminator. Releasing an
IRQ-safe guard restores the caller's state; a syscall enters with IF masked
(`kernel/src/arch/x86_64/syscall.rs:717`). Even shootdown-lock contention restores
the old IF before returning (`kernel/src/mm/tlb_shootdown.rs:275`). Thus
“outside locks” does not establish “interruptible.” CP-64 explicitly requires
ACK service within the shootdown deadline (`docs/concurrency-pitfalls.md:3057`);
CP-73 warns against empty interrupt windows (`:3493`). The proposed pitfall row
names only a page cap, with no timing bound, IF policy or discriminator.

**Concrete stress schedule to add:** CPU 0 enters unmap at IF=0 and zeroes 64
cold secret pages; CPU 1 sends a real shootdown at CPU 0 just after the zero
pass starts. Measure maximum ACK delay and the actual IF state for unmap and
reaper teardown. If that ready CPU fails to service it within 50 ms, the sender
panics (`kernel/src/mm/tlb_shootdown.rs:393`, `:420`). I have **not** measured or
claimed that 256 KiB actually takes 50 ms; the failure is the missing guard and
acceptance test for this banked class. Specify a justified latency budget and a
negative discriminator, or a sound interruptible batching policy with frame
ownership/force-kill protection retained across any preemption. Do not add an
IF-on window under an enclosing lock. Keep CP-37/CP-60 guards and account for
the existing allocator free loop separately from the new zero cost.

## 6. Feature off and ordinary frees — PASS as an unbuilt contract

**Design §3.3, §5, §8.** Off-mode ENOSYS agrees with the existing unmatched
dispatch (`kernel/src/arch/x86_64/syscall.rs:1570`). All new state, branches,
refusals and marking must be cfg-elided, not just the zero itself. Ordinary
on-mode freeing can use one bit test on an already-read leaf
(`kernel/src/mm/pmap.rs:766`, `:1705`); frame collection and the new per-frame
metadata must not impose an additional ordinary-free lookup/lock. Mapping-side
checks from item 4 need their cost described separately.

The stated section-comparison recipe is appropriate; no binaries were built or
compared in this docs-only read. Off ≡ today is an acceptance requirement, not a
result. Also specify the feature relationship: VM unmap/protect currently exist
only under `browser-runtime` (`kernel/src/arch/x86_64/syscall.rs:1169`, `:1171`,
`:1173`), and Image A omits that feature (`docs/SDK-ABI.md:131`). A product with
only `secret-pages` added has no existing user unmap syscall. Decide whether the
new feature exposes the needed unmap arm or documents exit-only release there;
do not silently imply the present product already supports it.

## 7. Freed-frame test — PASS in design; concurrency coverage needs precision

**Design §4.** Quarantining before buddy insertion, preventing reallocation, and
probing only PFN plus all-zero status avoids both allocation-zero and buddy-header
vacuity (`kernel/src/mm/frame.rs:84`, `:509`, `kernel/src/mm/pmap.rs:847`). The
PFN probe is caller-owned-page-only; the zero probe is quarantine-only; neither
returns contents. The four exits are named: explicit unmap, normal exit,
panic/abort and kill with a sibling writer. The ordinary-page negative control
in exit/abort/kill is explicitly required and would detect a probe that always
reports zero. Refusal and cap tests are specified too.

For implementation, arm quarantine before the exit and intercept both range
and Drop return paths (`kernel/src/mm/pmap.rs:985`, `:1579`), retaining frame
ownership until probe/release. Require positive confirmation that each recorded
PFN reached quarantine; ENOENT is not success. Wait for actual Pmap destruction,
not just kill initiation: surviving threads and peer pins can delay it (item 3).
Use unique PFNs per run or a test generation so an earlier entry cannot satisfy
a later observation.

The sibling can be writing **when kill starts**, but main must stop it before
Drop (item 3). Do not describe that run as proving a live writer overlaps Drop's
zero. A deterministic unmap/user-copy and IPC-HHDM-copy overlap, following the
existing CP-99 lock-held race (`kernel/src/ipc/mod.rs:986`), would test the
distinct protections. Hold the writer before retirement, observe the boundary,
then require quarantine publication after retirement; a single immediate probe
alone cannot exclude a delayed late write. These are test-strengthening notes,
not a reported run or proof of an existing failure.

## 8. Ledger, pitfall table and prior art — FAIL, corrections required

**Design §3.5, §4, §5, §6; prior art §2.** The new invariant and a same-build
quarantine/order test guard are present in the proposal. The CP-37/CP-60 table
exists and preserves their no-guard-held-shootdown/no-live-root-free discipline
(`kernel/src/mm/pmap.rs:1626`, `:1536`). Add the copy lifetime and CP-64/CP-73
coverage identified above; table presence alone is not closure.

**Ledger wording FAIL:** “no path copies ... it” contradicts §3.4's permitted
user-copy path. **Concrete input:** a process passes its secret page to
`SYS_WRITE` or sends it over IPC; `copy_user_bytes` or `cross_pmap_copy` copies
its bytes (`kernel/src/arch/x86_64/syscall.rs:1822`, `kernel/src/ipc/mod.rs:916`).
That is intentional existing behavior, yet falsifies the proposed unqualified
row. Define the invariant around backing-frame lifetime and kernel-initiated
replication/aliasing, explicitly exempting caller-requested byte transfers and
their independently governed destinations. Include item 4's incoming-map guard
and the retirement/ACK proof, not only a creation assertion.

**Ledger prerequisite FAIL:** §3.5 defers page-fit to consolidation, but main
explicitly requires compressing existing row prose **before any I-19 is added**
(`docs/complexity-governance.md:276`, `:278`; Rule 2 at `:116`). **Concrete change
sequence:** build the proposed new row atop the current 18-row ledger without
that prerequisite; the stated ledger rule is violated even if the zeroing test
is green. Name the predecessor consolidation/approval in the build plan. This
RETURN does not edit the ledger or consume a row.

**Survey FAIL in one verified claim; licences/principle-only boundary PASS.**
I fetched the pinned primary sources and commit metadata on 2026-12-13; no GPL
implementation text was incorporated into this repository. Linux's cited
`secretmem.c` has GPL-2.0 SPDX, direct-map removal, nondumpable mappings,
migration refusal and direct-map restoration followed by zeroing as described.
But its enable flag is initialized **true** at line 40. **Concrete
counterexample:** boot a kernel with secretmem configured and direct-map support,
without a disabling parameter; its syscall's line-327 enable test does not
return ENOSYS merely because no enabling parameter was supplied. “Off unless
enabled” is false at this pin, so default-off here must be justified as this
project's choice. See the pinned
[Linux source](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/mm/secretmem.c#L40).
The [commit metadata](https://github.com/torvalds/linux/commit/09a36f3815fa2b8b490d085bd52abe1817fe9b25)
dates it **2026-12-13 02:30:45 UTC**, rather than the survey's 2026-12-12 label;
distinguish source commit time from observation date/time zone.

Other pinned checks: Linux's advice header carries GPL-2.0 WITH
Linux-syscall-note; DONTFORK/DONTDUMP/WIPEONFORK are at 54/65/69 respectively
(§2 lists those mechanisms in a different order). `page_alloc.c:1318` really
consults `want_init_on_free`. OpenBSD's pinned `uvm_mmap.c:1021` and `:1131`
translate MAP_CONCEAL into UVM_FLAG_CONCEAL and the file has a BSD header;
FreeBSD's pinned `mman.h` is BSD-3-Clause and defines NOCORE at the cited lines.
Their pinned commits date to 2026-12-13 04:29:04 UTC and 06:00:22 UTC respectively:
[OpenBSD](https://github.com/openbsd/src/commit/0e4e76f4286b2de326e4dc72a32013bfe8d76064),
[FreeBSD](https://github.com/freebsd/freebsd-src/commit/fc71b89d21ee2ef577faf1854315ed46e490c81a).
The conceal/nocore lesson is dump exclusion, not an independent zero-on-free
proof. libsodium's row openly says “not checked”; treat it as a lead, not
verified licence/date evidence, or supply its pinned primary source. The three
OS pins otherwise satisfy the survey's concrete-source requirement.

## Work performed and limits

Ran fetch and the exact standing-dispatch read; read relay 953; read the pinned
design with `git show`; directly read the memory, shootdown, user-copy, syscall,
IPC and scheduler/reaper code and the ABI/governance/pitfall documents; searched
PTE bits, mapping/free sites, translation callers and absent feature surfaces;
compared the cited main paths against the design base; retrieved the pinned
prior-art sources and commit metadata. Semantic-search health was unavailable;
used direct reads. Web-tool retrieval failed for raw sources; direct HTTPS
retrieval succeeded. No build, QEMU scenario, section-equality comparison,
runtime timing measurement, close-gate run or disk reclaim was performed.
There are no implementation or runtime test results to attribute to this review.

Only this RETURN is changed by the relay. Existing untracked material was left
alone. The design branch was not modified.

Cleanup: no throwaway checkout/worktree, build output or other temporary artifact was created; nothing removed.

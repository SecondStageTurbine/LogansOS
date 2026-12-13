<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 961 — secret-pages design revision 2

**Reviewer:** Chad. **Date:** 2026-12-13. **Verdict: FAIL / revise before build.**

Reviewed `docs/DESIGN-2026-12-13-secret-pages.md` on
`claude/ot131-secret-pages`, exactly **42cedfb56..aa18e219f**, including the
complete revision-2 note at **aa18e219f**. The fetched branch tip was that pin.
This RETURN starts from fetched `origin/main`
**29661e733d209b1523c3779617b82f4f54ab06df**. Main references below use that
revision. A path-scoped diff against the note's **6c6004ba4** base found no
changes in the cited pmap, allocator, shootdown, MM, scheduler, IPC, syscall,
user-copy, governance or pitfall files.

This is a design review: CLOSED accepts a specified contract or verified main
fact, not implemented behavior. Relay 953's steady-state incoming-alias refusal
is now specified, but its creation/retirement synchronization is still OPEN.
The original inline-zero ACK defect and interrupt wording are CLOSED as design
contracts. The resulting deferred-retirement capacity/completion contract and
one asynchronous-test rendezvous remain OPEN. The other corrections are CLOSED
below. Ledger compression is not an acceptance gate in this review.

## 4. Incoming aliases — partly CLOSED; lifetime transition OPEN

**Note §3.1, §3.4; main `kernel/src/mm/pmap.rs:645`, `:696`.** CLOSED for the
missing steady-state check: an atomic per-4-KiB-frame bitmap is set before the
secret leaf is published; the common ordinary installer checks it with Acquire
and refuses `SecretFrame`. Only `map_secret_locked` may publish a secret leaf.
The bit remains set through unmap, completed shootdown, queue residence and
zero, and only the zero thread clears it, with Release, before free. This
refuses relay 953's original fresh-destination alias of an already-live secret
frame, including a borrowed alias. Main has no such bitmap yet.

Checked all four calls to the common user-leaf installer:

| Main caller | Install call | Revision-2 coverage |
|---|---|---|
| `map_user` | `kernel/src/mm/pmap.rs:561` | incoming bitmap refusal; old secret destination also refused |
| `allocate_user_region` | `kernel/src/mm/pmap.rs:851` | fresh allocation, common check |
| `allocate_user_region_guarded` | `kernel/src/mm/pmap.rs:914` | fresh allocation, common check |
| `map_borrowed_region` | `kernel/src/mm/pmap.rs:1261` | raw incoming frame slice also reaches common check |

**OPEN: the single atomic read is not a frame-ownership transaction.** Main's
`map_user` accepts a raw `PhysFrame` (`kernel/src/mm/pmap.rs:542`); its `inner`
serializes only that destination Pmap (`:552`). The leaf is published separately
at `:699`. A different Pmap's `inner` and the zero worker share no stated
serialization with that check. Acquire/Release orders operations when the load
observes the store; it neither reserves a frame nor couples the check to the
later leaf publication or allocator publication.

Concrete API-level retirement schedule under the proposed rules:

1. F was secret, its user leaf is removed, and all required shootdowns finish.
2. `secret-zero` zeroes F and clears its bitmap bit; pause it before its free.
3. A kernel caller supplies F to `map_user(A, F, USER_DATA_RW)` in another Pmap.
   The Acquire load correctly sees **clear**, so it installs A.
4. A's CPU writes through A; the worker resumes and frees F. F has a live alias
   and can contain new bytes when published to the allocator.

This uses precisely the raw-frame kernel API challenged in relay 953, not a
claim that a current user syscall accepts arbitrary PFNs. The borrowed API
also accepts raw frames (`kernel/src/mm/pmap.rs:1201`); an arbitrary object pin
does not prove ownership of the supplied F. Current production loader installs
use fresh frames (`kernel/src/loader/elf.rs:245`, `:303`). Those callers do not
demonstrate this race, but do not enforce the advertised API-level refusal.

At creation, fresh exclusive allocator ownership is the intended guard, and
setting the bit before making the secret VA reachable is correct for legitimate
callers. The stronger claim that the bitmap alone closes a concurrent raw-frame
install is false: a mapper can read clear, pause before its leaf write, then
publish after the secret allocator sets the bit and publishes its leaf. The
two destination locks do not exclude this schedule. Merely strengthening the
atomic ordering does not fix either transition.

Before build, specify an enforceable frame-lifetime/ownership protocol covering
check through install and retirement through free, including the authorized
secret creation operation. If clearing before free is retained, a separate
retiring/ownership guard must still reject installs in that interval. A raw PFN
must not authorize installation of a queue-owned or allocator-owned frame.
Add deterministic check-before-set and clear-before-free overlap tests; the
present live-secret refusal tests never enter these windows.

**Other requested paths checked:**

- CLOSED: protect preflights the entire range and preserves `SECRET_LEAF`
  (§3.4). Main's existing two-pass structure is at
  `kernel/src/mm/pmap.rs:1013`, `:1019`; the reflag write at `:1062` currently
  rebuilds flags and must be changed as specified. A mixed ordinary/secret
  execute request must change neither page. Replacement and single unmap
  refusals cover `:561` and `:715`, independent of `mem-quota`.
- CLOSED: §3.1 forbids secret huge leaves and requires an assertion in the
  teardown huge-leaf branches (`kernel/src/mm/pmap.rs:1673`, `:1691`). Current
  user installation is 4 KiB only (`:645`). The read-only `collect_pdpt`,
  `collect_pd`, `collect_pt` helpers (`:1665`, `:1684`, `:1702`) collect ownership;
  they do not copy or install user leaves. Their new collection records must
  preserve the secret mark before table storage is freed, as §3.2 requires.
- The page-table copy at `kernel/src/mm/pmap.rs:436` **bypasses** the common
  installer, but copies only kernel-half root entries; the user half was zeroed
  at `:432`. It propagates the shared kernel mappings, including HHDM, rather
  than cloning anonymous user leaves. No user page-table clone/fork helper was
  found. `reflag_leaf_locked` directly rewrites a user PTE at `:1062`, retaining
  its PFN; unmap directly clears one at `:785`. These require marker preservation
  or retirement handling, not an incoming-frame check.
- Kernel mappings also **bypass** that function: boot HHDM repair
  (`kernel/src/mm/mod.rs:297`, `:311`), boot heap and inference-stack `map_to`
  (`kernel/src/mm/heap.rs:185`, `:200`;
  `kernel/src/mm/inference_stack.rs:93`, `:102`), boot kernel-global reflagging
  (`kernel/src/mm/paging.rs:77`, `:151`), and MMIO's direct leaf writes
  (`kernel/src/mm/mod.rs:524`, `:573`, `:575`). Heap/stack allocate independent
  fresh backing before user processes; the reflagging retains PFNs. MMIO maps
  the existing HHDM address and asserts against descending through a huge leaf
  (`:541`); it is not a user-frame sharing facility. HHDM already aliases user
  RAM (`:514`) and remains the explicit §7 exception. Thus “every install” must
  mean every **user data-leaf install**, not every page-table write in main.
- CLOSED for the stated scope: caller-requested `SYS_WRITE`/IPC byte transfers
  remain permitted (`kernel/src/arch/x86_64/syscall.rs:1822`,
  `kernel/src/ipc/mod.rs:916`); destinations do not inherit secrecy. No new
  anonymous fork/share/remap or user-frame-to-device pin path was found. DMA
  buffers own independent backing (`kernel/src/drivers/block/dma.rs:70`,
  `:108`); the connectivity arena is not asserted to cover every device.

## 5. ACK latency — original defect CLOSED; deferred lifetime contract OPEN

**Note §3.2, §4, §6; main `kernel/src/mm/pmap.rs:972`, `:979`, `:985`,
`:1536`, `:1573`, `:1577`.** CLOSED for moving all new scrubbing out of
interrupts-off unmap/teardown: after unlock and completed shootdown, queue the
still-owned frame and its charge/count ownership. Queue push/pop takes a leaf
lock, with no nested acquisition; the non-killable kernel worker releases that
lock, zeroes with IF=1, clears the bit, frees, then releases the charge and
secret count. Ordinary frames retain main's free path. Drop queues secret
frames outside `FRAME_ALLOC`, after the live-root check and shootdown.

The order is explicit, including charge-before-count release after free.
Implementation must actually transfer the charge out of the Pmap ledger:
main still calls `release_all` at `kernel/src/mm/pmap.rs:1589`, and
`ChargeLedger::drop` also releases its remaining balance
(`kernel/src/mm/mem_account_logic.rs:328`, `:338`). An `Arc<SecretCount>` alone
does not transfer that charge. The note's **charge token** contract requires
removing queued charges from that automatic release without uncharging the
account. This is an implementation obligation, not a claim that revision 2
leaves the old `release_all` behavior unchanged.

**What can read the not-yet-zero frame:** after completed removal/shootdown,
the former user VA, stale user TLBs, and normal VA-based copy helpers cannot
read it. The IPC HHDM copy and `write_user_bytes` cannot newly translate it and
their earlier copies finish under `inner` before removal (next section).
HHDM still exposes the residual bytes to arbitrary kernel physical reads;
physical capture, a debugger, VM snapshots, and uncontrolled DMA without an
enforcing IOMMU remain the stated exclusions (§3.4, §7;
`kernel/src/mm/mod.rs:514`, `docs/complexity-governance.md:85`). No additional
legitimate process reader was found, **conditional on fixing item 4**; an alias
that escaped that guard is an additional reader/writer. Previously requested
byte copies can persist at their independently governed destinations.

**OPEN: backlog, service failure and guarantee wording.** §3.2 says “bounded
by 64 pages per process” and “drains continuously,” but specifies no global
queue capacity, slot reservation, full-queue action, allocation-free enqueue
mechanism or service/completion bound. The per-process count usefully prevents
one live Pmap refilling its allowance while pages retire. It does not bound
the aggregate by 64, or by 64 times the number of currently live processes:
queue entries explicitly outlive destroyed Pmaps. Retained physical frames are
ultimately bounded by RAM/account limits; that is memory exhaustion, not a
specified queue admission policy.

Concrete schedule: hold the worker runnable but unscheduled; P1 allocates 64
secret pages, exits and queues them; P2, P3, ... repeat. Each new process has a
fresh count while old queued counts survive through their Arcs. Retained pages
and queue metadata accumulate until another resource limit refuses allocation.
For a bounded implementation, fill its last slot and retire another frame:
the note supplies no safe full action. Neither dropping the entry, returning
an unzeroed frame, inline IF=0 zeroing, nor allocating under a claimed leaf
lock is an acceptable implicit fallback. Reserve retirement capacity before
publishing pages, or specify another bounded, allocation-free ownership scheme
and backpressure at allocation, never at an irreversible unmap.

Concrete completion schedule: unmap returns after enqueue; never schedule the
worker again. F remains owned, marked and charged, but contains its secret
indefinitely. This preserves **zero before reuse**, not eventual erasure by a
deadline. If panic or power-off intervenes before the worker runs, no wipe has
occurred. Main's panic path halts rather than draining this future service
(`kernel/src/panic.rs:82`); orderly shutdown eventually stops CPUs and enters
power-off/reset (`kernel/src/acpi/shutdown.rs:178`, `:183`, `:186`) and the note
adds no drain handshake. Sudden power loss cannot promise a software drain.
State these limits, or design a deliberate orderly-shutdown drain separately.

“Zeroed when unmapped” is therefore no longer an honest synchronous guarantee.
The defensible contract is: **unmap/exit revokes user access; the kernel retains
and charges the backing frame until deferred zeroing completes, and does not
return it for reuse before that zero. No erasure deadline or panic/power-loss
wipe is promised.** The dependency's pre-reallocation requirement (note's
opening) and §3.5 mostly express this already; make the public wording and §3.2's
progress claim agree. Add a stalled-worker/full-capacity test demonstrating
retention, refusal/backpressure and eventual balanced release after resumption.

**ACK discriminator CLOSED as a proposed acceptance test, not measured.** §4
now sends real shootdowns during 64-page secret and ordinary unmap, repeats in
reaper teardown, records IF and maximum delay, requires at most 10 microseconds
additional secret-unmap delay, and supplies the IF=0 inline-zero control. It
also requires worker queue windows below 1 microsecond. This directly addresses
relay 953 and CP-64/73 (`docs/concurrency-pitfalls.md:3057`, `:3493`);
main's 1-ms re-poke/50-ms panic is at
`kernel/src/mm/tlb_shootdown.rs:20`, `:21`, `:393`, `:420`.
Implement the comparison for teardown too, time lock acquisition/contention as
well as the tiny push/pop body, and synchronize the control IPI with its actual
inline-zero phase: “just after unmap starts” alone could ACK before reaching
the zero. The required control must positively observe the added delay, not
pass on an early ACK. No result or justification of those budgets is claimed
by this review.

## Interrupt state, address-space drop and allocation prefix — CLOSED contracts

**Interrupt wording, §3.2:** CLOSED. The earlier inference from “outside locks”
to “interruptible” is gone. The note explicitly recognizes syscall-entry IF=0
(`kernel/src/arch/x86_64/syscall.rs:717`) and restoration of the caller's IF
(`kernel/src/sync/irqsafe_mutex.rs:124`,
`kernel/src/mm/tlb_shootdown.rs:275`). It requires worker IF=1 rather than
assuming a guard drop enables interrupts. Keep that an actual thread-entry
precondition/assertion; unmap itself still has its caller's IF.

**Three guards, §3.2a:** CLOSED, conditional on no escaped aliases from item 4.

1. User-address writers/copies are fenced and invalidated before enqueue:
   `kernel/src/mm/pmap.rs:1648`,
   `kernel/src/mm/tlb_shootdown.rs:262`, `:264`, `:362`, `:400`.
   After invalidation, a cleared leaf cannot refill. `rep movsb` and its fault
   fixup (`kernel/src/arch/x86_64/user_copy.rs:34`, `:37`, `:92`;
   `kernel/src/arch/x86_64/syscall.rs:1759`) prevent a remaining user-address
   copy from turning an absent page into a kernel fault without recovery.
   An IF-off peer can delay the shootdown; enqueue must wait for its real ACK.
2. HHDM copies have a different guard: `with_user_frame` holds `inner` over
   translation and the callback (`kernel/src/mm/pmap.rs:1365`, `:1371`), used
   by IPC at `kernel/src/ipc/mod.rs:941`, `:953`, `:964`, `:971`.
   `write_user_bytes` similarly holds it across the writes
   (`kernel/src/mm/pmap.rs:1117`, `:1144`). They finish before unmap's locked
   clear, or find no leaf afterwards. The TLB flush does not revoke HHDM.
3. Drop's collection is read-only (`kernel/src/mm/pmap.rs:1539`); lifetime
   prevents refill. Every schedulable user thread owns an `Arc<Pmap>`
   (`kernel/src/sched/thread.rs:99`), relinquished off-CPU at reap (`:258`,
   `:263`); process teardown is last-thread gated
   (`kernel/src/sched/process.rs:5160`, `:5198`, `:5219`). Drop checks all
   active roots (`kernel/src/mm/pmap.rs:1453`, `:1466`, `:1536`). Kill's ring-0
   survivors finish at their syscall boundary and kill completion waits for
   reap (`kernel/src/sched/process.rs:6384`, `:6398`). A live sibling or peer
   reference delays destruction rather than writing concurrently with it.

**Reservation and partial failure, §3.1:** CLOSED. The whole request is
reserved under `inner` up front; on failure its published prefix keeps leaf
mark, frame mark and count, and goes through clear/shootdown/queue. Only unused
reservation is immediately returned; published pages stop counting after free.
This explicitly fixes the partial-prefix shape at
`kernel/src/mm/pmap.rs:899`, `:914` and prevents a sibling refilling a retiring
allowance. Queue entries keep count lifetime after Pmap destruction.

Implementation note, not an additional demonstrated fail: main's intermediate
table allocation can fail before leaf publication (`kernel/src/mm/pmap.rs:673`).
Set the frame bit only after all fallible preparation and immediately before
the successful secret leaf write, or explicitly retire any already-marked
unpublished frame; do not let the ordinary `UnmappedFrame::drop` (`:1503`) return
a marked frame. Exercise that boundary along with the specified 3-of-5 failure.

## Scope, ledger, survey and tests

**Scope corrections, §1, §3.3 — CLOSED.** Verified allocation-site zeroing
(`kernel/src/mm/pmap.rs:847`, `:910`; `kernel/src/loader/elf.rs:219`, `:300`),
raw frame allocation (`kernel/src/mm/pmap.rs:502`), and non-scrubbing free
(`kernel/src/mm/frame.rs:509`, intrusive header at `:84`). The four exits are
now qualified to already-mapped owned 4-KiB leaves; replacement frees only
under `mem-quota` (`kernel/src/mm/pmap.rs:556`, `:570`); unpublished cleanup
and borrowed removal are distinguished. Drop no longer claims to clear PTEs.
Unmap's syscall requires `browser-runtime`
(`kernel/src/arch/x86_64/syscall.rs:1169`, `:1171`); without it this feature's
release is at teardown. Anonymous swap, hibernation, process-memory dumps,
fork and anonymous sharing remain absent in the checked surfaces; power
accepts only off/restart (`kernel/src/acpi/power_abi.rs:49`), and spawn creates
a fresh ELF Pmap (`kernel/src/sched/process.rs:4799`, `:4828`).

**Ledger wording, §3.5 — CLOSED within §7's scope; guard OPEN with item 4.**
The row now addresses backing-frame lifetime and zero-before-allocator-return,
and expressly exempts requested byte transfers. It no longer claims that
`SYS_WRITE`/IPC cannot copy bytes. Its named guards are incoming-alias refusal,
retirement ordering and §4 tests; those guards are concrete, but item 4 prevents
calling enforcement complete. Read with §7, “second mapping” and “last
translation” mean additional/revocable user mappings: HHDM persists
(`kernel/src/mm/mod.rs:514`). Editorial note for the final ledger: put that
exception and retention through queued retirement directly in the row, so it
stands alone when copied out of this design. The stated before-reuse boundary
already includes the period after the secret leaf disappears.
The note now names compression as a predecessor, consistent with
`docs/complexity-governance.md:276`, `:278`; per this dispatch, no judgment of
whether consolidation is performed, and no ledger edit or new row here.

**Pitfalls, §6 — CLOSED for the requested additions.** The table now includes
CP-64/73 ACK/IF discrimination, CP-81 parked idle service, CP-86/95 kill/reap
lifetime, CP-89 charge lifetime and CP-99 copy/unmap overlap, while preserving
unlock-before-shootdown and live-root/allocator-lock guards. Queue capacity and
transition synchronization still require the closures above; table presence
does not prove them. The asserted idle spin count and timings are future test
requirements.

**Prior art, §2 — CLOSED.** Re-fetched primary source and commit metadata at
all three pins on 2026-12-13. Linux's initialized enable flag is true; default-off
here is now correctly attributed to project policy. The shared-only mapping,
dump exclusion, migration refusal, direct-map removal/restoration and free-time
zero are present at the cited lines of the pinned
[Linux source](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/mm/secretmem.c).
Its advice header and `init_on_free` reference also check out. The commit time
is correctly **2026-12-13 02:30:45 UTC**. The OpenBSD and FreeBSD pins/date
corrections (**04:29:04** and **06:00:22 UTC**, same date), licences and
dump-exclusion descriptions check against their
[OpenBSD source](https://github.com/openbsd/src/blob/0e4e76f4286b2de326e4dc72a32013bfe8d76064/sys/sys/mman.h),
`uvm_mmap.c`, and
[FreeBSD source](https://github.com/freebsd/freebsd-src/blob/fc71b89d21ee2ef577faf1854315ed46e490c81a/sys/sys/mman.h).
BSD conceal/nocore is not offered as proof of scrubbing. GPL material was read
for principle only; no implementation text was copied. libsodium remains an
explicitly unverified lead, not licence/date evidence for this review.

**Tests, §4 — relay-953 strengthening CLOSED; deferred-completion wait OPEN.**
The test-only quarantine intercepts secret worker retirement and ordinary
free paths (`kernel/src/mm/pmap.rs:985`, `:1579`) before allocator reuse.
Arming before exit, generation tagging, caller-owned PFN lookup, quarantine-only
all-zero lookup, positive presence with ENOENT treated as failure, all four
exits, ordinary stale-byte controls, deterministic user-copy/IPC overlaps,
live-secret alias/borrow refusals, protect preflight, limits, failure-prefix
accounting, ENOSYS and the ACK/control legs are now specified. Allocation-time
zeroing therefore cannot manufacture a successful freed-frame result.

However, actual Pmap destruction is now **earlier than** secret quarantine
publication: destruction queues, and the worker later zeroes and quarantines.
Concrete schedule: child drops its Pmap; parent observes the destruction
counter and probes its recorded PFN; the worker has not run; ENOENT fails a
correct implementation. Add a generation-specific worker/quarantine completion
rendezvous before probing, with a timeout that fails if retirement never
completes. For explicit unmap, use retirement completion without requiring
Pmap destruction; if the child subsequently exits for that leg, say so.
Keep positive presence, never turn absent into “zero.” Also add the transition
and stopped/full-worker legs above: current §4 only tests a fully live marked
frame and a freshly reallocated clear one, skipping both transition races.

## Work performed and limits

Ran the required fetch and standing-dispatch read, read queue entries 953/961
and the prior RETURN, checked out the named RETURN branch from fetched main,
read the exact revision range and full final note, compared the cited main
paths against its base, and directly read/searched the mapping, free,
shootdown, copy, scheduler/reaper, account, power/panic, governance and pitfall
surfaces. Semantic-search health was unavailable; used direct reads. Web-tool
source retrieval failed; direct HTTPS primary-source and commit-metadata reads
succeeded. No build, QEMU, runtime timing, host test, feature-off section
comparison, close gate or disk reclaim was run. No seat-reported runtime result
is adopted as my own; this remains an unbuilt design.

Only this RETURN is changed. Existing untracked material was left alone; the
branch under review was not modified.

Cleanup: no throwaway checkout/worktree, build output or temporary artifact was created; nothing removed.

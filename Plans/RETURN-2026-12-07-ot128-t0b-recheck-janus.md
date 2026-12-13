<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 792 — Janus re-check of OT-128 T0b

**Verdict: changes required. F1, F2 and F4 CLOSED; F3 OPEN (P2).**
The per-CPU records are published correctly, and the intersection works for a
stable ready set. However, a temporarily quiesced CPU is excluded from the
feature intersection. It can resume before the report returns, leaving the
report advertising a feature that an admitted, running CPU lacks. This does
not support the promised safety across migration.

Fetched origin and read `Plans/DISPATCH-standing-review-relay.md` and the
relay-792 queue line from `origin/main`. Reviewed exactly the single commit
`82a7fa6f8..be385d4468b3af05ae264863ad097ac3236bc625` on
`origin/claude/ot128-t0-tier-picker`; its fetched tip was that named commit.
All implementation line numbers below are at **be385d446**, not main.
This RETURN branch starts at `cdd5b46dc4a1c128cc3db8010638adc82008d352`.
RAG health at `127.0.0.1:8404` refused the connection; used direct source reads.

## 1. F1 — CLOSED: effective write permission and caller compatibility

`kernel/src/mm/pmap.rs:1166` now includes PRESENT, USER_ACCESSIBLE and WRITABLE
in `need`; `:1175` applies it to each of PML4E, PDPTE and PDE, and `:1182`
applies it to the PTE. Missing any of the three permissions at any level is
refused. The first validation pass at `:1118` completes before the copy at
`:1128`; both passes retain the same pmap guard. An ancestor refusal therefore
writes nothing, including for a two-page straddle.

The three new scenario legs at `kernel/src/test_harness.rs:38453` independently
clear ancestor WRITABLE, require refusal plus unchanged zero bytes at `:38461`,
restore the bit, and finally require a successful copy at `:38472`.
`pmap.rs:1194` changes only the selected ancestor of an unloaded scratch pmap;
no live mapping or stale TLB is involved. In a host fixture executing the exact
walk body, all twelve missing-P/U/W cases were refused, and the fully writable
4 KiB mapping succeeded. Restoring the old ancestor mask accepted each of the
three read-only ancestors independently: each new refusal oracle would fail,
not merely the first leg reached by the on-target scenario.

The existing runtime callers remain `SYS_BOOT_TIMES`
(`kernel/src/arch/x86_64/syscall.rs:8972`) and `SYS_MACHINE_REPORT` (`:8998`),
plus the test harness's boot-time and machine-report legs. The normal user
mapping constructor creates intermediate entries with all three bits
(`kernel/src/mm/pmap.rs:681`). Thus supported, well-formed writable 4 KiB
mappings remain accepted; hardware-read-only mappings are deliberately refused.

**Huge pages:** a 1 GiB leaf at the PDPTE or a 2 MiB leaf at the PDE has
HUGE_PAGE set and is refused at `pmap.rs:1175`, returning EFAULT through either
syscall, with no write. The helper neither descends into a huge frame as if it
were a page table nor computes an offset within a huge leaf. This was already
its behavior before this commit. Well-formed huge mappings are outside this
helper's supported 4 KiB contract, not a newly refused class. The host fixture
also exercised both huge-leaf refusals.

## 2. F2 — CLOSED: maintained count, bounded census, feature isolation

Read `kernel/src/mm/frame.rs` end to end and audited every `free_heads`,
intrusive `next`, and zone-construction reference. There are exactly three
list mutators:

| Mutator | List change | Count change |
|---|---|---|
| Push | `frame.rs:227`, `:233` link a block | `:236` adds `2^order` pages |
| Nonempty pop | `:263` removes the head | `:267` subtracts `2^order`; empty pop at `:246` changes neither |
| Successful coalesce unlink | `:292` rewrites the predecessor link, including the head case | `:299` subtracts `2^order`; failed search changes neither |

Splitting at `frame.rs:323` obtains a counted higher-order pop and pushes each
unused half at `:331`: net subtraction is exactly the requested block size.
Coalescing at `:366` subtracts each removed buddy and eventually pushes the
merged block (`:344`, `:358` or `:371`): net addition is exactly the freed
block size. Intermediate counts are hidden by the allocator lock.

Primary initialization starts with empty lists and count zero at
`frame.rs:174`, then uses counted pushes at `:212`. There is no separate
reserve/unlink API bypassing these mutators: primary eligibility comes from
the USABLE-region selection and trimming at `:140`; allocated reservations
use the regular allocation paths. The other zone constructor is
`admit_external_region`: it rejects invalid/overlapping/full-slot requests
before mutation (`:574`), starts at zero (`:595`), populates through the same
push (`:608`), then publishes the completed zone (`:610`). Allocation fallback
at `:487`, free routing at `:501`, and the admitted-only test allocator at
`:644` all use the same zone methods. There is no later-admitted zone with an
uninitialized or unmaintained count. Private fields and all remaining list
references are reads; the frame-in-use and admitted-capacity counters are
separate accounting, not alternative free-list mutations.

`kernel/src/machine_report.rs:89` now calls `free_pages_counted`, whose entire
work at `frame.rs:620` is the primary value and two optional admitted values
(`MAX_ADMITTED_ZONES = 2`, `:431`). It takes the existing global FRAME_ALLOC
mutex under `with_frame_alloc`'s interrupt masking
(`kernel/src/mm/mod.rs:466`, `:484`, `:495`). **The locked census is constant
work**, independent of RAM size and fragmentation; it allocates nothing,
takes no second lock, and waits for no CPU. Lock-acquisition time is still
contention-dependent with interrupts off. This does not claim a fixed bound
for the whole syscall: the unchanged usable-RAM calculation walks the boot
memory map (`machine_report.rs:76`), and copying walks at most two 4 KiB pages
for a valid 40-byte record. F2's free-list-sized IRQ-off scan is removed.

The scenario compares maintained count and independent list walk inside one
lock hold at `kernel/src/test_harness.rs:38406`, with order-8 allocation/free
at `:38332` and 64 order-0 allocations plus reverse frees at `:38351`.
It would detect missed push/pop/unlink accounting, provided that mutator is
exercised. It does not itself create new zones or guarantee every possible
list shape. Also, its first count-versus-walk check is after the order-8
allocation (`:38335`), despite the comment/note saying "at the start"; that
wording is imprecise, not a missing accounting path.

I additionally ran the actual complete allocator source in a host fixture
with address/boot-map stubs and real allocated backing memory: primary init,
both subsequently admitted zones (one whose start is not MAX_ORDER-aligned), order-8,
64 single-page split/merge steps, exhaustion across all three zones, OOM,
invalid order, full admission slots, and full restoration. Count equalled
walk after every step, ending at 4095 pages. Independently omitting each of
the push, pop and unlink counter updates made that oracle fail.

The field (`frame.rs:111`), both initializers (`:176`, `:597`), all updates
(`:234`, `:265`, `:297`) and accessor (`:619`) are behind `machine-report`.
Both scheduler hooks are likewise gated (`scheduler.rs:401`, `:501`). A
transitive Cargo-feature check confirmed that defaults and the documented
`default + product + real-lm` build enable neither machine-report nor boot-time
nor the new test variant. The pmap helper is gated by boot-time OR
machine-report, so the product comparison is the relevant identity claim;
one must not extend it to a boot-time-enabled kernel, where F1 intentionally
changes behavior even with machine-report off.

The note now records Seat N's three-product-build comparison and command
(`docs/NOTE-2026-12-07-ot128-t0-tier-picker.md:159`), with common SHA-256
`4bbbb34659f9598b64afaec12da85b9d366ae1c195520fbe8a43de2a68c842a9`.
That is **Seat N's full-kernel evidence, not my build**. I independently
compared feature-off allocator host binaries from both range endpoints,
using release-like LTO, one codegen unit, panic abort, no debug info and
`-Zlocation-detail=none`: both hash to
`a627dd1cb4621b9ce392032a46c36a7aa1e6f8eb4f950e4403a181a63bea319e`.
An earlier multiple-codegen-unit host comparison differed in LLVM private
symbol suffixes/build ID despite identical instruction disassembly; I do
not count that trial as byte identity. The matching LTO fixture proves
allocator isolation, not identity of the entire product kernel. The latter
has recorded seat evidence but was not independently reproduced here.

## 3. F3 — OPEN (P2): publication passes; revocable membership breaks the migration promise

**Closed subchecks.** The BSP records at `kernel/src/sched/scheduler.rs:402`
before its first ready mark at `:403`. Each admitted AP records at `:502`
before `:503`, after its per-CPU scheduler exists and IF is enabled. Rejected
APs halt earlier (`kernel/src/arch/x86_64/smp.rs:321`) and never publish ready.
The only first-ready marks are these two call sites. Quiesce resume at
`kernel/src/mm/tlb_shootdown.rs:46` is a later republication, not an alternate
uninitialized admission path.

`machine_report.rs:32` stores one AtomicU32 per CPU. The ready swap is AcqRel
(`kernel/src/arch/x86_64/per_cpu.rs:281`); the reader loads ready Acquire at
`:290` before loading the mask Relaxed at `machine_report.rs:113`. Observing
true therefore publishes the preceding initialization. Each record is
written once on its own CPU and is immutable afterward: an observed-ready
CPU cannot contribute a torn word or a pre-initialization stale zero.
The current-CPU fallback (`:114`) uses the local CPUID/XCR0 sample rather
than loading an unpublished record. Normal syscall execution begins after
initialization; no user-call admission before recording was found.

For a stable set, the AND at `machine_report.rs:113` restricts the result to
every observed-ready CPU regardless of which CPU supplied the local sample.
The synthetic heterogeneous variant clears CPU 1's recorded AVX2 at `:27`;
`kernel/src/test_harness.rs:38317` requires AVX2 absent, at least two CPUs,
and CPU 1 ready. Removing the AND while retaining the load returns the
caller's AVX2 and fails this predicate. My extracted-function host control
reproduced that failure; Seat N reports the corresponding QEMU failure in
the note (`:87`). I did not run QEMU.

**Remaining finding:** `machine_report.rs:111` uses *current shootdown
readiness* as feature-membership. Quiescence is not CPU removal and must not
erase an admitted CPU's veto from a machine-wide execution capability.
Concrete interleaving, using AVX2 mask `1` and already initialized records:

1. CPU 0 has features `1`; CPU 1 has features `0`, with compatible XSAVE
   state so it is admitted. Other admitted CPUs, if any, have `1`.
2. CPU 1 starts `spawn_user_body!` (`sched/process.rs:4654`) and withdraws
   ready under the shootdown sender lock (`mm/tlb_shootdown.rs:68`, `:72`).
   Its immutable feature record still contains `0`.
3. CPU 0 calls the syscall. `cpus_up` samples local features `1`, sees CPU 1
   not ready, and skips its feature word at `machine_report.rs:111`.
4. CPU 1 completes construction and resumes (`sched/process.rs:4792`);
   the full flush and AcqRel ready=true swap occur at `tlb_shootdown.rs:45`.
   This can occur while CPU 0 is still measuring RAM/free bytes or copying
   the record, before the syscall returns.
5. The returned mask contains AVX2, while CPU 1 is again up and lacks it.
   A consumer using this as the promised machine-wide execution capability
   can dispatch/migrate work there and execute an unsupported instruction.

No torn/stale atomic value is needed: the reader never loads the veto.
My host fixture ran the exact `cpus_up` body with readiness/CPUID stubs:
all four ready gave `(cores=4, features=0)`; CPU 1 quiesced gave `(3,1)`;
resuming CPU 1 immediately after its false sample still returned `(3,1)`.
A modeled migration to CPU 1 before the loop ended also retained mask `1`.
The ordinary syscall enters with IF masked and has no scheduling point in
this sampling function, so that modeled mid-call migration is **not a claim
of an executed kernel scheduling interleaving**. The remote rejoin-before-
return interleaving above is sufficient without migrating the reporting
thread. Thus the weaker "AND of CPUs observed ready" property passes; the
stronger migration-safe promise at `machine_report.rs:103` and note `:84`
does not follow from it.

Keep capability membership independent of transient shootdown readiness:
publish a persistent recorded/admitted predicate and intersect all CPUs
eligible to execute the consumer, retaining their veto while quiesced.
Keep the requested transient count separately. New/late admissions also
need a conservative policy before consumers may rely on a stored mask.
Add a heterogeneous quiesce/rejoin discriminator; the stable-set test alone
does not catch this finding.

### AP bring-up pitfall-bank audit

Consulted `docs/concurrency-pitfalls.md` at the reviewed commit:

| Classes | Effect of this change and enforcing source |
|---|---|
| CP-8 (`:372`), CP-17 (`:602`): published before ready | **Guards** feature initialization with record-before-ready. **Leaves** the shootdown-serviceability guards intact. CP-17's warning about revocable readiness (`:616`) explains why that predicate is insufficient for persistent capability membership; this semantic seam remains **open** above. |
| CP-9/10/11 (`:404`, `:432`, `:453`): ordering/fence confusion | **Guards** payload publication with the real AcqRel swap and Acquire load, not a compiler-only fence. Relaxed payload access is valid after that edge. |
| CP-13 (`:584`): torn record | **Guards** with one AtomicU32 and immutable per-CPU records, not a multiword shared structure. |
| CP-27 (`:1060`): reschedule during per-CPU init | **Leaves** scheduler/IDT/slab completion and APS_READY ordering intact (`scheduler.rs:490`, `:496`, `:499`). The added CPUID/XGETBV/store uses no heap, lock, IPI or wait. APS_READY remains distinct from shootdown-ready and does not publish the feature record. |
| CP-29 (`:1113`): concurrent heap init and shootdown to IF=0 AP | **Leaves both guards**: serialized heap-using bring-up (`smp.rs:206`) and post-IF-on shootdown-ready mask (`scheduler.rs:499`, `:503`). The new hook allocates nothing and holds no allocator lock. It extends only the tail before ready publication. |
| CP-19 through CP-26 and CP-28 (`:843`–`:1086`): idle polling, park/wake, IPI latency, work affinity and completion | **Leaves** the bootstrap poll/yield loop (`scheduler.rs:504`) and idle check/sti-hlt protocol unchanged. No new park, scheduling or completion handshake is introduced. Existing latency limitations are not repaired by this change. |
| CP-79 (`:3680`): local capability treated as global | **Guards** the stable ready-set case with per-CPU sampling and AND; **introduces/leaves open** the quiescence-dependent loss of a known CPU veto described above. |
| CP-108 (`:4768`): AP republishes global FPU policy, rejection-baseline/registry races | **Leaves** immutable BSP FPU policy, AP admission check, pre-launch rejection baseline and rejected-AP unregistration untouched (`smp.rs:234`, `:265`, `:321`). Each new store addresses only that CPU's feature slot. |
| CP-110 (`:4809`): saved RBX aliases CPUID output | **Leaves guarded**: the reads use Rust's `__cpuid`/`__cpuid_count` intrinsics (`machine_report.rs:38`, `:41`, `:47`), not hand-written RBX-saving asm. |

No new AP-init lock cycle, allocation, cross-CPU wait, or interrupt masking
was found. The allocator fix also removes F2's additional CP-2/3/64 exposure
from the census; it does not promise bounded acquisition of existing locks.

## 4. F4 — CLOSED: gate-plan classification is pinned

`tools/xtask/src/main.rs:15468` now lists runtime
`kernel/src/machine_report.rs` in CORE_PATHS, with the old non-core entry
removed. Only the pure logic file remains non-core (`:15514`). The test
`gate_plan_path_classes` pins both outcomes at `:32811` and `:32813`.
Compiled and ran the exact constants, classifier and whole named test in
an isolated rustc test harness: **1 passed**. A one-file runtime measurement
change is now core rather than a quick-tier whitelist escape.

## 5. Remaining relay-778 items and scope — OPEN only for F3

Re-read the previous RETURN and the full one-commit diff. The only intervening
commit from `f257f2b18` to this range's base adds the tier-core zero-hash KAT;
it changes no T0b implementation. No unrelated implementation change was
found in the reviewed range's eleven files: they are F1–F4 fixes, dedicated
tests/feature wiring, and corresponding contract/evidence documentation.

The syscall length/range checks, owning process reference and EFAULT handling
remain at `kernel/src/arch/x86_64/syscall.rs:8984`. The locked two-pass copy
still prevents unmap/protect from changing the backing frames mid-copy;
unmap releases the guard before its shootdown (`pmap.rs:719`) and protect
does likewise (`:1027`). The writer performs no shootdown or remote wait.
No weakening of the existing boot-time bad-buffer legs was found.

The ABI encoder/decoder implementation and host KATs are unchanged; the
logic-file change is documentation only. Re-ran all **15 host KATs**, including
39/41-byte, version-0/2 and unknown-feature-bit refusals. Independently
recomputed the seven little-endian fields: version 1, features 3,
31 GiB = 33,285,996,544, 27.5 GiB = 29,527,900,160, 16 CPUs, 90,000 MB/s,
GPU 0; all 40 literal bytes still match. CPUID leaf/subleaf bounds and
OSXSAVE/XCR0 requirements remain intact (`machine_report.rs:38`, `:46`, `:51`;
`machine_report_logic.rs:125`). Every wire byte is explicitly encoded;
bandwidth and GPU remain the specified zero sentinels (`machine_report.rs:130`).

The module/syscall kill-switch remains default-off (`kernel/src/main.rs:70`,
`:73`; `kernel/Cargo.toml:240`), with ENOSYS through the feature-off dispatch
fallback. The prior-art section remains present at
`docs/NOTE-2026-12-07-ot128-t0-tier-picker.md:180`: named projects/symbols,
fit limits, ideas taken, MIT licences, dated commits and no copied code.
Those recorded survey claims are unchanged; I did not independently fetch
or attest to upstream histories. The new synchronization claims were checked
against this tree's bank above; F3's stronger migration claim is the exception.

The old core-count fingerprint warning is now explicit at note `:148`, and
the stale equality-oracle wording was corrected. It remains a T0c integration
constraint, not an additional T0b finding. F1/F2/F4 are closed and no other
relay-778 defect remains beyond F3; therefore the requested blanket
"nothing else left open" conclusion cannot be given yet.

## Validation actually performed and limits

- Fetched dispatch/queue and exact range; full diff, allocator, copy-out,
  first-ready/rejoin paths, feature graph and concurrency-bank source review.
- Exact host ABI KAT source via `rustc --edition=2024 --test`: **15 passed**;
  independent integer/byte oracle also passed.
- Exact gate-classifier constants/function/test via rustc: **1 passed**.
- Exact pmap walk body with host page-table/lock/type stubs: supported success,
  twelve permission refusals, both huge-leaf refusals; old-mask controls
  accepted all three read-only ancestors.
- Actual allocator source with host physical-map/boot-entry stubs: all
  count-versus-walk operations above passed; each omitted-update mutation
  failed. Feature-off LTO host binaries matched; scope is allocator-only.
- Exact `cpus_up` body with CPU/readiness stubs: stable heterogeneity passed;
  removing AND failed; quiesce/rejoin and modeled migration exposed F3.
- `git diff --check 82a7fa6f8..be385d446`: clean.

No QEMU/scenario execution (qemu-system-x86_64 and xorriso are unavailable),
no kernel build, no independent full-product byte comparison, no close-gate,
and no disk reclaim. A temporary full worktree attempt failed for disk space;
Git cleaned up that failed worktree, and the checks used small extracted
sources instead. Host fixtures do not prove kernel boot or SMP race execution.
Seat N's QEMU/mutation/full-product hash results in the note are explicitly
seat evidence, not runs performed for this RETURN. Only this RETURN is changed
on the main-based output branch; the implementation branch is untouched.

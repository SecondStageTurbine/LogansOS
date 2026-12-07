<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 778 — Janus review of Seat N's OT-128 T0b machine report

**Verdict: FAIL / changes required.** The ABI KATs pass, but the ancestor
write-permission check is missing, the free-memory syscall exposes a potentially
large interrupt-off allocator scan, the hybrid assumption needs to be labelled,
and the runtime measurement file is incorrectly classified as non-core.

Reviewed `origin/claude/ot128-t0-tier-picker`, range
`3c8953bcd..f257f2b18`: `be1cbda34`, `b38caad1c`, `f257f2b18`.
All source line references below are at **f257f2b18**, not the RETURN branch's
main-based checkout. This is a docs-only review; no implementation changes.

Dispatch provenance: fetched origin and read exactly
`Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md` from origin/main.
That document assigns Chad an older M1 review and names different output paths.
This RETURN follows the explicit relay-778 queue instruction's T0b scope,
`codex/ot128-t0b-machine-report-janus` branch and this RETURN path. The output
branch starts at fetched main `47de5268edac3a98fa0457d723f3c9848af98ed8`.
RAG health at `127.0.0.1:8404` refused the connection; reviewed source directly.

## 1. Syscall and copy-out — FAIL (P1: effective write permission)

`kernel/src/arch/x86_64/syscall.rs:8984` checks `len == 40` before sampling or
writing; both 39 and 41 return EINVAL. `:8987` calls `validate_user_buf`;
`:1687` rejects the kernel half, checked-add overflow, and an end past the user
limit. `:8991` obtains an owning process Arc; `:8995` requires its pmap;
`:8998` delegates the write and maps its error to EFAULT.

`kernel/src/mm/pmap.rs:1117` locks `Pmap::inner`; `:1118` validates every
touched page before `:1128` starts copying, under the same guard. A 40-byte
record starting 20 bytes before a page boundary with the second page absent or
leaf-read-only is refused without changing the first 20 bytes. Both passes
walk page by page; huge intermediate mappings are refused. This is all-or-none
on mapping/permission failure, not a promise of atomic visibility to a racing
user reader.

**Finding F1:** `kernel/src/mm/pmap.rs:1164` puts only PRESENT and USER in
`need`; `:1172` applies that mask to the three ancestors. Only the leaf at
`:1179` also requires WRITABLE. This contradicts `:1100` and the review's
every-level permission requirement. Concrete input: user VA `0x400000`, length
40, PML4E/PDPTE/PDE present and USER, clear WRITABLE in any one ancestor, leaf
present+USER+WRITABLE. Hardware makes the user mapping read-only, but this walk
accepts it and writes all 40 bytes through HHDM instead of EFAULT with no write.
The omission predates these commits; widening this helper's cfg exposes it to
the new syscall and does not satisfy this review. Require WRITABLE in the
ancestor mask and add a refusal leg for each ancestor.

No raw Rust struct is copied: `kernel/src/machine_report_logic.rs:49` starts
with a zeroed 40-byte array and explicitly fills all seven contiguous fields
through byte 39. `kernel/src/machine_report.rs:82` initializes every member
from integer measurements or literal zero. No pointer, struct padding, or
uninitialized byte is exported. Bandwidth is **not measured in T0b**: `:88`
returns the specified unknown sentinel 0; GPU memory is also 0 at `:90`.

## 2. Shared ABI, independent byte oracle and refusal KATs — PASS

`docs/SDK-ABI.md:238` assigns decimal 86 / `0x56`, `(out, 40)`, version-1
semantics, EINVAL/EFAULT, default-off `machine-report`, and `sys_machine_report`.
The row points to the shared layout source rather than defining another wire
struct. Kernel modules at `kernel/src/main.rs:70` and `:73` compile that source;
`userland/libneo/src/lib.rs:72` mounts the very same file with `#[path]`, and
`:1623` uses its length and decoder. The host suite mounts it at
`tools/machine-report-logic-tests/src/lib.rs:15`. Encoder and decoder offsets
at `kernel/src/machine_report_logic.rs:49` and `:81` agree with its table
at `:11`.

I recomputed the oracle from that offset table using integer arithmetic and
little-endian byte order, without calling the encoder. I also parsed the
literal KAT byte array independently and checked each field with
`int.from_bytes` against these independently calculated numbers:

| Offset | Size | Value | Little-endian bytes |
|---|---|---|---|
| 0 | 4 | version 1 | `01 00 00 00` |
| 4 | 4 | features 3 | `03 00 00 00` |
| 8 | 8 | 31 × 2^30 = 33,285,996,544 = `0x7c0000000` | `00 00 00 c0 07 00 00 00` |
| 16 | 8 | 55 × 2^29 = 29,527,900,160 = `0x6e0000000` | `00 00 00 e0 06 00 00 00` |
| 24 | 4 | 16 CPUs | `10 00 00 00` |
| 28 | 4 | 90,000 = `0x15f90` MB/s | `90 5f 01 00` |
| 32 | 8 | no GPU, 0 | `00 00 00 00 00 00 00 00` |

The literal at `tools/machine-report-logic-tests/src/lib.rs:25` matches all
40 bytes. `:47` and `:52` separately test encode and decode against it.
Refusals at `:57`, `:65`, `:74` cover lengths 39/41, versions 2/0, and feature
bits 4 and 31 respectively. Decoder `kernel/src/machine_report_logic.rs:64`
checks length before indexing, `:74` checks version, `:78` rejects unknown bits.
All those tests passed locally.

## 3. Feature decode — FAIL on assumption wording; bit/state decode PASS

`kernel/src/machine_report_logic.rs:125` requires OSXSAVE and leaf 7 for every
feature. AVX2 at `:129`/`:131` requires AVX, leaf-7 EBX bit 5 and XCR0 bits
1/2. AVX-VNNI at `:134` additionally requires subleaf availability and leaf-7.1
EAX bit 4. AVX-512 VNNI at `:137` requires AVX-512F, ECX bit 11 and XCR0 bits
1/2/5/6/7. AMX-INT8 at `:140` requires EDX bit 25 and XCR0 bits 17/18.
`kernel/src/machine_report.rs:20` reads CPUID(7,1) only after the maximum
standard leaf and CPUID(7,0).EAX authorize it; `:25` executes XGETBV only with
OSXSAVE. Host KATs exercise missing leaf/subleaf, OSXSAVE, AVX, AVX state,
AVX-512F/ZMM state, and incomplete tile state.

**Finding F3 (P2):** `kernel/src/machine_report.rs:9` states as fact that
"A hybrid part reports the same feature bits on every core". It does not
label this an assumption, nor compute an intersection. Concrete counterexample
to the advertised machine-wide interpretation: CPU 0 reports AVX2+AVX-VNNI,
CPU 1 reports AVX2 alone, both have AVX state enabled. A syscall on CPU 0
returns features 3; using its AVX-VNNI decision after migrating to CPU 1 can
fault. This is a counterexample topology, not a claim that every hybrid SKU
has this mismatch. State explicitly that uniform features across all eligible
CPUs are an assumption, including hybrid parts, and that the measurement is
local to the caller; absent that platform guarantee use an intersection or
CPU affinity before making machine-wide execution decisions.

## 4. Memory figures and allocator locking — FAIL (P1: IRQ-off census cost)

The values' arithmetic passes: `kernel/src/machine_report.rs:50` filters only
Limine USABLE entries and uses saturating addition at `:53`, independently of
which entries the allocator manages. `:58` reads all zones within one
`with_frame_alloc` closure; `:62` sums their page counts and `:63` saturating-
multiplies by 4096. `kernel/src/mm/frame.rs:598` includes the primary and both
possible admitted zones (`MAX_ADMITTED_ZONES = 2` at `:412`).

**Finding F2:** the syscall takes the global
`FRAME_ALLOC: spin::Mutex<Option<BuddyAllocator>>`
(`kernel/src/mm/mod.rs:75`), not merely a per-zone counter lock.
`with_frame_alloc` at `:466` disables local interrupts **before acquisition**
and keeps them off through the closure and release (`:484`/`:495`), restoring
the previous IF state afterward. Its census invokes
`kernel/src/mm/frame.rs:369`: every order's intrusive list is traversed one
node at a time at `:373`. Work is O(total free blocks + zone/order headers),
not O(three zones); there is no work cap, deadline, yield, or measured maximum.
Lock-acquisition contention adds another uncapped IF-off wait.

Concrete input/interleaving: fragment a 32-GiB managed region by allocating
4-KiB pages and leaving alternate buddies allocated, then free the other
pages. About 4,194,304 order-0 free nodes remain. A valid
`SYS_MACHINE_REPORT(out, 40)` traverses those millions of nodes under
FRAME_ALLOC with IF=0. CPU B attempting frame allocation or free (including
pmap/slab users) spins until this finishes; a CPU sending a shootdown to the
reporting CPU cannot get its ACK during that interval. The shootdown final
deadline is 50 ms (`kernel/src/mm/tlb_shootdown.rs:21`); sufficient RAM,
fragmentation or slow memory can cross it. I did not measure or reproduce a
50-ms timeout, and do not claim a fixed runtime for this input.

The scan itself takes no second lock and does no cross-CPU wait, so this is
not evidence of a new allocator ABBA cycle or an infinite walk on valid lists.
It **can stall** all other allocator users and local interrupts in proportion
to fragmentation. Same-CPU reentry is forbidden by `mm/mod.rs:451`; this new
closure does not reenter. Use maintained per-zone free counts, or another
bounded census scheme, before exposing this in a repeatable syscall. Relevant
bank lessons are CP-2/CP-3 (`docs/concurrency-pitfalls.md:203`, `:255`) and
CP-37 (`:1404`): IRQ-safe exclusion solves preemption deadlocks, not arbitrarily
long IRQ-off work.

## 5. CPUs up in f257f2b18 — PASS as the documented transient snapshot

`kernel/src/machine_report.rs:74` clamps the report to MAX_CPUS (64);
`:75` samples the calling CPU; `:76` makes one pass and counts the caller
once, otherwise one Acquire ready-bit load per candidate
(`kernel/src/arch/x86_64/per_cpu.rs:285`). No waiting, readiness barrier or
second count is added. CPU IDs are assigned densely starting at 1 for APs
(`kernel/src/arch/x86_64/smp.rs:170`); the BSP is 0. For a valid Limine MP
response, the running caller is in the range, giving at least 1 and at most
min(reported, 64); absent MP response `smp.rs:113` returns 1. This relies on
the existing boot invariant that a response actually contains the BSP, not
on an explicit `.max(1)` in the new code. Rejected APs never publish ready.

**Yes, callers can act on an inaccurate count.** CPU 1 can temporarily quiesce
(`kernel/src/mm/tlb_shootdown.rs:68` withdraws ready at `:72`); CPU 0 reports
one CPU; CPU 1 resumes (`:46`) and the next report says two. Sequential bit
loads are also not a single simultaneous snapshot. Neither result is a
permanent hardware-topology count or a worker-reservation promise.
`docs/NOTE-2026-12-07-ot128-t0-tier-picker.md:83` explicitly admits quiescence.
This passes the requested snapshot algorithm, but is an integration warning:
the same note at `:68` calls core count fingerprint-stable;
`userland/tier-core/src/lib.rs:310` hashes it, and `:269` can return
`Show::HardwareChanged` after this temporary undercount. Separate stable
admitted topology from instantaneous readiness before T0c persists it. No
T0b-to-tier-core consumer is added by these three commits.

## 6. Runtime SMP safety of write_user_bytes — PASS for lifetime/ordering

Subject to F1's permission failure, the cfg widening is safe against the
requested unmap race. Interleaving A: writer takes `Pmap::inner` first
(`kernel/src/mm/pmap.rs:1117`), validates and writes through HHDM while keeping
the lock; sibling unmap/protect must wait. Interleaving B: unmap clears the
leaf first; the writer subsequently observes the hole and writes nothing.
`unmap_user` drops the pmap guard at `:719` before shooting down at `:721`;
`unmap_user_range` does so at `:972` before `:979`, and frees frames only at
`:984`. `protect_user` releases at `:1027` before `:1031`. Thus an unmapper
does not retain the lock while awaiting the writer CPU's shootdown ACK, and
no removed frame is reused before the requisite flush.

The writer performs no TLB mutation, sends no IPI and waits for no ACK while
holding its guard. A concurrent shootdown may wait for this CPU's short
one/two-page, 40-byte critical section to finish, then its IPI can run. This
does not give a bound for pre-existing pmap-lock contention, or cure F2's
separate allocator census. The process Arc and running thread's ownership
keep the pmap alive throughout the call.

Pitfall mapping: CP-99 (`docs/concurrency-pitfalls.md:4528`) is guarded by
permission-checked locked frame resolution plus HHDM access, except F1's
incomplete effective-permission check; CP-37 is guarded by
`IrqSafeMutex` (`kernel/src/mm/pmap.rs:182`, `kernel/src/sync/irqsafe_mutex.rs:45`);
CP-2/CP-3 are guarded on the unmap/copy seam by dropping the pmap guard before
the remote wait; CP-5's free-before-flush seam is guarded by flush-before-free.
Existing `boot_time` legs at `kernel/src/test_harness.rs:38224` cover straddle,
hole/no partial copy, unmapped, read-only leaf and past-user-half. They do not
exercise a read-only ancestor or a concurrent writer/unmapper on this helper.
This SMP conclusion is source review, not a newly executed race gate.

## 7. Kill-switch — PASS by source/feature graph; byte identity OPEN, not counted

`kernel/src/main.rs:70`/`:73` gate both modules;
`kernel/src/arch/x86_64/syscall.rs:232` gates the syscall constant, `:1246`
gates its arm, and `:8981` gates its implementation. Feature-off calls reach
the dispatch fallback ENOSYS at `:1579`. The helper and lock-site cfgs widen
only to boot-time OR machine-report. `kernel/Cargo.toml:240` adds an empty,
default-off feature; only the dedicated scenario at `:2038` opts in.

I independently traversed Cargo's transitive feature graph from both defaults
(`kernel/Cargo.toml:81`) and the product list
(`tools/xtask/src/main.rs:9465`): neither enables machine-report. CI's product
row at `.github/workflows/ci.yml:1619` also omits it; the new `:1620` row is
separate. The SDK wrapper is available in userland and returns the syscall's
ENOSYS on off kernels; that availability is not a feature-enabled product kernel.

**Seat N has not built the byte-identity comparison this round. I did not
build it either. It is unproven and receives no credit.** The note's generic
unchanged-image wording at `docs/NOTE-2026-12-07-ot128-t0-tier-picker.md:108`
does not substitute for that comparison.

## 8. Prior art and no weakening — prior-art PASS; no-weakening FAIL (P2)

The prior-art section at
`docs/NOTE-2026-12-07-ot128-t0-tier-picker.md:112` is present and unchanged
from the reviewed base. It identifies llama.cpp's fit policy and Ollama's
scheduler, symbols/paths, fit limitations, design ideas taken, MIT licences,
commit IDs/dates, and no copied code. This is a review of the recorded survey,
not a fresh attestation of those upstream repositories' current heads.

Existing boot_time copy-out tests and assertions are unchanged. The new
machine_report scenario at `kernel/src/test_harness.rs:38282` deliberately
checks the new count's range instead of equality with a second transient
count; that is appropriate for item 5. It does not prove successful ring-3
copy-out, an ancestor permission refusal, or SMP progress. The stale note
bullet at `docs/NOTE-2026-12-07-ot128-t0-tier-picker.md:96` still says the CPU
count "matches"; the actual oracle is the range check.

**Finding F4:** `tools/xtask/src/main.rs:15509` says the runtime module has
"no scheduler or per-CPU state" and adds it to NON_CORE_PATHS at `:15511`.
But `kernel/src/machine_report.rs:73` reads per-CPU identity/readiness, and
`:58` invokes an IRQ-off global allocator traversal. A future diff changing
only `cores_up` or `free_bytes` in that file is explicitly non-core via
`path_is_core` (`tools/xtask/src/main.rs:15549`) and can select the quick tier,
where an otherwise unclassified new kernel path fails closed to full-alone.
Concrete input is a one-file change replacing the ready-bit predicate at
`machine_report.rs:77` or expanding the locked census at `:58`: neither
requires a full-alone gate under this whitelist. Keep the pure
machine_report_logic file non-core if desired, but classify the runtime
measurement module as core. The current three-commit diff still has other
core paths and therefore this does not demonstrate it escaped full-alone;
it weakens future coverage for exactly the new SMP/allocator seam.

## Validation actually performed

- `cargo test -p machine-report-logic-tests --offline` at detached f257f2b18:
  **15 passed, 0 failed**, doc tests empty.
- Independent literal-byte/offset verification: all seven fields and 40 bytes
  match, without invoking the encoder.
- Independent transitive default/product feature-closure checks: feature absent.
- Compiled and ran the target's actual `CORE_PATHS`, `NON_CORE_PATHS` and
  `path_is_core` in an isolated host program: runtime machine_report is
  `Some(false)` (non-core), while mm/pmap is `Some(true)`.
- `git diff --check 3c8953bcd..f257f2b18`: clean.
- Full three-commit diff, allocator implementation, pmap lock/mutation paths,
  ready-bit transitions and pitfall-bank review.

No QEMU run (qemu-system-x86_64 and xorriso are unavailable here), no new
kernel build, no close-gate run, no byte-identity comparison, and no disk
reclaim. The commit message's claimed local scenario PASS is Seat N's report,
not a run independently reproduced in this RETURN. Keep T0b open for F1–F4;
preserve the item-5 fingerprint warning for T0c.

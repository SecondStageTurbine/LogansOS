<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 808 — Janus narrow T0b re-check

**Verdict: F3's quiesce/rejoin defect is CLOSED; the record-contract subcheck is OPEN (P3 documentation). F1, F2 and F4 remain CLOSED.** No remaining execution-safety failure was found in the requested interleaving. The shared ABI documentation still describes a different feature membership from the implementation.

Fetched origin, read `Plans/DISPATCH-standing-review-relay.md` and relay 808 in `Plans/RELAY-QUEUE.md`, and reviewed exactly `be385d446..bc17c68c79522244ded8283c21fbb5a4ef1d3714` (one commit). The fetched `origin/claude/ot128-t0-tier-picker` tip was that endpoint. Implementation line numbers below refer to **bc17c68c7**. This RETURN branch starts at `origin/main` = `2b80e8af42dea29c3bec199bf43f2f5ffdfa4f9f` and changes only this file.

Semantic search at `http://127.0.0.1:8404/health` refused connection; used direct reads.

## 1. Quiesce during spawn — CLOSED

`kernel/src/sched/process.rs:4654` withdraws shootdown readiness during spawn and `:4792` resumes it. Withdrawal and resumption change only readiness (`kernel/src/mm/tlb_shootdown.rs:72`, `:46`), not the new admitted flag. `kernel/src/machine_report.rs:118` now intersects every observed admitted record at `:119` independently of the ready/count branch at `:121`.

Replayed the relay-792 sequence: CPU 0 and CPUs 2–3 have mask 1; admitted CPU 1 has mask 0, withdraws ready, and rejoins before the report returns. Its sticky flag remains true throughout, so its zero still vetoes AVX2. The exact sampling function in a host fixture returned `(cores=3, features=0)` even when the readiness callback restored CPU 1 immediately after returning false for its sample. Returning `(3,1)` is no longer possible through the reported loss-of-membership path. This closes the specific already-admitted CPU interleaving; it is not a new hotplug or cached-report lifetime guarantee.

## 2. Payload publication — CLOSED

`kernel/src/machine_report.rs:38` stores the AtomicU32 payload Relaxed, followed by the admitted flag's Release store at `:39`. The reader's Acquire load at `:118`, when it observes true, synchronizes with that publication; the subsequent Relaxed payload load at `:119` sees the initialized record. Both arrays start at zero/false (`:15`, `:21`), and there is no flag clear or subsequent payload rewrite in the lifecycle. The once-only call sites remain BSP `kernel/src/sched/scheduler.rs:402` before `:403`, and AP `:502` before `:503`. No initialization path was added by this commit. The reader no longer needs readiness to publish the payload.

This is a memory-ordering source argument, not a claim that a host run exhaustively tests weak-memory executions. The legitimate initialized mask 0 is distinct from an unset record through the flag.

## 3. Different memberships and consumer meaning — OPEN (P3 documentation)

The implementation states the distinction accurately at `kernel/src/machine_report.rs:99`–`:111`: count is the caller plus observed-ready reported CPUs; features include every admitted CPU, including a quiesced CPU. The design note states persistent feature membership at `docs/NOTE-2026-12-07-ot128-t0-tier-picker.md:83`–`:89`, the transient count at `:114`–`:119`, and the fingerprint limitation at `:152`–`:156`.

**Remaining inconsistency:** the actual shared record table at `kernel/src/machine_report_logic.rs:14` still defines offset 4 as “CPU features usable now on every CPU up, the intersection”, alongside the ready-set count at `:17`. This is the documentation libneo directly re-exports (`userland/libneo/src/lib.rs:70`–`:74`), and the syscall wrapper points consumers to that record (`:1623`, `:1637`). The public record's meaning does not state the different memberships, despite the runtime/design documentation doing so.

Concrete misleading input: ready CPUs 0, 2 and 3 each support AVX2; admitted CPU 1 lacks it and is quiesced. The record is `(cores_online=3, features=0)`. A consumer following the shared table's exact-intersection description can conclude that one of those three up CPUs lacks AVX2, although all three support it. The actual mask is conservative for execution, so this wording does not resurrect unsupported-instruction execution. It can mislead capability/availability explanations or policy based on an assumed common membership. No current tier-picker integration consuming this wrapper was found; the fingerprint warning remains a future T0c constraint, not a new implemented consumer failure.

Update the shared offset-4 description to the caller's current features intersected with every persistently admitted CPU's recorded features, explicitly independent of the offset-24 ready snapshot. This is a documentation correction; no wire-layout change is needed. Until then, checklist item 3 remains open, while the original F3 runtime defect is closed.

## 4. New discriminator and ready-membership mutation — CLOSED

`kernel/src/machine_report.rs:135`–`:136` runs the same production pass with CPU 1 forced to read as not ready. The new harness leg at `kernel/src/test_harness.rs:38327`–`:38338` requires unchanged features and a count reduced by one. The heterogeneous setup records no AVX2 on CPU 1 (`machine_report.rs:32`–`:34`), and its baseline checks that CPU 1 is ready and AVX2 absent (`test_harness.rs:38317`–`:38319`).

Independently compiled the exact `record_this_cpu`, `cpus_up_with`, and `cpus_up_without_for_test` bodies using rustc with four-CPU CPUID/readiness stubs and the hetero cfg enabled. All four records were initialized through the real recording body. The new predicate passed: baseline `(4,0)`, forced-not-ready `(3,0)`. The rejoin sequence in item 1 also passed.

Then changed only feature-membership selection in the fixture from the admitted Acquire load to `ready(c)`, retaining payload intersection and count logic. Baseline remained `(4,0)`; forced-not-ready became `(3,1)`, and the same new predicate failed with `machine_report_quiesced_cpu_dropped` (exit 101). Thus the new leg discriminates the actual bug in the heterogeneous configuration. A homogeneous mask alone would not discriminate feature omission. These are my host results; the design note's QEMU failure at `:87`–`:88` is Seat N's reported result, not mine. The host oracle uses deterministic ready bits; it does not establish the stability of every real on-target count between the two snapshots.

## 5. Prior closures — CLOSED individually

- **F1 CLOSED:** `kernel/src/mm/pmap.rs:1166`–`:1182` still requires PRESENT, USER_ACCESSIBLE and WRITABLE at all four levels and rejects huge ancestors. The first pass validates all pages at `:1118` before the copy at `:1128`, retaining the same pmap guard. This file and the existing ancestor-refusal legs are unchanged; the new scenario leg removes no old assertions.
- **F2 CLOSED:** `kernel/src/machine_report.rs:95`–`:96` retains the maintained-count census. `kernel/src/mm/frame.rs:236`, `:267`, `:299` still maintain push/pop/unlink counts; `:620`–`:625` sums the primary and at most two admitted zones (`:431`). Allocator code, IRQ-off wrapper (`kernel/src/mm/mod.rs:461`–`:466`), feature wiring and scheduler hooks are byte-for-byte unchanged in this range. No new list traversal, allocator lock, allocation, IPI or wait was added to measurement.
- **F4 CLOSED:** runtime `kernel/src/machine_report.rs` remains in `tools/xtask/src/main.rs:15468` CORE_PATHS; only the pure logic is non-core at `:15514`. The classification assertions remain at `:32811`–`:32813`. The classifier file is unchanged in this range.

## Prior art and concurrency bank — CLOSED

The required survey remains present at `docs/NOTE-2026-12-07-ot128-t0-tier-picker.md:184`–`:192`: llama.cpp and Ollama, named paths/symbols, fit limits, ideas taken, MIT licences, dated commits and no copied code. Its entries are unchanged; I checked their applicability to the recorded design, not upstream repository histories anew.

Read the relevant bank entries: CP-17 (`docs/concurrency-pitfalls.md:602`) supplies the payload-before-Release/Acquire discipline, now followed directly by the admitted flag. Persistent membership is used only for immutable capability vetoes, not as a proxy for current IPI serviceability; shootdown readiness remains separate. CP-79 (`:3680`) requires a per-CPU capability census rather than assuming BSP uniformity; the sticky per-CPU intersection preserves the known veto across temporary quiescence. The change adds atomic stores/loads only; AP bring-up scheduling, CPUID intrinsics, rejection paths and shootdown handshakes are unchanged. The runtime synchronization claims hold for the requested re-check; the shared-record wording exception is item 3.

## Validation and limits

Ran fetch, dispatch/queue reads, full one-commit diff, direct endpoint source review, unchanged-file comparisons for the prior closures, `git diff --check be385d446 bc17c68c7` (clean), and the exact-function host fixture plus ready-membership mutation above. Did not run QEMU (qemu-system-x86_64 and xorriso are unavailable), a kernel build, Cargo tests, product byte-identity builds, or a close gate. Prior relay-792 test results were read for context and are not new test runs here.

Cleanup: removed the temporary `.relay808-*` fixture directory and all its sources/binaries inside this worker; created no throwaway checkout/worktree or external build output, and ran no Cargo build requiring `cargo clean`.

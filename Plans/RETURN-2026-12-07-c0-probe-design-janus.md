<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 699 — C0 probe design read (Janus)

Reviewed `claude/ot128-c0-perf-probe` at `9fae2fb277741fe999a630b2a7ce70198ccdb7ff`.
**Verdict: design changes required before implementation clearance.** Items 1, 2, 3 and 5 FAIL/open;
item 4 PASS as a design requirement. This is a docs-only design read, not a finding that unbuilt code
already contains these bugs, and not clearance of the eventual SMP implementation.

The requested dispatch-read command was run. Its Relay 636 body concerns M1 and names Chad's branch/RETURN;
Relay 699's actual assignment is `Plans/RELAY-QUEUE.md:537` on main `fce428a75` and the user instruction.
This RETURN therefore uses the specified `codex/c0-probe-design-janus` branch and Relay 699 filename.
RAG health at `127.0.0.1:8404` refused the connection; direct source reads used instead.
All NOTE line references below are at `9fae2fb27`. Executor, scheduler, Cargo and pitfalls references are
at that revision too (the executor and pitfalls files also compare unchanged against main `fce428a75`).

## 1. Existing matmul scheduling, stealing, wake and completion — FAIL/open

The intended feature-off contract is correct: NOTE **How it runs**, `docs/NOTE-2026-12-07-ot128-c0-probe.md:21`
and **Kill-switch**, `:40`, require a cfg-only variant and an identical product build. No implementation
change exists at this revision. However, **How it runs**, `:32`, requires targeted one-thread AP work
without defining how it fits the current executor:

- `kernel/src/ai/par_matmul.rs:739` runs every `parts <= 1` job inline on the caller, without publishing
  an AP slot. `:752` publishes contiguous slots `1..parts`; `:768` always executes partition zero inline.
  `:792` joins the same contiguous AP slots. There is no sparse CPU selection parameter.
- Concrete input: BSP is Core, CPU 6 is Atom, request one Atom thread. Existing `run_job(..., parts=1, ...)`
  measures the BSP. Publishing only slot 6 while retaining that one-part join would not wait for slot 6.
  Increasing `parts` to 7 schedules additional CPUs and changes the requested experiment.

Specify a feature-only targeted probe submission path that serializes with the existing `PAR_BUSY`,
publishes and drains exactly its selected slots, and leaves the existing matmul publication/join path,
CAS orderings, grace, counters, thread-count policy and scheduler hooks unchanged. An equivalent probe-only
branch is acceptable; no new wake/scheduling policy for old jobs. Save/restore any probe changes to
`THREAD_COUNT` (`:379`), or pass a probe-local count. Do not silently fall back on contention: `:739`
also serializes a busy job inline, which must invalidate a claimed multi-thread measurement.

The existing shared idle hook is `kernel/src/sched/scheduler.rs:528`, called at `:511` and `:2029`;
its placement before the IF-off halt check must remain unchanged. Relevant rules are CP-19/20/22/28
(`docs/concurrency-pitfalls.md:844`, `:881`, `:941`, `:1086`) and CP-11/12/26 (`:453`, `:566`, `:1037`).
Feature-off binary identity is a required future measurement, not proved by a NOTE. Feature-on matmul
behavior also needs review/parity coverage; adding an enum variant alone does not prove it.

## 2. Partition safety and stolen work — FAIL/open (steal reporting design passes)

NOTE **How it runs**, `:25`–`:35`, and **Review**, `:62`, correctly put CPU identity in the executor,
provide per-partition storage, mark `stolen=N`, exclude stolen measurements from averaging, and promise
no new lock plus drain-before-refill. Those are the right foundations.

The missing contract is a finite work bound and a complete lock/allocation-free partition boundary:

- Allocate/map/initialize the buddy buffer and fixed result slots before publication; release them only
  after every selected partition drains. Buddy allocation, page mapping, console printing, log flushing,
  formatting with allocation, model inference and nested fork-joins must never occur in `Probe` execution.
  Arthur's prefill runs outside a probe partition. NOTE `:34` says where memory comes from, but does not
  explicitly place allocation or fault-free initialization before publication.
- Specify maximum bytes, passes and VNNI iterations, checked arithmetic and a finite instruction-count
  fallback independent of timer/TSC availability. A register loop has no stated bound in NOTE `:26`.
  Concrete counterexample admitted by the text: a VNNI loop waiting for calibrated elapsed time when
  `tsc_hz=0`; or a partition allocating while its publisher holds an allocator-related resource.
- A stolen partition must check the *stealing CPU*, produce one exclusive result slot, and take the same
  completion path on success and unsupported/error results. Capture successful steal CAS counts per run,
  not just a lifetime total. Record assigned slot and actual CPU so a changed placement is explicit.

Existing safety to retain: `kernel/src/ai/par_matmul.rs:761` publishes with Release, `:924` claims with
AcqRel, `:945` completes with Release, and `:801` observes completion with Acquire. The BSP steal path
claims at `:844` and completes at `:862`. Results/buffers cannot be reused before this chain finishes.
`run_disjoint` (`:686`) currently builds an exclusive `f32` output slice before dispatch; specify how the
probe's metadata results obey that slice contract or use a probe-only dispatch before constructing it.
Do not overlay a result structure with a live aliased `&mut [f32]`.

Crucially, steal-back handles only **unclaimed** work. A claimed unfinished partition can only Spin or
Halt (`kernel/src/ai/par_matmul_logic.rs:62`), and `kernel/src/ai/par_matmul.rs:866` panics rather than
returning into UAF. The BSP's inline stolen computation has no join timeout interrupting its own loop.
Thus P1 does not establish bounded completion. Preserve fail-stop, do not convert it to timeout-return,
and bound the probe itself. CP-19's explicit claim-then-park warning is at
`docs/concurrency-pitfalls.md:874`; CP-25/26 at `:1014`/`:1037`, CP-29 at `:1113`, CP-71 at `:3431`,
and CP-80 at `:3723` also apply. A spin backstop is not a wall-clock bound.

## 3. Same-CPU identification, VNNI execution and #UD guards — FAIL/open

NOTE **How it runs**, `:25`, deliberately identifies inside the partition, which is necessary and
handles BSP steals correctly if repeated there. NOTE P3 (`:51`) names AVX-VNNI and XCR0 but leaves the
full capability sequence and CPU-stability mechanism unspecified.

Require a probe-only, non-yielding CPU-stable region spanning local identity, local guards, both timing
stamps, the kernel and result capture. Do not change matmul preemption semantics globally. The existing
`kernel/src/sched/scheduler.rs:83` provides `disable_preemption()` with interrupts still enabled; its
contract forbids cooperative context switches and `:1453` makes timer preemption honor it. A documented
proof from pinned executor context is another option. Mere adjacency of CPUID and compute is not such a
proof. AP polling currently enters from IF-on code (`:2025`); the NOTE does not specify boot placement
or rule out preemption/migration of the caller. Recheck actual CPU at completion as a diagnostic, but an
end-ID equality check alone cannot exclude an out-and-back migration. ISR time can still perturb timing.

Use the existing local guard sequence as the reference, not a BSP result or a type-wide assumption:

1. Check supported basic leaves before `0x1A` and before leaf 7. Unknown/zero type must remain unknown.
2. Check XSAVE/OSXSAVE and AVX before executing XGETBV; do not attempt to print XCR0 by reading it on a CPU
   lacking OSXSAVE. Require XCR0 XMM and YMM state and the kernel's compatible vector-save policy.
3. Check leaf 7 subleaf availability, AVX2 for any AVX2 helper instructions, and CPUID.(7,1):EAX[4]
   AVX-VNNI on the executing CPU. Use VEX AVX-VNNI `vpdpbusd`, not an EVEX AVX-512 form requiring extra
   capability/state bits. Keep feature-enabled instructions in a guarded target-feature function.

References: `kernel/src/ai/ops/qk_matmul.rs:2029` checks OSXSAVE/AVX before XGETBV (`:2038`), then
XCR0 and leaf 7; `:1453` checks subleaf 1 and AVX-VNNI; `:1488` states the same-CPU precondition.
CP-79 (`docs/concurrency-pitfalls.md:3680`) forbids the cross-CPU capability assumption; CP-108 (`:4768`)
requires compatible per-CPU save state. Concrete bad inputs: AVX-VNNI advertised but OSXSAVE absent
(XGETBV itself can #UD), or XCR0 lacking YMM on the actual executor after using a BSP check.

The design also promises three classes P/E/LP-E (`NOTE:10`) but defines only two type values (`:25`).
Specify how the two Atom subclasses are distinguished using supported topology/model evidence, or
report the measured raw type/CPU without claiming separate E and LP-E ceilings. Do not derive a CPU's
class from its slot number. A stolen identify pass cannot establish the absent AP's type.

## 4. Compile-time refusal in product builds — PASS (design only)

NOTE **How it runs**, `:21`, explicitly requires a `compile_error!` for the resolved product feature
combination. That satisfies the requested design requirement. Put the guard in an always-compiled module:
`#[cfg(all(feature = "arthur-perf-probe", feature = "product"))] compile_error!(...)`.
`kernel/Cargo.toml:265` makes desktop imply product, and
`tools/xtask/src/main.rs:8943` starts the shipping image feature set with desktop. A guard only in an
optional module could disappear with the module and is insufficient.

The cited control precedent is `kernel/src/drivers/block/mod.rs:1052`; copy its resolved-feature approach,
not its full refusal set: refusing `fb-progress-console` or all bare-metal builds would defeat this
physical-machine probe. The dedicated measurement image must select diagnostic/model dependencies
without enabling product, and the feature must imply threaded-matmul so its executor is compiled.
Implementation acceptance still needs positive probe build, negative probe+product and probe+desktop
builds for the intended compile error, plus the feature-off product identity check. No build was claimed
or run for this docs-only revision.

## 5. P1–P8 blind-machine discriminators and missing modes — FAIL/open

The promised console and sink fan-out (`NOTE` **What C0 prints**, `:16`) is appropriate. Audit by row:

| Row / NOTE line | Verdict | Discriminator and required clarification |
|---|---|---|
| P1 / 49 | PASS | `stolen=N` plus actual CPU per partition exposes unclaimed AP work executed by BSP. Include assigned CPU and invalidate the nominal parallel/type result. |
| P2 / 50 | PASS | `type=?` and explicit per-type skip reason survive without serial. Check max basic leaf first; include raw leaf values. |
| P3 / 51 | FAIL/open | `vnni=absent` is observable, but bits/XCR0 alone omit unsafe XGETBV and exact instruction-encoding prerequisites; use item 3's ordered local guards and print `xcr0=unreadable` where appropriate. |
| P4 / 52 | FAIL/open | First allocation failure and smaller bytes are visible, but there is no terminal outcome when *every* size fails. Specify bounded descending sizes, minimum, then `bw=skip reason=nomem`; print actual working-set bytes and flag cache-sized fallback results. |
| P5 / 53 | FAIL/open | `tsc_hz=0` conflates non-invariant TSC and missing calibration. A boot-log rate cannot reliably recover elapsed time for a non-invariant TSC, and may be absent when uncalibrated. Print invariant flag, calibration validity/source and raw cycles separately; suppress GB/s without a usable rate. |
| P6 / 54 | PASS | Printed clamped count exposes oversubscription. Include requested and effective counts, and actual CPU list; count alone does not prove distinct executors. |
| P7 / 55 | FAIL/open | A generic `start` identifies only the subtest, not unclaimed vs claimed/stalled vs faulted work. Staging in a sink does not establish durability before a hang. Give every start/end a run ID, kernel, size/count and target set; ensure the start is visible before publication. |
| P8 / 56 | PASS | Keep both repetitions for both prompt lengths. Label prompt length and repetition so the four records are unambiguous. |

**Missing mode P9: AP claims work, then never completes (or faults).** This is different from P1's
never-claimed AP. Neither a final stolen count nor a final CPU list is produced if join never finishes.
Add an externally observable watchdog/fail-stop record with run ID, assigned slot, claimed/pending/done
state and executor identity published before the measured loop. It must avoid locks in partitions or
unsafe recovery of live output. Retain the F1 panic; do not re-steal claimed work. Relevant source is
`kernel/src/ai/par_matmul.rs:783` and `:866`; CP-19 (`docs/concurrency-pitfalls.md:874`) names precisely this
case. A last generic `start` cannot distinguish it from a wedged inline BSP computation.

Also add explicit outcomes for a stolen/missing type-identification partition, inseparable E/LP-E
classification, and absent/refused boot model or failed 512-token prefill (currently `NOTE:36` assumes
the boot model exists). Print skip/error reasons and continue independent bandwidth/VNNI work. For
measurement validity, record common run elapsed time for aggregate bandwidth, actual bytes read and
loop counts, ordered timing boundaries, and whether all requested workers participated; summing
per-thread rates can falsely call serialized work parallel throughput.

Start/end/failure messages and sink persistence belong outside partitions and outside IF-off or held-lock
sections. `docs/concurrency-pitfalls.md:3433` explains why flushing there can create the very deadlock
the probe is trying to diagnose. Prove console visibility and sink behavior in the eventual boot scenario;
a serial-format-only check (`NOTE:42`) is insufficient evidence for a no-serial machine.

## Validation and disposition

Read the full NOTE, the executor including publication/claim/inline fallback/steal/completion/fail-stop,
its pure barrier policy, both scheduler poll sites and preemption guard, local AVX2/VNNI checks, product
feature closure, and the relevant concurrency-pitfall sections. Confirmed the reviewed commit adds only
the 62-line NOTE. No code edited, no close-gate, no hardware run, no disk reclaim. `git diff --check`
is the appropriate local check for this RETURN. The future implementation remains branch-only and
requires another SMP review after the design gaps are closed.

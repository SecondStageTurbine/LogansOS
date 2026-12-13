<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 749 — OT-128 C0 probe second re-check (Janus)

Reviewed `claude/ot128-c0-perf-probe` at `2b47a52d4`, including both commits in
`d6e5c3d2c..2b47a52d4`: the pitfall table `c26a10868` and implementation follow-up
`2b47a52d4`. All code and NOTE line numbers below refer to that head.

**Verdict: changes still required, narrowly. 1a, 5a, 5b, 5c and 7 CLOSED.
1b's rejected-target refusal is CLOSED; its stable-admission account and scenario
remain OPEN. 6's inventory is complete, but several claimed discriminators remain
OPEN as evidence claims. Ownership and drain-or-fail-stop lifetime safety remain closed.**

Ran the requested fetch and dispatch read. That file still describes unrelated relay-636
M1 work. `Plans/RELAY-QUEUE.md:585` at main `ab0537b23` explicitly makes the relay-749
queue line the task and supplies this RETURN path and branch; those are followed.
RAG health refused the connection. Used direct reads of the known files and exact-symbol
searches. This RETURN changes documentation only.

## 1a — CLOSED: targeted grace and its wiring discriminator

`kernel/src/ai/par_matmul.rs:668` takes `rdtsc_after_stores()` after all pending Release
stores, exactly like `run_job` at `:1111`. The helper at `:118` uses the existing
MFENCE/LFENCE/RDTSC publication boundary. `:689` measures elapsed from that stamp;
`:695` calls `past_steal_grace` with `grace_inputs()` and the spin count.
`kernel/src/ai/par_matmul_logic.rs:78` falls back to spins when hz is zero; without
the time feature the targeted branch uses spins directly (`par_matmul.rs:707`).
The production helper inputs remain the same (`:207`).

The new feature implies the probe, time grace and LAPIC timer (`kernel/Cargo.toml:1952`).
The actual successful targeted CAS records its decision's elapsed cycles and spins
(`par_matmul.rs:722`), rather than testing a detached helper. The held-slot leg sets
1 GHz / 1000 us, checks the elapsed lower bound, and rejects a decision at or beyond
2,000,000 spins (`kernel/src/test_harness.rs:28405`, `:28428`, `:28431`). The control selects the
old spin branch in this join (`par_matmul.rs:709`); that successful steal necessarily
records the threshold count and fails `spin_grace_decided`. Scenario registration and
format checking include the new scenario (`tools/xtask/src/main.rs:6773`, `:26708`).
This does use raw TSC cycles to check “not early,” but its decisive old-wiring rejection
is a spin-count comparison, not a host elapsed-time deadline. QEMU execution was not
available here; the NOTE's local run/control numbers are author evidence, not mine.

## 1b — OPEN in census stability; refusal itself CLOSED

`kernel/src/ai/par_matmul.rs:616` captures the caller and accepts only caller-or-ready,
within the reported bound and without duplicates. `Targets` is returned at `:626`,
before PAR_BUSY, descriptors or output are touched. An AP rejected by the save-policy
check (`kernel/src/arch/x86_64/smp.rs:320`) never initializes its readiness bit and is
refused. Boot enumeration now preserves actual CPU IDs through results and representative
selection (`kernel/src/ai/perf_probe.rs:433`, `:475`, `:509`), fixing the count-as-mask bug.

**Meaning of the flag:** it is a useful conservative boot-time readiness filter, not an
immutable admission record or proof that an AP has already polled. It starts false
(`kernel/src/arch/x86_64/per_cpu.rs:104`); publication is AcqRel and the reader is Acquire
(`:278`, `:285`). The AP installs its scheduler, signals APS_READY, enables interrupts,
then sets the bit immediately **before** entering the poll loop
(`kernel/src/sched/scheduler.rs:486`, `:493`, `:496`, `:497`, `:511`). A true observation
therefore sees completed initialization, but need not follow the first poll. It does
not promise that IF is currently enabled or that the CPU cannot stall subsequently.
The existing steal/F1 policy still handles lack of progress safely.

**It can be read before the set is stable.** Bring-up waits for APS_READY, whose Release
increment precedes the readiness-bit store (`smp.rs:81`, `:245`, `:295`); Acquire on that
counter cannot order a later store. The degraded timeout path also proceeds without
waiting for every AP (`:271`, `:304`). There is no later readiness-set barrier before
`main.rs:1043` invokes the probe. Nor is this bit generally monotonic: shootdown quiesce
withdraws it and resume republishes it, even before STI on resume
(`kernel/src/mm/tlb_shootdown.rs:46`, `:49`, `:68`); shutdown can clear it at `:92`.
These later uses do not create a rejected-AP acceptance hole in the boot probe, but do
invalidate the NOTE's general “set only ... entered its poll loop” characterization
(`docs/NOTE-2026-12-07-ot128-c0-probe.md:30`).

**Concrete schedule:** CPU 3 finishes scheduler init, increments APS_READY at
`scheduler.rs:493`, then is descheduled by the host before `:497`. BSP clears bring-up,
reaches the probe and snapshots CPUs 0/1/2 at `perf_probe.rs:434`. CPU 3 resumes and sets
its bit while bandwidth runs. The harness later recounts four ready CPUs
(`test_harness.rs:28335`) and fails `probe_cpu_count` at `:28351` although the probe
correctly measured its three-CPU snapshot. `admitted=3` is not a final census.

A related sparse-ID discriminator still uses the old assumption: with reported IDs
0..4 and CPU 1 rejected, four admitted CPUs pass `test_harness.rs:28391`, but the leg
submits literal `[0,1,2,3]` at `:28394` and fails `probe_steal_leg_refused`, because the
new validation correctly rejects CPU 1. The boot path itself uses the right sparse list.

Close this by defining and recording a bounded boot admission/snapshot policy, comparing
the scenario to that same snapshot, and selecting actual eligible IDs for its legs.
Alternatively establish a readiness completion handshake before claiming a final census,
with explicit handling of rejected/timed-out APs. No unbounded wait is needed or justified.

## 5a — CLOSED: rates require invariant, calibrated TSC

`kernel/src/ai/perf_probe.rs:442` reads the calibration and guarded invariant bit;
`:449` makes the conversion rate zero if non-invariant, and `:465` passes that value
on to both bandwidth and VNNI (`:523`). Zero calibration likewise stays zero.
`centi_gbps` returns None at `:531`, both bandwidth row types format it with OrNa
(`:618`, `:641`), and VNNI's conversion requires nonzero hz at `:668` and formats
None at `:682`. OrNa prints `na` (`:344`). All retain their independently computed
raw cycles (`:610`, `:632`, `:666`). Refused VNNI still correctly has zero cycles.
This closes the requested conversion issue; invariance alone is not a new proof of
cross-CPU TSC synchronization for the existing aggregate-span measurement.

## 5b — CLOSED: ordered measured-work boundaries

`kernel/src/ai/perf_probe.rs:165` implements MFENCE; LFENCE; RDTSC; LFENCE, without
nomem or pure. The leading fences make the end timestamp follow older measured loads
and execution, and drain prior stores; the trailing LFENCE prevents later measured
instructions from executing ahead of the start timestamp. Both stream boundaries
(`:232`, `:242`) and VNNI boundaries (`:251`, `:257`) call it. The memory clobber also
constrains compiler motion of the stream accesses; the VNNI loop remains the separate
target-feature call between stamps (`:256`, `:282`). This is the appropriate Intel
ordering sequence for the stated Zenbook measurement. It includes fence overhead and
interrupt time; it does not synchronize different CPUs' TSCs or measure only useful work.

## 5c — CLOSED: wait reset and per-unit witness

After winning PAR_BUSY, each current unit's witness is reset Relaxed before publication
(`kernel/src/ai/par_matmul.rs:639`). Publication Release and the claim's Acquire carry
that reset to the executor. Wait attribution is reset before publication/inline work
(`:649`) and after all joins, before releasing PAR_BUSY (`:756`). A refused Busy call
appropriately does not reset another active job's attribution.

The executor writes phase 1 with its CPU ID inside the preemption guard before identity,
guards or measured work (`:997`), then phase 2 after capturing status, times and end CPU
(`:1005`), both Release. The F1 branch reads Acquire and prints phase/executor (`:740`).
The witness getter is also Acquire (`:414`); the scenario checks phase 2 and the expected
executor (`test_harness.rs:28456`). No allocation or logging was introduced into units.
An AP that claims and stalls before entering the arm leaves phase 0: executor bits 0
then mean “not recorded,” not evidence that CPU 0 executed it. The panic separately names
the claimed target. Phase 2 means captured, not retired; done remains the lifetime fence.

## 6 — OPEN only in the claimed evidence; inventory and structural guards now present

The table at `docs/NOTE-2026-12-07-ot128-c0-probe.md:239` covers every requested class:

| Class | Re-check |
|---|---|
| CP-11/12/26 (`:241`) | Release/Acquire, serialized reuse and F1 wiring are correct. Its asserted per-run result/reuse check is overstated; see below. |
| CP-19/20 (`:242`) | Now explicitly distinguishes never-claimed steal from claimed-then-stalled F1 and names both unchanged poll sites. The boot all-AP/no-steal observation is not a scenario requirement. |
| CP-22/28 (`:243`) | CLOSED: unchanged scheduler comparison is a valid structural discriminator for the unchanged IF-off re-check and sti/hlt pair. |
| CP-25 (`:244`) | CLOSED: states the queued-work/timer schedule and accepts count-bounded, not tick-bounded, delay under the guard. Printed cycles observe completed work, not a guaranteed wall-clock upper bound. |
| CP-29/71 (`:245`, `:246`) | CLOSED: the partition call boundary is an explicit review discriminator for allocation, mapping, locks or printing; output is outside units. Panic remains the separate terminal path. |
| CP-79 (`:247`) | Local guard-before-instruction structure is correct; a stolen VNNI guard-refusal observation is not exercised by the held Identify leg. |
| CP-80 (`:248`) | CLOSED: targeted wiring/control now discriminates spin grace, as item 1a. |
| CP-108 (`:249`) | Existing rejection scenario is identified and rejected targets are now excluded. The final admitted-count claim has item 1b's limitation. |

**Concrete missed reuse defect:** after a completed single-target bandwidth run, imagine
a regression lets the next reuse return that prior unit's nine words without recomputing.
The words contain timestamps, CPU/identity and status, but no run/kernel/generation tag
(`perf_probe.rs:392`); both runs have the same CPU and kernel. The next printed run ID
comes from submit's counter (`:356`), not those words. Row counts and the format parser
still pass. Even correct warm-up/timed reuse does not check every unit against an
independent expected result. Thus NOTE `:241`'s claim that a stale word necessarily shows
a previous CPU or kernel is false. This is a missing discriminator, not a found ordering
bug in the retained Release/Acquire implementation.

**Concrete poll-seam schedule:** CPU 3 does not reach the boot Identify poll before the
grace; BSP steals it. Other CPUs identify, counts/rows remain valid, and
`test_harness.rs:28357` explicitly allows incomplete participation. CPU 3 resumes for
the later held-slot leg and that leg passes. Therefore a green scenario does not prove
NOTE `:242`'s claimed boot observation “every admitted AP ... own CPU with steals=0.”
The unchanged-hook source comparison remains valid; label the serial observation as
something to inspect, or actually assert the property in a dedicated seam test.

**Concrete CP-79 blind spot:** make an AP busy until a VNNI submission is stolen; the
executing CPU must perform its own guard. The deterministic held-slot scenario currently
submits Identify (`test_harness.rs:28414`), while ordinary QEMU VNNI refusal need not be
stolen. A regression using a type/BSP capability result on a heterogeneous stolen executor
could pass these homogeneous/refusal runs. The source boundary proves the current local
check, but the table must not describe that as an executed stolen-VNNI discriminator.
State the review proof and unrun adversarial observation separately, or add that leg.

## 7 — CLOSED: retained findings and production behavior

- Item 2: fixed bandwidth/iteration bounds remain (`perf_probe.rs:37`, `:46`, `:234`,
  `:291`); result storage is allocated before publication (`:364`), buffer/table before
  runs (`:551`), and blocks freed after the final join (`:649`). Nine-word disjoint
  slices remain at `par_matmul.rs:1034`; no worker allocation, locks, mapping or prints.
- Item 3: the guard encloses CPU identity, local CPUID/XGETBV checks, loop and both
  stamps (`par_matmul.rs:995`; `perf_probe.rs:188`). It still drops before copying the
  captured local array, and the NOTE now says so (`:137`). Failed guards return before
  VNNI (`perf_probe.rs:248`); own-CPU filtering and sparse representative selection
  exclude stolen identities (`:475`, `:505`).
- Item 4: the unconditional compilation unit still rejects probe+product
  (`main.rs:36`), desktop still implies product (`Cargo.toml:264`), and module/boot call
  remain feature gated (`ai/mod.rs:77`, `main.rs:1042`). No refusal check was altered.
- Ownership/lifetime: validation precedes the shared AcqRel/Acquire busy CAS
  (`par_matmul.rs:629`); publish/join use the same actual IDs (`:655`, `:678`). A steal
  racing an AP claim has one CAS winner (`:717`, `:1275`). Losing to a claimed executor
  never recomputes it; done Acquire drains it or F1 panics, never returns under it
  (`:684`, `:737`). Output precedes AP done Release (`:1292`, `:1296`). Busy is released
  only after all published units drain (`:760`).
- Extracted and compared complete function bodies: `run_job` and `ap_poll` are both
  text-identical to `d6e5c3d2c`. Scheduler, barrier-policy, main and ai/mod files are
  also identical. The older probe-only held-slot extension remains test-only. The new
  shared override/counter cfg alternatives require the new probe test feature; they
  do not change production run_job inputs or behavior. All new executable code is
  probe/test gated, preserving feature-off behavior.

## Validation

- `cargo test -p xtask perf_probe -- --nocapture`: 16 pass.
- `cargo test -p ai-ops-tests steal_grace -- --nocapture`: 2 pass.
- `cargo test -p ai-ops-tests ot34_barrier_action_is_fail_stop_never_frees_under_live_executor -- --nocapture`: 1 pass.
- From kernel/: `cargo check --features neo-test-perf-probe-grace-time -Zjson-target-spec`:
  passes with warnings.
- Independent feature-off release builds at both `d6e5c3d2c` and `2b47a52d4`, in
  the same temporary worktree, with `product,prefill-perf` and `-Zjson-target-spec`,
  `NEO_BUILD_ID=janus-c0-r749-off`, identical configured PIC/PIE/linker flags plus
  `-Zlocation-detail=none`: both pass with warnings. Complete ELF files compare
  byte-identical; SHA-256 for both is
  `9e5f1ef185dfc790380fe0ce2a50fdfaf3ac40123b156c245090416261969af8`.
  This independently extends relay 732's feature-off evidence across this delta;
  it is one production feature configuration, not every possible combination.
- `git diff --check d6e5c3d2c..2b47a52d4`: passes. RETURN whitespace also checked.

No QEMU executable is installed, so no integration/control/parity run was independently
repeated. No hardware measurement, close-gate run or disk reclaim. The author-reported
QEMU runs do not substitute for the missing discriminators identified above.

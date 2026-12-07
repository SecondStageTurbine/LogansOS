<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 732 — OT-128 C0 probe implementation re-check (Janus)

Reviewed `claude/ot128-c0-perf-probe`, exactly
`e270bd8d9be4efdddd9202889f95d15cb624afab..d6e5c3d2c557a7ab1d75d08b07515056ad34cad1`.
The remote branch has advanced; this verdict does not cover its later commits.
Compared the implementation with relay 699's RETURN, then checked the NOTE against that code.
All code/NOTE/pitfall line references below are at `d6e5c3d2c`.

**Verdict: changes still required. Items 2, 3 and 4 CLOSED; items 1, 5 and 6 OPEN.**
The targeted path preserves single-writer ownership and drain-or-fail-stop lifetime safety.
The remaining findings concern the grace policy, accepting offline targets, measurement validity,
watchdog attribution, and the requested pitfall/discriminator inventory.

The requested fetch/dispatch-read command was run. That dispatch still names relay 636's unrelated
M1 work and Chad's output. `Plans/RELAY-QUEUE.md:570` on main `1100707b9` contains relay 732 and
confirms the branch and RETURN filename explicitly supplied in this assignment; those are used here.
RAG health at `127.0.0.1:8404` refused the connection; direct source reads used instead.

## 1. Targeting, claim/steal and join — OPEN, with the ownership/lifetime findings CLOSED

**Closed:** `kernel/src/ai/par_matmul.rs:556` validates nonempty, bounded, unique target IDs and the
output length. `:566` takes `PAR_BUSY` with the exact `run_job` AcqRel/Acquire CAS; failure returns
`Busy` at `:570` before publishing or executing anything. The caller's own target runs inline only
after winning that guard (`:599`); contention has no inline fallback.

Publication (`:585`) and join (`:605`) traverse the same target list excluding the captured caller ID.
Each published slot receives `done=false` Relaxed, its descriptor, then `pending=true` Release
(`:590`, `:594`, `:596`). Claim/steal uses AcqRel/Acquire CAS (`:619`, AP `:1155`). AP output precedes
`done=true` Release (`:1172`, `:1176`), and the join observes completion with Acquire (`:611`).
If the AP wins the claim immediately before a steal CAS, that CAS fails; the caller spins or panics,
never computes the claimed unit a second time. If the caller wins, it completes its stolen unit
synchronously before storing done (`:625`). A claimed unfinished slot past the limit goes to the F1
panic (`:632`), not a return. `PAR_BUSY` is released only after every published slot drains (`:646`).
There is no post-publication error return that abandons another executor.

`run_job` (`:946`) compares text-identical with the base. The entire barrier-policy file and scheduler
file also compare identical. `THREAD_COUNT` and its policy are unchanged. `ap_poll`'s production path
and all its orderings are unchanged; its one textual change extends the existing **test-only** held-slot
hook to `neo-test-perf-probe` (`:1141`). Thus “ap_poll unchanged” is true for production, not literally
for every test configuration. Both scheduler poll sites remain at `kernel/src/sched/scheduler.rs:511`
and `:2029`; the latter still precedes the IF-off ready-queue check at `:2040`.

**OPEN 1a — the grace is not run_job's grace with the image's feature set.**
`kernel/src/ai/par_matmul.rs:613` always uses `spins >= STEAL_GRACE_SPINS`. With
`matmul-steal-grace-time`, `run_job` instead stamps publication (`:992`) and uses
`past_steal_grace` (`:1035`), calibrated to 50 microseconds. The probe CI image explicitly enables
that feature (`.github/workflows/ci.yml:1620`).

Concrete interleaving: a calibrated 3 GHz BSP publishes an unclaimed AP slot; after 150,000 cycles,
fewer than 2,000,000 spins have elapsed. `run_job` permits the steal; the probe keeps waiting.
The AP then polls after 60 microseconds and wins the probe unit, whereas the regular path could
already have stolen it. This retains F1 safety but changes placement/grace behavior and reintroduces
CP-80's hardware-dependent wait. Reuse the existing feature-dependent grace, publication fence/stamp
and uncalibrated fallback; cover the **targeted wiring**, not only the pure helper.

**OPEN 1b — target validation does not establish online membership.**
`kernel/src/ai/par_matmul.rs:556` uses `smp::online_cpu_count()`, but that helper actually returns
Limine's reported CPU count (`kernel/src/arch/x86_64/smp.rs:97`). Bring-up can leave an assigned ID
offline after XSAVE-policy rejection (`:260`) or skip an unaddressable AP (`:189`).

Concrete interleaving/input: Limine reports CPUs 0, 1 and 2; CPU 1 rejects the BSP's XSAVE policy and
halts, CPU 2 is admitted. `targets=[1]` passes `:562`, publishes to the offline slot, and is eventually
stolen by the BSP instead of returning `Targets`. The boot pass also enumerates every reported ID
(`kernel/src/ai/perf_probe.rs:417`). `ran_on` and the stolen-identity filter prevent a false type claim,
so this is not a #UD/UAF finding. It is an unmet “CPU isn't online is refused” contract and an inaccurate
`online`/effective-worker count. Use actual admitted/ready IDs rather than treating a count as a mask.

## 2. Work bounds, partition boundary and storage — CLOSED

`kernel/src/ai/perf_probe.rs:37` caps bandwidth at 16 blocks of 16 MiB, with a four-block floor;
`:46` fixes VNNI at 20,000,000 rounds. The block-distribution loop (`:210`), bounded cache enumeration
(`:138`), VNNI loop (`:267`), fixed thread-count list (`:44`) and representative loops all have count
bounds. TSC readings measure work; no measured loop waits for time or calibration to advance.
This is a finite work bound, not a promised wall-clock completion bound under interrupts or lost CPUs.

The buffer/block-table vectors are reserved before allocation (`:506`), blocks allocated (`:513`)
and initialized through the direct map (`:530`) before bandwidth publication. `submit` prints begin
(`:333`), allocates and initializes the raw result vector (`:340`), then submits (`:350`). Its decoded
`Vec<Unit>` is allocated **after** the join (`:362`), which is safe; the pre-publication result storage
is the `Vec<f32>`. Formatting, result prints and any decoding allocations occur outside live units.
`release(&frames)` follows every bandwidth submission/join (`:604`), and the below-minimum path frees
only blocks that were never published (`:519`). The table remains live for every reader.

Each descriptor has columns `[i,i+1)` (`kernel/src/ai/par_matmul.rs:579`) and stride 9 (`:380`);
`run_disjoint` constructs exactly `out[i*9..i*9+9]` (`:918`). The probe arm validates that length
(`:877`) and writes only those nine bit-pattern words (`:899`), with no overlaid structure.
`identity`/`run_unit` (`kernel/src/ai/perf_probe.rs:126`, `:194`) allocate, map, lock and print nothing,
perform no inference, and start no nested fork-join. Stolen units use that same completion path.

## 3. Same CPU, local guards and stolen identity — CLOSED

`kernel/src/ai/par_matmul.rs:881` acquires the existing preemption guard before reading the executing
CPU, identifying it, running the local guards/kernel and capturing both timestamps and the end CPU.
The nine values are captured into the local array through `:897` while the guard is held. Precisely:
the guard drops at `:898`, **before** copying those captured words to the output at `:899`. The NOTE's
“after the last result word” wording (`docs/NOTE-2026-12-07-ot128-c0-probe.md:79`) overstates that scope;
it does not create a guard-to-VNNI migration window or invalidate the captured identity/timestamps.

The unchanged guard is per-CPU, nestable and lock-free, leaves IF alone
(`kernel/src/sched/scheduler.rs:76`, `:86`), and timer preemption honors it (`:1453`). The unit contains
no cooperative switch. Matmul arms acquire no new guard. Interrupt time can still extend measurements.

`kernel/src/ai/perf_probe.rs:164` checks, in order: max basic leaf >= 7; OSXSAVE+AVX; XGETBV only after
those succeed; XCR0 XMM+YMM; AVX2; existence of leaf 7 subleaf 1; AVX-VNNI EAX[4]. Every failure
returns before `vnni_loop` (`:223`). That function is target-feature isolated (`:258`) and uses the
VEX AVX-VNNI intrinsic (`:269`). `kernel/Cargo.toml:394` implies `xsave-fpu`; the existing admitted-CPU
save-policy check is unchanged. No BSP/type-wide capability result authorizes a different executor.

Identity reads supported leaves only (`kernel/src/ai/perf_probe.rs:126`). A stolen identify unit fails
the own-start-and-end-CPU check (`:432`), prints `type=?`, leaves that target's identity absent, and is
excluded from both `identified` and representative selection (`:460`). Raw leaf1a+flags grouping
merges indistinguishable E/LP-E CPUs; it does not invent a third class from a slot number.

## 4. Product refusal and feature-off behavior — CLOSED

The always-compiled `kernel/src/main.rs:36` rejects the resolved probe+product combination.
`kernel/Cargo.toml:264` makes desktop imply product. Both actual negative `cargo check` builds fail
with that exact compile error and no additional compiler errors; a probe-only check succeeds.
The module (`kernel/src/ai/mod.rs:77`), boot call (`kernel/src/main.rs:1042`), variant, stride and new
submission/execute code are cfg-only. The held-slot extension requires the probe test feature.
No existing feature-off scheduler, executor policy, thread-count or runtime call is changed.

Independently built both endpoints in the same temporary worktree with the probe off and
`product,prefill-perf` on (so the existing threaded executor is compiled): from `kernel/`,
`cargo build --release --features product,prefill-perf -Zjson-target-spec`, fixed
`NEO_BUILD_ID=janus-c0-feature-off-identity`, and identical RUSTFLAGS preserving the configured
PIC/PIE/linker options plus `-Zlocation-detail=none`. Both complete ELF files are byte-identical:
SHA-256 `e61475afee25e5a569888713c5f94bc49a49d56231cff33885e79a9c1b4d0ee1`.
This independently proves identity for that feature set; it is not an exhaustive build of all
feature combinations. The fixed build ID and stripped panic locations intentionally remove
revision/line-number metadata differences.

## 5. P4, P5 and P9–P12 — real paths exist; measurement/reporting findings remain OPEN

| Row | Code evidence and disposition |
|---|---|
| P4 | CLOSED. Allocation stops at the first failed block (`kernel/src/ai/perf_probe.rs:513`). Four through fifteen blocks print actual blocks/bytes (`:537`); zero through three are freed and produce `skip reason=nomem` (`:519`). Table/vector reservation failure has its own `bw error=nomem` (`:508`). Returning from bandwidth still reaches VNNI (`:478`). |
| P5 | Missing-rate path CLOSED: the start line reports hz, invariant flag and calibration source (`:404`); zero hz suppresses bandwidth (`:486`) and VNNI rates (`:623`), preserving raw cycles. Non-invariant-rate validity remains OPEN 5a below. |
| P9 | Claimed-wedge fail-stop path CLOSED: the actual join maps `Halt` to a target-naming panic (`kernel/src/ai/par_matmul.rs:632`), retaining live storage. The screen-first panic takeover/raw-serial path is real (`kernel/src/panic.rs:34`, `kernel/src/drivers/console/serial.rs:92`). The last begin line identifies the run/kernel/targets. Watchdog attribution and relay 699's stronger pre-loop witness remain OPEN 5c below. |
| P10 | CLOSED. Own-CPU filter, unknown type and identified/representative exclusion are real (`kernel/src/ai/perf_probe.rs:432`, `:441`, `:460`). The held-slot scenario exercises stealing (`kernel/src/test_harness.rs:28389`); it does not itself invoke the boot identity-reporting loop a second time. |
| P11 | CLOSED. Equal `(leaf1a, ident)` values select one representative (`kernel/src/ai/perf_probe.rs:460`), while per-CPU rows expose native/L3/hybrid values (`:438`). This is an observable merged group, not a separate `inseparable` error row. |
| P12 | CLOSED. A held busy CAS returns `Busy` without execution (`kernel/src/ai/par_matmul.rs:566`), and `submit` prints `run=N error=busy` (`kernel/src/ai/perf_probe.rs:354`). The scenario checks refusal and unchanged sentinel output (`kernel/src/test_harness.rs:28412`); the literal error-line shape is covered by the format tests. |

**OPEN 5a — a non-invariant TSC still produces numerical rates.**
`kernel/src/ai/perf_probe.rs:405` only prints the invariant bit. The original nonzero `hz` is passed
to bandwidth and VNNI at `:478`; neither conversion tests invariance (`:485`, `:623`).
Concrete execution: calibration records 3 GHz, CPUID says non-invariant; the TSC rate changes to
1.5 GHz before a unit runs. The output truthfully says `tsc_invariant=0`, but still reports numerical
GB/s and MMAC/s using 3 GHz, doubling the inferred rate in this example. No alternative stable-clock
proof exists here. Preserve raw cycles but suppress the rates without a usable stable conversion.

**OPEN 5b — relay 699's ordered timing boundaries were not implemented.**
`kernel/src/ai/perf_probe.rs:155` is bare `_rdtsc()`, used around both stream reads (`:208`, `:218`)
and VNNI (`:227`, `:233`). There are no timing fences/serialization around the measured instructions.
Concrete allowed ordering: a final stream load misses in cache; the end RDTSC executes before that
older load finishes, while checksum consumption/black_box happens afterward (`:219`). The reported
end then excludes part of the memory operation it counts. Conversely a starting RDTSC supplies no
explicit boundary preventing younger work from starting early. CPU pinning does not order timestamps.
Use compiler/CPU-ordered boundaries with the appropriate memory contract. The existing executor's
publication stamp explains the same RDTSC distinction (`kernel/src/ai/par_matmul.rs:109`).

Aggregate arithmetic itself is corrected: `span` uses earliest start/latest end (`:493`), bandwidth
prints actual bytes and actual executing CPUs, and VNNI counts 8*32 byte MACs per round (`:624`).
An isolated optimized compilation of the exact VNNI function retained eight separate VEX chains;
there is no observed eight-to-one optimizer collapse in that check. No hardware rate is certified.

**OPEN 5c — the watchdog can name an already-finished slot, and there is no pre-loop claim witness.**
The targeted join sets `note_par_wait(t)` (`kernel/src/ai/par_matmul.rs:608`) but never resets it
before returning (`:646`). `run_job` does reset it (`:1126`). The watchdog displays that raw value
(`kernel/src/watchdog.rs:366`), not pending/done or an executor identity.
Concrete interleaving: a run joins CPU 3 and returns, leaving `wait=3`; the next run targets only the
BSP and stalls in its inline unit before any join. The screen keeps naming CPU 3 although it is
fully drained. Reset the wait attribution at run boundaries and completion.
Also, an AP can win its claim CAS then stall before `execute` captures CPU/results; no result words
or claimed/executing-state witness are externally published before the loop. The terminal F1 panic
does distinguish a claimed slot, but the pre-loop state/executor discriminator requested in relay 699
is absent. Use bounded atomic diagnostics, without partition logging or returning under live work.

Begin lines do precede publication (`kernel/src/ai/perf_probe.rs:333`); normal serial printing fans
out to the sink staging path and framebuffer (`kernel/src/drivers/console/serial.rs:202`). This proves
the screen call path, not durable disk persistence of every begin line. P8's four labelled normal-image
prefill runs remain a recipe outside the probe (`docs/NOTE-2026-12-07-ot128-c0-probe.md:183`).

## 6. SMP pitfall inventory with a discriminator each — OPEN

The NOTE's review list (`docs/NOTE-2026-12-07-ot128-c0-probe.md:172`) states several guards, but does
not supply the requested discriminator for each touched pitfall. In particular CP-80 is omitted despite
the actual grace divergence, and CP-19/20 are reduced to claim-vs-steal rather than the poll/park seam.
The evidence section names useful steal/busy and parity runs; those are not a discriminator for every
listed CP, nor proof that all new targeted-path branches ran.

| Pitfall (pitfalls file line) | What the NOTE/code establish; discriminator still needed in the NOTE |
|---|---|
| CP-11/12/26 (`:453`, `:566`, `:1037`) | Drain-before-refill and orderings stated; connect a targeted sparse-slot completion/reuse observation to result visibility, and the claimed-not-done F1 policy test to its actual panic wiring. |
| CP-19/20 (`:843`, `:881`) | Held-slot steal is a discriminator for never-claimed work. Separately state claim-then-stall -> F1 panic and the retained shared poll hook; never claim steal handles an already-claimed unit. |
| CP-22/28 (`:941`, `:1086`) | NOTE placement section says idle hook unchanged, and source comparison confirms it. Explicitly map this to the unchanged IF-off check / single `sti; hlt` pair as the discriminator; these CP numbers are missing from its inventory. |
| CP-25 (`:1014`) | Count-bounded work and IF-on preemption guard are stated. Name the queued-work-during-unit schedule: a timer tick cannot schedule that CPU until the unit ends. Record/accept that bounded-work latency; do not imply a one-tick bound. |
| CP-29 (`:1113`) | Allocation-before-publication and no partition allocation are the structural guard. State a boundary/call-graph discriminator for a worker allocation or mapping regression; no such CP/discriminator appears in the review list. |
| CP-71 (`:3431`) | No flush/print inside partitions is stated. Link the partition call-boundary check and outside-partition screen/sink route; format-only tests cannot detect a flush inserted into a unit. |
| CP-79 (`:3680`) | Local guards stated. Name the stolen-to-a-CPU-with-a-failed-guard observation: refusal status from that executor and zero VNNI execution, rather than only a raw-format test. |
| CP-80 (`:3723`) | Missing and violated by OPEN 1a. Existing helper KATs prove calibrated time versus uncalibrated spins; the targeted path bypasses the helper. Add the targeted equivalent and preserve the publication fence/stamp. |
| CP-108 (`:4768`) | `xsave-fpu` implication alone is not a compatibility discriminator. Name the existing rejected/admitted AP policy and YMM-state scenarios, and address the reported-count/offline-target case in OPEN 1b. |

Concrete schedules behind this documentation finding are given in OPEN 1a (elapsed grace but too few
spins), OPEN 1b (rejected AP still accepted as target), and OPEN 5c (claim-then-stall and stale wait).
For CP-25, enqueue work on the measured AP and deliver a timer tick during its 20M-round VNNI loop:
the guard deliberately defers scheduling until completion. For CP-11/12/26, finish a sparse target's
output, publish done, immediately reuse that same slot in the next job: visibility and descriptor
reuse must be justified by the Release/Acquire chain, not merely by passing the format parser.
These are missing review discriminators, not claims that the unchanged idle code or retained
completion orderings already fail.

## Validation and disposition

- `cargo test -p xtask perf_probe -- --nocapture`: all 16 format tests pass.
- `cargo test -p ai-ops-tests ot34_barrier_action_is_fail_stop_never_frees_under_live_executor -- --nocapture`:
  one exhaustive barrier-policy test passes.
- `cargo test -p ai-ops-tests steal_grace -- --nocapture`: both existing grace-policy tests pass.
  They do not cover the targeted path's bypass.
- From `kernel/`, `cargo check --features arthur-perf-probe -Zjson-target-spec`: passes with warnings.
  Probe+product and probe+desktop both fail for the intended compile error (exit 101).
- Feature-off release comparison: both endpoint builds pass with warnings and have the identical
  ELF SHA-256 recorded in item 4.
- Exact VNNI function extracted to a temporary no_std library and compiled with the repository's
  pinned rustc, `--edition=2024 --crate-type lib -C opt-level=3 --emit=asm`: VEX encodings and eight
  independent accumulator registers present (two-round unroll). This is an isolated codegen check.
- `git diff --check e270bd8d9 d6e5c3d2c`: passes. RETURN whitespace checked before commit.

No QEMU executable is installed here, so no integration/parity scenario was independently re-run.
The NOTE's scenario claims are not substituted for local runtime evidence. No hardware run,
close-gate or disk reclaim; no implementation changes. The RETURN is docs-only. Targeted ownership,
storage bounds, same-CPU capability guards and build refusal are cleared as above; the complete
measurement probe is not cleared until the open findings are addressed.

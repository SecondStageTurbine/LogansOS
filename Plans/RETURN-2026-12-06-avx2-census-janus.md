<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 603: AVX2 census, Janus SMP-core review

**Verdict: FAIL.** The census/admission algorithm and kernel dispatch pass the requested SMP invariants. Two issues remain: a late refused AP stays registered as an IPI/NMI target (F1), and the 300-round regression test does not distinguish a non-atomic admission check from the fix (F2).

Reviewed Seat N's `claude/ot128-avx2-census`, `0ba1483a7019f5a93bc42d417014f8e6fe1d26c1..e9181218a09a56c07191fcaa018b1e1fc6b56f2d`, including `docs/NOTE-2026-12-06-avx2-census-degraded-boot.md`. All source line references below are at **e9181218**. RETURN branch: `codex/avx2-census-janus`, based on fetched `origin/main` (`355b8e66e`).

Read the requested `Plans/DISPATCH-2026-12-06-relays-565-567-pr182-pr183.md` from fetched main. It currently ends at relay 585; relay 603's scope, branch and RETURN filename come from the direct assignment. Followed the dispatch's pass/fail, concrete-input and docs-only instructions. RAG health at `127.0.0.1:8404` refused the connection; used direct source reads.

## Findings

### F1 — FAIL (P2): late AVX2 refusal bypasses LAPIC unregister

**Locations:** `kernel/src/arch/x86_64/mod.rs:260`, `kernel/src/arch/x86_64/smp.rs:208`, `kernel/src/arch/x86_64/smp.rs:269`, `kernel/src/arch/x86_64/smp.rs:329`.

The new refusal returns false from `enable_sse`; `ap_entry` increments `APS_REJECTED` and halts before per-CPU initialization, the kernel IDT, scheduler initialization or `APS_READY`. That correctly keeps it off the scheduler. However, its LAPIC was registered before launch. The only unregister is the BSP's rejection branch inside `bring_up_aps` (`smp.rs:273`). AVX2 refusal requires a published Yes, and main publishes only after `bring_up_aps` has returned (`main.rs:901`, `main.rs:972`). Consequently, this new refusal cannot reach that unregister branch.

**Concrete input/schedule:** two CPUs, BSP with AVX2; AP with compatible XSAVE/XCR0 and AVX but no AVX2, so the FPU-policy check admits it. Delay the AP before its census report until both bring-up deadlines expire. BSP publishes Yes for `cpus_up() == 1`. Resume the AP: the census refuses it without changing its word, and it halts, but `LAPIC_IDS[1]` still contains its ID. With `power-stop-cpus`, request shutdown. `cpu_stop::stop_others` includes every registered CPU (`kernel/src/arch/x86_64/cpu_stop.rs:82`), sends STOP (`:87`), then NMI (`:105`) to this AP, which has never loaded the kernel IDT. At minimum it can be a false holdout; NMI delivery before a valid kernel handler is unsafe. The registry contract explicitly forbids this (`kernel/src/arch/x86_64/apic.rs:67`).

This is **CP-108's third trap**, reached through the new late-refusal path, with CP-105's shutdown consumer. The same delayed-registration weakness can affect pre-existing late FPU-policy rejection; this patch newly routes AVX2-only rejection through it, necessarily after the BSP cleanup opportunity has ended.

**Required correction:** retire the AP's LAPIC registration in the AP rejection path before signaling rejection/halting, using the assigned CPU ID without requiring initialized GS/per-CPU state. Add a delayed-after-publication refusal witness requiring no scheduler/readiness publication and no registered IPI/NMI target. Checking only the census word does not cover this seam.

### F2 — FAIL (P2): the race test accepts the unsafe split-check control

**Locations:** `tools/ai-ops-tests/src/lib.rs:8976`, especially publisher-result discard at `:8992` and final-state-only assertions at `:8993`.

The current implementation is atomic and correct. The test's oracle is weaker: it accepts an admitted no CPU whenever the final decision is No, including a publication of Yes followed by admission and a downgrade. Existing AVX2 callers may already have observed Yes; that downgrade cannot protect their subsequent migration onto the admitted no CPU.

**Concrete controls, run on extracted production census code and the two unchanged new test bodies:**

1. Change `reported >= online` back to `reported == online`: `avx2_census_degraded_boot_rules` fails on three reports, two up CPUs (`Undecided` versus `Yes`, original assertion `lib.rs:8944`).
2. Remove the refusal branch at `qk_matmul.rs:286`, retaining the same atomic report/veto: degraded-boot rules fails at `lib.rs:8949`, but **the 300-round late-join test passes**. It accepts the old admit-and-downgrade behavior.
3. Replace admission with the plausible broken implementation below. **Both committed new tests pass.**

```rust
if !local_yes && self.decision() == Avx2Decision::Yes {
    return false;
}
std::thread::yield_now();
self.report(local_yes);
true
```

A separate deterministic control held the no joiner after that external decision read, published Yes for two already-reported CPUs, then resumed its report/admission. Observed: `published=Yes, admitted=true, final=No`; the exact committed race assertions still accept it. This establishes the false negative without relying on whether an uncoordinated 300-round run hits the window.

**Required correction:** retain the publisher's returned decision and reject `admitted && published == Yes` as well as checking final state. Add a forced-interleaving negative control for the split check/report implementation. The claim that the late-join race test would fail without the atomic fix is currently false.

## Requested invariants

| Check | Result | Evidence and reasoning |
|---|---|---|
| Publish against BSP + `APS_READY`, rather than Limine's CPU list | PASS | `kernel/src/arch/x86_64/smp.rs:91` acquires `APS_READY` and adds the BSP; `kernel/src/main.rs:972` supplies that value to publication. |
| No Yes before every up CPU reported | PASS | BSP calls `enable_sse` at `kernel/src/main.rs:631`. AP reporting is in `kernel/src/arch/x86_64/mod.rs:260`, before `smp.rs:345` per-CPU init and `smp.rs:367` scheduler bootstrap; readiness is later at `kernel/src/sched/scheduler.rs:493`. Ready uses Release (`smp.rs:82`), the snapshot uses Acquire. `qk_matmul.rs:310` requires at least the snapshot count and no veto. An extra report from an AP not yet ready is safe: it has already answered; any no vetoes. A ready increment after the snapshot is also safe because that AP already passed reporting/admission. |
| Late no after Yes is refused, census unchanged, scheduler stays offline | PASS for census/scheduler; FAIL for IPI registry (F1) | `kernel/src/ai/ops/qk_matmul.rs:286` returns `None` without a store; `:298` returns false. `kernel/src/arch/x86_64/mod.rs:264` returns false and `smp.rs:329` halts before scheduler/readiness. The refusal does increment `APS_REJECTED`; “no state change” holds for the census, not every kernel global. |
| Refusal cannot race publication into unsafe admission | PASS implementation | Decision, veto and count share one `AtomicU64` (`qk_matmul.rs:233`). Both operations use AcqRel `fetch_update`, Acquire on retries (`:256`, `:285`). If the no report wins first it atomically admits and vetoes; publish cannot produce Yes. If publish wins, a stale report CAS fails and its closure retries against Yes, resets `admitted = false`, and refuses without mutation. The closure resets `admitted` on each evaluation, so a failed attempt cannot return stale admission. |
| Undecided means scalar in the kernel; no per-call fallback | PASS | `kernel/src/ai/ops/qk_matmul.rs:1189` reads the decision; the `target_os = "none"` arm at `:1193` returns false. The uncached arm at `:1195` is host-only. All production AutoAvx2 selectors use this helper; the kernel's local check is reached through per-CPU reporting (`:365`). `init_avx2_decision` has no kernel callers. |
| Degraded-boot test fails without the count/refusal fixes | PASS, with scope limit | `tools/ai-ops-tests/src/lib.rs:8922`; both individual controls above fail. This pure census test supplies its own counts; it does not execute or discriminate main's `cpus_up()` wiring. That wiring was reviewed directly. |
| 300-round late-join test fails without the atomic admission fix | FAIL (F2) | `tools/ai-ops-tests/src/lib.rs:8979`; runs successfully at the fixed head but also accepts both broken admission controls described above. |

`Avx2Census::report` deliberately retains unconditional late-veto semantics (`qk_matmul.rs:263`), and the existing late-veto tests remain unchanged. Kernel bring-up now uses `report_or_refuse`; host initialization retains `report`. This distinction is essential to the migration guarantee.

## Concurrency-pitfall mapping

Entries consulted in `docs/concurrency-pitfalls.md`; status applies to this change and seam, not a claim that every kernel instance is proved safe.

| Entry, exact name | Status | Guard / discriminator |
|---|---|---|
| **CP-11 — Wrong `Ordering` on an atomic (Relaxed where Acquire/Release is required)** (`:452`) | Guarded | Release readiness / Acquire snapshot; AcqRel census RMW and Acquire reads (`smp.rs:82`, `:92`; `qk_matmul.rs:256`, `:285`, `:320`). Source ordering review and census KATs; host tests alone do not prove weak-memory ordering. |
| **CP-13 — Torn / non-atomic multi-word read** (`:583`) | Guarded | Decision/veto/count are one private atomic word (`qk_matmul.rs:233`). The breadcrumb's separately sampled count is diagnostic, not an admission predicate. |
| **CP-17 — Publication-before-ready** (`:601`) | Guarded for AVX2; exposed for rejection registry | Report precedes readiness; scalar until published Yes. AP scheduler publication follows admission. F1 retains visibility to the shutdown consumer without readiness. |
| **CP-19 — Idle loop missing a work-poll hook (OT-34 direct cause)** (`:842`) | Guarded, preserved | Report/refusal precedes either AP work polling or scheduler execution (`smp.rs:329`, `scheduler.rs:511`); no work hook was removed or relocated. |
| **CP-27 — Reschedule IPI delivered to an AP still in per-CPU init (bootstrap-before-ready)** (`:1059`) | Existing scheduler guard preserved | Rejection is before `smp.rs:345` and scheduler initialization (`scheduler.rs:487`). It never publishes a scheduler for the refused AP. Shutdown's separate registry is F1. |
| **CP-29 — Concurrent AP per-CPU heap init contends the shared buddy lock (real-silicon-only deadlock)** (`:1112`) | Existing guards preserved, bounded claim | Serialized launch/readiness wait remains at `smp.rs:214` and `:262`. Refusal adds no allocator work. The separate shootdown-ready guard remains after STI (`scheduler.rs:496`, `:497`); the target mask checks it (`kernel/src/mm/tlb_shootdown.rs:370`). Timeout/degraded continuation still cannot repair an AP wedged holding the allocator or promise serialized allocation after timeout; this change does not solve that existing limitation. |
| **CP-8 — Shootdown to a published-but-not-yet-ready CPU (OT-59 #2 — see worked example)** (`:371`) | Guarded, preserved | Census readiness is not substituted for shootdown readiness. Refused AP never sets the latter; `tlb_shootdown.rs:375` excludes it. |
| **CP-79 — A per-CPU capability decided on one CPU and used on all** (`:3679`) | Guarded in production | Every CPU checks its own finalized XCR0/CPUID (`mod.rs:253`); migration-safe Yes comes from the census, and a later incompatible CPU is refused. Degraded and asymmetric KATs cover the policy; F2 limits the race discriminator. |
| **CP-108 — A per-CPU init that republishes a global policy** (`:4767`) | FPU policy guard preserved; third trap exposed (F1) | FPU-policy refusal still precedes AVX2 reporting (`mod.rs:203`). New late AVX2 refusal preserves the census policy but misses rejected-AP unregister (`docs/concurrency-pitfalls.md:4788`). |
| **CP-105 — Stopping the other CPUs: an in-flight shootdown, a CPU that never stops, a lock a parked CPU holds** (`:4665`) | Exposed through F1 | Stop's registered-target selection and NMI escalation reach the refused pre-IDT AP (`cpu_stop.rs:82`, `:107`). Existing bounded waits do not make that target safe. |

Documentation follow-up: `qk_matmul.rs:210` through `:218` and CP-79's guard prose (`docs/concurrency-pitfalls.md:3696`) still describe the old equal-count, undecided-local-check and late-downgrade rules. Update those descriptions with the fix; the implementation and new local comments carry the correct rules.

## Validation

- At the exact reviewed head: `cargo test -p ai-ops-tests avx2_census -- --nocapture` — **5 passed**, including degraded boot, 300-round late joins, existing all-CPU requirement, 200-round concurrent veto and host local-check/parity tests.
- Standalone controls extracted the production `Avx2Census` implementation and the two unchanged new test bodies, compiled with the repository's `rustc`: baseline **2/2 pass**; equal-count control **fails**; removed-refusal control **degraded fails, race passes**; split-check control **2/2 pass**. Forced split-gap witness **passes the original oracle despite Yes publication plus no-CPU admission**.
- Compiled the unchanged production runtime selector with `target_os="none"` and an uncached-check sentinel that panics if called: Undecided returns false, then a published Yes returns true; **passed**, sentinel never reached. This is a cfg/selector probe, not a kernel boot.
- `git diff --check 0ba1483 e9181218` — clean. No production source or existing test modified for this RETURN. Controls live outside the repository in `/tmp/janus-relay603`.
- No QEMU/full close-gate run or disk reclaim, as instructed for this docs-only review. F1 is established by the concrete source-ordered schedule above, not a claimed QEMU reproduction.

**Disposition:** return to Seat N for rejected-AP registry retirement and an admission/publication race discriminator that rejects the split-check control. The single-word algorithm itself passes SMP-core review.

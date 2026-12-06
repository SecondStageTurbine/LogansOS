<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: the AVX2 census on a degraded boot (OT-128 follow-up to relay 567)

**Asked by:** the PM, 2026-12-06: close the window where a matmul runs AVX2 code on a CPU that may not have AVX2, and
keep AVX2 on the CPUs that did report when an AP never comes up, so the boot doesn't fall back to scalar everywhere.

## What happens today

- Each CPU reports its own AVX2 check from `enable_sse`, after its XCR0 setup (`kernel/src/arch/x86_64/mod.rs:258`).
- After `bring_up_aps`, `main.rs` publishes the census against `smp::online_cpu_count()` (`kernel/src/main.rs:957`).
- **That count is the bootloader's CPU list** (`MP_REQUEST.cpus().len()`, `kernel/src/arch/x86_64/smp.rs:96`), not the
  CPUs that came up. An AP that the FPU save policy rejected halts without reporting (`smp.rs:319`), and one that
  missed the ready deadline may not have reported yet ("proceeding (AP degraded)", `smp.rs:269`). On either boot,
  reported < expected, so the census stays **Undecided forever**.
- Undecided falls back to **this CPU's own CPUID check on every call** (`qk_matmul.rs`, `avx2::runtime_available`).
  The bytes are safe: the AVX2 per-column path equals scalar. The window is a thread that passes the check on one
  CPU and is migrated, before or during the AVX2 code, to a CPU without AVX2. The CPU the window can land on is
  exactly the degraded AP above, if it finishes its init late and enters the scheduler.

## The plan

1. **Publish against the CPUs that came up, not the bootloader's list.** The count is the BSP plus `APS_READY` at
   the barrier. A rejected AP never signals ready, so it no longer holds the census open; a degraded AP that hasn't
   signalled ready isn't counted. On a healthy boot nothing changes: every AP signalled ready.
2. **A CPU that joins after publication must agree with the decision before it runs threads.** In `ap_entry`, after
   its report and before it enters the scheduler: if the census is already published "yes" and this CPU's own check
   is "no", it stays offline (halts like a rejected AP) and logs why. A "yes" CPU joins as usual. If the census
   is "no", any CPU may join: the matmul is scalar everywhere. So no thread can ever be migrated onto a CPU without
   AVX2 while "yes" is published.
3. **Remove the per-call fallback.** `avx2::runtime_available` returns the published decision only; Undecided means
   scalar. With step 1 the census is always decided by the time any forward runs (it is published right after
   bring-up, before userland starts). Host tools keep `init_avx2_decision` as they do now.
4. **The VNNI census follows the same three rules** (C1 already requires a published "yes" for VNNI).

Result on a degraded boot: AVX2 (and VNNI) stay on, decided by the CPUs that came up; a late AP joins only if it can
run the published kernels. On a healthy boot: identical to today.

## Tests

- Host: census tests for publish-against-ready-count (rejected and missing APs no longer hold it open), and for the
  late-join rule (a "no" CPU after a published "yes" is refused; a "yes" CPU, or any CPU after "no", is admitted).
  These are pure functions over `Avx2Census`, so the rule lives in one testable place that `ap_entry` calls.
- QEMU: the existing boot breadcrumb `ai: matmul avx2=…` must read `Yes` on the multi-CPU gate scenarios (today it
  does; after the change it must still). A negative control isn't reachable under TCG: every emulated CPU has AVX2.
- Kill-switch: the feature that gates the census (`phase9-quantized-matmul` / `phase9-real-quant`) is unchanged; with
  the AVX2 kernel feature off nothing here is compiled.

## Pitfall bank (`docs/concurrency-pitfalls.md`)

This branch has no PR yet (landing mode), so the table lives here and moves into the PR body when one is opened.

| Class | This change | Discriminator |
|---|---|---|
| CP-79 (a per-CPU capability decided once) | **Guards** it further: the census now always decides, and no call decides for itself in the kernel | `avx2_census_degraded_boot_rules`; boot line `avx2=Yes (4/4)` at `-smp 4` |
| CP-114 (new: census counted against the bootloader's list, per-call fallback) | **Guards** it (this change; entry added to the bank) | the two new census tests |
| CP-17 / CP-8 (publication before ready) | **Guards**: a CPU reports before it signals ready, and a CPU joining after publication is checked against it before it runs threads | `avx2_census_late_join_races_publish` |
| CP-11 (wrong atomic ordering) | **Guards**: `report_or_refuse` and `publish` are `fetch_update` on one word with AcqRel/Acquire, as before | relay 567 item 7 checked the same word |
| CP-13 (torn multi-word read) | **N-A**: the decision, veto and count are one `AtomicU64` | — |
| CP-108 (a rejected AP left as an IPI/NMI target) | **Guards**: the AP retires its own registration on every rejection path, early or late | `avx2_late_refusal` and its control; `xsave_ap_policy` |
| CP-29 / CP-27 (AP bring-up and per-CPU init) | **Leaves** the serialized bring-up unchanged; the refusal runs in `enable_sse` before the AP touches shared scheduler state, on the same path as an FPU-policy rejection | `threaded_matmul_parity` boots 4 CPUs (local QEMU) |
| CP-80 (a deadline counted in spins) | **Leaves**: the ready deadline is unchanged; this change only stops a missed deadline from holding the census open | the degraded-boot test |

## Relay 603 (Janus) fixes

- **F1:** a refused AP retires its own LAPIC registration in `ap_entry`'s rejection path, before it counts the
  rejection and halts; the BSP-side unregister is gone (one owner for every rejection). Witness: QEMU
  scenario `avx2_late_refusal`; control `neo-test-avx2-late-refusal-control` must fail. CP-108 records it.
- **F2:** the race test keeps every publish result and admission; the forced-window oracle
  (`late_join_oracle`) passes the real census and must reject Janus's admit-then-downgrade and split
  check/report joins (`avx2_census_late_join_oracle_rejects_broken_joins`).

## Gate and review

It touches SMP bring-up (`smp.rs`, `ap_entry`) and the AVX2 dispatch, so it is **full-alone**, with the cross-family
SMP-core reviewer (GPT-6.1-Sol, high). `docs/concurrency-pitfalls.md` classes it touches: AP bring-up ordering
(CP-29, serialized bringup; the join check runs on the AP before it touches shared scheduler state) and
publish-then-read ordering (the census word is one atomic with AcqRel updates, as relay 567 item 7 checked).

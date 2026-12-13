<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-128 T0c build: pitfall table and prior-art survey

The build of `docs/THINK-2026-12-07-ot128-t0c-hardware-facts.md` (cleared at `edcce124f`, on
`backup/ot128-t0c-think`), on branch `claude/ot128-t0c-hardware-facts`. This file is the build's
prior-art section (relay 872 item 10). It goes into the PR body when the PR opens.

## 1. Concurrency pitfall table

T0c changes the AP bring-up path (an admission step in `ap_entry`, a freeze after `bring_up_aps`) and
the bring-up's rejection bookkeeping, so it consults `docs/concurrency-pitfalls.md`. Each row says
whether T0c introduces, guards or leaves the class, and which discriminator proves it. "late",
"delayed", "late-open" and "late-noreg" are `machine_report` with
`NEO_TEST_EXTRA_FEATURES=neo-test-machine-report-<name>`.

| Class | T0c's touch | Verdict | Discriminator |
|---|---|---|---|
| CP-8 / CP-17 (publication before ready) | An admitted AP is in the frozen set (B) before it is ready. Admission and readiness stay separate: shootdown targets come from the ready mask (`tlb_shootdown.rs`, the intersect with ready), and an admitted-but-held AP is neither targeted nor waited for. | Guards | `delayed`: admitted, registered, not ready and not targeted; a shootdown while it is held, then release, then it is ready, targeted and services one. |
| CP-27 (reschedule IPI to an AP in per-CPU init) | A non-admitted AP halts before `per_cpu::init_ap`, so it never gets a scheduler and no scheduler IPI can name it. An admitted AP's scheduler publication is unchanged. | Leaves (guarded by the existing readiness barrier) | `late`: the late AP never becomes ready. |
| CP-29 (AP per-CPU init contends the buddy lock; shootdown to an IF=0 AP) | Admission sits before per-CPU init, so a late AP takes no heap or buddy lock: it halts with interrupts off. Bring-up stays serialized. | Leaves | `late`: halted, unregistered, never ready; the boot completes. |
| CP-108 (per-CPU init that republishes a global policy, and its rejection bookkeeping) | Relay 872 item 3 found a fourth trap in CP-108's guard: the BSP attributed any rise of the **global** rejection count to the AP it had just launched, so an earlier AP that was timed out and rejected late unregistered its successor. Fixed: each AP's rejection lives in its own slot (`AP_REJECTED[cpu_id]`), which the BSP reads for the AP it launched. Added to the bank under CP-108. | Guards (was exposed) | `xsave_ap_policy` with `neo-test-xsave-ap-policy-late-reject` (the reviewer's sequence, made deterministic) must keep CPU 2 registered and ready. Control `neo-test-xsave-ap-policy-global-count` (the old attribution) must FAIL `successor_unregistered`. The existing `xsave_ap_policy`, its `-control` and its `-late-sample` control are unchanged in meaning. |
| CP-79 (a per-CPU capability decided once on the BSP) | The frozen features are the intersection over the admitted CPUs, each AP recording its own CPUID and XCR0 answer into its own slot before its admission bit. | Guards | `machine_report` with `neo-test-machine-report-hetero`: CPU 1 reports no AVX2, and the frozen set drops it. |
| CP-2 / CP-3 (an IF-off spin awaiting a resource; a lock held across a cross-CPU wait) | The freeze is one atomic fetch-or plus unregistering non-admitted APs; it waits for nothing. A late AP's halt has interrupts off and holds nothing. Before admission an AP takes no lock (relay 872 item 1: the diagnostic lines, which take `SERIAL`, moved after admission). | Leaves; introduces none | `late` and `late-open`: a late AP after the freeze halts, or, with admission left open (the control), comes up and FAILs `machine_report_late_ap_ready`. |
| CP-12 / CP-26 (ABA on a reused slot; join barrier vs parking) | The admission word's bits are set at most once per boot and CLOSED is never cleared, so no bit is reused. `FROZEN` is published once, behind one Release flag. | Leaves | v2 record: EAGAIN before the freeze, the complete tuple after (`machine_report`). |

### Relay 872 item 1: what an AP does before admission

The AP's path from `ap_entry` to its admission decision:
- `enable_sse_local`: CR0, CR4, XCR0 (this CPU's own), the x87 and MXCSR control words, CLAC. With
  `xsave-fpu`, `check_ap` reads the published policy and writes only this CPU's XCR0. In test builds
  only, `xsave_ap_policy`'s `AP_CHECKS` counter and its control's area store are shared; no shipped
  build has them.
- the cpu_id range check, which halts silently;
- on a policy rejection: its own `AP_REJECTED` slot, and the census `APS_REJECTED`, then halt. A
  rejected AP never reaches admission, and the BSP prints its line.
- the admission CAS (its feature slot, then its bit).

Everything else that used to run here runs after admission, in `publish_cpu_setup`: `SMAP_ACTIVE`, the
`cpu:` lines (which take `SERIAL`), the AVX2 and VNNI censuses, and HWP.

## 2. Prior-art survey (THINK section 6)

| Source | What it does | License | Last commit (checked) | What we took |
|---|---|---|---|---|
| systemd, `man/machine-id.xml` (machine-id(5)) | Generates a machine identity once, at first boot, and stores it. Later boots read the stored value; it is not re-derived from hardware each boot. | LGPL-2.1-or-later | `88e84c9`, 2026-12-12 21:47 UTC (read at the raw source) | The design idea only: facts are stored at the first boot and later boots compare against the stored copy. No code was copied or adapted (GPL-family: read for principle only). |
| Microsoft, Windows activation after a hardware change (support.microsoft.com) | — | — | **Not read.** The page is blocked from this environment (proxy 403). The PM ruled it stays unread. | Nothing. No claim in the THINK or the build rests on it. |

Nothing was vendored. T0c's code is our own.

## 3. What the owner is told (T0c-3c), and its language

The health line, the pending notice and the core question are `tier-core::words` sentences, shown on the
sign-in screen ("This machine has changed. Details on Home.") and on Home's machine card; `ok`, `yes` and
`no` on that card are the window manager's. **These strings are English only for now:** they are not in
`i18n-core`, so a session in another language shows them in English. Moving them into `i18n-core`, with
each language's sentences and their tests, is `docs/BACKLOG.md` B-19. Arthur saying the notice is B-18.

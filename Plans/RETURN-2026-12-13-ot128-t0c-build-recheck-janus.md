<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 887 — T0c build part 1, narrow re-check

Reviewed `claude/ot128-t0c-hardware-facts` at exactly `cfbb2416a`, limited to
`433ec58d1`, `cf10f86e8`, and `b7b104606` within `2d7d6fff8..cfbb2416a`.
Other commits in that range were not re-reviewed. References below are at
`cfbb2416a`. Compared the fixes with relay 872's RETURN and its original
findings; no implementation changes made.

**Result: OPEN on item 7; CLOSED on 1, 3, 10 and 11.**

1. **CLOSED — quiet CPU-local setup, admission, then publication.**
   `kernel/src/arch/x86_64/smp.rs:446` calls `enable_sse_local`; the invalid-ID
   branch at line 449 silently halts, before any slot indexing. Policy
   rejection records its own verdict/flag and the census at line 461 and
   halts. Successful setup reaches admission at line 469; only after success
   does line 472 call `publish_cpu_setup`, followed by per-CPU initialization
   at line 474. The halt itself is CLI/HLT without a print or guard
   (`kernel/src/arch/x86_64/mod.rs:123`). CPU 0 is also refused quietly by
   `kernel/src/machine_report.rs:83` if supplied to the AP admission helper.

   Traced `kernel/src/arch/x86_64/mod.rs:200`: CR0/CR4, the CPU-local XSAVE
   setup, `load_kernel_fp_control` and CLAC. The control-word helper at line
   102 reads an immutable constant and changes local FP state. The AP arm of
   `kernel/src/arch/x86_64/fpu.rs:175` acquires `POLICY_PUBLISHED` before
   reading the immutable BSP policy; line 198 routes it to `check_ap`, whose
   production path changes only this CPU's XCR0 and reads CPUID. The BSP
   publishes the policy at `fpu.rs:204`, during its early setup, before AP
   launch at `smp.rs:310`; there is no read of an unpublished policy on the
   valid launch path. Shared SMAP state, diagnostics, feature censuses and
   HWP are all in `publish_cpu_setup` (`mod.rs:273`). No other production
   shared write, lock acquisition or print was found before admission.

   Precise exceptions: rejection writes its three verdict atomics, its flag
   and `APS_REJECTED` (`smp.rs:78`, line 88); admission itself writes its own
   feature slot and CAS word, or its late census (`machine_report.rs:93`,
   line 98, line 101). Test-only XSAVE policy injection additionally updates
   `AP_CHECKS` and its deliberate policy-republication control
   (`fpu.rs:261`, line 242), as the report explicitly discloses. These are
   not product-path side effects. The BSP still calls `enable_sse` at
   `kernel/src/main.rs:640`; its wrapper calls both halves in their previous
   order (`mod.rs:156`), preserving the BSP setup and publication behavior.

3. **CLOSED — per-AP rejection attribution and correct census publication order.**
   Production `rejected()` acquires only `AP_REJECTED[cpu_id]`
   (`kernel/src/arch/x86_64/smp.rs:328`, line 334); only the explicit controls
   consult the global count. Unregistering at line 356 therefore requires
   this launched AP's own rejection. That AP cannot also pass local setup
   and admit itself: its rejection branch halts at line 462.

   Replayed the BSP-plus-two-AP sequence in source: AP1 is delayed before
   `record_rejection`; BSP times it out and launches compatible AP2; AP1
   rejects while BSP waits for AP2. AP1 changes slot 1 and the census, never
   slot 2, so BSP cannot unregister AP2. AP2 can admit before the freeze,
   publish, initialize and become shootdown-ready. A timed-out AP1 remains
   counted as a degraded start; the freeze unregisters it because its
   admission bit is absent (`kernel/src/machine_report.rs:127`, line 147).
   AP2's admission bit preserves its registration. This closes the earlier
   ready-but-unregistered successor interleaving.

   The new test hold (`smp.rs:419`) makes the first rejected AP wait for the
   second policy check, while compatible APs wait for its census increment.
   Thus AP1's rejection lands after its timeout and AP2's launch. The global
   control snapshots the census before AP2's launch at line 309 and uses
   its rise at line 341: after the preliminary wait, it unregisters CPU2.
   `kernel/src/test_harness.rs:7943` checks both CPU2's registration and
   shootdown readiness and fails `successor_unregistered` under that control.
   In the ordinary new scenario slot 2 remains false and CPU2 stays registered
   and ready. These are source checks, not independently executed boots.

   `b7b104606` puts the census RMW at `smp.rs:88` before the Release flag at
   line 89. A reader acquiring true from that flag (`smp.rs:316` or line
   334) acquires both the verdict payload and the preceding census increment.
   Its subsequent census load cannot observe a value preceding that increment.
   Hence the late-sample control's baseline at line 327 includes the rejection
   after its flag-based hold observes it; with no later rejection it cannot
   detect a new rise, and the rejected AP never signals ready. The old
   flag-then-count ordering allowed flag=true, baseline=old count, count rises,
   falsely catching the supposedly lost rejection. The new ordering closes
   exactly that concurrent-reader window. Seeing the census before the flag
   is allowed; production attribution does not use that observation.

7. **OPEN — the moved settle wait silently falls through on timeout.**
   Calling it before the first snapshot is the right location
   (`kernel/src/test_harness.rs:38300`). If it observes the late count or the
   held AP's ready bit, the original race is closed: the closed-admission AP
   cannot become ready, and the open-control AP has already become ready.
   The open control then reaches `machine_report_late_ap_ready` at line 38503;
   the noreg control reaches its registration check at line 38510.

   However, `machine_report_settle_late_ap` bounds the loop at 4,000,000,000
   spins (`test_harness.rs:38443`) and returns at line 38448 without checking
   whether either completion condition became true. Elapsed spins do not
   establish settlement.

   **Concrete open-control interleaving, four CPUs:** hold CPU3 before its
   ready publication, leaving CPUs 0, 1 and 2 ready. Freeze publishes and
   leaves admission/registration open as the control requests. Keep CPU3
   delayed while the scenario exhausts the settle-loop limit; the helper
   returns with late=0 and ready(3)=false. The first snapshot at line 38301
   records cores=3. Resume CPU3 and let it publish readiness at
   `kernel/src/sched/scheduler.rs:503`. The forced-CPU1-not-ready measurement
   at `test_harness.rs:38342` now counts CPUs 0, 2 and 3: cores_q=3.
   Line 38343 compares 3+1 with the earlier 3 and fails
   `machine_report_quiesced_cpu_dropped`, before the named control check.
   The source permits this schedule; there is no guaranteed AP progress
   bound matching the spin limit. A successful reported QEMU schedule does
   not rule it out. On timeout, stop with an explicit settlement failure
   before taking measurements, or otherwise enforce the completion predicate.

10. **CLOSED — report, survey and the new attribution trap are present and supported.**
    `docs/REPORT-2026-12-13-ot128-t0c-build.md:16` supplies the requested
    CP-8/17, 27, 29, 108, 79, 2/3 and 12/26 rows. Checked the admission/ready
    distinction against `kernel/src/sched/scheduler.rs:496` and line 503,
    the shootdown ready-mask intersection against
    `kernel/src/mm/tlb_shootdown.rs:247`, the frozen feature intersection
    against `kernel/src/machine_report.rs:135`, and the no-reuse, one-flag
    publication against lines 127 and 158. The AP-path account at report
    line 28 correctly distinguishes the XSAVE test-only writes. The table's
    stated open-control discriminator has the timeout limitation in item 7;
    its presence is not proof of unconditional control isolation.

    The fourth trap at `docs/concurrency-pitfalls.md:4794` correctly states
    the timeout/global-count misattribution, its successor unregister, the
    per-slot guard and the new scenario/control. The preceding historical
    serialized-attribution assumption is explicitly identified as the broken
    assumption. The fixed-IPI assertion is a debug assertion
    (`kernel/src/arch/x86_64/apic.rs:257`); release builds drop the send and
    can wait for an unreceived shootdown ACK, as relay 872 already noted.

    The survey is at report line 43. Independently read
    [systemd's pinned machine-id source](https://raw.githubusercontent.com/systemd/systemd/88e84c9/man/machine-id.xml):
    its SPDX licence is LGPL-2.1-or-later, and it describes an ID normally
    established at installation/first boot and retained across later boots,
    including hardware replacement. This supports the stated persistence
    principle; it does not claim systemd implements this hardware comparison.
    Verified the pinned revision and committer timestamp (2026-12-12
    21:47:53 UTC) through the
    [commit record](https://api.github.com/repos/systemd/systemd/commits/88e84c9).
    The source also documents stateless-system exceptions; the report's row
    summarizes the ordinary persistent-ID case. Microsoft's page is explicitly
    unread at report line 46 and contributes no evidence; I did not treat it
    as read or independently verify the reported access failure.

11. **CLOSED — relay 872 passes 2, 4, 5, 6, 8 and 9 remain valid within their original scope.**

    - **2:** one closing AcqRel RMW captures admission; the selected feature
      slots and counts precede one Release publication, acquired before reads
      (`kernel/src/machine_report.rs:127`, line 135, line 158, line 169).
      CAS-before-close is included; close-before-CAS refuses admission.
    - **4:** the delayed hold remains after admission and before publication/
      per-CPU initialization (`machine_report.rs:109`, `smp.rs:469`). Neither
      scheduler nor shootdown readiness exists yet. Shootdown intersects with
      ready and waits only for that intersection (`tlb_shootdown.rs:247`,
      line 264); the held/released legs remain at `test_harness.rs:38520`.
    - **5:** 56-byte v2, valid-buffer EAGAIN before freeze, independent literal
      oracle and all seven refusal groups remain enforced
      (`kernel/src/arch/x86_64/syscall.rs:8988`, line 9005;
      `tools/machine-report-logic-tests/src/lib.rs:223`, line 261).
    - **6:** production's two spin limits remain 4,000,000,000
      (`smp.rs:299`, line 392); late/delayed retain 50,000,000 and the new
      late-reject test alone gets 15,000,000. Hold/control dependencies are
      test-only (`kernel/Cargo.toml:799`, line 812, line 2049, line 2060);
      the syscall test helper still requires neo-test AND machine-report
      (`syscall.rs:9025`). Feature-off source preserves the same CPU setup
      operations; no independent binary-identity claim is made.
    - **8:** the composed BootTx and unmatched-answer no-write behavior are
      unaffected by these three fixes (`userland/tier-core/src/facts.rs:170`,
      line 225, line 289). The original composed-write mutation result is
      retained from relay 872, not rerun here. Its pure-API/caller-obligation
      scope remains; this is not a review of the separate integration fixes.
    - **9:** the packed A/B and notice fields remain disjoint within the
      design's supported CPU domain (`userland/settings-core/src/lib.rs:103`,
      line 117); all nine keys reject client writes at line 282. The real
      record cut test still checks the four-field tuple through plan/select
      (`userland/settings-core/src/tier_keys_tests.rs:47`, line 68, line 113).
      The original limitation remains: that tuple does not certify semantic
      GPU/notice transition packing.

Validation: ran `cargo test -p machine-report-logic-tests -p tier-core -p
settings-core --features settings-core/tier-keys` at `cfbb2416a`: 19, 51 and 4
tests passed respectively. These host suites do not execute AP bring-up or
prove the concurrency interleavings. Read the three dispatched diffs, traced
the relevant paths and controls, and checked the external systemd evidence.
Semantic search was unavailable; used direct reads. No QEMU executable was
available; no kernel build, QEMU scenario/control boot, close-gate or binary
comparison was run. Seat-reported boots are the seat's results, not mine.

Cleanup: ran `cargo clean` for the review checkout, removed `.relay-887-review/` with `git worktree remove`, and pruned worktrees; no build output outside the worker folder was created.

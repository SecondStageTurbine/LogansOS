<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 872 — T0c build, first part

Reviewed `claude/ot128-t0c-hardware-facts`, exactly `62cc07818..9887d4e57`:
`6a3dec376`, `0330b2820`, `9887d4e57`. Compared against the cleared THINK at
`edcce124f` on `backup/ot128-t0c-think`. Code line references below are at
`9887d4e57`; the THINK references explicitly name its separate revision.

**Result: FAIL — items 1, 3, 7 and 10.** Items 2, 4, 5, 6, 8 and 9 PASS,
with the scope and test limits below. No implementation changes made.

1. **FAIL — the admission word is correct, but admission is not before shared side effects.**
   `kernel/src/machine_report.rs:93` stores the local features, and
   `kernel/src/machine_report.rs:101` admits by an AcqRel CAS on the single word.
   Against `kernel/src/machine_report.rs:127`, the linearisation argument holds:
   CAS first means its bit is in the fetch-or's returned word; fetch-or first
   means a stale CAS fails and retries with CLOSED, increments APS_LATE and
   returns false. Spurious failures do not change this. The successful CAS's
   release also publishes the feature slot. Neither both nor neither is possible
   for an AP that reaches this decision. The false branch immediately halts at
   `kernel/src/arch/x86_64/smp.rs:358`, without a guard or per-CPU allocation;
   `kernel/src/arch/x86_64/mod.rs:123` disables interrupts and loops on HLT.

   However, `ap_entry` first calls `enable_sse` at
   `kernel/src/arch/x86_64/smp.rs:338`. That helper prints unconditionally at
   `kernel/src/arch/x86_64/mod.rs:247`, also prints under XSAVE at line 228,
   writes SMAP_ACTIVE at line 224, and, with the relevant inference features,
   reports into shared feature censuses at lines 258 and 261. Printing takes
   SERIAL at `kernel/src/drivers/console/serial.rs:191` and subsequently enters
   the log sink. **Concrete sequence:** hold a launched, compatible AP before
   `enable_sse`; let the BSP time out, close admission and publish FROZEN; resume
   the AP. It prints the SSE readiness line and touches shared state before
   seeing CLOSED and halting. It holds nothing when it finally halts, but the
   required quiet, side-effect-free pre-admission path is false. The hold test
   at `kernel/src/machine_report.rs:87` starts after these side effects and
   cannot detect them. Split quiet CPU-local policy application from publication
   and diagnostics, placing the latter after successful admission.

2. **PASS — coherent freeze publication.**
   `kernel/src/main.rs:929` calls freeze immediately after bring-up.
   `kernel/src/arch/x86_64/smp.rs:113` returns the raw firmware count without
   MAX_CPUS clamping. `kernel/src/machine_report.rs:127` closes admission and
   captures the set; line 135 intersects only slots selected by that set, plus
   the BSP's local features at line 133; line 154 derives B from its population
   plus the BSP. The AP CAS releases the preceding slot store; the closing
   AcqRel RMW acquires the successful admission RMWs, including through their
   RMW release sequence. Stores of A, B and features at lines 155–157 precede
   the one Release flag at line 158. `frozen()` acquires that flag at line 169
   before loading any field. A reader gets None or the complete tuple, never a
   partially published tuple. There is one in-tree freeze caller. This is not
   an independently guarded, reusable once API; no second-call test is added.

3. **FAIL — freeze-local pairing is right, but production can unregister an admitted AP earlier.**
   At the freeze, `kernel/src/machine_report.rs:134` visits every possible AP,
   and line 147 unregisters every registered CPU outside the captured set.
   Production closes admission before this loop; only the explicit controls
   bypass closing or unregistering. Thus the particular unpaired open-control
   failure described by the seat is avoided in the ordinary freeze path.

   There remains another production unregister path:
   `kernel/src/arch/x86_64/smp.rs:244` snapshots a **global** rejection counter;
   lines 264–285 allow a timeout and continue launching; lines 271–275 attribute
   any subsequent increment to the currently launched AP and unregister it.
   **Concrete sequence with BSP + two APs:** AP1 fails the XSAVE policy but is
   delayed immediately before its increment at `smp.rs:339`. The BSP times out
   AP1, snapshots rejection count 0 and launches compatible AP2. AP1 now
   increments the counter. The BSP attributes it to AP2 and unregisters CPU2.
   AP2 successfully CAS-admits before the freeze and completes initialization.
   The freeze sees CPU2's admission bit and leaves its missing registration
   unrepaired. AP2's init reads the invalid ID at
   `kernel/src/arch/x86_64/apic.rs:117`; it does not restore the registration.
   Once CPU2 marks shootdown-ready, a shootdown includes it and reaches the
   fixed-IPI assertion at `kernel/src/arch/x86_64/apic.rs:257` (a release build
   instead drops that send and can wait for its missing ACK). This is inherited
   rejection bookkeeping, but it defeats the requested production pairing.
   Use an attributable per-AP rejection result, or otherwise ensure an earlier
   timed-out AP cannot unregister its successor.

   For an AP actually excluded by the freeze, the targeting audit passes:
   shootdown intersects the ready mask at `kernel/src/mm/tlb_shootdown.rs:247`;
   stop-others selects registered CPUs at
   `kernel/src/arch/x86_64/cpu_stop.rs:82`; fixed and NMI sends check the
   registration at `apic.rs:255` and `apic.rs:302`. Scheduler IPI sites require
   a scheduler/thread association that a non-admitted AP never creates.
   AP init does not re-register. The ICR writers use explicit destinations:
   `apic.rs:265`, `apic.rs:285`, `apic.rs:302`; no all-excluding-self shorthand
   or later INIT/SIPI sender was found in the kernel audit.

4. **PASS — admission and readiness remain separate.**
   The post-CAS hold is at `kernel/src/machine_report.rs:109`, before
   `kernel/src/arch/x86_64/smp.rs:362` initializes per-CPU state. Its bit and
   feature slot are already in the frozen set, while its scheduler pointer and
   shootdown-ready bit are still absent. Scheduler publication occurs at
   `kernel/src/sched/scheduler.rs:606`; AP-ready signalling follows initialization
   at line 496, and shootdown readiness follows IF enable and feature recording
   at lines 499–503. `kernel/src/mm/tlb_shootdown.rs:370` constructs targets from
   readiness; line 247 intersects even explicitly supplied masks with it, and
   line 264 waits only for those resulting targets. An AP held before init is
   neither targeted nor awaited. The delayed leg checks inclusion, registration,
   exclusion from readiness, and shootdown before and after release at
   `kernel/src/test_harness.rs:38497`. It does not run the fork-join unit the
   THINK also proposed; no such execution result is claimed here.

5. **PASS — v2 ABI and independent oracle.**
   Length 56 is fixed at `kernel/src/machine_report_logic.rs:54`; offsets 40,
   44 and 48 and zero reserved bytes are encoded at line 121. The syscall accepts
   exactly 40 or 56 at `kernel/src/arch/x86_64/syscall.rs:8988`, and returns
   EAGAIN for a valid v2 buffer before publication at line 9000, before copy-out.
   Invalid buffers still take the existing validation precedence. The literal
   56-byte array at `tools/machine-report-logic-tests/src/lib.rs:223` matches
   the hand-laid THINK oracle (`edcce124f`, section 2.7), independently of the
   encoder: 31 GiB, 27.5 GiB, 90,000 MB/s, A=16, B=14, frozen features=1.
   Encode and decode each compare against that literal at lines 246 and 251.
   All seven refusal groups are asserted at lines 261–291: wrong versions for
   each length, 55/57 bytes, reserved nonzero, undefined frozen feature bit,
   B>A and B=0. All 19 host tests passed. EAGAIN was checked in source, not by
   an early-boot syscall execution.

6. **PASS — test-only waits and feature-off source support.**
   `kernel/src/arch/x86_64/smp.rs:229` and line 301 shorten the two waits to
   50,000,000 spins only under late/delayed hold features. Both production
   limits remain 4,000,000,000. The hold features and controls depend on neo-test
   through `kernel/Cargo.toml:2047`; hold state and code are cfg-gated at
   `kernel/src/machine_report.rs:64`, line 87 and line 109. The test harness is
   absent without neo-test (`kernel/src/main.rs:134`), and the syscall test
   helper is gated by neo-test AND machine-report at
   `kernel/src/arch/x86_64/syscall.rs:9020`. No new test syscall number was added.
   I traversed the default + product + real-lm feature closure: it enables
   neither machine-report nor any neo-test feature. The changed kernel paths
   disappear with machine-report off (`kernel/src/main.rs:70`, `smp.rs:357`),
   and the two constant expressions fold to their old values. Source supports
   the reported feature-off product byte identity with #213's head, using the
   seat's fixed-build-ID/location-remapping method; I did not rebuild or hash
   either kernel and do not independently certify the seat's binary result.

7. **FAIL — open control can fail an earlier, unrelated check.**
   The controls' intended mutations are correctly isolated:
   `kernel/src/machine_report.rs:126` leaves admission open for late-open, and
   line 143 skips unregistering for either control. Thus the open control no
   longer deliberately creates a ready CPU with its LAPIC ID removed. The
   noreg control keeps admission closed and reaches its own registry check at
   `kernel/src/test_harness.rs:38488`; the intended open-control ready check is
   at line 38480.

   **Concrete open-control interleaving on four CPUs:** the generic scenario
   first takes `r` at `kernel/src/test_harness.rs:38286` while held CPU3 has not
   yet become ready, giving cores=3. CPU3 then marks itself ready. The forced
   CPU1-not-ready snapshot at line 38327 now also gives cores=3 (CPUs 0,2,3).
   Line 38328 compares 3+1 against the earlier 3 and FAILs
   `machine_report_quiesced_cpu_dropped`, before the named late-AP-ready check.
   A successful seat control run establishes one schedule, not isolation of
   this discriminator. Synchronize the control's arrival before these generic
   measurements, or make their stability assumption explicit and enforced.
   QEMU controls were not executable here.

8. **PASS — composed pure transaction and discriminating facts tests.**
   `userland/tier-core/src/facts.rs:170` defines one BootTx containing the run,
   facts, speed invalidation and notice. The complete/refined arm at line 225
   resets the run and composes the ordinary comparison's writes at lines
   243–252; changed-A handling is at line 213. `answer()` at line 289 returns
   None outside Asked or for a mismatched A/B; normal, counting and duplicate
   answers are tested at `userland/tier-core/src/tests_facts.rs:262`.
   All 18 facts tests passed, within the crate's 42 tests. In a disposable copy,
   replacing the complete/refined transaction with only Normal plus the quiet
   defaults made exactly three of the 18 fail: refined storage (line 96), the
   post-accept returning-core case (line 212), and composed feature-change
   writes (line 140). The single-record persistence rule is an obligation on
   this pure API's future caller; this range adds no picker boot integration.

9. **PASS — nine-key layout and the specified four-field cut tuple.**
   `userland/settings-core/src/lib.rs:103` assigns disjoint 16-bit halves of
   FactsCpus to A and maximum B; line 117 assigns Notice's low byte to fields
   and upper half to from-A. These are unambiguous in the design's supported
   <=64-CPU domain (field flags are 1,2,4 at
   `userland/tier-core/src/facts.rs:19`). This is not a lossless representation
   of arbitrary u32 CPU counts; machines beyond 64 are explicitly outside this
   THINK's scope. CoreRun's separate layout and checked decoder are at
   `facts.rs:91`. Nine new keys plus seven existing ones fit MAX_ENTRIES=16
   (`settings-core/src/lib.rs:48`, line 366).

   The cut test packs A/B at
   `userland/settings-core/src/tier_keys_tests.rs:57`, observes precisely the
   THINK's four-field tuple at line 47, and recovers through the real plan/select
   functions at line 68. It checks every prefix, overwritten prefix and
   single-bit corruption for accept, decline, threshold, both composed resets
   and changed A at line 113. The whole old tuple or whole new tuple assertion
   passed. All nine keys refuse client writes at
   `userland/settings-core/src/lib.rs:282`, tested for every ID at
   `tier_keys_tests.rs:20`; the WM enforces that policy at
   `userland/neo-init/src/desktop_session/settings.rs:567`. Note the precise
   coverage limit: the cut tuple does not include GPU or notice values, and
   the helper never semantically packs Notice. Those are not additional tested
   transition fields; the nine-key raw-value roundtrip is a separate test.

10. **FAIL — the claimed T0c pitfall table and completed survey are absent from the supplied review artifacts.**
    `git diff --name-only 62cc07818 9887d4e57` contains no build report or survey;
    its only changed documentation is the ABI description. The named THINK is
    on its separate design branch, and its prior-art section at
    `edcce124f:docs/THINK-2026-12-07-ot128-t0c-hardware-facts.md:496` explicitly
    leaves the Microsoft and systemd source survey to the build, including
    licences and commit dates for code read. PR #213's body is still the T0a/T0b
    report, says T0c is outside that PR, and has no T0c survey; the queried
    comments supplied none either. No report location was supplied in response
    to the request during this review. This is an absent required section, not
    an inferred error in an unread vendor page.

    **Concrete input:** review exactly the dispatched three-commit range and
    the cleared THINK: there is no T0c table covering CP-8/17, 27, 29, 108, 79,
    2/3 and 12/26, nor the claimed vendor-page-unread disclosure to inspect.
    The existing pitfall bank is present (`docs/concurrency-pitfalls.md:372`,
    line 1060, line 1113, line 4768, line 3680, line 203, line 566 and line
    1037), but is not that change-specific table. In particular its CP-108
    serialized-rejection attribution assumes away item 3's timeout sequence,
    and a claim that the entire pre-CAS path takes no lock is disproved by
    item 1. Supply the claimed report/survey with stable references, then check
    its actual claims; the unavailable vendor page cannot be treated as read
    evidence here.

Validation: `cargo test -p machine-report-logic-tests -p tier-core -p
settings-core --features settings-core/tier-keys` passed (19, 42 and 4 tests).
Settings default and setup-keys suites also passed (13 and 5). Ran the isolated
18-test composed-write mutation described in item 8. Audited IPI writers,
registration sites, scheduler/ready publication, feature closure and all three
diffs. Semantic search was unavailable; used direct reads. No QEMU executable
was available; no kernel build, QEMU scenario, control boot, close-gate or
binary-identity comparison was run. Seat-reported kernel runs are not my runs.

Cleanup: removed `.relay-872-test/` and ran `cargo clean` in the worker folder; no throwaway worktrees or build output outside the worker folder were created.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->

Relay 1038 — chad — PR #262, Seat Q, `claude/xsave-area-cap`.

**FAIL: not clear to land at `ec1e9d7658aa1de60096115f8b7569fdb8e7d6da`.**
The 832-byte cap closes relay 1030's oversized-reservation counterexample, and
the size is never clamped. One new fallback defect remains: the boot CPU
advertises OSXSAVE while the admitted APs do not. A migrating user thread can
therefore fault after a successful capability check (F1, item 2). The kernel's
shared FXSAVE format itself remains consistent.

Fetched first and read the standing dispatch and queue line 1038. Reviewed the
named head, including its parent `13da30a4b`, against fetched main
`9501021f2dacff7a760ba8efc8f7b92ac2883770`. Their merge base is `af3c1995e`;
main's intervening commits make no kernel changes. All source locations below
refer to the reviewed head. Read the current PR body, including its evidence,
pitfall table and limitations. Semantic search was unavailable; used direct
file reads.

1. **PASS — computed area is bounded without undersizing it.**
   `kernel/src/arch/x86_64/fpu_logic.rs:38` takes the maximum of 576, leaf
   0xD.0 EBX, and every enabled component's offset plus size, then rounds up to
   64. On this 64-bit target even two maximal `u32` component fields and the
   rounding fit in `usize`; an oversized value cannot wrap into the accepted
   range. `kernel/src/arch/x86_64/fpu.rs:386` enumerates the components in the
   enabled mask, which is exactly x87|SSE|AVX (`:22`, `:299`).

   The new predicate (`fpu_logic.rs:60`) rejects the computed size above 832
   before the XSAVE publication stores (`fpu.rs:317`, `:330`). Refusal selects
   the existing 512-byte FXSAVE policy (`:321`, `:428`), whose save instruction
   writes 512 bytes (`:43`). There is no 832-byte substitution for a larger
   XSAVE buffer. For APs, `fpu.rs:220` writes the policy mask and `:230` computes
   their own need; `fpu_logic.rs:120` requires an exact XCR0 match and `:123`
   refuses a need larger than the published area. Rejection stops that AP
   before normal initialization (`kernel/src/arch/x86_64/mod.rs:203`,
   `kernel/src/arch/x86_64/smp.rs:327`). APs never resize the policy.

   Thus every CPUID-described extent is covered on admitted CPUs, including
   an understated aggregate EBX with accurate component leaves. This retains
   the existing assumption that component geometry describes the actual
   writes: it cannot establish safety against a hypervisor lying about both
   the aggregate size and component layout, or violating instruction semantics.

2. **FAIL — F1: OSXSAVE availability changes across migration on refusal.**
   `kernel/src/arch/x86_64/fpu.rs:321` restores BSP XCR0 to 0x3, but `:328`
   returns with CR4.OSXSAVE still set. After publication, `:175` only enables
   OSXSAVE on an AP if the global policy uses XSAVE. Under this FXSAVE policy
   it returns false; `kernel/src/arch/x86_64/mod.rs:179` has explicitly cleared
   the bit, and `:198` writes that CR4. `fpu.rs:217` then admits the AP without
   writing XCR0. Its inherited XCR0 need not equal the BSP's, but OSXSAVE=0
   makes AVX unusable there.

   Concrete input and sequence: use the PR's input, BSP CPUID.0D.0 EBX=16,384,
   AVX component offset=576/size=256, and an otherwise ordinary XSAVE-capable
   AP. Boot with `xsave-fpu`, without `xsave-area-uncapped`, and with
   `browser-runtime`. Both CPUs come online using FXSAVE. A ring-3 thread on
   the BSP reads CPUID.1 ECX bit 27 as 1 and records that XSAVE is available.
   It blocks in an IPC rendezvous; an AP completes it. The existing handoff
   migrates the thread to the completer's CPU
   (`kernel/src/ipc/mod.rs:868`, `kernel/src/sched/scheduler.rs:3094`, `:3123`,
   `:3176`). On resumption an XGETBV(0), or XSAVE using an otherwise valid
   aligned user buffer and mask 0x3, raises #UD because that AP has OSXSAVE=0.
   No AVX instruction or live YMM upper half is needed for this failure.

   Architectural basis: CPUID's OSXSAVE bit reflects the current CPU's CR4;
   XGETBV and XSAVE fault with #UD when that bit is clear. See Intel SDM
   Volume 1, sections 13.3 and 13.3.1 in the
   [December 2024 edition](https://cdrdv2-public.intel.com/843827/253665-sdm-vol-1-dec-24.pdf#page=321).
   The migration failure above follows from those rules and the repository's
   wake path; it is a source-derived finding, not a reproduced QEMU result.

   Answers to the three requested distinctions: **a fault is possible**;
   **CPUID is locally accurate**, but its OSXSAVE answer is not stable across
   migration; **there is no kernel save-format mismatch**, because every CPU
   uses the same global FXSAVE/FXRSTOR branch (`fpu.rs:43`, `:67`), and the
   context switch calls those helpers
   (`kernel/src/arch/x86_64/context.rs:122`). Correct AVX detection on either
   CPU rejects AVX, but that does not remove the XSAVE/XGETBV hazard.

   Required correction: make OSXSAVE availability consistent for the refused
   policy. Clearing BSP OSXSAVE after restoring XCR0 would match the existing
   AP fallback and avoid admitting a new per-CPU capability difference. Adapt
   `over_cap_for_test` (`fpu.rs:343`), which currently executes XGETBV
   unconditionally, and add a discriminator covering both CPUs' OSXSAVE
   answers and a user capability check across migration. Do not merely assert
   that AVX is disabled.

3. **PASS — no thread owns live AVX state at the rollback.**
   `_kernel_start` calls `enable_sse` at `kernel/src/main.rs:709`, before trap
   initialization (`:716`), AP launch (`:998`), and BSP scheduler initialization
   (`:1011`). `finish_xsave_init` invokes `publish_policy` only before
   `POLICY_PUBLISHED` (`fpu.rs:197`, `:201`, `:204`); later CPUs run `check_ap`.
   The new XCR0 rollback (`:321`) is therefore an early boot decision, not a
   transition imposed on an existing thread. The generic kernel target enables
   no AVX target feature (`kernel/x86_64-neoplutarch.json:14`); the kernel AVX2
   check follows final FPU initialization (`mod.rs:253`) and checks local
   OSXSAVE/XCR0 (`kernel/src/ai/ops/qk_matmul.rs:2029`). No thread's YMM state
   needs preservation across this write. This does not assert that firmware
   left the physical upper registers zero.

4. **PASS — the known 576 report still becomes 832 and is published.**
   Input EBX=576 and component (offset=576, size=256) gives
   `align64(max(576,576,832))=832` in `fpu_logic.rs:38`; `:61` accepts equality.
   `fpu.rs:330` publishes that size and mask 0x7. Independently passed the
   exact sizing KAT (`tools/fpu-logic-tests/src/lib.rs:50`) and the cap KAT
   accepting it (`:120`). CP-100's fix remains intact.

5. **PASS — host cases and scenario/control wiring, with runtime attribution.**
   Independently ran `cargo test -p fpu-logic-tests` at the named head:
   **19 passed, 0 failed, 0 ignored**. These tests include the five new cap
   cases at `tools/fpu-logic-tests/src/lib.rs:112`, `:120`, `:129`, `:137`,
   `:145`: 832 accepted; 896 refused (including EBX=833 rounded up); 16,384
   refused; and a 256-byte component at offset 4096 refused. These are tests
   of the real sizing/predicate module, not privileged publication executions.

   `kernel/Cargo.toml:811` supplies the 16,384 hook and scenario features;
   `fpu.rs:380` injects EBX while retaining real component leaves. The scenario
   is registered at `tools/xtask/src/main.rs:4646`, selects QEMU max at
   `:18653`, and requires the named refusal and exact policy log at `:26487`.
   `kernel/src/test_harness.rs:48135` rejects an active XSAVE policy or area
   other than 512, `:48138` checks the recorded refusal, and `:48141` checks
   mask/XCR0=0x3. Its two existing IRQ legs each run 64 rounds (`:48114`,
   `:48160`, `:48173`). With the kill switch the area is published as before,
   so the first assertion fails `reason=area_over_cap_published`.

   Seat Q reports the new scenario passing on four TCG CPUs and its kill-switch
   control failing with that reason, plus passing YMM context-switch,
   understated-EBX, AP-policy and both IRQ-preservation scenarios. Those are
   **Seat Q's runs**. I did not rerun them: QEMU and the ISO creation tool were
   unavailable. The new scenario reads BSP XCR0 and exercises BSP interrupt
   stubs; it does not test F1's ring-3 migration or AP OSXSAVE enumeration.

6. **PASS — kill-switch semantics and appropriately qualified binary evidence.**
   `kernel/Cargo.toml:805` declares `xsave-area-uncapped` and enables
   `xsave-fpu`. `fpu.rs:316` removes the whole cap branch, including rollback
   and log; `:337` removes its static. The remaining production sizing and
   publication path is main's for the same XSAVE configuration. Test-only
   injection and harness changes do not enter the product build.

   The PR's baseline is acceptable: main `af3c1995e` plus the feature
   declaration, with that feature on on both sides, controls Cargo's feature
   identity and resulting symbol/layout changes. It is evidence about the
   cap's removal under the same build inputs, not byte identity to unmodified
   main with a different feature set. Seat Q reports `.text`, `.rodata` and
   `.got` identical, with two source-location words differing in `.data`.
   That is not a whole-file identity claim.

   **The measurement was at `13da30a4b`, one commit before the reviewed head,
   and was not repeated at `ec1e9d765`.** I checked that the head adds only the
   two `#[allow(dead_code)]` attributes at `fpu_logic.rs:53` and `:59`. They
   do not change runtime operations, so the parent comparison plus that source
   inspection is acceptable rollback evidence. I did not independently build
   or compare the product ELF; exact head-section identity remains unmeasured.

7. **FAIL for the omitted migration capability seam (same F1); other pitfall
   claims PASS.** The required table is present in
   [PR #262's body](https://github.com/SecondStageTurbine/LogansOS/pull/262).
   Checked its entries against `docs/concurrency-pitfalls.md`:

   - CP-108 (`:4770`): guarded. Only the BSP can enter the cap branch, before
     the Release publication; APs read and check the immutable policy
     (`fpu.rs:197`, `:204`, `:245`). Existing rejection accounting and AP
     unregistration are unchanged.
   - CP-79 (`:3682`): the kernel AVX2 census claim holds. BSP XCR0=3 rejects
     AVX2; AP OSXSAVE=0 rejects it before XGETBV
     (`qk_matmul.rs:2031`, `:2038`). However, the table does not account for
     the new ring-3 OSXSAVE capability difference and migration sequence in
     item 2. Extend the row and its discriminator when fixing F1.
   - CP-100 (`:4621`): guarded. Component-based lower bounds are retained and
     the cap tests their rounded result (`fpu.rs:394`, `:317`).
   - CP-38 (`:1505`) and CP-41 (`:1718`): the existing FXSAVE path and kernel
     control-state reset remain; the reused IRQ legs check XMM preservation
     and MXCSR (`test_harness.rs:48230`, `:48265`, `:48287`).
   - CP-27 (`:1062`) and CP-29 (`:1115`): N/A to a new AP bootstrap or shared
     allocation protocol. The decision precedes AP launch (`main.rs:709`,
     `:998`); it adds no allocation or IPI and changes no readiness barrier.
     The new serial print uses the existing serial lock, so "no lock" should
     be understood as no new lock protocol, not no lock acquisition.
   - CP-110 (`:4811`): N/A to a new asm-register-allocation pattern. The
     existing XSETBV helper has fixed ECX/EAX/EDX inputs (`fpu.rs:494`), and
     CPUID still uses the compiler intrinsic (`:460`).

   This is a guard around existing XSAVE/FXSAVE initialization, not an
   unfamiliar new driver or instruction implementation. The table and its
   architectural reference satisfy the prior-art requirement; F1 concerns
   the completeness of the per-CPU capability analysis.

8. **PASS as scoped — no separate requirement to repair the older fallback.**
   `kernel/src/arch/x86_64/fpu.rs:303` still publishes FXSAVE without restoring
   XCR0 after a failed readback. This is inherited, not introduced or newly
   selected by this PR. On a conforming CPU a successful XSETBV(7) takes that
   mask; invalid or unsupported masks fault rather than silently applying a
   subset. Thus the older branch needs broken virtualization/readback to be
   reached. For a legal missing-bit subset of 0x7, AVX cannot remain enabled:
   x87 is required, and AVX requires SSE. A readback of 0x3 already has AVX
   off. There is no demonstrated new reachable lost-YMM case here that this
   cap PR must also fix. Normalizing fallback control bits centrally could be
   a useful follow-up, but does not excuse F1 on the newly reachable branch.

9. **PASS — limits stated; this is not a hardware certification.**
   No real Intel/AMD CPU is expected to exceed 832 for this mask; the fallback
   is intended for a bad virtual CPUID report. Neither I nor Seat Q supplied
   a hardware boot witness here. The injected aggregate-size report tests
   refusal plumbing on QEMU's ordinary component layout, not a CPU actually
   writing a 16 KiB XSAVE image. No independent product build, binary
   comparison, kernel clippy, full workspace suite or close-gate run was done
   for this docs-only relay. Seat Q's broader checks remain attributed to the
   PR. The two explicitly deferred items are head-level binary remeasurement
   and the inherited readback fallback; F1's missing migration discriminator
   is material to landing. This review does not certify the other stack-depth
   or asynchronous-interrupt premises from relay 1030.

Independently also ran `git diff --check origin/main...ec1e9d765` (clean).
Only this RETURN is changed on `codex/xsave-area-cap-chad`; no implementation
change or close-gate run was made. **Do not land this head until F1 is closed.**

Cleanup: ran `cargo clean` in the relay worktree (64 files, 10.7 MiB removed), removed the clean temporary worktree `.relay-1038-review`, and ran `git worktree prune`; no build output was created outside the worker folder.

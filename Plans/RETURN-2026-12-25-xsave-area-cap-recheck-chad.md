<!-- SPDX-License-Identifier: CC-BY-4.0 -->

Relay 1040 — chad — PR #262, Seat Q, `claude/xsave-area-cap`.

**CLOSED — relay 1038 F1 is fixed. PR #262 is clear to land at
`9f18c3153bebbfb21508a36bb1d139b11a39c6df`.** No open finding in this re-check.

Fetched first, read the standing dispatch and queue line 1040, and reviewed
exactly `ec1e9d765..9f18c3153`: one commit, four files. The branch tip matched
the requested head. RETURN starts from fetched main `72c16b9c5`. Read relay
1038's RETURN and the current [PR body](https://github.com/SecondStageTurbine/LogansOS/pull/262).
All source locations below refer to the reviewed head unless stated otherwise.
Semantic search was unavailable; used direct file reads.

1. **F1 — CLOSED.** `kernel/src/arch/x86_64/fpu.rs:326` restores BSP XCR0 to
   x87|SSE, `:329` clears CR4.OSXSAVE, and `:330` selects FXSAVE before policy
   publication (`:204`). Every AP starts with OSXSAVE removed from its CR4
   value (`kernel/src/arch/x86_64/mod.rs:179`); `fpu.rs:179` adds it only for
   an XSAVE policy, so the CR4 write at `mod.rs:198` leaves it clear under
   FXSAVE. `fpu.rs:217` admits that AP without touching XCR0. There is no
   later stale write of the BSP's local `cr4` variable: subsequent uses only
   inspect SMAP (`mod.rs:226`).

   Revisited the original concrete input: BSP EBX=16,384, AVX component
   offset=576/size=256, normal XSAVE-capable APs, `xsave-fpu` on and the kill
   switch off. All CPUs that can run threads now have OSXSAVE=0. CPUID.1 ECX
   bit 27 reflects that CPU-local bit at either privilege level. A thread
   checking on the BSP and resuming on an IPC-completing AP therefore sees
   the same zero answer. It cannot successfully check OSXSAVE on one CPU
   and then fault from its absence on another. A program that ignores the
   negative answer can still fault everywhere; that is no capability seam.
   AP XCR0 need not equal BSP XCR0 when OSXSAVE is clear.

2. **Order and subsequent instructions — CLOSED.** The XSETBV at
   `fpu.rs:326` precedes the CR4 clear at `:329`. The intervening operation
   reads CR4; neither it nor the fallback stores/log/return executes XGETBV,
   XSETBV, XSAVE or AVX. These are side-effecting asm operations, not pure
   expressions that may be discarded or interchanged. The save/restore
   helpers branch on the global policy (`fpu.rs:43`, `:67`) and use
   FXSAVE/FXRSTOR when false. IRQ entry calls those helpers
   (`kernel/src/arch/x86_64/idt.rs:421`, `:434`); the other existing context,
   timer and syscall callers keep the same shared policy.

   Searched all kernel XGETBV/XSETBV occurrences and read their guards.
   `fpu.rs:302` reads XCR0 before rollback; later `finish_xsave_init` calls
   go to `check_ap` (`:198`), whose FXSAVE return (`:217`) precedes its
   XSETBV/XGETBV at `:223`/`:225`. The other reader,
   `kernel/src/ai/ops/qk_matmul.rs:2038`, returns at `:2031` when CPUID says
   OSXSAVE=0. The AVX2 census thus vetoes AVX before any accelerated path;
   the VNNI availability path shares the AVX2 prerequisite. Generic kernel
   compilation enables no AVX target feature
   (`kernel/x86_64-neoplutarch.json:14`, `kernel/.cargo/config.toml:17`).
   In particular the scenario no longer executes XGETBV:
   `fpu.rs:350` returns only the refused size; `:385` reads CR4 and CPUID.
   No later kernel XCR0 reader on this FXSAVE path was left unguarded.

3. **Early window — CLOSED.** BSP `enable_sse` runs at
   `kernel/src/main.rs:709`, before trap installation (`:716`), AP launch
   (`:998`) and scheduler initialization (`:1011`). Entry has interrupts
   disabled (`:677`); kernel interrupts remain masked through this setup
   (`:714`). There is no scheduled thread, user execution, or installed
   kernel interrupt handler here that could own live AVX state or cache the
   temporary OSXSAVE=1 answer. The early serial/stamp code and the generic
   target do not execute AVX. AVX2/VNNI reports happen only after final FPU
   setup (`mod.rs:262`, `:265`). This is an early boot choice, not withdrawal
   of a capability from running threads; no claim about firmware's physical
   upper-register contents is needed.

4. **Assertion and removed-clear control — CLOSED.** The test-only call at
   `mod.rs:217` is after final FPU setup and admission. Its only boot callers
   are BSP `main.rs:709` and AP `smp.rs:327`, once per CPU. `fpu.rs:366`
   counts CPUs, CR4.OSXSAVE and CPUID's OSXSAVE separately. Although the CPU
   count increments before the two bit counts, the AP readiness Release
   occurs later (`kernel/src/sched/scheduler.rs:494`;
   `kernel/src/arch/x86_64/smp.rs:89`), and BSP bring-up reads readiness with
   Acquire (`smp.rs:302`). The normal completed barrier therefore covers the
   whole census. A missing CPU cannot satisfy the four-CPU oracle.

   `kernel/src/test_harness.rs:48131` reads the census, `:48132` reads the
   executing BSP again, `:48145` requires FXSAVE/512, `:48148` requires the
   recorded 16,384 refusal, `:48151` requires mask 3, `:48156` requires an
   AP, and `:48159` rejects any set bit. The BSP-only execution check is at
   `:48193`. `tools/xtask/src/main.rs:26490` additionally requires exactly
   four CPUs and both counts zero, with both repeated BSP reads false.

   Removing only `fpu.rs:329` leaves one BSP CR4 bit and one BSP CPUID bit
   set, so `test_harness.rs:48160` fails
   `osxsave_differs_between_cpus_under_fxsave`. Seat Q reports exactly that
   control result (counts 1/1), and the corrected four-CPU run passing. Those
   are Seat Q's QEMU runs, not mine.

   **Asserting this state is enough to close this narrow F1.** CPUID's
   OSXSAVE answer has no ring-3-specific cache; equal final hardware state
   on every CPU, established before user execution and left unchanged,
   removes the precondition of the migration failure. This is not a test
   of the scheduler's migration machinery. No ring-3 migration leg was
   added, and the PR explicitly says so. My previous request for such a leg
   is satisfied here by the stronger direct check of the offending state
   plus its removed-clear discriminator and the source ordering above.

5. **(a) CP-79 row — PASS.** The current PR pitfall table explicitly records
   the former BSP/AP OSXSAVE difference, IPC migration, the XGETBV fault,
   the clear on every CPU, the per-CPU discriminator and its removed-clear
   failure. These claims match items 1–4 and
   `docs/concurrency-pitfalls.md:3682`. It no longer limits the analysis to
   the kernel AVX2 census. The required pitfall/prior-art section is present.

6. **(b) Previous passing items — all retained.** Re-read the unchanged
   enforcing code and the four-file correction, rather than treating F1's
   closure as a replacement for the earlier checks:

   - Relay 1038 item 1: `fpu_logic.rs:38` takes the maximum of the aggregate
     and component extents and aligns up; `:60` rejects above 832.
     `fpu.rs:322` refuses before XSAVE publication at `:338`; `:468` publishes
     512-byte FXSAVE. No size is clamped. AP exact-mask and size admission
     remain `fpu_logic.rs:120` and `:123`; rejected APs halt at `smp.rs:329`.
   - Item 3: the early-window proof still holds, as detailed in item 3 above.
   - Item 4: EBX=576 plus AVX offset 576/size 256 still yields 832, accepted
     at equality. Host KATs at `tools/fpu-logic-tests/src/lib.rs:50` and
     `:120` still pass.
   - Item 5: independently reran all 19 host tests, including all five cap
     cases (`tools/fpu-logic-tests/src/lib.rs:112` through `:145`). The
     16,384 hook (`fpu.rs:420`, `kernel/Cargo.toml:811`) and QEMU-max wiring
     (`tools/xtask/src/main.rs:18653`) remain. Both IRQ legs still run 64
     rounds (`test_harness.rs:48114`, `:48180`, `:48192`). With the kill
     switch the scenario still fails `area_over_cap_published` at `:48146`.
     The new census replaces the now-illegal XCR0 read, as checked above.
   - Item 6: `kernel/Cargo.toml:805` enables the kill switch and `xsave-fpu`;
     `fpu.rs:321` removes the entire refusal/rollback/clear/log branch.
     The census call and helpers are test-only (`mod.rs:216`, `fpu.rs:361`).
     Updated head-level binary evidence is addressed separately below.
   - Item 7's previously passing pitfall claims still hold: CP-108
     (`docs/concurrency-pitfalls.md:4770`) has BSP-only publication before
     Release (`fpu.rs:197`, `:204`); CP-100 (`:4621`) retains component sizing
     (`fpu.rs:426`, `:434`); CP-38/41 (`:1505`, `:1718`) retain shared FXSAVE
     and the IRQ MXCSR/XMM legs. CP-27/29 (`:1062`, `:1115`) introduce no AP
     bootstrap, allocation or IPI protocol; CP-110 (`:4811`) introduces no
     new asm register-allocation pattern (`fpu.rs:500`, `:538`). The table's
     shorthand "no lock" still means no new lock protocol: serial logging
     uses its existing lock. CP-79's failed portion is now closed above.
   - Item 8: the inherited failed-XCR0-readback fallback at `fpu.rs:303`
     remains unchanged. It is not newly made reachable on conforming CPUs
     by this correction and remains explicitly outside this cap fix.
   - Item 9: hardware and broader stack/interrupt premises remain unproven
     by this relay. The hook changes the aggregate report, not the actual
     size written by a CPU. The PR still states those limits, the inherited
     fallback and the absence of a real migration leg. No hardware witness
     is claimed.

7. **(c) Product comparison — PASS as attributed evidence, now at this head.**
   The current PR body explicitly re-measures `9f18c3153`, replacing the
   parent-only evidence noted in relay 1038. Seat Q reports identical
   `.text` (1,631,173 bytes), `.rodata` (197,168 bytes), and `.got` (304 bytes),
   against main `af3c1995e` plus the feature declaration, with
   `xsave-area-uncapped` enabled on both sides. `.data` is 93,208 bytes with
   five source-location words changed: two by +82 in `fpu.rs`, three by +4
   in `mod.rs`. These are line-number differences, not whole-ELF identity.
   The source movements agree: the tail of `fpu.rs` is shifted by 82 lines
   (for example baseline `:394`/`:398` become head `:476`/`:480`), and the
   test-only four-line insertion at `mod.rs:215` shifts its later locations
   by four despite being compiled out. Main's intervening commits through
   fetched `72c16b9c5` change no kernel source or kernel Cargo manifest.

   This comparison controls Cargo feature identity; unmodified main with a
   different feature set is not a byte-identical baseline. The kill-switch
   source inspection agrees with removal of runtime cap behavior. I did
   not independently build or compare these ELFs: the exact byte counts,
   five-word classification and product settings are Seat Q's measurement,
   not a new measurement made by this relay.

Independently ran `cargo test -p fpu-logic-tests` in the detached reviewed-head
worktree: **19 passed, zero failed or ignored**, plus doc tests passing.
`git diff --check origin/main...9f18c3153` passed. Read the complete correction,
relevant initialization/save paths, prior RETURN and current PR evidence.
QEMU and ISO tooling were unavailable, so I did not run the four-CPU scenario,
either runtime control, other integration scenarios or a hardware boot.
No product build/comparison, workspace suite, clippy or close-gate run was
performed. The PR's passing integration/control results and broader checks
remain attributed to Seat Q. Only this RETURN is committed on the requested
RETURN branch; the implementation branch was not changed.

**PR #262 is clear to land.**

Cleanup: ran `cargo clean` in `.relay-1040-review`, removed that clean temporary worktree and ran `git worktree prune`; removed the temporary PR-response file; no build output was created outside the worker folder, and pre-existing files were left alone.

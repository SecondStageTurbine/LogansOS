<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 997 — install admission revision 5 — janus

**F1 OPEN; F2 CLOSED; F3 CLOSED; F4 OPEN. Section 3.1 is not ready for the build as written against current main.** The revision answers relay 984 faithfully, but main now has two relevant OT-101 protections that invalidate parts of that earlier review's premises: RUN's outer interrupt window and the device I/O gate's independent kill protection. Keep the adopted design; update its execution-context description and discriminators.

Reviewed the single commit `7fff7a828..9aca03f8b`, exactly `9aca03f8b26167115ce6b66a957979b764e32e0c` on `claude/ot129-pq-2b-think` (also its fetched tip). NOTE below means `docs/THINK-2026-12-13-ot129-2b3-install-admission.md` at that commit. Main citations are pinned to `314f2c3c90d721dc83c89c384530426c93a2ff7c`. Scope: the four findings and requested choices/context, docs only; no implementation approval.

## F1 — OPEN: the new window is specified, but distinguish LIST from RUN

**Closed portions:** NOTE section 3.1, interrupt and kill rows (lines 88, 93), costs (109–131), CP-64/CP-74 (155, 160), section 5 and section 13 explicitly require resident-memory-only hashing in `with_interrupts_enabled`, no installer/cache/model-lease lock, claim or user-access window across it, real syscall-arm coverage and a window-removed control. They state the allocator exception, conditional device-wait lifetime, uncached cancellation and post-check teardown recheck. These are suitable build obligations. Main's `kernel/src/arch/x86_64/mod.rs:518` restores the incoming IF; `kernel/src/mm/heap.rs:125` and :145 mask allocations/frees; `kernel/src/installer.rs:219` scopes the model lease lock locally. LIST copies results to user memory after listing (`kernel/src/arch/x86_64/syscall.rs:10485`, :10489). The lifecycle wrapper decides exit after arm locals drop (`syscall.rs:1629`, :1643); the stack acquisition checks teardown after winning (`kernel/src/mm/inference_stack.rs:326`). The new cancellation/cache wiring still needs implementation verification.

**Still false against current main:** NOTE section 2 and section 3.1 lines 88 and 111–114 say nothing before preflight enables interrupts and the borrowed-stack return therefore restores off. Entry is indeed off (`kernel/src/arch/x86_64/syscall.rs:725`), and LIST still reaches its work that way (:1514, :10485). But RUN now wraps `installer_ui::run` in `with_interrupts_enabled` at **:10507–10512**, before its preflight (`kernel/src/installer_ui.rs:170`). This is OT-101 commit `4d1a12609`. The runner restores the state at its call site, not necessarily the syscall entry state (`kernel/src/mm/inference_stack.rs:359`).

Concrete schedule: user RUN enters IF=0; its existing outer window sets IF=1; preflight does two borrowed-stack entries; each restores IF=1; remove only the proposed inner hashing window; hashing still runs IF=1 and ticks/shootdowns still succeed. Only after RUN's outer window returns is IF=0 restored. An oracle expecting off immediately after each check is wrong for RUN, and an inner-window-removed RUN leg need not fail. LIST can still discriminate on the missing window.

Required before build: describe both arms separately, preserve RUN's existing window (its filesystem parking locks need it), assert restoration to each actual call site's state, and explicitly make LIST the failing inner-window-removed control while retaining positive coverage through both arms. The lifetime/cache corrections otherwise close this part of F1. Residual phrases “Nothing is masked now” (line 133) and “no masked section to budget” (98) should also be qualified consistently with the allocator row.

## F2 — CLOSED: target selection and extended state

NOTE section 3.1's preemption row (91), CP-38/41/79 (164–166), section 5 and section 13 now distinguish software SHA-512 from emitted but unselected AVX2 code, retain `xsave-fpu`, add no AVX2 flag, and require an execution-CPU policy and unlike-CPU discriminator if target policy changes.

Checked main's matching dependency source: `third_party/ot61-browser/vendor/sha2-0.10.9/src/sha512/x86.rs:19` selects the software branch at :24 when the feature check is false; `third_party/ot61-browser/vendor/cpufeatures-0.2.17/src/x86.rs:13` makes it false for this freestanding target without the compiled feature. This matching vendored source is not a claim that the kernel uses the browser vendor directory. `kernel/x86_64-neoplutarch.json:8` and :14 define the target; my cfg query confirms `target_os="none"`, SSE/SSE2/x87 and no AVX2.

Main preserves the interrupted register image around the handler (`kernel/src/arch/x86_64/timer.rs:282`, :298), resets handler MXCSR at :291, and separately preserves thread state at switches (`kernel/src/arch/x86_64/context.rs:122`, :152). `kernel/Cargo.toml:1704` retains the feature dependency. The inherited discriminators exist at `kernel/Cargo.toml:774`, :806, :809 and `docs/concurrency-pitfalls.md:1551`, :1635 (including timer/MXCSR legs). These are retained obligations, not tests rerun here.

## F3 — CLOSED: depth, measurements and untouched gap are separate

NOTE section 3.1's size/overflow rows (95–97), hashing costs (124–125), section 5 and section 13 require:

- The larger live call-chain depth of the two separate entries, on each shipping profile's final code generation, including wrappers, alignment, indirect/assembly callees; failure for any unbounded path; asynchronous reserve for timer frame, CPUID-sized state and deepest applicable handler.
- High-water and canary measurements for valid and refused inputs under preemption; the same depth discipline and caller high-water for hashing on the ordinary 32 KiB stack.
- A separate largest untouched downward-gap bound against the adopted 1 MiB unmapped low extent, with placement/classification tests extended; the oracle accepts and identifies either the named double fault or the timer-copy plain page fault.

Main supports these distinctions: `kernel/src/mm/inference_stack_logic.rs:19` defines usable capacity separately from :23's current guard and :27's region length; :29 and :31 define canary/fill. `kernel/src/mm/inference_stack.rs:273` reports depth/canary after a call; its header at :42 explicitly identifies the plain-page-fault case and absent probes. The timer writes the copied frame before leaving IST (`kernel/src/arch/x86_64/timer.rs:235`, :239, :246), then reserves aligned extended state (:282) and invokes the handler (:296). `kernel/src/sched/thread.rs:58` sets the ordinary 32 KiB stack. The current 64 KiB guard is not mistaken for an already implemented 1 MiB extent. Numeric bounds and final-profile results remain build gates.

## F4 — OPEN: device completion now has independent kill protection

NOTE section 3.1 CP-30/65 (158, 156), section 5 and section 13 do adopt relay 984's requested controlled-device sequence, marker-entry witnesses for both arms, positive waiter/holder legs and post-win race. CP-74 is rewritten for the caller's hashing context. However, the claim that the device-parked thread is taken raw unless inference-marked is no longer true for the normal virtio route.

Main's token scan still uses `kill_protected` (`kernel/src/sched/scheduler.rs:1391`, :1397), but that predicate now also includes `park_protected` (:1652–1661), including `park_holds > 0` (:1664–1671). The virtio submitter creates a `ParkHold` before acquiring its I/O gate and retains it across completion (`kernel/src/drivers/block/virtio_blk.rs:802–817`). Parking mutex guards also carry holds (`kernel/src/sync/park_mutex.rs:87`, :181). Thus this is not merely the Ready-only protection discussed in the revised table.

Concrete schedule: remove only the install inference marker; enter real RUN, acquire its install claim, submit virtio I/O and park for the test-controlled completion while the I/O gate's ParkHold is live; kill; the token scan skips the thread because `park_holds > 0`; complete I/O; it resumes, drops its locals/claim, and exits at the ordinary syscall boundary. The proposed negative control can satisfy the release/exit oracle without the marker. Relay 984's suggested control needs correction against OT-101, not mechanical adoption.

Required before build: retain this real-device leg as positive coverage of overlapping protections and the two marker-entry witnesses. Specify a separate marker-only discriminator at a controlled token park with claim/locals live and all other kill-protection predicates demonstrably false, or explicitly design a scoped test-only isolation of the competing protection. Name the hook and assert those predicates in the design; do not disable production I/O protection or CP-95 globally. Then marker removal must fail the claim-lifetime oracle. Update CP-30/65 to acknowledge CP-114 and the independent park/holder protections.

## Choices, sharing, carryover and prior art

**PASS as settled choices:** NOTE sections 3.1, 9 and 13 record the whole-syscall marker, dev-optimised `sha2` with hashing on the caller stack inside its window, and 1 MiB unmapped low extent on the existing stack with extended placement/guard tests. Main anchors are `kernel/src/arch/x86_64/syscall.rs:1622`, `kernel/src/sched/thread.rs:58`, and `kernel/src/mm/inference_stack_logic.rs:19`. Section 12's historical table still says the dev choice is pending; harmonise that editorial remnant with the explicit revision-5 decision. No choice needs reopening for F1/F4.

**PASS:** section 3.1 lines 102–108 disclaims latency bounds and FIFO/unlimited-load fairness, consistent with the CAS/yield lock (`kernel/src/mm/inference_stack.rs:311`, :374). Sections 5 and 12 explicitly say the first-half results do not prove this new context or real syscall entry. I do not adopt those reported runs as my evidence.

**Prior-art item:** sections 3.1 and 6 contain the pitfall table and dated/licensed in-tree reuse entry (MPL-2.0, consistent with `kernel/src/mm/inference_stack.rs:1`); inherited external precedents and the unverified AVB source are disclosed. No new external-source claim was introduced or independently revalidated in this narrow re-check. The operative depth/gap obligations now hold as design requirements; section 6's leftover “measured largest frame” summary should refer to both corrected checks. The pitfall claims concerning parked device ownership remain open under F4.

## Checks and disposition

Ran fetch, dispatch and queue reads, exact-commit diff/history and source inspection, and `rustc -Z unstable-options --print cfg --target kernel/x86_64-neoplutarch.json`. Semantic search was unavailable; used direct reads. No compilation, QEMU, tests, close gate or disk reclaim. All measured timing/stack/scenario numbers in the note remain Seat Q's reports.

Before starting section 3.1's build, correct F1's per-arm IF expectations/control and F4's marker-only discriminator against the pinned main. F2/F3 and the adopted choices are closed at design level; their implementation and measurement gates remain owed.

Cleanup: removed nothing; this relay created no throwaway checkout/worktree or build output.

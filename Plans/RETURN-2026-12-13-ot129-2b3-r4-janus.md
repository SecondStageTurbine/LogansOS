<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 984 — install admission, revision 4 — janus

**Verdict: FAIL as written; section 3.1 is not ready for the build.** Reusing the inference stack is a
reasonable design. The blockers are the interrupt contract outside the borrowed stack, the incorrect
kernel-runtime AVX2 claim, the overflow proof/diagnostic, and a kill control that does not discriminate on
today's main. These are corrections to the design and its tests, not a request to resurrect masked checks.

Reviewed `docs/THINK-2026-12-13-ot129-2b3-install-admission.md` at **7fff7a828bc4f2ec51e8ede8b5614d1214bd47aa**
on `claude/ot129-pq-2b-think`, specifically section 3.1 and its consequences in 3.6, 5, 6, 9 and 12.
Main citations below are pinned to **229b0fd6037f83f8f81db345906b28a07ed2ed67**. `NOTE:n` means a line of that
exact note. The implementation is not on main: citations marked **BUILD** refer to **2cfdc0596**, the first-half
implementation available when the note was written; I also inspected the stack at **75d0d16c7** and the
subsequent first-half changes through **6fb966ff6**. I did not substitute that later tip for the reviewed note.

Ran fetch, dispatch/queue reads, source/history/diff inspection, and
`rustc -Z unstable-options --print cfg --target kernel/x86_64-neoplutarch.json`. The last command only prints
configuration; it reported `target_os="none"`, SSE/SSE2/x87, and no AVX2. No compilation, QEMU, test suite,
close gate or disk reclaim was run. The timing, frame sizes, high-water figures and partial scenario results
in the note remain the author's measurements, not mine. Semantic search was unavailable; used direct reads.

## 1. Existing mechanisms — PASS for reuse; FAIL for the unqualified interrupt/lifetime description

Section 3.1's central mechanisms exist:

- **Holder and lock:** `kernel/src/mm/inference_stack.rs:254` acquires before preparing/entering the stack,
  calls `interruptible` at :264, and releases after returning to the caller's stack at :279. `interruptible`
  uses `with_interrupts_enabled` at :359; `kernel/src/arch/x86_64/mod.rs:518` enables IF and restores the
  incoming state on return. `Held::acquire` at :300 uses an acquire CAS, and its contended round at :374
  yields and executes an instruction between STI and CLI. `Held::drop` at :346 clears ownership and does a
  release store. A waiter cannot mask-spin forever while withholding the holder's CPU.
- **No recursive acquisition or storage dependency:** the intended closures call only anchor/admission.
  **BUILD** `kernel/src/signed_install.rs:92` has two separate entries; :158 and :182 access the verdict cache
  outside them. **BUILD** `kernel/src/installer.rs:514` finishes `pinned_sources` before `check_signed` at
  :518 and takes the install claim only at :519. Main's `kernel/src/installer.rs:219` keeps `MODEL_LEASES`
  local to `pinned_sources`. Neither the verifier nor the allocator calls the inference-stack runner.
  Re-entry would indeed deadlock, so keep the explicit prohibition and inspect both call sites in the build.
- **Preemption and migration:** main's `kernel/src/arch/x86_64/timer.rs:209` enters on IST, :233 obtains the
  interrupted ring-0 RSP, and :238 copies the return frame there. `kernel/src/sched/thread.rs:143` stores
  RSP per thread; `kernel/src/arch/x86_64/context.rs:114` saves it and :127 restores the incoming RSP.
  `kernel/src/mm/inference_stack.rs:77` maps the stack once, globally, before user pmaps/APs. Scheduler
  preparation uses the incoming thread's ordinary kernel-stack top for later user entry
  (`kernel/src/sched/scheduler.rs:920`; `kernel/src/sched/thread.rs:446`); it does not replace the saved
  borrowed-stack RSP. No CPU-local pointer is carried by the proposed verifier closure. Migration of the
  saved context is sound; this is not a claim that every ready holder is routinely migrated.
- **Kill and dying holder:** `kernel/src/arch/x86_64/syscall.rs:1622` documents and :1629 implements the
  wrapper: mark before the arm, decide teardown after its locals have dropped, clear, drop the process
  anchor, then exit if needed. The decision is made while marked; the diverging exit itself is after the
  marker is cleared. `kernel/src/sched/scheduler.rs:318`, :1390, :1651 and :1789 protect both ready and
  token-parked marked threads. `inference_stack.rs:326` rechecks cancellation after winning; :334 checks
  on a failed acquisition. A running holder retains ownership until its own return/drop. Kernel faults are
  fatal, and `kernel/x86_64-neoplutarch.json:12` selects abort, so this is not panic unwinding/recovery.

**F1 — section 3.1's hashing IF claim has no enforcing operation.** NOTE:102 says inventory SHA-512 runs
with interrupts on, “as the installer's other work does.” Section 2 correctly says the opposite about
today's syscall path. Main's arms (`kernel/src/arch/x86_64/syscall.rs:1514`, :1516), implementations (:10472,
:10503), and `kernel/src/installer_ui.rs:98` do not enable IF for preflight. `inference_syscall` is a lifetime
wrapper, not an IF-on wrapper. The borrowed-stack runner restores IF; it does not leave it enabled for
`check_inventory`. The first-half build adds no compute window either (**BUILD** `signed_install.rs:104`).

Concrete schedule: LIST enters with IF=0, an uncached valid medium passes both checks on the borrowed stack,
the second entry returns with IF=0, and inventory hashing starts over the large model on the caller stack.
The BSP cannot take its timer during that hash; a peer's shootdown can wait beyond its deadline. Optimising
`sha2` changes the duration, not IF. Correct the text and explicitly wrap the pure inventory hashing in
`with_interrupts_enabled`, with no installer/cache/model guard or user-access window held. Gate this through
the actual LIST and RUN syscall arms, not just direct kernel calls made by an already-IF-on test thread.

Also qualify “on for the whole time,” “closure takes no lock,” and “nothing is held masked” (NOTE:84, :140,
:142). **BUILD** `userland/signed-manifest-core/src/verify.rs:34` constructs the signed message;
`envelope.rs:166` allocates vectors. Main's `kernel/src/mm/heap.rs:125` and :145 mask and lock during
allocation/deallocation. The concrete sequence is verifier → signed-message allocation → masked heap lock
→ return to IF=1. This is an existing, non-sleeping allocator dependency, not a recursive inference-stack
dependency. Say “no verification-long masking; existing short allocator sections remain,” and retain the
shootdown contention gate. No evidence here establishes a new allocator deadlock.

Finally, the entire marked install syscall is not guaranteed to finish in seconds. A later storage wait may
never complete: RUN releases the inference stack, submits device I/O, parks, and is killed before completion;
the marker correctly preserves it, but a device that never completes leaves it parked. Main documents this
limit in `docs/concurrency-pitfalls.md:4302`; the actual token wait is
`kernel/src/drivers/block/virtio_blk.rs:914`. State “exits after the arm returns, provided its device waits
complete,” not a bounded kill latency. The pure signature holder still has a finite computation to finish.

## 2. Vector state — FAIL the runtime-selection claim; PASS the existing save/restore mechanism

Section 3.1, NOTE:87 and CP-79 at :143, conflates an emitted backend with an executable runtime choice.
Ed25519 does use SHA-512: the pinned `ed25519-dalek` 2.2.0 source's `src/verifying.rs:374` computes
`RCompute::<Sha512>` in `verify_strict`; **BUILD** `signed-manifest-core/src/verify.rs:39` calls that API.
Main's `Cargo.lock:679` pins that Ed25519 version, and :2306 pins `sha2` 0.10.9 with `cpufeatures` 0.2.17.

**F2 — the pinned kernel target does not do the claimed runtime AVX2 selection.** The matching source is
also readable in main at `third_party/ot61-browser/vendor/sha2-0.10.9/src/sha512/x86.rs:14`: the call at :21
depends on `avx2_cpuid::get()`. But
`third_party/ot61-browser/vendor/cpufeatures-0.2.17/src/x86.rs:13` expands that check to **false for
`target_os="none"` unless the requested target feature is compiled in**, in which case it is constant true.
The global runtime cache in that crate's `src/lib.rs:183` is bypassed in this configuration. I checked the
resolved registry sources as well as these matching vendored copies; the browser copy is evidence of the
source, not an assertion that the kernel depends on the browser vendor directory.

Concrete discriminator: use the unchanged kernel target/config (`kernel/x86_64-neoplutarch.json:8`, :14;
`kernel/.cargo/config.toml:14`) on an AVX2-capable CPU. The cfg result above selects false, so SHA-512 takes
the software backend even if an unoptimised image retains the AVX2 symbol. With global `+avx2`, the choice
would instead be unconditional, not runtime detection. Correct both the preemption row and CP-79. Do not
introduce global AVX2 flags to make this sentence true.

**Extended state is nevertheless required by the shared feature and is correctly preserved.**
`kernel/Cargo.toml:1704` is exactly `inference-stack = ["xsave-fpu"]`. The timer saves before Rust and
restores before return (`kernel/src/arch/x86_64/timer.rs:282`, :298); the context-switch shims save/restore
per-thread areas (`kernel/src/arch/x86_64/context.rs:122`, :152; `kernel/src/sched/scheduler.rs:917`, :937).
The interrupted verifier's register image is in the suspended interrupt frame; restoring the scheduler's
image alone is not the whole argument. When that frame resumes, its own restore puts back the verifier's
state. `kernel/src/arch/x86_64/fpu.rs:42` / :66 select XSAVE/XRSTOR or the legacy fallback.

The BSP publishes one mask/size (`fpu.rs:289`); APs validate it (`:209`;
`kernel/src/arch/x86_64/fpu_logic.rs:94`), and a nonconforming AP stays offline
(`kernel/src/arch/x86_64/mod.rs:203`). Thus the saved state is restored on **any admitted CPU**, including
after migration. On a non-XSAVE machine the fallback is appropriate because this kernel's SHA-512 is scalar.
Keep `xsave-fpu`; other inference code can use YMM. State preservation does not prove AVX2 instruction
compatibility: AP policy checks AVX/XSTATE, not leaf-7 AVX2. If detection/flags ever change, CP-79 needs an
execution-set capability rule and a heterogeneous-CPU discriminator. That is a future condition, not a
current scalar-SHA migration failure.

## 3. Sharing with inference — PASS for the specified two finite callers, subject to F1

Section 3.1's two acquisitions do not form a wait cycle with generation. Main's real generation enters
`try_run` at `kernel/src/arch/x86_64/syscall.rs:4950`; other deep inference routes use the same runner at
:4286, :5269 and :5518. A verifier holder does not need a model, accelerator admission, residency migration,
storage completion, or another entry to finish. Its caller holds neither the verdict mutex nor an install
claim while waiting. The generation route has no callback to the installer. A generation already holding
the stack finishes or cancels at its token checks (:5323; :5390), after which verification may enter.

**What inference observes:** it yields in the acquisition loop while install holds the stack. `try_run`
does not mean nonblocking “busy”: it waits. On success it executes normally; if its own process is torn down
while waiting it returns cancellation, mapped to `ECANCELED` at `syscall.rs:4953`. It does not get an
install-specific error or share the verifier's frames. A waiter may lose the first release to the installer's
second check. Neither latency is a hard millisecond bound, and the CAS lock promises no FIFO fairness under
an endless stream of additional callers (`inference_stack.rs:311`). For one install and one inference call,
finite holders and normal scheduling suffice; do not turn that into an unlimited-load starvation guarantee.

The residency daemon and its synchronous backstop do not acquire this stack. Main's daemon uses
claim-or-skip migration (`kernel/src/ai/residency_daemon.rs:358`, :389); the synchronous path kicks it and
continues into `evict::ensure_room` (`kernel/src/ai/exec_dispatch.rs:147`, :157), with CPU fallbacks at :174
and :215. Neither waits for a daemon cycle or the install verifier. The holder is preemptible, and stack
waiters yield, so sharing adds no resource dependency that starves that backstop. This is a structural
finding, not a measured daemon-latency result; add heartbeat/progress observations to the contention leg.

The new holder cannot hold the stack across storage: it verifies resident kernel bytes and returns before
the claim/classification/write paths. **BUILD** `installer.rs:518` versus :519/:527 shows that ordering;
main's claim I/O is `kernel/src/drivers/block/install_claim.rs:162`. Keep the hashing fallback, if chosen,
limited to already resident slices too. The whole-syscall lifecycle marker is not whole-syscall stack
ownership. A later blocked install therefore leaves the inference stack available, even in the dying-I/O
case in item 1.

## 4. Stack depth and guard — FAIL the proposed proof as stated

Sections 3.1, 5 and 6 (NOTE:91–93 and the largest-frame build gate) must distinguish **capacity** from
**catching overflow**. A 43,640-byte maximum frame is not the maximum live call-chain depth. The actual path
includes the stack-switch/closure wrappers, anchor or `admit_fresh_under`, decoding and signature wrappers,
Ed25519/SHA-512 or ML-DSA decode/verify, plus interrupt/context-switch frames. Main's
`userland/pq-core/src/mldsa87.rs:188`, :206 and :214 already demonstrate nested verification frames.
The two top-level checks are separate acquisitions, so take their maximum; do not add their two completed
high-water measurements together.

**F3 — a frame-only check cannot establish the stated spare capacity or universal named-DF outcome.**
For a concrete capacity-check counterexample, a test chain of seven simultaneously live 43,640-byte frames
passes the proposed per-function threshold yet exceeds the 256 KiB stack. This is a counterexample to the
check, not a claim that the present verifier has seven such frames or was observed overflowing. Interrupt
entry adds depth absent from Rust's per-function metadata (`kernel/src/arch/x86_64/timer.rs:235`, :252,
:284), including the CPUID-sized save area. The entry check is an admission floor, not enforcement of a
maximum subsequent depth (`userland/pq-core/src/mldsa87.rs:69`, :195). Accordingly, 256 minus 176 KiB is a
nominal budget, not a demonstrated 80 KiB remaining at every interrupt point.

There is also a concrete diagnostic counterexample on main: force the holder's RSP near the mapped bottom
and deliver a timer tick so its 40-byte destination frame overlaps the low guard. The copy at
`kernel/src/arch/x86_64/timer.rs:239` faults **while RSP is still on the timer IST**, before :246 switches it.
That is a fatal page fault, not necessarily the named double fault. Main explicitly documents this at
`kernel/src/mm/inference_stack.rs:42`; the special name is in the DF handler only
(`kernel/src/arch/x86_64/idt.rs:1123`). Retain the plain-PF exception in the design and oracle.

The build check must cover the maximum **simultaneously live** stack depth of each entry's reachable call
chain, using the final dev/product/release code generation after the profile changes. Include caller/closure
frames, alignment, return addresses, indirect callees, runtime/assembly code and interrupt/XSAVE/handler
reserve. Unknown dynamic depth or uncovered assembly must not silently pass. Repeat actual-stack high-water
and canary measurements on valid and refusal paths, with interrupts/preemption, and on the caller's 32 KiB
inventory-hash path. A fill scan detects touched memory, not every reserved-but-untouched stack byte, so it
complements the static/assembly accounting.

Separately, a per-frame check is useful for guard crossing: ordinary calls push return addresses and often
touch the adjusted RSP, so accumulated depth is not automatically an unprobed jump. Bound the maximum
downward **untouched gap** between stack accesses, including alignment, assembly stack adjustments and any
dynamic allocation/prologue, against the guard. Do not present the call-chain sum as the only possible
guard-skip proof, or the single largest Rust frame as the capacity proof. A larger guard is my preference
(item 6); it still does not supply usable stack capacity or validate the call-chain budget.

## 5. Pitfall table and discriminators — FAIL; present, but incomplete/non-discriminating

The table exists in section 3.1, NOTE:129–143, and section 6 declares the right SMP-core review tier. Its
individual rows read as follows against main:

| Row | Result and required discriminator |
|---|---|
| CP-63 | PASS: two verifier callers and verifier/generation contention with correct outputs exercise exclusion/yielding (`inference_stack.rs:300`, :374). Include both acquisition orders. |
| CP-64 | PASS for signature holders: existing IF-on runner plus shootdowns under contention (`inference_stack.rs:359`). F1 remains for hashing; short allocator masking still exists. |
| CP-65 | FAIL the claimed marker-removal control; see F4 below. Positive waiter/holder cancellation legs remain useful. |
| CP-95 | PASS inherited ready-thread protection (`sched/scheduler.rs:1664`); name `kill_ready_in_kernel` and its control instead of only “main's scenario.” |
| CP-30 | FAIL as a discriminator for the widened syscall marker: the listed signature holder/waiter legs do not exercise a storage token park with owned claim/locals. Add that leg. |
| CP-66 | PASS as an explicit non-applicability: signature verification does not enter accelerator admission. No artificial accelerator test is needed. |
| CP-74 | FAIL as an asserted current IF property (F1); depth and actual-syscall tick tests are the right obligations once the window is specified. |
| CP-2/37 | PASS for the yielding outer lock, with the allocator qualification in item 1. Main's heap masks its own lock (`mm/heap.rs:125`, :145); it has no dependency on a waiter or the inference stack. |
| CP-73 | PASS inherited instruction-sized window (`inference_stack.rs:375`–:380). |
| CP-91/111 | PASS for absence of last process/pmap-reference teardown under a new global masked lock. Replace “nothing held masked” with the actual short allocator dependency; verifier-owned byte buffers can be freed inside the closure, but they do not trigger pmap shootdowns. |
| CP-79 | FAIL the factual classification, F2. On this target SHA-512's AVX2 runtime cache is not used. Record the cfg discriminator and the conditional obligation if target policy changes. |

**F4 — the control can pass with the marker removed.** Schedule A's real LIST syscall waiting for B's
stack: A calls `yield_now` and becomes Ready with `in_syscall=true`. Kill A with its lifecycle marker
disabled. `kernel/src/sched/scheduler.rs:323` still refuses to zombify it because `ready_kill_safe` at :1664
is false. A resumes, sees cancellation, unwinds, and exits at the ordinary boundary. Likewise, preempt a
pure holder: its Ready frame has the same independent protection. Both proposed controls can meet the
positive oracle without the new marker. That is not proof of the marker wiring.

Use a real install syscall parked on a controlled device completion while it owns its claim/locals, then
kill it, complete the I/O, and check locals/claim release and boundary exit. The token scan at
`scheduler.rs:1390` tests `kill_protected` without the Ready-only rule. Removing the install marker must
then fail the resource-lifetime oracle. Also retain direct marker-entry witnesses for **both** LIST and RUN,
the post-CAS cancellation race, and the ordinary preempted-holder/reuse legs. Do not disable CP-95 globally
just to make an obsolete control fail.

At least **CP-38** is missing despite being directly relied on: an interrupt during SHA-512/scalar compiled
code can have live XMM state, regardless of the erroneous YMM claim. Add the existing `irq_xmm_preserve`
discriminator and the extended-state migration/context-switch one (`kernel/Cargo.toml:774`, :808;
`docs/concurrency-pitfalls.md:1504`). Include the related CP-41 MXCSR boundary obligation, already enforced
by `timer.rs:291` and its existing tests. Concrete negative sequence: interrupt a live vector computation,
let the handler use XMM, return without restoring; the result changes. Same-CPU handler preservation and
cross-CPU task preservation are different obligations. No need to invent a new test for every inherited
pitfall, but the table must name these applicable obligations rather than declaring the supplied list complete.

## 6. The three choices — PASS as choices; these are my picks

**(a) Whole install-syscall marker.** Keep it. It covers the installer-owned vectors/claim across later
token-parked I/O as well as stack participation (`scheduler.rs:1390`). A narrower marker could protect the
pure checks, but leaves the broader existing install ownership/kill problem to a separate audit. It also
requires care not to invoke the boundary-exit wrapper from inside a scope whose outer locals still own
resources. Whole-arm wrapping follows the existing contract at `syscall.rs:1622`. State the unbounded-device
wait limitation and test it as in F4. Map cancellation without storing a transient cancellation verdict in
the boot-wide immutable-medium cache; check teardown again after a completed holder before proceeding.

**(b) Optimise `sha2` in dev; keep inventory hashing on the caller stack, with an explicit IF-on window.**
The 13,880-byte software frame alone is an uncomfortable part of 32 KiB; optimisation must be accompanied
by the full caller-chain measurement in item 4. This avoids holding the one inference stack for a whole
large-model hash. Enumerate affected dependency consumers and compare code size/depth as the note promises;
do not treat the profile change as feature-local or as proof that feature-off generated bytes are unchanged.
Section 3.6's no-feature-change rule can hold, but performance/codegen changes are broader than that rule.
If the profile change is refused or the caller-depth bound fails, hashing resident memory on the inference
stack is a viable fallback, with explicitly longer generation latency and its own cancellation/tick tests.

**(c) Larger low guard, plus the corrected checks.** Prefer a 1 MiB unmapped low extent on the existing
stack over relying solely on the 43,640/65,536 comparison. `kernel/src/mm/inference_stack_logic.rs:19`–:27
separates usable memory from guard address space; this does not allocate another stack or increase its
physical backing. Extend the region-placement and guard-classification tests if changed. A rigorously
checked 64 KiB untouched-gap bound would also be defensible; the proposed largest-frame-only check is not
that complete proof. Neither guard size replaces a bound on live depth plus asynchronous entry reserve.

## 7. Own-stack alternative — PASS

Section 3.1, NOTE:123–127, fairly identifies independent progress and independently sized guards as the
benefits. It would need the same preemption/vector/lifetime reasoning and its own mapping/ownership tests
(`kernel/src/mm/inference_stack.rs:75`, :254, :300), or a carefully factored common implementation.
Literal duplication of roughly 300 lines is not inevitable; a reusable runner could avoid it. Nevertheless,
maintaining another instance/lifetime and its integration tests is real cost. With two short, finite,
resident checks and no dependency cycle in item 3, the reason to start by sharing holds. Reconsider if
generation latency or service isolation proves unacceptable. Enlarging a guard does not itself require an
independent stack.

## 8. First-half carryover — PASS for logic/fixtures, not for old execution-context evidence

Section 12 correctly carries the pure admission/inventory semantics, manifest mapping/builder/checker,
trust-anchor plumbing, W0 position, immutable-medium cache, and verify-only terminal refusal. Relevant
**BUILD** sources: `userland/signed-manifest-core/src/fresh.rs:53`, :72, :139;
`kernel/src/install_manifest_logic.rs`; `tools/xtask/src/install_manifest.rs:167`, :242, :303;
`kernel/src/signed_install.rs:92`, :127; `kernel/src/installer.rs:518`, :587. The refusal drops the prepared
state and returns no successful `Prepared`; it does not accidentally continue into main's install call
(`kernel/src/installer_ui.rs:183`). Main's `kernel/src/main.rs:234` confirms the eight-module limit.

The old stack, `verify-stack` feature, machine-check retargeting, masked-time gate and crypto-speed profile
rationale are correctly withdrawn. The later build at `4919053d4` actually removes three profile package
entries (`ed25519`, `ed25519-dalek`, `curve25519-dalek`), not literally two lines, and improves inventory
rejection/hash order; this does not alter the reviewed stack proposal. Check final feature composition and
feature-off dependencies again when substituting `inference-stack`/`xsave-fpu`.

The existing scenarios and fixtures carry as tests to adapt, not as passed evidence for the new context.
In particular **BUILD** `kernel/src/test_harness.rs:49261` exercises list/run logic, including a direct
`installer_ui::run` at :49271, rather than proving the new syscall wrapper. `signed_install::check` at
:49308 is also called directly. Add real syscall-entry legs. Preserve the note's honest statement that
`install_verify_only` did not finish; neither its partial verdicts nor the old 61–63 KiB high-water settles
the new profile, IF-on stack, kill or migration gates.

**Required revision before build:** specify the inventory IF window and precise lifetime limits; correct
SHA-512/CP-79 for the actual target; separate live-depth, untouched-gap and fault-oracle checks; repair the
marker control and add the missing interrupt-state obligations. The mechanism reuse itself need not be
redesigned.

Cleanup: removed nothing; this relay created no throwaway checkout/worktree or build output.

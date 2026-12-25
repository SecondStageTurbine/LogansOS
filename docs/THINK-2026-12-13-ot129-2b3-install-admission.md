<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-129 rung 2b.3 — signed admission in the installer (design, revision 6)

**Date:** 2026-12-13. **Seat:** Q. **Status:** a design note. **Revision 4 changes section 3.1 only** (and the
lines that depend on it: 3.6, the stack's tests in section 5, the standing rules in section 6). Revision 3 was
passed by relay 959 as a conditional design: the build had to show one masked section under 10 ms, measured in
the kernel under contention. The first half was then built far enough to measure it
(`claude/ot129-pq-2b-3a`, `75d0d16c7`), **and the condition is not met in the gate's environment**. By
revision 3's own rule the interrupts-on form is designed first; this is it. It has not been built. Section 12
says what changed and what of the build carries over.
**Revision 4** (`7fff7a828`) was read by relay 984 (`Plans/RETURN-2026-12-13-ot129-2b3-r4-janus.md`): sharing the
inference stack is accepted and the own-stack alternative fairly rejected, but 3.1 failed as written on four
findings. **Revision 5 answers them** (section 13 maps each), and records the PM's adoption of the reviewer's
picks for the three open choices. Still docs only.
**Revision 5** (`9aca03f8b`) was read by relay 997 (`Plans/RETURN-2026-12-13-ot129-2b3-r5-janus.md`): F2, F3 and the
three choices are closed; F1 and F4 are open because `main` moved under them when OT-101 (PR #115) landed.
**Revision 6** describes the two install syscalls separately and replaces the marker's control (section 14).
Every `main` citation in this note was re-checked at `bc1ae803b`, which includes #115.
**Revision 1** (`723c8358b`) was failed by relay 933 (`Plans/RETURN-2026-12-13-pq-2b-3-note-janus.md`): it passed
fresh admission and the inventory of guard dependencies, and failed the description of today's interrupts, the
stack and its lock, the artifact list, the ordering around the record, the split, and the completeness of tests
and prior art. Section 10 maps each finding to the change.
**Parent plan:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` (section 3, 4.2, 4.5, section 7's row for
2b.3, section 20 for the functions).
**Depends on:** 2b.2 (in review), 2b.1a (parked on the write guard), the write-guard decisions
(`docs/THINK-2026-12-13-write-guard-table-wins.md`, in review). Section 8 lists what waits on those. **Nothing in
this note changes or needs a change to the block write guard beyond what section 8 lists as already waiting.**

Code facts were read on `claude/ot129-pq-2b-1a-r2` and checked against relay 933's citations on `main`.

## 1. What this rung does

Today the installer trusts its bundle because the bundle's BLAKE3 equals a value compiled into the kernel. After
this rung it also requires a release manifest signed by both algorithms under the root the kernel was built
against, checks everything it is about to install against that manifest, and leaves the installed volume with its
first trust record. Nothing is written to the target until all of that has passed, and a target that was cut off
before its record was written does not boot as an installed system.

Not in this rung: updates, the second slot, the boot check of 2b.4, what boots when a slot fails (S13, S14).

## 2. What is there now

| Thing | Fact | Where |
|---|---|---|
| Who runs an install | A process holding `Handle::Installer` makes `SYS_INSTALL_RUN`; preflight and install run synchronously on the caller's own kernel stack, 32 KiB | `arch/x86_64/syscall.rs:10503`, `installer_ui.rs:170`, `:183`, `sched/thread.rs:58` |
| Interrupts | **Both install syscalls enter with interrupts off** (SFMASK clears IF). They then differ. `SYS_INSTALL_LIST` runs `installer_ui::list`, and so every preflight of the list, with interrupts still off. `SYS_INSTALL_RUN` wraps `installer_ui::run` in `with_interrupts_enabled` before its preflight (OT-101, PR #115), because the install waits for the device and takes NeoFS's parking locks; interrupts go off again only when that window returns. Revision 1 said the whole path was "interrupts on"; revisions 2 to 5 said nothing turned them on, which was true until #115 | `syscall.rs:725`, `:928`, `:1514`, `:1516`, `:10485` (list), `:10507-10512` (run); relay 933 item 1; relay 997 F1 |
| The bundle | Limine module `/install/bundle`, in RAM; found by `boot_modules::find` | `installer.rs:59`, `:133` |
| Its format | `NEOINST1`: a 32-byte header and 96-byte part rows (name, kind, offset, stored length, expanded length, BLAKE3). Five parts: two ESP templates, two slot maps, the NeoFS seed. The table is 32 + 5 × 96 = 512 bytes | `install_bundle_logic.rs` |
| Its pin | BLAKE3 of the whole module, compiled into the kernel (`LOGANSOS_INSTALL_BUNDLE_BLAKE3`): **the bundle is built before the kernel** | `installer.rs:61`, `:134`; `tools/xtask/src/install_bundle.rs:6`, `:20`, `:98` |
| What gets installed | The bundle's parts; the deployment (the running kernel file and four userland modules); and the pinned sources (model and vocabulary) | `installer.rs:166`, `:219`, `:240`, `:733` |
| The order | `preflight` W0 (no writes) → W1 backup table, W2 MBR and primary table, the NeoFS partition marked INCOMPLETE → W3 the ESP: loader, `limine.conf`, slot A's files → W4 seed, mount under the claim, `grow` → W5 deployment and pinned files, read back → W6 complete tables | `drivers/block/install_logic.rs:308-380`, `installer.rs:599-892` |
| **When the target becomes bootable** | **After W3**, not W6. The ESP then has a loader and a configuration naming `slot/A/kernel`. INCOMPLETE is read by our classifier and guard on the NeoFS partition; no loader looks at it | `installer.rs:599`, `:629`, `:661`; `tools/xtask/src/esp_template.rs:48`; relay 933, item 5 |
| After a cut | W1/W2: the table may be partial and classify as foreign or unreadable, so it is refused, not offered Finish. W3 to W5: incomplete, Finish redoes W3 to W6. W6: either table, both after W5 | `install_logic.rs:154`, `:206` |
| Kernel thread stacks | One size, 32 KiB | `sched/thread.rs:58` |
| A large stack that exists | The inference stack (MPL-2.0, in-tree; last changed at `c2223ebce`, 2026-12-03): 256 KiB, guard pages, entered by `run_checked`, which sets and restores IF itself. Its own header documents its limits: no stack probes, a timer-frame copy can fault at the guard, and a lifecycle wrapper that the inference syscall adds separately | `mm/inference_stack.rs:16`, `:28`, `:42`, `:263`, `:359` |
| Killing a thread | A kill scan leaves a thread alone when any of these holds: it is Ready or running inside a syscall (OT-93, CP-95); it is an inference-lifecycle participant or in the accelerator's admission section (CP-65, CP-66); or, since OT-101 (CP-114), it is parked where its frames own kernel state (`park_owns_state`) or it holds a parking lock or a device's I/O gate (`park_holds > 0`: the virtio-blk submitter takes its hold before the gate and keeps it across the completion wait). Only a thread parked on a token with none of those is taken raw, its guards dropped without their `Drop` | `sched/scheduler.rs:1391`, `:1397`, `:1652-1672`, `:1680`; `drivers/block/virtio_blk.rs:802-817`; `sync/park_mutex.rs`; relay 933 item 2; relay 997 F4 |
| Verification's stack | 94,792 B (release) and 159,464 B (dev) for the kernel target, measured on the host with no interrupts. The verifier refuses to start with less than 176 KiB remaining. In the kernel, with the crypto crates optimised in dev, the measured use was 61 to 63 KiB (`75d0d16c7`, scenario `verify_stack`) | `Plans/RETURN-2026-12-07-seat-q-pq-2b-0-qualify.md`; `signed-manifest-core/src/verify.rs` |
| The record's store | `NeoFs::trust_read` / `trust_replace`: two kernel-private objects, one commit and sync per write, refused unless the superblock's type version is 2 | 2b.1a: `fs/neofs/inode.rs`, `mount.rs` |
| The seed | `neofs-mkfs --variant arthur-memory`: type version 1 | `tools/xtask/src/install_bundle.rs` |

## 3. The design

### 3.1 Where verification runs: on the inference stack, with interrupts on (revision 4)

**What was measured, and why revision 3's form is withdrawn.** Revision 3 ran each signature check on a stack of
its own with interrupts off, and made "one masked section is at most 10 ms, measured in the kernel under
contention" a hard gate. That stack and its scenario were built (`mm/verify_stack.rs`, scenario `verify_stack`,
at `75d0d16c7`) and measured in QEMU on 4 CPUs. This seat has no hardware virtualisation and neither has CI, so
these are the only in-kernel numbers there are:

| Clock | One check, alone | Worst masked section under contention | Against 10 ms |
|---|---|---|---|
| Instructions (`-icount shift=0`, 1 instruction = 1 ns; the same on any runner) | 10.0 to 11.0 M (8.0 to 8.7 M with every dependency optimised) | 11.6 M; 15.4 M in one run with shootdowns (the count is shared by all CPUs) | At or over |
| Wall time under plain TCG | 11 to 14 ms after the first; 48 to 69 ms for the first (translation warm-up) | up to 28 ms | Over |
| The same code on a host CPU (revision 3's figure) | about 0.6 ms | — | Far under; cannot be shown in the gate |

The runner's own cost was 0.58 M instructions; the stack used was 61,192 B; no shootdown timed out and no tick
was lost in the instruction-counted runs. The verdicts were right in every leg. But a section that sits on its
limit is not gated by that limit: across retries one attempt came in under 10 ms and the harness reported a pass
(that retry behaviour is a harness defect of its own, with another seat). Restating the gate as an instruction
count would leave the real claim unmeasured. So the form changes to one whose safety does not depend on how fast
any machine runs a check.

**The rule: a signature check borrows the kernel's one deep stack, the inference stack, through its existing
entry, with interrupts on; and the two install syscalls take the inference lifecycle marker.** No second stack,
no second lock and no new kill rule are added. Every mechanism below exists on `main`, has its own gate
scenarios, and was cleared by the reviews named at the end of this section.

| Property | Rule | Mechanism on `main` |
|---|---|---|
| What runs on the stack | One dual-signature check per entry: first the anchor's (`TrustedRoot::anchor`), then the manifest's admission (`admit_fresh_under`). Pure computation over kernel memory: no I/O, no park, no logging, no call back into the installer or into anything that could ask for the stack | `inference_stack::try_run(f)`; the closure calls `signed-manifest-core` only |
| Interrupts | **On while on the stack**, whatever the caller had; **the state at the call site is restored when the call returns. That differs by syscall:** inside `SYS_INSTALL_RUN`'s existing window it is on, and stays on; inside `SYS_INSTALL_LIST` it is off again. The tests assert each (section 5). **No verification-long masking; the allocator's short masked sections remain:** the verifier allocates (the signed message, the decoded manifest), and the kernel heap masks and locks for each allocation and free (`mm/heap.rs:125`, `:145`). Those are short, do not sleep, and depend on no waiter and not on this stack | `interruptible` = `with_interrupts_enabled` (`mm/inference_stack.rs`, B1c J1) |
| The lock | One stack, one yielding lock. A caller that finds it held yields the CPU and opens an interrupt window every round; nobody spins masked. It is held for one check (about a millisecond on hardware, tens under emulation), then released; the two checks are two acquisitions | `Held::acquire`, `wait_round` (CP-63) |
| Why nothing under the lock can need it | The lock is not re-entrant: a holder that asked for the stack again would yield forever. The closure is the verifier's own functions and nothing else (they take one lock, the heap's, for the length of an allocation); the installer's hashing, claim, block I/O and every lock of its own are outside. The caller holds no lock when it asks: `signed_install`'s verdict cache is read and written outside the call, and `MODEL_LEASES` is released inside `pinned_sources` before it. The other user of the stack, a generation, never calls into the installer | The call site (`signed_install::check`); a build-time rule, with a scenario that runs a verification and a generation against each other |
| A preempted holder | The timer enters on its own stack and copies its frame to the interrupted one; a switch saves `rsp` per thread. **Vector state** (corrected, relay 984 F2): the SHA-512 inside Ed25519 is the **software** path on this kernel. `sha2`'s run-time check for AVX2 is a constant `false` when `target_os` is `none` and the feature is not compiled in (`cpufeatures` 0.2.17, `src/x86.rs:13`); the kernel target is that (`rustc --print cfg` for `kernel/x86_64-neoplutarch.json`: `target_os="none"`, SSE and SSE2, no AVX2). An AVX2 function can still be present in an unoptimised image; it is not called. Compiled scalar code may still hold live XMM state, and that is preserved in two separate ways: the interrupt entry saves and restores the extended state around its handler on the same CPU (`timer.rs:282`, `:298`; CP-38, CP-41 for MXCSR), and a context switch saves and restores it per thread, on any admitted CPU (`context.rs:122`, `:152`). `inference-stack` requires `xsave-fpu`, and that is kept: generation on the same stack does use YMM. **If the target's policy ever changes** (AVX2 compiled in, or run-time detection made real), the choice becomes a per-CPU capability and needs a rule for the set of CPUs a holder may run on and a discriminator on unlike CPUs (CP-79). No AVX2 flag is added by this rung | Timer IST and frame copy (`arch/x86_64/timer.rs`); `fpu.rs`; `inference-stack = ["xsave-fpu"]` |
| Migration between CPUs | A preempted holder may be resumed by another CPU. That is sound because the stack's mapping is global and the same in every address space (mapped once at boot, before any user address space exists; never mapped or unmapped at run time, so no shootdown concerns it), `rsp` is saved per thread, and `TSS.rsp0` and the per-CPU `kernel_rsp` come from the thread's own stack and are used only on entry from ring 3, which cannot happen inside the call. The closure reads no per-CPU state | `inference_stack::init`; the header's preemption paragraph, audited in B1c (F5) |
| Kill | `SYS_INSTALL_LIST` and `SYS_INSTALL_RUN` run under `inference_syscall`: the thread is marked a participant before the arm runs, so a force-kill never zombifies it, in a ready queue or parked, for the whole syscall. Cancellation is cooperative: a waiter whose process was torn down gives up in the lock's loop and again right after winning it, without running the check; a holder finishes its one check, which is a finite computation, and teardown is checked again after it before the installer goes on. The installer then refuses (a new `Refused::Cancelled`, which is **not** stored in the verdict cache: the cache holds verdicts about the medium, never about a caller), unwinds, drops its claim. **The thread exits after its arm returns, provided its device waits complete**: the exit decision is taken while still marked, after the arm's locals have dropped. That is not a bound on how long a kill takes: an install parked on a device that never completes stays parked (`docs/concurrency-pitfalls.md`, the limit `main` already documents for a marked thread in block I/O) | `syscall::inference_syscall`; `Thread::inference_lifecycle`; `kill_protected`; `cancel_requested` (CP-65). Independently, OT-93 leaves any thread that is Ready or running inside a syscall to exit at its boundary (CP-95) |
| If the holder's process dies | Nothing outside the holder ever frees its kernel stack or releases the lock. The holder releases the stack itself when its check returns (`Held`'s drop), and exits after its arm returns. The marker covers the whole syscall; ownership of the stack does not: it is held only for a check, so an install later parked in device I/O leaves the stack free for generation. There is no path that leaves the lock set: a fault on the stack halts the machine (the target aborts on panic; there is no unwinding) | `Held`; fail-stop faults (B1c F5) |
| Size, and the depth bound (relay 984 F3) | 256 KiB. The verifier's entry check (176 KiB below it) is a floor for starting, not a limit on what follows, so "80 KiB spare" is a nominal figure and not a proof. **What the build must show, per entry (the anchor's check and the manifest's admission are separate acquisitions, so the larger of the two, not their sum):** a bound on the greatest depth live at once along any call chain the entry can reach, on the final code generation of each profile that ships it (dev, product, release, after the profile changes), counting the stack switch and closure frames, alignment and return addresses, indirect callees and any assembly; plus a reserve for what arrives asynchronously: the timer's copied frame, the extended-state save area at its CPUID-reported size, and the deepest handler that can run on the interrupted stack. A call chain whose depth cannot be bounded (recursion, an unresolved indirect call, assembly without an account) **fails the check**; it does not pass silently. Beside it, measured: the high-water mark and the canary after valid and after refused inputs, with interrupts and preemption happening, in each profile. A fill scan shows which bytes were touched, not every byte a frame reserved, which is why it complements the static bound and does not replace it. Figures so far (old masked stack, not this context): 61 to 63 KiB in the kernel in dev with the crypto crates optimised; 94,776 B release and 159,128 B plain dev on the host | `inference_stack_logic::SIZE`; canary and high-water after every call; a host check in xtask over `-Z emit-stack-sizes` and the call graph |
| Catching an overflow | A different question from capacity. The tree has no stack probes, so what must be bounded is **the largest downward gap between two stack accesses** (a frame's size, alignment, any assembly adjustment of `rsp`, any dynamic allocation in a prologue): a gap larger than the unmapped extent could step over it. Ordinary calls push a return address and usually touch the new frame, so depth that accumulates over calls is not such a gap; one large frame is. Measured: the largest single frame in the image is 43,640 B (`ml_dsa`'s `verify_with_context`; `-Z emit-stack-sizes`, dev, 13,551 functions). **Choice (c), adopted: the low unmapped extent of the existing stack becomes 1 MiB** (`GUARD_LOW`; address space only, no memory, no second stack), with the region-placement and guard-classification host tests extended, including the placement near the top of the address space. The build check then requires the largest gap to be under 1 MiB. **What an overflow looks like, in the oracle:** a fault on the guard that reaches the double-fault handler is named and stops; but an overflow first met by the timer's frame copy faults while still on the timer's own stack and is a plain fatal page fault, not the named double fault (`mm/inference_stack.rs:42`, `timer.rs:239`). Both stop the machine; the test oracle accepts either and says which it saw | `#DF` naming (`arch/x86_64/idt.rs`); `inference_stack_logic` and its tests |
| NMI, machine check, double fault | As on `main` for every inference owner: NMI and double fault on their own stacks; machine check on the interrupted stack, fatal. Revision 3's special rule for machine check existed because interrupts were masked on a nearly full stack; with no masking it is dropped, `main`'s exception table is not changed, and the machine-check handler's depth is part of the asynchronous reserve above | `arch/x86_64/gdt.rs`, `idt.rs` |
| Time | **There is no verification-long masked section to budget** (the allocator's short masked sections remain, as the interrupts row says). What must hold instead is what already holds for a generation: the holder's CPU keeps ticking, acknowledges shootdowns, and can be preempted. Those are gated by `inference_stack_shootdown` and its control; the verification scenario repeats them for a verification (section 5) | — |

**What this costs, stated.**

- **One stack shared with generation.** A verification waits behind a generation in progress (seconds), and a
  generation waits behind a check (milliseconds). For that reason only the two signature checks go on the stack.
  Listing disks while Arthur is answering waits for the answer; an install is not a moment for conversation, and
  the wait is a yield, not a freeze. Neither wait has a bound in milliseconds, and the lock is not first come,
  first served: for one install and one generation, finite holders and ordinary scheduling are enough; nothing
  here promises progress under an endless stream of callers. A generation that waits sees only a wait (or its
  own cancellation), never an install's error.
- **The inventory's SHA-512 runs on the caller's own 32 KiB stack, inside an explicit interrupts-on window**
  (relay 984 F1; choice (b), adopted). Revision 4 said this hashing ran with interrupts on "as the installer's
  other work does". That is true of one syscall and false of the other (section 2's interrupts row):
  `SYS_INSTALL_RUN` already runs its preflight inside an interrupts-on window, so there the hashing has
  interrupts on with or without anything this rung adds; `SYS_INSTALL_LIST` does not, the lifecycle marker is
  about lifetime and not interrupts, and the stack's runner hands back the call site's state, which in the list
  is off. Left so, a list of the disks would hash a whole model with interrupts off: no tick on the BSP, and
  another CPU's shootdown waiting past its deadline (CP-64, CP-74). **So the hashing is wrapped in
  `with_interrupts_enabled` where it is called**, which covers both syscalls: in the list it is what turns
  interrupts on; in the run it is a no-op inside the existing window, and that window is kept as it is (the
  install's filesystem locks need it). **The control that removes the hashing window must fail through
  `SYS_INSTALL_LIST`; through `SYS_INSTALL_RUN` it would still pass, and is not used as a control.** Both
  syscalls keep positive coverage. Inside
  the window: only the pure inventory check over memory already resident (the boot modules). Held across it:
  no installer lock, no verdict-cache lock, no model-lease lock, no install claim, and no user-access window
  (the syscall has copied nothing from or to user memory at that point, and does not until it returns). It is
  gated through the real `SYS_INSTALL_LIST` and `SYS_INSTALL_RUN` arms, entered as a syscall enters them, not
  only through kernel calls from a test thread that already has interrupts on.
- **`sha2` at `opt-level = 3` in dev** (choice (b)). Unoptimised, SHA-512's block function has a 13,880 B frame,
  an uncomfortable part of 32 KiB, and the hash is slow: measured under emulation on the 143.6 MB test medium,
  about 2.5 MB/s unoptimised against about 100 MB/s optimised, 238 s against 14.2 s for the whole scenario (one
  run each; no hardware figure). The optimisation does not by itself prove the depth: the caller's chain on
  the 32 KiB stack gets the same bound and measurement as the stack's entries. `sha2` is linked by other
  consumers (every userland program that turns on `libneo`'s TLS, the kernel's Wi-Fi and RNG features, host
  tools), so their dev code generation changes too: this is not local to the feature, and "feature off changes
  no feature" (3.6) is a statement about features, not about generated bytes. The build lists the consumers
  with the code-size and depth comparison. If the caller-depth bound fails, the fallback is to hash on the
  inference stack, over resident memory only, with the longer wait for generation stated and its own
  cancellation and tick tests.
- **The dev-profile change for the curve and Ed25519 crates is withdrawn.** It existed to shorten a masked
  section. No check is masked for its length now, so speed is not a safety property, and those crates are linked by every
  userland program's TLS.
- **The feature needs the inference stack.** `signed-install` = `installer` + `inference-stack` (which brings
  `xsave-fpu`) + the verifier. Product images already have it; a test kernel for the installer gains it.
- **Killing the installer's process takes effect after its syscall's arm returns** (choice (a), adopted: the
  marker over the whole of both install syscalls). In the second half an install in progress runs to its end or
  to its next failure before the process is gone, which is also the safest thing for the disk; and if a device
  never completes a wait, the thread stays parked, as on `main`. Across its parks in device I/O the installer's
  claim and vectors are also protected by OT-101's holds (section 2); the marker overlaps those, and is the only
  protection for a park that holds neither a parking lock nor an I/O gate.

**The alternative considered: a stack of its own with the same mechanisms.** That is revision 3's stack with a
yielding lock, interrupts on and the marker: about three hundred lines that repeat `inference_stack.rs`, with
its own shootdown, kill and overflow scenarios to keep in step. It buys independence from generation and a
larger unmapped extent. It is the fallback if sharing proves unacceptable, not the proposal: two near-copies of
SMP-core code are two things to keep right.

**Against the pitfall bank** (`docs/concurrency-pitfalls.md`), the classes that come back with interrupts on:

| Entry | What it warns of | Here | Discriminator |
|---|---|---|---|
| CP-63 | One deep stack entered by two threads; a lock held across a long call so that waiters spin masked | The existing yielding lock. A new kind of caller, so: two CPUs verifying at once, and a verification against a generation in both orders of arrival, each with right results | The verification scenario's contention legs, with a heartbeat from the residency daemon across them; `inference_stack_overflow`, `real_lm_generate_boot` unchanged |
| CP-64 | A section masked longer than the shootdown deadline on a CPU that is still expected to answer | For the signature checks: gone, the holder has interrupts on (the allocator's short masked sections remain). For the inventory hashing: in `SYS_INSTALL_RUN`, covered by that syscall's existing window; in `SYS_INSTALL_LIST`, covered only by the hashing window this rung adds | Shootdowns from another CPU during a list and during a run made through the real syscalls, across both the checks and the hashing: none times out. **The control with the hashing window removed must fail through the list** (it would not through the run). `inference_stack_shootdown` and its control unchanged |
| CP-65 | A thread suspended inside the kernel (yielding for the stack, or a preempted holder) is killed and its stack freed raw | The install syscalls are marked participants; waiter and holder cancel cooperatively, including right after winning the lock | Positive legs: a kill while the thread waits for the stack, while it holds it, and in the race right after it wins it; it exits after its arm returns, no claim held, the stack serves the next caller. **These legs are not the marker's control:** a thread Ready inside a syscall is already left alone by OT-93, so they pass with the marker removed. The marker's control is the next row. Witnesses that both `SYS_INSTALL_LIST` and `SYS_INSTALL_RUN` entered marked |
| CP-95 | A kill of a thread that is Ready inside a syscall | Unchanged from `main`: such a thread exits at its syscall return | `kill_ready_in_kernel` and its control, unchanged. It is not switched off to make another control fail |
| CP-30, CP-114 | A park site that owns something, freed raw by a kill | Nothing parks on the stack or under its lock. The installer does park, in device I/O, owning its claim and its vectors. **Since OT-101 that park is already protected twice over without the marker:** the virtio-blk submitter holds its I/O gate across the completion wait (`park_holds > 0`), and NeoFS's parking locks carry holds too. The marker over the whole syscall is a third, overlapping protection there; where it is the **only** one is a park inside the install syscalls that holds no parking lock and no I/O gate while the installer's claim and locals are live. No such park exists on `main` today; the marker is what keeps one from being unsafe if a later change adds it | **Positive, overlapping protections:** a real install syscall parked on a device completion the test controls, owning its claim and locals; kill it; complete the I/O; the claim is released, the locals dropped, the thread exits after its arm. This passes with or without the marker and is not its control. **The marker's own discriminator:** a test-only hook, `installer::test_park_with_claim`, in preflight directly after `install_claim::claim` returns (the claim and the medium's vectors are live locals, no lock is held yet). It parks the thread on a plain test token and, before parking, asserts that every other kill-protection predicate is false for the current thread: `park_holds == 0`, `park_owns_state` false, `admission_section` false (read through a test accessor beside `kill_protected`). The test kills the process, checks the thread is still parked, wakes the token, and requires: claim count zero, the stack free, exit after the arm. **With the marker removed from the install syscalls the same run must fail on the claim's lifetime** (the scan takes the thread raw; the claim is never released). Nothing in production is switched off for it: not the I/O gate's hold, not CP-95, not `PARK_HOLDER_KILL_CONTROL` |
| CP-66 | A thread killed inside the accelerator's admission queue | Not reached: the closure does not use the accelerator | — |
| CP-74 | A long computation on a 32 KiB kernel stack, or with interrupts off | The signature checks are off that stack. The hashing is on it. In `SYS_INSTALL_RUN` interrupts are on there through that syscall's own window; in `SYS_INSTALL_LIST` they are on only because of the hashing window this rung adds. Its depth is bounded and measured like the stack's entries | The caller-chain depth bound and high-water on the 32 KiB stack; ticks counted across a list made through the real syscall; the window-removed control |
| CP-2, CP-37 | A masked spin waiting for something this CPU must service | The stack's lock yields with a window per round. The closure takes the heap's lock for each allocation, masked and short; the heap waits on nothing | The contention legs |
| CP-73 | Masked sections back to back with no instruction between | `wait_round` opens its window with an instruction between | Unchanged |
| CP-91, CP-111 | Work under a global masked lock that frees mappings or drops a last reference | No new global masked lock. The verifier frees its own byte buffers inside the closure, through the heap's short masked section; they are plain memory, not a process or an address space, and trigger no shootdown | Review item |
| CP-38 | An interrupt arrives while compiled code holds live XMM state, and the handler uses XMM without saving it | The verifier's scalar code can hold XMM state at any instruction; the interrupt entry saves and restores the extended state around its handler | `irq_xmm_preserve`, unchanged |
| CP-41 | MXCSR carried across the interrupt boundary | Enforced at the timer's entry (`timer.rs:291`) | Its existing tests, unchanged |
| CP-79 | A CPU feature decided once and used on every CPU | Does not arise today: on this target `sha2`'s AVX2 check is a compile-time `false` and SHA-512 is scalar on every CPU (the preemption row). It would arise if the target's policy changed | The discriminator for "today": `rustc --print cfg` for the kernel target shows `target_os="none"` and no `avx2`. If that ever changes, a rule for the set of CPUs and a test on unlike CPUs are owed first |

**Which reviews cleared the mechanisms this reuses.**

| Mechanism | Finding | Cleared by |
|---|---|---|
| Interrupts on for the stack's owner; `xsave-fpu`; the shootdown scenario | B1c J1 | `Plans/RETURN-2026-10-20-b1c-codex-aag-recheck2-jarvis.md` (J1 closed); the original failure is in `Plans/RETURN-2026-10-20-b1c-product-generation-codex-aag-jarvis.md` |
| The lifecycle marker for holder and waiter; exit at the boundary; cooperative cancellation, including right after winning the lock | B1c J3, J4, C1, F5 | `Plans/RETURN-2026-10-20-b1c-codex-aag-recheck3-jarvis.md` (J3, C1 and F5 closed in the ruled scope) |
| The stack switch, alignment, region placement, guard classification | B1c F5 | The same three RETURNs |
| A thread Ready or running inside a syscall is not zombified | OT-93 | `Plans/RETURN-2026-10-29-ot93-recheck-janus.md` |
| A kill completes by thread count; states no scan covers | OT-98 | `Plans/RETURN-2026-10-29-ot98-recheck-janus.md`, `Plans/RETURN-2026-10-30-ot98-followups-janus.md` |

Relay 984 confirmed these mechanisms on `main` for reuse. I read those RETURNs' verdict lines and the code they cite on `main` today; I did not re-run their scenarios.
B1c's scope ruling matters here: its J3 was closed for "every killable product caller that can reach the
dedicated inference stack is under `inference_syscall`". This rung adds two such callers, which is why they take
the marker.

**The record is not written under this lock** (unchanged from revision 3). In this rung the only writer of the
record is the installer, under its install claim, on a volume nothing else has mounted.

**Against the parent plan's worker (decision 1):**

| The plan asked | Here |
|---|---|
| Enforcement in the kernel, on a stack made for it | In the kernel, on the kernel's deep stack |
| The global thread stack size is not raised | It is not |
| One verification at a time, bounded memory | One at a time by the stack's lock. The inputs are the compiled anchor and the manifest module, both kernel memory of bounded size |
| No verdict for a state that was not persisted | Unchanged: the verdict is "the manifest is authentic"; the persisted thing is the record, written later under the claim |
| A worker's independent lifetime | Not needed: the caller is kept alive to its syscall's boundary by the marker |

### 3.2 How the signed manifest reaches the installer, without a cycle

Revision 1 put the manifest inside the bundle as a sixth part and had it name the bundle's table. Relay 933
found two cycles in that: the table's sixth row would hold the manifest's hash while the manifest holds the
table's; and the kernel holds the bundle's hash while the manifest inside the bundle holds the kernel's.

**The manifest is a second boot module, outside the bundle.**

- `/install/bundle` stays exactly what it is: `NEOINST1`, five parts, a 512-byte table. Its pin stays.
- `/install/manifest` is the signed release manifest (`NEOSIG1`, role release). The pin does not cover it; its
  two signatures do.
- **Build order, each step using only what came before:** the bundle → its BLAKE3 pin → the kernel (which
  carries the pin and the anchor) → the manifest (which names the kernel) → the image. No step feeds back.

**What the manifest names: everything the installer installs, and nothing else is installed.**

| What | Kind | Name | Bytes hashed |
|---|---|---|---|
| The `NEOINST1` table | `BootImage` | `install.table` | The module's first 512 bytes: header and five rows, as stored |
| Each bundle part | `BootImage`; the seed is `SystemVolume` | `esp.512`, `esp.4096`, `slots.512`, `slots.4096`, `seed` | The part's stored bytes |
| The kernel file | `Kernel` | its file name | The file |
| The four userland modules | `AppBundle` | their file names | Each file |
| The pinned model and vocabulary | `Model` | their file names | Each file |

No new artifact kind, so rung 2a's cleared format is untouched. The names are this note's proposal, and they are
a new mapping in the manifest: the bundle's own part names (hyphenated, `install_bundle_logic.rs:71`) do not
change; the dispatch
fixes them with a hand-laid byte example (the 512 table bytes, the manifest's entries, each SHA-512).

**Completeness is checked in both directions, by the installer, not assumed:** every bundle part, the table, every
deployment file and every pinned source must be found in the manifest with the right length and SHA-512; and
every artifact in the manifest must be one of those. `check_artifact` checks only the artifact it is asked about,
so the loop over both lists is the installer's, with its own tests.

The compiled anchor is the root metadata object the kernel was built against. Gate images use the test root in
the repo's fixtures; a product image built against the test root is refused by the build (plan 4.6).

### 3.3 The decision: `admit_fresh`

A pure function in `signed-manifest-core` beside `admit` (relay 933 passed this part):

1. the anchor verifies under its own root pair;
2. the manifest verifies under that root: both signatures, the release key the root names, the manifest's epoch
   equal to the root's, product and platform, expiry when the time is confirmed;
3. the manifest's kernel root version **equals** the anchor's version;
4. `min_installed_sequence` is 0;
5. it returns the verified release and the first record (2b.1's `Record::first`: generation 1, slot A good, the
   anchor as base, the manifest's sequence and hash, the root's epoch).

**It cannot tell whether a disk is fresh, and must never be used to decide that.** The installer's own
classification does: only a blank disk (fresh) or an incomplete one (Finish) is accepted, and an installed disk
is refused in both modes, whether or not its record can be read (`install_logic.rs:177`). There is no "no record,
so fresh" rule and no syscall that resets a record. An owner who erases a disk and installs older signed media
has replaced its history; the parent plan accepts that as the limit of a disk in the owner's hands (4.6).

### 3.4 The installer's order, and when the target may boot

| Step | Today | With this rung |
|---|---|---|
| W0 `preflight`, no writes | Load the bundle, check the pin and the table, gather the deployment and pinned sources, claim, check the target | After the pin: find the manifest module; `admit_fresh` (its signature checks on the borrowed stack); then the two-way inventory of 3.2 with SHA-512 over every item. Any failure refuses the install with its reason. Nothing has been written |
| W1, W2 | Tables, partition INCOMPLETE | Unchanged |
| W3 | ESP: loader, configuration, slot A | Unchanged in what is written. See "the boot barrier" below |
| W4 | Seed, mount under the claim, `grow` | The seed is a type-2 volume (3.5) |
| W5 | Deployment and pinned files, read back | Then the signed manifest object is written into the slot (`deploy/A/`), for the boot check of 2b.4. **Then the record:** `trust_replace` to copy A, sync; to copy B, sync; both read back and compared. **If any of that fails, the install fails here and W6 does not run** |
| W6 | Complete tables | Unchanged, last |

**The boot barrier.** Between W3 and the record becoming durable, the target has a loader and a kernel and no
record. The parent plan (4.5) requires either that the target is made bootable only after the record is synced,
or that an incomplete installation refuses to boot. The ESP is written as a whole template, so making it
bootable last would mean taking the template apart; the second form is a small, checkable rule:

- **A kernel with this feature, booting from a disk whose LogansOS NeoFS partition has INCOMPLETE set, stops
  before starting any userland**, with a plain message on screen and serial: the installation was interrupted;
  boot the installer and choose Finish. It mounts nothing and writes nothing.
- The check reads the GPT entry's attribute through the existing GPT reader, **on the disk the kernel booted
  from** (`boot_medium.rs:23`), not the first incomplete disk it happens to find, and it runs before the boot
  mounts (`main.rs:970`) and before userland (`:1130`). Today's kernel only skips an incomplete partition and
  carries on (`fs/mod.rs:1269`, `:1499`, `:1645`); that is not this barrier. It is not a guard change: the guard
  already refuses writes to an INCOMPLETE partition; this stops the boot as well.
- W6 clears INCOMPLETE only after the record is durable, so: **INCOMPLETE clear ⇒ the record was written and
  synced; INCOMPLETE set ⇒ the installed kernel does not run a system.**
- What it does not cover: a kernel without this feature placed on that ESP, or another OS's loader. Those are
  not ours to stop.

**Every cut, by where it falls.** Revision 2's table was wrong for W1 and W2 and incomplete for W5 and W6. This
one is relay 950's, checked against the code it cites; it is for a fresh install from a blank disk on readable
media. GPT copy preference is `gpt_logic.rs:275`, `:282`; W1 writes the backup (`install_logic.rs:322`, `:432`);
W6 writes arrays before headers, backup first (`:348`, `:423`).

| Cut | What the installer offers afterwards | If the target is booted |
|---|---|---|
| W1, before a valid backup header is durable | Blank → Fresh, if the blank checks still pass; refused as foreign if a torn table fails them | No loader of ours |
| W1 after the backup is durable; all of W2 with that backup intact | Incomplete → Finish, even with the primary absent or partial | No loader of ours yet |
| W3, including its successful end | Incomplete → Finish | May not load; if our kernel loads, the barrier stops it |
| W4; W5's deployment and manifest; before or during the first record copy becoming durable | Incomplete → Finish | Stopped. Zero or one durable valid record copy |
| First record copy durable, up to and during the second | Incomplete → Finish | Stopped. At least one valid copy |
| Both copies durable and read back, the rest of W5, up to W6 | Incomplete → Finish | Stopped, though the record is complete |
| W6 while the primary still validates as incomplete | Incomplete → Finish (a complete backup does not override a valid primary) | Stopped. The record is durable |
| W6 once the primary no longer validates and the complete backup is selected, or the complete primary validates; after W6 | Installed: neither Fresh nor Finish | Boots, with its record |

Finish rewrites the record (the same generation-1 record, byte for byte). Under the barrier and this ordering no
cut leaves a system that runs without its record and without INCOMPLETE. That is a design conclusion; the
power-cut scenario is what tests it.

"Mark good" in this rung is the end of a successful install. One slot, no fallback: if the installed system does
not boot, the installer is run again.

### 3.5 The seed becomes a type-2 volume

`trust_replace` refuses a type-1 volume. With this feature the seed is built with type version 2 and the
installing kernel has `trust-store`. Section 8: the write guard does not arm a type-2 volume today, so an
installed type-2 system could not write its own volume until that is settled. The installer itself writes under
its claim and is not affected.

### 3.6 Features and the kill-switch

- One kernel feature (`signed-install` here) = `installer` + `inference-stack` + `trust-store` + the verify half
  of `signed-manifest-core`. (The first half has no `trust-store`.) The build re-checks the final feature set
  and what a feature-off kernel depends on once `inference-stack` and `xsave-fpu` are in it. The dev-profile
  line for `sha2` changes generated code in other consumers whatever this feature is; the kill-switch below is
  measured with that line present on both sides.
- **Build kill-switch (I-2):** with it off, no other crate's resolved features change, and `install_fresh`'s
  serial transcript and installed disk are byte for byte `main`'s.
- **Run time:** no switch loosens. With the feature on, a bundle without a valid manifest is refused.

## 4. Splitting the rung (decision 2)

Steps that need nothing from the guard: `admit_fresh` and the mapping's byte example; the borrowed stack and its
measurements; xtask building and checking the manifest module; the installer's W0 checks.

Relay 933's point: an installer with only those steps, given a **valid** bundle, would pass W0 and then install
through W6 with no record. So the first half is defined to be unable to install:

- **First half, "verify only":** the W0 checks run, and `SYS_INSTALL_LIST` reports the verdict. `SYS_INSTALL_RUN`
  with this feature and without the record half **refuses every bundle before W1, a valid one included**, with the
  reason "this build verifies and cannot yet install". It returns no prepared state, keeps no claim, writes
  nothing. Tested through both syscalls with a valid bundle: no write submitted, no record, no completion.
- **Second half:** the type-2 seed, the manifest object and the record in W5, the boot barrier, `install_signed`.
  Needs 2b.1a landed and the guard decisions (section 8).

With that definition the split is useful. Without it, it must not be done.

## 5. Tests the build owes

**Host** (`signed-manifest-tests`): `admit_fresh` positives and one refusal per gate (each signature, wrong key,
wrong role, wrong epoch, wrong product, wrong platform, expired with a confirmed time, kernel root not the
anchor's, `min_installed_sequence` not 0); the first record through 2b.1's rules; the mapping's byte example;
the two-way inventory as a pure function, with an item missing from each side; mutation controls.

**xtask** (host): the manifest module is built after the kernel; `check_staged` refuses an image whose manifest
does not verify under the image's anchor, or does not match the inventory in either direction.

**The stack, in the kernel** (revision 5). The first half's scenarios and fixtures carry over as tests to adapt;
none of their results so far is evidence for this context (they called the list, the run and the check from
kernel code, on the old stack):

- **through the real syscall arms:** `SYS_INSTALL_LIST` and `SYS_INSTALL_RUN` entered as userland enters them
  (interrupts off on entry): the verdicts; interrupts on inside each check and inside the hashing; **after each
  check, the state of its call site: off in the list, on in the run** (inside that syscall's own window), and
  off again when the run's window returns; and a witness that each arm entered marked;
- each damaged signature and a damaged body byte refused; an entry bound that leaves 176 KiB minus one page
  refused;
- **the depth bound** as a host check on each profile's final code generation: live call-chain depth per entry
  plus the asynchronous reserve, failing on anything it cannot bound; the same for the hashing chain on the
  32 KiB stack; and the largest untouched gap against the 1 MiB extent;
- **measured:** high-water and canary of the borrowed stack after valid and after refused inputs, with
  preemption happening; high-water of the caller's stack across the hashing;
- the extended guard: the placement and classification host tests; an overflow run whose oracle accepts the
  named double fault or the plain page fault met by the timer's frame copy, and reports which;
- two CPUs verifying at once, and a verification against a generation in both orders: right verdicts, the
  waiter's CPU ticking, a heartbeat from the residency daemon throughout;
- shootdowns from another CPU across a whole list and a whole run (checks and hashing): none times out; **the
  control with the hashing window removed fails through the list**. It is not run as a control through the run,
  where the syscall's own window would let it pass;
- **kill, positive legs:** killed while waiting for the stack, while holding it, and in the race right after
  winning it: exit after the arm, no claim held, the stack free;
- **kill, overlapping protections (positive):** the install syscall parked on a controlled device completion,
  owning its claim and locals; kill; complete the I/O; released and exited. Passes with or without the marker;
- **kill, the marker's own discriminator:** the hook `installer::test_park_with_claim` (a plain token park with
  the claim and locals live, every other kill-protection predicate asserted false before parking); kill; still
  parked; wake; claim count zero and exit after the arm. With the marker removed it must fail on the claim's
  lifetime. No production protection is disabled for it;
- `irq_xmm_preserve`, `kill_ready_in_kernel` and the existing extended-state switch tests still pass with the
  feature on.

**QEMU** (VM only), driven like `install_fresh`. For each mutation the outer BLAKE3 pin is recomputed where
needed, so the manifest check is what refuses and not the pin:

| Scenario | Input | Expected |
|---|---|---|
| `install_signed` | Signed, complete | Installs; both record copies decode to the expected first record; the manifest object is in the slot; the volume is type 2; INCOMPLETE clear |
| `install_unsigned` | No manifest module | Refused in W0; no write submitted |
| `install_one_signature` | Each signature damaged in turn | Refused; no write |
| `install_wrong_root` | Signed under another root | Refused; no write |
| `install_wrong_platform` | Platform changed, correctly signed | Refused; no write |
| `install_damaged_part` | One byte changed, in turn, in: the table, each bundle part, a deployment file, the model, the vocabulary | Refused; no write |
| `install_inventory` | A manifest that omits an installed item; a manifest that names an item not present | Both refused; no write |
| `install_signed_power_cut` | A cut at every write and flush boundary of W1 to W6, including inside and between the record's two writes and their syncs; after each, classify, and boot the target | The table in 3.4, row for row |
| `install_record_write_fails` | The record's write or read-back made to fail | The install fails; W6 does not run; INCOMPLETE stays; Finish completes it |
| `install_over_installed` | An installed target with its record intact, and with both record copies unreadable; both start modes | Refused, as today |
| `install_verify_only` (first half) | A valid bundle | LIST reports verified; RUN refuses before W1; nothing written, no claim kept |
| Existing `install_*`, feature off | — | Unchanged, byte for byte |

Each refusal scenario has a control build that skips the new check and must then fail. Both sector sizes for
`install_signed` and the power-cut scenario. Repeated Finish.

## 6. Standing rules

- **Gate tier:** kernel-touching; it adds two callers to the inference stack and its lifecycle marker, which is
  SMP-core: `full-alone`, an AAG with a lens from another model family, the pitfall bank.
- **Pitfall bank** (`docs/concurrency-pitfalls.md`): 3.1's table, each row with its discriminator. For the
  record write under the claim, the installer's existing I/O paths, unchanged.
- **I-14:** no driver, DMA path or ISR lock is added.
- **Byte oracle:** the mapping of 3.2.
- **Nothing weakened:** the BLAKE3 pin and every existing install refusal stay.
- **Prior art.** No code is taken from anywhere outside this tree.

  | Source | Revision, date | Licence | What is used | Limits |
  |---|---|---|---|---|
  | The inference stack, in this tree (`kernel/src/mm/inference_stack.rs`) | `c2223ebce`, 2026-12-03 | MPL-2.0 | Revision 4: the stack itself, its lock and its lifecycle marker, used as they are | Its header says it has no stack probes, that a timer-frame copy can fault at the guard, and that its lifecycle marker is added by the inference syscall, not by the runner. So the install syscalls add the marker, and the missing probes are met by 3.1's two checks: the bound on live call-chain depth, and the bound on the largest untouched gap against the 1 MiB extent |
  | TUF (root chain, roles) and the dependency table of rung 2a | `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md` section 2; relay 909 read TUF 1.0.37 (2026-10-08) section 5.3 at source | — | Nothing new in this rung | Inherited |
  | Android Verified Boot: stored rollback state advances only from a slot that booted | Relay 909 read the AVB README at `db0f2e554a6a` at source. **I could not fetch it:** its host is not reachable from this seat, so I have no licence or date of my own to give | Not verified by me | The principle that state moves at "good", which in this rung is the end of a successful install | A precedent for a policy, not a rule of AVB as a whole; it says nothing about a fresh install |

## 7. Order of work, in dependencies

1. `admit_fresh`, the inventory function and the byte example. Host only. Needs 2b.2 cleared.
2. The borrowed stack with its measurements and a scenario that verifies the fixture manifest on it.
3. The manifest module in xtask and its checks. Build only.
4. The installer's W0 checks, the verify-only refusal of section 4, and the refusal scenarios.
5. The type-2 seed, the manifest object and record in W5, the boot barrier, the power-cut scenarios.
   **Needs 2b.1a landed, which needs the guard decisions.**

## 8. What is blocked on the write-guard decisions

Relay 933 passed this as an inventory and confirmed from the code that a sealed type-2 partition cannot arm
today's guard. It is a list of dependencies, not of things validated.

| # | Item | Why it waits | Where it stands |
|---|---|---|---|
| 1 | The guard recognises a type-2 superblock (with `trust-store`) | Relay 892 failed the change; no guard change lands without J.c.'s word | Reverted on `claude/ot129-pq-2b-1a-r2` (`c80677919`, `55b13094d`). Designed in the guard note's 4.7 |
| 2 | The same for a typed partition | An installed volume is a NeoFS-typed GPT partition and uses the same validator: **an installed type-2 system cannot write its own volume today** | Not built |
| 3 | The `trust-store` feature declarations in `tools/xtask` and `tools/block-guard-logic-tests` | Needed only once the guard's file names the feature | Reverted with item 1 |
| 4 | The guard's host tests for type 2, both feature states | Part of item 1 | Reverted; owed in the guard build |
| 5 | The feature-off kernel measured against `main` after the guard change | The first form of the change altered the feature-off function | To be repeated |
| 6 | `trust_store_private` | Its first write is refused on a type-2 volume | Fails at `9b3d598f7` |
| 7 | Rung 2b.1a landing | Items 1 and 6 | Parked |
| 8 | **The kernel-private objects in both witnesses** | The guard note arms a volume only when a walk accounts for its blocks. Mount already follows every directory child, private names included; the host verifier decodes kind 4. Neither has been shown to account for the record objects' inode, data and pointer blocks, nor to refuse an alias or a corrupt one. **Hiding `.neotrust.*` from userland must never hide its blocks from a verifier.** The guard model's own walk refuses kind 4 outright | Owed in the guard build and in 2b.1a |
| 9 | When the record may be written after boot | Under the guard note a volume is writable only after its read-only mount's witness. A write after boot cannot borrow the installer's claim | A sequencing rule for 2b.4 |
| 10 | The installed volume and the copies rule | `grow` rewrites all copies in one commit under the claim; a cut inside it is finished under the claim | To be shown on the guard build |
| 11 | `usb_persist_*`, `vm_one_disk_*` with a type-2 volume | They arm through the partition rule | Only if they move to type 2; not in this rung |
| 12 | The installer writing the first record | Items 1, 2, 7 | Step 5 of section 7 |

Not blocked by the guard: 2b.2; steps 1 to 4 of section 7 as the verify-only half; `trust_store_power_cut`.

## 9. Decisions wanted

1. **Each signature check borrows the inference stack, with interrupts on, and the install syscalls take the
   inference lifecycle marker** (3.1, revision 4), in place of the plan's worker and of revision 3's masked
   stack, whose 10 ms condition was measured and not met. Recommended, and accepted by relay 984 as a design.
   Its three open choices are settled by the PM on the reviewer's picks: the marker over the whole install
   syscalls; `sha2` optimised in dev with the hashing on the caller's stack inside an interrupts-on window; and
   a 1 MiB unmapped low extent on the existing stack.
2. **The split** (section 4), with the verify-only half unable to install. Recommended.
3. **The manifest as a second boot module, and the names and kinds of 3.2.** Recommended: it removes both
   cycles and leaves `NEOINST1` and rung 2a's format untouched.
4. **The boot barrier** (3.4): an installed kernel stops at an INCOMPLETE partition. Recommended over making the
   ESP bootable last.
5. **Check everything once in W0** instead of "as it copies". Recommended: the inputs are immutable kernel
   memory, and before the first write is stricter than during it.

## 10. What changed from revision 1 (relay 933)

| Finding | Change |
|---|---|
| 1. "With interrupts enabled" was false | Section 2 states the fact; 3.1 has the runner set and restore the interrupt state itself |
| 2. The entry check cannot cover an interrupt at the deepest frame; no numeric reserve | Interrupts are off on the borrowed stack, so there is no such frame; the size, the spare and the overflow outcome are stated; exception stacks are a named obligation; section 6's "becomes `StackTooSmall`" is withdrawn |
| 2. A holder parked in the record's I/O can be killed with the lock held | Nothing parks under the lock: it covers the signature checks only. The record is written outside it, under the install claim |
| 2. The lock's scope was stated two ways; re-entry; I/O dependencies | One scope (3.1); the runner is not re-entrant and nothing on the stack calls out; no I/O under the lock |
| 2. Decision 1 loses the worker's lifetime without a rule | 3.1's table, and the condition on decision 1 |
| 3. The manifest/table cycle and the kernel/pin cycle | The manifest is a second module outside the bundle; the build order is stated (3.2) |
| 3. Models and vocabularies were in the table and not in the W0 check | The inventory covers every pinned source, the table and the deployment, in both directions |
| 4. (Passed) but the fresh boundary must be carried | 3.3 says what decides "fresh" and what never does |
| 5. The target is bootable after W3, not W6 | The boot barrier (3.4), and INCOMPLETE's meaning in both directions |
| 5. "Every failure is incomplete and Finish works" was too broad | The table of cuts (3.4) |
| 5. A failed record write must prevent W6 | Stated in W5; a scenario of its own |
| 7. The split could install without a record | Section 4: the first half refuses a valid bundle before W1 |
| 8. Missing tests | Section 5 |
| 8. Prior art without licences and dates | Section 6's table; AVB stated as not fetched by me |

## 11. What changed from revision 2 (relay 950)

Closed by relay 950: today's interrupt discipline; the manifest as a second module, the build order and the
two-way inventory; the verify-only half; the prior-art disclosure; the guard dependency table.

| Finding | Change |
|---|---|
| 2A. The masked interval was not bounded by one verification: a waiter masks while it waits, then does its own | By construction: one check per masked section, an interrupt window before taking the lock, after releasing it, and after every failed try. A stated budget (10 ms per masked section, against the 50 ms shootdown deadline), measured under contention; a scenario with shootdowns from another CPU |
| 2A. "Two signatures" must mean the whole anchor-plus-release operation | The measurement in 3.1 is of exactly that: both dual checks with their message hashing |
| 2. Machine check has no stack of its own on `main` | 3.1 states it, and the two ways to settle it; section 5 no longer assumes all three are independent |
| 2B. One guard page does not establish the overflow outcome | 3.1: a 1 MiB unmapped extent, the largest frame shown against it, a page fault or a double fault; nothing claimed without that. The prior-art row no longer says interrupts-off avoids the missing probes |
| 5. The cut table was wrong for W1 and W2 and incomplete | Replaced with relay 950's table; the scenario's oracle is that table, with cuts inside and between the record's writes |
| 5. The barrier must use the boot disk and run before mounts | 3.4 |
| 3. The dotted names are a new mapping | 3.2 |
| 8. "One page too short" was not a failing bound | Section 5: 176 KiB minus one page remaining |

## 12. What changed from revision 3, and what of the build carries over

Relay 959 passed revision 3 on a condition; the condition was measured and not met (3.1's first table). The PM
chose the interrupts-on form.

| Revision 3 | Revision 4 |
|---|---|
| A 192 KiB stack of its own, 1 MiB unmapped below it | The inference stack: 256 KiB, its low unmapped extent raised to 1 MiB (revision 5), a live-depth bound and an untouched-gap bound as build checks |
| Interrupts off for one check; a spin lock with windows; a 10 ms budget | Interrupts on; the stack's yielding lock; nothing to budget |
| A masked holder cannot be preempted, migrated or killed | It can be all three, and each is handled by a mechanism already reviewed (3.1) |
| Machine check moved to the double-fault stack | `main`'s exception table is not changed |
| The curve and Ed25519 crates optimised in dev | Withdrawn. `sha2` is optimised in dev instead, for the hashing on the caller's stack (choice (b), adopted; on the build branch at `c1e2ddd86`, with the list of other consumers and the size and frame comparison in that commit) |

**Built on `claude/ot129-pq-2b-3a` and unchanged by this revision:**

- `signed-manifest-core`: `admit_fresh`, `admit_fresh_under`, `check_inventory`, with their host tests and
  mutation controls;
- `install_manifest_logic` (what the manifest names) and its hand-laid example; xtask's manifest builder and
  checker, the trust anchor's build variable, the product build's refusal of the test root;
- the installer's W0 check, the verdict cache, and the verify-only refusal;
- scenarios `install_verify_only` (and its control) and `install_unsigned`, as tests to adapt. On the old stack
  all three have since passed locally (`eacd35630`), after the inventory check was changed to settle names
  before hashing and to hash smallest first; that is not evidence for the new context, and they call the list
  and the run from kernel code, not through the syscall;
- the verdict legs and fixtures of the `verify_stack` scenario, which move onto the inference stack.

**Built and to be removed:** `mm/verify_stack.rs` and its logic file and host tests; the machine-check change;
the instruction-counted run of the scenario; the feature `verify-stack`; the three dev-profile entries for the
curve and Ed25519 crates (`ed25519`, `ed25519-dalek`, `curve25519-dalek`; already removed at `4919053d4`).

**One fact the build found that the design must respect:** an install medium with the manifest carries exactly
8 boot modules, which is the kernel's limit (`MAX_BOOT_MODULE_EXTENTS`). There is no room for a ninth without
raising it.

## 13. What changed from revision 4 (relay 984)

Accepted by relay 984: reuse of the inference stack and its lock, the reasoning for preemption and migration,
the kill and dying-holder mechanisms as they exist, sharing with generation for two finite callers, the
rejection of a stack of its own, and the first half's logic and fixtures.

| Finding | Change |
|---|---|
| F1. The inventory hashing does not run with interrupts on; "on for the whole time", "takes no lock" and "nothing is held masked" were too strong; the kill promise read as a bound | The hashing is wrapped in an explicit interrupts-on window with nothing held across it, gated through the real syscall arms, with a window-removed control (3.1's costs, CP-64, CP-74). "No verification-long masking; the allocator's short masked sections remain." "Exits after the arm returns, provided its device waits complete." A cancellation is never stored in the verdict cache, and teardown is checked again after a completed check |
| F2. SHA-512 does not pick AVX2 at run time on this target | The preemption row and CP-79 corrected: scalar SHA-512, a compile-time `false`, the `--print cfg` discriminator, and what is owed if the target's policy changes. `xsave-fpu` kept. CP-38 and CP-41 added with their existing discriminators |
| F3. The largest frame is not a depth proof, and an overflow is not always the named double fault | Three separate things in 3.1: a bound on live call-chain depth per entry with an asynchronous reserve, failing on what it cannot bound; high-water and canary measurements on valid and refused paths; a bound on the largest untouched gap against the guard. The plain page fault from the timer's frame copy stays in the oracle |
| F4. The kill control passes with the marker removed | The marker's control is now an install syscall parked on a controlled device completion while it owns its claim and locals (CP-30 row); the waiter and holder legs stay as positive legs; marker-entry witnesses for both arms; the post-win cancellation race kept |
| Rows CP-30, CP-65, CP-74 | Rewritten as the RETURN's table says; CP-95 names `kill_ready_in_kernel`; CP-63 includes both orders |
| The three choices | Settled by the PM on the reviewer's picks: (a) the marker over the whole install syscalls; (b) `sha2` optimised in dev, hashing on the caller's stack inside the window; (c) a 1 MiB low unmapped extent on the existing stack, with its placement and guard tests extended |

## 14. What changed from revision 5 (relay 997)

Closed by relay 997: F2 (the SHA-512 path and the extended state), F3 (depth, measurement and the untouched gap
as three things), and the three choices as settled. F1 and F4 were answered as relay 984 asked, and `main` then
moved: OT-101 (PR #115) gave `SYS_INSTALL_RUN` an interrupts-on window of its own and gave parked device waits
their own kill protection.

| Finding | Change |
|---|---|
| F1. `SYS_INSTALL_RUN` already has interrupts on around its preflight; only `SYS_INSTALL_LIST` does not | Section 2's interrupts row and 3.1 describe the two syscalls separately. The run's window is kept. The stack's runner restores the call site's state, and the tests assert it per syscall: off in the list, on in the run. The hashing window is added where the hashing is called; the window-removed control must fail through the list and is not used through the run. Positive coverage stays through both |
| F1, wording | "No verification-long masked section", consistently with the allocator row |
| F4. A thread parked on virtio I/O is protected by its I/O gate's hold, so the device-park control passes without the marker | The device-park leg is kept as positive coverage of overlapping protections, with the two marker-entry witnesses. The marker's own discriminator is a named test hook, `installer::test_park_with_claim`: a plain token park after the claim is taken, with every other kill-protection predicate asserted false; marker removed, it must fail on the claim's lifetime. No production protection is disabled. Section 2's kill row and the CP-30 row acknowledge CP-114 and say where the marker is the only protection (a park that exists only in that test today) |
| Editorial | Section 12's row for the dev profile no longer says "pending"; the prior-art row refers to both corrected checks; every `main` citation re-checked at `bc1ae803b` (the scheduler's kill predicates moved to `:1391`, `:1397`, `:1652-1672`) |

## 15. The depth requirement as the first half lands (2026-12-25; relays 1026, 1030, 1035)

Section 3.1's row "Size, and the depth bound" asked for a bound, per entry, that includes "the deepest handler
that can run on the interrupted stack", and said a chain that cannot be bounded fails the check. The build made
the check honest, and it showed that **the handlers cannot be bounded as the kernel stands**: the timer's handler
runs the scheduler (recursion, indirect calls, a function that never returns), three device interrupts and the
reschedule IPI have unresolved calls, and the machine check halts through code the check does not follow. The
full list, with the reason for each, is section 11 of the build's RETURN
(`Plans/RETURN-2026-12-23-ot129-2b3a-stack-swap-seat-q.md` on `claude/ot129-pq-2b-3a`).

This requirement is therefore **met in part, and the rest is recorded**:

- **Met:** the synchronous bound per entry on both code generations; the hashing's whole caller chain on the
  32 KiB stack; the largest untouched gap against the 1 MiB extent, over every frame and every constant step in
  assembly; the extended-state area, now at the kernel's own cap (PR #262).
- **Not met:** the asynchronous reserve. No total includes one.
- **Why the rung lands anyway:** the same handlers run on every 32 KiB thread stack today, so this rung adds no
  exposure that `main` does not already have, and on the borrowed stack it has the larger margin (167,392 B
  spare, and 1 MiB of unmapped space below). J.c.'s decision of 2026-12-25 ("go with the interrupt stack and
  guard pages as follow-on") makes the remedy its own work: **OT-134**, a per-CPU interrupt stack and a
  machine-check stack of its own, **closes the list**: those arrivals stop being charged to the interrupted
  stack, and the reserve becomes the entry stub's own frame, which the check bounds today. OT-135 then puts
  guard pages under kernel thread stacks.
- **How the check stands meanwhile:** `cargo xtask stack-depth` is a report. It exits 0 when every bound it can
  make holds and every unbounded arrival is on its recorded list; 1 when a bound fails or its input is wrong; 2
  when an arrival has no bound and is not recorded, or (with `--strict`) when any arrival has no bound. OT-134's
  close condition is `--strict` passing with the recorded list empty.

The row's sentence "the machine-check handler's depth is part of the asynchronous reserve" stands until OT-134
gives the machine check its own stack; until then it is one of the unbounded arrivals on both kernels.

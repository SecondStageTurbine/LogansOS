<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 1023 — OT-126 codec-identity redesign

**Changes required; the design is not yet clear to build as written.** The isolated register check is sound at its
stated, narrower scope. Two specifications need correction first: the interrupt-off budget and its effects are
missing, and the shared counter requirements contradict the unmasked control. This is a design review, not an
implementation approval.

Reviewed exactly `0b6a8b20e..4816d4a56`, the one commit
`4816d4a565b16d846b89a5997c5364037c9f76f3` on `claude/ot126-codec-identity-deterministic`; the fetched tip matched.
The entire change is the 103-line `Plans/NOTE-2026-12-13-ot126-codec-identity-redesign.md`, called **NOTE** below.
Read relay 1008's `Plans/RETURN-2026-12-13-codec-identity-r3-atlas.md` first on
`codex/codec-identity-r3-atlas`, then checked the referenced driver, mutex, service, IDT and harness code at the
reviewed commit. Source references below are to that tree, not the RETURN branch's newer base.

1. **PASS for removing the four old acceptance hazards from the replacement check, with an explicit loss of
   response attribution.** NOTE, **What is checked, and from where** (`NOTE:9-24`) and **Why nothing can interleave**
   (`NOTE:26-48`), establish the relevant interval: CPU 0 holds `CTRL`, local maskable interrupts are disabled,
   the service has acknowledged its pause, and MSI destination/enable are checked under the lock. The handler
   takes no lock. A previous real entry on this CPU must finish before the checking thread can execute; a new
   entry waits until IF is restored. The destination restriction excludes an already-running handler on an AP
   in this scenario. The other software writers require `CTRL`; reset is included. This suffices for the
   register observation under the stated QEMU and routing assumptions. The four dispositions are:

   - **Relay 1008 item 2, retry bound and a timeout published after the last snapshot: retired.**
     **What is removed** (`NOTE:70-76`) deletes both protocol waits, their counters and the post-stop snapshot.
     The direct call returns before the register verdict, and there is no retained asynchronous timeout
     publication for it to overlook. This does not establish a bound for acquiring `CTRL`; see item 2 below.
   - **Relay 1008 item 3, model/code state correspondence: retired.** The protocol and its model are both removed
     (`NOTE:71-75`). The replacement argument is sequential exclusion (`NOTE:47-48`), not a claim that the old
     model proves shutdown. It therefore does not assume an unsynchronized handler has reached H_DONE.
   - **Relay 1008 item 4, tying an observation to the response a verb consumed: explicitly abandoned.**
     **What real-interrupt evidence remains** (`NOTE:57-68`) gives up each verb's own masked interrupt;
     `NOTE:73-78` removes the witness ring/slot helper while retaining four vendor-word checks. An older handler
     cannot acquire a new pointer and satisfy a per-verb predicate because that predicate no longer exists.
     This is removal of the claim, not a solution to response attribution. The four verbs can complete by
     polling; neither the direct call nor aggregate counters prove which response caused an MSI.
   - **Relay 1008 item 5, the incomplete account of fail-only timing dependencies: removed for this verdict.**
     Its two additional acceptance schedules were the hidden late timeout and the old-handler/new-response
     attribution. Both depend on evidence deleted above. With no competing writer between steps 3 and 5,
     delaying a real MSI cannot turn a skipped mask in the direct call into a zero read-back. Missing real
     delivery or service progress must fail their separate checks (`NOTE:22`, `NOTE:59-62`); their wait policy
     still needs specification. This is not a claim that the complete cell has no timing dependencies.

2. **FAIL — no stated interrupt-off bound or complete account of effects.** **Order and cost** (`NOTE:96-103`)
   counts source lines, not masked work or time. Step 2 (`NOTE:13`) starts its description after lock acquisition,
   but `IrqSafeMutex::lock` disables interrupts *before* waiting (`kernel/src/sync/irqsafe_mutex.rs:45-48`), and
   its inner acquisition retries without a budget (`kernel/src/sync/switch_mutex.rs:180-189`). Pausing the
   service excludes that holder; the note does not establish that every possible other holder is absent at
   acquisition, or provide a bounded acquisition method.

   **Concrete unbounded-wait schedule allowed by the stated locking contract:** after the service acknowledges
   pause, another permitted `CTRL` user on CPU 1 acquires it. CPU 0 enters step 2, disables interrupts and spins.
   CPU 1's vCPU is delayed for arbitrarily many host scheduling intervals before releasing the lock. CPU 0
   cannot reach its CPU/routing assertions or step 7 during that delay. This is a work/acquisition-bound gap;
   no hard host wall-clock guarantee should be inferred even after a work bound is supplied.

   The body after acquisition can have a small bound once the protocol is removed: the handler's stream plan
   clamps at 30 (`kernel/src/drivers/audio/hda_logic.rs:1189-1198`), with at most 30 stream status read/write
   pairs and one RIRB status pair (`kernel/src/drivers/audio/hda.rs:1466-1488`), plus fixed register/counter work.
   The note needs to state the full bound, including routing checks, acquisition and failure cleanup. A bounded
   `try_lock` policy with IF restored between failed attempts is one available approach
   (`kernel/src/sync/irqsafe_mutex.rs:56-77`); waiting for pause/progress belongs outside the masked interval.

   **Why nothing can interleave** only explains the pending HDA message (`NOTE:29-30`) and NMI/fault cases
   (`NOTE:39-40`). IF=0 also delays this CPU's timer, ordinary device interrupts and maskable IPIs, including
   reschedule and shootdown work; pending delivery can coalesce, so this is not a lossless queue promise for
   every interrupt source. Other CPUs keep their own IF state and can take interrupts, but a CPU waiting on
   `CTRL` or this CPU's shootdown acknowledgement can stall. For example, CPU 1 sends a shootdown IPI and waits
   while CPU 0 is in the interval above: CPU 1's interrupts remain enabled, but that operation cannot finish
   until CPU 0 services the IPI. State these effects and the work-bound assumptions explicitly.

3. **FAIL as written — the mask discriminator works, but the specified control cannot complete the shared
   steps.** **What the control proves** (`NOTE:50-55`) supplies the correct fault and discriminator: omit or make
   ineffective the handler's `INTCTL = 0` on the tested invocation. Step 3 first proves a nonzero enabled value
   stuck; step 5 then observes that same nonzero value under exclusion. The ordinary zero predicate fails.
   The intentional all-skip control should report successful detection only for that nonzero result; the
   control scenario itself should pass when it catches its injected fault.

   However, `NOTE:24` requires `IRQS` and `MASKS` to advance exactly once each, without a control exception;
   `NOTE:60-61` also requires a pre-call real mask. In the existing control, the same cfg block removes the mask
   write **and** `MASKS.fetch_add` (`kernel/src/drivers/audio/hda.rs:1454-1457`). The old harness explicitly
   exempts that control from real-mask evidence (`kernel/src/test_harness.rs:32421-32423`).

   **Concrete control execution:** real control entries increment IRQS but leave MASKS at zero; all four verbs
   return their vendor words. Pause is acknowledged and CPU 0 takes `CTRL`. The pre-call `masks > 0` condition
   already fails if applied. Even if bypassed, write/read enabled, sample counters, and call the control
   handler: IRQS advances by one, MASKS advances by zero, and INTCTL remains enabled. The intended nonzero
   discriminator succeeds, but the shared +1 MASKS assertion rejects this run. No competing handler or writer
   is needed. Make the pre-call mask requirement normal-only and state normal/control counter deltas separately
   (+1/+1 versus +1/0). Also specify the control's re-arm requirements: `NOTE:62` demands pre-call rearms>0,
   whereas the existing control deliberately omits that timing-dependent requirement
   (`kernel/src/test_harness.rs:32519-32523`).

4. **PASS at design scope — no product-driver change in this commit or the stated implementation contract.**
   The diff adds only NOTE. **What is removed** (`NOTE:70-81`) limits removal to test instrumentation, moves the
   pause seam to `neo-test` (`NOTE:11`), and requires the existing non-test handler and per-function kernel-text
   comparison for default+audio-hda and default+audio-bringup-capture. The current enabling macro's non-test
   expansion is already the bare register write (`kernel/src/drivers/audio/hda.rs:245-260`). Removing its
   test-only brackets can preserve that expansion. This is a specification/source pass, not an independently
   measured binary identity result. Multiple audio test kernels share these helpers; implementation review
   still needs the listed regression scenarios and cfg checks (`NOTE:99-101`).

5. **PASS for explicitly identifying the principal exclusions; implementation obligations remain.**
   **Given up** (`NOTE:66-68`) excludes per-verb interrupt identity and masking; **Why nothing can interleave**
   (`NOTE:44-45`) restricts the firmware argument to QEMU. The check establishes the register effect of one
   direct body invocation. It does not establish masking on every real interrupt, an intermittent failure
   limited to real-entry conditions, the IDT/EOI path's complete correctness, real-hardware/SMM behavior,
   general shutdown quiescence, or the separate product re-arm race. Aggregate real IRQS/MASKS/REARMS evidence
   before the synthetic call prevents that call from manufacturing those earlier counts, but cannot prove a
   mask/re-arm cycle for each specific real interrupt. `NOTE:93-94` refers the separate race to its own change;
   this note provides no implementation proof for that change. Bounds for pause acknowledgement, post-resume
   progress and failure cleanup are also not specified; they must not be waits performed with IF=0.

**Trap-bank check — PASS for the design's proposed disposition.** **What CP-124 now says** (`NOTE:83-94`)
retains the false-acceptance trap and general rule, replaces the protocol with isolation and an effect-removed
control, and records retirement after three reviews. The existing CP-124 entry
(`docs/concurrency-pitfalls.md:5036-5096`) identifies original work, the dated incident and principle-only
Dekker/seqlock references, rather than imported implementation. Updating that entry is planned work, not done
by this docs-only commit: its old final-count, witness and model claims must be replaced during implementation.

**Verification:** fetched and read the standing dispatch and relay 1023 queue line; read relay 1008's RETURN
before the note; reviewed the pinned one-file diff, all 103 note lines and the relevant existing source;
`git diff --check 0b6a8b20e 4816d4a56` passed. Semantic code search was unavailable; direct reads used.
The schedules above are source/design reasoning, not observed kernel executions. No build, host tests, QEMU,
kernel-text comparison or close-gate run; none is claimed from another reviewer's report. Only this RETURN is
changed on the review branch, based on `origin/main`; the branch under review is untouched.

**Cleanup:** removed nothing; no throwaway checkout, worktree, build output or other generated artifact was created.

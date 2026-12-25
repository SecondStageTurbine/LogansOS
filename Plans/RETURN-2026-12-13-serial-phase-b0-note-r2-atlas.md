<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 976 — serial phase B0 design, revision 2

Reviewer: atlas. Date: 2026-12-13. **Overall: FAIL / not ready to BUILD as written.**
The claim-as-route design closes relay 970's post-claim NMI window. The writer
inventory, panic sink policy and original test omissions are addressed. One
admission-bound issue remains: a gate before interrupt masking does not establish
one outstanding call per CPU. It also invalidates the new pitfall row's bound.
This needs a focused design correction; the parked ring can stay parked.

Read exactly `706a7d0520919631621d486ba8c4a6527293fbcb` on
`claude/serial-phase-b0-note`, a single documentation commit whose parent is
`544bf1f2274277c6d865ebe5ae8d0b952b5ab9ef`. **THINK** means
`docs/THINK-2026-12-13-serial-phase-b0.md` at that commit. Read relay 970's RETURN
against its reviewed `60fa1948c64d3978f54655361ddb40fadfc52bc2`; THINK section 8
maps those findings. Main anchors below are pinned to fetched main
`469e4f42e07ca3f1c431491483f21ff5f7c731bc`, this RETURN branch's base.
The six compared panic/serial/trap/progress/log files have no changes between
the note's parent and that main. Phase A is a dependency, not present on this
main; checked its fetched tip `8b0985c827ed9a351879c3fa3c5d9c2e6bdf0561` separately.
CLOSED/PASS assesses the proposed design, not implemented B0 code or executed tests.

1. **PASS retained — exclusive claim and CPU identity** (THINK sections 2,
   2.1, 4; section 8 item 1). `serial_b0` excludes the console and kill switch;
   console takeover stays at `kernel/src/panic.rs:34`, while the disabled
   non-console build deliberately has no claim. The proposed CAS matches
   `kernel/src/drivers/fb/progress.rs:137`: both another CPU and same-CPU recursion
   lose and halt before panic printing at `kernel/src/panic.rs:46`.
   `progress.rs:91` and `kernel/src/drivers/fb/progress_logic.rs:127` validate
   leaf 0xB and fall back to leaf 1, without GS/per-CPU/LAPIC state. Broadening
   `kernel/src/drivers/fb/mod.rs:33` is explicitly specified.

2. **CLOSED writer omissions; OPEN one-outstanding-call bound** (THINK sections
   2.1, 2.2, 3/new row; section 8 item 2).

   Re-ran the stated search as an equivalent Rust-file `rg` on main and
   `git grep` on the pinned phase-A tree:

   ```sh
   rg -n --glob '*.rs' 'SerialPort::new\(|SERIAL\.(lock|try_lock)\(|0x3[fF]8|uart_16550::|COM1 \+' kernel/src
   git grep -n -E 'SerialPort::new\(|SERIAL\.(lock|try_lock)\(|0x3[fF]8|uart_16550::|COM1 \+' 8b0985c82 -- 'kernel/src/*.rs' 'kernel/src/**/*.rs'
   ```

   Inspected every nonnumeric hit's enclosing function. The inventory covers
   main's init (`kernel/src/drivers/console/serial.rs:71`), stopped-world writer
   (`:46`), panic target (`:92`), ordinary print (`:177`), ISR print (`:244`),
   raw-byte write (`:264`), receive (`:284`), console-only excluded writer
   (`:212`), lock fixtures (`:128`, `:137`, `:152`), and the terminal raw
   trap-in-trap failure writer (`kernel/src/test_harness.rs:11487`). Phase A
   adds the probe and report (`serial.rs:169`, `:224`) and UART-only timing
   output (`:587`). Float bits and expected-output strings are not port I/O.
   THINK explicitly exempts startup I/O, lock fixtures and the terminal test
   failure writer; it does not silently omit them. The latter is a test-only
   failure escape, not a production admission guarantee.

   All recurring B0 UART entry points now have a proposed gate, including ISR,
   UART-only, stopped-world and receive. Owner ISR/UART-only output keeps its
   no-sink contract; owner raw output is dropped and receive returns None.
   Panic routing must precede stopped-world routing. Including waiters and
   sink tails, and declining to promise completion, correctly addresses those
   parts of relay 970. The marker announces forced access once, subject to the
   documented corruption/truncation limits.

   **Remaining concrete schedule:** CPU 0 is the non-owner BSP, with IF=1.
   It enters `_print`, reads NO_PANIC at the proposed top-of-function gate,
   then takes its timer interrupt before reaching main's interrupt mask at
   `serial.rs:190`. The interrupt reaches the final UART-only diagnostic in
   `kernel/src/sched/wake_trace.rs:310`; that `_print_isr` also reads NO_PANIC.
   CPU 1 now claims panic and emits its banner. CPU 0's already-admitted ISR
   call writes and returns; the watchdog returns normally (`wake_trace.rs:414`,
   `:415`). CPU 0 resumes its already-admitted outer `_print`, takes SERIAL
   and writes another call without rechecking. Main masks only inside the UART
   body (`serial.rs:190`, `:250`); the wrapper restores the incoming IF
   (`kernel/src/arch/x86_64/mod.rs:551`). Neither call held SERIAL when the
   interrupt arrived, and this is a maskable interrupt, so P11 does not exclude
   it. There are two admitted outstanding calls on one CPU, potentially two
   residual UART calls after the claim. No later fresh gate need be bypassed.

   Even moving admission into the UART's IF-off section does not prove a bound
   of one *whole call including its sink tail*: an outer print can be in the
   IF-on sink tail (`serial.rs:202` or `:277`) while an ISR call is admitted
   before the claim. Preempted normal callers need accounting too.

   **Correction needed before BUILD:** specify final UART admission inside the
   existing IF-off section, before a lock wait or stopped-world bypass, and
   state a bound on residual UART operations separately from already-admitted
   sink tails/callers. Alternatively, retain the literal whole-call bound only
   with an explicit reentry/preemption exclusion or mechanism and proof. A gate
   at the function top followed by main's normal path does not enforce it.
   Preserve owner routing from the claim itself; no second publication flag is
   needed. Add a deterministic admission-before-mask interruption leg using
   the schedule above. This is a correction to the inherited bound, not a new
   requirement to make other CPUs' admitted calls complete.

3. **CLOSED — post-claim NMI window, double fault and triple fault** (THINK
   sections 2.1, 2.5; section 8 item 3). Main has the separated claim and serial
   flag publication at `kernel/src/panic.rs:36`, `:42`, and
   `kernel/src/drivers/console/serial.rs:83`. B0 no longer builds that second
   publication: a successful CAS is itself the gate's state transition.
   Checked the original schedules: owner NMI immediately after the CAS reads
   its own ID and uses one try/raw fallback; another CPU's NMI reads a foreign
   ID and halts even while holding SERIAL. The relevant NMI-to-print-to-halt
   chain is `kernel/src/arch/x86_64/idt.rs:1421`, `:1426`, `:711`, `:1429`.
   Owner NMI may truncate the outer panic, as stated; no serial-lock wait is
   required. This closure is independent of item 2's pre-claim admissions.

   Main installs #DF and NMI ISTs at `idt.rs:297` and `:299`. Product #DF reaches
   panic-first routing (`:1112`, `:1155`, `:782`, `:818`): either CPU loses an
   already-held panic claim and halts. The normal neo-test route prints at
   `:826`, so the owner uses panic output and a non-owner halts at the gate.
   The note correctly allows multiple #DF causes. Failed #DF delivery enters
   shutdown; reset or VMM reporting is platform behavior, not B0 recovery, in
   agreement with the [Intel SDM revision 090, #DF entry](https://cdrdv2-public.intel.com/874240/325462-090-sdm-vol-1-2abcd-3abcd-4.pdf#page=3369).
   There is no B0 exception-delivery promise before `arch::init_traps`
   (`kernel/src/main.rs:640`); the pre-trap early test exercises an explicit
   panic after SSE enablement (`:633`), not exception recovery. The remaining
   stated P11 exclusion, an NMI on a SERIAL holder before any claim, remains
   acceptable for this panic-only split. It cannot excuse post-claim deadlock.

4. **PASS retained — absent and uninitialized UART** (THINK section 2.4;
   section 8 item 4). Main's None/false defaults and publication are
   `kernel/src/drivers/console/serial.rs:25`, `:67`, `:74`, `:76`; the fallback
   checks READY at `:106`. Thus before init the acquired branch sees None and
   the forced branch sees false. Phase A's absence return is before programming
   and publication (`serial.rs:82`, `:91`, `:100`); the verdict is published at
   `:187`. The proposed `serial_verdict` gate covers the helper and its init,
   stopped-world and trap-failure callers, while report formatting/deliveries
   remain `serial-probe` only. The guarantee expressly permits probe scratch
   writes and forbids subsequent absent-port writes. Checked the dependency's
   `uart_present()` and the raw test writer, not just the module declaration.

5. **CLOSED — wait claim and non-console sink routing** (THINK section 2.3;
   section 8 item 5). The contract is now never waiting for SERIAL, with no
   UART or whole-panic time bound. Main's one-try/raw policy is
   `kernel/src/drivers/console/serial.rs:98`, `:106`, `:109`; the old console
   blocking control at `:95` stays separate. Re-read locked `uart_16550` 0.3.2,
   `src/port.rs:117`, `:122`, `:150`: retry-until-OUTPUT_EMPTY remains unbounded.
   A present/programmed UART that later never asserts THRE can still hang the
   first byte. THINK now says so; working hardware is an assumption, not an
   observed guarantee from READY. Normal transmission does not reprogram DLAB,
   divisor or FIFO control, so overlapping writers add no serial ownership
   cycle, though they can corrupt/drop text.

   The note explicitly broadens both log wrappers
   (`kernel/src/log/mod.rs:51`, `:57`), staging and bounded-lock helper
   (`kernel/src/log/block_sink.rs:562`, `:567`, `:580`), and panic flush
   (`:627`), plus the panic-handler flush call (`kernel/src/panic.rs:53`).
   The one-million-spin-per-lock policy, counted drops, and single best-effort
   flush match main (`block_sink.rs:589`, `:596`, `:635`, `:641`, `:644`).
   These are bounded retries, not one-try or wait-free operations; downstream
   device flush retains main's policy. This supplies the absent-UART sink route
   missing from r1 without substituting normal-context logging.

6. **PASS retained — off mode and size** (THINK sections 2, 4; section 8 item 6).
   The console path and controls at `kernel/src/panic.rs:34` and
   `kernel/src/drivers/console/serial.rs:121` can remain unchanged; the
   non-console kill switch restores main's blocking paths (`serial.rs:191`,
   `:266`). THINK keeps explicit phase-A probe selection independent of that
   switch. Saved ELF .text hashes against the same pinned main-plus-phase-A
   baseline, fixed build ID/toolchain/profile/features, are appropriate checks.
   The size estimate is clearly unmeasured. Neither byte identity nor size was
   tested in this docs-only review.

7. **CLOSED original missing test discriminators; OPEN coverage of item 2's
   remaining schedule** (THINK sections 2, 5; section 8 item 7).

   * Own-lock and audio-after-Running cases retain timeout controls. They test
     serial progress, not audio deferred-record flush, consistent with
     `kernel/src/panic.rs:46` through `:57`.
   * The self-NMI leg requires delivery right after the CAS while SERIAL is
     held, before any panic print. The separate-later-flag control must time
     out in `idt.rs:1426` -> `serial.rs:191`. BUILD must hold execution at this
     seam until delivery, rather than merely enqueue an NMI and publish the
     control flag before delivery; otherwise it is not the specified leg.
   * The second-panic leg now requires a loser-branch halt witness before the
     winner exits, with bounded FAIL `no_loser_witness`. This excludes relay
     970's schedule where only the winner ran before debug-exit.
   * The active writer covers `_print`, `_print_isr` and `write_bytes`, with
     halt witnesses per entry point. Implement that stated per-entry coverage
     as separate synchronized trials/boots: one CPU can reach only one terminal
     halt per boot. A single free-running cycle with one halt observation
     cannot cover all three. Permit corrupted text during actual overlap and
     use memory witnesses for admission/completion counts. Main's entries are
     `serial.rs:177`, `:244`, `:264`.
   * The silent wedged holder retains its intact-output/timeout-control role,
     and now must reach an NMI-triggered gate-halt witness within a bounded
     wait. It no longer substitutes for the active-writer leg.
   * The pre-trap hook has a CPUID/UART/debug-exit verdict after SSE, before
     trap init (`kernel/src/main.rs:633`, `:640`). The separate before-init leg
     requires zero COM1 writes in both owner branches plus debugcon capture;
     the absent leg requires a genuinely non-console build, zero writes after
     the probe, and sink read-back after panic flush. This avoids relying on
     phase A's normal-print-only debugcon tail (`serial.rs:461` on phase A).
   * Every B0 scenario plus console is now a required compile error. This
     discriminates main's existing console fixture, whose feature includes
     the console (`kernel/Cargo.toml:1572`), from B0; check audio's resolved
     closure too (`:439`). The existing console scenario/verdict and xtask
     entry remain unchanged (`kernel/src/test_harness.rs:22874`,
     `tools/xtask/src/main.rs:7749`). BEGIN/single-terminal enforcement remains
     at `tools/xtask/src/main.rs:27432`, with exact new counts added.

   These changes close the original omissions as design requirements. The
   free-running active loop does not force the pre-mask nested-admission
   schedule in item 2: both calls can have passed before panic, then the next
   fresh call halts and supplies the expected witness. Add the deterministic
   nested leg and revise its bound/oracle with item 2 before declaring this
   remaining part closed. No test results are claimed here.

8. **CLOSED most pitfall corrections; OPEN new row's inherited bound** (THINK
   sections 2.1, 3; section 8 item 8). Consultation is present. Checked CP-2,
   CP-3, CP-10, CP-37, CP-44, CP-51 and CP-109 at
   `docs/concurrency-pitfalls.md:204`, `:256`, `:433`, `:1405`, `:1975`, `:2714`,
   `:4796`. CP-37 is now explicitly an analogy, CP-109's non-console gap and
   product/test distinction are present, and CP-10 now includes an actual
   single-word state argument rather than only memory-order names. The new
   row accepts IF-off UART cost, hardware assumptions and text corruption,
   and separates live-writer and silent-holder discriminators. Section 7's
   prior-art statement points to the earlier surveys and main's own console
   implementation; B0 introduces no outside copied code requiring a new
   external licence inventory.

   The new row still says one outstanding call per other CPU. Apply item 2's
   concrete timer-interruption schedule: the ISR and its suspended outer print
   are both admitted before the claim and can both write afterward. Amend the
   row with the corrected admission scope/bound and deterministic test before
   adding it to the bank. This is the same remaining defect, not another
   publication-window finding.

**Readiness:** not ready to BUILD as written. Close the admission-scope/bound
proof in sections 2.1/2.2, its test in section 5, and the repeated bound in the
new section-3 pitfall row. The panic-owner routing itself and the other relay-970
corrections can proceed unchanged; no ring or audio-flush work is required.

Validation: fetched origin; read the standing dispatch and relay 976/970 queue
lines; read the exact revision and prior RETURN; inspected pinned main and
phase-A sources, compared the six core files with the note's parent, re-ran
both writer searches, inspected the locked UART and interrupt-wrapper sources,
and checked the Intel SDM #DF entry. Semantic search health was unavailable;
used direct reads. Checked RETURN whitespace, change scope and publication
safety before commit. Did not build, run QEMU/hardware/scenarios, measure .text,
run a close gate, or reclaim disk. Author-reported evidence is not a relay run.
Only this RETURN is changed on the requested branch.

Cleanup: removed nothing; no throwaway checkout/worktree or build output was created for this relay; pre-existing files and worktrees were left untouched.

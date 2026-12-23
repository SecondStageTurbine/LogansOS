<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 982 — serial phase B0 note r3

Reviewer: atlas. Date: 2026-12-13. **Overall: OPEN / not ready for BUILD as written.**
The original nested UART admission finding is CLOSED. The revised tests close their
specified design omissions. Item 3 remains OPEN: the new sink-tail description is
not main's actual normal-context sink behavior. This needs a documentation/proof
correction, not a ring implementation or a change to the single-word panic claim.

Read exactly `b44145c8b8d9980a39473e6905c04e676eb7adc1` on
`claude/serial-phase-b0-note`; compared the note text directly with
`706a7d0520919631621d486ba8c4a6527293fbcb` and read relay 976's RETURN.
THINK below means `docs/THINK-2026-12-13-serial-phase-b0.md` at the requested r3.
Main anchors are pinned to `387926c69cf83ed2f3131a9be0f2ef655982d6a7`, this
RETURN branch's base. The note's parent is `169168367af1bb219ab134e94a56ebc4613911f9`;
serial.rs, block_sink.rs and idt.rs are unchanged between that parent and pinned
main. Phase A is not on this main; separately inspected its fetched tip
`e3b54eae4f4df65e9a0d36737ca8608a7d8273dd`. All CLOSED judgments concern the
specified design, not an implemented or tested B0.

1. **CLOSED — placement in the existing UART critical section** (THINK §§2.1,
   2.2, 9). Re-ran the stated writer search with `git grep -n -E` for
   `SerialPort::new\(|SERIAL\.(lock|try_lock)\(|0x3[fF]8|uart_16550::|COM1 \+`
   on main's Rust sources, and checked phase A's serial/test-harness additions.
   Ignored numeric float/test-vector hits; inspected the actual port users.

   Main's `kernel/src/drivers/console/serial.rs` has one UART IF-off section
   per selected path: `_print` at :190 (lock :191), `_print_isr` at :250
   (lock :251), `write_bytes` at :265 (lock :266), `try_read_byte` at :285
   (lock :286), and `print_stopped` at :47 (first write :51). The stopped
   branches at :184 and :246 return, so they do not also execute the ordinary
   section. `print_panicking` has one UART section at :94; the excluded
   console-only `print_except_progress` has one at :218. The wrapper restores
   the incoming IF, not unconditionally IF=1 (`kernel/src/arch/x86_64/mod.rs:551`).
   Phase A's timed/untimed `_print` sections (:432/:444) and `write_bytes`
   sections (:539/:550) are mutually exclusive cfg alternatives, not split
   sections; `write_uart_only` uses one at :588, before its lock at :589.

   **Absent explicit local masking:** startup `init` (main serial.rs:71),
   phase-A `presence::probe` (:169) and `deliver_to_uart` (:224), and the raw
   terminal test escape (`kernel/src/test_harness.rs:11487`). The note explicitly
   excludes startup/probe and the terminal escape from admission. Lock fixtures
   are separately exempt and do not transmit themselves. No covered recurring
   writer has split or absent UART masking. Place the gate inside each selected
   section; stopped-world selection must not bypass its own gate. A statement
   that literally every writer has a local wrapper needs these stated exceptions.

2. **CLOSED — residual UART section bound for the requested schedules**
   (THINK §§2.2 part 1, 2.5, 3, 9). Relay 976's maskable-interrupt schedule now
   admits only the nested `_print_isr`: CPU 1 enters outer `_print` with IF=1,
   is interrupted before main serial.rs:190, and the nested call masks at :250
   and reads NO_PANIC. CPU 0 claims. CPU 1 finishes that nested UART section,
   returns, then the outer call masks and reads the foreign owner before :191:
   it halts without a second write. The real watchdog ISR print/return is at
   `kernel/src/sched/wake_trace.rs:310`, :414 and :415. If the outer gate ran
   first, IF is already zero, so that maskable-interrupt schedule cannot start.

   Both NMI cases in the note also preserve the bound. Main's NMI calls dump
   at `kernel/src/arch/x86_64/idt.rs:1426` and halts at :1429; it does not resume
   the interrupted section. If its gate observes the claim, it halts before
   SERIAL and emits nothing further. If its gate reads NO_PANIC before the
   claim, its own section can be the sole residual section; the interrupted
   section never resumes. If it reenters a SERIAL held by that CPU before the
   claim, it instead has the explicitly excluded P11 deadlock. An outer write
   already made after the claim cannot precede an NMI gate that read NO_PANIC
   before that same claim. Shutdown's early NMI park at :1425 also does not
   resume the writer. Waiting sections need not complete. This closes the
   specified UART finding independently of the incorrect sink description below.

3. **OPEN — sink tails are not accurately described** (THINK §2.2 part 2,
   §2.3, and §3's assertion that tails write no COM1).

   Main serial.rs:202 and :277 call `log::write_fmt` outside the UART wrapper;
   `kernel/src/log/mod.rs:12` forwards to block_sink. Only the outer normal
   acquire is try-only (`kernel/src/log/block_sink.rs:547`). `SinkWriter` calls
   `append` at :762, which takes **`self.inner.lock()` at :212**, can flush
   inline at :223/:238, and performs block-device I/O at :280. On failure,
   `mark_degraded_locked` **calls `serial_println!` at :348**. Thus these tails
   are not strictly sink-only, not all-locks-try-only, and not bounded-duration
   staging operations. The separate stage-only route really does try both
   locks (:681/:688); it is not the general normal-context route.

   **Concrete post-claim schedule:** CPU 1's ordinary print finishes its UART
   section, enters its sink tail, fills staging, and receives a block-write
   error (:238 -> :322 -> :337). Its degradation diagnostic enters `_print`,
   masks interrupts and reads NO_PANIC at the proposed gate. CPU 0 then claims;
   CPU 1 writes that diagnostic through COM1 after the claim. This is still
   only one residual UART section, so it does not reopen item 2, but it directly
   contradicts “tails ... never COM1.” Alternatively, put the claim before
   that diagnostic's gate: CPU 1 halts there while retaining SINK/inner and
   leaving IN_FLUSH true (:347). The owner must tolerate permanently held
   locks and the recursive-drop route, not assume that tail completes.

   **Concrete count schedule:** thread A completes its UART section and is
   descheduled before serial.rs:202; thread B on the same CPU does likewise;
   thread C runs, then another CPU claims. There are already two suspended
   thread tails without two nested interrupt levels. Repeat for more runnable
   threads. Main explicitly documents this preemptible/off-CPU sink context at
   block_sink.rs:525-533. “One per active call frame” can account for these,
   but the note's following upper bound by interrupt nesting cannot. Account
   for suspended thread frames as well; do not promise a CPU-wide nesting bound.

   **CLOSED subpoint — owner lock contention remains bounded:** panic staging
   uses `PANIC_LOCK_SPINS = 1_000_000` (:563), bounded tries (:567), and counted
   failures for SINK (:589/:590) and inner (:596/:597). IN_FLUSH drops are also
   counted (:585/:586). This is a bound per attempted lock, not on normal-tail
   completion, formatting, device I/O, or the entire panic. UART output precedes
   sink staging (main serial.rs:94, :115); a retained sink lock does not make
   the owner wait on SERIAL. Panic flush's own lock-failure exits (:635/:641)
   are best effort and do not themselves increment the line-drop counter.

   **Required correction:** describe the real normal tail, including its
   blocking inner acquire, possible inline I/O and serial diagnostic reentry;
   bound pending tails per suspended call frame across threads and interrupt
   contexts; apply the same UART gate to every diagnostic reentry. Retain the
   independently valid owner bounded-lock/drop argument and IN_FLUSH behavior.
   Update §3 too. No change to normal sink policy is necessary merely to state
   the guarantee honestly.

4. **CLOSED — terminal test-only escape is outside the promise** (THINK §2.2).
   Main `kernel/src/test_harness.rs:11477` limits this hook to two test features;
   its reentry branch at :11487 bypasses SERIAL, emits the fixed failure line
   (:11490/:11497), then debug-exits (:11500) and halts (:11501). Phase A adds
   the presence check at :11511; B0 explicitly broadens it to serial_verdict.
   It has no local UART interrupt wrapper and no B0 admission gate, as stated.
   The terminal-test characterization is fair under the existing working-UART
   assumption; it is not a production recovery or time-bound promise.

5. **CLOSED — revised test designs have discriminating failure conditions**
   (THINK §5, §9; main serial.rs:190/:250/:265 and idt.rs:1426/:1429).
   The nested hook is before outer masking, but after the control's function-entry
   admission. The inner hook waits after its successful gate read until the
   claim is visible. Revised placement therefore requires exactly one post-claim
   section and the outer Print halt witness; function-entry placement permits
   both inner and outer sections and must fail with count two. Zero is not a
   passing count. The three other-CPU-halts legs now expressly use separate
   boots and per-entry witnesses, so one terminal halt cannot masquerade as
   coverage of all entries. The NMI hook holds between CAS and any later flag
   publication until delivery; bounded non-delivery fails explicitly. Its
   separate-flag control cannot escape by publishing before the NMI arrives.
   These are build requirements, not observed executions; counters/witnesses
   must be collected before terminal exit and cannot rely on uncorrupted text.

Prior-art/pitfall requirement: THINK §§3 and 7 are present; this narrow revision
still adapts main's own console implementation and adds no external code.
CP-37 (`docs/concurrency-pitfalls.md:1405`) explicitly supports accounting for
preempted threads; CP-109 (:4796) retains the product/test panic distinction.
The new pitfall row's UART bound and nested discriminator close; its sink-only
claim remains open for item 3's concrete diagnostic path.

**Readiness:** not ready for BUILD as written. Close item 3's sink-tail wording
and proof in §§2.2/3. The moved gate, single-word routing, requested NMI argument,
and §5 test revisions can remain as specified.

Validation: fetched origin, read dispatch/queue and exact revisions, compared
r2/r3 text, re-ran writer searches, and directly read the UART, NMI, wrapper,
watchdog, sink and terminal-test paths. Semantic search health was unavailable;
used direct reads. No build, QEMU, hardware, scenario execution, size measurement,
close gate or disk reclaim was performed. Checked RETURN whitespace, public-safe
content and single-file scope before commit. Only this RETURN is changed.

Cleanup: removed nothing; no throwaway checkout/worktree or build output was created for this relay; pre-existing files and worktrees were left untouched.

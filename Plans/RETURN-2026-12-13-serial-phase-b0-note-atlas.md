<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 970 — serial phase B0 design

Reviewer: atlas. Date: 2026-12-13. **Overall: FAIL / revise before BUILD.**
The panic-only split is appropriate, but the claim-to-routing window, omitted
writers, incomplete non-console log routing, and test discriminators need correction.
The parked ring does not need to be reopened to address these findings.

Read exactly `60fa1948c64d3978f54655361ddb40fadfc52bc2` on
`claude/serial-phase-b0-note`, one documentation commit whose parent is
`d8b20b57db52607ff319a8a56abf010d2d583fb8`. **THINK** below means
`docs/THINK-2026-12-13-serial-phase-b0.md` at that commit. Main anchors are at
`38abe4c6748b87f2c74f8ae2dc752190d2acc7c4`, the fetched main from which this
RETURN branch starts. The four main files specifically compared with the note's
parent (`panic.rs`, `serial.rs`, `idt.rs`, `fb/progress.rs`) have no intervening diff.
Also read phase A at `86aa7e520010c02b42aa5e62a129ea1b636000b7`, relay 949's RETURN,
and the audio deferred-log recheck2 RETURN. Phase A is a dependency, not code
already present in this main. PASS below assesses a design obligation, not a
completed implementation or an executed scenario.

1. **PASS — mutually exclusive claims and CPU identification** (THINK §§2,
   2.1, 3/CP-44). The B0 predicate excludes the console; main's existing takeover
   is console-only (`kernel/src/panic.rs:34`, `:36`). Thus an enabled B0 build
   has the new CAS, a console build has the existing CAS, and neither runs two
   competing claim mechanisms. Main's CAS already rejects both same-CPU recursion
   and a second CPU (`kernel/src/drivers/fb/progress.rs:137`). The proposed reuse
   of CPUID matches `progress.rs:91` and
   `kernel/src/drivers/fb/progress_logic.rs:127`: validate leaf 0xB's count, use
   its x2APIC ID when valid, otherwise leaf 1's initial APIC ID. Neither needs
   GS, the per-CPU slot, or an initialized LAPIC mapping. Broaden the pure helper's
   module gate at `kernel/src/drivers/fb/mod.rs:33` as proposed.

   Wording qualification: “every build” in §2.1 must exclude the deliberately
   disabled non-console `serial-panic-blocking` build. That build intentionally
   retains main's **zero** claims. This is consistent with the kill-switch, not
   a reason to insert a second claim. Claim exclusivity does not settle the
   later publication window in item 3.

2. **FAIL — the full stop-at-next-print / residual-call guarantee** (THINK
   §§2 steps 3–4, 2.2). **PASS within this item:** two actual panic entrants race
   one CAS; the loser halts before `panic.rs:46`, and recursive panic also loses.
   `kernel/src/arch/x86_64/mod.rs:123` disables interrupts and halts. The one-time
   marker flag is a suitable way to announce forced output; its bytes can be
   interleaved or cut off by a subsequent fatal event like the panic text itself.

   **Counterexample:** CPU 1 is printing while CPU 0 claims panic and falls back
   to raw COM1. CPU 1 finishes that call, then starts a fresh
   `serial_println_isr!`. That macro enters `_print_isr`, not either of the two
   entry points B0 guards (`kernel/src/drivers/console/serial.rs:244`, `:250`,
   `:316`). It can take the released serial lock and emit another call after
   the claim; a series of such calls extends the overlap beyond the promised
   residual call. Real callers include the multi-line watchdog dump at
   `kernel/src/sched/wake_trace.rs:249`. With a permanently held lock this
   fresh call instead spins rather than taking the proposed halt branch.

   Specify B0 admission for every applicable UART writer, including `_print_isr`
   and phase A's `write_uart_only`, and audit the stopped-world bypass
   (`serial.rs:46`, `:183`, `:245`). Keep ISR routing UART-only. If receive is
   allowed after panic, explicitly account for its serial-lock acquisition too
   (`serial.rs:284`). For `_print`/`write_bytes` already admitted before panic,
   the bound can be **one outstanding call per CPU**, including a call waiting
   for SERIAL, not a duration bound or just the bytes already being transmitted.
   Ordinary completion also includes the log tail (`serial.rs:202`, `:277`);
   a broken holder is not guaranteed to finish. Narrow the promise accordingly.

3. **FAIL — NMI publication window; the stable forced-write cases are sound**
   (THINK §§2 steps 1–3, 2.3). Main separates the claim/takeover from
   `enter_panic` (`kernel/src/panic.rs:36`, `:42`); the latter alone publishes
   `PANICKING` (`kernel/src/drivers/console/serial.rs:83`). B0 specifies the
   same separation and makes admission depend on the latter flag.

   **Counterexample on the owner:** CPU 0 panics holding SERIAL, wins the new
   CAS, then takes an NMI before `enter_panic`. `nmi` calls `dump`, which prints
   (`kernel/src/arch/x86_64/idt.rs:1421`, `:1426`, `:711`). PANICKING is still
   false, so `_print` reaches `SERIAL.lock()` (`serial.rs:177`, `:191`) and
   deadlocks on the interrupted CPU's guard. The outer panic never resumes.
   **Other-CPU variant:** CPU 1 holds SERIAL and takes an NMI in that same
   window after CPU 0's successful claim. Its dump also self-deadlocks rather
   than observing the claim and halting. No Acquire/Release choice on these
   separate operations removes the interval. Make the successful claim itself
   sufficient to route owner prints and halt non-owner prints, without waiting
   for another store; add a deterministic interruption leg at that boundary.

   Once forced writing has actually begun, PANICKING is already visible. An NMI
   on the owner can try once, write raw, then halt, truncating the outer panic.
   An NMI on another CPU halts before its dump writes. For #DF on either CPU,
   main installs a dedicated IST (`idt.rs:297`), reaches `double_fault`
   (`:1112`, `:1155`), and product builds panic before printing (`:782`,
   `:818`): either CPU loses the already-taken panic claim and halts. In the
   ordinary neo-test path the owner instead prints a trap line and halts; the
   other CPU must hit B0's admission halt. These are useful, explicit cases.

   Correct two explanatory overclaims: #DF is not exclusively evidence of stack
   exhaustion, and a triple fault enters processor shutdown; reset is a platform
   or VMM response, not a UART/software recovery guarantee. No B0 handler runs
   after failed #DF delivery. This distinction follows the double-fault entry in
   [Intel SDM, revision 090](https://cdrdv2-public.intel.com/874240/325462-090-sdm-vol-1-2abcd-3abcd-4.pdf).

   **P11 exclusion is acceptable for this split:** with no panic claim yet, an
   NMI on the SERIAL holder still self-deadlocks in `dump`. B0 need not fix the
   trap-first architecture to unblock the audio panic lane. Keep that exclusion
   explicit; it cannot absorb the counterexample **after** a successful claim.
   Product fatal traps are different: they already panic first (`idt.rs:818`).
   The NMI/#DF discussion assumes the IDT/TSS have been installed; before trap
   initialization B0 cannot promise exception delivery onto those IST stacks.

4. **PASS — absent and uninitialized UART protection** (THINK §2.4).
   Main initializes SERIAL to None and READY to false
   (`kernel/src/drivers/console/serial.rs:25`, `:67`), publishes Some only after
   programming (`:71`), and raw fallback requires an Acquire load of READY
   (`:106`). Before init, a successful try sees None, and a failed try with
   READY false emits nothing. Publication after initialization also handles a
   panic interrupting init: neither branch uses a partially programmed port.

   Main has no absence probe. Checked the stated dependency: phase A's
   `kernel/src/drivers/console/serial.rs:82` returns on absence before
   programming/publication, with the probe verdict stored at `:187`. B0's
   automatic probe gate is necessary and answers this dependency. Apply the
   same B0 predicate to all required presence helpers/callers, not only the
   module declaration. The probe itself still performs scratch-register writes;
   the guarantee is no subsequent panic writes to absent COM1, not zero probe I/O.

5. **FAIL — “no wait anywhere” and incomplete copied path** (THINK §2 steps
   2,5, §§2.3,3,6). A single SERIAL try means no serial-holder release or
   longest-hold bound is required. A live holder and a raw writer only perform
   transmit/status I/O after init; they do not reprogram DLAB, divisor or FIFO
   control. With an operating UART and finite admitted writers, racing them can
   corrupt output without creating a software ownership cycle. Main's fallback
   is `kernel/src/drivers/console/serial.rs:98`, `:109`.

   It is nevertheless a polling write. Checked the exact locked dependency
   (`Cargo.lock:2629`, uart_16550 0.3.2): `src/port.rs:150` sends each byte,
   `:117` retries `try_send_raw`, and `:122` tests OUTPUT_EMPTY before outb.
   **Counterexample:** init/probe succeeds, SERIAL remains held, and the UART
   subsequently never asserts OUTPUT_EMPTY. The winner's forced marker spins
   forever on its first byte. READY is not a liveness guarantee. State “no wait
   for SERIAL,” retain the explicitly unbounded UART polling and functioning
   hardware assumption, and avoid promising that the entire panic path cannot
   hang. No ring-style hold bound is needed to make that narrower claim.

   **Concrete build input:** non-console B0 with the exact §2 gate changes
   compiles `print_panicking`, but its calls to `panic_serial_waits` and
   `log::write_fmt_panicking` still name console-only definitions
   (`serial.rs:95`, `:120`; `kernel/src/log/mod.rs:51`). The log implementation
   is likewise gated (`kernel/src/log/block_sink.rs:580`). Specify the complete
   gate/routing changes. Simply deleting that call loses the absent-port panic
   sink requirement; substituting ordinary `log::write_fmt` reintroduces its
   normal-context dependencies. Existing panic staging uses bounded lock retries
   (`block_sink.rs:562`, `:567`, `:589`), and durable panic flush is also
   console-only (`kernel/src/panic.rs:53`; `log/mod.rs:57`). Define B0's staging
   and flush policy, including the absent-port test, without claiming these
   existing operations are one try or wait-free. This is a design omission,
   not a compiler failure reproduced in this review.

6. **PASS — proposed off-mode contract and measurements** (THINK §§2.1,4).
   The exclusive B0 predicate can preserve every existing console statement,
   including takeover, serial fallback, and its control
   (`kernel/src/panic.rs:34`; `kernel/src/drivers/console/serial.rs:95`, `:121`).
   A non-console kill-switch can restore main's ordinary blocking `_print`
   and `write_bytes` (`serial.rs:190`, `:265`). Keep newly required log/helper
   gates equally exclusive. Compare saved `.text` bytes under fixed build ID,
   toolchain, profile and feature lists; sizes alone are insufficient. Use the
   same pinned **main plus phase A** baseline for both comparisons, with the
   explicit serial-probe/timing selections matched. The kill-switch removes
   B0's implicit probe enablement; it should not override an explicitly selected
   phase-A probe. “Under 2 KB” is an estimate awaiting measurement, not a result.

7. **FAIL — all requested scenario names exist in the plan, but several do
   not yet discriminate the B0 obligations** (THINK §5).

   The own-lock timeout control and the wedged-AP timeout control are appropriate:
   main blocks at `serial.rs:191` before reaching `panic.rs:57`. Audio after
   initialization and a pre-GS leg are also appropriate. Preserve the console
   scenario, features, verdict and controls (`kernel/Cargo.toml:1572`;
   `kernel/src/test_harness.rs:22874`; `tools/xtask/src/main.rs:7749`).

   * **Wrong-build counterexample:** reusing the existing fb test feature pulls
     in the console (`kernel/Cargo.toml:1572`), so a passing “non-console” test
     could exercise only main's old path. Factor the lock-forgetting hook under
     separate B0 test features and assert the resolved feature closure lacks
     fb-progress-console, including for `audio-hda` (`kernel/Cargo.toml:439`).
   * **Absent-leg counterexample:** phase A's existing absent feature inherits
     `neo-test-serial-probe-hooks`, which includes the console (phase A
     `kernel/Cargo.toml:1089`, `:1094`). Adding a panic there leaves B0 entirely
     untested. Add a genuine non-console absent leg. Its current debugcon copy
     is in the normal `_print` tail (phase A `serial.rs:461`), bypassed by the
     panic early return (`:419`); explicitly preserve panic capture and count
     actual COM1 writes in both acquired and forced panic branches. Define how
     the panic reaches the sink and is read back; item 5 is a prerequisite.
   * **Second-CPU false-pass schedule:** release the shared start flag; schedule
     only CPU 0; it claims, prints, reaches the verdict and exits QEMU before
     CPU 1 attempts its CAS. Exactly one message and a matching PANIC_CPU pass
     without exercising a loser. Require a test-only loser-branch witness before
     winner verdict/exit, with a bounded failure path. A permanently wedged AP
     also proves bypass, not halt-at-next-print: it never attempts another print.
     Add an active-writer/admission witness for item 2 and the NMI seam in item 3.
   * **Early-leg setup:** insert the pre-GS hook after serial initialization and
     SSE enablement but before `arch::init_traps` (`kernel/src/main.rs:618`,
     `:633`, `:640`). Give it an early verdict/debug-exit path that needs no GS,
     allocator or framebuffer; the existing fb verdict does not meet this
     prerequisite (`test_harness.rs:22875`). A separate before-serial-init leg
     should assert zero COM1 writes using a test-only capture channel.

   Require exact marker/message/verdict counts and a successful harness exit,
   retaining the existing BEGIN/single-terminal checks
   (`tools/xtask/src/main.rs:27426`). The audio row establishes serial progress
   in that configuration; it does not itself prove deferred audio records were
   flushed. If that integration is claimed, require its actual flush witness
   after serial progress on the audio branch; current main has no audio flush
   in `kernel/src/panic.rs:46` through `:57`.

8. **FAIL — consultation present; accepted limits and discriminator need
   revision before adding the new bank entry** (THINK §3).
   Checked CP-2 (`docs/concurrency-pitfalls.md:204`), CP-37 (`:1405`), CP-51
   (`:2714`), CP-3 (`:256`), CP-44 (`:1975`) and CP-10 (`:433`). The serial
   self-reentry fix, explicit IF-off UART cost, CPUID identity and READY
   Release/Acquire publication are useful. CP-37 is an analogy here: ordinary
   main serial holders already mask interrupts (`serial.rs:190`, `:250`,
   `:265`); panic/NMI reentry is not literally its preempted IF=1 holder case.
   Add CP-109 (`docs/concurrency-pitfalls.md:4796`), whose non-console exclusion
   B0 specifically changes, retaining the product/test and P11 qualifications.

   The proposed new row is present and is suitably scoped to panic-only forced
   output, but its “at most its in-flight call” claim fails the item-2 schedule,
   and its no-wedge language needs item 5's hardware assumptions. Its wedged-AP
   discriminator has **no competing live writer**, so cannot establish the
   stated live-writer property. Add an active admitted holder, observation of its
   final call, and proof that its next entry takes the halt branch; allow text
   corruption rather than demanding a whole panic line during actual overlap.
   Preserve the wedged-AP leg separately for intact output with a silent holder.
   CP-10's memory-order review must also cover the item-3 publication schedule;
   listing AcqRel/Acquire cannot substitute for that state-transition argument.

**Readiness:** revise the note before BUILD. Resolve the publication/admission
contract, enumerate the non-console panic log dependencies, narrow the UART
progress claim, and make the tests exercise those exact states. The absence gate,
exclusive claims, kill-switch and small panic-only scope can be retained.

Validation: ran the required fetch, dispatch and queue reads, inspected the named
commit and pinned main/dependency sources, compared the note parent's four core
files with fetched main, inspected the locked UART dependency, and consulted the
Intel SDM double-fault entry. RAG health was unavailable; used direct file reads.
Ran the RETURN whitespace and publication-safety checks before commit. Did not
build, run QEMU/hardware/tests, measure `.text`, run a close gate, or reclaim disk.
The note's existing console-test evidence and phase A's reported results are the
authors' evidence, not runs performed for relay 970. Only this RETURN is changed.

Cleanup: removed nothing; no throwaway worktrees/checkouts or build output were created for this relay; pre-existing files were left untouched.

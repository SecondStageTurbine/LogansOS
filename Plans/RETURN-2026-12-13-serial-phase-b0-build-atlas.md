<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 994 — serial phase B0 build

Reviewer: atlas. Date: 2026-12-13. **Overall: FAIL item B10 (missing bank update);
the requested core-code checks pass on inspection. Relay 982's wording point is CLOSED.**
Guest scenarios and controls were not executed in this review.

Read exactly note r4 `38693542260dff49beda9e4d4206147df6f2ca1d` on
`claude/serial-phase-b0-note` and build `8bc46b3471b219a7db8caf6c5f715494d793593e`
on `claude/serial-phase-b0`. Both fetched tips equal the requested commits.
The build is one commit with parent `e3b54eae4f4df65e9a0d36737ca8608a7d8273dd`
(phase A); reviewed that complete range. This RETURN starts from fetched
`origin/main` `ecedee29b1861b6a4f8db4f369fd08dc838060fa`.
`THINK` below means `docs/THINK-2026-12-13-serial-phase-b0.md` at r4;
unqualified code anchors mean the B0 build, and `main:` anchors mean this pinned main.

**A. CLOSED — the live r4 contract now describes the actual sink tail.**
THINK §2.2 part 2 (:117-144), §2.3 (:163-177), and §3's new row (:227)
account for the try-only outer SINK acquire, waiting inner acquire, inline
flush/device I/O and serial diagnostic reentry. Checked these against
main `kernel/src/log/block_sink.rs:547`, :212, :223, :238, :280, :347-348
and `SinkWriter` at :762; the other diagnostic is :176. The UART wrapper
restores the caller's IF; these are tails outside that wrapper, not a claim
that every caller necessarily has IF=1 (main `kernel/src/arch/x86_64/mod.rs:551`).

The old counterexamples are now admitted explicitly: suspend threads A and B
after their UART sections but before their tails, then claim on another CPU;
both frames remain pending on one CPU, independently of interrupt nesting.
Alternatively, fail a normal flush and claim before its degradation print's
gate: that CPU halts holding sink locks with IN_FLUSH set. THINK :125-141
promises neither a CPU-wide tail count nor tail completion, and handles both
retained locks and IN_FLUSH through bounded owner tries/counted staging drops.
Main's implementing bounds are block_sink.rs:563, :567, :585-597, :635, :641;
the UART copy precedes staging at main serial.rs:94/:115. Startup init,
probe/report delivery, terminal raw test escape, and non-transmitting lock
fixtures are listed at THINK :75-90/:146-154. The historical §9 r3 map is
superseded by the explicit r4 text and §10; it is not the current tail contract.

1. **PASS — first statement in every covered IF-off UART section.** Re-ran
   the dedicated-writer search for `SerialPort::new`, SERIAL lock/try-lock,
   COM1 literals and register offsets, then read each enclosing path and its
   cfg. In `kernel/src/drivers/console/serial.rs` the gates are:

   | Entry | Gate | First lock / UART action |
   |---|---|---|
   | `_print`, untimed | :686 | :690 |
   | `_print`, timed | :707 | timestamp :713, lock :714 |
   | `_print_isr` | :806 | :814 |
   | `write_bytes`, untimed | :849 | :853 |
   | `write_bytes`, timed | :869 | timestamp :873, lock :874 |
   | `write_uart_only` | :928 | :932 |
   | `print_stopped` | :57 | presence :62, raw write :68 |
   | `try_read_byte` | :906 | :909 |

   Each gate is inside its `without_interrupts` closure, including the
   stopped-world selection (:669/:796). Timed/untimed branches are exclusive.
   The owner-only raw helper (:236) is a gate target, not another public
   admission path. `print_except_progress` (:754-755) requires console and hence
   is excluded from serial_b0. Init (:291), probe (:380), direct startup
   delivery (:444), and the terminal trap escape
   (`kernel/src/test_harness.rs:11557-11586`) are the stated exceptions;
   lock fixtures (:604/:617/:632) do not transmit. Found no additional
   recurring dedicated COM1 writer. Deliberate broken-control cfgs are
   excluded from this PASS.

2. **PASS — one claim word, one CAS, that same word routes.** PANIC_CPU is
   AtomicU32 at serial.rs:97; `panic_claim` performs the single compare_exchange
   at :127 (AcqRel/Acquire). `gate` loads PANIC_CPU once at :164 (Acquire).
   `kernel/src/panic.rs:50-53` halts a loser before printing. Identity is
   CPUID-only (:106-119), using the validated leaf-B/fallback derivation
   in `kernel/src/drivers/fb/progress_logic.rs:127-132`. READY publishes
   initialization (:313), and FORCED_MARKED suppresses repeated markers
   (:252); neither determines panic routing. PANICKING is console-only
   (:86); ROUTED_LATE (:154/:169) exists only in the intentional NMI control.
   There is no production second-publication window.

3. **PASS — at most one residual UART section per non-owner CPU, without a
   completion promise.** The gates above execute after IF=0. For the nested
   schedule: CPU 1 enters outer `_print`, is interrupted before :682, and the
   nested ISR masks at :802 and reads NO_PANIC at :806. CPU 0 claims. The
   nested section may finish; the resumed outer call masks and halts at :686
   before :690. If the outer gate ran first, IF=0 prevents that maskable
   interrupt admission. No thread switch can happen in the UART section.

   For an NMI inside a non-owner's section, `idt.rs:1426` calls dump, whose
   serial print is :712. A post-claim gate halts before any lock/byte, so
   the interrupted section does not resume. A pre-claim NMI admission is
   itself the sole possible residual section because the handler terminates
   at :1432; if it waits on SERIAL held by the interrupted code, that is
   the stated pre-claim P11 exclusion. A CPU whose earlier section already
   emitted after the claim cannot then have a pre-claim NMI gate. An admitted
   waiter may spin indefinitely. Owner NMI output can interrupt panic text
   and terminate it, as THINK §2.5 says; no intact-text guarantee is inferred.

4. **PASS — sink diagnostics reenter the gate; no other sink/log COM1 path.**
   `kernel/src/log/block_sink.rs:176` and :353 use serial_println!, whose
   expansion reaches `_print` (serial.rs:1117-1132), then the gates above.
   Searched and read `kernel/src/log` for raw ports/SerialPort/COM1 and
   serial calls. `log/mod.rs:12` only forwards ordinary formatting, and
   its panic wrappers (:52/:58) forward to the sink. Thus a degradation
   diagnostic admitted before the claim is that CPU's one residual section;
   one arriving afterward halts while retaining its sink guards/IN_FLUSH.

5. **PASS — UART before sink staging; no unbounded SERIAL/SINK/inner acquire
   on the owner's print path.** `print_panicking` calls uart_panicking at
   serial.rs:561 before staging at :588. The UART helper takes exactly one
   SERIAL.try_lock (:239); failure uses a second raw handle only if READY
   (:247-257). A free lock with None and an uninitialized/absent raw path
   transmit nothing (:241/:261; absent init returns at :297-300).
   `block_sink.rs:593-604` bounds each acquire to 1,000,000 attempts;
   staging counts IN_FLUSH and contention drops at :615-628. Flush skips
   IN_FLUSH and gives up on either held sink lock (:662-672), uncounted.
   A halted CPU retaining those locks therefore cannot prevent the UART copy.
   This is a lock-acquisition guarantee for UART/staging, not a bound on the
   whole panic: UART polling and flush's device I/O (:674/:285-305) retain
   their stated limitations. No audio-deferred flush guarantee is added.

6. **PASS on source — twelve legs and four requested controls discriminate;
   none of the guest runs was performed here.** The twelve independent xtask
   registrations are `tools/xtask/src/main.rs:7775-7871`; scenario cfg names
   are `kernel/src/test_harness.rs:984-1007`. Console combinations fail at
   serial.rs:280-281. Checked the following actual oracles:

   - Holding, audio-holding, early: lock is forgotten at serial.rs:605-606;
     audio requires Running (test_harness.rs:23078-23080); early is after
     SSE/before trap init (`main.rs:631-649`, test_harness.rs:23131).
     Forced-path witness is required (:23234-23241); host demands one marker
     before one banner and whole message (xtask:23671-23711).
   - Before-init and absent: startup skips init (`main.rs:619`); debugcon
     capture is selected at xtask:19376-19383. Both owner write branches
     count at serial.rs:244/:255/:259. The absent premise and sink install
     are test_harness.rs:23082-23087; zero writes/no force and actual sink
     readback are :23308-23336. The early/before-init path does not need GS.
   - Three live-writer legs use separate boots and a single selected entry
     per boot (:22965-22985); verdict requires that entry's halt witness,
     at most one completed post-claim section and stable print count
     (:23251-23271). Memory witnesses carry the bound even if UART text
     interleaves; the host also rejects two visible CPU-1 lines after banner.
   - Nested admission: :22933-22949 forces the nested gate before claim and
     holds until claim. :23279-23289 requires **exactly one** section and
     exactly one outer Print halt. Function-entry control gates
     (serial.rs:659/:791) admit both calls, so the nested section and resumed
     outer section both complete: count two and nested_bound failure;
     :22994 publishes the control's outer-return witness. Zero cannot pass.
   - Wedged-other: lock retention/readiness at :23001-23004; verdict sends
     NMI and requires Print halt witness (:23296-23299). Second-CPU:
     shared GO at :23010/:23121; winner requires loser witness at :23304,
     while host requires one banner and one panic message (:23718-23729).
   - NMI-window: panic.rs:58 runs immediately after claim, with SERIAL held.
     :23153-23161 holds until NMI terminates the run or explicitly fails
     non-delivery; it cannot return and publish the later flag first.
     idt.rs:1429 runs the forced-path verdict (:23169-23181); host requires
     marker before NMI line (xtask:23650-23669).

   The four requested controls are blocking holding, blocking wedged-other
   (both deadlock before the banner), nested function-entry admission (two
   sections), and NMI late routing (NMI dump waits on its own SERIAL before
   ROUTED_LATE can publish). The existing BEGIN/single-terminal/debug-success
   checks remain at xtask:23934-23944. I ran the host transcript mutation test,
   not these timing/interleaving guest tests. The console holding scenario is
   unchanged and was not run either.

7. **PASS — independently byte-identical off modes with matched inputs.**
   `kernel/build.rs:51-60` selects
   serial_b0 only when both console and serial-panic-blocking are absent;
   serial_verdict additionally follows explicit serial-probe. Source review
   finds no B0 runtime path in either off configuration. A phase-A comparison
   using the new kill-switch must first declare the same inert feature in
   phase A's manifest; otherwise its enabled-feature/metadata input differs.

   I rebuilt both commits in the same throwaway worktree, with the pinned
   nightly toolchain and fixed `NEO_BUILD_ID=relay994`. Console used
   `cargo xtask image-kernel-build` on both commits (the complete product
   feature list, dev opt-level 3, one codegen unit, product UB-check policy).
   Non-console used defaults plus audio-hda, dev opt-level 3 and one codegen
   unit, invoking `cargo build -Zjson-target-spec` from kernel/. For the
   matched phase-A kill-switch build the only temporary source-tree edit was
   adding `serial-panic-blocking = []` to its manifest; it was restored.
   Extracted `.text` from saved ELFs with objcopy and compared the bytes:

   | Comparison | Bytes in each | SHA-256 of identical `.text` |
   |---|---:|---|
   | Phase A / B0 console product image | 1,617,797 | `253cce2cd07b9ca6c321ce8238907c7b2426a655967dce83ffedc2c087ccbc4a` |
   | Phase A / B0 audio-hda + serial-panic-blocking | 1,053,141 | `c23a0d80a63e2a77972e6289d0ca41a9e30f6b1876cef54ebb4e9ab44b3f593d` |

   **The metadata attribution is sound as a feature-dependent code-generation
   effect; it does not hide retained B0 code.** It must not be described as
   literally 64 bytes of metadata stored in `.text`: changing enabled features
   changes the crate disambiguator and can affect code layout/inlining and
   instruction bytes. My phase-A audio build without the inert feature had
   the same 1,053,141-byte size but a different hash,
   `63bee4e453d6bcaea4c9bacd0eabb6307e80b5e184190a67ec00ca9c45e2298a`;
   adding only that inert feature reproduced B0-off's exact bytes. This
   independently demonstrates the attribution mechanism and excludes a B0
   code difference for the matched configuration. The seat's particular
   64-byte size difference is its measurement, not reproduced here.

8. **PASS on scope; the estimate was exceeded.** The supplied seat result is
   **+4,352 bytes**, 2,304 above 2 KiB, and must replace the “under 2 KB”
   estimate (THINK :238-239). That estimate is explicitly not a hard ceiling.
   The production additions are claim/identity/gates, raw fallback/marker,
   presence verdict and the inherited panic sink routines. The extensive
   witnesses/hooks are test-feature-only; B0 does not pull in the framebuffer
   console, ring, queue or audio flush. I found no gratuitous production
   subsystem or obvious removable block explaining the overrun. Optional
   outlining of repeated inlined gate/owner paths could trade calls for size;
   that is an optimization experiment, not a demonstrated 2 KiB recovery.
   The disabled leaf-B fallback does redundantly execute CPUID(0) (:112),
   whose result panic_cpu_id ignores, but removing that tiny redundancy
   would not account for the reported excess. See independent measurements below.

   My simpler defaults+audio-hda configuration is not the seat's reported
   size configuration: B0-on measured 1,051,285 bytes, SHA-256
   `03966e5dd23b733ed8990e838a2a040ad32d8323018a4e82fb1540f12831354c`,
   versus phase A's 1,053,141 bytes (a net decrease of 1,856). This does not
   validate or contradict the supplied +4,352 for another configuration.
   Symbol-size inspection showed `_print` grew 870 bytes, the panic handler
   368 and sys_write_impl 316, while unrelated callers shrank through changed
   inlining. Net `.text` deltas therefore include optimizer effects and are
   not a direct sum of newly added source routines.

9. **PASS — ISR restructuring preserves builds without B0.** In
   serial.rs:788-833, owner local/gate/raw branch exist only with serial_b0.
   With it absent, the STOPPED_WORLD early return, one ordinary IF-off
   SERIAL write and one neo-test note_output remain exactly the old flow;
   :832 keeps that note_output when the new else branch is compiled away.
   There is still no sink tail in `_print_isr`. COM1-count feature factoring
   preserves the existing probe-hook closure (`kernel/Cargo.toml:1094`).

10. **FAIL — the promised pitfall-bank update is missing.** The separate
    r4 note has the required consultation table (THINK §3, :218-227) and
    prior-art section (§7, :269-272). Their substantive B0 arguments hold:
    CP-37 is explicitly analogy, CP-10 gives the one-word state proof,
    CP-109 distinguishes product/test/P11, and the new row includes gated
    sink diagnostic reentry and suspended frames. The diff adapts the tree's
    own console UART/sink implementation; no new outside code is apparent.
    Phase A's prior-art pointers/licenses remain at its note :300-307.

    But THINK :229 expressly says the new row is added to the bank with
    the build. The build changes twelve code/config files and **no docs**;
    `docs/concurrency-pitfalls.md` has no B0/UART-race row, and :4804 still
    says non-console builds have no lock-free panic print. The B0 note itself
    is also only on the separate note branch, not in this build's tree.
    Concrete contradictory case: build non-console audio-hda with B0, take
    SERIAL, then panic on that CPU. panic.rs:50 claims and serial.rs:247-257
    emits unlocked output, while the bank still describes that configuration
    as lacking this path. CPU 1's admitted section racing that output is the
    very new accepted hazard absent from the bank. Add the row and update
    CP-109's non-console status/kill-switch qualification. This is the required
    documentation failure, not a demonstrated failure of the core algorithm.

Validation: semantic-search health was unavailable; used direct reads and
exact searches. The focused xtask serial_b0_transcripts test passed. The full
`cargo test -p xtask -p serial-logic-tests -p fb-progress-logic-tests` run passed
298 tests (286 + 2 + 10), with one existing real-QEMU test ignored. No QEMU,
hardware, twelve B0 guest legs, four guest controls, close gate or disk reclaim
was run. Kernel builds and text comparisons are described in B7/B8. The
additional B0 compile of defaults plus audio-hda,serial-timing,serial-stdin,
power-stop-cpus succeeded, checking the optional production writer configurations together.
The supplied +4,352/64-byte figures remain seat-reported. Two preliminary
direct build invocations rejected missing JSON-target/per-kernel build
configuration; the corrected builds used kernel/'s configuration. Only this
RETURN is committed.

Cleanup: after pushing this RETURN, ran cargo clean in `.relay994-review`, removed its eight relay-created log files and the detached worktree, then pruned its registration; no build output was created outside the worker folder, and pre-existing files/worktrees were left untouched.

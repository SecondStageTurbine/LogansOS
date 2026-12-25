<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1059 — OT-134 F0 fatal report

Janus, 2026-12-25. **Not clear to land as F0.** The three discriminators
have sound controls, and the ordinary first-reporter trap/canary routes
improve. Missing fatal-entry coverage, check-before-use races, remaining
framebuffer lock waits, and the unclosed stack account prevent the promised
emergency-report contract from being established.

Reviewed exactly `b80539a9f3d725e30294c578864bab2980736230` on
`claude/ot134-f0-fatal-report`, PR #273. Its merge base with fetched main is
`a2097bb60219a5a0289aad8d22f2a79f8311baa9`; fetched main / RETURN base is
`f085e38f88516f45965c586c3cea4dd7770cab2e`. The kernel and xtask files in
scope are unchanged between those two main commits. All implementation
`file:line` references below mean **the reviewed PR commit**, including
unchanged callees. The relay-1054 reference is
`Plans/RETURN-2026-12-25-ot134-interrupt-stack-design-r3-janus.md`, section 2.

Read the standing dispatch and queue line, the complete implementation diff,
the relevant entry/report/output/flush/exit callees, the three prior Janus
design RETURNs, the design's section 18.2, the pitfall entries, and the
[PR body](https://github.com/SecondStageTurbine/LogansOS/pull/273), fetched
through the GitHub API. Semantic search was unavailable; used direct reads.
No kernel build, QEMU run, ELF section comparison, clippy, host suite or
close gate was run by this review. QEMU was not available on the command
path. All execution results and byte counts attributed to Seat Q below are
**the seat's evidence**, not independently reproduced results. Ran source
and revision checks and `git diff --check` for this documentation change.

## 1. Fatal entries — FAIL for complete coverage

The setter is a global release store at `kernel/src/log/block_sink.rs:683`;
the reader is an acquire load at `:696`. It requires neither GS nor a lock.
The only implementation callers are `kernel/src/arch/x86_64/idt.rs:823`
and `kernel/src/sched/stack_canary.rs:164`.

| Entry | Finding |
|---|---|
| Kernel #DE, #DB, #OF, #BR, #UD, #NM, #NP, #SS, #GP, #MF, #AC, #XF | **Pass for the ordinary kernel-fatal leg.** The entries at `idt.rs:872`, `:877`, `:910`, `:915`, `:920`, `:925`, `:947`, `:952`, `:957`, `:1092`, `:1097`, `:1102` reach `fatal`/`fatal_err`/`fatal_kernel_trap` and `:823` before diagnostic printing. `contain_user_fault` at `:722` only selects a route for CPL0; the CPL3 kill is a different path. |
| #TS | **Pass:** `idt.rs:934` goes directly to the shared setter/report. |
| Unrecoverable kernel #PF | **Pass for the ordinary leg:** `idt.rs:1080` reaches the setter. Earlier observability at `:1056` uses atomics (`kernel/src/observability.rs:407`); it does read GS before the setter. Registered user-copy fixups return and must not poison the flag. Test expectation hooks at `idt.rs:1059` can diverge before this leg. |
| Ordinary #DF | **Pass:** `idt.rs:1163` reaches the setter. |
| Inference-guard #DF | **Fail:** the branch at `idt.rs:1140` panics at `:1142`, or prints at `:1150` and halts/calls its test hook, without ever reaching `:823`. Changing that print's macro does not set the flag. |
| Terminal NMI | **Fail:** `idt.rs:1434` calls ordinary `dump` (`:711`) before halting at `:1440`, with no setter. The shutdown-specific quiet park at `:1433` is a separate terminal leg that intentionally emits no report; it also does not set the flag. |
| Machine check | **Pass for entry ordering:** `idt.rs:1175` immediately routes through the shared setter. This does not resolve later-rung MC stack/GS requirements. |
| Canary, switch check | **Pass for valid check metadata:** `stack_canary.rs:43` → `:110` → `:148` → `:164` precedes its panic at `:166`. Before the setter it reads the emergency top and reconstructs the valid static name; it does not print, allocate, wait for a lock or schedule. The scheduler lock was already held by the interrupted operation. |
| Canary, timer check | **Pass:** `stack_canary.rs:63` reaches that same report/setter, including the `top == 0` fallback at `:119`. Its existing damaged-stack and early-boot limitations remain. |
| Panic itself | **Fail under the checklist's universal fatal-entry contract:** `kernel/src/panic.rs:28` never sets the flag. The PR explicitly preserves ordinary panic flushing. That exception must not include interrupt/IST assertions that F0 is supposed to make safe. |
| Test interception in the shared fatal helper | **Fail for “first thing” in every test kernel:** `idt.rs:812` calls `ring0_fault_reached_halt` before `:823`; the hook prints/passes/exits at `kernel/src/test_harness.rs:15616`. The unrelated GP witness store at `idt.rs:816` is harmless atomic work, but the ring0 hook is not. |

Concrete counterexamples: (a) an inference-guard #DF arrives while an
allocator or block-driver lock is held, with staged sink data and free
sink locks: `:1142` → panic → `panic.rs:72` → `panic_flush` sees false and
enters device I/O/allocation; (b) an NMI interrupts a thread inside the
UART's `SERIAL` critical section before any panic claim: `dump` → `_print`
→ `SERIAL.lock()` at `kernel/src/drivers/console/serial.rs:724` waits on
itself forever; (c) a direct assertion panic in interrupt context while
holding the allocator/driver lock follows the same flush failure as (a);
(d) an armed `ring0_fault_halts` #UD while `SERIAL` is held enters `pass`
and its ordinary print before the setter. These are bypasses in the
reviewed call graph, including pre-existing callees that F0 promises to
make safe. Ordinary #BP is intentionally returning (`idt.rs:898`), not
another terminal entry to mark fatal.

## 2. Runtime cuts and other CPUs — FAIL for the stated complete cut

**Pass, scoped to a reporter that has stored true before entering these
helpers:** `panic_flush` returns at `block_sink.rs:720` before its bounded
lock attempts; `flush` returns at `:830` before `SINK.lock()` / `inner.lock()`
at `:839` / `:841`; `flush_locked` drops staging and returns at `:269` before
the device route at `:298`. Dropping staging supplies room to `append`'s
retry loop (`:226`), so an observed true does not create a full-buffer loop.
`print_panicking` stages through `StageOnly`, with bounded sink-lock tries
at `:630` / `:637`, and never invokes `append`/flush. These bounded tries
can drop the durable copy; they cannot become an unbounded lock wait.

The three relevant static routes have these actual restrictions:

| Static route | Runtime result |
|---|---|
| Panic → `panic_flush` → `flush_locked` | Cut for a marked first reporter. An ordinary panic or the inference-DF bypass in item 1 is not marked. |
| `_print` → `write_fmt` → `append` → `flush_locked` | First-reporter product panic routing, or test `_print`'s true check at `serial.rs:698`, avoids the normal writer. A peer already beyond routing can still reach it. `flush_locked` only prevents I/O if it observes true before proceeding. |
| Test exit → `scenario::phase` / `log::flush` → `flush_locked` | The sink part is cut for an exit entered after the local setter. The earlier phase drawing is not cut; see item 4. A peer flush already admitted is not protected against later waits. |

**Counterexample A, new I/O after the flag:** CPU B is in `flush_locked`,
loads false at `block_sink.rs:269`, then pauses. CPU A stores true and
starts its fatal report. B resumes at `:296` / `:298`, allocates at `:460`
and starts block I/O at `:468` / `:481`. Even if B had already issued its
first payload write when A stored, it can issue further loop writes,
header I/O (`:302`, `:388`) and device flush (`:305`) afterward. Acquire/
release visibility does not revoke a previously admitted operation. The
test counter at `:274` counts admissions, not individual requests; an
admission counted before the test baseline can issue requests afterward
without changing that count during the report.

**Counterexample B, lock wait after the flag:** B passes `flush`'s false
test at `:830` and the `IN_FLUSH` test at `:833`, then pauses before `:839`.
A holds `SINK`, takes its own fatal trap, sets true, reports and halts
without releasing that interrupted guard. B resumes and waits forever
on `SINK.lock()`. A later check in `flush_locked` cannot rescue a caller
that never acquires the lock. Likewise normal `append` still starts with
`inner.lock()` at `:217`; the global flag is not a general lock-admission
barrier.

**Counterexample C, degradation route:** B finishes `flush_locked` with a
degradation marker, releases its inner guard, and pauses. A sets true.
B enters `write_degradation_marker` from `append` at `:252`, from `flush`
at `:849`, or from `flush_pending` at `:811`: allocation at `:404` and
device write at `:421` have no fatal check. This continuation bypasses
`flush_locked` entirely. Therefore “every route to the device goes through
the new check” is not true for the marker continuation.

The **reporter's** no-block-I/O property can be specified independently
of cancelling peer I/O. The PR must state that scope honestly, or implement
and test the stronger global cutoff the relay asks about. Another atomic
load alone does not prove an instantaneous global cutoff. No new allocator
or scheduler call is apparent on the known marked output path; an entire
graph proof remains open under item 5.

## 3. Serial and screen, including a second fault — partial PASS, overall FAIL

For an initialized working UART with the independent old-behaviour switches
off, a **line actually submitted to `print_fatal`** does not wait for
`SERIAL`: `serial.rs:599` → `:554`; console builds use `try_lock` at `:569`
and an unlocked port at `:582`, and B0 uses `:241` / `:253`. This is the
intended CP-125 trade. Checked all three ownership cases:

- Trapped thread holds `SERIAL`: try fails, raw handle writes the report.
  Its interrupted line stays incomplete; the fatal line is attempted.
- Another CPU holds `SERIAL`: same fallback; its live bytes can interleave
  with the fatal line. Garbling is allowed, and no software serial-lock
  ownership cycle is introduced.
- Same CPU is interrupted mid-print while holding `SERIAL`: the fallback
  writes without waiting for that suspended print. This matters for NMI
  and faults even though the normal UART section masks ordinary interrupts.

The UART still polls its own transmit readiness; this is not a promise for
broken hardware. Before initialization the route can discard bytes
(`serial.rs:263` / `:587`), an existing unusable-output exception.
`serial-panic-blocking` deliberately removes B0, and with no progress console
`print_fatal` falls back to `_print` at `:603`; that independent kill switch
cannot be included in a non-waiting success claim.

**Second CPU's fatal line can be lost completely.** A marks fatal and wins
the panic claim. B then takes #UD/#MC, marks fatal and calls `panic!` at
`idt.rs:828`. B loses `panic_takeover` and halts at `panic.rs:37`, or loses
`panic_claim` and halts at `:53`, before submitting its trap message. This
is the pre-existing first-panic-only policy, not a serial deadlock; it
nevertheless fails the requested no-lost-report condition for B. The
global fatal flag has no per-CPU reporting ownership and does not change
that policy. Test print-first paths do not claim and can interleave multiple
reporters instead. Either preserve a minimal non-waiting secondary-fault
record or explicitly resolve this contract exception before calling it F0.

**Screen delivery is weaker than UART delivery.** `print_fatal` calls the
ordinary progress writer without takeover: it returns if inactive or owned
by another panic (`kernel/src/drivers/fb/progress.rs:246`, `:250`), drops
the text when `CONSOLE.try_lock()` fails (`:253`), and can drop glyphs when
the framebuffer try fails (`:289`, `:316`; `fb/mod.rs:245`). Thus a test
fatal interrupting its own screen print can get UART output but lose the
screen line; a usable screen with its lock held is exactly the emergency
case, not automatically broken hardware. On a screen-only target that is
complete loss. Product first-panic takeover tries to restore delivery,
but retains the following unbounded lock acquisition.

**Concrete product deadlock involving a second fatal CPU:** B enters
`progress::write_fmt`, observes no panic at `:250`, and pauses before
`:253`. A takes a fatal trap, sets true, wins `panic_takeover` at `:147`,
and passes its lock checks/force-unlock work at `:155` / `:162`. B now
acquires `CONSOLE` at `:253`, after A's last unlock check but before A's
`CONSOLE.lock()` at `:167`. B faults while retaining that guard; B's panic
loses the claim and halts, retaining it forever. A waits forever at `:167`.
The bounded polling and force-unlock earlier in takeover do not bound this
later lock. This is an inherited reachable report callee, so F0's new
“waits for no lock” assertion cannot exempt it. Remove waiting acquisitions
from the emergency route and cover late admission plus second fault.

## 4. Test exit and evidence — sink PASS, full exit FAIL

**Pass for its sink calls after a local marker:** `debug_exit` at
`kernel/src/test_harness.rs:47951` calls `scenario::phase` at `:47956` /
`:47958`, and then `log::flush` at `:47960`. `kernel/src/scenario/mod.rs:10`
also flushes. All reach `block_sink.rs:830` and return before the waiting
sink locks or device write. This repairs the held-SINK control's failure.

**Fail for the whole exit being free of lock waits:** before that flush,
`scenario/mod.rs:9` calls `phase_indicator::set_phase`. At
`kernel/src/scenario/phase_indicator.rs:19` it calls `fb::dimensions`,
whose `FB.lock()` is at `kernel/src/drivers/fb/mod.rs:326`; later drawing
also uses `FB.lock()` (`:371`). Concrete input: a print-first test kernel
takes #UD/#PF while holding `FB`; it marks fatal, attempts its trap and
FAIL lines, then `debug_exit` enters phase drawing and waits on its own
interrupted `FB` guard. No panic takeover ran on this leg. The same issue
affects `fatal_report_printed`'s phase call at `test_harness.rs:15773`,
before its PASS line. Skip or provide non-waiting phase drawing in fatal
mode too. Product panic also retains framebuffer locking after reporting
(`panic.rs:82`), and item 3 shows why takeover alone is not a proof.

**Evidence question, scoped pass:** the new prints synchronously format and
write their UART bytes before returning; the flag does not introduce an
asynchronous software serial queue. Skipping a block-log flush does not
itself allow this reporting CPU to overtake its own UART writes. The runner
requires success exit at `tools/xtask/src/main.rs:24679`, BEGIN and exactly
one terminal frame at `:28517` / `:28524`, and terminal PASS at `:28532`.
An omitted FAIL followed by failure exit, or an omitted PASS, cannot pass
that check. This is not a physical UART-transmitter-empty fence or an
all-CPU reporting join; a concurrent reporter can be cut off by VM exit,
and item 3's secondary panic is already lost before exit. I found no
new single-reporter false-pass caused solely by skipping the disk flush.
The durable copy is deliberately forfeited. Add transcript assertions for
the promised trap/evidence lines: the holding-serial hook's “printed” field
at `test_harness.rs:15775` only proves its two print calls returned; the
new scenarios have no dedicated host check that both lines arrived.

## 5. Stack account — OPEN / blocking F0 acceptance

**A measurement plus an honest unbounded result is not enough to land F0
under relay 1054.** It is useful evidence to retain. The seat's 2,688 /
3,088 / 2,720-byte observations, and 7,768-byte / 14-frame static walk,
are explicitly not upper bounds. The unresolved formatter transfers and
panic cycle prevent the required comparison with the 20,480-byte capacity
(`kernel/src/arch/x86_64/gdt.rs:20`, `:93`, `:101`). This is a missing
acceptance proof, not a claim that a demonstrated run exceeded capacity.

Concrete uncovered execution: `FatalTrap::fmt` at `idt.rs:749` invokes
formatting at `:760`; the report invokes that through `panic.rs:67` and
`serial.rs:574` / `:583`. The seat's graph leaves formatter/vtable targets
unresolved there. A bound on only the enumerated successors cannot bound
that actual formatted execution. Likewise an overflow panic from a report
callee goes back through the panic handler: its bounded terminal prefix
must be accounted even if claim failure stops the second report. Runtime
branch pruning needs an invariant and the correct pre-branch stack charge;
an early return does not automatically erase a callee's prologue frame.

The fill-scan at `test_harness.rs:15736` measures bytes changed, not stack
reservation; bytes coincidentally equal to the fill and untouched reserved
slots are not a frame account. The scan in `:15763` / `:15798` also precedes
the subsequent verdict printing and exit callees. A passing sample cannot
bound those future calls, other vectors, other formatting values, builds,
or nesting. Replacing a #UD hardware frame with a #DF frame is not the
entire accounting problem.

Minimum acceptable evidence before declaring this rung F0:

- A finite closed graph for **every advertised emergency entry**, product
  and applicable test builds, to terminal halt/exit, with indirect call/drop
  targets resolved or justified by explicit reviewed invariants. No silent
  pruning of the bypasses in item 1, phase drawing or remaining sink edges.
- Built-code frame/reservation maxima plus hardware frames (#DF includes
  48 bytes), alignment, shim saves/pushes/calls (`idt.rs:145`), bridge copies,
  any cookie reservation, classifier, formatting/output and test suffixes.
  Deal explicitly with the recursive panic terminal prefix. Show the total
  fits the fresh 20 KiB stack for the specified code generations/features.
- A reproducible account/checker invocation on pinned artifacts that fails
  on an unresolved target/cycle or excess total. Preserve held-lock/no-write
  witnesses and controls; add the uncovered entry/peer/phase cases above.
  Charge any already-live prefix for a partly consumed stack, or retain the
  stated limitation rather than promising arbitrary-stack recovery.

A dedicated report without `core::fmt`, using fixed strings and bounded
integer/hex emitters and no ordinary-panic flush/phase tail, is the most
direct way to close this graph. I require the **closed account first**;
removing `core::fmt` is not a mathematical requirement if every one of its
actual indirect targets, recursion bounds and emitted frames can instead
be soundly resolved. The PR's present stated unresolved graph does not do
that. Splitting off a useful partial repair would require an explicit
scope/acceptance decision; it must not clear dependent rungs as F0.

## 6. Kill switch — source PASS; binary equality is seat evidence

Checked `fatal-report-flushes` at `kernel/Cargo.toml:831` and every affected
product site. With it on, the setter/skips compile out (`idt.rs:822`,
`stack_canary.rs:163`, `block_sink.rs:268`, `:719`, `:829`), and
`fatal_println!` returns to `serial_println!` (`serial.rs:1215`). The
new harness/scheduler hooks and counter are scenario-gated. This restores
the reviewed product routing by inspection.

Seat Q reports byte-identical `.text` (1,639,925 B), `.rodata` (198,064 B)
and `.got` (312 B), with a fixed build ID, against `a2097bb60` plus the
one-line feature declaration on both sides. The `.data` source-location
differences are explicitly disclosed, so this is not whole-ELF equality.
I did not independently compare those sections: **verification note/open
independent reproduction, not a fabricated binary pass or a demonstrated
failure**. The current main source equivalence in scope makes the stated
baseline relevant to this review.

## 7. Three scenarios and controls — PASS by source for the stated reasons

All three execute on an owned thread stack, disable interrupts and retain
`SERIAL` before `ud2` (`test_harness.rs:15689`, `:15695`, `:15696`, `:15716`).
The two storage cases install a real sink and stage data before recording
their baseline (`:15651`); the storage disk is requested by xtask's scenario
handling. The scenarios are registered at `tools/xtask/src/main.rs:9448`.

| Scenario | Normal assertion and why its control fails |
|---|---|
| `fatal_report_holding_serial` | The two trap calls at `idt.rs:832` / `:833` reach `fatal_report_printed` and its verdict (`test_harness.rs:15756`). With `fatal-report-flushes`, the macro becomes ordinary serial printing and no fatal flag is set: the first trap line reaches `SERIAL.lock()` with the never-released guard held. **Timeout is the expected failure**, before the verdict. |
| `fatal_report_no_flush` | `idt.rs:784` selects product panic-first order; `panic_failed` calls the special verdict at `test_harness.rs:7526`. It requires one skipped panic flush, no increase in flush admissions and a nonzero sub-20-KiB sample (`:15799`). The control still has B0/console panic UART routing, so it can report despite held `SERIAL`; it restores `panic_flush`, whose free sink locks and staged bytes allow `flush_locked` through `:274`. **One admission and skipped=0 fail the assertion**, consistent with the seat's `flushes=1` observation. This is a flush-admission counter, not a count of physical block operations. |
| `fatal_report_holding_sink` | The additional never-released `SINK` guard is taken at `test_harness.rs:15698` / `block_sink.rs:690`. Normal panic output's bounded try gives up the sink copy; the marker skips panic/exit flushes. In the control `panic_flush`'s bounded `SINK` try gives up, so it need not write at all; skipped=0 prints the FAIL verdict at `:15809`, then `debug_exit` → phase → `log::flush` waits at `block_sink.rs:839`. **Timeout at the exit's sink flush**, rather than panic output or the panic flush, is the expected reason. |

Seat Q reports all three normal passes and exactly those three control
failures, with the third control printing its skipped=0 verdict first.
These controls genuinely discriminate their intended single-reporter
failure modes. They do not exercise a peer already beyond the flag check,
an inference-DF/NMI bypass, the framebuffer wait, second-fatal reporting,
or prove a static stack bound. No runtime reproduction is claimed here.

## 8. Pitfall consult and governance statement — table present, claims FAIL / statement missing

**Presence pass:** the PR body has a concurrency-pitfall table and a
no-borrowed-code prior-art statement referring to the reviewed design.
Checked CP-2/3, CP-37, CP-44, CP-71 and CP-125 against
`docs/concurrency-pitfalls.md:206`, `:258`, `:1407`, `:1977`, `:3434`,
`:5078`. This satisfies the applicable consultation's presence requirement
(`CLAUDE.md:1054`, `:1150`); another external-code survey is not needed to
justify these small changes to existing mechanisms.

**Claims fail in scope:** CP-37/71 are guarded for the marked reporter's
serial/sink calls, not all fatal entries or every peer flush. Counterexamples
are items 1–4, including the existing console and phase-lock waits. CP-2/3's
“starts no device request” statement also needs the entry and peer scope
corrections. CP-125 accurately acknowledges unlocked interleaving, but its
old bounded-one-residual-section policy is not the same as test fatal
printing that claims nothing. CP-44's global setter is GS-independent;
that says nothing about earlier PF observability or later test phase
overlay GS access (`fb/mod.rs:305`). The table should distinguish these
facts rather than certify the entire emergency chain from the flag alone.

**Governance lock-isolation statement: fail/paperwork missing.** The body
does not explicitly state that the added fatal-report path acquires no
AI-governance lock (`INFLIGHT`, `RECENCY`, `ARENA`, reservation, `TABLE`).
“No new lock” is not that statement. The isolation vocabulary is defined at
`CLAUDE.md:885`; the relay explicitly requests the statement even though
this is core fatal handling rather than a new connectivity driver. Source
inspection finds no newly introduced acquisition of those locks: the new
setter is atomic and output uses existing console/UART/sink machinery.
The interrupted code may already hold governance or driver locks, which
is why the report must not re-enter them through a flush. Concrete document
check: read the current body's How, pitfall, Prior art and Was anything
weakened sections; none contains the requested isolation assertion. Add it
with its inspected call-path scope; do not claim normal subsystem service
continues after this intentionally terminal kernel report.

## What remains

**Not clear to land as F0.** Mark every included fatal report before its
side effects, including inference-DF, terminal NMI, relevant direct panic
and test interceptions; resolve the peer-I/O cutoff claim and its marker
continuations; remove emergency console/phase lock waits and resolve
secondary-fault evidence loss; supply the closed 20 KiB account and
corresponding uncovered-case witnesses; correct the pitfall claims and
add the explicit governance lock-isolation statement. Retain the three
existing tests/controls and the kill-switch equality evidence.

Cleanup: no throwaway checkout/worktree, build output or temporary file was created; nothing required removal.

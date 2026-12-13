<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 949 — serial print ring r3

Reviewer: atlas. Date: 2026-12-13. **Overall: OPEN; revise before BUILD.**

Read exactly `115b2ab78e12ae76c0b694ae13ff8377c4609741` on
`claude/serial-print-ring-think`, including its one-commit full rewrite and section 16.
Read relay 912's RETURN and its relay 902 predecessor on main. Main references below
are pinned to `65564a1593a1fb480ba07a4aa3a792440e598a31`, the fetched main from which
this RETURN branch starts. `THINK` below means
`docs/THINK-2026-12-13-serial-print-ring.md` at the reviewed commit. Source references
describe current code to replace, not enforcement of an implementation that does not
exist yet. CLOSED means the design obligation is answered, not that a test passed.

The single UART lock closes the activation race. Format-before-lock, whole borrowed
records, wire-byte accounting, explicit terminal phases, and the timing handshake are
substantial improvements. The main blockers are healthy contention being called
`wedged`, long IF-off work returning through back-pressure, an undefined maximum UART
hold, panic ownership gaps, and closure rules that disagree with the matcher.

## Relay 912 disposition

| Item | Verdict | r3 section and current main anchor | Result |
|---|---|---|---|
| 1. Cost/probe/report | OPEN dependency; phase-B split is sound | THINK §§1,3,14 step 0,16; `kernel/src/drivers/console/serial.rs:71`, `:202`, `:205` | Cost remains a derivation. Phase A must land first; main still initializes COM1 unconditionally and has no stored probe result. See F. |
| 2. Activation/IRQ budget | CLOSED for the handoff and IRQ contract | THINK §§4–6; `kernel/src/drivers/console/serial.rs:190`, `:250`, `:285` | One owner lock, mode recheck, tick-triggered transition, separate boot routing, and shared ISR/recheck budget answer the old race. See A; bounded-progress claims are separately open in B. |
| 3. Formatting/whole records | OPEN, with the original ring-formatting and split-user defects closed | THINK §§4,5,10; `kernel/src/drivers/console/serial.rs:194`, `:220`, `:252`, `:264` | The ring contract is coherent for ordinary inputs; universal format-once/rollback and Sync equivalence conflict, and the fixed cut-marker allowance is insufficient for all counts. See C and F. |
| 4. Terminal ownership/phases/seal | OPEN | THINK §§8.1–8.7; `kernel/src/drivers/console/serial.rs:46`, `:92`, `:125`, `:147`, `:244`, `:264` | The acquired takeover and nested-Draining rules improve r2, but no valid longest-hold bound exists; same-owner Claimed and cross-CPU panic cases remain. See D. |
| 5. Marker reserve | OPEN, old repeated-reserve exhaustion closed | THINK §9; `kernel/src/drivers/console/serial.rs:177`, `:264` | One queued marker prevents unbounded marker occupancy. Its promised placement conflicts with deferred deltas while that marker is queued. See E. |
| 6. Off/Sync equivalence | OPEN, reopened by this rewrite | THINK §§4,5,10; `kernel/src/drivers/console/serial.rs:190`, `:194`, `:267` | Off-mode preservation is a valid proposed check. Runtime Sync cannot simultaneously retain legacy whole formatting and apply the universal cut/error rules. See F. |
| 7. Timing witness | CLOSED as a proposed discriminator | THINK §11; `kernel/src/drivers/console/serial.rs:190`, `:194`, `:250` | Per-round acknowledgment and before/after tick samples close both relay-912 counterexamples. No timing result was run here. See E. |
| 8. Evidence/completeness | OPEN | THINK §§5,8.4,8.6,11; `kernel/src/drivers/console/serial.rs:191`, `:251`, `:266` | Required closure and truncation controls are good additions. Healthy contention can still lose PASS; repeated seals and omitted loss classes defeat the stated general rule. See B and E. |
| 9. Pitfall claims | OPEN | THINK §12; `kernel/src/drivers/console/serial.rs:79`, `:190`, `:250`, `:265` | Rows exist, but CP-2/3, CP-105/109, emergency ownership, and partial-record claims need the qualifications below. See G. |
| 10. Prior art | CLOSED | THINK §13; `kernel/src/drivers/console/serial.rs:17`, `:194`, `:268` | Pins/licenses/dates and the distinctions between synchronous consoles, rings and tty TX remain present. Checked against the earlier findings, with fresh spot checks below. |
| 11. Five decisions | CLOSED as design choices | THINK §15; `kernel/src/drivers/console/serial.rs:17`, `:202`, `:205` | Keep 16 KiB initially, separate accounting, 38400, independent mirror policy, separate crate migration. These choices do not establish the disputed progress bounds. |

## A. One UART owner and activation — CLOSED

THINK §5:156–177 replaces main's `SERIAL` owner
(`kernel/src/drivers/console/serial.rs:25`) with `UART` in both modes. The following
ordinary interleavings are safe under the stated IRQ-safe locks and mode recheck:

* CPU 1 owns UART in Sync and is writing A. CPU 0's second tick cannot acquire UART,
  so it leaves the mode alone. A finishes; a later tick acquires UART and switches.
  No byte of A is pending in a legacy software writer after the store.
* CPU 1 samples Sync, then CPU 0 switches while holding UART. CPU 1 subsequently
  acquires UART, rechecks, releases, and commits A exactly once through RING. It
  must not also execute its stale Sync branch. There is no old/new owner overlap.
* A maskable interrupt during formatting can commit its own complete record before
  the interrupted outer call. That is allowed call ordering. An interrupt cannot
  enter while the same CPU holds an IRQ-safe UART or RING guard. An interrupt in
  the gap after a stale mode sample follows the same recheck rule. NMI and faults
  are not masked by this argument; D covers them.

The order promised is lock/commit order, not invocation-start order across CPUs.
A partially shifted legacy byte also precedes new FIFO bytes on the same UART;
activation must not reset/reinitialize the FIFO. Whole-record publication and the
saved partial-send offset at §4:125–138 preserve ring record order under normal
ownership. There is no duplicate publication in this switch protocol.

The present-UART prerequisite is §3. With no two BSP ticks the mode stays Sync.
Routing before AP startup is distinct from this later store. §6:218–236 specifies
one IIR read, unused causes disabled, at most 16 wire bytes including recheck,
clear/recheck/set, and a tick backstop; `serial-stdin` remains tick-only. Preserve
main's RX serialization at `kernel/src/drivers/console/serial.rs:284–291` too.
All main write entry points, including `print_except_progress` at `:213` and
`_print_isr` at `:244`, need this same backend; renaming only `_print` is insufficient.

## B. Back-pressure — OPEN: bounded polling is not bounded latency or losslessness

THINK §5:190–211 explicitly restores synchronous wire-time payment in the producer.
Both locks are IRQ-safe (§4:140). Thus **yes**, filling the ring reintroduces a long
interrupts-off, UART-lock-held stretch in the print path, including in an interrupt
handler or while its caller holds another kernel lock. This is the cost currently
incurred at `kernel/src/drivers/console/serial.rs:190–196`, `:250–254`, and `:265–271`.
The design improves the unsaturated case; it does not remove that worst case.

**Healthy two-CPU loss schedule:** fill near the class ceiling. CPU A acquires UART
to free space, and must finish a 512-wire-byte record before advancing tail. At
38400 baud this is about 133 ms of wire work, less initial FIFO headroom, still far
above 5 ms. CPU B needs space and starts its `BP_WAIT` while A is near the beginning
of that record. At 5 ms B drops its whole record as `wedged`. A continues normally
and eventually releases. No UART or CPU was wedged. A 4096-wire-byte record costs
about 1.07 s. An oversized synchronous writer gives the same counterexample without
any uncertainty about whether back-pressure releases between records. This directly
reopens item 8's ordinary PASS/INFO loss, despite §5:209–211's claim.

`BP_WAIT` bounds acquisition, not the holder's work. A capped wait per byte cannot
make a many-byte hold fit inside a 5 ms competing acquisition budget. The 16 µs
RING acquisition timeout likewise does not prove its owner faulted: a running owner
can lose CPU time to a virtual-machine pause, or a spinner can lose acquisition
repeatedly to other short holders. These are counted contention losses, not evidence
of a wedged CPU.

**Unbounded retry/work schedule:** B needs a large slot. A holds UART and frees one
small record; producer C commits another small record under RING before A's next
space check. Repeat while the UART makes progress. No rule reserves freed capacity
for B, captures a finite drain target, or bounds this repeat. Even if A exits its
drain loop, §5 steps 4–5 release UART before the new commit: another producer can
take that space and force another full retry. The user path's instruction to
"drain the backlog" also needs a captured finite head, not chase-until-empty while
other CPUs keep appending. Per-byte caps do not bound these loops.

**Deadlock assessment:** a UART-only drainer that takes only RING, performs raw
port I/O, and uses an interrupt-independent deadline needs no completion interrupt
or scheduler service. The specified UART → RING order, with producers releasing
RING first, has no inherent ABBA cycle. A producer holding an unrelated lock L
does not introduce a cycle unless the drainer takes L. Keep formatting, sink,
mirror, allocation and external callbacks out of that drainer. For example,
A holds L and waits for UART, while B holds UART and calls a sink/mirror routine
needing L: that would deadlock without bounds and still lose evidence with bounds.
Main feeds its sink/mirror only after dropping SERIAL (`serial.rs:202–205`), and
the sink uses try-lock (`kernel/src/log/block_sink.rs:523–549`); preserve this
separation. Calling the drainer from an ordinary ISR is therefore not intrinsically
a deadlock, but can stall IRQ service for wire time. NMI/exception self-ownership
is a different problem, covered below.

**What loss looks like:** the rejected record never enters the ring; atomic
record/byte counters survive, a later marker describes it, and seal reports totals.
That cannot recover a missing PASS. If the owner never releases and no terminal
path runs, neither the pending marker nor the counter is guaranteed to reach the
wire; the observer sees a prefix then silence. A forced terminal path attempts an
unreliable marker, but a dead transmitter cannot guarantee readable output.

Required revision: state an explicit overload/latency contract. If lossless under
healthy UART progress is retained, provide finite drain targets, fair admission or
capacity reservation, and a hold/acquisition protocol whose actual maximums agree.
If brief producer latency is the requirement, choose a declared bounded-loss policy
or a different scheduling/storage arrangement. Merely increasing BP_WAIT moves the
stall. Add paced, full-ring tests while holding a caller lock and from an ISR, plus
a healthy long-holder/competing-PASS case; the quiet 80-byte timing test cannot prove
these overload claims.

## C. Records — original ring fixes CLOSED; remaining contract OPEN

THINK §4:80–138 now makes each UART record one print call, not a multi-call logical
line. A counting formatter completes before the UART/ring commit; overflow is cut,
and an error after byte 600 publishes no outer UART record. A nested print during
Display can publish its own record first; outer rollback cannot undo that separate
call. Keeping partial-send state with UART and publishing head only after the copy
fix the former partial-publication/oversized streaming issue.

The borrowed `write_bytes` slice stays valid for the whole operation. Up to 4096
input bytes normally form one record; the later wire-size rule sends even a smaller
BS/DEL-heavy call synchronously if expansion exceeds 4096 wire bytes. That exception
preserves whole-call output but should be stated beside the input-size promise.
Above 4096 input bytes the design drains then writes the entire slice under UART.
There is no busy-lock raw interleaving fallback except explicitly unreliable terminal
takeover. Main's `serial.rs:264–271` already serializes a whole supplied slice.

Do not generalize this to one whole SYS_WRITE syscall: main copies in 256-byte
chunks (`kernel/src/arch/x86_64/syscall.rs:1733`, `:7408–7420`) and invokes
`write_bytes` separately for each. Those chunks may interleave today. No user-pointer
lifetime extension is needed for the current stack-copy caller. The public serial
slice API and the proposed 5000-byte test still have no declared upper size bound.

Two remaining contradictions need resolution:

1. **Scope of formatting/rollback.** §4 says format once and no Display under any
   lock, but §§5/10 call Sync today's legacy body, which formats under SERIAL
   (`serial.rs:191–194`). §10 leaves sink and mirror feeds as today; `_print`
   passes the original `fmt::Arguments` again at `:202–205`. The sink formats under
   its guard (`kernel/src/log/block_sink.rs:547–556`). A formatter that produces a
   prefix then errors can therefore still partially publish to another recipient;
   a side-effecting formatter can run more than once. Restrict these promises
   explicitly to the ring-mode UART record, or route already formatted bytes to
   recipients and specify their distinct failures. Do not carry a universal
   format-once/rollback statement with unchanged feeds. F gives the Sync input.
2. **Cut marker bound.** §4:89 reserves 24 bytes. ` [serial cut 1000000000]\n`
   requires 25 bytes, while a 20-digit count needs 35. A counting formatter producing
   1,000,000,488 bytes leaves 488 prefix bytes and a 1,000,000,000-byte dropped count:
   the promised record is 513 bytes. This is a specification counterexample, not
   an executed workload. Choose a count width and saturation rule, reserve its
   actual maximum encoding, and test decimal-width boundaries. No arbitrary input
   length limit currently justifies 24.

Formatting outside the serial locks also does not imply IF=1: the caller may be
an ISR or already hold another IRQ-safe lock. A maliciously slow or recursive
Display has no execution/stack bound merely because its output buffer is fixed.
That is a limit of the contract, not a newly demonstrated UART-lock cycle.

## D. Panic and terminal paths — OPEN

The following parts close specific r2 holes: §8.2 lists legacy, user, back-pressure,
push, tick, IRQ and critical writers and checks TERMINAL after UART acquisition.
An acquired takeover waits out the old holder and prevents later nonowner writes.
An in-flight RING copy beyond captured H cannot later push through UART. A forced
takeover abandons rather than reads unowned consumer data and declares unreliable.
Wire-byte storage makes the 16 KiB terminal backlog estimate consistent with
BS/DEL expansion. §8.5 specifies an abandonment marker, direct emergency output,
seal, halt, and no return to an interrupted Draining frame. Seal includes TEMT
before exit, S5, each reset action and final halt. These are useful design rules.

**The takeover bound is not established.** §8.3:312–317 calls 12,288 wire bytes
the longest user hold. §4 allows arbitrarily larger slices, plus prior backlog.
A 16 KiB input slice consisting of BS expands to 49,152 wire bytes before adding
the backlog: about 12.8 s at healthy baud and about 25.6 s at the stated per-byte
cap. A 6.4 s takeover deadline falsely forces against that live holder. Sync is
either arbitrary legacy Display or conflicts with §4's fixed record; neither
interpretation supplies the stated longest call. B's continually refilled drain
is another missing total bound. Define an independent numeric emergency deadline
and honestly classify expiry, or establish a genuine finite hold/revocation bound
for every path. Give a pre-calibration iteration fallback too: only RING currently
states that fallback, yet early Sync panics can happen before a TSC rate is known.

Concrete panic contexts and their outcomes under the written design:

| Context/schedule | Outcome and required correction |
|---|---|
| CPU A panics while formatting, before any serial lock or terminal claim | Serial takeover can work if A is the first owner and the emergency emitter does not invoke the offending formatter again. A fixed emergency header before formatting panic detail would give evidence if detail formatting faults. |
| CPU A panics while its ordinary print owns UART; no prior terminal owner | The interrupted guard cannot release. §8.3 waits the entire TAKEOVER_WAIT on its own lock, then forces and abandons. This is not an immediate nonblocking panic print, and the timeout has no established bound above. Add ownership tracking safe without GS and an immediate same-owner emergency transition, or explicitly accept a fixed short deadline. Preserve main's nonwaiting panic behavior (`serial.rs:79–110`), exercised at `:125–131` and `:147–165`. This does not yet satisfy the audio lane's requirement. |
| CPU B panics while CPU A owns UART, with TERMINAL empty | B can acquire after a finite A hold, or force and mark unreliable on an independent deadline. A may continue writing after a forced takeover: a readable marker/panic is best effort, not guaranteed. All later acquisitions must reject the claim. |
| CPU A claims Exit/Power; CPU B then panics | §8.3:295–296 explicitly halts B without printing or recording its panic. A may seal a successful Exit with all loss counters zero. The panic message is lost even with a healthy UART. Require a cross-CPU emergency notification/failure counter visible to the owner and checker, or explicitly withdraw the guarantee that panic evidence survives. This is not merely two panics racing; an ordinary exit can suppress the first panic. |
| A owns terminal state and UART in Draining; an NMI or fatal exception interrupts A | §8.5's nonreacquiring abandonment path is coherent on paper and must never return. But ordinary panic integration needs to precede the existing framebuffer refusal: `kernel/src/panic.rs:34–38` halts a second panic, and `kernel/src/drivers/fb/progress.rs:137–142` rejects even the same CPU. An outer panic that already took the screen and then faults during its serial drain can otherwise halt before the proposed nested serial marker. Specify the ordering between these two ownership protocols. |
| A has CASed Claimed and acquired UART, but faults before storing Draining; or faults while freezing RING | §8.3 has no same-owner Claimed transition. The interrupted frame can hold either lock. Re-entering the ordinary sequence waits for its own guard; simply idempotently skipping it may emit without established ownership. Define this state, including each lock-acquisition boundary, and inject faults there. The absence of a rule prevents a no-silent-hang proof. |
| NMI/#DF interrupts a normal UART or RING holder | IRQ masking does not help. With no prior claim this reaches the self-held-lock case; a #DF may run on a separate IST stack but still has the same CPU identity. Main NMI prints via `dump` at `kernel/src/arch/x86_64/idt.rs:1426`; `dump` prints at `:712`, and #DF starts at `:1112`. Route fatal diagnostics before ordinary serial locking, including test-build trap output at `:826–827`, and give #DF/early-entry paths explicit bounded primitives. |
| Fault/NMI during Emitting or Sealed | §8.3 replaces the kind and goes to Emit, but no bound on recursively faulting panic formatting is specified. Re-sealing also creates another closing line. Use a fixed minimal last-resort writer and define whether the earlier seal is superseded; repeated failure on the #DF stack can end in the explicitly acknowledged no-fence triple fault. |

A panic on a different CPU is not generally lost just because that CPU is not the
UART lock holder; it is lost by rule when a different CPU already owns TERMINAL.
Likewise a same-CPU lock panic is not proven to spin forever if an independent
finite deadline is implemented. The design presently fails to specify that bound,
and main's existing recursive-panic screen gate supplies a concrete silent-halt
integration case. Distinguish these from an inaccessible UART, unrecoverable stack
or triple fault, where serial delivery cannot be guaranteed by any fence.

The summary claim in §8:252–253 that no other writer reaches UART after claim is
too strong: even the acquired case permits an old holder's remaining bounded work
between claim and takeover; forced takeover explicitly permits continuing overlap.
State exclusivity from successful acquisition, not from the CAS.

## E. Markers, timing and completeness

**Marker reserve: old exhaustion CLOSED, placement OPEN.** §9:417–428 limits the
ring to one queued marker, retains subsequent deltas in atomics, and lets the
consumer emit after flood-then-silence. This prevents r2's repeated marker records
from consuming the reserve. But §9:429's exact placement cannot hold:

1. Marker M1 is queued; accepted record A follows it. UART remains busy elsewhere.
2. A large new record cannot fit and times out, creating drop D2 while M1 remains
   queued. There is still space for a smaller record B.
3. B is accepted. M2 cannot be queued because MARKER_QUEUED is still set.
4. M1 eventually drains; M2 reporting D2 is appended after B, rather than before
   the next accepted record B. Moving D2 into already-published M1 would violate
   publication ownership and its claimed position after A.

Either describe markers as delayed aggregate notices, carrying sequence boundaries,
or specify admission that preserves the claimed episode boundary. Do not promise
both exact placement and unrestricted acceptance while deltas wait behind a marker.
Main has no ring marker mechanism (`serial.rs:177–205`, `:264–278`); this is a
design inconsistency, not a reproduced implementation failure.

Encoding note, not a separate fail: the 124-byte maximum marker at §9:403 needs
counter widths and overflow policy. The displayed six-counter format with a newline
is 123 bytes at ten decimal digits each, but 183 at twenty digits, before the
four-byte header. It fits the proposed reserve for 32-bit decimal counts, not
64-bit counts. Per-class expansion may add fields. Specify and test the actual
encoding; atomic counters alone do not define a maximum string length.

**Timing witness CLOSED.** §11:479–503 now requires CPU 1 to wait for CPU 0's
ATTEMPTING acknowledgment before printing under the test lock, rejects insufficient
witnesses, brackets the print with tick timestamps, fails missing samples, and
requires the off control to fail specifically on measured tick gap. This closes
the unscheduled-sampler and empty-inside-tick-set cases from relay 912. Implement
distinct/reset round epochs with appropriate publication ordering, and require
the feature-on timed rounds actually observe Ring mode. Verified TSC-rate rejection
and separate IRQ pacing remain explicit. A quiet 80-byte result establishes only
that workload; add B's saturated cases before applying it to arbitrary lock/ISR
callers. Specify whether the inline push drops UART between each 16-byte load:
§5:179 and its PUSH_BUDGET row otherwise describe different acquisition sizes.

**Completeness OPEN despite the right new intent.** The final line and injected
truncation rules at §11:524–540 are necessary, including debug-success, BEGIN,
exactly one PASS, and scenario tokens. A host kill, unexpected triple fault or
external reset cannot execute a fence; a prefix/partial record/no closure must
remain incomplete even if earlier tokens matched. Every expected-reset and
multi-boot matcher needs its own epoch/cut-point rule; two suite runs alone prove
neither byte preservation nor correct special-path parsing.

Concrete remaining conflicts:

* **Multiple closes:** §8.4:359–360 requires another closing line for every failed
  reset attempt. Main's reset chain really continues (`kernel/src/acpi/power.rs:339`,
  `:376`, `:387`, `:406`), including an explicit neutral-first-step test at `:354`.
  First attempt writes close C1 and returns; second emits diagnostics and C2 then
  resets. §11 requires exactly one final closing line. Counting all closes rejects
  this valid run; choosing the last needs an explicit grammar that rejects a
  truncated later attempt instead of accepting C1. Resolve this with an agreed
  checkpoint/final or epoch protocol, while retaining TEMT before every irreversible
  action. The current text does not fulfill the relay's exactly-one requirement.
* **Unaccounted wire loss:** §8.3:328 writes a byte anyway after its cap and counts
  `stuck`. A transmitter stall during an unasserted diagnostic can lose bytes, then
  recover in time for the complete closing line and matched PASS. §11's enumerated
  zero fields omit `stuck`. Its following "nonzero closing line" prose suggests
  the opposite. Require `stuck=0` explicitly, and mark TEMT timeout unreliable too.
  Do not infer transmitter success just because OUT completed.
* **Format failures:** §4 counts `format_errors` but the closing schema omits it.
  One otherwise unasserted print formats a prefix then returns Error; no record is
  published, yet all closing fields can be zero. Require zero format errors (or an
  exact declared expected loss) when claiming all print-call evidence is complete.
* **Post-snapshot drops:** A snapshots counters for its closing line; B then tries
  to print and increments after_claim before A's irreversible action. The emitted
  line cannot include that later count. A producer paused mid-copy beyond the
  freeze can likewise complete after seal. `inflight=1` makes that latter case
  fail closed, but does not make §8.3:310's exact seal-time accounting possible.
  Define a final admission/accounting boundary, not cumulative counts through
  events that occur after the snapshot.

Retain fault injection for missing closure, truncated final frame and triple fault;
add healthy-contention loss, format error, stuck-byte recovery, TEMT failure, a
late nonowner panic, and reset fallback followed by truncation. Check each deliberate
loss against an exact expected result, not an unrestricted exception to all counters.
Main's PASS-before-exit at `kernel/src/test_harness.rs:45433–45437` and raw exit at
`:45440–45448` are the concrete integration sites; `serial.rs:191`, `:251`, `:266`
are the old UART writes that must enter the new accounting.

## F. Off mode, Sync and phase A

**Off mode:** §10:439–440's unchanged legacy bodies and byte comparison are a useful
regression check. They prove preservation for the selected feature-off build, not
the correctness, latency, panic safety or completeness of the ring build. Compare
against the same post-phase-A baseline and same other features; "today" cannot
silently mean pre-probe main after phase A changes these bodies.

**Reopened Sync item 6:** boot with a present UART but no timer ticks. Format a
513-byte kernel call. Under §4, on-build Sync cuts it and adds a marker; off main
at `serial.rs:194` emits all 513 bytes. Under §§5/10's legacy-body interpretation,
on-build Sync emits it whole and a Display returning Error can leave a prefix on
wire, violating §4's universal no-publication promise. A nested Display printing
under that legacy lock can also self-deadlock. Explicitly scope preformat/cut/error
semantics by mode, or drop the unconditional Sync/off equality claim and test the
documented differences. The exception list currently names only terminal changes.

**Phase A must land first.** §3 correctly makes phase B inert on an absent UART
while preserving sink and mirror feeds. §14 explicitly orders A before B. Current
main `serial.rs:71–76` has no absent-port probe and `_print` feeds recipients at
`:202–205`; there is no enforceable absent-UART result to consume on this base.
An absent boot on this main cannot produce the promised stored report. The old
early-report-loss sequence remains an integration obligation until that dependency
lands: init precedes mirror/sink readiness, and their inactive paths discard writes.

I read phase A's updated note and its as-built appendix at fetched
`d0f15146e`, plus its earlier review RETURN. The appendix reports a separate build
with present/absent delivery counts, an isolated failing control, and feature-off
text equality. These are Seat J's results, not runs reproduced here. The new note
has recipient-specific delivery rather than a single early `_print`; that answers
the phase-B architectural dependency. It does not make that code present on this
main or waive phase A's own review. Keep item 1 OPEN as a landing prerequisite,
not as a demand to duplicate the probe inside phase B.

## G. Pitfall bank and prior art

THINK §12 is present and was checked against `docs/concurrency-pitfalls.md`,
including the CP-2/3, CP-37, CP-69, CP-72/75/76, CP-105, CP-109 and CP-115 entries.
Restate its rows as follows rather than treating capped waits as a universal guard:

| Rows | Assessment against r3 |
|---|---|
| CP-2/3 | UART polling itself needs no serviced interrupt, but back-pressure restores long IF-off holds and retries have no total bound. No serial-owned external callbacks/locks; a caller's existing lock remains held. OPEN B/C. |
| CP-37 | IRQ-safe RING/UART guard ordinary same-CPU maskable interrupts. They do not prevent NMI/fault reentry. CLOSED for ordinary locking, D for exceptions. |
| CP-69 | Second observed BSP tick plus synchronized activation is the correct readiness rule. CLOSED A. |
| CP-72/75 | One IIR read, unused causes disabled, one shared FIFO budget, clear/recheck and counted tick recovery are the stated mitigation. The IRQ model with tick backstop disabled must demonstrate delivery independently. CLOSED design obligation; no IRQ run here. |
| CP-76 | BSP-only boot routing is separate from later mode activation; no implied runtime IOAPIC serialization. CLOSED. |
| CP-105 | Claim before parking avoids later ordinary acquisitions, but a parked holder needs an independently bounded forced path. No consumer reads after forced ownership loss. Conditional mitigation; OPEN D and closing-counter claims. |
| CP-109 | Call terminal entry before all fatal diagnostics, including test trap, NMI, #DF and recursive trap paths. Integrate before the screen's second-panic halt. OPEN D. |
| CP-115 | Tick/THRE drainers are short and nonwaiting. A generic ISR print that hits full-ring back-pressure is not short; do not extend this row to that call. OPEN B for the broader print-path claim. |
| CP-9/11 | Copy then Release head, Acquire head before read; finish record then Release tail, Acquire tail before overwrite. Serialized producer/consumer ownership is sound. Define corresponding ordering for TERMINAL, marker flag and test epochs when implementing. |
| Lock order | UART → RING only is sound. State that freeze releases RING before waiting for UART; otherwise §8's narrative order could accidentally reverse it. No external sink/mirror acquisition under either lock. |
| Partial publication | Normal ring commit and partial-send resume are sound. Truncation marker sizing, formatting scope and forced-overlap exceptions remain C/D. |
| Emergency ownership | Exclusive only after successful takeover, not immediately after claim; forced overlap explicitly unreliable. Same-owner and cross-owner emergencies still OPEN D. |
| Empty ring/IER | Clear/recheck shares budget; KICK/tick provide recovery. The "at worst one tick" wording excludes busy/long holders and a permanently masked timer. |
| Real-UART path | Pacing, handshake, bracketing and controls close the previous witness defect. Add saturated workload coverage before claiming the print path no longer delays interrupts. |

Section 13 retains all eight pinned sources, snapshot dates and licence statements;
comparison with relays 902/912 found the corrections retained. Fresh primary-source
spot checks confirmed the [Linux 8250 capped polling and absent-port rejection](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/tty/serial/8250/8250_port.c),
[Hermit's conditional deferred buffer and unchecked panic guard](https://github.com/hermit-os/kernel/blob/2d4d271db7eb1785efae6ee656f0c947ebf29916/src/console/mod.rs),
and [FreeBSD's synchronous console loop](https://github.com/freebsd/freebsd-src/blob/fc71b89d21ee2ef577faf1854315ed46e490c81a/sys/kern/kern_cons.c).
The other pin/date/licence checks are inherited from the explicitly attributed
earlier primary-source review, not claimed as new upstream verification here.
None of these precedents proves this design's 5 ms losslessness, panic arbitration,
or transcript completeness. No upstream implementation code was copied.

## Work performed

Ran fetch; dispatch/queue and exact-commit/diff reads; prior RETURN reads;
line-numbered inspection of serial, syscall copying, panic/framebuffer ownership,
NMI/fatal/#DF entry, sink locking, exit and reset paths; pitfall-bank comparison;
small wire-time and encoded-marker-length calculations; pinned primary-source HTTP
spot checks. Browser retrieval of those upstream files failed; direct HTTP reads
succeeded. Semantic-search health was unavailable; used direct reads.

Did not run a build, QEMU, hardware measurement, close-gate, model/scenario suite,
or disk reclaim. No implementation exists in the reviewed commit to execute.
The proposed scenarios and phase A's reported runs are not this review's test
results. This RETURN is the only tracked change on the requested branch.

Cleanup: no throwaway checkouts/worktrees or build outputs were created; nothing removed.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1068 — OT-134 F0b design — janus

**Not ready to build against this contract.** The dedicated reporter is the
right separation, but section 22 needs the record, publication, re-entry,
test-verdict and composed-stack contracts below before implementation is
cleared. These are findings against the paper, not claims about unbuilt code.

Reviewed `claude/ot134-interrupt-stack-design`, exactly
`10dce2249..8b9055ca209dae88b132b1c788019509589e78cf`; the fetched tip matched
the named head. Only section 22 is under review; sections 20 and 21 were
read as context. All `NOTE` references below mean
`Plans/NOTE-2026-12-25-ot134-interrupt-stack.md` at that head. Read the
standing dispatch, queue line 1068 and relay-1065 RETURN. This RETURN's
branch starts at `origin/main`, `bad991cba77661c608259a144d46eb2a561e649e`.

For checks against existing behavior, `F0a` references mean exactly
`3b81f3f8e` of `claude/ot134-f0-fatal-report`; `main` references mean the
base above, including PR #271 and PR #265. Checker references mean
`tools/xtask/src/stack_depth.rs` at `7078eac7e2f6e1152b4db146be8fda4432f0b4f9`
of `claude/stack-depth-checker` (PR #275), not a checker already on main.
Semantic search was unavailable; used direct source reads.

## 22.1 — FAIL: the canary payload does not fit as specified

`NOTE:1295`–`:1311` gives a closed kind set, vector/error presence, the
five frame words, CR2, link RIP, a CPU identity independent of GS, fixed
labels and one static name. Those cover the existing ordinary fatal-trap
and inference-guard diagnostics without `Display` or a function pointer.
The static string is data to read, not a call target; spell that distinction
out beside the statement that there is no pointer to follow.

**Concrete missing input:** the canary's value is **128 bits**. F0a
`kernel/src/sched/stack_canary.rs:85` returns `u128`; `:47` and `:72`
carry both halves; `:165`–`:179` prints both and whether detection was at
a switch or in the timer. Section 22.1 instead allocates four `u64` extras
to thread id, floor, index and value. Corrupt only the high 64 bits of a
canary word: that record cannot print the actual damaged value. Switch
and timer detections also become indistinguishable under the one canary
kind unless their site is encoded explicitly.

Specify a fixed canary variant/packing that retains both halves, index,
site, floor and thread id, or enlarge the fixed record. Bounds/top/address
can be derived from valid captured scalars with wrapping arithmetic. Also
give software stops a frame-validity convention: the canary's register-only
transfer has no new five-word CPU frame to copy. Do not fetch one from the
damaged stack. No general register dump is required to preserve the current
reports; it would be additional scope.

## 22.2 — FAIL: publication needs a coherent ready/absent protocol

**Pass in design:** `NOTE:1313`–`:1336` removes formatting, both screen
locks, the progress console/bar and every sink call. A bounded UART poll
with counted drops removes the unbounded THRE wait. Neither output needs
an interrupted lock holder to resume.

**Concrete permitted interleaving:** four separately atomic words are not
one published descriptor. Init writes base, width and height; a fatal
interrupt arrives before pitch is written. The reporter can see a nonzero
base and geometry with pitch zero and draw every row over the first row.
Before any init publication it can instead see all zeroes. The section
does not specify the ready observation or the no-framebuffer branch.

Require geometry first, a release publication of a nonzero base last, and
an acquire load of that base before reading geometry; zero means skip
screen output immediately. An equivalent explicit protocol is fine.
Publish only a validated supported framebuffer and clip every glyph store
to its allocation and band. This can still use four words.

The existing lifetime contract is useful: main
`kernel/src/drivers/fb/mod.rs:157`–`:162` requires the mapping for the
kernel's lifetime, and `:215` is its state installation. There is no
runtime physical-mode replacement in that driver. Make immutability of
the published mapping/geometry an explicit F0b precondition. Changing
console ownership is only a competing drawer. A future real mode change
that unmaps the old base cannot be made safe by this one-shot descriptor;
it needs its own lifetime/publication protocol before being enabled.

**Mid-line race is accepted, not a new blocker:** a normal UART writer
admitted before the claim can finish its one section while the unlocked
owner writes. CP-125 explicitly accepts interleaved/garbled bytes (main
`docs/concurrency-pitfalls.md:5109`–`:5129`); the shared claim does not
revoke that section. A normal screen drawer can likewise overdraw the
band, as the section admits. Replace "the serial copy is the complete
one" at `NOTE:1333` with these actual limits, including bounded-poll drops.

## 22.3 — FAIL: the slot and test halt protocols are not closed

**Pass:** `NOTE:1340`–`:1342` shares the panic ownership word, rather than
creating two competing unlocked owners. Main
`kernel/src/drivers/console/serial.rs:127`–`:130` makes even a same-CPU
second claim fail. Console builds use the corresponding claim in
`kernel/src/drivers/fb/progress.rs:91`; preserve the matching claim/gates
in each feature family. Do not call the screen takeover to obtain it.

**F3a — same-CPU re-entry during publication.** `NOTE:1343`–`:1354`
specifies only payload plus a flag stored last, and says a CPU writes its
slot once. CPU A owns output. CPU B loses, copies half of its #UD record
while its flag is false, then receives a terminal NMI. That entry also
loses and sees the flag false: it writes the same slot and halts. B's
original #UD record never finishes and can be replaced by the NMI record.
A fault during that second copy can leave neither record published. A
per-CPU address alone does not enforce once-only writing.

Define the non-waiting slot state machine, its nested-entry behavior and
which record is retained or explicitly declared incomplete. READY needs
release publication, acquire observation and immutable payload thereafter;
"stored last" alone is not a Rust publication proof. A reader must never
read a slot being written. Maskable interrupts must be off before this
protocol; that does not exclude NMI/#MC re-entry. Do not solve it by a
spin on WRITING. Demonstrate interruption at each publication stage.

**F3b — a losing CPU must not exit the test machine.** `NOTE:1355`–`:1357`
says the last act before halt in a test kernel is the exit-port write.
Read literally with the loser rule, CPU A prints its first line; CPU B
takes an expected #UD, publishes its slot and writes the success exit
port before A's table walks. The VM terminates without the owner's
complete report or second-fatal evidence. Make the exit authority
explicit: remote losers store and halt without an exit write; an owner
that faults needs a separately specified expected-failure exit policy.
Any unexpected reporter fault must fail even if its kind/vector happens
to match an armed primary expectation.

**Late store — PASS as a disclosed limit.** A may scan B's flag in its
second walk, then B publishes and A halts. The bounded delay cannot close
that race. `NOTE:1349` explicitly leaves this record in memory, off wire;
accept that scope, without describing it as guaranteed printed. Specify
whether already printed slots are skipped on the second walk or repeated
with a pass label, so transcript counts have a defined meaning.

**Cycles/halt — PASS for the intended ordinary call graph, not a proof
against repeated hardware entry.** A failed claim must reach a leaf store
and the local halt, never the emitter. A fault in the store itself is not
covered by saying the store is a leaf; define the resident-memory and
nesting assumptions and the incomplete-record outcome above. The proposed
unconditional `cli; hlt; jmp` loop, with no call/stack growth inside and no
edge beyond it, matches checker `:601`–`:621`. The emitted body still has
to meet that shape in each generation. A Rust loop spelling is no proof
of its emitted shape.

**Panic already claimed:** a fatal on another CPU records without output;
the panic owner can print it only if it reaches the walks. A fatal on the
panic owner's own CPU stores and halts that CPU; it cannot resume the
panic to walk anything. An ordinary panic can also stop in its existing
unbounded tail. These limits belong next to `NOTE:1351`'s "not lost".

**PR #271 / PR #265:** retain the existing terminal/unknown-GS entry
actions, independent of the new second-fatal table, unless their removal
is separately proved. Main `kernel/src/log/block_sink.rs:831`–`:885`
records terminal CPUs for staging, with its own overflow policy; it is
not a diagnostic record to reuse or clear. Main
`kernel/src/arch/x86_64/idt.rs:850`, `:854`, `:1168`, `:1228`, `:1491`
and `:1500` show the entry marks and their order. Neither mark needs GS
or a lock. The new path must not undo them or fetch a slot through GS.
An APIC id also is not necessarily a dense array index: document the
supported id domain or a bounded mapping/out-of-domain outcome. That is
an implementation note, not an assertion that an unbuilt array is wrong.

## 22.4 — FAIL: pre-fault expectations cannot replace post-fault evidence

**Pass on entry coverage:** `NOTE:1359`–`:1372` names the shared helper,
both double-fault legs, terminal NMI, canary including its timer-stack
transfer, and later rungs' stops. Ordinary panic retains its formatter,
bounded lock-try flush attempt and unbounded device/tail behavior. Do
not describe that bounded attempt as bounded device completion. Returning
user-copy fixups, ring-3 containment and quiet shutdown NMI parking must
remain distinct from fatal reporting.

**Concrete weakening:** `NOTE:1383`–`:1385` permits reading a counter
needed after the trap into the record **before** the fault. In F0a
`kernel/src/test_harness.rs:16134`–`:16158`, `fatal_report_no_flush`
compares device-flush counts after reporting with the saved before count.
Store the expected kind/vector and the before count; let a regression
perform one device flush during reporting. A verdict based only on the
pre-fault record still says PASS. A before sample cannot detect that
event. Likewise `:16105` measures stack use after report output, and
`:24788` tests that the NMI actually took the forced route after the claim.
Those observations do not exist before the fault.

Keep pre-fault arming, but specify fixed, direct, bounded post-event
observations/predicates where needed, with their calls and frames in the
closed account. Default/unarmed or mismatched traps must fail; matching
kind/vector alone must not certify scenario-specific properties. The
exception valve is acceptable only when it retains the old assertions
and controls and names the excluded scenarios explicitly.

The thirteen call sites are not thirteen interchangeable fatal verdicts:
F0a `kernel/src/test_harness.rs:7766`–`:7830` includes expected PF handling
and returning trace work; `:12220`–`:12278` checks actual GS at trap time;
some syscall probes must fail on a trap rather than reinterpret it as an
expected fatal. List each call site's return/diverge behavior, predicate,
new observer or named exception, and control before conversion. Preserve
the special B0 NMI-window control identified in relay 1065. Rewrite the
host transcript grammar for fixed records without dropping its evidence
before PASS requirement. There is not yet a named exception list in 22.4;
promising one in the PR does not answer whether these cases are weakened.

## 22.5 — FAIL overall; PASS for a single closed chain's proposed gate

`NOTE:1388`–`:1424` correctly requires hardware frame, alignment, reviewed
stub account and every callee through the halt, for gate, product and
relevant test generations. No `--without`, pointer transfers, cycles,
unknown/missing frames, unread code, panic paths or excess may survive.
The per-entry capacity and the explicit interrupted-stack "bytes needed
below RSP, fit not promised" qualification are appropriate. Include
record capture/classification and software-transfer/call/cookie costs,
not just the common output helper; avoid counting hardware costs twice
when the existing shim account already contains them (checker `:202`–`:220`).

**Concrete missing composition:** a terminal NMI owns its fresh stack and
is 13,000 bytes down when the reporter takes #GP, which has no fresh IST
stack. The failed-claim capture/store/halt chain needs another 8,000 bytes
including its hardware/stub costs. Both independent entry bounds pass
20,480, but their simultaneous 21,000 bytes do not. The reporter-fault
case is expressly in scope, not an arbitrary already-overflowed input.
Require the maximum live reporting prefix plus each permitted same-stack
re-entry tail to fit, or specify a safe transfer whose stack ownership
and reuse are separately accounted. State the nesting limit/terminal
fallback. A call graph does not contain the CPU's asynchronous fault edge.

The new mode also must retain the checker's instruction/stack-movement
validation and accepted halt rules. Existing `whole_chain` at checker
`:2566`–`:2596` does not itself collect `function.unread`; ordinary
`bound` does at `:2420`. Therefore merely checking the existing `--chain`
summary's empty lists is insufficient. Section 22.5 already demands the
right rejection; implement that demand explicitly and test it.

**Risk/fallback — PASS as a plan:** compiler-inserted overflow, bounds
and unsafe-precondition edges are real blockers for this gate. Wrapping
operations and masked indices are candidates, not a proof at opt-level 0.
The checker must reject surviving edges, including the record-building,
slot-indexing and test-tail code above the emitters. The small assembly
fallback is acceptable with reviewed emitted accounts and the same gate;
"about sixty lines" is an estimate, not an exemption or proof that only
the primitives will need changes.

## 22.6 — PASS as a design acceptance condition

`NOTE:1426`–`:1431` restores the F0a entry text and compiles out reporter,
table and framebuffer publication. Check product equality against the
exact F0a-bearing baseline for each compared generation, including the
ordinary panic's new walks and the retained terminal/GS marks. Main does
not yet contain F0a, so this is a dependency, not equality evidence now.
No ELF equality or build was run for this paper review.

## 22.7 — FAIL: the eight groups do not cover all claimed failures

Checked all eight groups at `NOTE:1433`–`:1466`:

| Group | Result and checked discriminator/control |
|---|---|
| 1. Existing five F0a scenarios | PASS in intent: retained held-serial, no-flush, held-sink, held-FB and NMI evidence. Preserve the post-report predicates from 22.4 and controls restoring the relevant wait/I/O, since F0a itself already passes these. |
| 2. Product console+FB contention | PASS: product-order completion plus band/UART evidence; F0a kill-switch with a permanently held remote FB lock times out. |
| 3. Remote second fatal | PASS for a store completed before the owner's walk: exact vector/RIP line; walk removed gives a missing-line failure. Does not cover partial publication, same-CPU nesting or late in-memory retention. |
| 4. Reporter faults | FAIL as a slot witness: compile out the store but retain failed-claim halt/expected failure exit; one first line, no restart and the expected exit still satisfy the specified checks. Require evidence of the retained/incomplete slot state, plus the publication-stage re-entry controls and exit authority from 22.3. |
| 5. UART never ready | PASS: forced-not-ready completes with counted drops and independent band evidence; unbounded-poll control times out. Verify pixels or independent screen evidence, not text supposedly sent through the disabled UART. |
| 6. Peer already in sink write | PASS as a limited witness, no peer-progress guarantee. No explicit negative control is named for a reporter accidentally waiting for that peer; hold the peer at a barrier and make an introduced wait time out. |
| 7. Checker gate | FAIL as a complete negative set: the five fixtures omit unread code, although 22.5 explicitly rejects it. Input a known-frame leaf containing an unclassified instruction; it must fail even with no indirect/cycle/no-frame summary. Also test a malformed halt and the composed re-entry budget from 22.5. The real F0a negative is useful. |
| 8. Measurement versus bound | FAIL as a checked discriminator: remove the `measured > bound` rejection and an ordinary below-bound run still passes. No over-bound measurement control is named. Add an intentionally under-reported bound or equivalent injected measurement excess that must fail this comparison. Match measurement and bound to the same entry and stack; the existing NMI scenario does not scan its IST stack. |

Thus the reporter's stored record in group 4, the unread-code rejection
in group 7 and the measurement comparison in group 8 lack discriminating
controls/evidence. Group 6 lacks a named control for its limited local
progress property. Add publication-before-ready/absent-FB witnesses for
22.2, and a panic-owner/remote-fatal case for the new ordinary-panic walk.

## 22.8 — FAIL until the qualifications above are reflected in the table

`NOTE:1468`–`:1479` correctly removes the fatal bar's FB lock and the
UART's unbounded poll, gives the band its overdraw limitation, and keeps
peer I/O/waits, ordinary panic, unusable hardware/stack and failed DF
delivery outside the promise. It does not promise durable storage.

Qualify "Bounded, per entry" with the interrupted-stack residual-space
exception in 22.5 and the composed re-entry requirement. Qualify the
second-fatal row with the slot policy and in-memory/off-wire distinction.
**Counterexample to an unconditional reading:** B publishes just after
A's second scan; or the panic owner faults itself and halts before any
walk. The record is not printed. These are accepted limits when stated,
not grounds for a stronger "second report is never lost" claim.

## 22.9 — PASS dependencies/invariant; FAIL required prior-art evidence

`NOTE:1481`–`:1493` names F0a and PR #275 plus the new bound mode as
dependencies, the full-alone gate and the cross-family canary review.
Neither F0a nor PR #275 is on this fetched main; do not start the dependent
rungs until their stated landing gates are met. No additional kernel rung
is required to design this reporter. The named invariant, "a fatal entry
reaches no panic and no pointer call," and its guard are appropriate,
subject to 22.5. That guard does not itself prove no GS reads, correct
publication or no lock waits; those need the source/state review above.
No governance lock is introduced by the proposed primitives.

The pitfall section is present: CP-125, CP-44, CP-37 and CP-71. Its
CP-125 shorthand must retain the already admitted writer exception,
rather than claim that sharing a word serializes every UART byte.

**Prior-art input that fails the standing-dispatch requirement:**
`NOTE:1494`–`:1496` contains a future instruction to read Linux NMI
console/second-oops handling and FreeBSD stopped-scheduler panic handling;
it supplies no sources/revisions, licences or read dates for those
reporter-specific claims. Earlier interrupt-stack research is not evidence
that these new reporter paths were consulted. Supply that table and say
precisely what principle is adopted before build clearance. No external
source consultation or licence verification is claimed by this RETURN.

## 22.10 — PASS: decisions on the four open questions

1. **Yes — ordinary panic also walks the table.** Put bounded walks after
   its primary lines and before any flush/bar/test exit can prevent them;
   preserve the same-owner-fatal and late-store limits and kill-switch it.
2. **Yes — hook conversion belongs in F0b.** Test-kernel closure is part
   of F0b; preserve post-event predicates and name retained exceptions.
3. **Yes — accept the assembly fallback in advance.** Its actual code,
   accounts and all callers still require the same review and bound gate.
4. **Yes — use the top rows for the band.** Define its clipped geometry
   for small screens; publishing no framebuffer skips it without waiting.

## Relay-1065 carry-forward cross-check and disposition

| Work assigned to F0b in my relay-1065 RETURN | Answer in section 22 |
|---|---|
| Dedicated reporter, no `fmt`, fixed strings and bounded hex | 22.1–22.2 answer it; fix the canary payload and descriptor publication. |
| Own claim/halt, bypass panic/flush/phase/bar | 22.3–22.4 answer it; define loser/re-entry state and exit authority. |
| Per-CPU non-waiting second-fatal record | 22.3 answers it in outline; publication/re-entry policy is not yet sufficient. |
| Closed account including hardware, alignment, assembly/cookies, every entry/generation; reject unresolved/cyclic/excess chains | 22.5 answers the ordinary graph; add the live-prefix plus re-entry account and full checker validation. |
| Retain held-lock/no-write witnesses; add peer/second-fault witnesses | 22.7 names them; 22.4's pre-sampling weakens existing evidence and several new controls are missing. |

Ran fetch, exact-revision/diff/source reads, symbol searches, RETURN scope
and whitespace checks. No kernel changes, build, QEMU, host tests,
stack-depth execution, ELF equality comparison, close gate or disk reclaim
were run. Section 22 is explicitly unbuilt; this review claims no runtime
or numerical bound result, independently or from Seat Q.

**Must change first:** preserve the complete canary diagnostic; specify
coherent framebuffer publication; close nested slot publication and test
exit authority; retain post-event test predicates with a per-hook exception
inventory; compose same-stack reporter re-entry into the bound; add the
missing discriminators and reporter prior-art table. Then re-review F0b.

Cleanup: no throwaway checkout/worktree, temporary file or build output was created for this relay; nothing required removal; pre-existing work was left alone.

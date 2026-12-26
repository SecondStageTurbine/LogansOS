<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1070 — OT-134 F0b design re-check — janus

**NOT READY to build: items 3 and 6 remain open.** The original publication,
record, observer and composed-budget omissions are substantially answered.
The newly selected CPU lookup needs an early-boot contract, and group 9
needs a control whose failure follows from its stated observations.

Reviewed Seat Q's `claude/ot134-interrupt-stack-design`, exactly
`8b9055ca2..1bc6e87c724481d2358cf6568f9d1d432a458075`; the fetched branch
tip matched that head. Read section 22 in full, its 22.11 mapping, the
20.1 changes and section 21 for context, and relay 1068's RETURN. `NOTE`
below means `Plans/NOTE-2026-12-25-ot134-interrupt-stack.md` at that head;
line numbers refer to that revision. Supporting `F0a` source references
mean `78ff94666`, the exact revision named by NOTE:1311. This RETURN starts
from `origin/main` at `f2cd1fd09014a9cf613e0da80907a22bc81a98a9`.

## 1. Canary record — CLOSED

Checked NOTE:1334–1354 against F0a's
`kernel/src/sched/stack_canary.rs:31`–`:100`. `extra[0]` and `extra[1]` retain both
64-bit halves; the floor and thread id occupy the remaining two words;
`detail` carries switch/timer site and damaged-word index. The name remains
static byte data, not a call target. The emitter derives the top and
damaged address with wrapping arithmetic. A high-half-only corruption
therefore survives capture, and switch/timer reports remain distinguishable.
Software stops explicitly clear `FRAME`, zero its words, omit their output
and fetch nothing from the abandoned stack. This closes the missing-data
and fictitious-frame findings.

## 2. Framebuffer publication — CLOSED

NOTE:1371–1389 specifies validated geometry first, release publication of
the nonzero base last, acquire observation of the base first, and immediate
screen omission for zero. An interrupt after any geometry store but before
the base store sees absent, rather than a partially published descriptor.
Glyph writes are clipped to the band, width, pitch and height. Mapping and
geometry immutability is an explicit precondition; console ownership changes
are competing drawing, while an actual mode replacement requires another
lifetime/publication protocol. F0a `kernel/src/drivers/fb/mod.rs:157`–`:162`
supports the lifetime premise. NOTE:1391–1397 now admits bounded-poll byte
loss, the already-admitted UART writer and screen overdraw. The protocol
closes item 2; its negative witness is still open under item 6.

## 3. Slot, nested publication and exit authority — OPEN

**The original slot/exit defects are closed by the stated protocol.**
NOTE:1418–1459 gives `EMPTY -> WRITING -> READY`, a release READY store,
acquire reads and immutable READY payload. I checked every listed stage:
before the reservation, the nested record wins and the first is explicitly
lost; during copying, the outer payload remains incomplete and unread;
after READY, the first payload remains intact with a nested summary; another
entry during the nested path takes the minimal halt. No path spins on
WRITING. NOTE:1461–1474 defines print-once walks, late in-memory/off-wire
records and the ordinary panic's limits. NOTE:1480–1495 reserves verdict
exit writes to the owner after the walks, gives an owner-side reporter
fault its distinct non-success code with slot-state bits, and prohibits a
remote loser or its nested entry from ending the test. Resident storage and
the unsurvived minimal-tail fault are expressly assumptions.

**Remaining defect: the chosen lookup is not safe throughout the entry's
boot lifetime.** NOTE:1413–1416 now names
`apic::cpu_from_own_lapic_id()` and promises that an unregistered CPU counts
UNRECORDED and halts. That helper first reads the local APIC register and
only then searches the registration table (F0a
`kernel/src/arch/x86_64/apic.rs:252`–`:260`). Its xAPIC path uses
`APIC_BASE_PHYS`, initially zero (`:52`); `reg_ptr` asserts that it is
nonzero (`:467`–`:480`). NOTE does not establish that precondition before
all fatal entries.

**Concrete input:** inject `#UD` on the BSP after `mm::init` returns but
before the early framebuffer initialization at F0a
`kernel/src/main.rs:840`. Traps were installed at `:735`; BSP APIC init is
only at `:904`. With debug assertions, the proposed slot lookup reaches
the `apic: local APIC base not initialized` panic before returning None.
Without them, it reads a direct-map address derived from physical zero,
not the LAPIC ID register. Neither is the stated no-slot outcome. This
is a consequence of the newly specified lookup, not a claim about F0b
code already existing.

**Must change:** specify a bounded, GS-free CPU/slot lookup that does not
access an uninitialized LAPIC, with an explicit early/unregistered-CPU
outcome and its depth/exit handling. For example, use a checked CPUID-based
identity and the registration table, with a separately defined early
outcome. Reconcile that outcome with group 9's pre-publication UART report
promise. The closed-chain gate must cover the lookup too; merely making
the current helper unconditional does not remove its initialization
precondition or panic edge.

## 4. Post-event predicates and thirteen-hook inventory — CLOSED

NOTE:1513–1532 separates arming from bounded direct observations after
output. Device-flush delta, actual report-stack scan, forced-owner route,
inference guard/high-water evidence and band pixels are all post-event;
unarmed/mismatched traps fail. This detects the original example of an
extra device flush during reporting instead of certifying its before count.

Cross-checked the thirteen entries at NOTE:1534–1555 against F0a
`kernel/src/arch/x86_64/idt.rs`: the shared helper's four hooks/store;
GP/PF/DF syscall probes; PF handling; inference overflow; the two MSI depth
hooks; and the two NMI hooks. The return/diverge distinctions are retained,
the MSI pair is explicitly not fatal, and the GP framebuffer test is openly
re-specified while the ordinary-panic screen test stays. The former panic
no-flush verdict gets both flush and stack observations. NOTE:1557–1565
names the CP-47/48 exceptions and expected-PF handler paths, keeps their
assertions/controls outside the closed claim, and retains transcript
evidence before verdict. The B0 NMI-window waiting-print control remains
explicit at NOTE:1551.

## 5. Per-stack composed bound — CLOSED as a design gate

NOTE:1569–1618 includes capture/classification, hardware frame, alignment,
reviewed stub account once, and all reporter/test-tail frames. The owner
bound `P(E)` conservatively bounds every live owner prefix; adding the
worst same-stack nested tail `T1` and minimal tail `T2` therefore covers
the original 13,000 + 8,000 counterexample and rejects it against 20,480.
The table is per entry, stack and generation, with `3 P` as a conservative
fallback. Same-stack IST reset discards the non-resuming outer frames;
different-stack IST is separately accounted. Interrupted-stack residual
space and an interrupted ordinary panic are explicitly not promised.

The new mode explicitly collects every reached function's unread code,
retains instruction/stack-movement validation, and rejects pointer calls,
cycles, absent frames, panic paths, malformed halts and composed excess.
That answers the old `whole_chain` omission; it is not evidence the new
mode has been implemented. Assembly fallback has no exemption.

Implementation note: NOTE:1476 says jump back to `hlt`, but the current
`ends_in_a_halt_loop` requires a `cli` inside the backward-edge span
(`tools/xtask/src/stack_depth.rs:608`–`:620` on this main). Use the accepted
emitted loop, e.g. branch back through `cli`; the authoritative accepted-
shape requirement at NOTE:1615 already prevents the literal rejected
spelling from passing. This is not a reason to relax the checker.

## 6. Discriminators — OPEN for group 9

| Group | Result and checked property/control |
|---|---|
| 4 | CLOSED: NOTE:1657–1670 checks reporter-fault exit state as well as non-restart; removing the store leaves EMPTY, removing the depth test restarts output. Three loser publication stages check nested replacement, incomplete state and retained first payload. The old flag-only protocol fails the incomplete-state expectation. Giving the remote loser exit authority cuts the required owner transcript short. |
| 6 | CLOSED: NOTE:1674–1676 holds the peer inside its sink write; reintroducing the reporter's lock wait times out. This proves local completion, not peer progress. |
| 7 | CLOSED: NOTE:1677–1684 now includes unread-but-known-frame code, malformed halts and individually-fitting/composed-overflow fixtures, alongside pointer/cycle/panic/missing-frame/excess cases and the real F0a negative. Each must fail the relevant gate. |
| 8 | CLOSED: NOTE:1685–1690 matches entry and stack, including the NMI's actual stack, and injects a bound below the measured use. Removing the comparison makes that required failure disappear. |
| 9 | OPEN: NOTE:1691–1695 names base-first/pitch-last plus `BandPixels`, but the correct unpublished cases require zero screen stores. The control can satisfy that same observation. See the concrete execution below. |
| 10 | CLOSED: NOTE:1696–1698 requires a remote fatal line after the ordinary panic's primary output; compiling out the panic walks removes that required line. |

**Group 9 counterexample:** use a valid large framebuffer; in the control,
store base and width/height, interrupt before storing pitch (still zero).
The reporter consumes the premature nonzero base, but retains 22.2's glyph
clipping: `x + 4 <= pitch` is false for every in-range byte offset, so it
makes zero glyph stores. UART output completes. Both observations specified
for the correct mid-publication run hold despite the broken publication.
A BandPixels check requiring glyphs would fail the correct absent run too;
the control needs an explicitly different, justified observation to resolve
that contradiction.

**Must change:** make the paired control observe descriptor consumption
before readiness (for example, a bounded test witness that geometry was
read while publication is incomplete), or select an interrupted partial
descriptor that deterministically causes a forbidden screen store under
the retained clipping rules. State the baseline/control assertions and
require the runner to reject the broken protocol. Keep the pre-init,
mid-publication and too-small-mode positive cases.

## 7. Prior-art table — CLOSED

NOTE:1733–1764 supplies source repositories and file lists, full revisions,
licences and a shared explicit 2026-12-25 UTC read date for all six rows:
Linux, FreeBSD, seL4, Hermit, Redox and Theseus. The adopted principles are
one compare-exchange owner, bounded UART wait, later fatal doing less,
last-resort takeover accepting garble, and Rust-side lock bypass. The
seL4/Redox/Theseus rows explicitly adopt nothing; Linux/FreeBSD exclusions
are stated alongside what is taken. Hermit's idea is identified again in
the survey result. **No row reads as adoption beyond principle; none asks
to copy or vendor code.** File-level Linux licensing and the reachability
limits of the reading are distinguished, including the CP-125 citation
correction and the inferred Redox mirror.

I independently fetched one listed source file and licence evidence at
each pinned revision, supporting those licence labels and the sampled
panic/printing descriptions. This was a spot-check, not a repetition of
the seat's entire survey, commit-date/liveness checks or its claimed read
history. Source URLs are reconstructible from the repository, full SHA
and file columns in NOTE:1739–1746.

## Disposition and verification

**Must change first:** close the early CPU/slot-lookup contract in item 3
and the non-discriminating group 9 control in item 6. Items 1, 2, 4, 5
and 7 are closed at paper level. No request to change the adopted reporter
architecture, ordinary-panic scope or accepted off-wire limitations.

Ran fetch, exact-revision `git show`/diff/source reads, hook enumeration,
and pinned upstream source/licence fetches. Semantic search was unavailable;
used direct reads. The web reader could not retrieve the three initial
raw-source URLs; direct HTTPS fetches subsequently succeeded. No build,
QEMU, kernel scenario, checker fixture, ELF equality check or close gate
was run: this relay is paper only, and all proposed test outcomes above
are analysis of the contract, not measured F0b results.

Cleanup: removed nothing; created no throwaway checkout/worktree, downloaded file or build output.

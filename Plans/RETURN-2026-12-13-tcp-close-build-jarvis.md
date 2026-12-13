<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 874 — TCP close build — FAIL

Reviewed `backup/tcp-close-fin-build` at exactly `8412d15e8`, range
`1240b32ca..8412d15e8`, including the design's build notes (§9). References below
are to that head. K1 is the prerequisite, not a change being re-reviewed here.
The open design question about a remote peer cheaply filling TIME-WAIT is outside
this review and was not reopened.

The blocking defect is on the ordinary explicit-close path: it can reserve two
orphan slots for one socket and return only one. There are also TIME-WAIT reuse
and reset-format defects, insufficient tick work bounds, and proof gaps.

## 1. Pure table and all close paths — FAIL

The pure table itself passes: `kernel/src/net/tcp_close_logic.rs:49,66` implements
the design rows, and `tools/action-logic-tests/src/lib.rs:848` checks each row
(including each member of the grouped closing-state rows); `:887` checks failed
reservations. The kernel uses that function under `tx` then `inner`
(`kernel/src/net/tcp.rs:628`). Revoke retains the reset policy through
`kernel/src/sched/process.rs:2106,2322` and `kernel/src/net/tcp.rs:1192`.
Exit and kill reach `Detached::close_net` at `process.rs:5302,6744`, which runs the
same last-handle release at `:2295`. The hand-off at `tcp.rs:529,538,1154` adds no
waiter: only send/shutdown use the existing yielding acquisition.

**Failure: an explicit close invokes the policy twice.**
`kernel/src/arch/x86_64/syscall.rs:7051` calls `close_handle`;
`kernel/src/sched/process.rs:3667` calls `Detached::into_handles`, whose release at
`:2056,2064` runs `release_net`. For a last handle on a clean ESTABLISHED socket,
that reserves a slot, sends FIN and enters FIN-WAIT-1. The syscall then calls
`close_connection` again at `syscall.rs:7065`. The second decision reserves
another slot at `tcp.rs:633` and overwrites the already-true orphan flag at
`:648`. With two free slots and no peer reply between calls, the counter advances
twice for one socket. Completion releases once. This is a sequential input, not
an unlikely SMP race. If only one slot was free, the second call instead resets
the socket whose FIN was just sent.

With multiple handles, `syscall.rs:7060` explicitly closes the object before the
last handle goes; the build can therefore mark a still-handled socket as an
orphan, and later release can reserve again. The design's “last handle” premise
does not describe this syscall. Fix admission to be idempotent and reconcile the
real explicit-close semantics; the drain-only scenario does not exercise them.

## 2. Atomic cap and exactly-once orphan release — FAIL

Admission is atomic and bounded at 64: `tcp_close_logic.rs:102` uses conditional
`fetch_update`, called before committing the FIN at `tcp.rs:633`; a failed
reservation chooses reset/delete (`tcp_close_logic.rs:79`, `tcp.rs:635`). The
contended host test at `action-logic-tests/src/lib.rs:917` passed.

For **one successful reservation**, the release primitive is sound:
`tcp.rs:672` swaps the flag to false before decrementing. Exchange completion
uses `:1875,1881,1891,688`; peer RST uses `:1715,1718,1723`; post-close data uses
`:1743,1750` and the reset's `finish_served` at `:606`; deadline uses `:575,606`.
I traced all six pairs:

| Racing ends | Count/removal reasoning for one reservation |
|---|---|
| Completion / peer RST | `inner` orders terminal state changes; both cleanup callers use the same flag swap. Identity-checked removal is repeatable. |
| Completion / data reset | Data can sample FIN-WAIT, release `inner`, then request reset after completion; both cleanups still decrement only once, though a late reset can be queued. |
| Completion / deadline | The pending expiry rechecks state under `inner`; TIME-WAIT/CLOSED makes it a no-op. If expiry wins, receive sees CLOSED and expiry finishes removal/release. |
| Peer RST / data reset | RST sets CLOSED and invokes cleanup; an already-requested reset can also finish, but only one swap succeeds. |
| Peer RST / deadline | RST first makes expiry a no-op; expiry first retains its finish operation even if peer-RST cleanup releases first. |
| Data reset / deadline | `tx` serializes serving; pending kind 3 outranks kind 2. Sequential cleanup operations share the one successful swap. |

These paths do not provide two decrements for the two reservations in item 1.
After that ordinary close, any of the four ends leaves a counter reservation
with no live orphan to expire. Thus the cap is atomically enforced on a leaking
count, not an accurate live-orphan count. The boolean cannot represent the two
admissions. No host test exercises release or these end-pair interleavings.

## 3. Deadline, tick context, bounds and completion race — FAIL

The pending-kind mechanism and terminal-state race check pass:
`tcp.rs:1593` acquires `tx` by try-lock, `:1599` checks the deadline, and `:1602`
sets `PENDING_EXPIRE` while holding it. `TxGuard::drop` at `:1154` serves the
request through the K1 hand-off. `:576` checks the state under `inner` before
taking the queues. Completion first yields a no-op expiry; expiry first closes
under the same state lock. The production timer is thread context, IF off,
without a governance lock (`kernel/src/net/periodic.rs:108,118`); the release
callback masks interrupts (`process.rs:2310`). The feature requires the timer
and K1 (`kernel/Cargo.toml:310`).

**Work is bounded by socket visits, not by work per tick.** The rotating snapshot
visits at most 64 sockets (`tcp.rs:1586,1625`), but each invokes
`retransmit_due` (`:1604,1917`), which scans every queued segment and clones every
due payload. At expiry, `take_closed` (`:580,959`) transfers the entire retained
queue and `finish_served` drops it at `:620` during the same IF-off tick. Input:
a connection with many unacknowledged sends closes; its next due retransmit
copies all of them, and its eventual deadline frees all of them in one tick.
There is no segment/byte/free budget, and the window has no fixed design ceiling
(`docs/THINK-2026-12-07-tcp-close-fin.md:115`). Keeping these queues as orphans
makes this relevant to the new deadline path. `TICK_BUDGET` alone does not prove
the design's bounded-work claim. Timer service can also be deferred by skipped
`tx` locks and the rotating cursor; 60 ticks is an eligibility deadline.

The expiry transition and completion cannot both release one flag twice, but
expiry's later TIME-WAIT installation is not atomic with retirement: item 4.

## 4. TIME-WAIT duration, cap, input and tuple reuse — FAIL

The nominal duration is 60 clock ticks (`tcp.rs:128,2120`), with production ticks
one second apart (`periodic.rs:81,110`). Insertion holds the table lock while
checking the 1024 cap; an existing tuple can refresh, and a new tuple at the cap
is skipped and counted (`tcp.rs:2107,2112,2113`). The FIN rule repeats the saved
ACK and restarts the timer (`:2143,2145,2150`); ordinary other input is dropped.
The rule runs before connection lookup (`:1360`). Actual deletion can lag the
nominal expiry because reaping visits only one table round (`:1567`).

Two correctness failures:

1. **The rule can intercept a new connection.** `insert_connection` checks only
   `CONNECTIONS`, not `TIME_WAITS` (`tcp.rs:1249`). An active dial using a reused
   ephemeral tuple can therefore install and send its SYN during the old
   TIME-WAIT (`kernel/src/net/happy_eyeballs.rs:152,165,168`); its SYN-ACK is
   dropped by the old entry, its peer RST is dropped, and its peer FIN gets the
   old entry's ACK. The allocator wraps without checking TIME-WAIT (`tcp.rs:1397`).
   There is also a retirement race without allocator wrap: expiry removes old
   A at `:610`, another CPU receives a SYN and installs B on that tuple, then A
   inserts its TIME-WAIT at `:615`. B's handshake ACK is now dropped by A's rule.
   Identity-checking A's removal does not protect the later tuple-only insert.
   Tuple admission and the retirement-to-TIME-WAIT transition need a coordinated
   exclusion rule, covering active and passive opens.
2. **A refused bare SYN gets an unusable reset.** `:2155` calls `enqueue_reset`,
   which emits flags RST alone (`:2184`) even for a SYN without ACK. For a SYN at
   sequence S, the ACK field contains S+1 but its ACK flag is clear. A conforming
   peer in SYN-SENT ignores this reset, so the intended refusal becomes a
   timeout. The response needs the appropriate RST|ACK form. This follows
   [RFC 9293 §§3.10.7.1 and 3.10.7.3](https://www.rfc-editor.org/rfc/rfc9293.html#section-3.10.7.1),
   checked directly for this review. The helper predates this build; its new
   TIME-WAIT use inherits the defect. The scenario checks only the word `rst`.

The pure input rule also treats SYN|ACK as “other” (`tcp_close_logic.rs:141`),
not as a refused SYN. That does not admit a passive connection, but should be
stated if “a SYN” in the promised rule is intended to include that flag combination.
No conclusion here concerns the excluded remote-fill design question.

## 5. FIN sequence number, retransmission and send ordering — PASS

`tcp.rs:940` is the shared FIN constructor: it records FIN|ACK in `unacked`,
advances `snd_nxt` by exactly one with wrapping arithmetic, and records its
retransmit deadline. Both shutdown (`:931`) and graceful close (`:654`) use it;
closing-state rows send no second FIN (`tcp_close_logic.rs:91`). Retransmission
preserves sequence, flags and payload (`tcp.rs:1917`), under tick's `tx`.
Send holds `tx` throughout prepare and enqueue (`:750,807`); graceful close holds
it through state change and FIN enqueue (`:555,556,657`). A sender first queues
its data before close's FIN, whose sequence covers those bytes. Close first
moves out of ESTABLISHED, so a later sender fails the state check (`:757`). The
hand-off reacquisition gap can admit another sender before the close commits,
but that sender still queues before the FIN. No new data can be prepared after
the FIN. C3 checks the sequential numbering, not the racing case (item 7).

## 6. Feature-off close and TIME-WAIT — PASS for this range

Compared against the supplied K1 base, the new graceful policy and orphan state
are conditional. With K1 independently on, `serve_locked` falls back to the old
close/reset operation (`tcp.rs:588`); with K1 off, the old direct close/removal
remains (`:486,1276`). TIME-WAIT remains 10 ticks (`:125`), its cap and skip
counter are absent (`:2111`), and the input interception is absent (`:1359`).
`push_fin` factors out the previous shutdown code without changing its numbers
or flags. The scenario control deliberately retains K1 and the periodic timer
(`kernel/Cargo.toml:2357`); those prerequisites are not themselves feature-off
equivalence claims about all of main. The close/TIME-WAIT changes in this range
do not change their off behavior.

## 7. Scenario C1–C11 and control — FAIL

The peer is injected and the timer paused/ticked manually (`test_harness.rs:51513,
51560,51775`). xtask requires the entire separate on/off summary, not merely a
kernel pass marker (`tools/xtask/src/main.rs:27288,27561`). These observations do
require the old silent-close behavior in the control; turning FIN/RST close on
would change its expected strings.

| Leg | Sensitivity checked by source inspection |
|---|---|
| C1 (`test_harness.rs:51683`) | Removing the clean-close FIN, orphan admission/release, or TIME-WAIT insertion changes the required FIN/count/ACK/TW result. It drains a handle, so it misses the real syscall's second close. |
| C2 (`:51703`) | Removing the unread-data RST changes the required `rst` to another result. |
| C3 (`:51717`) | Checks a data-kind segment and FIN numbered three bytes later. Removing the `tx` serialization still passes this sequential leg; corrupting those payload bytes while preserving length also passes. It never races close or verifies peer byte delivery. |
| C4/C5 (`:51735`) | One two-socket table drain checks last-reference behavior and FIN+RST. There is no separate C5 execution or result. Removing exit's or kill's call to `close_net` leaves this leg unchanged. |
| C6 (`:51771`) | Removing expiry's RST, release, or TIME-WAIT changes the result. Removing FIN retransmission entirely still passes (only first and last kinds are recorded); moving the deadline from 60 to 65 ticks also passes. |
| C7 (`:51784`) | Removing the global cap or deadline release fails the summary. Replacing atomic reservation with a racy load/store can still pass: closes are serial. Contention is covered separately by the host test. |
| C8 (`:51808`) | Requires `reset_close` to send RST, but calls that function directly. Removing actual revoke-to-reset routing leaves this result unchanged. |
| C9 (`:51815`) | Removing the FIN-WAIT-1 data reset changes the RST/count result or leaves the final connection count wrong. FIN-WAIT-2 data and peer-RST cleanup are not exercised. |
| C10 (`:51831`) | Removing FIN re-ACK or SYN refusal changes the required string; the off listener requires SYN-ACK. Removing timer restart, dropping SYN reset's ACK flag, changing saved ACK numbers, or mishandling other input can still pass. There is no elapsed-time or header-number assertion. |
| C11 (`:51865`) | Requires CLOSING then TIME-WAIT and final cleanup. Removing either transition fails. It does not overlap completion with expiry. |

For exit/kill, draining `HandleTable` is an adequate **unit stand-in for the
unchanged release callback's policy**, as both real teardown paths call
`close_net` (`process.rs:5302,6744`). It is not end-to-end evidence that exit and
kill still reach that callback with this feature enabled. The unchanged
`socket_teardown` runs without the feature. More seriously, the same stand-in
is inadequate for explicit close because its extra call is precisely item 1.

No new test fills TIME-WAIT to 1024 or checks the skip counter: the scenario and
host tests contain no `MAX_TIME_WAITS`/`time_wait_overflows` assertion. Changing
that cap or removing its counter update leaves this suite unchanged. No test
requires the 60-second TIME-WAIT length or the restart; the old length-checking
scenario cannot enable this feature (`periodic.rs:64`). These are concrete
examples of named behaviors being removable without failing their proof.

## 8. Section 9 differences and owner quota — FAIL (safety gap)

The four disclosures are substantially accurate:

- Quota is released per handle (`process.rs:2216,2577`); orphan admission retains
  no owner-account charge (`tcp.rs:633,648`). The global cap remains, subject to
  item 2's leak. Thus §9's quota disclosure at design line 304 is accurate.
- The injected-peer table drain is as disclosed at design line 308, but C4/C5
  are actually one shared leg with no C5 label/result. Its stated equivalence
  to explicit close is false for the reason in item 1.
- `socket_teardown` was not changed in this range and its ordinary scenario
  does not enable this feature (design line 313).
- The old phase4 scenario's exported length constant at `test_harness.rs:44376`
  is inert for the new value because `periodic.rs:64` excludes that combination
  (design line 315).

**Quota is a safety/isolation gap, even if the admissions leak is fixed.** Input:
an owner with a tight object allowance sequentially creates a connection, sends
data that remains unacknowledged, then closes it. The handle charge returns
while its orphan and queued data remain. Repeating can consume global orphan
slots and retained memory beyond that owner's concurrent-handle allowance,
denying graceful-close slots to other owners. The global count prevents an
unlimited number of orphans; it does not preserve owner accountability or give
a fixed byte bound, since `unacked` survives (`tcp.rs:646`) and congestion window
growth has no fixed policy ceiling (`:1970,1985`). This contradicts the original
quota guarantee at design line 196. Retain/transfer a charge or explicitly
provide an owner/byte bound before treating that guarantee as satisfied.

## 9. Pitfall table and prior art — FAIL

Both sections are present (`docs/THINK-2026-12-07-tcp-close-fin.md:250,272`).
The survey identifies semantic precedent, licences and dated reads: smoltcp's
FIN states, Linux's orphan cap/timeout and TIME-WAIT overflow policy, and
FreeBSD's ownership split. The additional TIME-WAIT precedent is at design
line 93. No new third-party code is introduced. The survey expressly leaves
its FreeBSD `tcp_usrreq.c` row as literature rather than a fetched implementation
(`:287`); this review does not turn that caveat into a verified code reading.
The reset-format check against the primary RFC exposed item 4.

The pitfall table's build/proof claims do not hold:

- CP-54's “within TICK_BUDGET” claim (design line 256) omits unbounded per-socket
  copying and deadline destruction: item 3's many-unacknowledged-segment input.
- CP-111 says receive/TLS drops happen after both locks (design line 257).
  A clean orphan close instead drops `(rx, tls)` at `tcp.rs:666`, while its
  caller still owns `tx` (`:556,557`). A TLS-enabled clean close therefore
  performs that destruction inside the transmit critical section. The
  `!cap_graph_held_here()` assertion checks a different lock and cannot prove
  this claim.
- The claimed `TIME_WAITS`-alone order (design line 254) is not the actual
  order: exchange completion calls `insert_time_wait` while holding `inner`
  (`tcp.rs:1738,1876,2108`). No reverse lock cycle was found; this is a false
  lock-order description, not an asserted deadlock.
- C3 does not schedule a send/close race, C6/C11 do not schedule an
  expiry/completion race, and the purported slot-release host test (design
  line 262) does not exist; the host tests cover reservation, not release.
  In particular, a second close on an already-orphaned socket is absent from
  both the pitfall table and the proof, despite item 1's real caller.

## What I ran

- Fetched origin; read the standing dispatch and relay 874 queue entry; checked
  out the exact review head in a detached worktree. RETURN branch starts at
  `origin/main` (`93ca5b568`), with only this file added.
- Read the full changed TCP paths, pure logic, scenario and control, feature
  wiring, and relevant syscall, handle-release, teardown, timer and dial callers.
  Compared the implementation against the supplied K1 base and the feature-off
  paths. Semantic-search health was unavailable; used direct file reads.
- `cargo test -p action-logic-tests`: **18 passed**, including all six new TCP
  tests. No release-race or syscall-close test is among them.
- From `kernel/`, `cargo -Zjson-target-spec check --features neo-test-tcp-close-fin`
  and the corresponding `neo-test-tcp-close-fin-off` check: **both passed**,
  with warnings. An initial invocation without `-Zjson-target-spec` stopped
  because this toolchain requires that flag for the custom target.
- `git diff --check 1240b32ca..8412d15e8`: passed.
- Checked the primary RFC's reset-generation and SYN-SENT reset-processing rules.
  Did not rerun the earlier design survey or the excluded remote-fill question.
- **Not run:** QEMU/in-guest scenarios (QEMU unavailable), mutation tests, linked
  kernel/ISO boot, or close-gate. Scenario sensitivity and interleavings above
  are source-review results, not claimed runtime reproductions. No seat-reported
  test results are presented as mine.

Cleanup: removed this relay's temporary detached review worktree, including its build outputs; no other checkout or existing artifact was removed.

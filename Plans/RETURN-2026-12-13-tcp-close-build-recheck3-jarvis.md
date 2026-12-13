<!-- SPDX-License-Identifier: CC-BY-4.0 -->
**Relay 904 — fourth TCP close build review — OPEN**

Reviewed `backup/tcp-close-fin-build` at exactly
`6b6d28b8a345f56441f93007a64b7359ac91693f`, including the design at
`e2f76ba4f`, this round `c46230024..6b6d28b8a`, and the relevant paths in
the whole `1240b32ca..6b6d28b8a` range. This RETURN starts from
`origin/main` at `85d3fef65bfa8d63b6eb1c1e611081cbf00421cc`.
Only this RETURN is committed.

The original removal races are closed for the production paths inspected.
The by-tuple remover does acquire `inner`; it is not a missing-acquire
counterexample. Items **3, 4 and 6 remain OPEN**, respectively for handling
an unset obligation/the universal recording contract, incomplete mutation
detection, and an incomplete inventory of test locks. These are not three
newly reproduced network races: item 3 explicitly distinguishes an API
invariant hole from current call-site reachability, item 4 has executed
source-test mutations, and item 6 is a documentation omission.

In the tables below, `tcp.rs` means `kernel/src/net/tcp.rs`, `logic.rs`
means `kernel/src/net/tcp_close_logic.rs`, and `note` means
`docs/THINK-2026-12-07-tcp-close-fin.md`. All line references are at the
reviewed commit.

**Section 9a, row by row, before the checklist.**

| State-table row | Verdict and enforcing source |
|---|---|
| FIN-WAIT-1/2 completion (`note:432`) | CLOSED. TIME-WAIT is selected at `tcp.rs:2110,2122,2129,2135`; `record_owed` runs before the same `inner` guard ends (`:2168,2183`). Retirement follows at `:2191`, for handled sockets too. |
| CLOSING completion (`note:433`) | CLOSED. `tcp.rs:2139,2141` takes the same record/retire path. |
| LAST-ACK completion (`note:434`) | CLOSED. CLOSED and Nothing are set under `inner` at `tcp.rs:2144,2146,2172`. An orphan retires at `:2197,744`; a handled socket waits for close. |
| Orphan deadline (`note:435`) | CLOSED. `tcp.rs:599,603,783` takes CLOSED and records TimeWait with the sampled numbers. RST follows `inner` release (`:604,605`); `tx` ends before `finish_served` (`:580,581`), which retires (`:651`). |
| Ordinary peer RST (`note:436`) | CLOSED. `tcp.rs:1971,1983,1987` records Nothing with CLOSED. Orphan cleanup follows lock release (`:1991,1995`); handled cleanup waits for close. |
| Half-open peer RST (`note:437`) | CLOSED. `tcp.rs:1982,1999,2001,2003` remembers SYN-RECEIVED, takes it from the listener queue, and closes it. The served close reaches the one remover (`:687,651`). |
| RST in completion gap (`note:438`) | CLOSED. First writer wins at `tcp.rs:757,759`; the RST's Nothing cannot replace the recorded TimeWait. See item 5. |
| Data reaching an orphan (`note:439`) | CLOSED. `tcp.rs:2017,2023,2024` drops `inner` and requests reset; `:612,806,810` records Nothing under `inner`; `:651` retires after `tx`. |
| Other pending resets (`note:440`) | CLOSED. Revoke/refused-install reset enters `tcp.rs:1389`; listener cleanup at `:1558,1565`; half-open expiry at `:1324`; refused accept at `:2210,2212`. All share the preceding recorded reset path. |
| Deleting close (`note:441`) | CLOSED. `tcp.rs:668,687,793` records with CLOSED, optionally queues RST after `inner`, and retires at `:651`. A previous record survives. |
| Close of TIME-WAIT socket (`note:442`) | CLOSED. `logic.rs:74` selects silent deletion. `tcp.rs:687,759,651` preserves the obligation and either performs retirement or finds it already done. |
| TLS seal/open failure (`note:443`) | CLOSED. `tcp.rs:877,879` and `:2083,2085` record Nothing with CLOSED under `inner`; removal is deferred until close. |
| Abandonment/by-tuple removals (`note:444`) | CLOSED for the stated implementation and publication ordering. `tcp.rs:1488` releases the table lookup guard before `:1490` acquires `inner`, records Nothing if unset, and calls `retire` at `:1493`. It does not change socket state. This is the explicitly documented departure from the design commit's proposed `abandon(socket)`. The five source sites and feature exclusions are detailed in item 8. |

The central removal rule is implemented at `tcp.rs:1105`: identity check,
removal, and any insertion are under `CONNECTIONS`; only the successful
remover releases the orphan slot after that guard ends. The universal
claim that *every terminal transition* records has the unused public
`apply_event` exception in item 3. Thus the table's listed paths match;
the stronger API-wide claim needs qualification or repair.

**1. Original interleavings, seams, and two CPUs — CLOSED.**

These schedules assume TIME-WAIT capacity is available, the entry has not
expired, and no permitted active open supersedes it. Capacity exhaustion
deliberately skips insertion (`tcp.rs:2418`); expiration and active reuse
are separate permitted ways to lose the entry.

| Schedule | What now happens |
|---|---|
| Completion releases `inner`; local close runs before completion's `retire` | Completion has already recorded TimeWait (`tcp.rs:2168`). Close sees TIME-WAIT, records nothing new, and its `retire` removes the socket and inserts that saved entry (`:687,759,1114,1117`). Passive insertion waits for `CONNECTIONS`, then returns Busy (`:1451,1464,1466`). The late completion finds no identity to remove and inserts nothing. |
| Orphan completion releases `inner`; peer RST runs first | RST takes `inner`, sets CLOSED but preserves TimeWait (`tcp.rs:1971,1983,1987`). `end_orphan_if_done` retires (`:1995,750`). The successful remover releases the slot (`:1122,726`); completion's later call does neither again. |
| Deadline runs in completion's gap | It acquires `inner` and sees TIME-WAIT or a subsequent CLOSED state, so `deadline_ends` rejects the work (`tcp.rs:599,600`; `logic.rs:202`). Completion, or the intervening terminal remover, still performs retirement. |
| Relay 896's other deadline gap: deadline records/releases, then peer RST before `finish_served` | The deadline has recorded TimeWait (`tcp.rs:603`). RST preserves it and wins retirement; `finish_served` becomes the losing call. This is C19. |

There is no admission-visible interval with neither table holding the tuple.
The sequential instructions inside `retire` do remove before inserting, but
the shared `CONNECTIONS` guard excludes admission throughout; this is not a
claim that two independent, unlocked observations form an atomic snapshot.
Exactly one identity-matched removal can succeed. Consequently insertion
cannot happen twice, and the slot cannot be released twice. The winner
releases it after unlocking; a delayed winner can temporarily retain the
quota charge, but there is no lost-release path in these schedules, assuming
the winning invocation resumes (`tcp.rs:1112,1122,726`).

C17/C18 arm the completion seam and C19 arms the deadline seam
(`kernel/src/test_harness.rs:51880,51890,51896,51902`). The hooks run local
close or peer RST, then attempt passive insertion before the original
retirement resumes (`:51845,51865,51871`). The final checks cover TW,
connection absence, and zero orphans (`:51910,51914,51919`), enforced by
`tools/xtask/src/main.rs:27561`. These are real one-CPU forced schedules in
source, not executions I performed. C19 is **deadline then RST**, not a
deadline injected into the completion gap; that latter schedule is covered
by the state argument above.

For these paths the two-CPU result follows from section 9a point 3:
the record is written before `inner` unlock, any competing terminal path
acquires that lock, and table admission serializes with retirement. The
host record permutations do not themselves test SMP publication.

**2. Audit every `retire` caller and atomic ordering — CLOSED.**

There are four call sites:

- `tcp.rs:651`: a `Served::Deleted` value comes from a close/reset/deadline
  that acquired `inner` and called `close_and_record` (`:603,612,687,810`).
- `tcp.rs:750`: `end_orphan_if_done` calls `state()` before retiring;
  `state()` acquires `inner` (`:745,746,498`). If the orphan check short
  circuits, it never calls `retire`.
- `tcp.rs:1493`: by-tuple removal explicitly takes `inner` and records
  Nothing (`:1490,1491`). The first table guard ends at `:1488`.
- `tcp.rs:2191`: the same receive invocation records under `inner` before
  releasing it (`:2168,2183`).

A second call for a socket another path made terminal still follows one
of these routes. It either reads under `inner`, attempts the first-writer
record under `inner`, or is the original recorder resuming. None of these
call sites bypasses the required synchronization.

Point 3's phrase “for its own terminal step” is stronger than necessary:
`state()` is only a read, and abandonment does not change state. Their lock
acquisition still supplies the ordering. An original recorder is ordered
by its own program order; it need not reacquire after itself.

The atomics **alone** would not guarantee that an arbitrary concurrent
caller sees a nonzero kind. Acquire publishes the relaxed sequence/ACK
loads when it observes the Release-written kind; it is not a wait for a
record or a guarantee of observing a concurrent write. Here the lock/program
ordering supplies that prerequisite and all writers serialize under
`inner`, so the numbers never change after publication
(`tcp.rs:757,763,765,770`). This matches the conditional publication rule in
[Rust's Ordering documentation](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html#variant.Acquire).
Item 3 is a missing-record issue, not a weak-memory counterexample to these
four call sites.

**3. Unset in release mode and the universal recording invariant — OPEN.**

`tcp.rs:1107` is only a debug assertion. With debug assertions disabled,
an identity-matched `Unset` socket is removed at `:1114`,
`retire_inserts(true, Unset)` returns None (`logic.rs:285,288`), and its
orphan reservation is released at `tcp.rs:1123`. No TIME-WAIT entry is
created and no retry is arranged. The host test explicitly expects this
decision (`tools/action-logic-tests/src/lib.rs:1091`). This is not memory
unsafety, but it is not safe containment of a missing retirement record.

Concrete invalid-input schedule: an invocation reaches `retire` while the
socket's owed kind is Unset; it removes the identity without inserting TW;
passive insertion can then succeed. If a delayed recorder subsequently
records TimeWait and retires, its call finds the socket gone and cannot
repair the missing entry. I did not find this missing-record input in the
ordinary network/handle callers enumerated in item 2.

There is, however, an actual API-wide recording hole:
`TcpSocket::apply_event` assigns the transition result without recording
(`tcp.rs:502,505`). `transition` allows FIN-WAIT-2 + ReceiveFin and CLOSING
+ ReceiveAck to become TIME-WAIT (`:1698,1700`). Example using that existing
API: start with an orphan in FIN-WAIT-2; its ACK-only receive releases
`inner` before `end_orphan_if_done`; another invocation calls
`apply_event(ReceiveFin)`; the receive's `state()` now sees TIME-WAIT and
calls `retire` with Unset. Debug mode asserts; release mode performs the
plain removal just described. Even sequential `apply_event(ReceiveFin)`
then close records Nothing instead of the missing TimeWait obligation.

**Reachability limit:** exact-symbol searches found no in-tree call to
`apply_event`, only its definition. This is an exposed-method/invariant
defect, not a claim that current packet processing executes that schedule.
Remove/restrict the unused state-mutating API or make it honor terminal
recording; decide explicitly how release retirement rejects an unset
record before altering the table. The current debug assertion by itself
does not provide that protection.

**4. One-remover source test — OPEN; direct spelling detected, general claim false.**

The test scans source lines for four exact chained operations and one
`let mut ... = CONNECTIONS.lock()` spelling
(`tools/xtask/src/main.rs:34792`). It also treats an occurrence of either
negative feature predicate in nearby attributes as proof the function is
off (`:34833`); it does not evaluate the cfg expression.

I ran the real compiled xtask test against five temporary source mutations,
restoring the original file afterwards:

| Added function body/attribute | Result |
|---|---|
| Direct `CONNECTIONS.lock().remove(&tuple);` | Rejected, identifying `review_probe`. |
| Same removal with the chained `.remove` on the next line | Passed: missed. |
| `CONNECTIONS.lock().pop_first();` | Passed: missed. |
| `*CONNECTIONS.lock() = BTreeMap::new();` | Passed: missed. |
| Direct removal under `cfg(any(feature = "tcp-close-fin", not(feature = "net-socket-lineage")))` | Passed: missed, although the first disjunct enables it with the feature. |

These were executions of the source guard, not compiled or booted mutated
kernels. They refute `note:446`'s claim that any other feature-enabled
mutation fails the test. Aliased guards, other map APIs, assignment,
formatting, and cfg semantics are not comprehensively covered; a function
named `insert_connection` is also permitted arbitrary mutation by name.

Concrete regression schedule the missed removal would allow: completion
records TimeWait and releases `inner`; a new cleanup uses the multiline
direct removal; passive insertion takes the now-empty tuple; completion's
late identity check refuses to remove the replacement and inserts nothing.
The source guard would pass that added cleanup. No such extra remover was
found in the unmodified feature-on source. Use a structural/encapsulation
check or narrow the claim and document the guard's limitations.

**5. Peer RST after TIME-WAIT is owed — CLOSED.**

Before retirement, `tcp.rs:1987` tries to record Nothing but the first
record wins (`:759`; `logic.rs:257`). Whoever removes the socket inserts
the saved numbers (`tcp.rs:1117`). After retirement, the TIME-WAIT input
rule maps RST to Drop (`logic.rs:229,230`), and `tcp.rs:2447,2473` neither
removes the entry nor restarts its timer for that RST. This implements the
RST-preservation principle in [RFC 1337 section 3, F1](https://www.rfc-editor.org/rfc/rfc1337.html#section-3).
It does not undo this design's separately documented duration/cap deviations.

**6. Exhaustive lock list and direction — OPEN for inventory; no inversion found.**

The previously missing `tx -> OUTBOUND` edge is now explicit (`note:458`)
and is implemented by close/send/shutdown/retransmit enqueue
(`tcp.rs:575,605,712,914,1041,1861,1874,2555`). The reviewed nested TCP
edges are:

| Edge | Source |
|---|---|
| `tx -> inner` | `tcp.rs:575,599,668,809,855,857,1027,1029,1861,2221` |
| `tx -> OUTBOUND` | Enqueue sites above; the `inner` guard is dropped before enqueue. |
| `inner -> ORPHAN_LEDGER` | `tcp.rs:668,684` |
| `CONNECTIONS -> TIME_WAITS` | `tcp.rs:1112,1118,2414` and `:1451,1463` |
| Each table -> its cursor | `tcp.rs:1835,1836,1846,1854,1915` |

Listener queue guards end before closing sockets (`tcp.rs:1538,1542,1557`);
slot release follows table unlock (`:1121,1123`); TIME-WAIT input unlocks
before enqueue (`:2454,2457`); the outbound pump unlocks before delivery
(`kernel/src/net/egress_logic.rs:43,51,55`). These edges have no observed
return path/cycle among the reviewed TCP locks.

The literal inventory at `note:465` includes the old test lock `RACE_CLOSE`
but omits the new `close_seam::ARMED` (`tcp.rs:1145`) and harness
`SEAM_PASSIVE` (`kernel/src/test_harness.rs:51842`). Concrete C17 sequence:
completion drops `inner`, `close_seam::at` takes ARMED (`tcp.rs:1158`),
releases it at `:1166`, runs close/passive admission, then the hook takes
SEAM_PASSIVE (`test_harness.rs:51855`). Neither mutex is held across its
callback or admission. Add both standalone locks to the list. This is a
documentation-completeness failure, not a deadlock finding. The “OUTBOUND
taken alone” wording should also explicitly mean the pump/input cases;
the separate `tx -> OUTBOUND` row correctly covers the other cases.

**7. Relay 896 item 8 fixes and proof attribution — CLOSED.**

C6 now counts **every** segment after its first RST, including another
segment in the same drain (`kernel/src/test_harness.rs:52004,52008`), and
the required line ends in `after:0` (`tools/xtask/src/main.rs:27561`). An
extra FIN/data/RST after the deadline RST changes that line and fails the
gate. The note calls this `after:none` (`note:490`); that is a wording
mismatch, not a missing zero-count assertion. Observation ends at the
leg's bounded PAST_DEADLINE loop, not at infinite future time.

C15b sends/ACKs to grow the congestion window, leaves one byte of the front
allocation outstanding and queues four further payloads
(`test_harness.rs:51781,51785,51801,51810`). It verifies window <= cap and
retained storage > cap immediately before actual last-handle close
(`:51816,51822`). The intended input is window 58,401, retained payload
73,000 plus queue storage. `rst:0` is required. Replacing only admission's
`retained_cost` with the sequence window (`tcp.rs:684`) would keep an
orphan/send FIN and fail this discriminator, unlike the old C15.

The updated pitfall rows distinguish ledger arithmetic, pure record/decision
tests, sequential kernel legs, and source reasoning (`note:296,299,300,301,304`).
The new host tests execute 24 recorder permutations and the pure remover
decision (`tools/action-logic-tests/src/lib.rs:1055,1086`); they do not
execute kernel atomics, Arc identity removal, or orphan-swap races.
The SMP proof and kernel-mutation limitations are stated at `note:499`.
I ran the host tests; the C6/C15b and seam conclusions here are source
analysis, not QEMU results.

**8. Previously missing state-table cases — CLOSED for the requested additions.**

The half-open RST, TLS errors, pending resets, TIME-WAIT close, and by-tuple
cases are all now present (`note:437,440,442,443,444`) and checked in the
row-by-row table above. The five production source occurrences are
`kernel/src/arch/x86_64/syscall.rs:5974,5985,6461,6577` and
`kernel/src/net/happy_eyeballs.rs:169`. The first two and happy-eyeballs
reach the new wrapper with this feature. The `:6461` path is under
`not(net-dial-cap)` (`:6427`), and `:6577` under
`not(net-socket-lineage)` (`:6562`); both are excluded because
`kernel/Cargo.toml:304,310` makes tcp-close-fin imply K1 and net-dial-cap.
The wrapper records under `inner` even without its own state change, as
item 2 explains. The uncalled `apply_event` API remains a separate
qualification to the table's blanket “every terminal transition” wording.

**9. Feature off — CLOSED.**

The meaning remains relay 896 item 7's, explicitly stated at `note:344`:
FIN off with K1 on keeps K1's deferred close; both off keep the original
direct close. It is not a claim that K1's send/close hand-off equals the
pre-K1 behavior. The control retains K1 and the tick
(`kernel/Cargo.toml:2357`). Off selects 10 TW ticks (`tcp.rs:128`), no new
cap (`:2417`), old completion insertion under `inner` (`:2151`), and the
old removal helpers (`:653,1360,1479`); both-off direct close/removal is
at `:509,1506,1510`. The new obligation fields/helpers and recording
calls are feature-gated. Both on/off kernel checks passed in this review.

**Required pitfall/prior-art check.**

The pitfall bank (`note:290`) and dated/licensed survey (`note:314,321`)
are present; no third-party implementation was added. The close ordering
and lost-unread-data reset principles agree with
[RFC 9293 section 3.10.4](https://www.rfc-editor.org/rfc/rfc9293.html#section-3.10.4)
and [RFC 1122 section 4.2.2.13](https://www.rfc-editor.org/rfc/rfc1122.html#section-4.2.2.13).
The recorded 60-second/cap deviations remain explicit (`note:85,132`).
The FreeBSD row explicitly attributes its description to literature
(`note:329`). Attempts to fetch the survey's pinned smoltcp and FreeBSD
implementation files were unavailable; their historical activity and
licence lookups were not independently revalidated in this round.
That is a verification limit, not evidence of a new licensing defect.
The pitfall bank's universal claims inherit items 3, 4 and 6 above.

**Verification performed.**

- Fetched origin; read the exact standing dispatch, relay 904 queue line,
  relay 896 RETURN, design commit, and named code commit.
- Semantic-search health was unavailable; used direct source reads.
- `cargo test -p action-logic-tests tcp_close_tests -- --nocapture`:
  **12 passed**.
- `cargo test -p xtask tcp_connections_have_one_remover -- --nocapture`:
  **1 passed** on the original source. Executed the five source-text
  mutations above with that compiled test: one detected, four missed.
  Restored the source exactly.
- `cargo test -p xtask net_socket_lineage_line_tests -- --nocapture`:
  **6 passed** on restored source.
- From `kernel/`, `cargo -Zjson-target-spec check --features neo-test-tcp-close-fin`
  and `cargo -Zjson-target-spec check --features neo-test-tcp-close-fin-off`:
  **both passed**, with warnings.
- `git diff --check 1240b32ca 6b6d28b8a` and restored-worktree diff checks
  passed. No tracked implementation change remains in the review worktree.
- **Not run:** QEMU/in-guest C1–C19 or off scenario (QEMU unavailable),
  kernel runtime mutations, actual two-CPU schedules, a release-mode
  kernel execution, linked kernel/ISO boot, or close-gate. No seat-reported
  run is presented as my own.

Cleanup: ran cargo clean in the relay worktree; removed the relay's `.review904` worktree and its two check logs after pushing this RETURN, and pruned worktree metadata; no output was created outside the worker folder.

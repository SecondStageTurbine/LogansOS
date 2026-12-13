<!-- SPDX-License-Identifier: CC-BY-4.0 -->
**Relay 896 — third TCP close build review — OPEN**

Reviewed `backup/tcp-close-fin-build` at exactly `c46230024`
(`c462300248cadd4de7333142f90b6350e2db8a54`), concentrating on
`6bf7def6d..c46230024` and rechecking the relevant paths in the whole
`1240b32ca..c46230024` range against relay 885's RETURN. All source references
below name the reviewed commit. The RETURN branch starts at `origin/main`
(`16914cfbf`); only this report is changed.

The retained-queue admission fix, exit/kill fallback discriminator, and
feature-off clarification close their previous findings. Completion now uses
the retirement helper, including for a still-handled socket. However, another
terminal cleanup can remove the connection before that retirement runs. The
claimed complete lock list and proof attribution also need corrections.

**1. Section 9a, checked first and row by row — OPEN.**

The table is present at `docs/THINK-2026-12-07-tcp-close-fin.md:387`.
The following distinguishes the individual paths from their composition.
In this table, `tcp.rs` means `kernel/src/net/tcp.rs`.

| Section 9a row | Source check |
|---|---|
| FIN-WAIT-1/2 exchange completion, note `:397` | State goes to TIME-WAIT under `inner` at `tcp.rs:1971,1987`. It records the numbers at `:2015`, releases `inner`, then retires at `:2028`. Removal and insertion within the helper are under `CONNECTIONS`, then `TIME_WAITS` (`:1033,1035,1039,2251`); orphan release follows at `:2034,731`. Correct in isolation; the intervening-removal case below remains OPEN. |
| CLOSING plus our FIN's ACK, note `:398` | Sets TIME-WAIT at `tcp.rs:1993` and takes the same retirement and release path. Same concurrency qualification. |
| LAST-ACK plus our FIN's ACK, note `:399` | Sets CLOSED at `tcp.rs:1998`. An orphan is removed and released at `:724`; a handled socket stays until close. No TIME-WAIT insertion. Matches. |
| Orphan deadline, note `:400` | `tx` and `inner` protect `deadline_ends` and `take_closed` (`tcp.rs:580,584`). RST is queued after `inner` (`:586`); `tx` is released at `:561`; `finish_served` retires and releases (`:627,637`). Matches the individual path, but another CLOSED-state cleanup can remove first. |
| Peer RST, note `:401` | CLOSED under `inner`, retained queue taken, lock released, then orphan removal/release (`tcp.rs:1829,1841,1844,1849`). No insertion on this path. The table omits the half-open exception: a non-orphan SYN-RECEIVED socket is removed from its listener and closed at `:1853`, without waiting for a handle close. |
| Data reaching an orphan in FIN-WAIT-1/2, note `:402` | Drops `inner` before requesting reset (`tcp.rs:1877`); reset is served under `tx`, takes CLOSED under `inner`, queues RST, then removes/releases after `tx` (`:593,596,629,637`). Matches. |
| Close selecting delete, note `:403` | Decision and `take_closed` under `tx`/`inner`, optional RST after `inner`, identity-checked removal and release after `tx` (`tcp.rs:648,665,667,670,629,637`). No new slot is reserved for terminal states. The row should also say that an existing orphan slot is released here if a concurrent terminal transition preceded this close. |
| Close of TIME-WAIT socket, note `:404` | Silent CLOSED/delete is correct (`kernel/src/net/tcp_close_logic.rs:74`; `tcp.rs:667`). Removal is a no-op only if retirement already finished. A close between `tcp.rs:2025` and `:2028` removes the socket before retirement; the row's unconditional “already removed” premise is false. See item 3. |

For a literally exhaustive terminal-state table, also name the existing TLS
seal/open failure paths (`tcp.rs:808,1937`): ESTABLISHED becomes CLOSED under
`inner`, with no immediate table removal or TIME-WAIT entry, and no orphan
slot. Likewise, `PENDING_RESET` covers revoke, listener cleanup and half-open
expiry, not only the data-after-close row (`tcp.rs:1197,1261,1415`). These
are table-completeness observations, not newly introduced TLS or K1 bugs.

**2. Retained bytes and bounded orphan work — CLOSED for the retained-queue
budget; scope of the number matters.**

`kernel/src/net/tcp.rs:660` reserves a FIN slot before measurement.
`:664` admits using the actual queue cost; `:2565` passes every retained
payload's **capacity**, queue capacity, and `size_of::<UnackedSegment>()`
to the saturating sum in `kernel/src/net/tcp_close_logic.rs:118`.
Admission rejects above 65,536 (`:131`). Thus a partial ACK cannot hide the
front allocation, and unused queue slots are counted. FIN has an empty
payload (`tcp.rs:985`) and cannot grow the already-reserved queue.

After admission, `send_stream` requires ESTABLISHED (`tcp.rs:793`), while
the graceful-close states cannot append application data. ACKs can remove
segments but do not grow the queue (`:1898`). The first deadline remains
unchanged on repeated closes (`:654,680`). Receive/TLS storage is taken out
at `:684` and dropped after `tx` at `:617`. Deadline cleanup takes the whole
queue (`:1001`) and drops it after the locks (`:638`). The retained queue it
frees, and the source payload bytes one `retransmit_due` visit clones
(`:2060,2066`), therefore obey the cap. The ledger still limits admission to
64 globally and 16 per owner (`tcp_close_logic.rs:171`).

This is **not** a 64 KiB bound on all transient allocations or the sum of
memory-copy operations in a tick. Payload is cloned into `due`, then copied
again into the wire buffer (`tcp.rs:1732,2357,1602`), with vector/header and
allocator overhead in addition. It bounds the retained retransmission source
and hence that work by a constant multiple; it does not make the whole
network stack's memory footprint 4 MiB. The old partial-ACK admission defect
is closed, without relying on that stronger interpretation.

The exact previous input is now a passing host regression at
`tools/action-logic-tests/src/lib.rs:982`: window 65,535, retained payload
67,582, admission refused. It also checks queue slots and saturation. C15
sends 1000 and ACKs 999 (`kernel/src/test_harness.rs:52147,52154`), then
requires window 1 and retained cost at least 1000 (`:52159`;
`tools/xtask/src/main.rs:27561`). I ran the host test, not C15. C15 observes
the real queue measurement; actual over-cap close rejection and the FIN
reservation's placement are source-verified, not exercised by C15 (item 8).

**3. Completion, deadline, reset, tuple reuse and slot release — OPEN.**

The ordinary completion bug is fixed. A sequential `shutdown_write` exchange
now retires even without `orphan == true` (`kernel/src/net/tcp.rs:2027`),
and its later close is silent. C16 checks table absence, TIME-WAIT presence
and silent close (`kernel/src/test_harness.rs:52183,52191,52197`). Both
completion and deadline call the same helper. That helper, and admission,
serialize under `CONNECTIONS`; passive insertion checks TIME-WAIT and returns
Busy, while active insertion removes the entry (`tcp.rs:1318,1335`).

**Remaining concrete interleaving (source analysis, not a runtime
reproduction):** a handled socket has completed `shutdown_write` and is in
FIN-WAIT-2. Receive processes its peer's FIN, sets TIME-WAIT, records
`retire`, and releases `inner` (`tcp.rs:1987,2015,2025`), but has not called
`:2028`. A concurrent local close sees TIME-WAIT, selects silent delete and
removes the identity-matched connection through `finish_served`
(`tcp_close_logic.rs:74`; `tcp.rs:667,629,1235`). **Both tables now lack the
tuple**, although TIME-WAIT retirement is pending. A new passive connection
can pass `insert_connection`'s two checks (`:1324,1336`) and occupy it.
The delayed retirement then sees that replacement and skips insertion
(`:1038`). The replacement is protected from deletion, but passive reuse has
escaped the promised TIME-WAIT exclusion. This does not require the
TIME-WAIT table to be full.

The requested orphan/reset pair has the same missing coordination: after
completion releases `inner`, peer RST can set CLOSED and call
`end_orphan_if_done`, removing the old socket before the pending retirement
(`tcp.rs:1841,1849,730`). Deadline can similarly set CLOSED, then lose the
table entry to peer-RST cleanup before `finish_served` retires it
(`:584,561,627`). A table lock inside the helper cannot close a gap created
by another remover before the helper begins. All terminal removers need to
honor an outstanding retirement, rather than treating the terminal state
alone as permission for plain removal.

| Pair/property | Result of source check |
|---|---|
| Completion / deadline, without a third remover | `inner` orders the state transitions. Completion first makes deadline a no-op; deadline first makes ordinary completion invalid (`tcp.rs:581,2001`). |
| Completion / RST; deadline / RST | Plain removal can precede pending retirement as above. OPEN for exclusion. |
| New connection / retirement helper | Correct while both compete directly for `CONNECTIONS`; helper never inserts over an existing replacement. This does not protect the earlier gap. |
| Two entries for the tuple | No production-path simultaneous connection/TIME-WAIT membership found after this patch. The test-only fill helper is outside that guarantee. |
| No entries | Intentional at the TIME-WAIT cap (`tcp.rs:2255`), after resets without retirement, or after expiration; additionally the unintended admission-visible gap above. |
| Double orphan-slot release | None found. Every cleanup shares `orphan.swap(false)` (`tcp.rs:706`), and a terminal socket cannot reserve another slot. A losing cleanup cannot decrement another socket's owner reservation. |

**5. Lock order — OPEN for the claimed exhaustive list; no reverse edge or
cycle found among the reviewed TCP locks.**

The old completion `inner → TIME_WAITS` edge is gone with the feature on
(`kernel/src/net/tcp.rs:2003,2027`). The three cursor edges are now documented
and implemented as stated (`:1693,1704,1712,1773`). I checked the lock sites
and their called helpers, including guard drop order:

| Acquisitions | Enforcing source |
|---|---|
| `tx → inner → ORPHAN_LEDGER` | `tcp.rs:556,648,664`; send/shutdown/tick also take `inner` under `tx` at `:786,956,1719,2058`. |
| `CONNECTIONS → TIME_WAITS` | Retirement `tcp.rs:1033,1039,2251`; insertion `:1323,1335`. State is sampled before the table lock (`:1322`). |
| Each table → its cursor | `tcp.rs:1693,1704,1712,1773`. Cursor callbacks only copy keys/clone Arcs. |
| Listener queues independently | `tcp.rs:1111,1123,1152,1166,1176,1397`; queue guards end before socket close/reset or listener-table removal. |
| Ledger release independently | `tcp.rs:705`; terminal helpers have released their table/inner guards before calling it. |
| Outbound pump/input | Queue guard ends before delivery (`kernel/src/net/egress_logic.rs:43,55`); TIME-WAIT input releases its table before enqueue (`tcp.rs:2284,2292`). |
| Wire capture and standalone table readers | `tcp.rs:1510,1520,2237,2468,2506`; no return edge into held TCP tables found. |

**Missing edge:** `docs/THINK-2026-12-07-tcp-close-fin.md:294` says
`OUTBOUND` is held alone and claims every edge is listed. Normal graceful
close disproves this: `serve_pending` holds `tx` at `tcp.rs:556`, queues its
FIN at `:692`, and enqueue acquires `OUTBOUND` at `:2392`; `tx` is released
only at `:561`. Send, shutdown, reset and retransmission have the same edge
(`:843,970,596,1732`). Add `tx → OUTBOUND` and place OUTBOUND among the leaves.
This is an incomplete proof/documentation issue, **not** an observed
`OUTBOUND → tx` inversion or deadlock.

**6. Exit/kill mutation discriminator — CLOSED by source; kernel mutations
not executed.**

The test-only counter increments for each TCP handle still in `Detached`
when fallback release runs (`kernel/src/sched/process.rs:2053,2078`). Normal
`close_net` removes those handles from that set (`:2092`), so they cannot
increment it at drop (`:2104`). Exit and kill call the early release at
`:5322` and `:6764`, before their fallback drops at `:5341` and `:6779`.
C4/C5 snapshot the counter before running the holder and require it unchanged
after reap (`kernel/src/test_harness.rs:51759`); the exact expected line
requires `c4=fin/early c5=fin/early` on and `none/early` off
(`tools/xtask/src/main.rs:27300,27561,27562`).

Removing only exit's `close_net` now yields C4 `late`; removing only kill's
yields C5 `late`, even though fallback still sends the FIN. This directly
addresses the two mutations that survived relay 885. The counter proves
which release path ran in these isolated legs; it is not a runtime proof of
every waiter/teardown ordering.

**7. Meaning of feature off — CLOSED.**

The note now explicitly distinguishes K1 on from both features off
(`docs/THINK-2026-12-07-tcp-close-fin.md:344`). The control keeps K1 and the
tick (`kernel/Cargo.toml:2357`), selecting K1's pending-close path
(`kernel/src/net/tcp.rs:499,533`); it proves that configuration, not main's
immediate close. With K1 also off, the direct close/removal branches remain
(`tcp.rs:490,1368`). TCP-FIN off selects 10 TIME-WAIT ticks (`:125`), omits
the cap (`:2254`) and new input rule (`:1485`), and retains the old completion
insertion (`:2003`). The previous literal-equivalence overclaim is corrected.

**8. Pitfalls, proof attribution, mutations and prior art — OPEN.**

The new wording correctly limits the ledger host test to arithmetic
(`docs/THINK-2026-12-07-tcp-close-fin.md:299,304`) and says the retirement
race is not scheduled (`:300`). However, that row still asserts universal
atomic retirement despite item 3, and the lock row has item 5's omission.

One proof-attribution error remains at note `:301`: the stale tick-Arc row
still cites a “host test.” The host crate includes the pure decision/ledger
module, not `TcpSocket`, its tick or its queue (`tools/action-logic-tests/src/lib.rs:155,834`).
C6 is sequential and only counts FINs while `rst_at.is_none()`
(`kernel/src/test_harness.rs:51860`); subsequent packets take the ignored
arm (`:51862`). Thus its named evidence does not prove the advertised
“no retransmit after RST” property. For example, an extra FIN after the first
RST would leave C6's existing summary unchanged. This is a concrete test
discriminator gap, not a claim that I ran a kernel reproduction.

The current source-only kernel mutation conclusions are:

| Mutation family | Discriminator and limit |
|---|---|
| Remove early exit/kill release | C4/C5 change to `late`, as item 6 explains. Neither mutation executed. |
| Change the kernel retained-cost helper back to sequence-window measurement | C15 changes `kept:whole` to `kept:part` for its 1000/999 input (`tcp.rs:1439`; `test_harness.rs:52159`). Not executed. **Changing only admission at `tcp.rs:664` back to the window while leaving the measurement helper intact is not detected by C15:** C15 fully ACKs the segment before closing (`:52164,52177`). The host tests also do not execute this call site. Its correctness is presently source evidence. |
| Restore old completion insertion without retiring a handled socket | C16 reports `present`, rather than `gone` (`test_harness.rs:52191`). Not executed. It does not schedule the item-3 interleaving. |

The earlier C6 retransmission/deadline, C8 parent-revoke, C9b FIN-WAIT-2
payload and C9c peer-RST cleanup discriminators remain visible in source
(`test_harness.rs:51855,51940,51973,51992`), with the exact output enforced
at `tools/xtask/src/main.rs:27561`. I did not execute those kernel mutations
in this round either.

The required pitfall bank and dated/licensed prior-art survey are present
at note `:290,314`; no third-party implementation is added by this range.
I rechecked the close/FIN ordering and unread-data reset principles against
[RFC 9293 section 3.10.4](https://www.rfc-editor.org/rfc/rfc9293.html#section-3.10.4)
and [RFC 1122 section 4.2.2.13](https://www.rfc-editor.org/rfc/rfc1122.html#section-4.2.2.13).
Those support the stated semantic precedent. The survey explicitly labels
the FreeBSD description as literature, not inspected implementation
(`:329`). I did not independently revalidate the historical implementation
activity dates or licence lookups in this round; this is a limitation, not
evidence of a new licence defect.

**Verification performed.**

- Fetched origin, read the exact standing dispatch and relay 896 queue line,
  and reviewed the named commit rather than an unspecified later tip.
- Semantic-search health was unavailable; used direct source reads.
- `cargo test -p action-logic-tests`: **22 passed**.
- Independently ran four host mutations: omit payload capacities from the
  retained-cost sum; omit queue-slot cost; replace saturating addition with
  ordinary overflowing addition; bypass byte admission. **All four were
  detected** by the targeted existing tests. Restored the exact source;
  **all ten TCP host tests passed** afterwards.
- From `kernel/`, checked the restored source with
  `cargo -Zjson-target-spec check --features neo-test-tcp-close-fin` and
  `cargo -Zjson-target-spec check --features neo-test-tcp-close-fin-off`:
  **both passed**, with warnings.
- `git diff --check 1240b32ca c46230024` passed. Review-worktree tracked
  source was restored exactly before cleanup.
- **Not run:** QEMU/in-guest on/off scenarios, kernel-leg mutations, a
  linked-kernel/ISO boot, or close-gate. QEMU was unavailable. Source
  schedules and discriminator conclusions above are not runtime results;
  no seat-reported execution is presented as my own.

Cleanup: ran cargo clean in the relay worktree, removed the relay's `.relay-896` worktree and temporary logs, and pruned worktree metadata; no output was created outside the worker folder.

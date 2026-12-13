<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: a TCP close that tells the peer (FIN on close, RST on abort)

Status: design note, r3 with the PM's TIME-WAIT ruling (relay 861), nothing built. By Seat D. Raised during K1 (2026-12-07): the kernel's close sends neither a
FIN nor a RST. It is recorded on main as a defect (PM-STATE, relay 795).

**Revisions:**
- **r2** recorded the PM's decision D1 (§2), and added the prior-art check (§7a).
- **r3** (this one) answers relay 840 (Janus, `Plans/RETURN-2026-12-13-tcp-close-fin-think-janus.md`). Items 6 (prior
  art) and 7 (kill-switch and order) passed. The five fails, and where each is answered:
  - **1:** the close table against RFC 9293 §3.10.4 and RFC 1122 4.2.2.13 (§2);
  - **2:** the ordering of a close against an in-flight send, a shutdown and the tick (§2a);
  - **3:** the orphan lifecycle: the atomic cap, the clock, memory, tuple reuse after the deadline, and an
    unclaimed accepted connection (§3);
  - **4:** the pitfall map (§6);
  - **5:** the off control's observations, and `socket_teardown`'s timing (§4, §5).
- **Relay 861** (Janus) closed items 2 to 5. Item 1 stayed open on one point, TIME-WAIT at 10 s against the RFC's
  2×MSL. **The PM's ruling (2026-12-13): 60 seconds**, stated as a deliberate deviation, with its precedent and the
  memory bound it gives with the orphan cap. That is §2's "TIME-WAIT: 60 s, a deliberate deviation" below.

The build comes after K1 lands. K1's `tx` lock is a prerequisite (§2a), not a property of main today.

Source references are to `origin/main` @ `aea77739f`; r3's new ones are to `3cc8a5786`. `tcp.rs` is `kernel/src/net/tcp.rs`.

## 1. The defect

**When a connection's last handle goes, the kernel forgets it without telling the peer.** That covers an explicit
`SYS_TCP_CLOSE`, process exit, kill, and a revoke.
- `release_net` (`process.rs` 2227-2248) calls `close_connection` (`tcp.rs` 757).
- `close_connection` calls `TcpSocket::close` (413), which only sets `Closed`, then removes the `CONNECTIONS` entry.
- Nothing is queued, so the peer is never told.

**What the peer sees:**
- **A remote peer** keeps its side open until its own keepalive or a write gets a RST. A browser's server
  connection stays half-open on the server for minutes.
- **An in-guest peer** never learns of it. A local peer that waits for EOF waits forever.
- **The peer's next segment** finds no connection. The stack answers it with a RST (`enqueue_reset`), so the peer
  learns only when it next sends.

**What already exists:**
- A full FIN state machine: `shutdown_write` (553) queues a FIN and moves `Established` to `FinWait1` and `CloseWait`
  to `LastAck`, and the receive path handles every closing state (1245-1290).
- `TIME_WAITS` (58, 1507).
- `reset_and_close` (699), used for refused SYNs and expired half-open connections.

`SYS_TCP_SHUTDOWN(WRITE)` already sends a correct FIN. Only the close path skips it.

## 2. What a close does, state by state (RFC 9293 §3.10.4; RFC 1122 4.2.2.13)

**The close** is the last handle going: an explicit `SYS_TCP_CLOSE`, exit or kill (D1). A revoke or a refused install
is not a close: it stays K1's RST.

**The rule from RFC 1122 4.2.2.13**, as relay 840 quotes it: a host with a half-duplex close SHOULD send a RST when
data is pending at the close, or arrives after it. "Unread" below means `rx_queue` is non-empty at the close.

| State at the close | Unread data | Send | Then | RFC 9293 §3.10.4 |
|---|---|---|---|---|
| SYN-SENT | — | nothing | delete now | "Delete the TCB … and return" (no segment) |
| SYN-RECEIVED | — | FIN (a send needs ESTABLISHED, so no send can be pending) | FIN-WAIT-1, orphan | "If no SENDs have been issued and there is no pending data to send, then form a FIN segment … enter FIN-WAIT-1" |
| ESTABLISHED | no | FIN | FIN-WAIT-1, orphan | "Queue this until all preceding SENDs have been segmentized, then form a FIN … enter FIN-WAIT-1" |
| ESTABLISHED | yes | RST | delete now | RFC 1122 4.2.2.13 |
| CLOSE-WAIT | no | FIN | LAST-ACK, orphan | "Queue this request until all preceding SENDs have been segmentized; then send a FIN … enter LAST-ACK" |
| CLOSE-WAIT | yes | RST | delete now | RFC 1122 4.2.2.13 |
| FIN-WAIT-1, FIN-WAIT-2, CLOSING, LAST-ACK (after a `SYS_TCP_SHUTDOWN(WRITE)`) | no | nothing new | orphan, as it is | "Strictly speaking, this is an error" (a second CLOSE); the FIN already sent stands |
| the same | yes | RST | delete now | RFC 1122 4.2.2.13 |
| TIME-WAIT | — | nothing | the `TIME_WAITS` entry stays its full time; the socket goes | "Respond with error: connection closing" (the entry keeps the tuple) |
| CLOSED | — | nothing | delete | — |

**Two changes the table needs in the receive path:**
- **Data after the close.** An orphan in FIN-WAIT-1 or FIN-WAIT-2 that receives payload answers with a RST and is
  deleted (RFC 1122). Today the closing-state arms take the payload or fall through to `Invalid`
  (`tcp.rs` 1245-1284).
- **TIME-WAIT input.** Today the input path never consults `TIME_WAITS` (`inject_segment`, `tcp.rs` 812-829). A
  retransmitted FIN for a tuple in TIME-WAIT is answered with a RST, and a SYN can open the tuple again at once. r3
  makes the input path check `TIME_WAITS` first:
  - a FIN gets an ACK again (RFC 9293's TIME-WAIT rule) and restarts the entry's timer;
  - a SYN is refused (no new connection on the tuple while the entry lives);
  - anything else is dropped.

**What is unchanged:**
- **Simultaneous close** is already handled: FIN-WAIT-1 plus the peer's FIN gives CLOSING, and the ACK of both gives
  TIME-WAIT (`tcp.rs` 1245-1262, 1274-1277). The orphan goes through it as any connection would.
- Simultaneous close is the only part of this list the build doesn't touch; TIME-WAIT's length changes (next).

**TIME-WAIT: 60 s, a deliberate deviation from RFC 1122's 2×MSL (the PM's ruling, relay 861).**
- **The change.** `TIME_WAIT_TICKS` goes from 10 ticks (10 s, `tcp.rs` 122) to **60 ticks (60 s)**, in the same
  `CLOCK_TICKS` unit as `ORPHAN_TICKS`.
- **The deviation, plainly.** RFC 1122 4.2.2.13 and RFC 9293's segment-arrival rules hold a connection in TIME-WAIT for
  2×MSL, and RFC 9293 takes MSL as 2 minutes, so 4 minutes. **60 s is shorter, on purpose**, and the kernel does not claim
  2×MSL. What it gives up: a segment from the old connection that is delayed more than 60 s in the network could be
  accepted by a new connection on the same four-tuple. On the paths this kernel uses (loopback, and a home network
  to the internet) a segment that old is not a practical case, and the cost of 4 minutes is a larger table.
- **The precedent** (read for the principle; nothing copied):
  - **Linux** holds TIME-WAIT for `TCP_TIMEWAIT_LEN`, `(60*HZ)`, "about 60 seconds" (`include/net/tcp.h` 140, at
    `torvalds/linux` `09a36f38`, GPL-2.0, read only). It is not 2×MSL either.
  - **FreeBSD** sets `TCPTV_MSL` to 30 s (`sys/netinet/tcp_timer.h` 76, at `freebsd/freebsd-src` `fc71b89d`, BSD
    licence), so its 2×MSL is 60 s.
  - Both were read from the raw files at those commits on 2026-12-13.
- **A cap, so the table is bounded (new; Linux's precedent).** Today `TIME_WAITS` has no limit: its size is however
  many connections closed in the last TIME-WAIT period, so a longer period makes it larger. The build adds
  `MAX_TIME_WAITS` = 1024 entries:
  - an entry is inserted only below the cap;
  - **at the cap, the closing connection skips TIME-WAIT** and is deleted at once, and a counter
    (`tcp::time_wait_overflows()`) counts it. That is exactly Linux's behaviour when its `tcp_max_tw_buckets` is
    reached: `inet_twsk_alloc` returns no entry (`net/ipv4/inet_timewait_sock.c` 176-178) and `tcp_time_wait` closes
    the socket and counts `LINUX_MIB_TCPTIMEWAITOVERFLOW` (`net/ipv4/tcp_minisocks.c` 385-389), same commit, read
    only;
  - the cost of skipping is the same as the deviation above, for that one connection.
- **The memory bound, with the orphan cap.** Two kinds of state outlive a close:
  - **A TIME-WAIT entry holds no data:** the socket and its queues go at TIME-WAIT (§2's table). An entry is a
    `FourTuple` (two `SocketAddr` of 20 bytes) and a `TimeWaitEntry` (8 bytes): 48 bytes, about 128 bytes with the
    `BTreeMap`'s node overhead at its worst fill. **So `TIME_WAITS` is at most 1024 × 128 B = 128 KiB**, whatever the
    close rate, and an entry lives at most 60 s (a retransmitted FIN restarts its timer, §2's TIME-WAIT input rule,
    which a peer can repeat only by sending a FIN per period).
  - **An orphan holds its `unacked` data** until its FIN exchange or its 60 s deadline ends it (§3). That is at most
    `MAX_ORPHANS` (64) connections, each bounded by its congestion window (`cubic.cwnd`), which has no fixed ceiling
    today; so the orphan bound is 64 × the largest window a connection reached, not a constant. An orphan's end moves
    it into `TIME_WAITS`, under the cap above.
  - **Together:** at most 64 connections' unacknowledged data, plus at most 128 KiB of TIME-WAIT entries.
- **Pressure on the table: can a peer fill it? (relay 869 item 2).** Yes, under some conditions; here is which,
  and what the design does.
  - **Which closes create entries.** An entry is made only on the side that closes first: our FIN-WAIT-2 or CLOSING
    reaching TIME-WAIT, or (this fix) an orphan's deadline. A connection the peer closes first goes CLOSE-WAIT,
    LAST-ACK, CLOSED on our side and makes none. So a peer makes entries only on connections where our side closes
    first.
  - **What bounds the rate.** Nothing per peer, and nothing per listener:
    - *Inbound* (a peer connecting to one of our listeners): the backlog bounds the half-open and queued
      connections at any one time, not the rate of completed ones. The rate is the listening process's accept and
      close rate. A server-shaped listener that closes after each reply lets a peer make entries as fast as it
      connects.
    - *Outbound* (our dials): the rate is our own dial rate. A remote server can't make us dial, but remote content
      can: a page can make the browser open and close many connections.
    - The connection table has no cap, and there is no per-peer limit. So a peer that drives the conditions above can
      reach 1024 entries in well under the 60 s an entry lives. A peer can also keep one entry alive by resending a
      FIN within each period (the input rule restarts the timer), but that keeps entries, it doesn't add them.
  - **What happens at the cap.** Memory stays at most 128 KiB. Every other connection works as before. A connection
    that closes while the table is full skips TIME-WAIT (counted, `time_wait_overflows`). For that tuple alone the
    old-duplicate guard is gone, exactly as if TIME-WAIT were 0. A delayed segment for it then:
    - data or a FIN finds no connection and is answered with a RST, which is harmless;
    - a SYN opens a new connection only if a listener is on that port. Our dials use ephemeral ports, which no
      listener holds, so for them it is refused too.

    The one real exposure is a listener's own tuples: an old duplicate could reach a new connection on the same
    four-tuple. That is the risk RFC 1122's TIME-WAIT exists to remove, and here it applies only past the cap.
  - **Our own reuse of a tuple in TIME-WAIT (found writing this).** The ephemeral allocator walks 16384 ports in
    order. A dial can therefore reuse a port, and so a four-tuple, still in TIME-WAIT, which needs 16384 dials to
    the same peer within 60 s: rare, but possible. With the input rule ahead of the connection lookup, that
    connection's SYN-ACK would be dropped. So **a new connection supersedes the entry**: the build removes a tuple's
    TIME-WAIT entry when it inserts a connection on it. A peer's SYN can't do that, since the input rule refuses it
    before any insert; only our own active open can.
  - **A per-listener or per-peer share: not now, and when.** Today no remotely reachable listener ships: listening
    needs the root dial pattern and, with K1, `LISTEN`. Init and the shell hold the root, and no shipped program
    listens; only init's test fixtures do, on loopback. So the
    inbound case is a test-only shape. The outbound case is bounded by what our own processes dial, which the broker
    mediates. A share would only move which tuples lose TIME-WAIT at the cap, not prevent it. **The rule recorded:**
    before a remotely reachable listener ships, it gets a per-listener share of the table (a quarter of the cap),
    so one listener's peers can't take every entry. Linux has no per-peer share either; its `tcp_max_tw_buckets` is
    the same global cap and the same skip.
- **What changes with it.** `phase4_tcp_connect_stream_close` ticks the clock 10 times and then requires the entry
  gone (`test_harness.rs` 44310-44316). It ticks `TIME_WAIT_TICKS` times instead, a constant exported for the test.
  That follows the value; it doesn't loosen the check (the entry must still be gone after exactly the period). A new
  host-free check in the same scenario fills `TIME_WAITS` to the cap and requires the next close to skip TIME-WAIT
  and count one overflow.

**D1, decided by the PM (PM-STATE, 2026-12-07): option (a).** Exit and kill send what an explicit close sends: FIN,
or RST on unread data. Revokes and refused installs stay RST.
- (b), "RST always", was rejected: a peer would see every exit as an abort, and bytes sent just before the exit can be
  lost behind the RST.

## 2a. Ordering the close against everything else on the socket (840 §2)

**Main has no such ordering today.** `send_stream` and `shutdown_write` both release `inner` before they queue
(`tcp.rs` 439-488, 553-579). So a sender can advance `snd_nxt`, pause before its enqueue, and a close can queue its FIN
first. On main, "the FIN can't jump the data" is false.

**So this fix builds on K1, and needs its `tx` lock** (K1 THINK r4 §3a, landing before this fix):
- **One lock per socket** serialises every prepare-and-queue onto the wire: a send's data, `shutdown_write`'s FIN, a
  close's FIN or RST, and a revoke's RST.
- **Taken by try-and-yield, holding no other lock** (K1 §3a). So a close's FIN is queued wholly before or wholly after
  any send's data, and its sequence number covers that data.
- **The close path** is `release_net` → `close_connection` → the decision below. It takes `tx` first, then `inner`.
  - Under `inner`: read the state and `rx_queue`, decide by §2's table, and for a FIN, record it in `unacked` and
    advance `snd_nxt`, as `shutdown_write` does.
  - Then release `inner`, queue the segment, and release `tx`.
  - One function does this: `shutdown_write` becomes the FIN half of it, so there is one FIN path.
- **No double FIN, no skipped FIN:**
  - the state check under `inner` sends a FIN only from SYN-RECEIVED, ESTABLISHED or CLOSE-WAIT;
  - each of those moves the state on in the same critical section;
  - a second close or shutdown finds FIN-WAIT-1, FIN-WAIT-2, CLOSING or LAST-ACK and sends nothing.
- **A concurrent revoke** can't race the close for the last handle. `release_net` runs once, for whichever release
  drops the count to zero (`HandleCount`), so only one of the two runs the close.
- **The tick** holds an `Arc` it cloned from its snapshot, and may retransmit from it after the close removed the
  entry. §3 makes that harmless: a deleted connection's `unacked` is emptied under `inner` before it leaves the table,
  and `retransmit_due` on an empty queue sends nothing.

## 3. The orphan (840 §3)

**An orphan is a connection with no handle,** kept in `CONNECTIONS` until its FIN exchange ends.

**It is marked on the socket:** a field `orphan: AtomicBool`. Whoever clears it, by swapping `true` to `false`,
releases the orphan slot, exactly once.

**The count is admitted atomically:**
- `ORPHANS: AtomicUsize` is reserved by `fetch_update` (increment only while below `MAX_ORPHANS`, 64) **before** the
  close commits to a FIN.
- A failed reservation turns the close into a RST and a delete (Linux's behaviour at `tcp_max_orphans`).
- So two closes racing for slot 64 get one FIN and one RST, never 65 orphans.

**The clock.** Orphans need a live timer, so the feature is `tcp-close-fin = ["net-tick"]`.
- With `net-tick`, `net::tick` runs once a second in thread context with interrupts off (`net/periodic.rs` 1-27, 81).
- Without `net-tick` the tick stops after bring-up, so a deadline would never fire. That configuration can't build the
  feature.
- `ORPHAN_TICKS` is 60 ticks (60 s, Linux's `tcp_fin_timeout` default), counted in `tcp.rs`'s `CLOCK_TICKS`, the unit
  `RTO_TICKS` and `TIME_WAIT_TICKS` use.

**How an orphan ends.** Every path clears `orphan`, releases the slot, and takes the entry out of `CONNECTIONS`:
- **Normally:**
  - LAST-ACK plus the ACK of the FIN goes to CLOSED, and the entry is removed;
  - FIN-WAIT-2 plus the peer's FIN, or CLOSING plus the ACK, goes to TIME-WAIT. The tuple goes into `TIME_WAITS`, and
    the entry is removed.
- **Data after the close** (§2): RST, then deleted.
- **The deadline passes** (`tick`, under `inner`). If the state is still FIN-WAIT-1, FIN-WAIT-2, CLOSING or LAST-ACK:
  - set CLOSED, empty `unacked`, and send a RST;
  - remove the entry;
  - **put the tuple into `TIME_WAITS`** for `TIME_WAIT_TICKS`. That is the reuse guard after a forced end: a delayed
    old segment meets the TIME-WAIT input rule (§2), not a new connection on the same tuple.

  If the state has meanwhile become TIME-WAIT or CLOSED through the exchange, the deadline does nothing. Both run
  under `inner`, so exactly one of them ends the orphan.

**Memory.** An orphan keeps `unacked` (its unacknowledged data and the FIN) to retransmit. It drops `rx_queue`, and the
kernel TLS state, at the close.
- `unacked` is bounded per connection by the congestion window (`cubic.cwnd`), as every connection's is.
- So orphan memory is bounded by `MAX_ORPHANS` × the per-connection window bound.
- An orphan still counts toward its former owner's connection quota (`obj-quota`) until it ends. So closing doesn't
  free quota early.

**An accepted connection no one claimed** (one in a closing listener's accept queue) gets a RST, never an orphan.
- `close_listener` resets every queued connection, as K1 already does under `net-socket-lineage`; this fix makes it
  unconditional under `tcp-close-fin`.
- No process ever closed it, so the graceful-close policy doesn't apply.

## 4. Interactions

- **K1 (`net-socket-lineage`).** K1 is the prerequisite (`tx`, §2a). A revoke and a refused install stay K1's RST.
  K1's close drops the queues and the TLS state; here that applies to the RST and delete rows, and to the orphan's
  `rx_queue` and TLS.
- **Kernel TLS.** A graceful close of a kernel-TLS connection should send `close_notify` first. That is a follow-up:
  the browser's TLS is in user space and sends its own `close_notify`.
- **`socket_teardown`** (`test_harness.rs` ~4625-4655) checks the tables right after its legs, and requires the
  baseline in its pass line. The listener cleanup leg (51079-51129) does the same.
  - **Graceful-close legs (close, exit, kill)** first run their in-guest peer's side of the exchange: the peer reads
    EOF and closes.
  - Then they wait with a bounded loop: `yield_now` until `tcp::orphan_count() == 0` and the connection count is back
    at baseline. The bound is `ORPHAN_TICKS` + 5 ticks of `CLOCK_TICKS`.
  - That terminates either way: the exchange ends the orphan, or the deadline does. Only after that do they check the
    baseline.
  - The pass line gains `orphans=0`.
  - **The revoke leg and the listener leg** are RST paths, with no orphan. Their checks stay immediate.

## 5. Proof

**Kill-switch:** the feature `tcp-close-fin` (implies `net-tick`). Off means today's close, bit for bit:
- no FIN;
- no orphans;
- no TIME-WAIT input rule.

**Scenario `tcp_close_fin`** (kernel harness, in-guest peer), and its control `tcp_close_fin_off`, which has its own
expected results (840 §5):

| Leg | On | Off (asserted, not only "absent") | Catches |
|---|---|---|---|
| C1 close, nothing unread | The peer reads EOF. It closes; orphans 0; the tuple is in `TIME_WAITS` | The peer's read stays `EAGAIN` for the bound; no FIN; orphans 0 | No FIN at close |
| C2 close with unread data | The peer sees a RST | No RST; `EAGAIN` | A FIN despite lost data |
| C3 data, then close | The peer reads all the bytes, then EOF, in order | The bytes, then `EAGAIN` | A FIN ahead of data (needs K1's `tx`) |
| C4 exit, C5 kill (D1 (a)) | As C1, or as C2 with unread data | As C1's and C2's off results | Exit or kill not closing gracefully |
| C6 silent peer | The peer stops ACKing. At the deadline: a RST, orphans 0, the tuple in `TIME_WAITS` | No RST; orphans 0 | An orphan that lives forever; no reuse guard |
| C7 the cap | With 64 orphans held (peers silent), the 65th close sends a RST, and orphans stays 64 | No RST | An unbounded orphan table, a non-atomic reservation |
| C8 revoke (K1) | A RST | A RST (K1's, unchanged) | A revoke turned graceful |
| C9 data after close | The orphan gets payload: a RST, deleted | — | Taking data for no reader |
| C10 TIME-WAIT input | A retransmitted FIN for the tuple gets an ACK, not a RST; a SYN for it is refused | The FIN gets a RST; the SYN opens | The TIME-WAIT rule missing |
| C11 simultaneous close | Both sides close at once: CLOSING, then TIME-WAIT; orphans 0 | — | A simultaneous close stuck |

**Host tests:**
- **The close decision is a pure function:** (state, unread, reason, a reservation result) → (FIN | RST | nothing,
  orphan | delete). There is one case per row of §2's table, plus the cap-reservation failure.
- **The orphan reservation:** the ledger admits exactly 64 under contention, at most 16 per owner, and releases each
  slot once (§9: the build's ledger replaces the `fetch_update` counter).

## 6. Concurrency (pitfall bank; 840 §4)

| Class | This fix | Discriminator |
|---|---|---|
| CP-1, lock order | Every edge is listed in §9a's lock table (relay 896 item 5 adds `tx` → `OUTBOUND`, missing from r885's list). One direction: `tx`, `inner`, the tables, the leaves. Nothing takes `inner` under a table | Review against §9a's table; C3, C6, C12, C16–C19 |
| CP-37, IF-off net locks | The tick runs the deadline with interrupts off, in thread context, like every other net-lock taker. The close runs from `release_net` (IF off) | Unchanged: `net-tick`'s `compile_error!` excludes the IF-on harness scenarios |
| CP-54, unbounded work | The tick visits orphans within `TICK_BUDGET`, as any connection. An orphan is admitted only if what its retransmission queue **retains** is at most `ORPHAN_MAX_RETAINED` (64 KiB): every kept segment's whole payload allocation (a partly ACKed one counts whole), plus the queue's slots, measured after the FIN's slot is reserved (relay 885 item 2). An orphan gains nothing after its FIN (only ESTABLISHED sends), so this bounds the retained retransmission source: what one orphan holds, the payload one visit clones, and what its deadline frees; at most 64 orphans. It is not a bound on every transient allocation: a retransmission clones the payload and copies it again into the wire buffer, plus allocator overhead, a constant multiple of it (relay 896 item 2). A non-orphan's retransmit cost is unchanged by this build | C15 (the kernel measures a partial ACK's segment whole); C15b (the admission call site: a close whose queue retains more than the cap with the window under it resets); host tests `a_partial_ack_counts_the_whole_segment`, `the_byte_cap`; C7, C7g |
| CP-111, object work under a lock | The FIN or RST is queued after `inner` is released. A deleted socket's `rx_queue` and TLS state are dropped after both locks (K1's `ClosedParts`); an orphan's are handed out as `Served::Orphaned` and dropped in `finish_served`, after `tx` is released. The connection removed at retirement is dropped after `CONNECTIONS` | The `!cap_graph_held_here()` assertion in `release_net`; review |
| A close racing an in-flight send | Serialised by `tx` (§2a). C3 doesn't schedule the race (one CPU, by hand); it shows the order a held `tx` gives. K1's `tx` hand-off and its source test cover the race itself | C3; K1's hand-off test |
| Two closes of one connection (two handles, or close then exit) | Admission is idempotent: a connection already an orphan keeps its slot and its first deadline, and reserves nothing more | C1b (one slot after both closes). The host test `release_matches_reservations` covers only the ledger's arithmetic, not the kernel's idempotent close (relay 885 item 8) |
| Removers racing each other and a new connection on the tuple | §9a's rule: the owed retirement is recorded under `inner` before any removal, and one function (`retire`) removes and honours it in one step under `CONNECTIONS`. Which remover runs first stops mattering | C17, C18, C19 (forced by seams, one CPU); host tests of the record and the remover's decision. A true two-CPU race is covered by §9a's argument, not a leg |
| A close vs the tick's cloned `Arc` | `unacked` is emptied under `inner` before removal, so a stale retransmit sends nothing | C6: no segment after the deadline's RST (`after:none`). No host test: the host crate has no `TcpSocket` (relay 896 item 8) |
| Deadline expiry vs the exchange reaching TIME-WAIT | Both under `inner`: one of them ends the orphan | C6, C11 |
| Closes racing for the last orphan slots | One `ORPHAN_LEDGER` lock: global cap 64, 16 per owner | C7, C7g; host test `racing_reservations_admit_exactly_the_cap` |
| Slot release exactly once | The caller whose `retire` removed the socket releases its slot; the `orphan` swap stays as the guard | Orphans 0 after every leg, and after C18, C19. Not host-tested: the host tests cover the ledger, not the kernel's swap |

## 7. I-14, gate, review

- **I-14.** There is no driver change. The kernel's own DHCP and ARP are untouched.
- **Gate:** `full-alone` if it touches `process.rs`. I'd keep the change to `tcp.rs` and the harness, so it is
  quick-tier eligible.
- **Review:** contained kernel code, so GPT-6-Luna, high. Muse reads it too, as Claude-authored network code.
- **Prior art:** §7a.

## 7a. Prior art (survey)

**The rules** come from RFC 9293 §3.10.4 (the CLOSE call) and RFC 1122 4.2.2.13 (a close with unread data resets).
- I couldn't reach rfc-editor.org from this session.
- §2's quotations follow relay 840's reading of the raw RFC text (RFC 9293 from line 3124; RFC 1122, lines 5123-5160).
- The next read should check them against the source once more.

| Source | What it does on close | Licence (GitHub API, 2026-12-13) | Alive? | Fit | What we take |
|---|---|---|---|---|---|
| smoltcp (`smoltcp-rs/smoltcp`), `src/socket/tcp.rs` at `7de37764f7` | `close()` "Close the transmit half": SYN-RECEIVED and ESTABLISHED go to FIN-WAIT-1, CLOSE-WAIT to LAST-ACK ("needs to be explicitly closed with a FIN"); SYN-SENT and LISTEN go straight to CLOSED. `abort()` "instantly closes the socket. One reset packet will be sent". (Read from the raw file at that commit, lines 1162-1201.) | 0BSD | Active: last commit `7de37764f7` on 2026-11-24; not archived | Close: a Rust, `no_std`, single-owner socket model, like ours | The design: our close and reset paths map onto its `close()` and `abort()`, state for state. Our extra is the orphan: smoltcp's owner keeps the socket until it reaches CLOSED, and our process has gone |
| FreeBSD (`freebsd/freebsd-src`), `sys/netinet/tcp_usrreq.c` | The BSD close path: a graceful FIN, and the connection is left for the stack to finish after the descriptor is gone. That is the "orphan" model, bounded by the FIN-WAIT-2 timeout | `NOASSERTION` on GitHub (BSD-family licences per file) | Active: last commit `7b03bbd0b2` on 2026-12-12; not archived | Close: the same ownership split as ours (the process goes, the connection stays until the exchange ends) | The design: the bounded orphan and its timeout. No code |
| Linux (`tcp_close`) | FIN, or RST when unread data is discarded; `tcp_max_orphans` and `tcp_fin_timeout` bound the orphans | GPL-2.0 | — | — | Principle only, never copied. It is the source of the 64-orphan cap idea |

**Nothing is vendored.** The fix is a small change to our own close path, so the survey is for the semantics.

**The FreeBSD row describes its design from the BSD literature, not from a fetched file:** I didn't read
`tcp_usrreq.c` this session. The design read should confirm the row, or the build should read the file.

## 8. Steps

1. The design read of this r2. The PM's routing, after K1's.
2. The build after K1 lands: branch-only, then a PR.

## 9. Build notes (where the build differs from this note, and why)

The build is on `backup/tcp-close-fin-build`, on top of K1 (`claude/k1-dial-socket-lineage`, PR #235).
- **The close is K1's hand-off.** A close is a `PENDING_CLOSE` request served by whoever holds `tx` (K1 r5), so the
  graceful decision runs under `tx` and `inner` as §2a says, and a close still never waits. The deadline is a third
  request kind, `PENDING_EXPIRE`, set by the tick while it holds `tx`, so its own guard serves it.
- **The feature implies K1** (`tcp-close-fin = ["net-tick", "net-socket-lineage"]`), since §2a needs `tx`.
- **TIME-WAIT's length and cap are behind the feature too**, so off is today's 10 ticks, uncapped. **What "off"
  equals (relay 885 item 7):** with `tcp-close-fin` off and K1 (`net-socket-lineage`) on, the close is K1's close,
  bit for bit; with both off, it is main's. The control scenario keeps K1 on, so it shows the first. K1's close is
  not main's (a close while a send holds `tx` is handed over and served at its release, where main's closes at
  once); that difference is K1's, reviewed in #235, not this feature's.
- **The orphan's quota (§3's last memory bullet) is not as written.** The connection quota (`obj-quota`) is charged
  per handle and released when the handle goes, so a closed connection's orphan no longer counts toward its former
  owner's quota. Closing does free quota early. What bounds orphans instead (relay 874):
  - the `ORPHAN_LEDGER`: 64 globally and **16 per owner**, so one process can't take every slot;
  - **a byte cap**: a connection becomes an orphan only if its retransmission queue retains at most 64 KiB (payload
    allocations, a partly ACKed segment whole, plus the queue's slots); above that its close resets (relay 885 item 2:
    r874's version measured the sequence window, which a partial ACK shrinks while the whole segment stays);
  - each slot is released exactly once (`release` refuses an owner with none reserved, host-tested).
- **A second close of an orphan reserves nothing** (relay 874 item 1). Two handles to one connection, or a close then
  an exit, used to take two slots and leak one; admission now checks `orphan` first and keeps the first deadline.
- **One function removes a connection, and honours what it is owed** (relays 874 item 4, 885 item 3, 896; §9a).
  r885 made each retirement one step but left several removers, so another path could remove the connection before
  the retirement ran. A passive open on a tuple in TIME-WAIT is refused (`Busy`); our own active open supersedes
  the entry.
- **The refused SYN's reset is RFC 9293's form** for a segment without ACK: `RST|ACK`, SEQ 0, ACK the SYN's SEQ plus
  its length plus one. A SYN|ACK to a tuple in TIME-WAIT answers no SYN of ours, so it is dropped (host-tested).
- **The legs run the real paths now** (relay 874 item 7): C1 and C1b close through the syscall body
  (`socket_close_for`), C4 exits a real process holding the socket, C5 kills one, and C8 revokes a NetDial parent.
  C7 fills one owner's share and C7g the global cap; C13 fills TIME-WAIT to its cap; C14 times TIME-WAIT.
  C1b's two closes run on one tick, so the kept first deadline is shown by source, not by the leg.
- **C4 and C5 tell an early release from a late one** (relay 885 item 6). Teardown releases a process's sockets in
  `close_net`, before it wakes waiters; the `Detached` drop after it would release them anyway, so a leg that only
  looks after the reap can't see `close_net` removed. A test-only count, `FALLBACK_TCP_RELEASES`, counts TCP sockets
  the drop released; C4 and C5 require it unchanged (`early`). Removing `close_net` from exit or kill makes it
  `late`.
- **C15 and C16** (relay 885 items 2, 3): C15 sends 1000 bytes, ACKs 999, and requires the window 1 and the whole
  segment counted as retained. C16 ends an exchange on a socket that still has its handle (`shutdown_write`, then
  the peer's ACK and FIN) and requires it out of the table and in TIME-WAIT at once, then its close silent.
- **The TIME-WAIT SYN refusal answers with a RST**, and is counted (`time_wait_syns_refused`).
- **The scenario is kernel-only**, against an injected peer, with the periodic tick held off and ticked by hand.
- **C10's control** uses a listener on the tuple's port, so off the SYN opens (`synack`), as the table says.
- **`socket_teardown` is unchanged:** its kernel doesn't enable `tcp-close-fin`, so its legs see today's close. Its
  orphan wait (§4) is needed only when the feature joins a set that scenario runs on.
- **`phase4_tcp_connect_stream_close`** can't be built with `net-tick` (`net/periodic.rs`'s `compile_error!`), so the
  change to tick `TIME_WAIT_TICKS` there is inert today; it keeps the leg right if that changes.
- **A new connection supersedes a TIME-WAIT entry** (§2's pressure analysis): `insert_connection` removes the tuple's
  entry. Leg C12 reopens C11's tuple while it is in TIME-WAIT and requires the entry gone and the handshake done.

## 9a. Retirement: one remover, an owed retirement recorded first (relay 896)

**Status:** the design (`e2f76ba4f`, read by the PM before the code), then built; where the build differs, it says so.

**Why r885's version was wrong.** It made each retirement atomic (remove and insert, one step under `CONNECTIONS`),
but there were still several removers. Completion set TIME-WAIT under `inner`, released it, and only then retired.
In that gap any other terminal path could remove the connection with a plain removal: a local close (which sees
TIME-WAIT and deletes silently), a peer's RST cleanup, or the deadline's. Then neither table held the tuple, a
passive open could take it, and the late retirement skipped its insert because the tuple was taken. A lock inside
the retiring helper can't close a gap that another remover opens before the helper starts. Ordering the removers
against each other would mean patching each interleaving in turn. Instead, the structure changes so that the order
of removers stops mattering.

### The rule

1. **Every connection carries an owed retirement**: unset, `None`, or `TimeWait(seq, ack)`. It is recorded
   **once**, by the first path that moves the connection to a terminal state (TIME-WAIT or CLOSED). It is recorded
   **under `inner`, in the same critical section as that state change**; a later terminal path leaves it as it is
   (first writer wins). All writers hold `inner`, so the writes never race. It is kept in three atomics on the socket
   (`retire_kind`, `retire_seq`, `retire_ack`), written seq and ack first, then the kind with `Release`, so it can
   be read without `inner`.
2. **Exactly one function takes a connection out of `CONNECTIONS`**: `retire(socket)`. Every path that ends a
   connection calls it, after it has recorded and released `inner`. Under `CONNECTIONS` it:
   - removes the table's entry for the tuple only if that entry is this socket (identity);
   - if it removed the socket and the owed retirement is `TimeWait`, inserts the TIME-WAIT entry in the same step
     (taking `TIME_WAITS` under `CONNECTIONS`; at the cap the entry is skipped and counted, §2);
   - otherwise does nothing. A second caller finds the socket gone and does nothing.

   After `CONNECTIONS` is released, the caller that removed the socket releases its orphan slot, if it holds one
   (the `orphan` swap stays as the guard). The removed `Arc` is dropped after both.
3. **Why it holds.** The owed retirement is recorded before any removal can happen. Every remover first takes
   `inner` for its own terminal step, after the recording path released it, so its acquire of `inner` orders it
   after the record, and its later `Acquire` load of the kind sees it. Removal and the TIME-WAIT insert are one step
   under the lock `insert_connection` holds while it checks both tables. So a passive open on the tuple finds either
   the old connection (`Busy`) or the entry (`Busy`), whichever path removed it, whenever. No path can remove a
   connection without honouring what it is owed. A kind not yet set is handled in point 4.
   **Caller by caller (the PM's read of `e2f76ba4f`, item 1).** Every call of `retire`, and the `inner` section that
   comes before it in the same thread:
   - **completion** (receive): it is the recorder. It records under `inner`, releases it, then calls `retire`;
     program order.
   - **`end_orphan_if_done`**: called after the peer-RST arm (which took `inner` and recorded) and after the receive
     block (which took `inner`); it also takes `inner` again to read the state.
   - **`finish_served`**: retires only a `Served::Deleted`, which only `serve_locked` produces, from
     `close_and_record` inside its `inner` section (the close's delete rows, `close_locked` for every reset, the
     deadline). A deadline that finds the exchange already over returns `Served::Nothing` and retires nothing.
   - **`remove_connection(tuple)`** (the abandon path): it takes **the entry's `inner`**, records `None` there if
     nothing is recorded, releases it, then calls `retire`.
   - **A second call for a socket another path made terminal** (the completion's own `retire` after a close's, a
     deadline's after a RST's): that caller took `inner` for its own terminal step, whether its record won or lost.
   - **`retire_for_test`**: test-only, and deliberately unrecorded (C20, below).

   So every caller is either the recorder itself (its own program order), C20's deliberate test call, or a path that
   took `inner` after the recorder released it (relay 908's wording note). The atomics would
   carry it even without that: the record is written once (writers are serialised by `inner`), the numbers before
   the kind, and the kind with `Release`; a reader whose `Acquire` load sees the kind set also sees the numbers. A
   reader that saw nothing recorded would take the unrecorded path below, which is safe.
4. **Nothing recorded is defined, not asserted (the PM's item 2).** `retire` on a connection whose terminal step
   recorded nothing is a caller's defect. In every build it then **keeps the connection in the table**: its tuple
   stays held, so TIME-WAIT exclusion can't be lost, and a later, recorded retirement removes it. Removing it
   instead could drop an owed entry, and inserting one would need numbers no one recorded. It is counted per call (`retire_unrecorded()`) and logged the first time. Host test: `retire_keeps`; leg **C20** retires an unrecorded
   connection and requires it kept and counted once, then abandons it properly and requires it gone
   (`kept/1/gone`). Keeping is containment, not cleanup: nothing retries, so a connection kept this way stays until
   a recorded retirement reaches it (relay 908's note); with `apply_event` gone, no path in the tree leaves one
   unrecorded.
5. **RFC 1337 falls out of it.** A RST reaching a connection already in TIME-WAIT (in the gap, before its entry
   exists) can't erase the owed retirement: the entry is still inserted.

### Who records what

Every terminal transition with the feature on. "Removes" names the call to `retire` and when it runs. There is no
other way to set a terminal state: `TcpSocket::apply_event`, a public state-machine setter with no caller that
would not record, is compiled only without the feature (relay 908 item 3).

| Path | From state | Terminal state, set under | Records (first writer only) | Removes |
|---|---|---|---|---|
| Exchange completes: peer's FIN (our FIN ACKed) | FIN-WAIT-1, FIN-WAIT-2 | TIME-WAIT, `inner` (receive) | `TimeWait(snd_nxt, rcv_nxt)` | `retire`, right after `inner`; any socket, handled or orphan |
| Exchange completes: our FIN's ACK | CLOSING | TIME-WAIT, `inner` | `TimeWait(snd_nxt, rcv_nxt)` | as above |
| Our FIN's ACK | LAST-ACK | CLOSED, `inner` | `None` | orphan: `retire` right after `inner`; handled: at its close |
| Orphan's deadline (`PENDING_EXPIRE`) | FIN-WAIT-1/2, CLOSING, LAST-ACK | CLOSED, RST sent, `tx` + `inner` | `TimeWait(seq, ack)` of the RST | `retire` in `finish_served`, after `tx` |
| Peer's RST | any but TIME-WAIT-owed | CLOSED, `inner` | `None` | orphan: `retire` right after `inner`; handled: at its close |
| Peer's RST in SYN-RECEIVED (half-open) | SYN-RECEIVED | CLOSED, `inner` | `None` | taken from the listener's half-open queue, then closed (`close_connection`), whose served close calls `retire` |
| Peer's RST in the completion gap | TIME-WAIT | CLOSED, `inner` | nothing (`TimeWait` already) | as for a peer's RST; the entry still goes in |
| Data reaching an orphan (`PENDING_RESET`) | FIN-WAIT-1/2 | CLOSED, RST sent, `tx` + `inner` | `None` | `retire` in `finish_served` |
| Other `PENDING_RESET`s: a revoke (K1), a listener's cleanup of its queued connections, a half-open's expiry, a refused accept | any | CLOSED, RST sent, `tx` + `inner` | `None` (or nothing, if already owed) | `retire` in `finish_served` |
| Close, a row that deletes (§2), `PENDING_CLOSE` | any but TIME-WAIT | CLOSED (RST or silent), `tx` + `inner` | `None` | `retire` in `finish_served` |
| Close of a socket in TIME-WAIT (in the gap or after) | TIME-WAIT | CLOSED, silent, `tx` + `inner` | nothing (`TimeWait` already) | `retire` in `finish_served`: inserts the entry if the completion's call hasn't yet; a no-op if it has |
| TLS seal or open failure (send, receive) | ESTABLISHED | CLOSED, `inner` | `None` | at its close (the socket keeps its handle) |
| Abandoned before use: a failed active open, an install that failed after creation (the five `remove_connection(tuple)` sites in `syscall.rs` and `happy_eyeballs.rs`) | SYN-SENT, or any, unexchanged | none | `None` | `remove_connection(tuple)` itself, with the feature: it looks the entry up, records `None` on it if unset, and calls `retire` (so the five call sites are unchanged; built this way instead of a new `abandon`) |

**Enforced by structure, not text (relay 908 item 4).** The table is a private static of its own module,
`kernel/src/net/tcp_connections.rs` (`tcp::connections`), so no other code can name it; the compiler refuses. The
module's public operations are the whole of what can be done to the table:

| Operation | Compiled | Does |
|---|---|---|
| `insert` | always | the one way in (with the feature, the TIME-WAIT check of §2) |
| `retire` | with the feature | the one way out (this section) |
| `remove`, `remove_this` | only without the feature | main's and K1's removers |
| `get`, `len`, `snapshot` / `round_snapshot` | always (the last two by `net-tick`) | copy out; cannot change the table |

xtask's `tcp_connections_have_one_remover` holds the module's public surface to exactly this list, names and `cfg`
attributes, and fails if the module exports anything else or any other kernel file names `CONNECTIONS`. So a new
operation, or an old remover compiled with the feature under any predicate other than exactly
`not(feature = "tcp-close-fin")`, fails it until it is classified there. Two real plants failed it: a public `clear`
that assigns a new table, and `remove` under `any(feature = "tcp-close-fin", not(feature = "net-socket-lineage"))`.
What the test does not check is the body of a listed reader; the module is about 100 lines and its readers only
copy out, which review holds.

**Without the feature** nothing changes: completion inserts the entry under `inner` and the socket stays in the
table until its close, as on main (K1's close path when K1 is on).

### Locks, every edge (with the feature)

| Held | Then taken | Where |
|---|---|---|
| `tx` | `inner` | close, deadline, reset served under `tx`; send; shutdown; tick's retransmission |
| `tx` | `OUTBOUND` | a FIN, RST, data or retransmission queued while `tx` is held (`enqueue_tcp_segment`) |
| `inner` | `ORPHAN_LEDGER` | orphan admission at close |
| `CONNECTIONS` | `TIME_WAITS` | `retire`; `insert_connection` |
| `CONNECTIONS` | `CONNECTION_CURSOR` | the tick's round |
| `LISTENERS` | `LISTENER_CURSOR` | the tick's round |
| `TIME_WAITS` | `TIME_WAIT_CURSOR` | the tick's reaper |

Taken alone (nothing held, nothing taken under them): a listener's `accept_queue` and `half_open`; `OUTBOUND`
(the pump and the TIME-WAIT input path release their table first); `ORPHAN_LEDGER` at release (after `retire`'s
`CONNECTIONS`); `LAST_WIRE_EGRESS`; and the test-only `RACE_CLOSE`, `close_seam::ARMED` and the harness's
`SEAM_PASSIVE` (relay 908 item 6). `ARMED` is released before its hook runs, and `SEAM_PASSIVE` is taken after
the passive open returns; neither is held across another lock. The atomics of the owed retirement are not locks.
`insert_connection` reads the socket's state before `CONNECTIONS`, and `retire` reads the owed retirement from
atomics, so nothing takes `inner` under a table. Every edge goes from `tx` to `inner` to the tables (`CONNECTIONS`
or `LISTENERS`, then `TIME_WAITS`), to the leaves (`OUTBOUND`, `ORPHAN_LEDGER`, the cursors): one direction, so
no cycle. The build checks this list against the source again; a new edge goes in this table or is a defect.

### Tests the build adds

- **Host (`tools/action-logic-tests`)**: the owed-retirement record as a pure type in `tcp_close_logic`
  (`Owed::record`, first writer wins) and the remover's decision (`retire_inserts(removed, owed)`). Every order of
  the three relay-896 sequences' recorders (completion, local close, peer's RST, deadline) gives the owed
  retirement the first recorder chose, and the remover inserts the entry iff it removed and `TimeWait` is owed.
- **Kernel seams** (test-only, like K1's `lineage_seam`): a hook at the completion gap (after `inner`, before its
  `retire`) and one at the deadline gap (after `tx`, before `finish_served`). Armed for one port, the hook runs a
  second terminal path on the same CPU, at that point, so each interleaving is forced, not hoped for:
  - **C17**: a handled socket's completion gap, then its local close: then the tuple is in TIME-WAIT, the
    connection gone, a passive open on the tuple refused (`Busy`), and the late completion `retire` a no-op;
  - **C18**: an orphan's completion gap, then a peer's RST: the entry present, the slot released once
    (orphans 0);
  - **C19**: an orphan's deadline gap, then a peer's RST: the entry present, the slot released once.

  Each leg's line fails if any remover skips the owed retirement (`no_tw`, or the passive open admitted).
- **Item 8's gaps:**
  - **C6** counts every segment after the first RST and requires none (`after:none`), so a retransmission after
    the deadline's RST fails it.
  - **C15b** drives the admission call site: it grows the congestion window by sending and ACKing, then sends a
    segment ACKed but for its last byte and more behind it, so the window stays under 64 KiB while the queue
    retains more. The close must reset (`rst:0`). Measuring the window at that call site would keep it as an
    orphan.
  - The "close vs the tick's cloned `Arc`" row cites C6's new count, not a host test (the host crate has no
    `TcpSocket`).

### What stays source-only

The kernel legs still run only in CI (no QEMU here), so the kernel mutations are argued, not run, until a CI run
with a mutated kernel. The seams force one CPU's interleavings; a true two-CPU race at the same points is covered by
the rule's argument (point 3), not by a leg.

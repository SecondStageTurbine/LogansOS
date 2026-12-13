<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: tcp-close-fin THINK design read

Reviewed `docs/THINK-2026-12-07-tcp-close-fin.md` at `a1a4bff8f` (r2), as dispatched. This is a design review only; no code was changed and no build, host test, or QEMU run was performed. The raw RFC text and smoltcp source were read during this review. The semantic-search API was unavailable; I used direct reads.

## 1. Close table vs RFCs — FAIL (table needs revision)

RFC 9293 §3.10.4, raw RFC text lines 3124 onward, says CLOSE in SYN-SENT deletes the TCB and returns; it does not prescribe sending an immediate RST. The table instead says to send RST (`THINK` §2, `docs/THINK-2026-12-07-tcp-close-fin.md:43`). For SYN-RECEIVED, RFC 9293 requires FIN and FIN-WAIT-1 when there are no pending SENDs, or queuing CLOSE until ESTABLISHED otherwise; the table has no SYN-RECEIVED row or deferred-close rule (`THINK` §2, lines 37–43). `shutdown_write` accepts ESTABLISHED and CLOSE-WAIT only, and rejects SYN-RECEIVED (`kernel/src/net/tcp.rs:553–563`).

The unread-data action is sound for this half-duplex close: RFC 1122 §4.2.2.13, raw RFC text lines 5123–5160, says a host implementing half-duplex close SHOULD send RST when data is pending at CLOSE or arrives after CLOSE. The table covers queued `rx_queue` data (`THINK` §2, line 40), but the receive-path behavior for data arriving after close needs an explicit implementation rule: the current closing-state match falls through to Invalid rather than sending RST (`kernel/src/net/tcp.rs:1245–1284`).

The FIN-WAIT-1 handling can represent simultaneous close: peer FIN before our FIN ACK gives CLOSING, and ACK of both FINs gives TIME-WAIT (`kernel/src/net/tcp.rs:1245–1262`, `1274–1277`). However, the table does not state this transition. It also omits explicit CLOSING and TIME-WAIT rows (`THINK` §2, lines 37–43). RFC 9293 §3.10.4 says CLOSE in TIME-WAIT returns “connection closing”; RFC 1122 §4.2.2.13 requires active close to remain in TIME-WAIT for 2×MSL (raw lines 5123–5160). The design must retain that entry and define repeated-FIN handling; the current receive match has no TIME-WAIT arm (`kernel/src/net/tcp.rs:1279–1288`).

## 2. Reusing `shutdown_write`; last-handle close — FAIL (ordering is not established)

`shutdown_write` correctly advances ESTABLISHED→FIN-WAIT-1 or CLOSE-WAIT→LAST-ACK, records one FIN in `unacked`, and makes repeat calls in FIN-WAIT-1/2 or LAST-ACK no-ops (`kernel/src/net/tcp.rs:553–579`). That state guard prevents a sequential second FIN. It does not alone prove the proposed last-handle path safe: both `send_stream` and `shutdown_write` release `inner` before enqueueing to OUTBOUND (`kernel/src/net/tcp.rs:439–488`, `553–579`). There is no `tx` lock in the reviewed main source (`kernel/src/net/tcp.rs:27–60`, `282–305`). A sender can advance `snd_nxt`, pause before enqueue, then close can enqueue the FIN first. The asserted K1 `tx` serialization is therefore a dependency that must be specified and present before this fix (`THINK` §4, lines 75–78); it is not an existing property of main.

The last-handle path is a reasonable choke point: `release_net` acts only when the handle count reaches zero and runs outside CAP_GRAPH (`kernel/src/sched/process.rs:2223–2247`). The note does not define how it serializes close against an in-flight send or a concurrent tick/revoke, so “cannot double-send or skip the FIN” remains unproved.

## 3. Orphans, bounds, tuple reuse, accepted queue — FAIL (lifecycle holes)

The 64-entry cap bounds orphan count only if reservation and insertion are atomic. The note does not specify that synchronization (`THINK` §3, lines 57–71). It does not give `ORPHAN_TICKS` or its clock units, and `tick` stops after bring-up when `net-tick` is off (`kernel/src/net/periodic.rs:40–46`; feature declaration `kernel/Cargo.toml:2418–2425`). A deadline serviced only by `tick` is not a bound in that configuration. A count cap also does not by itself bound retained per-socket `unacked` payload memory; the note only explicitly drops `rx_queue`.

While present in `CONNECTIONS`, an orphan blocks a duplicate tuple because `passive_open` checks the table and `insert_connection` rejects an existing tuple (`kernel/src/net/tcp.rs:736–743`, `1415–1426`). The note does not define the post-deadline reuse guard: it proposes RST then removal (`THINK` §3, lines 65–69), after which a new connection may reuse the four-tuple while delayed old segments remain possible. Nor does it define how timer work holding an old `Arc` is prevented from retransmitting after the tuple has been reused. TIME-WAIT protects only the normal FIN exchange path, not the timeout removal path (`kernel/src/net/tcp.rs:1286–1288`, `1507–1515`).

Accepted-but-unclaimed connections are not addressed by “half-open listeners unchanged.” `close_listener` drains accepted queue entries with `close_connection`, but resets half-open entries separately (`kernel/src/net/tcp.rs:769–795`). The design must say whether an unclaimed established connection gets RST or becomes an orphan; it must not accidentally acquire the graceful user-close policy.

## 4. Lock order, interrupt context, concurrency classes — FAIL (pitfall map incomplete)

The note lists CP-111, CP-1 and CP-54 (`THINK` §6, lines 112–118), but its claimed `tx → inner → OUTBOUND` order has no `tx` lock on main, as noted in item 2. It does not document the table/inner/OUTBOUND order for orphan admission, removal, or timer expiry, nor the reservation needed to enforce the cap. Races needing a discriminator include concurrent send/close enqueue order, close vs tick's cloned socket snapshot, expiry vs ACK/FIN transition to TIME-WAIT, and two closes racing for orphan slot 64.

`net-tick` runs in thread context with interrupts disabled, not in an interrupt handler; bring-up callers can run `net::tick` with interrupts enabled (`kernel/src/net/periodic.rs:17–27`, `108–123`; `kernel/src/drivers/net/rtl8125.rs:1255–1259`). The note does not state which contexts service orphan deadlines, whether all feature configurations have a live timer, or how it preserves CP-37. `TICK_BUDGET` exists under `net-tick` and bounds table visits (`kernel/src/net/tcp.rs:1005–1058`), but no orphan-specific accounting/removal interaction is specified.

## 5. C1–C8, off control, `socket_teardown` — FAIL (baseline timing is incompatible)

The proposed legs each name a relevant behavior (`THINK` §5, `docs/THINK-2026-12-07-tcp-close-fin.md:92–110`): C1 FIN/EOF, C2 RST for unread data, C3 data-before-FIN, C4 exit and C5 kill per D1, C6 deadline cleanup, C7 cap fallback, and C8 revoke RST. With the fix off, C1, C2, C3, C4 and C5 fail their expected peer-visible FIN/RST; C6 and C7 fail their expected timeout/cap RST behavior because today's close removes the socket without either segment; C8 is only valid with K1, whose revoke reset behavior is an explicit prerequisite. The control should assert those absent behaviors as well as no orphan state; only C1 currently spells out an off observation (`THINK` §5, lines 94–107).

The existing `socket_teardown` checks table counts immediately after `_ipc_smoke()` (`kernel/src/test_harness.rs:4625–4645`) and requires the baseline in its pass string (`:4650–4655`). It does not wait for a FIN/ACK/FIN exchange or count orphans. The note says to wait, but does not specify a deterministic exchange/readiness loop or timeout (`THINK` §4, lines 79–82). Existing listener cleanup also expects immediate table baseline (`kernel/src/test_harness.rs:51079–51129`). These assertions must move after the exchange for graceful-close legs.

## 6. Prior art — PASS (within the stated scope)

The smoltcp claim is supported by the raw `src/socket/tcp.rs` at commit `7de37764f7`, lines 1164–1201: `close()` documents “Close the transmit half of the full-duplex connection”; SYN-RECEIVED/ESTABLISHED enter FIN-WAIT-1, CLOSE-WAIT enters LAST-ACK, and SYN-SENT/LISTEN go CLOSED. `abort()` documents “This function instantly closes the socket. One reset packet will be sent to the remote endpoint.” The cited range and 0BSD classification match the raw-source survey stated in `THINK` §7a, `docs/THINK-2026-12-07-tcp-close-fin.md:134–140`.

The FreeBSD row is explicitly identified as design-only and unread this session (`THINK` §7a, lines 137, 142–143); I did not read its source. Linux was read for principle only: raw `net/ipv4/tcp.c`'s `__tcp_close` distinguishes unread-data RST from normal `tcp_close_state`/FIN (`3149–3235`), and its orphan/FIN timeout controls are referenced at `3124` and `4543`. These support the stated principles, not code reuse. No prior-art code is proposed for vendoring (`THINK` §7a, lines 138–140).

## 7. Kill-switch and order after K1 — PASS (as a design requirement)

The note explicitly says `tcp-close-fin` off preserves today's close and has no FIN/orphans (`THINK` §5, `docs/THINK-2026-12-07-tcp-close-fin.md:88–90`). The feature is not yet declared in main (`kernel/Cargo.toml:2418–2425`), consistent with this being an unbuilt design. The note places the build after K1 lands (`THINK` §1 and §8, lines 8–11 and 145–148), and keeps revokes on K1's RST path (`§2` and §4, lines 42, 75–78). K1 is a prerequisite, not a change to implement ahead of that order.

Cleanup: no throwaway checkout/worktree or build output was created.

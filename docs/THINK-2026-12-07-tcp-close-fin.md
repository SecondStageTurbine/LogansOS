<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: a TCP close that tells the peer (FIN on close, RST on abort)

Status: scoping note, nothing built. By Seat D. Raised during K1 (2026-12-07): the kernel's close sends neither a FIN
nor a RST. The PM said it would record it as its own defect. This note scopes the fix and asks for one decision.

Source references are to `origin/main` @ `aea77739f`. `tcp.rs` is `kernel/src/net/tcp.rs`.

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

## 2. What a close should do (RFC 9293 §3.10.4; RFC 1122 4.2.2.13)

| Case | Send | Then |
|---|---|---|
| Explicit close, nothing unread | FIN (graceful) | The connection is **orphaned**: no handle, still in `CONNECTIONS`, retransmitting its FIN, until `LastAck → Closed` or `TimeWait` expiry |
| Explicit close with unread data in `rx_queue` | RST (RFC 1122 4.2.2.13: data would be lost) | Remove now |
| Process exit or kill | **Decision D1** | |
| Revoke, or a refused install | RST (K1 §3 and §3a: authority removed) | Remove now. K1 already does this under `net-socket-lineage` |
| A state with nothing to close gracefully (`SynSent`, `Closed`, already `FinWait*`/`LastAck`) | RST for `SynSent`, nothing otherwise | Remove now, or leave the orphan already closing |

**D1 (the one decision), what an exit or kill sends:**
- **(a) As an explicit close: FIN, or RST if there's unread data.** This is what Linux and the BSDs do: exit closes
  the descriptors normally. A crashed browser's server connections then end cleanly.
- **(b) RST always.** Simpler, with no orphans from exits. But a peer sees every exit as an abort, and the last
  bytes a process sent before exiting can be lost behind the RST if the peer hasn't read them yet.

**I recommend (a).** It is the expected behaviour, and the orphan machinery is needed for explicit close anyway, so
(b) saves nothing. A kill is still an exit for the peer.

## 3. The orphan

A graceful close needs the connection to outlive its last handle until the FIN exchange completes.
- **Where it lives:** in `CONNECTIONS`, as now. `tick` (1005) already retransmits every entry's `unacked` segments,
  the FIN included. The receive path already finishes the closing states.
- **What owns it:** nothing but the table. The orphan's `rx_queue` is dropped at the close (nobody can read it), and
  data that arrives later is answered with a RST (RFC 9293: data for a closed receiver).
- **How it ends:**
  - **normally:** `LastAck` + ACK → `Closed` → removed, or `FinWait2` + FIN → `TimeWait` → into `TIME_WAITS` and
    removed from `CONNECTIONS`;
  - **when the peer never answers:** retransmission today never gives up (`retransmit_due`, 1314). An orphan gets a
    bound: an orphan deadline, `ORPHAN_TICKS`, set at the close. When it passes, `tick` sends a RST and removes the
    entry. That is the analogue of Linux's `tcp_orphan_retries` / `tcp_fin_timeout`.
- **A bound on how many:** at most `MAX_ORPHANS` (64). A close past the cap sends a RST instead of a FIN, as Linux
  does at `tcp_max_orphans`. A process can't fill the table by closing.
- **Accounting:** an orphan still counts toward its owner's connection quota until it is gone (`obj-quota`), so a
  process can't escape its limit by closing and reopening fast.

## 4. Interactions

- **K1 (`net-socket-lineage`).** K1's `close()` under the feature drops the queues and the TLS state, and
  `reset_close` sends a RST for revokes and refusals. This fix changes only the explicit-close path and exit/kill (per
  D1). Revoke stays RST. The `tx` lock covers the FIN's prepare-and-queue the same way it covers a send's, so a FIN
  never jumps ahead of queued data.
- **`socket_teardown`** (`test_harness.rs` ~4631) requires the tables back at baseline right after close, exit, kill
  and revoke. With orphans, the close and exit legs must first complete the FIN exchange with their in-guest peer (it
  ACKs and FINs back), then check the tables. The revoke leg is unchanged (RST). The required line gains the orphan
  count at zero.
- **Kernel TLS.** A graceful close of a TLS connection should send a `close_notify` alert before the FIN. The kernel
  TLS state can seal it. I'd make that a follow-up, not this fix: the browser's TLS is in user space (rustls), and it
  sends its own `close_notify` before closing.
- **Half-open listeners.** These are unchanged. They already use `reset_and_close`.

## 5. Proof

**Kill-switch:** feature `tcp-close-fin`. Off means today's close, bit for bit: no FIN, no orphans.

**Scenario `tcp_close_fin`** (kernel harness, in-guest peer), with its control `tcp_close_fin_off`. Each leg names
the mutation it catches:
- **C1 close, nothing unread.** The peer sees FIN (EOF), then ACKs and FINs back. Orphans return to 0, and the tuple
  is in `TIME_WAITS` or gone.
  - Catches: no FIN at close.
  - Off: the peer sees nothing, and its read stays `EAGAIN` for the whole bound.
- **C2 close with unread data.** The peer sees a RST. It catches a FIN sent despite data being lost.
- **C3 data then close.** The peer sees all the data, then FIN, in order. It catches a FIN queued ahead of data.
- **C4 exit and C5 kill**, per D1:
  - (a): as C1 or C2;
  - (b): RST.
- **C6 silent peer.** The peer stops ACKing. The orphan ends at `ORPHAN_TICKS` with a RST, and the count returns to
  0. It catches an orphan that lives forever.
- **C7 orphan cap.** With `MAX_ORPHANS` open orphans, the next close sends a RST. It catches an unbounded orphan
  table.
- **C8 revoke** (with K1). Still a RST. It catches revoke turned graceful.

**Host tests:** the close decision is a pure function of (state, unread, reason, orphan count) → (FIN | RST |
nothing, orphan | remove). One test per row of §2's table.

## 6. Concurrency (pitfall bank)

| Class | This fix | Discriminator |
|---|---|---|
| CP-111, object work under a lock | `release_net` runs outside `CAP_GRAPH` (its witness stays). The FIN enqueue happens after `inner` is dropped, as in `shutdown_write` | The existing `!cap_graph_held_here()` assertion |
| CP-1, lock order | No new lock. The FIN goes through `tx` (with K1) → `inner` → `OUTBOUND`, the send path's order | Review |
| CP-54, unbounded work | `tick` visits orphans inside its existing budget (`TICK_BUDGET`) | C6 and C7 |

## 7. I-14, gate, review

- **I-14.** There is no driver change. The kernel's own DHCP and ARP are untouched.
- **Gate:** `full-alone` if it touches `process.rs`. I'd keep the change to `tcp.rs` and the harness, so it is
  quick-tier eligible.
- **Review:** contained kernel code, so GPT-6-Luna, high. Muse reads it too, as Claude-authored network code.
- **Prior art:** RFC 9293 and RFC 1122 for the rules. Linux's orphan bounds (`tcp_max_orphans`, `tcp_fin_timeout`)
  are read for the principle only. Nothing is borrowed.

## 8. Steps

1. The PM decides D1 and where this sits in the order. It builds after K1, since both touch `tcp.rs`'s close.
2. The build, branch-only while landing mode lasts.

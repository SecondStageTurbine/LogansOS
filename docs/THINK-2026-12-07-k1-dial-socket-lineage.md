<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: K1, network objects belong to the dial capability that made them

Status: design note, revision 5 (with relay 860's wording notes). By Seat D. K1 is the first of N2's kernel items; the PM put it first as its own
kernel change.

**Revisions:**
- **r1** (`e57dfbd6`) was read by relay 776 (Chad, `Plans/RETURN-2026-12-07-k1-dial-socket-lineage-design-chad.md`).
  Verdict: FAIL at design scope. The dial rights rule and the install-race handling passed. What failed:
  - the broker's listener escape;
  - an untrue I/O claim;
  - a scenario that couldn't produce its own observations;
  - the pitfall mapping.
- **r2** (`cddfdff5`) answered each of those, marked "(776 §n)" where it lands.
- **r3** (this one) answers relay 795 (Chad's re-read, `Plans/RETURN-2026-12-07-k1-think-reread-chad.md`).
  Closed there: listeners, the pitfall map, and the install slot ABA. Open:
  - the send contract (§3a: the `tx` lock);
  - accept (§3a);
  - the seams on one CPU (§6);
  - the T10/T11 rights;
  - the stale-index probes (§6).

  r2 also took the PM's item 4 (2026-12-07, 04:22): a wildcard dial capability must not be able to listen.
- **r4** (this one) answers relay 810 (Chad's second re-read, `Plans/RETURN-2026-12-07-k1-think-reread2-chad.md`).
  Everything else closed there. Open:
  - how a contended `tx` waits with interrupts off, and why that can't deadlock or starve against a revoke (§3a,
    "Taking `tx`"; §8; the one-CPU scenario in §6);
  - accept between a revoke's graph removal and the listener's deferred close (§3a, the accept table; leg T11i).
- **r5** (this one) answers relay 842 (Jarvis's review of the r4 build, `Plans/RETURN-2026-12-13-k1-build-jarvis.md`),
  marked "(842 Fn)" where it lands. **The design was wrong in one place, and r5 changes it rather than bending the
  code:** r4 had every `tx` taker wait (yield and retry), and claimed no taker held another lock or ran in the egress
  pump. 842 F2 and F3 found two that do: the receive path, run by the pump, resets connections, and a nested reap
  closes sockets while holding filesystem locks. **In r5 a close or reset never waits for `tx`:** it is requested,
  and whoever holds `tx` serves it on release (§3a, "Taking `tx`"). Only a send and a shutdown wait. The other
  findings are code fixes, recorded where they land: the accept escape (F1), the retransmission after a reset (F4),
  the send errno (F5), the retirement row (F6), the off control (F7), the one-CPU frames (F8), the exact summary line
  (F9), and the T1/T2/T3/T4/T12 observations.

**About the code on this branch.** r3's build is on this branch (`9925d8b5`, `1b8b8183`, rebased to current main in
this revision). r4's changes are in the same range: the build is brought in line with this note, and the PM gets one
range. r5's code is two commits on the same branch after the reviewed range: the kernel fixes (`5cddcaf4`) and the
scenario fixes (`7bb3a0c0`).

Source references are to `origin/main` @ `18800bcc`, the baseline Chad read (r4's new references: `3ff30fcaf`).

## 1. The defect

`SYS_NET_DIAL`, `SYS_NET_LISTEN_TCP` and `SYS_NET_ACCEPT_TCP` (`kernel/src/arch/x86_64/syscall.rs` 6165-6265,
5957-6011, 6014-6040) mint network objects with full rights, `GRANT` included (`kernel/src/sched/process.rs`
315-329):
- **A dialled socket and a listener are new lineage roots** (`install_cap(.., None)`). So revoking the `NetDial` that
  authorised them reaches neither.
- **An accepted socket is a child of its listener,** with full rights.
- **So a holder of a GRANT-less `NetDial` can still mint objects it can hand on, and revoking its capability leaves
  them alive.**

**Chad's concrete escape (776 §1).**
1. The fetch broker derives a GRANT-less copy of the root with the generic `sys_derive`
   (`userland/fetch-broker/src/main.rs` 112-141). That copy keeps the root's wildcard host and port
   (`process.rs` 1341).
2. That copy passes the listen check, which wants `USE`, `DIAL` and the root pattern, not `GRANT` (5963).
3. A compromised broker listens, accepts a full-rights socket, and grants it on.
4. The launcher's revoke of the broker's capability reaches neither the listener nor the accepted socket.

## 2. The rules

Under the kernel feature `net-socket-lineage` (r1 called it `net-dial-socket-lineage`; renamed because it now covers
listeners too):

**R1. A dialled socket is a derived child of the exact `NetDial` that authorised the dial.**
- That is the capability whose handle the syscall checked. For the broker it is the per-request leaf
  (`fetch-broker/src/main.rs` 188-207), not the stored scope (776 §4).
- Its rights are `full_tcp_socket_rights()` with `GRANT` removed unless that `NetDial` has `GRANT`.
- Only the delegation right follows the capability. The socket's other rights are its own, and aren't intersected
  with `NetDial`'s different semantic namespace (776 §1 confirms).

**R2. A listener is a derived child of the `NetDial` that authorised the listen, with the same `GRANT` rule.**

**R3. An accepted socket is a child of its listener, as today, and keeps `GRANT` only if the listener has it.**

**R4. Listening needs a new `NetDial` semantic right, `LISTEN`, besides the root pattern.**
- The root is minted with `DIAL|LISTEN` (`|NON_PUBLIC` with `net-dial-public-only`).
- A capability derived without `LISTEN` can't listen, whatever its scope. The broker's request root and leaves are
  derived without it.
- This answers the PM's item 4 by splitting `LISTEN` from `DIAL`. It doesn't narrow the port: a broker needs any
  HTTPS port.
- Arthur's grants are concrete host:port scopes. They already fail the root-pattern check, and they also lack
  `LISTEN`.

**Why both R2/R3 and R4 (776 §1: "decide and say which").** R4 removes the broker's ability to listen at all. R2/R3
make any listener that a `LISTEN` holder makes non-delegable by default, and revocable with its capability. R4 alone
would leave the fixtures' and the shell's listeners as independent roots. R2/R3 alone would leave a compromised broker
able to listen, even though what it accepted couldn't leave. Together the rule is the same for every network object:
it belongs to the capability that made it.

**The consequences, for a holder without `GRANT`:**
- `SYS_GRANT` (9431), `SYS_TRY_GRANT` (7014) and spawn inheritance (2191) refuse each such object on the rights rule
  they already apply. `complete_grant` re-checks (`process.rs` 4248).
- `sys_derive` can't add `GRANT` back (`process.rs` 3735).
- A revoke of the `NetDial`, or of any ancestor, removes every dialled socket, listener and accepted socket below it
  under `CAP_GRAPH`, and releases them after the lock (§3a says what that does to I/O already in flight).
- Holders with `GRANT` (`init`, the shell, the fixtures) get the same rights as today. Their objects' ancestry
  changes: a revoke of their capability now reaches them (776 §4).

**The current holders, including the broker's derived copy (776 §1):**

| Holder | Capability | `GRANT` | Scope | Listen after K1 |
|---|---|---|---|---|
| `init` | root | yes | `*:0` | yes (`LISTEN`) |
| `shell` | root, inherited | yes | `*:0` | yes |
| `arthur` | shell-derived concrete scopes, granted | no | host:port | no (scope and right) |
| `fetch-broker` request root | `sys_derive` of the root | no | `*:0` | **no (no `LISTEN`)**. Today: yes |
| `fetch-broker` per-request leaf | `net_dial_cap_derive` of the request root | no | host:port | no |
| `worker` fixtures | root, inherited | yes | `*:0` | yes (test-only) |

## 3. The install, and every refusal (776 §2 PASS; §3 correction)

- **The snapshot.** The syscall takes `(cap_id, rights, host, port)` from one `handles.get` (6185-6187). After the
  network work it installs against that cap id, never the numeric slot. Chad walked every ordering of dial, revoke,
  close and slot reuse and found none that installs under the wrong capability.
- **Every refusal disposes of the connection (776 §2).** `ParentGone`, `RecipientGone` and `Quota` all do. The syscall
  keeps a socket `Arc`, as `accept` does (6028), and closes it after `CAP_GRAPH` is released.
  - Only `ParentGone` returns `EACCES`; the others keep today's errnos.
  - A refused handle was never installed, so it never counted as a network handle, and dropping it is not
    `release_net`. The explicit close is required.
- **How it closes.** A refused dial's connection, and every socket a revoke removes, is closed with
  `reset_and_close` (`net/tcp.rs` 699), which sends the peer a RST, not with `close_connection`, which tells the peer
  nothing (776 §2 correction). So a revoke ends the connection at both ends.
  - An explicit `SYS_SOCKET_CLOSE` keeps today's behaviour.
  - `Detached` learns which removals came from a revoke: `revoke_handle` marks them.
- **Listen** gets the same install: snapshot, parent check, and every refusal disposed of (the listener is removed
  from `LISTENERS`).
- **`CAP_GRAPH` is never held across networking.**

## 3a. What a revoke does to I/O already in flight (776 §3; 795 §2)

r1 said "a revoke stops further I/O". That isn't true of an operation that already holds the socket on another CPU
(776 §3). r2's send contract contradicted itself: it let a prepared segment queue after the close, and then claimed
the RST followed it (795 §2). Under a forced interleaving the RST goes first, and its sequence number can be one the
peer rejects. r3 settles each operation, on one CPU and on two.

**Two locks per socket, in this order: a new `tx` lock, then `inner`.**
- `tx` serialises everything that puts this socket's bytes on the wire: a send's prepare-and-queue, a shutdown's FIN,
  a retransmission (842 F4), and a close's or reset's RST.
- `inner` is the existing state lock.
- The order is `tx` → `inner` and `tx` → `OUTBOUND`. A served close releases `tx` before it takes the `CONNECTIONS`
  entry out (and only if the entry is still this socket, compared by pointer, so an old socket never removes a
  connection that reused its tuple), so there is no `tx` → `CONNECTIONS` edge in practice; the table lists it only as
  a conservative bound. `tx` is never taken under `inner` or `CAP_GRAPH`. Nothing takes them the other way (860).

**Taking `tx` (810 §1; r5, 842 F2-F4).** r4 made every taker wait for `tx` by yielding, and argued that no taker held
another lock and that the egress pump never took `tx`. Both claims were false (842):
- **F2:** the pump delivers loopback segments through `receive_segment`, which resets a half-open connection or one a
  full listener refuses (`close_connection`, `reset_and_close`). Those took `tx`.
- **F3:** a nested reap runs under a NeoFS caller's entries and drain locks (`scheduler.rs`, `reap_nested`), and its
  teardown releases the dead process's sockets (`release_net` → `close_connection`). Yielding for `tx` there holds
  filesystem locks across the wait.

r5 splits the takers in two:
- **Takers that wait: a send and a shutdown, and nothing else.** Each runs in its own syscall, holding no other lock
  (the shutdown's handle-lock fix from r4 stands: rights are checked and the socket cloned under the handle lock, the
  FIN goes after it is released, and the rights are narrowed afterwards only if the slot still holds the same cap
  id). They take `tx` through `lock_tx`: `try_tx`, and `yield_now` on contention. A source test checks that only
  `send_stream` and `shutdown_write` call `lock_tx`.
- **Takers that never wait: everything else.**
  - **A close or a reset** (an explicit close, a revoke's or refusal's reset, a listener close resetting its queued
    connections, the receive path's resets, a reap's release) is a *request*: it records its kind in the socket's
    `pending_close` (`fetch_max`, so a reset wins over a close) and then tries `tx` once. If `tx` is free it serves the
    request at once. If not, it returns; the holder serves it when it releases `tx`.
  - **The tick's retransmission** tries `tx` once (`try_tx`); a socket whose `tx` is held is retransmitted on a
    later tick. It copies and queues the due segments under `tx`, so a reset can't fall between the copy and the
    queue (842 F4). A reset takes `unacked` out, so nothing is due after it.
- **Serving.** `tx` is held through a guard, `TxGuard`, whose drop releases `tx` and then serves any pending request:
  it tries `tx` again, takes the pending kind, closes under `inner` (sampling the RST's sequence numbers), queues the
  RST for a reset, releases `tx`, takes the socket out of `CONNECTIONS` if the entry is still this socket, and drops
  what the close took out after every lock (CP-111).
- **No request is lost (CP-9).** The requester stores `pending_close`, then tries `tx`; the holder releases `tx`, then
  loads `pending_close`. That is a Dekker-style pair: on x86 a load may pass an earlier store to another address, and
  `tx`'s release is a plain store, so without a full fence on both sides each could read the other's old value, and
  the request would sit unserved with the socket open. The request is a `SeqCst` `fetch_max` (a `LOCK` RMW) and the
  serve loop starts with a `SeqCst` fence before its load. So either the requester's try finds `tx` free, or the
  holder's load sees the request.
- **Serving is bounded.** Each pass swaps the request out, and a socket gets a bounded number of requests (one per
  handle release and per receive-path reset), so the loop ends.

**Why this can't deadlock or hold a lock across a wait:** only a send or a shutdown waits, and each holds no other
lock while it does. A request never waits. A `tx` holder never waits either, except at T13's test seam, which waits
for a flag the revoke's walk sets without `tx`.

**What a waiting send relies on (860):** every `tx` holder releases it after bounded work (one prepare-and-queue, one
FIN, one retransmission pass, one served close). That bounds each hold, not the wait: `tx` is not a fair lock, and
another taker could in principle take it at every release before the waiting send's next try. The progress claim is
therefore conditional, and the conditions are these:
- the contention on one socket's `tx` is finite: its takers are the sends and shutdowns of the processes holding its
  handle, one retransmission pass per tick, and its pending closes;
- the scheduler runs the yielding sender again (`yield_now` puts it back on the ready queue), so it retries between
  other takers' holds.

Under continuing, unbounded contention on one socket a sender can wait arbitrarily long. That is a fairness limit,
not a deadlock or a lost close, and nothing in K1 depends on a sender's latency. What the protocol does guarantee
unconditionally is that no pending close is lost (CP-9 below).

**Why a close is never lost to a waiting send:** a send that takes `tx` after a close was served finds `Closed` and
returns `ENOTCONN`. A close requested while a send holds `tx` is served when that send releases it, after its data
is queued. Either way the RST, sampled under `tx`, carries the `snd_nxt` that includes every queued byte.

**On one CPU,** the pair in T13 goes:
1. W holds `tx` at the seam and yields.
2. Init's walk sets the flag; its release requests the reset, finds `tx` held, and returns.
3. W runs, sees the flag, queues its data, and releases `tx`; its guard serves the reset and queues the RST.

The scenario runs once at `-smp 1` (`net_socket_lineage_up`, §6), so this order is exercised exactly as written, as
well as at the gate's `-smp 4`.

**The close.** A served close or reset:
1. holds `tx`;
2. under `inner`, samples `snd_nxt` and `rcv_nxt`, sets `Closed`, and takes out `rx_queue`, `unacked` and `tls`;
3. releases `inner`;
4. for a reset (a revoke, a refused install, a closed listener's queue, the receive path), queues the RST with the
   sampled numbers;
5. releases `tx`, then takes the `CONNECTIONS` entry out if it is still this socket;
6. drops what it took out, after every lock (CP-111).

**A send.**
1. It takes `tx`.
2. Under `inner`, it checks the state. `Closed` returns the new `TcpError::Closed` (→ `ENOTCONN`); today every
   non-Established state is `WouldBlock`, `net/tcp.rs` 445-446. Otherwise it prepares the segment and advances
   `snd_nxt`.
3. It releases `inner` and queues the segment.
4. It releases `tx`.

So a send is either wholly before a close, or wholly after it:
- **Before:** its data is queued first, and the close's RST, sampled after it, carries the `snd_nxt` that includes the
  data. The peer sees the data, then a RST it accepts.
- **After:** it returns `ENOTCONN` and queues nothing.

There is no third order, on one CPU or two. A send makes one attempt and never parks
(`syscall.rs` 6431-6442), so it can't hold `tx` across a wait.

**A read** never takes `tx`. Under `inner` it checks `Closed` before copying (`recv_stream_with`, 507-528; and, r5,
the kernel-buffer `recv_stream` too, 842's coverage note):
- after the close, it returns `ENOTCONN` and copies nothing, even if bytes were queued, since the close took them out;
- a read that held `inner` first completes with what it copied;
- a reader in the bounded yield loop (`syscall.rs` 6521-6535) sees `Closed` on its next pass, and returns `ENOTCONN`,
  not `EAGAIN`.

**Accept** (795 §2). Accept makes one attempt, `EAGAIN` when the queue is empty (`syscall.rs` 6014-6037,
`net/tcp.rs` 622-626), and never parks. A revoke of the listener's capability lands at one of four points:

**When a revoke "lands" (810 §2).** A revoke has two phases:
- **graph removal,** under `CAP_GRAPH`: the handles and edges go;
- **object release,** after the lock: here a listener's `close_listener` retires it, under its accept-queue lock,
  and resets what is queued.

So an accept that already holds the listener can run between the two. The table names each interval:

| Where the accept is when the revoke runs | Accept returns | The connection |
|---|---|---|
| before the listener lookup | `EBADF` | none taken |
| after the lookup, graph removal done, the listener not yet retired | `EAGAIN` if the queue is empty, which means "try again", and the next call returns `EBADF`. If a connection is queued, it is dequeued and the install refuses it: `EACCES` (`ParentGone`) | a dequeued one is reset (RST); the rest are reset by the close |
| after the lookup, the listener's close retired it before the dequeue | `ENOTCONN`, whatever was queued: the close retires the listener and takes its whole queue out in one queue-locked step, and a retired listener's accept answers `ENOTCONN` (r5, 842 F6) | none taken; the close reset the queued ones |
| after the dequeue, before the child's install | `EACCES` (`ParentGone`) | reset (RST) |
| after the install | the accepted socket is the listener's child, so the revoke removes it too | reset by the revoke's release |

- **Authority never escapes in any row,** because every install names the listener's cap id and is checked under
  `CAP_GRAPH`. The rows differ only in the errno, and in whether the caller is told "again" (`EAGAIN`) or "gone".
- **The middle interval is unsynchronised on purpose.** Closing the listener inside the graph section would do
  network work under `CAP_GRAPH`, which §3 forbids.
- **Leg T11i** parks an accept after its lookup until the revoke's graph removal, then lets it run against the
  release. It requires a refusal (`EAGAIN`, `EACCES` or `ENOTCONN`), a RST at the peer, and no handle installed.

- **Another install refusal** (`RecipientGone`, `Quota`) resets the dequeued connection and keeps today's `EINVAL`.
- **The caller's own process going away** between the dequeue and the install (a kill on another CPU drains its
  handles while the accept is still running) is one of those: the accept pins its process once, before the dequeue,
  and installs through that pin, so the install answers `RecipientGone` and the dequeued connection is reset. r4
  looked the process up a second time and returned `EINVAL` without the reset (842 F1).
- **A closed, empty listener** returns `ENOTCONN`, not `EAGAIN`.
- **A listener's close resets every connection queued in it,** as it already resets half-open ones (`net/tcp.rs`
  790-794). Today it closes them silently.

**What isn't promised:**
- that bytes already queued are recalled;
- that a RST is delivered: the loopback egress is capped and can drop one (`net/tcp.rs` 1581-1587). The scenario's
  peer observation is a bounded loopback check, not a delivery guarantee.

**The `Arc` an in-flight syscall holds** keeps the object's memory alive until it returns. That is lifetime, not
authority (776 §3).

**Explicit `SYS_SOCKET_CLOSE`** keeps today's silent close in K1. The main defect Chad named (795 §6: a peer that never
learns of a close) is recorded on main as its own item. K1 changes only the revoke and refusal paths, and the
listener's queued connections above, which the lineage rule makes reachable by a revoke.

**The send errno (776 §5.1).** Today `sys_socket_send_impl` discards `tcp_socket_lookup`'s `EBADF` and returns
`ENOSYS` on a `net-dial-cap` kernel (6431-6452). K1 returns the lookup's error (`EBADF` for a revoked handle) when the
handle isn't a TCP socket and there is no datagram path. (r4 promised this and didn't build it; r5 does, 842 F5.)

## 4. Out of scope

- The ambient syscalls on kernels without `net-dial-cap` (image A's case): that's the PM's separate item,
  `backup/image-a-net-dial-cap`.
- Revoke when a process dies (K2).
- The holder rule (the PM's K0, its own THINK).
- Recalling I/O that linearized before a revoke (§3a).

## 5. Kill-switch

- **Feature `net-socket-lineage`** (implies `net-dial-cap`). Off means:
  - dial, listen and accept install as today: full rights, no parent for dials and listeners;
  - the root has no `LISTEN` bit, and listen doesn't check for it;
  - refusals use `remove_connection`;
  - close, read and send are as today.

  Bit for bit as source behaviour: every change is under the feature.
- **Host tests** (`net_dial_cap_logic`, shared with the fetch broker, so no kernel types):
  - `network_object_meta(full, authoriser_meta, grant)` is checked against the complete expected value for all 16
    authoriser meta combinations, not only the `GRANT` bit (776 §1);
  - the listen decision checks the root pattern and the `LISTEN` bit, both required.

## 6. The scenarios: `net_socket_lineage` and `net_socket_lineage_off` (776 §5)

**Both kernels have `net-dial-cap` and `ipc-try-send`; only `net-socket-lineage` differs** (776 §5: the control must
keep authorisation enforcement on). The test seams compile under both scenario features, so the control runs the same
interleavings.

**The pieces:**
- **The driver** is neo-init's `socket_lineage_tests`. The off control is built with `net-socket-lineage-control`,
  which flips the expected line.
- **The peer** is one neo-worker role. It listens on the fixture port and the seam ports 4436-4440, dials neo-init's
  listeners (4441, 4442) when asked, sends one byte on each connection (so a read has data to find), and holds every
  connection.
  - It never reads. It sees each connection through a test syscall, `SYS_TEST_LINEAGE_SEAM(1, h)` (0xF0C, both
    scenario kernels): closed or not, and the bytes waiting unread. So data that arrived before a RST still counts,
    in both kernels.
  - When neo-init asks for the n-th connection on a port, it waits (bounded) for a RST and answers `rst:<unread>`,
    else `open:<unread>`, or `none:0`. neo-init asks before it reads or sends on the socket itself.
- **The in-flight workers** (T12-T14) are told their role and port by neo-init's first message, then receive their
  GRANT-less dial capability by `SYS_GRANT`. neo-init revokes only once `SYS_TEST_LINEAGE_SEAM(0, _)` says one seam
  is parked.
- **The receiver,** parked in `SYS_RECV_GRANT`, reports what it got.
- **The harness** compares the TCP listener and connection counts before and after (`tcp::listener_count`,
  `connection_count`), as `socket_teardown` does (776 §5.2).

**Legs.** "x" is a scoped capability with `GRANT`, and "y" a GRANT-less child of x.

**Every `EBADF` probe runs immediately after its revoke, before any handle is installed** (795 §4). Handle indices are
the lowest free slot (`process.rs` 2291-2302), so a later install could reuse the socket's slot. The peer's per-port
report identifies the old connection on its own.

| Leg | What | On | Off |
|---|---|---|---|
| T1 rights | Dial with y; `handle_info` gives meta and semantic, both printed in full (842 T1) | `USE\|DERIVE\|REVOKE;CLOSE\|READ\|WRITE` | `USE\|DERIVE\|GRANT\|REVOKE;CLOSE\|READ\|WRITE` |
| T2 `SYS_GRANT` | Init waits until the receiver's end is parked in `SYS_RECV_GRANT` (`SYS_TEST_LINEAGE_SEAM(2, chan)`, both scenario kernels), offers, then reads the receiver's receipt (842 T2) | `EPERM/err`: the refusal wakes the parked receiver with an error | `ok/got:tcp` |
| T3 `SYS_TRY_GRANT` | As T2: the receiver re-parks, init waits for that, offers, reads the receipt (842 T3) | `EPERM/err` | `ok/got:tcp` |
| T4 spawn | Spawn a worker with `[control, socket]` in the child role; the child reports what handle 1 is, closes it, and exits (842 T4) | `EPERM` | `ok/got:tcp` |
| T5 root | Dial with init's root: a positive control for rights kept, not evidence of lineage | `GRANT` kept | the same |
| T6 revoke | Revoke y; then at once read, send, and ask the peer | read and send `EBADF`, peer `rst` | the read returns the staged byte, the peer `open` |
| T6t revoke with kernel TLS | As T6, after `SYS_NET_TCP_ENABLE_TLS` on the socket with a fixed key-material vector | as T6 | as T6 |
| T7 revoke at install | Dial port 4436 with y3. **The seam is inline, in the dialling syscall itself, in both kernels:** after the network work and before the install, it revokes `cap_h`, the caller's own y3 | `EACCES`, the kernel's `parent_gone` line, peer `rst` | `installed`: the socket installs as a root and survives |
| T7b slot reuse (CP-12) | Port 4437. The inline seam revokes y3, then installs a fresh capability, which lands in y3's old slot. It logs `slot_reused=<bool> old_id= new_id=`, and the leg requires `slot_reused=true` and different ids | `EACCES`: refused against y3's id; the new capability is untouched | `installed` |
| T8 ancestor | A fresh tree: x2, y2, then a dial with y2; revoke x2 | as T6 | as T6's control |
| T9 close then ancestor (CP-88) | Dial with a child z of x3; close z (the socket re-parents to x3); revoke x3 | `EBADF`, peer `rst` | survives |
| T10 no `LISTEN` | B = the broker's shape: a root-pattern GRANT-less copy of the root, without `LISTEN`. Listen with B | `EACCES` | ok (the off kernel has no `LISTEN` check) |
| T11 listener and accepted rights and transfer | L1 = a child of the root with `GRANT` and `LISTEN`. L = a child of L1 with `LISTEN` and without `GRANT`. Listen with L on 4441; the peer dials in; accept. Then: the listener's and the accepted socket's meta; `SYS_TRY_GRANT` of each to the receiver, proved parked, with its receipt | both without `GRANT`; both offers `EPERM/err` | both with `GRANT`; `ok/got:listener` and `ok/got:tcp` |
| T11r accept lineage | Revoke L1; then at once accept again and read the accepted socket | `EBADF` for both | both survive |
| T11a revoke during accept | The peer dials 4442 at a listener made from L'. Accept, with an inline seam between the dequeue and the install that revokes the listener's own handle, at the same point in both kernels | `EACCES`, the dequeued connection gets a RST | `EINVAL`, and a silent close (`open:0`). Both kernels parent an accepted socket to its listener, so the baseline refuses this install too; K1 changes the answer and adds the RST. r4 put the off seam before the dequeue and expected `installed`, which the baseline can't produce (842 F7). The control now shows the baseline as it is |
| T11i accept between removal and close (810 §2) | A worker A gets a GRANT-less, LISTEN-bearing child of x7 by grant, and listens on 4444. The peer dials in. A accepts, and the seam parks A after its listener lookup until the revoke's **walk**. Init revokes x7 | A is refused (`EAGAIN`, `EACCES` or `ENOTCONN`); no handle; the peer sees a RST | `installed`; the peer's connection is open |
| T12 read in flight | A worker R holds a GRANT-less dial capability granted from x5 (without `GRANT`), dials 4438, and reads. The peer has staged a byte. The read seam parks R after its socket lookup, before `inner`. Init revokes x5. The seam releases R when that revoke's **release** has run | `ENOTCONN`, zero bytes copied: the read buffer starts as a 0xAA sentinel and must still hold it (842 T12) | the byte is copied |
| T13 write in flight | Worker W, as R, on 4439, sends 4 bytes. The seam parks W **holding `tx`**, after the prepare, before the queue. Init revokes x6. The seam releases W when the revoke's **walk** has removed the handles. The revoke's release finds `tx` held and hands the reset to W, whose release of `tx` serves it | the peer reports the 4 bytes, then `rst`, in that order | the 4 bytes, and no `rst` |
| T14 write before prepare | As T13 on 4440. The seam parks W before it takes `tx`, and releases it after the revoke's **release** | `ENOTCONN`, and nothing arrives | the 4 bytes arrive |

**The seams, and how they run on one CPU (795 §3).**
- **T7, T7b and T11a are inline.** The syscall itself performs the revoke at the seam point, under
  `neo-test-net-socket-lineage*` (both features), so no second actor or wait is needed.
- **T12, T13 and T14 have a second actor:** a worker process (R or W) whose own syscall is parked, while init runs the
  revoke.
  - A parked seam spins with `yield_now`, so it runs on one CPU: init gets the CPU while the worker waits.
  - On QEMU's `-smp 4`, the worker is usually on another CPU, which makes the overlap direct. The order the legs check
    holds either way, because the seams make it so.
- **The two release conditions are kernel flags,** set by `revoke_handle` under the scenario features: "walk done"
  after the handles are removed, and "release done" after `Detached` drops. Each seam is armed by the destination
  port, has a bounded spin, and logs `reached` and `released`. A timeout fails the run.
- **T13's seam doesn't deadlock.** The revoke's walk never takes `tx`, so it completes while W holds `tx`. The
  release, which comes after the walk, requests the reset; finding `tx` held, it hands the reset over and returns.
  W then queues its data and releases `tx`, and its guard serves the reset: data first, then the RST (§3a, the
  close hand-off; 860).
- **`net_socket_lineage_up`** is the on-scenario again, with the same kernel, userland and required lines, run at
  `-smp 1` (xtask's per-scenario CPU count). On one CPU every overlap goes through `yield_now` or the close hand-off.
  So a reset that **spun** on `tx` would hang T13, and the run would time out. That is the one-CPU discriminator 810
  §1 asks for. It does not tell the hand-off from every other waiting design: a reset that waited by yielding (r4's
  `lock_tx`) would let W run and finish, and pass too (860). The no-waiting-close rule itself is held by the source
  test (§8, CP-1 row), not by this run. Its kernel reports under the on-scenario's name, so xtask reads its frames
  by that name (842 F8; tested through the frame parser).

**Mutations each leg catches (776 §5.5):**
- rights stripped, but no parent link → T6/T8 (the socket survives);
- the parent re-read from the slot → T7b;
- no close check in read → T12;
- the RST taken without `tx`, or the send not holding `tx` across queue → T13 (RST before data);
- a reset that spins on `tx` → T13 in `net_socket_lineage_up` (a hang); a reset that waits by yielding instead of
  handing over → the source test (§8), not a leg;
- a grant refusal that doesn't reach a parked receiver, or a transfer that delivers the wrong object → T2, T3, T11's
  receipts;
- no `Closed` error in send → T14 (`EAGAIN` instead of `ENOTCONN`);
- no `LISTEN` check → T10;
- the listener's or accepted socket's `GRANT` not stripped → T11 (they survive as `GRANT`-bearing);
- listener lineage missing → T11r;
- the accept install not parented → T11a;
- an accept that installs between graph removal and the listener's close → T11i;
- a `tx` taker that spins instead of yielding → T13 in `net_socket_lineage_up` (a hang).

**Not covered by a leg:** F4's retransmission after a reset. The tick runs once a second, and forcing it between a
copy and a queue would need a seam in the tick; r5 closes it by construction (the copy and the queue are both under
`tx`, and a reset takes `unacked` out), checked in review.

**Kernel TLS (776 §5.5).** T6t enables kernel TLS (`SYS_NET_TCP_ENABLE_TLS` takes any key material of
`KEY_MATERIAL_LEN`), so `inner.tls` is populated when the revoke's close takes it out. That the TLS state is dropped
outside `inner` is a structural check of the close, in review (§8, CP-111). No user-space observation can see it.

**Required lines.**
- The driver prints one line with every leg's result, and xtask requires a serial line equal to it, not a line
  containing it (842 F9). The control requires its own line.
- The on-scenario also requires the kernel's `parent_gone` line and every seam's `reached` and `released` lines.
- The control requires the seam lines and no `parent_gone`.

## 7. Other users

- **The fetch broker:**
  - `Conn::close` drops TLS, closes the socket, then revokes its scope (240-244), so nothing it still uses is revoked;
  - its request root is already derived without `LISTEN` (`fetch-broker/src/main.rs` 112 grants `DIAL` and, optionally,
    `NON_PUBLIC` only), so it needs no edit. r4 said a one-line change; 842 §2 found none was needed;
  - its scenarios (`fetch_broker`, `fetch_page_smoke`) run in K1's gate.
- **Arthur:** a shell revoke now ends its open connection, with a RST. That is intended. The `arthur-grants`
  scenarios run in the gate.
- **Init, the shell and the fixtures:** the same rights, and they keep listening. Their objects are now revocable
  through their capability. `phase4_https_fetch` closes before it revokes (`neo-init/src/main.rs` 8831-8836), so it is
  unaffected. `socket_teardown` stays, and runs in the gate.

## 8. Concurrency (pitfall bank, `docs/concurrency-pitfalls.md`) (776 §6)

| Class | K1 | Discriminator |
|---|---|---|
| CP-87, revoke walk vs concurrent install | Touches it: dial and listen install naming a parent | T7, T7b; `cap_graph_revoke`'s legs unchanged |
| CP-12, slot reuse (ABA) | Touches it: the snapshot is by cap id, never by slot | T7b |
| CP-88, laundering by close or exit | Touches it: a socket below a closed capability must re-parent, not escape | T9; `cap_graph_revoke`'s close, exit and kill legs |
| CP-1, lock order and progress (the new `tx` lock) | Touches it. `tx` → `inner`, `tx` → `OUTBOUND` (and, conservatively, `tx` → `CONNECTIONS`, though a served close releases `tx` first); never under `CAP_GRAPH` or `inner`. Only a send and a shutdown wait for `tx` (yielding, holding no other lock); every other taker tries once or hands its close to the holder, so the pump, the receive path and a nested reap never wait (r5, 842 F2/F3). A holder never waits, except T13's seam, which waits for a flag set without `tx` | Source test: no blocking `tx.lock()`; `try_lock` only in `try_tx` and `serve_pending`; `lock_tx` called only by `send_stream` and `shutdown_write`. T13 at `-smp 4` and in `net_socket_lineage_up` at `-smp 1` |
| CP-9, store→load reordering (the close hand-off) | Touches it: the requester's store of `pending_close` then try of `tx`, against the holder's release of `tx` then load of `pending_close`, is a Dekker-style pair | Both sides fenced: the request is a `SeqCst` `fetch_max`, the serve loop starts with a `SeqCst` fence. Review; T13 (a lost request leaves the peer `open`, not `rst`) |
| CP-1, lock order (the rest) | Guards it. The dial snapshot takes only the handle lock. The install takes `CAP_GRAPH` → handles. The release takes `inner`, then `CONNECTIONS`, `LISTENERS` and the egress queue, each after `CAP_GRAPH`. The existing grant order, `Channel.state` → `CAP_GRAPH`, is unchanged, and nothing takes `CAP_GRAPH` under a TCP lock | Review against this list; `release_net`'s `!cap_graph_held_here()` assertion (2236) |
| CP-111, a last reference dropped under a global lock | Touches it: the close drops queues and TLS state | Dropped after `inner` and after `CAP_GRAPH`; the same assertion |
| CP-92, the `Detached` release pattern | Touches it: revoke-marked removals release after the lock | T6, T8 and the table check |
| CP-91, pinned process `Arc`s and shootdowns | Leave N-A, keeping the existing guard: K1 adds no process `Arc` drop | — |
| A refused handle is not a network-count release | Touches it | §3's explicit close; the T7 table check |
| An in-flight operation's `Arc` vs a closed object | Touches it | T12, T13, T14 |
| A prepared copy published after a close (the retransmission) | Touches it: the tick copies due segments, then queues them | Copy and queue under `try_tx` (842 F4); review |
| CP-53, one-shot authority | Leave N-A: K1 adds no one-shot object | — |
| CP-14/CP-30, park and wake | Leave N-A: the read stays a bounded yield loop. Map again if a park is ever introduced | — |

## 9. I-14, gate, review

- **I-14.** No driver and no DMA. The locks are those in §8, none of them a governance lock. The new loops: the test
  seams are bounded; `lock_tx`'s retry is not bounded by a count, and its progress argument is §3a's (every holder
  releases after bounded work); `serve_pending` ends when no request is pending (§3a). (r4 said every new loop was a
  bounded test seam, which was untrue of `lock_tx`; 842 §9.)
- **Gate:** `full-alone` (`syscall.rs`, `process.rs`, `net/tcp.rs`, `ci.yml`'s clippy sets).
- **Review:**
  - a design re-read (relay 776's follow-up);
  - then a code review: contained kernel code, so GPT-6-Luna, high;
  - and Muse, because it is Claude-authored security code.
- **Prior art:** none borrowed. Our own `accept` lineage, generalised.

## 10. Steps

1. The re-read of this revision.
2. The code, rebuilt from this note on this branch, after the re-read passes.
3. It lands before the holder rule (K0), which assumes it.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: K1, network objects belong to the dial capability that made them

Status: design note, revision 4. By Seat D. K1 is the first of N2's kernel items; the PM put it first as its own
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

**About the code on this branch.** r3's build is on this branch (`9925d8b5`, `1b8b8183`, rebased to current main in
this revision). r4's changes are in the same range: the build is brought in line with this note, and the PM gets one
range.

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
- `tx` serialises everything that puts bytes on the wire for this socket: a send's prepare-and-queue, a shutdown's
  FIN, and a close's or reset's RST.
- `inner` is the existing state lock.
- `tx` is taken with interrupts off, never under `CAP_GRAPH`, never under `inner`, and never by the egress pump (which
  takes `OUTBOUND` alone and releases it before delivering, `net/tcp.rs` 1096-1125). So the order is `tx` → `inner`,
  and `tx` → `OUTBOUND`. Nothing takes them the other way.

**Taking `tx` (810 §1).** Every syscall path runs with interrupts off, so an ordinary spinning acquisition could wait
forever on one CPU for an owner that can't run. So:
- **Every acquisition of `tx` is `try_lock`, and on contention it calls `yield_now` and retries.** That applies to
  every taker: a send, a shutdown's FIN, a close, a revoke's or refusal's reset, and a listener close resetting its
  queued connections. There is no plain `lock()` of `tx` anywhere.
  - **The one path that needed a change for this:** `sys_net_shutdown_tcp_impl` called `shutdown_write` with the
    process's handle lock held, and a revoke's walk takes that lock.
  - **Under the feature it now:**
    1. checks rights and clones the socket under the handle lock;
    2. sends the FIN after releasing it;
    3. narrows the rights afterwards, only if the slot still holds the same cap id.
- **A taker yields holding nothing the owner needs:** no `inner`, no `OUTBOUND`, no `CAP_GRAPH`, no handle table, no
  `CONNECTIONS` or `LISTENERS`. Every path takes `tx` first, before any of those. The revoke's reset runs after the
  `CAP_GRAPH` section, from the released handles.
- **`yield_now` works with interrupts off.** It switches directly to the next ready thread (`sched/scheduler.rs`
  1411, 1422-1432), not on a timer.
- **The owner never waits while holding `tx`,** except at T13's test seam, and that seam waits only for the revoke's
  walk. The walk doesn't take `tx`. Outside the seam, a `tx` holder runs a bounded prepare-and-queue (one attempt,
  no park) and releases it.

**Why the yield loop can't deadlock:** a waiter holds no lock, so there is no cycle. The owner is runnable, or is
spinning at T13's seam for a flag that the walk sets without `tx`.

**Why it can't starve against a revoke:**
- After a revoke's walk, no process holds the socket's handle. So the only `tx` contenders are the syscalls already
  pinned before the walk, each making one attempt.
- That is a finite set. Each one releases `tx` in bounded work, and a send that finds `Closed` returns at once.
- So the reset takes `tx` after at most that many releases. A late taker can't arrive, because no handle remains.

This isn't a fair lock in general, and it doesn't need to be.

**On one CPU,** the pair in T13 goes:
1. W holds `tx` at the seam and yields.
2. Init's walk sets the flag, then its release yields in `lock_tx`.
3. W runs, sees the flag, queues, and releases `tx`.
4. Init takes `tx` and queues the RST.

The scenario runs once at `-smp 1` (`net_socket_lineage_up`, §6) so this order is exercised exactly as written, as
well as at the gate's `-smp 4`.

**The close.** An explicit close, or a revoke's release:
1. takes `tx`;
2. under `inner`, samples `snd_nxt` and `rcv_nxt`, sets `Closed`, and takes out `rx_queue`, `unacked` and `tls`;
3. releases `inner`;
4. for a revoke, or a refused install, queues the RST with the sampled numbers;
5. releases `tx`;
6. drops what it took out, after both locks (CP-111).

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

**A read** never takes `tx`. Under `inner` it checks `Closed` before copying (`recv_stream_with`, 507-528):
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
| after the lookup, the listener's close retired it before the dequeue (the queue lock orders them) | `ENOTCONN` | none taken; the close reset the queued ones |
| after the dequeue, before the child's install | `EACCES` (`ParentGone`) | reset (RST) |
| after the install | the accepted socket is the listener's child, so the revoke removes it too | reset by the revoke's release |

- **Authority never escapes in any row,** because every install names the listener's cap id and is checked under
  `CAP_GRAPH`. The rows differ only in the errno, and in whether the caller is told "again" (`EAGAIN`) or "gone".
- **The middle interval is unsynchronised on purpose.** Closing the listener inside the graph section would do
  network work under `CAP_GRAPH`, which §3 forbids.
- **Leg T11i** parks an accept after its lookup until the revoke's graph removal, then lets it run against the
  release. It requires a refusal (`EAGAIN`, `EACCES` or `ENOTCONN`), a RST at the peer, and no handle installed.

- **Another install refusal** (`RecipientGone`, `Quota`) resets the dequeued connection and keeps today's `EINVAL`.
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
handle isn't a TCP socket and there is no datagram path.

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
| T1 rights | Dial with y; `handle_info` gives meta and semantic | meta `USE\|DERIVE\|REVOKE`, semantic `READ\|WRITE\|CLOSE` | meta includes `GRANT` |
| T2 `SYS_GRANT` | The receiver is proved parked first (it says `parked` and then blocks), then the offer is made | `EPERM`, and the receiver's `recv_grant` fails | `ok`, and the receiver got a socket |
| T3 `SYS_TRY_GRANT` | The receiver re-parks and says so before the offer | `EPERM` | `ok` |
| T4 spawn | Spawn a worker with `[socket]`; the child reports receipt, closes its copy, and exits | `EPERM` | `ok`, and the child reports a socket |
| T5 root | Dial with init's root: a positive control for rights kept, not evidence of lineage | `GRANT` kept | the same |
| T6 revoke | Revoke y; then at once read, send, and ask the peer | read and send `EBADF`, peer `rst` | the read returns the staged byte, the peer `open` |
| T6t revoke with kernel TLS | As T6, after `SYS_NET_TCP_ENABLE_TLS` on the socket with a fixed key-material vector | as T6 | as T6 |
| T7 revoke at install | Dial port 4436 with y3. **The seam is inline, in the dialling syscall itself, in both kernels:** after the network work and before the install, it revokes `cap_h`, the caller's own y3 | `EACCES`, the kernel's `parent_gone` line, peer `rst` | `installed`: the socket installs as a root and survives |
| T7b slot reuse (CP-12) | Port 4437. The inline seam revokes y3, then installs a fresh capability, which lands in y3's old slot. It logs `slot_reused=<bool> old_id= new_id=`, and the leg requires `slot_reused=true` and different ids | `EACCES`: refused against y3's id; the new capability is untouched | `installed` |
| T8 ancestor | A fresh tree: x2, y2, then a dial with y2; revoke x2 | as T6 | as T6's control |
| T9 close then ancestor (CP-88) | Dial with a child z of x3; close z (the socket re-parents to x3); revoke x3 | `EBADF`, peer `rst` | survives |
| T10 no `LISTEN` | B = the broker's shape: a root-pattern GRANT-less copy of the root, without `LISTEN`. Listen with B | `EACCES` | ok (the off kernel has no `LISTEN` check) |
| T11 listener and accepted rights and transfer | L1 = a child of the root with `GRANT` and `LISTEN`. L = a child of L1 with `LISTEN` and without `GRANT`. Listen with L on 4441; the peer dials in; accept. Then: the listener's and the accepted socket's meta; `SYS_TRY_GRANT` of each to the receiver | both without `GRANT`; both offers `EPERM` | both with `GRANT`; both `ok` |
| T11r accept lineage | Revoke L1; then at once accept again and read the accepted socket | `EBADF` for both | both survive |
| T11a revoke during accept | The peer dials 4442 at a listener made from L'. Accept, with an inline seam between the dequeue and the install that revokes the listener's own handle | `EACCES`, the dequeued connection gets a RST | `installed` |
| T11i accept between removal and close (810 §2) | A worker A gets a GRANT-less, LISTEN-bearing child of x7 by grant, and listens on 4444. The peer dials in. A accepts, and the seam parks A after its listener lookup until the revoke's **walk**. Init revokes x7 | A is refused (`EAGAIN`, `EACCES` or `ENOTCONN`); no handle; the peer sees a RST | `installed`; the peer's connection is open |
| T12 read in flight | A worker R holds a GRANT-less dial capability granted from x5 (without `GRANT`), dials 4438, and reads. The peer has staged a byte. The read seam parks R after its socket lookup, before `inner`. Init revokes x5. The seam releases R when that revoke's **release** has run | `ENOTCONN`, zero bytes copied | the byte is copied |
| T13 write in flight | Worker W, as R, on 4439, sends 4 bytes. The seam parks W **holding `tx`**, after the prepare, before the queue. Init revokes x6. The seam releases W when the revoke's **walk** has removed the handles. The revoke's release then waits for `tx` | the peer reports the 4 bytes, then `rst`, in that order | the 4 bytes, and no `rst` |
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
- **T13's seam doesn't deadlock.** The revoke's walk never takes `tx`, so it completes while W holds `tx`. W then
  queues and releases `tx`, and only the release, which comes after the walk, takes `tx` for the RST. It takes it
  through §3a's yield loop.
- **`net_socket_lineage_up`** is the on-scenario again, with the same kernel, userland and required lines, run at
  `-smp 1` (xtask's per-scenario CPU count). On one CPU every overlap goes through `yield_now`. So a `tx` taker that
  spun instead of yielding would hang T13, and the run would time out. That is the one-CPU discriminator 810 §1
  asks for.

**Mutations each leg catches (776 §5.5):**
- rights stripped, but no parent link → T6/T8 (the socket survives);
- the parent re-read from the slot → T7b;
- no close check in read → T12;
- the RST taken without `tx`, or the send not holding `tx` across queue → T13 (RST before data);
- no `Closed` error in send → T14 (`EAGAIN` instead of `ENOTCONN`);
- no `LISTEN` check → T10;
- the listener's or accepted socket's `GRANT` not stripped → T11 (they survive as `GRANT`-bearing);
- listener lineage missing → T11r;
- the accept install not parented → T11a;
- an accept that installs between graph removal and the listener's close → T11i;
- a `tx` taker that spins instead of yielding → T13 in `net_socket_lineage_up` (a hang).

**Kernel TLS (776 §5.5).** T6t enables kernel TLS (`SYS_NET_TCP_ENABLE_TLS` takes any key material of
`KEY_MATERIAL_LEN`), so `inner.tls` is populated when the revoke's close takes it out. That the TLS state is dropped
outside `inner` is a structural check of the close, in review (§8, CP-111). No user-space observation can see it.

**Required lines.**
- The driver prints one line with every leg's result, and xtask requires it exactly. The control requires its own
  line.
- The on-scenario also requires the kernel's `parent_gone` line and every seam's `reached` and `released` lines.
- The control requires the seam lines and no `parent_gone`.

## 7. Other users

- **The fetch broker:**
  - `Conn::close` drops TLS, closes the socket, then revokes its scope (240-244), so nothing it still uses is revoked;
  - its request root is now derived without `LISTEN`, a one-line change in `request_root`;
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
| CP-1, lock order and progress (the new `tx` lock) | Touches it. `tx` → `inner`, and `tx` → `OUTBOUND`; never under `CAP_GRAPH` or `inner`, never by the pump. Every acquisition is `try_lock` plus `yield_now`, holding no other lock; no plain `lock()` of `tx` exists. A holder never waits, except T13's seam, which waits for a flag set without `tx`. After a revoke's walk the contenders are a finite, already-pinned set (§3a) | Review: one acquisition function (`lock_tx`) and a source check that nothing else locks `tx`. T13 at `-smp 4` and in `net_socket_lineage_up` at `-smp 1` |
| CP-1, lock order (the rest) | Guards it. The dial snapshot takes only the handle lock. The install takes `CAP_GRAPH` → handles. The release takes `inner`, then `CONNECTIONS`, `LISTENERS` and the egress queue, each after `CAP_GRAPH`. The existing grant order, `Channel.state` → `CAP_GRAPH`, is unchanged, and nothing takes `CAP_GRAPH` under a TCP lock | Review against this list; `release_net`'s `!cap_graph_held_here()` assertion (2236) |
| CP-111, a last reference dropped under a global lock | Touches it: the close drops queues and TLS state | Dropped after `inner` and after `CAP_GRAPH`; the same assertion |
| CP-92, the `Detached` release pattern | Touches it: revoke-marked removals release after the lock | T6, T8 and the table check |
| CP-91, pinned process `Arc`s and shootdowns | Leave N-A, keeping the existing guard: K1 adds no process `Arc` drop | — |
| A refused handle is not a network-count release | Touches it | §3's explicit close; the T7 table check |
| An in-flight operation's `Arc` vs a closed object | Touches it | T12, T13, T14 |
| CP-53, one-shot authority | Leave N-A: K1 adds no one-shot object | — |
| CP-14/CP-30, park and wake | Leave N-A: the read stays a bounded yield loop. Map again if a park is ever introduced | — |

## 9. I-14, gate, review

- **I-14.** No driver and no DMA. The locks are those in §8, none of them a governance lock. Every new loop is a
  bounded test seam.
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

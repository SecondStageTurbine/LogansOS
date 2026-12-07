<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: K1, network objects belong to the dial capability that made them

Status: design note, revision 2. By Seat D. K1 is the first of N2's kernel items; the PM put it first as its own
kernel change.

**Revisions:**
- **r1** (`e57dfbd6`) was read by relay 776 (Chad, `Plans/RETURN-2026-12-07-k1-dial-socket-lineage-design-chad.md`).
  Verdict: FAIL at design scope. The dial rights rule and the install-race handling passed. What failed:
  - the broker's listener escape;
  - an untrue I/O claim;
  - a scenario that couldn't produce its own observations;
  - the pitfall mapping.
- **r2** (this one) answers each of those, marked "(776 §n)" where it lands. It also takes the PM's item 4 (2026-12-07,
  04:22): a wildcard dial capability must not be able to listen.

**About the code on this branch.** Code built from r1 is on this branch (`22ae7508`, `f3fa629f`). It was pushed
before the hold on this branch reached me, and it is not for review. It is rebuilt from this note after the re-read
passes.

Source references are to `origin/main` @ `18800bcc`, the baseline Chad read.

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

## 3a. What a revoke does to I/O already in flight (776 §3)

r1 said "a revoke stops further I/O". That isn't true of an operation that already holds the socket on another CPU
(776 §3). r2's contract, made true by one change in `net/tcp.rs`:

**The linearization point is the socket's own lock (`inner`).** The close, from an explicit close or from a revoke's
release, takes `inner` and sets `Closed`. It also:
- empties `rx_queue`;
- drops the unacknowledged data;
- drops the kernel TLS state (`inner.tls`, set by `SYS_NET_TCP_ENABLE_TLS`).

Each of these is dropped after `inner` is released, so no `Drop` runs under it (CP-111).

**Then:**
- **A read** checks `state == Closed` under `inner` before it copies anything (`recv_stream_with`, 507-528, gains the
  check). A read that takes `inner` after the close returns `ENOTCONN` and copies nothing, even if bytes were queued.
  A read that took `inner` before the close completes with the bytes it copied: it linearizes before the revoke.
- **A write** already checks `Established` under `inner` while it prepares its segment (`send_stream`, 436-482).
  - A write that prepares after the close returns `ENOTCONN`.
  - A write that prepared before the close may still queue its segment after it: it linearizes before the revoke. The
    close's RST follows that segment, since both go through the same egress queue, so the peer sees the data and then
    the reset.
- **A blocked reader** (the bounded yield loop, `syscall.rs` 6521-6535) re-checks on each pass. It ends with `ENOTCONN`
  at its next pass after the close, not `EAGAIN` after its 1024 passes.
- **Once a revoke's release has run,** no further byte is copied out or queued in.
- **What isn't promised:** that bytes already queued for sending, or a segment prepared before the close, are
  recalled.
- **The `Arc` held by an in-flight syscall** keeps the object alive until that syscall returns. That is memory
  lifetime, not authority: Chad found no use-after-free (776 §3).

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
- **The peer** is one neo-worker role. It listens on two ports, sends one byte on each connection it accepts (so a
  read has data to find), and holds every connection.
  - Per connection, it records whether a RST or EOF arrived, within a bounded wait.
  - When neo-init asks `closed? <port> <n>`, it answers `rst`, `open` or `none`.
- **The receiver,** parked in `SYS_RECV_GRANT`, reports what it got.
- **The harness** compares the TCP listener and connection counts before and after (`tcp::listener_count`,
  `connection_count`), as `socket_teardown` does (776 §5.2).

**Legs.** "x" is a scoped capability with `GRANT`, and "y" a GRANT-less child of x.

| Leg | What | On | Off |
|---|---|---|---|
| T1 rights | Dial with y; `handle_info` gives meta and semantic | meta `USE\|DERIVE\|REVOKE`, semantic `READ\|WRITE\|CLOSE` | meta includes `GRANT` |
| T2 `SYS_GRANT` | The receiver is proved parked first (it says `parked` and then blocks), then the offer is made | `EPERM`, and the receiver's `recv_grant` fails | `ok`, and the receiver got a socket |
| T3 `SYS_TRY_GRANT` | The receiver re-parks and says so before the offer | `EPERM` | `ok` |
| T4 spawn | Spawn a worker with `[socket]`; the child reports receipt, closes its copy, and exits | `EPERM` | `ok`, and the child reports a socket |
| T5 root | Dial with init's root | `GRANT` kept | the same |
| T6 revoke | Revoke y; then read, send, and ask the peer | read and send `EBADF`, peer `rst` | the read returns the staged byte, the peer `open` |
| T7 revoke at install | A seam parks the dial after its network work. The leg revokes y3, releases the seam, and requires the seam's `reached` line (it fails on timeout) | `EACCES`, kernel `parent_gone`, peer `rst` | `installed`: the dial returns a socket, which survives |
| T7b slot reuse (CP-12) | As T7, but before releasing, the leg derives a new live capability that takes y3's old slot | `EACCES`: the install refuses against y3's id and doesn't attach to the new one | `installed` as a root |
| T8 ancestor | A fresh tree: x2, y2, then a dial with y2; revoke x2 | as T6 | as T6's control |
| T9 close then ancestor (CP-88) | Dial with a child z of x3; close z (the socket re-parents to x3); revoke x3 | the socket is gone (`EBADF`), peer `rst` | survives |
| T10 listen | Listen with the broker-shaped GRANT-less root copy, then with init's root | the copy: `EACCES` (no `LISTEN`); the root: ok, the listener without `GRANT` if the root's GRANT-less child listened | the copy: ok |
| T11 accept lineage | A `LISTEN`-holding child L of x4 listens; the peer dials in; accept; revoke x4 | the listener and the accepted socket are gone (`EBADF`) | both survive |
| T12 two-CPU read (776 §3) | The peer queues a byte. A reader thread on CPU 1 is parked by a seam after its socket lookup, before `inner`. Init on CPU 0 revokes, and the leg confirms the release ran. Then the reader resumes | `ENOTCONN`, zero bytes copied | the byte is copied |
| T13 two-CPU write | A writer thread on CPU 1 is parked by a seam between preparing its segment and queuing it. Init revokes and the release runs. The writer resumes, and the peer reports what arrived | the segment, then `rst`, in that order | the segment, and no `rst` |
| T14 two-CPU write, before prepare | The same seam, placed before the prepare | `ENOTCONN`, and nothing arrives | the segment arrives |

**The seams** follow `cap_graph_race`:
- a flag armed by the leg, through a test-only syscall argument under `neo-test-net-socket-lineage*`;
- a `reached` flag the kernel logs;
- a bounded spin, which fails the run on timeout instead of escaping silently;
- a release the leg triggers.

The two-CPU legs run the reader or writer as a thread of init's, placed on CPU 1 with the existing
`thread_create_for_current_on_cpu` (`process.rs` 5326, as `threads_tls` places its threads), while init's main
thread revokes on CPU 0. The seams don't exist outside the scenario features, and `product_features_tests` keeps
`neo-test*` out of product kernels.

**Mutations each leg catches (776 §5.5):**
- **rights stripped, no parent link** → T6/T8 (the socket survives);
- **the parent re-read from the slot** → T7b;
- **no close check in read** → T12;
- **no `LISTEN` check** → T10;
- **listener lineage missing** → T11.

**Kernel TLS (776 §5.5).** The claim that the kernel's TLS state is freed is covered by T6 run once more after
`SYS_NET_TCP_ENABLE_TLS` on the dialled socket, with key material from a fixed test vector. The fixture's user-space
TLS alone doesn't set `inner.tls`.

**Required lines.**
- The driver prints one line with every leg's result, and xtask requires it exactly. The control requires its own
  line.
- The on-scenario also requires the kernel's `parent_gone` and seam lines.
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
| CP-1, lock order | Guards it. The dial snapshot takes only the handle lock. The install takes `CAP_GRAPH` → handles. The release takes `inner`, then `CONNECTIONS`, `LISTENERS` and the egress queue, each after `CAP_GRAPH`. The existing grant order, `Channel.state` → `CAP_GRAPH`, is unchanged, and nothing takes `CAP_GRAPH` under a TCP lock | Review against this list; `release_net`'s `!cap_graph_held_here()` assertion (2236) |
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

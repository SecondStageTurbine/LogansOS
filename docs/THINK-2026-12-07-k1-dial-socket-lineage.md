<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: K1, a dialled socket is a child of the dial capability that made it

Status: design note, nothing built. By Seat D. K1 is the first of N2's kernel items. The PM decided on 2026-12-07
that it goes first, as its own kernel change with its own review, because "sockets that outlive their capability's
revoke and can be handed on are a flaw in the capability model on their own account, whatever N2 does". Relay 772
(Atlas, `Plans/RETURN-2026-12-07-ot61-n2-design-r2-atlas.md` §2) passed the rule at design scope, as N2's THINK r2
§3.2 stated it. This note is that rule's own design, with what the build must do and prove.

Source references are to `origin/main` @ `18800bcc`.

## 1. The defect

`sys_net_dial_impl` (`kernel/src/arch/x86_64/syscall.rs` 6165-6265, the `net-dial-cap` form) does two things in
order:
1. It checks the caller's `NetDial` capability: `USE`, `DIAL`, the scope, and `NON_PUBLIC` under
   `net-dial-public-only`.
2. It installs the new connection as a handle with:
   - rights `full_tcp_socket_rights()` (`kernel/src/sched/process.rs` 315-320), which are
     `USE|DERIVE|GRANT|REVOKE` + `READ|WRITE|CLOSE`;
   - **no parent:** `install_cap(&proc, handle, None)` at 6258, with the comment at 6255-6257: "Revocation does not
     cascade to live sockets by design … See OT-61 if cascade-on-revoke is later required."

So, whatever the dial capability was:
- **A socket can always be handed on.**
  - `SYS_GRANT` (9431) and `SYS_TRY_GRANT` (7014) check only that the source has `GRANT`, and a socket always has it.
    So does the common install, `complete_grant` (`process.rs` 4248).
  - Spawn inheritance (2191) accepts any non-file handle with `GRANT`.
  - So a holder of a GRANT-less, narrow dial capability (N2's broker, or Arthur with a shell-granted scope) can still
    give a connected socket to any process that will receive it.
- **A socket outlives the revoke of its capability.** A revoke walks the derivation graph from the revoked capability
  (`revoke_handle`, `process.rs` 3824-3900). A socket installed with no parent isn't in that graph, so the revoke
  leaves it connected. When the shell revokes an Arthur network grant (`neo-shell/src/main.rs` 639, 822), Arthur's open
  connections stay open.

## 2. The rule

**A socket made by `SYS_NET_DIAL` is a derived child of the exact `NetDial` capability that authorised it. It carries
`GRANT` only if that capability does.**

- **Parent.** The dial capability's cap id: the one the syscall checked, snapshotted with its rights before the
  network work.
- **Rights.** `full_tcp_socket_rights()`, with `GRANT` removed unless the dial capability's rights have `GRANT`.
  - This is not an intersection of TCP rights with `NetDial` rights (772): the semantic bits are the socket's own.
    Only the `GRANT` meta right follows the dial capability.
  - It lives in one host-testable function, `net_dial_cap_logic::dialled_socket_rights(dial: CapRights) -> CapRights`.
- **Consequences:**
  - From a GRANT-less dial capability, all three transfer paths refuse the socket by the rights rule they already
    apply:
    - `SYS_GRANT`, at 9431 and again in `complete_grant`;
    - `SYS_TRY_GRANT`, at 7014 and again in `complete_grant`;
    - spawn inheritance, at 2191.

    `sys_derive` can't add a right back.
  - A revoke of the dial capability, or of any ancestor of it, reaches the socket:
    - the walk removes the handle;
    - `Detached` releases it after `CAP_GRAPH`;
    - the last network handle leaving closes the connection (`release_net`, `process.rs` 2224-2246).

    A later use of the handle fails with `EBADF`. Bytes already sent stay sent: a revoke stops further I/O, it doesn't
    recall any.
  - A holder whose dial capability carries `GRANT` gets the same sockets as today, except that a revoke of that
    capability now closes them. Today those holders are `init` and the shell, and their test fixtures.

## 3. The race with a revoke during the dial (772)

The dial does DNS and TCP with no lock held: it snapshots the handle under the handle lock and drops it (6185-6187,
CP-1). A revoke can therefore land between the check and the install. K1 must not reopen that window:
- **The snapshot takes the cap id with the rights** (today it takes host, port and rights). After the network work,
  the syscall never looks the numeric slot up again: the slot may by then hold another handle.
- **The install names that cap id as the parent,** through the existing `install_cap` → `install_minted_locked`
  (`process.rs` 3584-3675). That re-checks, under `CAP_GRAPH`, that the parent is still live (CP-87), and refuses with
  `ParentGone` otherwise.
- **On `ParentGone`**, the syscall closes the new connection the way `accept`'s failed install does
  (`tcp::close_connection`, 6036), not with today's `remove_connection`, which drops it from the table without telling
  the peer. It returns `EACCES`: the authority was revoked. The refused handle is dropped after `CAP_GRAPH`, which
  `install_cap` already does (CP-91).
- **`CAP_GRAPH` is never held across networking.** The dial already takes it today, inside `install_cap` with
  `None`, so K1 adds no lock and no new lock order. It adds only the parent check.

## 4. What K1 doesn't cover (stated, not hidden)

- **Listeners and accepted sockets.**
  - `SYS_NET_LISTEN_TCP` mints a full-rights listener with no parent (5978-6011).
  - `accept` makes each accepted socket a child of its listener (6014-6040), with full rights.
  - Only root-pattern holders can listen (5957-5976). Today those are `init`, the shell, and the test fixtures.
  - The same rule could apply there: a listener as a child of its `NetDial`, carrying `GRANT` only if that capability
    does. Accepted sockets would then follow their listener's `GRANT`.

  I recommend that as **K1b**, a follow-up. It isn't needed by N2, whose broker can't listen. It touches every fixture
  that listens, so it should be reviewed on its own.
- **The ambient legacy syscalls** on kernels without `net-dial-cap`, image A's included. Out of scope; recorded for
  N3.
- **Automatic revoke when a process dies.** That is K2.
- **Undoing I/O already done.**

## 5. Kill-switch

- **Feature `net-dial-socket-lineage`** (implies `net-dial-cap`). Off means `install_cap(.., None)` with full rights
  and today's `remove_connection` path, bit for bit as source behaviour. The function `dialled_socket_rights` isn't
  called.
- **Host test:** `dialled_socket_rights` returns full TCP rights exactly when the dial capability has `GRANT`, and the
  same minus `GRANT` otherwise, for every combination of the dial capability's meta bits.
- **Scenario control:** the same legs with the feature off show the transfers succeeding and the socket surviving the
  revoke (§6). The control is what proves the scenario can fail.

## 6. The scenario: `net_socket_lineage`

**Setup.**
- **Kernel feature** `neo-test-net-socket-lineage` = `neo-test` + `net-dial-socket-lineage`.
  - It reuses the `net-dial-cap-kill-switch` scenario's fixture: neo-worker's `phase4-https-fetch` listener on
    `phase4.test`.
  - The DNS injection is in this scenario's own `test_harness.rs` block.
- **Control feature** `neo-test-net-socket-lineage-off` = the same without `net-dial-socket-lineage`.
- **The driver** is a neo-init leg, `net_socket_lineage_tests`, under userland feature `net-socket-lineage-test`.
- **The probe** is a neo-worker role, `socket-lineage-probe`. It receives from init, by `SYS_TRY_GRANT` over a
  channel, a GRANT-less `NetDial` scoped to `phase4.test:4433`.

**Legs, each with the line the checker requires:**

| Leg | What | Required (feature on) | Control (feature off) |
|---|---|---|---|
| T1. Rights | The probe dials; `sys_handle_info` on the socket | `rights meta=USE\|DERIVE\|REVOKE` (no `GRANT`) | `meta=USE\|DERIVE\|GRANT\|REVOKE` |
| T2. `SYS_GRANT` | The probe offers the socket to init, which is parked in `SYS_RECV_GRANT` | `grant=EPERM`, and init's `recv_grant` fails | `grant=0`, and init holds a socket |
| T3. `SYS_TRY_GRANT` | The same, with try-grant | `try_grant=EPERM` | `try_grant=0` |
| T4. Spawn inheritance | The probe spawns `worker` with `[socket]` | `spawn=EPERM` | `spawn=ok` |
| T5. GRANT-bearing holder | Init dials with its root (it has `GRANT`) | Init's socket shows `GRANT` (unchanged) | The same |
| T6. Revoke cascade | Init revokes the parent of the probe's capability. Then the probe reads and writes the socket | `read=EBADF write=EBADF`; the fixture logs the connection closed; `SYS_NET_STATS` back to the baseline TCP table count | The probe's read and write succeed, and the connection stays open |
| T7. Revoke during the dial | A test seam (`neo-test-net-socket-lineage` only) parks the dial after its network work and before the install, until init has revoked. Then the dial resumes | `dial=EACCES`; the fixture sees the connection closed; the TCP table is at baseline | `dial=ok`: the socket installs, as a root |
| T8. Revoke through an ancestor | Init revokes its own root-derived parent two levels up | As T6 | As T6's control |

**T7's seam** follows `cap_graph_race`'s barriers (`process.rs`): an `AtomicU32` armed by the leg, a spin with a bound,
and a reached flag the leg waits for. It compiles only under the scenario's feature, which `product_features_tests`
already keeps out of product kernels (`neo-test*`).

**Required lines are exact strings.** The control scenario requires its own lines, so a mistake that leaves K1 off
under the on-feature fails the on-scenario at T1.

## 7. Other users of dialled sockets, checked

- **The fetch broker** (`userland/fetch-broker`). `Conn::close` (240-244) already orders TLS drop, socket close, then
  scope revoke (772 confirms it). The revoke closes nothing that is still in use. Its N1 scenarios (`fetch_broker`,
  `fetch_page_smoke`) must pass with K1 on, in K1's own gate.
- **Arthur** (`neo-arthur/src/main.rs` 5047-5057). It dials with a shell-granted, GRANT-less scope, and never passes
  sockets on. Behaviour change: when the shell revokes the grant, Arthur's open connection now closes. That is the
  point of the rule. The `arthur-grants` scenarios run in K1's gate.
- **Init's and the shell's own dials, and the fixtures.** They have `GRANT`, so their sockets are unchanged.
  `socket_teardown` (`test_harness.rs` 4619-4654: exit, kill and revoke of the socket itself) must still pass.
- **`SYS_NET_TCP_ENABLE_TLS`** on a socket that a revoke then closes: the kernel's TLS state goes with the connection.
  T6 runs after a TLS handshake on the fixture, to cover it.

## 8. Concurrency (pitfall bank, `docs/concurrency-pitfalls.md`)

| Class | K1 | Discriminator |
|---|---|---|
| CP-87, revoke walk vs concurrent install | **Touches it:** the dial's install now names a parent that a concurrent revoke can remove | The existing `install_minted_locked` parent re-check under `CAP_GRAPH`. T7 makes the interleaving deterministic, and `cap_graph_revoke`'s legs still pass |
| CP-91, a last `Arc` dropped under a global IF-off lock | **Touches it:** a refused socket handle, and sockets removed by a revoke, are dropped. The last drop closes the connection, which takes the TCP table locks | `install_cap` and `revoke_handle` already drop after `CAP_GRAPH`. `release_net` asserts `!cap_graph_held_here()` under `neo-test`, and T6 and T7 run with it |
| CP-1, a new nested lock order | **Guards it:** no new lock. The dial already takes `CAP_GRAPH` in `install_cap(None)`, after dropping the handle lock | Review of the diff: no lock taken between the snapshot and the install |
| CP-53, the holder dies | Leave N-A: a dying holder's sockets drain with its table, as today | `socket_teardown` |

## 9. I-14, fault containment

K1 is a connectivity-path change, so the three vectors:
- **(a) Lock isolation.** The dial path takes:
  - the caller's handle lock, for the snapshot only;
  - the TCP connection table, as today;
  - `CAP_GRAPH` and the recipient's handle lock, in `install_cap`, as today.

  Release takes the TCP locks after `CAP_GRAPH`. None of these is an AI-governance lock (`INFLIGHT`, `RECENCY`,
  `ARENA`, the reservation, `TABLE`). The PR body carries the grep over the changed functions.
- **(b) Liveness.** No new loop and no new wait. T7's seam spin is bounded and test-only.
- **(c) Memory.** No DMA change.

## 10. Prior art (the rule is in our own capability model, not a new feature)

Nothing is borrowed. The principle, that an object made with a capability belongs to that capability's derivation
tree so that revoking the capability reaches it, is the one seL4's capability derivation tree applies to objects
retyped from untyped memory, and the one our own `accept` already applies to sockets under a listener (6014-6040). No
code or text is taken from any project, so there is no license table.

## 11. Gate and review

- **Gate:** kernel-touching. Its tier is whatever `gate-plan` says for `syscall.rs`, `process.rs` and a scenario. The
  merge evidence is the batch run, per the OT-58 rules.
- **Cross-family review:** contained kernel code (one subsystem, no SMP-core rework, no new syscall), so GPT-6-Luna,
  high. It is Claude-authored security code, so a Muse read applies too. The checklist includes the prior-art item
  (this §8 table) and the weakening item.
- **Kill-switch:** §5. **Invariants:** no new invariant. It strengthens C2's containment (OT-61).

## 12. Steps

1. The PM reads this note (or routes it for a read).
2. The build, branch-only while landing mode lasts:
   - `dialled_socket_rights` and its host test;
   - the dial change behind `net-dial-socket-lineage`;
   - the T7 seam;
   - the scenario and its control;
   - the N1 and Arthur scenarios in the same gate.
3. K1b (listeners), if the PM wants it, after K1.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: K2, a capability tied to a process's life (`SYS_CAP_TIE`)

Status: design note, nothing built. By Seat D. The PM's decision (2026-12-07):
- N2 runs on L1 (the WM polls and revokes);
- K2 is "the precondition for the first slice that ships networking in an image", and L1 must not ship;
- K2's THINK is written in parallel. It gets the full SMP-core treatment when its time comes.

Relay 772 (Atlas) added a requirement: this THINK must close the spawn-to-tie race.

Source references are to `origin/main` @ `0247a683`. This is concurrency-core work (process teardown and the
capability graph), so §7 is the pitfall-bank consultation the standing rule requires.

## 1. The need

A process (the WM) gives a second process (a broker) authority that must end when a third process (the browser) ends.
Today:
- **Nothing in the kernel ties two processes' authority together.** The browser's exit-group cleanup
  (`kernel/src/sched/process.rs` 5840-5867, `exit_group_current`) covers only its own threads.
- **Closing an ancestor capability re-parents its descendants instead of revoking them.** This is `CapGraph::retire`
  (3480-3520, CP-88), and ADR-010 Q4 decided it on purpose: "the children survive their donor's exit; they just stay
  revocable by the donor's ancestors".

So the WM can revoke only after it has seen the death. That leaves L1's window of up to one WM turn. If the WM itself
dies, nothing revokes at all.

## 2. The proposal

A new syscall: `SYS_CAP_TIE(cap_h, process_h) -> 0 | errno`.
- **Effect.** When the process named by `process_h` is torn down, for any reason, the kernel revokes the capability
  `cap_h` named and every descendant of it. This happens inside the teardown's `CAP_GRAPH` section, before the exit
  can be waited on.
- **The holder-drop rule.** While a tie exists, the holder dropping the tied capability (a close, or the holder's own
  teardown) also revokes its descendants, instead of re-parenting them.
- **Rights:**
  - `cap_h` needs `REVOKE`;
  - `process_h` needs `KILL`: authority over the process's life is what justifies tying something to it.
- **One tie per capability.** A second tie returns `EBUSY`. A tie isn't inherited or granted with the capability.
- **Tying to a process that is already ending** revokes the capability at once and returns `ESRCH`. "Ending" means
  `exiting` is set, or the process is already torn down or gone.
- **The tie goes away** with its capability (revoked or dropped) or with its process (torn down). After that, nothing
  keyed to it is left.

**What it does to ADR-010 Q4.** It narrows Q4 for tied capabilities only: their children don't survive the tie
ending. Untied capabilities keep Q4 exactly. Per the invariant-budget rule, this is a relax-and-re-prove:
- the invariant ledger gains one line, "a tied capability's descendants are revoked, not re-parented, when its tie
  fires or its holder drops it";
- its guard is K2's scenario (§6).

## 3. Where it runs

**Both teardown sites already hold `CAP_GRAPH`, and both run before the waiters are told:**
- **Natural exit** (`on_thread_reap` path, 5083-5137):
  - `exiting` is set (5098);
  - then `lock_cap_graph().teardown(&proc_arc)` (5121);
  - then `complete_process_waiters` (5126);
  - then removal from `PROCESSES` (5136).
- **Kill** (`terminate`, 6410-6440): `PROCESSES` removal, `DYING` insertion and `g.teardown(&proc_arc)` happen in one
  `CAP_GRAPH` section, and the waiters come after.

**K2 adds one step to `CapGraph::teardown` (3527)**, after the edges are retired: take this process's ties out of the
tie registry, and revoke each tied capability's subtree under the lock already held.
- That needs `revoke_handle`'s body split, so its walk and removal can run with a `&mut CapGraph` the caller holds
  (`revoke_subtree_locked(g, root_cap_id) -> Detached`).
- `revoke_handle` becomes "lock, find the handle, check `REVOKE`, `revoke_subtree_locked`".
- Teardown's caller already drops `Detached` handles after the lock (CP-91). The revoked handles join that drop.

**The holder-drop rule runs in `retire`**, the one place a dying edge's children are re-parented. For a dying cap id
that is in the tie registry, its subtree is revoked instead of re-parented, and the tie is removed.

**The tie registry** is a `BTreeMap<CapId, Weak<Process>>` inside `CapGraph`, guarded by `CAP_GRAPH`. It holds at
most one entry per tied capability.
- **The process side is a `Weak<Process>`, compared by pointer in teardown, not by pid.** A pid can be reused, and a
  process can't.
- **The teardown's lookup** is a scan of the registry for entries whose `Weak` points at the dying process. The
  registry holds one entry per live tie, which is a handful (one per browser), so the scan is bounded by the number
  of live ties. A side index by process would be the build's choice if the count ever grew.

## 4. The races, one by one

| Race | What happens | Why it's safe |
|---|---|---|
| **Tie vs the process's natural exit** | The tie takes `CAP_GRAPH`, reads the target's `exiting`, and registers only if it is false | `exiting` is stored (Release) *before* the exit path takes `CAP_GRAPH` for its teardown. Either the tie holds the lock first, sees `exiting = false`, and registers, and the teardown, which runs after, finds the entry. Or the teardown ran first, so the tie, which takes the lock after, sees `exiting = true` (Acquire) and revokes at once. There is no interleaving in which the entry is registered after the teardown ran |
| **Tie vs a kill** | The kill unregisters and tears down in one `CAP_GRAPH` section (6418-6436), setting `exiting` before it (6342) | The same argument: the tie sees the process either before that section, and registers, or after it, gone from `PROCESSES` or `exiting`, and revokes at once |
| **Tie vs a revoke of the tied capability** | Both run under `CAP_GRAPH` | A revoke that removes the capability removes its registry entry in the same section (the registry is keyed by cap id). A tie on a capability that has gone returns `EBADF` |
| **Grant vs the tie firing** (the spawn-to-tie race, §5) | The grant's source lookup and install are one `CAP_GRAPH` section (CP-87) | A grant of the tied capability that runs after the tie fired finds its source gone (`GrantorBadCap`). One that ran before it installed a child that the tie's revoke then reaches |
| **The tied capability's holder dies** | The holder's teardown retires its edges, and `retire` sees the tied cap id | The holder-drop rule revokes the subtree in the same section. That covers the WM dying: no re-parent, so no orphaned authority |

## 5. The spawn-to-tie race (Atlas, relay 772)

**The race as N2's launch order would have it:** the broker gets its capability (step 5) before the browser exists
(step 6). If the browser dies between its spawn and the tie, the broker held live authority for a browser that was
already gone. A later `ESRCH` plus a revoke can't undo that interval.

**K2's answer: tie before granting.** The launch with K2 is:
1. derive `D0`;
2. spawn the broker with only its channels, so it holds nothing network-facing yet;
3. spawn the browser;
4. `SYS_CAP_TIE(D0, browser)`. On `ESRCH`, `D0` is already revoked: launch fails, the broker is reaped, and nothing
   was ever granted;
5. **only now** grant `D0` to the broker, without `GRANT` (A1).

The broker's authority is created after the tie is live. From then on:
- the browser's teardown revokes it with no window;
- if the browser dies between steps 4 and 5, the tie fires, and step 5's grant fails on a source that is gone
  (§4, row 4).

So nothing in the order depends on timing. This replaces N2's L1 order when K2 lands.

## 6. Proof

**Kill-switch.** Feature `cap-exit-tie`.
- Off: the syscall returns `ENOSYS`.
- `teardown` and `retire` are unchanged, bit for bit as source behaviour: the registry and both new steps compile
  only with the feature.

**Host tests** (`cap_graph_logic.rs`, already host-tested):
- the retire/revoke decision for a dying cap id: tied means revoke the subtree, untied means re-parent as today;
- the "register or revoke now" decision from `exiting`.

**Scenario `cap_exit_tie`.** Init drives these legs; `B` is a broker-shaped worker and `P` a browser-shaped worker.

| Leg | What | Required |
|---|---|---|
| E1. Natural exit | Init ties `D` to `P`, then grants `B` a GRANT-less child of `D`. `P` exits. Init's `sys_wait(P)` returns, then it messages `B`. `B` checks its handle | `B`'s handle is `EBADF`. B's check runs after `wait` returned, so the revoke preceded waitability |
| E2. Kill from a third process | As E1, with `P` killed by a third worker | The same |
| E3. Fault | `P` takes a page fault and is killed | The same |
| E4. Tie after death | `P` has already exited and isn't yet waited. Init ties | `ESRCH`, and `D` is gone at once |
| E5. Grant after the tie fired | Tie, `P` exits, then init grants `D` to `B` | The grant fails (source gone). `B` never holds one |
| E6. Holder closes | Init closes `D` while tied | `B`'s child is revoked, not re-parented |
| E7. Holder dies | A middle worker `M` holds `D` tied, granted `B` a child, then exits | `B`'s child is revoked |
| E8. Untied | The same as E6 and E7 without a tie | `B`'s child survives, re-parented (ADR-010 Q4, unchanged) |
| E9. Two CPUs | A seam parks the natural-exit path between storing `exiting` and taking `CAP_GRAPH`, while init ties from another CPU | Either revoke-at-once (`ESRCH`) or the teardown's revoke. Never a registered tie that never fires: `B`'s child is `EBADF` after `wait` in both outcomes |
| E10. A pid reused | A tie on `P`, `P` torn down, a new process reusing the pid | The new process's teardown revokes nothing |

**The control,** `cap_exit_tie_off`, runs the same legs with the feature off:
- `SYS_CAP_TIE` returns `ENOSYS`;
- E1's `B` keeps a live child after `P` exits.

That shows the scenario can fail.

**The N2 control that switches over.** When K2 lands, N2's C3 changes from "measure L1's window" to "no network
object in `B` after the browser is waitable". That is a zero-window check, run on the launch order in §5.

## 7. Concurrency (pitfall bank, `docs/concurrency-pitfalls.md`)

| Class | K2 | Discriminator |
|---|---|---|
| CP-1, a new lock order | Guards it: no new lock. The revoke runs under the `CAP_GRAPH` that teardown already holds, and takes the per-process handle locks in the order `revoke_handle` already uses (ascending pid, handles before derivations) | Review: `revoke_subtree_locked` is `revoke_handle`'s body unchanged, minus the lock acquisition |
| CP-53, one-shot authority with no recovery owner | Guards it: the tie is the recovery owner for the broker's authority when the browser dies | E1-E3 |
| CP-85, an exit that retires only the calling thread | Leave N-A: K2 runs at the process teardown, which runs once per process, after its last thread | — |
| CP-87, revoke walk vs concurrent install | Touches it: the tie's revoke is a revoke walk. It runs inside the same section as the teardown, so an install naming a doomed parent can't land between | E5. `cap_graph_revoke`'s legs unchanged |
| CP-88, laundering by close or exit | Changes it for tied caps: `retire` revokes instead of re-parenting | E6, E7, and E8 for the untied case |
| CP-91, a last `Arc` dropped under the lock | Touches it: revoked handles, possibly sockets (K1) | They go into teardown's `Detached`, dropped after the lock. `release_net`'s `!cap_graph_held_here()` assertion covers sockets |
| CP-95, a force-kill of a thread that is Ready inside a syscall | Leave N-A: K2 adds no thread-state transition | — |

## 8. I-14, gate, review

- **I-14.** No driver and no DMA. The teardown already holds `CAP_GRAPH`, and the added walk takes only the handle
  locks a revoke takes, none of them a governance lock.
- **Liveness.** The walk is bounded by the tied subtree's size, as any revoke is.
- **Gate:** `full-alone` (`process.rs`, `syscall.rs`).
- **Review:** the SMP core (process teardown, the capability graph, a new syscall), so a cross-family SMP lens is
  required: GPT-6.1-Sol, high. Muse reads it too, as Claude-authored security code.
- **Prior art.** The principle is seL4's derivation-tree revoke and Fuchsia's job/handle lifetime coupling, read for
  the principle only. Nothing is borrowed.

## 9. Steps

1. The PM reads this note, or routes it, when K2's time comes: before the first slice that ships networking in an
   image.
2. The build, after K1 and the by-kind item. All three touch `process.rs` and `syscall.rs`, so building them in turn
   avoids three-way conflicts.
3. N2's launch order and C3 switch to §5 and §6.

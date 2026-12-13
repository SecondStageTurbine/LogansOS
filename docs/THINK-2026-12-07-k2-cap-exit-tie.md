<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: K2, a capability tied to a process's life (`SYS_CAP_TIE`)

Status: design note, r3, nothing built. By Seat D.

**The PM's decision (2026-12-07):**
- N2 runs on L1 (the WM polls and revokes);
- K2 is "the precondition for the first slice that ships networking in an image", and L1 must not ship;
- K2's THINK is written in parallel, and gets the full SMP-core treatment when its time comes.

**Reviews so far:**
- Relay 772 (Atlas) added a requirement: close the spawn-to-tie race (§6).
- Relay 790 (Chad) passed items 2-4: the flag/lock race argument, `Weak` pointer identity, and tie-before-grant. It
  also passed the Q4 relax-and-re-prove declaration.
- 790 failed items 1, 5, 6 and 7. This revision answers them:
  - **item 1** (allocation, cleanup sinks, provenance, the persistent registry): §3 and §4;
  - **item 5** (the teardown traversal): §4.2;
  - **item 6** (in-flight use): §5;
  - **item 7** (legs, control, host tests, pitfall rows): §7 and §8.
- Relay 814 (Chad's narrow re-read of r2) closed items 1, 5 and 6, and kept 790's passes on items 2-4.
- Item 7 stayed open for two proof gaps. r3 (this one) answers them:
  - **7a, identity:** a PID-only mutation passes E10. E10 is now cleanup and pid-reuse coverage only. The identity
    proof is a new fixture, E10i, plus a strengthened host case (§7.2, §7.3).
  - **7b, tensor witnesses:** there was no fixture. A named tensor leg now exists for each removal path: target reap,
    target kill, tied close, holder death and immediate `ESRCH` (§7.3, legs Et).
- r3 also takes 814's three wording notes:
  - the allocator can spin, not park (§3);
  - a RST is queued by waitability, not received (§5);
  - host tests don't prove integration (§7.2).

Source references are to `origin/main` @ `158d2e3a6`. `process.rs` is `kernel/src/sched/process.rs`. This is
concurrency-core work (process teardown and the capability graph), so §8 is the pitfall-bank consultation.

## 1. The need

A process (the WM) gives a second process (a broker) authority that must end when a third process (the browser)
ends. Today:
- **Nothing in the kernel ties two processes' authority together.** The browser's exit cleanup covers only its own
  handles.
- **Closing an ancestor re-parents its descendants instead of revoking them** (`CapGraph::retire`, `process.rs`
  3487, CP-88). ADR-010 Q4 decided that on purpose: "the children survive their donor's exit; they just stay revocable
  by the donor's ancestors".

So the WM can revoke only after it has seen the death. That leaves L1's window of up to one WM turn. If the WM itself
dies, nothing revokes at all.

## 2. The proposal

A new syscall: `SYS_CAP_TIE(cap_h, process_h) -> 0 | errno`.

**Effect.** When the process named by `process_h` is torn down, for any reason, the kernel revokes the capability
`cap_h` named and every descendant of it.
- This happens inside the teardown's `CAP_GRAPH` section.
- The removed handles are released after the lock, before the exit can be waited on (§4.3).

**The holder-drop rule.** While a tie exists, the holder dropping the tied capability also revokes its descendants,
instead of re-parenting them. A drop is a close, or the holder's own teardown.

**Rights:**
- `cap_h` needs `REVOKE`;
- `process_h` needs `KILL`: authority over the process's life is what justifies tying something to it.

**Rules:**
- **One tie per capability.** A second tie returns `EBUSY`.
- **The tie belongs to the cap id, not to the authority it grants.** A grant or derive of a tied capability makes an
  untied child; the flag never propagates (790 §5). So the broker's received child can be closed with the usual
  re-parenting (`fetch-broker/src/main.rs` 96-124), and its children re-parent toward `D`, which is still tied.
- **At most 16 live ties per target process.** A 17th returns `ENOSPC`. The registry has at most one entry per tied
  cap, and this cap bounds a teardown's seed set (CP-54, §8).
- **Tying to a process that is already ending** revokes the capability at once and returns `ESRCH`. "Ending" means
  `exiting` is set, or the process is already torn down or gone.
- **The tie goes away** with its capability (revoked or dropped) or with its process (torn down). After that, nothing
  keyed to it is left.

**What it does to ADR-010 Q4.** It narrows Q4 for tied capabilities only: their children don't survive the tie ending.
Untied capabilities keep Q4 exactly. Per the invariant-budget rule, this is a relax-and-re-prove (790 §5 passed it):
- the invariant ledger gains one line, "a tied capability's descendants are revoked, not re-parented, when its tie
  fires or its holder drops it";
- its guard is K2's scenario (§7).

**What K2 promises about operations already under way is in §5.** In short: K2 is a revoke. It removes table entries
and graph edges, as every revoke on main does. The network guarantee N2 needs (no usable network object after the
browser is waitable) comes from K2 together with K1 (`net-socket-lineage`), and is stated only for that pair.

## 3. State and allocation

**The registry lives in the lock's persistent payload** (790 §1, design note).
- Today `CAP_GRAPH` is a `TicketMutex<BTreeSet<CapId>>` (`process.rs` 3168). The set is the has-children
  over-approximation.
- `CapGraph` is a per-acquisition guard (3276), not durable state.
- Under `cap-exit-tie`, the payload becomes:

  ```rust
  struct CapGraphState {
      has_children: BTreeSet<CapId>,
      ties: BTreeMap<CapId, Weak<Process>>,
  }
  ```

  The guard exposes it as `set()` and `ties()`. Without the feature, the payload is the `BTreeSet` as today, bit for
  bit.
- **The process side is a `Weak<Process>`**, compared with `Weak::ptr_eq` against `Arc::downgrade(&dying)`. It is
  never upgraded and never dereferenced after expiry. 790 §3 confirmed that a retained `Weak` keeps the allocation,
  so a new process can't take the address while the entry exists.

**Allocation under `CAP_GRAPH`: the requirement is changed, not met.** r1 claimed the extracted walk was
allocation-free. It isn't, and neither is main's revoke or teardown:
- 790 §1 lists `revoked.insert`, the `Detached` vectors, the pinned snapshot and `remove_cap_ids`.
- The kernel heap is one fixed region mapped at boot, behind its own leaf spinlock (`kernel/src/mm/heap.rs` 125).
  It never grows, takes no other lock, and issues no shootdown.
- So an allocation under `CAP_GRAPH` can't join a lock cycle and never parks. It can spin briefly behind another CPU's
  heap critical section, which is a leaf (814 §1).
- Its one failure is heap exhaustion. That is the same panic as every other kernel allocation. It is not a new mode,
  and K2 doesn't try to survive it.

**r2's requirement:** K2 adds no lock and no blocking under `CAP_GRAPH`. It may allocate. Specifically:
- **What K2 allocates under the lock:**
  - the revoke set;
  - the sink's vectors;
  - one registry node per successful tie.
- **No object is dropped under the lock:** every removed handle goes to a sink owned outside it (§4.3).

## 4. Where it runs

### 4.1 The sites

Both teardown sites already hold `CAP_GRAPH`, and both run before waiters are told (790 §1 confirmed the placement):
- **Natural reap.**
  - `exiting` is stored, Release (5098).
  - `lock_cap_graph().teardown(&proc_arc)` runs with interrupts off (5121).
  - Then `close_channel_peers` and `close_net` run on the drained handles (5124-5125).
  - Then `complete_process_waiters` (5127).
- **Kill.**
  - `exiting` is stored (6342).
  - In one `CAP_GRAPH` section (6421-6434): removal from `PROCESSES`, insertion in `DYING`, the `PROCESSES` lock
    released, then `g.teardown`.
  - Waitability comes through `finish_kill`, which waits for both teardown and the last thread (2857-2887).
- **Close.** `close_handle` (3550) removes the handle and calls `retire_one` (3515) under `CAP_GRAPH`.
- **The tie syscall's immediate path.** `SYS_CAP_TIE` on an ending target revokes under its own `CAP_GRAPH`
  section.

### 4.2 One traversal for every site (790 §5)

**The defect 790 found:**
- `teardown` drains the holder's handles and **takes its whole derivation map** before `retire` (3527-3535).
- A kill has also removed the holder from `PROCESSES` already.
- `revoke_handle`'s walk discovers children only in the live processes' maps (3866-3880).
- So a tied `D` whose child `X` sits in the same dying holder loses the `X -> D` edge. A grandchild `Y -> X` in a
  live process then survives.

**r2's rule: compute every tied subtree before any edge is re-parented, over the live edges *and* the taken edges.**

**The closure is one pure function in `cap_graph_logic.rs` (host-tested):**

```rust
/// Every cap reachable from `seeds` by child -> parent edges, from either the
/// live maps or the dying holder's taken edges.
pub fn revoke_closure(
    seeds: &BTreeSet<CapId>,
    live: impl Fn(&mut dyn FnMut(CapId, Option<CapId>)),
    taken: &BTreeMap<CapId, Option<CapId>>,
) -> BTreeSet<CapId>
```

- It is a fixed point over both edge sources: repeat until no edge adds a child.
- `revoke_handle`'s walk becomes this function with an empty `taken`, so ordinary revoke and K2 share one
  implementation. Without the feature, `revoke_handle` keeps today's inline loop, bit for bit.

**`CapGraph::teardown(proc, sink)` under `cap-exit-tie`, in order:**
1. Drain `proc`'s handles into `own` (as today), and take its derivation map into `dying` (as today).
2. **Seeds:**
   - every registry entry whose `Weak` is `proc` (the target-death rule);
   - every key of `dying` that is in the registry (the holder-drop rule).

   Both rules can apply in the same teardown, and seeds can be nested (`D` tied, and its descendant `D2` tied too).
   A seed's table slot may already be drained: the seed is a cap id, not a slot.
3. `revoked = revoke_closure(seeds, live maps of g.snapshot(), &dying)`.
   - `g.snapshot()` pins every registered process (F1, 3449).
   - For a kill, the holder isn't registered any more. Its edges are all in `dying`, and its handles all in `own`, so
     the closure still sees them.
4. For each live process: `remove_cap_ids(&revoked)` into the sink's `remote` part (`Detached`), then
   `derivations.remove_all(&revoked)`.
5. Remove every revoked key from `dying`, and every revoked cap id from the registry, not only the seeds.
   - So a nested tie, or a later teardown of another tie target, finds no entry, and can't fire twice (790 §2's
     removal rule).
   - Step 2 seeded every entry keyed to `proc` as target, so none of them survives this step. A build assertion
     checks that, under the scenario feature.
6. `g.forget(&revoked)`; then `self.retire(&dying)` on what is left: the untied edges re-parent exactly as today.
7. Return `own`. The sink holds `remote`.

**`retire_one` (a close) under the feature:**
- If the closed cap id is tied: seeds `{cap_id}`, `taken = {cap_id -> parent}`, then steps 3-6.
- Otherwise it is unchanged.

**The immediate path (`ESRCH`)** is the same: seeds `{cap_id}`, an empty `taken`, then steps 3-6.

**Why the order matters:** if `retire` ran first, `Y` would be re-parented to `R`, bypassing `D` (790 §5's second
sequence). Computing the closure first, over both edge sources, is what makes 790's counterexample revoke `X` and `Y`.

### 4.3 Where removed handles go (790 §1: sinks and provenance)

**Every caller owns a sink declared before its guard, so it drops after the unlock:**

```rust
pub struct RevokeSink { remote: Vec<Detached> }
```

There are no hidden local `Detached` values. The signatures change under the feature:
- `teardown(&mut self, proc, sink: &mut RevokeSink) -> Detached`. It returns `own`; `remote` goes in the sink.
- `retire_one(&mut self, proc, cap_id, sink: &mut RevokeSink)`.
- `close_handle` declares its sink beside its closure's result, and returns the closed handle as today. The sink
  drops after the closure, so after the guard: the same order its `detached` already has (F2).
- `sys_cap_tie`'s immediate path declares its own sink the same way.

**Provenance (790 §1):** the two kinds of removed handle stay apart.
- **`own`** (the dying process's own handles) goes through `close_channel_peers(own.handles(), pid)` and
  `own.close_net()`, as today. Process exit closes the peers of its own channel ends.
- **`remote`** (other processes' handles removed by the tie's revoke) never goes through `close_channel_peers`.
  - It is dropped the way `revoke_handle`'s `detached` is: `Detached::drop` releases tensors.
  - Sockets are released by `release_net` on the last handle. With K1, a revoked socket is reset first
    (`ResetOnDrop`).
  - So a channel shared by a live ancestor `R` and an untied sibling `U` keeps working. Only the revoked slots go,
    exactly as an ordinary revoke (3889).

**Order against waitability.** `remote` drops after the unlock and **before** the waiters are told:
- **Natural reap:** between the guard's drop and `complete_process_waiters` (5121-5127), beside `own`'s processing.
- **Kill:** in `terminate`, after the guard and before `finish_kill` can complete the waiters.

That is where a socket's RST is queued (with K1), and where a tensor's count is released. Both run IF-on-capable,
outside `CAP_GRAPH`, as CP-91/CP-92 require.

**Pinned processes.** Every `Arc<Process>` the closure touches comes from `g.snapshot()`, so it is pinned in the
guard and handed to `defer_process_drop` if it is the last (3304). The extracted closure takes the live maps through
that snapshot, and never through its own `get`.

## 5. What a tie does to operations already under way (790 §6)

**K2 keeps ordinary revoke semantics, and says so.** A revoke on main removes table slots and graph edges. It does
not cancel an operation already admitted through a handle: a syscall clones what it needs (`process.rs` 2378) and
finishes with that clone. K2 changes when a revoke happens, not what one does.

**K2's guarantee, exactly:** once the tie target is waitable, **no process holds a handle that descends from the tied
capability, and no install can name one** (CP-87: an install re-checks its parent under `CAP_GRAPH`). Not promised:
- that a syscall admitted before the revoke fails;
- that an object stops existing while another handle holds it.

**A parked channel receive** (790 §6's sequence):
- `B` resolves a tied descendant, then parks in `Channel::recv`. The tie fires.
- `B`'s slot is gone, but the receive stays parked.
  - If a peer sends, the receive completes with the bytes.
  - If no one does, it stays parked.
- `B`'s next call on that handle returns `EBADF`.

This is main's behaviour for every revoke. Leg E11 pins it, so a change to it is a visible decision, not a drift.
- Waking such a receiver would need a cancellation design for every blocking object.
- Merging remote removals into exit's peer close would break unrelated siblings (790 §1).
- So neither is K2's.

**Network objects: the guarantee N2 needs, with K1.** On main a dial installs its socket with no parent (790 §6), so
neither K2 nor any revoke reaches it. K1 changes that, and K2 relies on it:
- **A dial admitted before the tie fires and installing after it:** the install names its dial cap as parent, finds
  it gone, refuses with `ParentGone`, and resets the connection (K1 §3, T7). E12 runs this against a tie.
- **A socket already dialled from a tied descendant:**
  - it is the descendant's child, so the closure reaches it and it is removed;
  - its release resets it (`ResetOnDrop`), and the release runs before waitability (§4.3).
- **A read or send already admitted** (K1 §3a):
  - a read after the close copies nothing and returns `ENOTCONN`;
  - a send holding `tx` finishes queuing before the reset takes `tx`;
  - a send not yet holding `tx` returns `ENOTCONN`.

  So by waitability the reset is queued and no later byte follows it.
- **The completion barrier is `tx` plus the close check,** not a lock held across network work. Nothing blocks under
  `CAP_GRAPH`.

So N2's switched C3 (§7.4) is: "once the browser is waitable, no socket in `B` descending from `D` is usable, and a
RST is queued for every such connection, after its data". The peer's seeing that RST is an eventual observation, not
a claim about the instant of waitability (814 §6). That claim needs K1 and K2 both. K2 alone gives only the
handle guarantee above.

## 6. The spawn-to-tie race (Atlas, relay 772; 790 §4 passed)

**K2's answer: tie before granting.** The launch with K2:
1. derive `D0`;
2. spawn the broker with only its channels, so it holds nothing network-facing yet;
3. spawn the browser;
4. `SYS_CAP_TIE(D0, browser)`. On `ESRCH`, `D0` is already revoked: launch fails, the broker is reaped, and nothing
   was ever granted;
5. **only now** grant `D0` to the broker, without `GRANT` (A1).

If the browser dies between steps 4 and 5, the tie fires, and step 5's grant finds its source gone:
- `complete_grant` re-reads the source under `CAP_GRAPH` (4229-4275);
- a parked grant fails with donor `EBADF` and recipient `EPIPE` (`ipc/mod.rs` 572-589).

Nothing in the order depends on timing. This replaces N2's L1 order when K2 lands.

## 7. Proof

### 7.1 Kill-switch

Feature `cap-exit-tie`. Off:
- `SYS_CAP_TIE` returns `ENOSYS`;
- the payload is the `BTreeSet`, and `teardown`, `retire_one`, `close_handle` and `revoke_handle` are today's source,
  bit for bit. The sink parameter, the registry and the shared closure all compile only with the feature.

### 7.2 Host tests (790 §7: graphs, not verdicts)

The tests live in `tools/cap-graph-logic-tests`, over the same `cap_graph_logic` functions the kernel calls.
- **The model:** a graph of processes with edge maps, and a registry. The model's `teardown` and `close` call
  `revoke_closure` and then `reparent`, in the kernel's order.
- **Each test asserts on the graph and the registry after the operation,** not on a decision enum.
- **Host tests prove the functions, not their use** (814 §7). A kernel call site could still ignore a correct
  helper's result. Integration is proved by the scenario legs (§7.3), together with review of each call site.

The cases:
- **790's adjacent case:** `R -> D -> X` in dying holder `M`, `Y -> X` in live `B`, `R` in live `A`. After `M`'s
  teardown, `D`, `X` and `Y` are gone, `R` is untouched, and the registry is empty.
- **The same with `M` unregistered** (the kill path).
- **Nested ties in one dying map:** `D` tied to `P1`, `D2` (under `D`) tied to `P2`. After `M`'s teardown both
  entries are gone, and `P2`'s later teardown revokes nothing.
- **A target death while the holder is alive:** `D` held by live `W`, tied to `P`. After `P`'s teardown, `D`'s
  subtree is gone, `W`'s other caps are untouched, and the entry is removed.
- **An untied sibling and ancestor survive every case,** and an untied close re-parents exactly as today (main's 9
  tests stay).
- **The immediate path:** an ending target gives the same graph as a teardown, with no entry left.
- **Both serialized orders of tie and teardown:**
  - tie first gives one firing;
  - teardown first means no entry and an immediate revoke.
- **Identity through the production selector (814 7a).** The registry's lookup is one function, used by the kernel
  and the model alike: `ties_for(registry, target: &Weak<Process>) -> Vec<CapId>`, which compares with
  `Weak::ptr_eq`.
  - The host case builds two distinct process allocations **with the same pid**.
  - It registers a tie against the first, then tears down the second.
  - It requires that the second's teardown selects nothing and leaves the first's entry in place. Then it tears down
    the first, and requires exactly the first's tie to fire.
  - A PID-keyed selector fails at the second teardown, because it selects the first's tie.
  - The stale-`Weak` case stays: an expired entry's allocation can't be reused while the entry exists.

### 7.3 Scenario `cap_exit_tie` (feature `neo-test-cap-exit-tie`: `cap-exit-tie`, `net-socket-lineage`, `ipc-try-send`)

**The workers:**
- `B` is a broker-shaped worker. `P` is a browser-shaped worker. `M` is a middle holder. `K` is a killer. `C` is a
  canary holding an untied cap under the same root.

**The probes:**
- **"Usable before"** means `B` derives from its handle successfully, before the event.
- **"Gone"** means `sys_handle_info` on the slot returns `EBADF`. That is a table probe, never an object error such
  as `EPIPE`.
- Every "gone" probe runs after `sys_wait(P)` has returned, unless the leg says "at once".

**Test syscalls** (scenario kernels only), on `SYS_TEST_CAP_TIE`:
- op 0: the registry size;
- op 1: the fired count (a counter of seeds fired);
- op 2: arm the E9 seam;
- op 3: set the next pid, for E10's reuse;
- op 5: the tensor fixture's state: whether a fixture tensor's object is freed, and its release count (the Et legs).
- op 4: arm the E12 dial seam.

| Leg | What | On | Off |
|---|---|---|---|
| E1 natural exit | Init ties `D` to `P` (`0`), grants `B` a GRANT-less child, and `B` shows it usable. `P` exits; init waits; `B` probes | `B`'s child gone. Fired +1 | Tie `ENOSYS`; the child is usable |
| E2 kill by a third process | As E1; `K` (not the tie owner, not `P`) kills `P`. Init waits `P` (completion at the wait, not at `SYS_KILL`'s return) | gone | tie `ENOSYS`; usable |
| E3 fault | As E1; `P` takes a user fault | `P`'s exit is the fault code, then gone | tie `ENOSYS`; usable |
| E3m multithreaded kill (CP-85) | `P` has a second thread parked in a syscall when `K` kills it | Wait returns only after both threads; then gone | — |
| E4 tie after death | `P` exits; init holds `P`'s handle and doesn't wait. `B` holds a child of `D` | Tie `ESRCH`; `D` and `B`'s child gone **at once**, before any wait. Registry 0 | — |
| E5a grant after firing | Tie; `P` exits; wait; init grants `D` to `B` | `EBADF`; `B` holds nothing | — |
| E5b grant parked before firing | `M` holds `D` and `P`'s handle, ties, and starts `SYS_GRANT` of `D` to `B` (not receiving, so `M` parks). `P` exits; wait. `B` then receives | `M`'s grant returns `EBADF`, `B`'s receive `EPIPE`; no child installed | — |
| E6 holder closes | `D` tied, `B`'s child usable, and `C`'s untied sibling and init's ancestor `R` usable. Init closes `D` | `B`'s child gone; `R` and `C`'s sibling usable | `B`'s child usable (re-parented) |
| E7 holder dies, adjacent caps (790 §5) | `M` holds tied `D` and its child `X`; `B` holds `Y` from `X`; `R` stays with init. `M` exits naturally | `X` and `Y` gone; `R` usable. Registry 0 | `Y` usable |
| E7k | As E7, `M` killed | as E7 | — |
| E7n nested | As E7, plus `D2` (under `X`) tied to `P2`. `M` exits; later `P2` exits | `D2` gone with `M`; `P2`'s exit fires nothing: fired unchanged, registry 0 | — |
| E8 untied (compatibility guard, not a discriminator) | E6 and E7 without a tie | Children usable, re-parented (Q4) | the same |
| E9a exit first | Seam: `P`'s reap pauses after its Release store, before `CAP_GRAPH`. Init ties | `ESRCH`; `D` and `B`'s child gone at once; registry 0 then and after the reap; fired 0 from the teardown | — |
| E9b tie first | Init ties (`0`, registry 1), then arms the seam, then `P` exits | One firing (fired +1), registry 0, gone after wait | — |
| E10 reuse (cleanup and pid reuse; **not** an identity discriminator, 814 7a) | Tie `D` to `P`; `P` exits; wait. Op 3 makes the next spawn reuse `P`'s pid as `P'`. Canary `C` usable. Tie `D2` to `P'`; `P'` exits | After `P`: registry 0, fired +1. At `P'`'s spawn: nothing fires. After `P'`: `D2` gone, fired +1 exactly, `C` usable | — |
| E10i identity (814 7a; a kernel-harness leg) | The harness builds two process allocations, `Pa` and `Pb`, with the **same** pid (a test-only constructor; neither is scheduled). It ties `Da` to `Pa`, then runs the production teardown selector on `Pb`, then on `Pa` | `Pb`'s teardown selects nothing: `Da` live, registry 1, fired unchanged. Then `Pa`'s fires `Da` once: registry 0, fired +1 | — |
| E11 parked receive (the §5 contract) | `B` parks in `recv` on a tied channel descendant. `P` exits; wait. Init sends on the peer end | `B`'s receive returns the bytes; its next `recv` on the handle is `EBADF` | — |
| E12 dial admitted before firing (needs K1) | `B` dials with a tied descendant; the seam parks the dial after its scope check until the fired count moves. `P` exits | The dial returns `EACCES`; the peer sees a RST; fired +1 | — |
| Et tensor fixtures (814 7b) | In each subleg, a **tensor** `T` is the tied cap, `B` holds a GRANT-less child of it, and no other handle to the object exists outside `T`'s lineage. So the revoke's sink holds the object's last handle. Sublegs:<br>**Et1** target reap (as E1);<br>**Et2** target kill (as E2);<br>**Et3** tied close (as E6);<br>**Et4** holder death: `M` holds `T` and dies (as E7);<br>**Et5** immediate `ESRCH` (as E4) | Per subleg: `B`'s child is gone; op 5 says the object is freed with its release count +1. No `cap_graph_held_here` witness fires: a release under the lock panics the neo-test kernel, so a run that reaches the summary line proves every sink dropped after the guard | Et1–Et3: tie `ENOSYS`; `B`'s child usable; the object live |
| E12s socket already dialled | `B` holds a socket dialled from a tied descendant; the peer has sent a byte. `P` exits; wait | `B`'s socket gone; the peer sees a RST | `B`'s socket usable |

**Why each leg can fail** (790 §7):
- **No hook in a teardown site:** E1, E2 and E3 fail.
- **Retire before the closure, or a closure over the live maps only:** E7 fails (`Y` survives).
- **A registration on an ending target:** E9a fails (registry 1, not `ESRCH`).
- **Always revoking at once:** E9b fails (registry 0 at once, and the tie returns `ESRCH`, not `0`).
- **A no-op tie:** E1 and E10 fail (fired unchanged).
- **Pid-keyed matching:** E10i fails (`Pb`'s teardown selects `Da`), and so does the host identity case. E10 doesn't
  catch it, and makes no such claim.
- **Remote handles through `close_channel_peers`:** E6 and E11 fail (`R`'s channel closed).
- **A sink dropped under the lock, on any one path:**
  - the tensor witness fires in the matching Et subleg: Et1 for reap, Et2 for kill, Et3 for close, Et4 for holder
    death, Et5 for `ESRCH`;
  - `release_net`'s `!cap_graph_held_here()` assertion fires in E12s;
  - a sink that is never dropped fails the subleg's "freed" check instead.

**The control, `cap_exit_tie_off`, has its own expected results, not the same legs.**
- Only E1, E2, E3, E6, E7, E8 and E12s run.
- Each tie returns `ENOSYS`, and the leg goes on, so the survival is observed.
- The legs that need a tie to exist are skipped, and named as skipped on the control's line.
- What the control proves: the on-legs' "gone" comes from K2, not from the setup.

### 7.4 The N2 control that switches over

When K1 and K2 land, N2's C3 changes from "measure L1's window" to §5's claim. It runs on the launch order in §6, and
checks E12/E12s's observations on the real broker.

## 8. Concurrency (pitfall bank, `docs/concurrency-pitfalls.md`)

| Class | K2 | Discriminator |
|---|---|---|
| CP-1, lock order | Guards it: no new lock. The order stays `Channel.state -> CAP_GRAPH -> PROCESSES -> handles -> derivations` (3150). The closure releases each process's handles and derivations before the next process, as `revoke_handle` does (3866-3889). No handles or derivations guard is held while recursing, and public `revoke_handle` is never called inside `CAP_GRAPH` | Review against 3150. Every caller's lock lifetime is in §4.1 and §4.3 |
| CP-12, identity reuse | Touches it: the registry's process side | `Weak::ptr_eq`, never pid, through the one selector `ties_for`. The host same-pid case and E10i; the stale-`Weak` case. E10 is cleanup coverage only |
| CP-53, one-shot acquisition with no reclaim after the holder restarts | N-A. The class is a one-shot resource whose holder restarts and can't reacquire (bank 2744). K2 is authority revocation; no holder reacquires anything | — |
| CP-54, unbounded work under a lock | Touches it | The closure is O(depth × all edges in live maps + taken edges), once per teardown for all seeds together, not once per tie. Seeds ≤ 16 per target (§2) plus the dying holder's tied caps. The registry scan is O(live ties) |
| CP-61, a waiter on a revoked handle | Touches it: slot removal | `wait_any_core`'s revoke/rebind tests are kept, and E11 pins the parked-syscall contract |
| CP-85, an exit that retires only the caller | Touches it (r1 had this wrong). A kill's teardown runs before its surviving threads finish (6398, 6434); natural reap runs after the last thread (5158) | Waitability stays gated on both (`finish_kill`, 2857-2887). E3m |
| CP-87, revoke walk vs install | Touches it: the tie's revoke is a walk under the section an install needs | E5a, E5b, E12. `cap_graph_revoke`'s held-walk/install and two-CPU grant legs are kept |
| CP-88, laundering by close or exit | Changes it for tied caps only | E6, E7, E7k, E7n; E8 for untied; the host adjacent cases |
| CP-91, a last `Process` `Arc` dropped under the lock | Touches it | Every process `Arc` comes from `g.snapshot()` (pinned, deferred drop, 3304). The F1 witnesses are kept |
| CP-92, a tensor release parking under the lock | Touches it: remote removals | `RevokeSink` drops after the guard on every path (§4.3). The `cap_graph_held_here` witness runs on a tensor fixture on each path: Et1–Et5 |
| CP-95, the force-kill of a Ready-in-syscall thread | N-A: K2 adds no thread-state transition. This doesn't cancel `B`'s admitted syscalls (§5) | `kill_ready_in_kernel` and the last-thread wait guards are kept. E11 and E12 cover the in-flight contract |
| CP-111, an object drop doing work under a lock | Touches it: socket and TLS drops | Sockets are released by `release_net` outside the lock, and reset through K1's `ResetOnDrop`. E12s |

## 9. I-14, gate, review

- **I-14.** No driver and no DMA. The teardown already holds `CAP_GRAPH`. The added walk takes only the handle locks a
  revoke takes, none of them a governance lock.
- **Gate:** `full-alone` (`process.rs`, `syscall.rs`).
- **Review:**
  - The SMP core, so a cross-family lens: GPT-6.1-Sol, high. This revision is a re-check of 790's own items, so
    medium may fit if the PM prefers.
  - Muse reads it too, as Claude-authored security code.
- **Prior art.** The principle is seL4's derivation-tree revoke and Fuchsia's job/handle lifetime coupling, read for
  the principle only. Nothing is borrowed.

## 10. Steps

1. The PM routes this r2 for 790's re-check when K2's time comes: before the first slice that ships networking in an
   image.
2. The build, after K1 and the by-kind item. All three touch `process.rs` and `syscall.rs`, so building them in turn
   avoids three-way conflicts. K2's E12 legs need K1 on main first.
3. N2's launch order and C3 switch to §6 and §7.4.

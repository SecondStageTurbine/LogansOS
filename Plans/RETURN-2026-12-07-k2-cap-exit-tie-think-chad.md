<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 790 — K2 capability/process lifetime THINK — Chad

**Verdict: FAIL / revise the design before implementation.** Checks 2, 3 and 4 pass for the
proposed serialized, persistent registry. Check 1 fails the allocation requirement and needs
an explicit cleanup interface; check 5 fails the holder-teardown traversal as described;
check 6 leaves in-flight use unspecified; check 7 lacks several distinguishing proofs.
The Q4 relax-and-re-prove declaration itself passes.

Reviewed `docs/THINK-2026-12-07-k2-cap-exit-tie.md` at exactly
`0a04e13bfca08502943ad0d7a7962f14d8a9d40e` on
`origin/backup/k2-cap-exit-tie-think` (also its fetched tip), against main at
`a9ed8e581bf9e1396968b1d8b9f9acd7d29394ba`. The THINK's own source baseline is
`0247a683` (THINK:11); the main citations below are from the newer fetched main.
Dispatch: `Plans/DISPATCH-standing-review-relay.md`, with the task in
`Plans/RELAY-QUEUE.md`, relay 790. No kernel or userland implementation changed.

In this RETURN, `THINK:<line>` names the reviewed document on the reviewed commit;
other repository `file:line` citations name the main baseline above.

## 1. Teardown hooks, lock order, allocation and cleanup — FAIL

**Hook placement passes.** Natural reap stores `exiting` Release at
`kernel/src/sched/process.rs:5098`, invokes `lock_cap_graph().teardown` with interrupts
off at :5121, and completes waiters at :5127. Kill stores `exiting` Release at :6342,
takes CAP_GRAPH at :6421, removes from PROCESSES and inserts in DYING at :6423/:6424,
releases PROCESSES at :6433, then calls `g.teardown` at :6434. Normal kill completion
is through `finish_kill`, which gates on both teardown and remaining threads
(:2857, :2878), then calls `complete_process_waiters` at :2887. Thus the proposed
in-lock revoke precedes waitability on both paths, including fault-driven natural
reap; it is not necessary to add another graph lock.

**The existing traversal's lock order is reusable, with conditions.** The actual
order is `Channel.state -> CAP_GRAPH -> PROCESSES -> handles -> derivations ->
wait-any/scheduler` (`kernel/src/sched/process.rs:3150`). `revoke_handle` explicitly
holds no channel lock (:3844), scans sorted processes, and releases one process's
locks before visiting the next (:3866, :3889). `teardown`'s handle guard and
`derivations.take` guard have ended before `retire` (:3528). Kill has also released
PROCESSES before entering it. A helper called at these points need not invert
that order. Do not keep a handles/derivations guard while recursively revoking, and
do not call public `revoke_handle` from inside CAP_GRAPH.

**Allocation-free is false on main.** An unchanged-body extraction (THINK:63 and
:149) allocates under CAP_GRAPH: the first `revoked.insert` at
`kernel/src/sched/process.rs:3861`, detached-vector growth at :3862/:3890, the pinned
process snapshot and `.to_vec()` at :3866 (snapshot implementation :3449), and
`remove_cap_ids`' removed-vector growth at :2445/:2451. Even today's teardown drain
collects a Vec under the lock (:2484). The allocator takes its own heap mutex
(`kernel/src/mm/heap.rs:125`). This is pre-existing allocation, not evidence of a
new ABBA cycle, but it cannot satisfy the requested no-allocation property.

Concrete sequence: CPU 0 tears down P, holds CAP_GRAPH, and fires D's tie; an
unchanged revoke body creates an empty BTreeSet and inserts D, allocating its first
node before unlocking. CPU 1's grant spins for CAP_GRAPH during that allocation.
No unusual race or memory pressure is required. Specify scratch/storage reservation
and failure handling if allocation-free is required, or explicitly change the
requirement; merely splitting the function does not establish it.

**Detached must escape every caller, not just teardown.** Main `retire` and
`retire_one` return `()` (:3487/:3515). `close_handle` returns only the single removed
handle (:3557/:3570). A subtree-revoking retire must propagate all removed handles
to an outer owner that outlives the graph guard, including close and the immediate
ESRCH path. Otherwise: CPU 0 closes tied tensor D under CAP_GRAPH, a local helper's
Detached becomes the last handle count and drops on return; `release_tensor`
(:2178) can park behind a reservation while CPU 1 spins IF-off for CAP_GRAPH.
This is exactly the witness at :2184. `CapGraph`'s pinned-process deferral
(:3304) must likewise survive extraction of the revoke body. The THINK's intended
deferral is sound, but its interfaces do not yet describe all these sinks.

**Joining revoked handles to the exiting process's drain needs provenance.**
THINK:66 says revoked handles join teardown's drop. That cannot mean passing the
entire union through the existing `close_channel_peers(drained.handles(), pid)`
(:5124/:6566). That function (:6665) calls `Channel::close_peer`, which closes
both endpoint states and wakes foreign waiters (`kernel/src/ipc/mod.rs:757`).
Concrete sequence: a live WM retains channel ancestor R and an untied sibling U,
and ties descendant D to unrelated P. P exits; appending revoked D to P's drain
and processing that union closes the shared channel, breaking R/U outside D's
subtree. Ordinary revoke does not do this (:3889). Keep process-exit peer cleanup
separate from remote capability removals, with object-specific releases after
unlock; sockets' last-handle cleanup is at :2227 and must remain outside CAP_GRAPH.

Design note, not an additional failure: main's `CapGraph` is a per-acquisition
guard (:3276/:3297), not durable graph state. Interpret THINK:71 as a registry in
the persistent CAP_GRAPH payload (currently the static BTreeSet at :3168), exposed
through the guard. A plain new BTreeMap field initialized in each guard would lose
every registration on syscall return. Spell out the persistent payload in revision.

## 2. Two-CPU registration versus exit/kill — PASS for the stated protocol

I found no missed registration or double fire in the proposed protocol, assuming
the persistent registry and removal rules of THINK:41/:85. The ordering is supplied
by the graph lock as well as the flag: ticket acquisition is Acquire
(`kernel/src/sync/ticket_mutex.rs:51`), unlock is Release (:106).

Let S be the exit's Release store, T the tie's graph critical section and X the
teardown's graph critical section. Main puts S before X (:5098/:5121 or
:6342/:6421).

- CPU 0 runs T first, reads false and registers D. CPU 1 runs S, then X; X finds,
  removes and fires D's entry. If S races T's read and T still reads false, X is
  still later in graph-lock order and finds the entry.
- CPU 1 runs S and X first. CPU 0's later T is ordered after X's unlock; it cannot
  read the pre-S false value and register. It sees `exiting`, or lookup finds the
  process gone, and revokes immediately without registering.
- CPU 1 runs S and pauses before X; CPU 0's T sees true and revokes immediately,
  creating no entry for X to fire again. If T reads false in an unsynchronized
  race before X, the first case applies instead.

Holder-close and target-teardown also serialize. Whichever revokes first removes
the registry entries for **all** removed CapIds, not just the selected root. The
later event finds no entry/live capability and cannot release it twice. Natural
versus forced teardown is owned by the exit-state CAS (:5092/:6329); forced reaps
complete through DYING rather than rerunning teardown (:5083).

Preserve those requirements in code: resolve/check the live source under this
same guard, pin any Process Arc obtained under it, and do not retain an unchecked
list of overlapping tie roots across mutations. These are implementation
obligations, not a counterexample to the flag/lock proof itself.

## 3. Weak pointer identity and address reuse — PASS

THINK:71/:73 stores an actual `Weak<Process>`, not a cached integer address. Main
keeps Process instances in Arc allocations (`kernel/src/sched/process.rs:2740`),
and `get` clones the same Arc (:3065). A retained Weak keeps the backing allocation
allocated after the last strong Arc drops, although the Process value is destroyed.
Consequently a new Process cannot occupy that allocation while the stale registry
Weak still exists. Removing the Weak permits reuse, but also removes the old
comparison key. PID reuse is irrelevant to this identity test.

Checked the installed toolchain's primary source as well:
`$SYSROOT/lib/rustlib/src/rust/library/alloc/src/sync.rs:324` explicitly documents
the retained backing allocation, :2132 destroys only the value at last-strong drop,
:3401 compares pointer identity, and :3488 frees storage at last-Weak drop.
Use pointer equality against a downgrade/as_ptr of the dying Arc without
dereferencing an expired Weak. A raw pointer without its retained Weak would not
have this proof. No upgrade is necessary just to compare identities.

## 4. Tie before grant; revoked source at rendezvous — PASS, for capability installation

THINK:95-106 fixes the original launch window: the fresh broker has only channels
until the browser exists and the tie succeeds. Death before tie means ESRCH and
revocation of D, with no grant attempted. Death after tie but before grant means
the source is gone at grant completion. This guarantees ordering relative to
teardown; it does not turn the earlier `exiting` store into the revoke boundary.

Main's `complete_grant` acquires CAP_GRAPH at
`kernel/src/sched/process.rs:4229`, re-reads the source by CapId at :4233, and
installs the child with that CapId as parent at :4275 under the same guard.
An earlier syscall-time source clone is dropped before parking
(`kernel/src/arch/x86_64/syscall.rs:9467`, :9476), so it is not stale install authority.

Concrete checked orders: CPU 0 completes the child install, then CPU 1 fires the
tie and reaches that child's recorded edge; or CPU 1 fires first, then CPU 0's
completion gets `GrantorBadCap`. Already-parked grants are covered: receive-side
completion maps that error to donor EBADF and recipient EPIPE
(`kernel/src/ipc/mod.rs:572`, :589). With receiver already parked, donor-side
completion does the symmetric wake/error (:509/:526). If revocation precedes
initial syscall lookup, `sys_grant_impl` returns EBADF and fails the parked receiver
(`kernel/src/arch/x86_64/syscall.rs:9420`). No child is installed in any failed case.
The dial/socket exception in check 6 is a different install path, not a flaw in
this grant proof.

## 5. Holder-drop rule and Q4 compatibility — FAIL for traversal; declaration PASS

Main genuinely depends on re-parenting. The fetch broker derives a request root,
then closes its received root and keeps the derived authority usable and revocable
by its launcher (`userland/fetch-broker/src/main.rs:96`, :116, :124). Those NetDial
caps retain REVOKE, so one could explicitly become tied; there is no kind exclusion
in THINK:29. Tying the cap being closed would intentionally revoke its request
subtree and break that startup sequence. Tying only the launcher's D is compatible:
the broker's granted child is untied under THINK:38, so closing it still re-parents
its children back toward D. Do not propagate the tied flag to grants/derives.

Other explicit compatibility guards are the supervisor contract in
`docs/ADR-010-capability-system-foundation.md:115`/:124, the main cap-graph close,
exit and kill tests (`userland/neo-init/src/main.rs:7080`, :7107), and the host test
for retiring adjacent caps (`tools/cap-graph-logic-tests/src/lib.rs:303`).
THINK:44-48 **does** call the narrowing a relax-and-re-prove, names the added ledger
invariant and makes scenario K2 its guard. E6/E7/E8 are the intended positive and
untied regression checks. This declaration passes; it is not a silently relaxed Q4.

The missing traversal rule is substantive. `teardown` drains handles and takes
the holder's **entire** derivation map before calling retire
(`kernel/src/sched/process.rs:3528`). The proposed unchanged revoke walk discovers
children only from remaining registered processes' maps (:3866/:3871). Kill has
already removed the holder from PROCESSES (:6423).

Concrete counterexample: M holds tied D and its derived child X; B holds Y granted
from X, so `R -> D -> X -> Y`, with R held by another live process. CPU 0 exits M:
it takes the edges `D -> R` and `X -> D` out into `dying`. In retire it notices D is
tied and invokes the proposed unchanged live-map revoke rooted at D. CPU 1/B's Y
still records parent X, but no scanned edge says X descends from D. The walk adds
neither X nor Y, and Y survives. Doing ordinary re-parenting first is also wrong:
Y becomes a child of R, bypassing D. This sequence is entirely serialized by
CAP_GRAPH; another lock does not fix it.

Require the revoke closure to include the taken `dying` edges, or compute all tied
subtrees before taking/re-parenting edges (and account explicitly for kill's
unregistered holder). Seed a known CapId even though its table slot is already
drained. Specify handling of several nested tied roots in one dying map and
removal of their registry entries. Expand E7 and the host graph model to this
adjacent-cap case; a boolean tied/untied decision test alone cannot catch it.

## 6. In-flight use of an object — FAIL: semantics and proof absent

THINK:30 promises subtree revoke; that can mean table invalidation, but does not
by itself cancel an operation already admitted through a handle. The note never
states which guarantee is intended for blocked operations. Main deliberately
clones handles (`kernel/src/sched/process.rs:2378`) and permits already-admitted
operations to finish; `revoke_handle` removes slots, not every outstanding object
reference or wait registration.

Concrete blocked-syscall sequence: CPU 0/B resolves a tied channel descendant in
`sys_recv_impl` (`kernel/src/arch/x86_64/syscall.rs:6944`) and parks in
`Channel::recv` (`kernel/src/ipc/mod.rs:273`). CPU 1 tears down unrelated P and
revokes the tied subtree. A retained ancestor/unrelated handle keeps the channel
object live. Slot removal notifies wait-any (:2278 in process.rs), but ordinary
revoke does not extract the `RecvBlocked` thread from Channel.state. After P is
waitable, a peer can send; `Channel::send` consumes that parked receive and copies
the bytes (:169/:176), without rechecking B's vanished CapId. The operation may
also stay parked forever if nobody sends. Merging remote revocations into exit's
peer-close drain could wake it, but produces the unrelated-sibling break in check 1.

The networking consequence is stronger than merely a late syscall return. With
`net-dial-cap`, B snapshots scope at
`kernel/src/arch/x86_64/syscall.rs:6187`, then does DNS/TCP work (:6224/:6229).
CPU 1 tears down P and revokes D while CPU 0 is delayed after that scope check.
CPU 0 resumes, creates a connection and installs the socket with **no parent** at
:6258. This is expressly intentional on main (:6255). B is alive, so its `exiting`
check cannot reject the install. D's revoke neither cancels that operation nor
reaches an already-created socket root. Thus THINK:142's future N2 assertion
"no network object in B after the browser is waitable" does not follow from K2
alone. A pre-existing completed dial also supplies a simpler counterexample.

State explicitly whether K2 preserves ordinary table-only revoke semantics, and
scope the claimed guarantee accordingly, or define cancellation/revalidation,
lineage for created resources, post-unlock wake/cleanup, and the completion barrier
needed before waitability. Holding CAP_GRAPH over blocking object work is not a
solution. Add a parked-channel leg and a scope-admitted/dial-delayed leg that
observe the chosen completion/effect contract, not only a later handle lookup.

## 7. Ten legs, feature-off control, host tests and pitfall table — FAIL

These are proposed tests, not implemented or executed K2 results. Per-leg review
of THINK:125-134:

| Leg | Discriminates against missing mechanism? | Required tightening |
|---|---|---|
| E1 | Yes: successful tie stub with no teardown hook leaves B's descendant live. | Confirm the handle was usable before exit and use a table probe after wait, not an object error such as EPIPE. |
| E2 | Yes, for the forced-teardown hook. | Keep tie owner and killer alive and separate from P; check completion at wait, not SYS_KILL return. |
| E3 | Yes, for fault-to-teardown coverage. | Require the expected user fault exit and successful pre-fault tie. |
| E4 | Yes, for immediate revoke on dead target. | Check both ESRCH and D's invalidation with a retained process handle; no wait consumption needed. |
| E5 | Yes, for grant after firing. | Wait for P teardown; include a grant already parked before firing to exercise completion's source recheck. |
| E6 | Yes, for tied close versus ordinary retire. | Prove B's child was live first, and prove unrelated ancestors/siblings still live. |
| E7 | Yes for a direct child, incomplete for the actual teardown graph. | Include D and intermediate X in the same dying holder as in check 5, nested ties, and forced-holder death. |
| E8 | **No, intentionally.** Main's untied re-parenting already passes this. | This is a compatibility guard against overbroad revoke, not an absence-of-K2 discriminator. |
| E9 | Partial: an always-false/no-hook variant can fail, but coverage is not both lock orders. | A synchronized pause after the Release store makes the tie read true: require ESRCH, immediate D/child removal and no retained entry. Separately force registration before the store/teardown and count one firing. |
| E10 | **No, as written.** Doing nothing passes "new process's teardown revokes nothing." | Force PID reuse with a fixture; main allocates monotonically via NEXT_PID (:495 in process.rs). Prove old ties removed, retain an unrelated live canary, tie a new D2 to the new allocation, then require D2 to fire exactly once. Add a retained-stale-Weak identity host case rather than assuming normal PID churn tests address reuse. |

Concrete false-positive sequence for E9: the broken syscall returns success and
registers even on `exiting=true`; the exit CPU is paused after its store, the other
CPU registers, then exit resumes and fires once. The listed final EBADF-after-wait
oracle passes despite violation of the required immediate ESRCH behavior
(THINK:39). Conversely an implementation that always immediately revokes every
tie can satisfy the destructive postconditions without ever testing the
registered-before-exit path. A successful-tie/pre-death-liveness assertion is needed.

Concrete false-positive sequence for E10: make SYS_CAP_TIE a success-returning
no-op. Tear down P, create another P at the same PID through a fixture, tear it
down. Neither teardown revokes anything; the stated oracle passes. No live canary
or registry invariant is specified to distinguish correct identity handling.

**Off control:** THINK:136 correctly expects ENOSYS and E1 survival. It is supposed
to pass with K2 absent; it is the feature-on E1 oracle that must then fail. It
cannot literally "run the same legs" while retaining E4's ESRCH and all feature-on
expectations. Define separate expected results/setup so ENOSYS does not abort at
the first tie and prevent the E1 survival observation. A concrete broken build
that has no K2 at all already passes the two stated off observations. That is a
useful baseline, not independent proof that every on leg distinguishes the hook.

**Host tests:** THINK:117-119 identifies useful branch decisions, but pure
boolean verdicts could pass while every kernel call site ignores them. Today's
`kernel/src/sched/cap_graph_logic.rs:16`/:30 contains only resolve/reparent, and
the host model's retire at `tools/cap-graph-logic-tests/src/lib.rs:193` exercises
today's graph rule. Require assertions over post-operation graphs/registries,
including the dying intermediate, nested ties, entry cleanup, already-exiting
immediate revoke and both serialized orders. Concrete absent-mechanism sequence:
return the correct `Revoke` enum in a tested helper, ignore it in kernel retire,
and execute old re-parenting; decision KATs pass while B's child survives.

**Pitfall consultation is present**, satisfying the section-presence requirement
(THINK:145), but its coverage/discriminators need revision:

| Class | Assessment and discriminator needed |
|---|---|
| CP-1 | Relevant. Review the complete caller lock lifetimes and cleanup sinks, not merely an unchanged helper body (check 1). The actual order is documented at process.rs:3150. |
| CP-53 | Mischaracterized as proof of recovery ownership. The bank's class is one-shot acquisition/reclaim after holder restart (`docs/concurrency-pitfalls.md:2744`), not generic authority revocation. Mark N-A with that rationale, or add a genuine broker/owner restart and reacquisition test; E1-E3 do not prove reclaim. |
| CP-85 | Process-level placement is right; the claim "after its last thread" (THINK:151) applies to natural reap (process.rs:5158), not forced teardown with syscall survivors (:6398/:6434). Keep the existing last-thread/waitability guards and name a multithreaded fault/exit regression discriminator. |
| CP-87 | Relevant. E5 proves the after case; retain cap_graph_revoke's held-walk/install and two-CPU grant tests (:3905/:4224), plus parked-grant completion. |
| CP-88 | Relevant. E6/E7/E8 must include the taken adjacent edges and untied siblings (check 5), not just one direct child. |
| CP-91 | Relevant, but the row conflates process-Arc shootdown with handle-release parking. Keep existing F1/pinning witnesses (bank :4153) and route every new lookup/upgrade through the pin discipline. |
| CP-92 / CP-111 | Missing explicit rows. Detached addresses tensor parking and general object-drop work (bank :4209/:4821); exercise last tensor/socket removals through target death, tied close, holder death and immediate ESRCH. The socket assertion alone does not prove all paths. |
| CP-12 / CP-61 | Missing relevant identity/wakeup rows (bank :566/:2948). Use retained Weak/address-identity and live-new-target tests; retain wait_any_core revoke/rebind tests and add the ordinary parked-syscall contract from check 6. |
| CP-95 | No new force-zombification transition is a reasonable N-A rationale, but it does not establish cancellation of B's admitted syscall. Retain kill_ready_in_kernel/last-thread wait guards and add the independent in-flight-use discriminator. |
| CP-54 | Relevant to the bound claim. Main revoke scans all registered processes and iterates all edges until a fixed point (process.rs:3866/:3867), once per tie if called repeatedly. THINK:161's subtree-size bound omits unrelated processes/edges and depth; state the real bound and the tie-count resource policy (bank :2757). |

## Evidence run and limits

- Ran the required fetch/show and read the exact relay-790 queue line. Created
  `codex/k2-cap-exit-tie-think-chad` from the fetched origin/main for this RETURN.
- Semantic search health check failed: `127.0.0.1:8404` connection refused; used
  direct source/document reads as the dispatch permits.
- Ran `cargo test --manifest-path tools/cap-graph-logic-tests/Cargo.toml --target
  x86_64-unknown-linux-gnu`: **9 passed**, 0 failed; doc tests 0. These are main's
  existing tests, not K2 host tests.
- Ran a read-only Python reproduction of the existing fixed-point traversal over
  the remaining maps after taking `D -> R, X -> D`: the revoked set stays `{D}`
  and Y with parent X survives. This models check 5's traversal counterexample;
  it is not an executed kernel reproduction.
- Did not build a kernel, run QEMU, run a close gate, reclaim disk, or run any
  proposed K2 scenario/control. The THINK says nothing is built; no seat-reported
  runtime result has been adopted as my own.

Revise the teardown/retire traversal and deferral interfaces, state the in-flight
contract and its N2 limit, and strengthen the proof matrix before starting code.

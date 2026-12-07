<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 814 — K2 r2 narrow re-read — Chad

**Verdict: items 1, 5 and 6 CLOSED at design level; item 7 OPEN for two proof gaps.
The relay-790 passes on items 2-4 stand.** No new implementation defect is claimed:
this is a review of an unbuilt design. Revise the identity discriminator and name
the tensor fixtures before treating the proposed proof as complete.

Reviewed exactly `30a2ddde39df37b23162b83557d1dc3204a5b9a1` on
`origin/backup/k2-cap-exit-tie-think`, also the fetched branch tip. Compared its r2
with rebased r1 `8ddb92afa` and my relay-790 RETURN,
`Plans/RETURN-2026-12-07-k2-cap-exit-tie-think-chad.md`. Read the standing dispatch
and relay 814's exact queue line. This RETURN branch starts at fetched
`origin/main`, `4469c0644`; only this RETURN is changed.

Below, `THINK:n` means `docs/THINK-2026-12-07-k2-cap-exit-tie.md:n` at the reviewed
commit. Kernel, Cargo and pitfall-bank citations use the THINK's explicit source
baseline, `158d2e3a6` (THINK:21). These are design obligations, not executed K2
results.

## Item 1 — allocation, lifetime of sinks, provenance — CLOSED

**Sections 3, 4.1 and 4.3.** The persistent payload is now explicit at THINK:77-91:
the registry survives guard acquisition/release. THINK:96-110 openly replaces
allocation-free with permission to allocate and acceptance of fatal heap
exhaustion. This answers the old false allocation-free claim; it does not prove
that killing a process can recover an exhausted heap.

The leaf-lock argument is sound for ordinary progress. The allocator masks
interrupts, takes its heap mutex, performs first-fit allocation, and releases the
mutex before reporting failure (`kernel/src/mm/heap.rs:125`). The reporting hook
only updates an atomic counter (`kernel/src/observability.rs:301`). The region is
mapped during boot (`kernel/src/mm/heap.rs:180`, :215); allocation does not map
pages, grow the heap, shoot down TLBs, or acquire CAP_GRAPH. There is no reverse
heap-to-CAP_GRAPH edge in this path. Allocation can spin behind another CPU's
heap critical section, so THINK:101's literal "can't wait on another CPU" should
say "cannot park or introduce a lock cycle". This wording does not reopen the
allocation issue.

Checked the exhaustion case explicitly: CPU 0 holds CAP_GRAPH during reap or
kill; a revoke-set insertion or sink-vector growth cannot allocate; the heap
guard has already released when allocation returns null. Infallible collection
allocation then takes the fatal allocation-error path. The profiles abort
(`Cargo.toml:187`, :190), and the kernel panic handler never returns
(`kernel/src/panic.rs:28`, :82). It does not unwind the partially drained graph,
run sink destructors under CAP_GRAPH, or publish successful process completion.
Another CPU may remain spinning for CAP_GRAPH after that fatal failure. That is
kernel failure under the newly stated policy, not successful teardown or an OOM
recovery guarantee. On that openly changed requirement, both teardown paths are
sound; an OOM-surviving kill would need a different design.

THINK:191-202 requires a caller-owned `RevokeSink` before the guard, including
close and immediate ESRCH, rather than hidden helper-local `Detached` values.
THINK:214-219 additionally requires explicit consumption before waitability:
natural reap before `complete_process_waiters`, kill before completion through
`finish_kill`. Declaring the sink before the guard alone would not establish
this second ordering; the separate requirement does. The implementation must
scope or explicitly drop the sink there, including early-return paths.

The existing placement supports that requirement: natural reap's graph section
is `kernel/src/sched/process.rs:5121`, completion :5127; forced teardown is :6434,
and its completion publication is `finish_kill(TeardownDone)` at :6584. Last-thread
reap cannot complete it earlier while `teardown_pending` is true (:2865, :2878).
Pinned scan references retain the existing deferred-drop discipline at THINK:221.

Provenance is now explicit: only the dying process's `own` drain goes through
`close_channel_peers` and `close_net` (THINK:204-206). `remote` never goes through
peer-close (THINK:207-212). Thus firing a tie held elsewhere cannot close the
shared channel beneath a surviving ancestor or untied sibling. This closes the
relay-790 cleanup-interface and provenance failures.

## Item 5 — closure, taken edges, nested ties, Q4 — CLOSED

**Sections 2 and 4.2.** THINK:140-156 defines one pure fixed-point closure over
both live maps and the taken dying map. Seeds are collected together before
any re-parenting (THINK:158-177), even when the holder has already left
PROCESSES. They are CapIds, so the seed's slot need not remain installed.

Replayed the old counterexample: M holds `D -> R` and `X -> D`, live B holds
`Y -> X`, and live A retains R. Seed D enters the set. The taken edge adds X;
the live edge then adds Y. Steps 4-5 remove the corresponding live slots/edges
and taken keys, and only step 6 retires the remaining untied edges. The kill
case gives the same result because M's registration is unnecessary once its
taken map is supplied (THINK:166-169). R and an untied sibling survive. A small
read-only Python fixed-point model confirmed this, including nested D2 under X;
this was a model check, not a kernel test.

Every revoked id, including nested tied descendants, leaves the registry
(THINK:172-176); a later teardown of D2's other target has nothing to fire.
Ordinary revoke shares the closure under the feature (THINK:155), and the general
entry-removal rule also applies to revoked capabilities (THINK:62). Close and
immediate ESRCH use the same removal steps (THINK:180-184).

Ties belong to individual CapIds and explicitly do not propagate through grant
or derive (THINK:55-57). This preserves the broker's untied-child close and
re-parenting behavior. The Q4 narrowing remains openly declared, with a ledger
invariant and scenario guard (THINK:65-69); untied retirement remains unchanged
(THINK:177, :182). The previous declaration pass stands.

## Item 6 — precise handle guarantee and in-flight cases — CLOSED

**Section 5, legs E11/E12.** THINK:227-246 now distinguishes installed handles
from operation-local clones. The guarantee at THINK:231-234 is precise when
"holds a handle" means an installed table entry, as that paragraph and its
parked-receive example specify. It does not forbid an admitted syscall from
retaining its internal clone or completing later.

The closure removes the entire recorded subtree under CAP_GRAPH. An install
ordered before it records an edge the closure reaches; an install ordered after
it fails its parent check. Main enforces that check at
`kernel/src/sched/process.rs:3646-3657`; grant completion holds the same graph
guard across source lookup and installation (:4224-4237, :4275). Therefore after
waitability no table entry remains in that lineage and no later install can
successfully name a removed parent. A new unrelated root granting authority to
the same object is outside this lineage claim.

E11 (THINK:354) pins the chosen ordinary-revoke behavior: receive parked before
the revoke, target waited, peer sends, admitted receive gets the bytes, next
lookup gets EBADF. Peer-closing remote removals or adding cancellation changes
that result. E12 (THINK:355) delays an admitted dial after scope checking and
requires the later parent-checked install to fail with EACCES and reset the
connection. Without K1's parent lineage/recheck, that dial can install a socket
root and succeed. E12s separately covers an already-installed socket.

K1 remains an explicit unbuilt dependency of the networking extension
(THINK:248-266, :413-414). These checks close K2's table/lineage contract; they
do not independently validate K1's tx/reset implementation. Also, queuing a RST
before waitability (THINK:260) cannot imply that a remote peer has already
received it by waitability. Read the peer observation in THINK:264-266 as an
eventual test observation, or change that sentence to "RST queued" if a claim
at that exact instant is intended. This note does not falsify the narrower K2
handle guarantee being reviewed.

## Item 7 — discriminating proof, control, host model, pitfall rows — OPEN

**Sections 7.2, 7.3 and 8.** Most of the old gaps are closed. The following maps
each leg to the mutation its expected result can detect; E8 is intentionally a
compatibility guard, as r2 now says.

| Leg and enforcing THINK line | Mutation and distinguishing result |
|---|---|
| E1, :339 | Missing natural teardown hook/no-op tie: successful pre-event use remains usable or fired count stays unchanged. |
| E2, :340 | Missing forced teardown hook: third-party kill completes at wait but B's child survives. |
| E3/E3m, :341-342 | Missing fault teardown hook, or early forced wait completion with a surviving syscall thread: fault result/gone or both-threads-before-wait condition fails. |
| E4, :343 | Registering/returning success on an already-dead target, or ESRCH without immediate revoke: return code, immediate probes or registry-zero assertion fails. |
| E5a/E5b, :344-345 | Installing from a stale grant source, including an already-parked donor: EBADF/EPIPE and no-child requirements fail. |
| E6, :346 | Ordinary retirement of a tied close: child survives. Overbroad revocation also fails the ancestor/sibling liveness requirements. |
| E7/E7k, :347-348 | Live-map-only closure or retire-before-closure on natural/forced holder death: Y survives the taken intermediate X. |
| E7n, :349 | Leaving a revoked nested id in the registry: later P2 teardown finds/fires it or registry remains nonzero. |
| E8, :350 | Revoking ordinary untied retirements: children fail their survival probes. This is deliberately expected to pass without K2. |
| E9a/E9b, :351-352 | Ignoring ending state: E9a fails immediate ESRCH/empty registry. Always revoking immediately: E9b fails successful registration/registry 1 and subsequent single firing. |
| E10, :353 | Now detects a no-op tie or leaked registry entry. **Does not detect PID-only identity with otherwise correct removal**, despite the claim at :364. |
| E11, :354 | Cancelling admitted receive or peer-closing remote handles: post-wait bytes do not arrive; failing slot removal breaks next-call EBADF. |
| E12/E12s, :355-356 | Omitting delayed-install parent validation, existing-socket lineage, or reset: EACCES, gone-slot or peer-reset expectations fail. |

**Open 7a: the claimed identity mutation passes E10.** Section 7.3, THINK:353
and :364. Concrete sequence with the sole mutation `Weak` identity -> PID:

1. Register D against PID 7. Tear down P(7), revoke D, remove its registry entry,
   increment fired once. Registry is zero, exactly as E10 requires.
2. Spawn P'(7). There is no old entry to match; spawning itself fires nothing.
3. Register fresh D2 against PID 7. Tear down P'(7), revoke D2 and remove its
   entry, increment fired once. Unrelated C remains usable.

Every E10 oracle passes. The prose's predicted spawn firing/double D2 firing
does not follow from PID-only matching. The read-only Python mutation model
reproduced this false positive. Keep E10 as cleanup plus PID-reuse coverage,
but remove the false discriminator claim. For identity, require a retained
old-target entry in a host/test fixture, two distinct process allocations with
the same test PID, and the actual matching helper used by the kernel; tearing
down the new allocation must not select the old tie. Section 7.2's stale-Weak
case (THINK:315-316) proves allocation retention, but specifies a fresh Arc's
address, not equal PIDs routed through the production selector. Strengthen that
case if it is to kill the PID-only mutation. Item 3's identity design still passes.

**Open 7b: tensor witnesses have no explicit fixture.** Section 7.3, THINK:366-367,
and section 8's CP-92 row at THINK:393 claim witness execution in E1/E6. Neither
E1 nor E6 names a tensor capability; their derive and table probes can use
channels alone. Concrete mutation/sequence: put only the immediate-ESRCH path's
sink inside its graph scope, tie a channel D to an already-dead P in E4, remove
its table subtree, and drop that channel-only sink under CAP_GRAPH. E4's ESRCH,
EBADF and empty-registry probes all pass; E1/E6 use their unaffected sinks,
and E12s's socket assertion cannot observe E4. No tensor-release witness runs
on the defective path. A tied close or holder-death-only sink mutation has the
same coverage problem without explicit object fixtures at those sites.

Specify tensor removals through target reap, target kill, tied close, holder
death and immediate ESRCH, and assert the release/free result with the existing
held-graph witness. Name which leg/subleg supplies each fixture. E12s already
does specify a socket, so its socket-drop witness is grounded. This is missing
proof coverage, not a claim that the §4.3 sink design itself is wrong.

The **off control is CLOSED**: THINK:369-373 lists only meaningful off legs,
requires ENOSYS without aborting the setup, observes survival, and names skipped
on-only legs. It is a baseline with its own expected results.

The **host graph/registry requirement is CLOSED**: THINK:295-316 requires
post-operation graph and registry assertions, adjacent taken edges, an
unregistered holder, nested entries, live-holder target death, immediate ESRCH,
both serialized orders and untouched ancestors/siblings. One caveat: the
sentence at THINK:298-299 overstates what pure host tests prove. A kernel caller
can still ignore a correctly tested helper result; the scenario legs, together
with call-site review, establish integration. The host assertions themselves
are the requested improvement over decision-only KATs.

The **pitfall classes are CLOSED** as consultation: THINK:384-395 adds the right
identity (CP-12), slot-wait (CP-61), tensor parking (CP-92) and general object-drop
(CP-111) classes. It separates CP-91's pinned Process Arc from handle cleanup,
corrects forced versus natural teardown for CP-85, marks CP-53 N-A for the right
reason, and counts live-map/taken-map work and the registry scan for CP-54.
Checked these against `docs/concurrency-pitfalls.md:566`, :2744, :2757, :2948,
:4153, :4209 and :4821. The identity and release discriminator shortcomings
above remain proof gaps in those otherwise relevant rows.

## Items 2-4 — previous passes stand

- **2 CLOSED / PASS retained:** persistent graph-lock serialization, target
  ending behavior and complete registry removal remain required by sections
  2-4 (THINK:60-63, :77-91, :158-176). Tie first registers an entry teardown
  consumes; teardown first leaves an ending target and immediate revoke, not a
  late registration. Preserve the original protocol: read/recheck `exiting`
  Acquire and validate the source inside the same CAP_GRAPH acquisition as
  registration. E9a/E9b now demand both orders. The r2 narrative is shorter
  than r1's race table; it does not license moving the check outside the lock.
- **3 CLOSED / PASS retained:** section 3, THINK:92-94, explicitly retains the
  Weak allocation and compares using `Weak::ptr_eq`, without upgrade or expired
  dereference. A new allocation cannot reuse that address while the old Weak
  lives. The E10 proof gap does not invalidate this design argument.
- **4 CLOSED / PASS retained:** section 6, THINK:270-282, retains derive, spawn
  broker with channels only, spawn target, tie, then grant. ESRCH never grants;
  death after tie makes completion's source lookup fail under CAP_GRAPH.
  E5b now adds parked-grant coverage. Checked the baseline source re-read and
  installation at `kernel/src/sched/process.rs:4229`, :4233, :4275.

## Evidence and limits

Ran the required fetch/show, read the exact queue line, r2 end-to-end, its diff
from rebased r1, relay-790 RETURN, and the cited baseline allocator, panic,
graph/install/grant, reap/kill and pitfall sections. Ran only the read-only
Python closure and PID-mutation models described above, plus Git status/diff
checks for the RETURN. Semantic-search health at `127.0.0.1:8404` refused the
connection; used direct reads as permitted.

Did not build, run host Rust tests, run QEMU, run proposed K2 scenarios/controls,
run a close gate, or reclaim disk. No K2 execution result is claimed, and no
seat-reported runtime result is adopted as my own. Existing unrelated untracked
content in the worker was left alone.

Cleanup: removed nothing; created no throwaway checkout/worktree, build output or other review artifact outside this committed RETURN, and performed no build requiring cargo clean.

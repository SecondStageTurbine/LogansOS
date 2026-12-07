<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 811 — lend owed tail — Janus

MODEL: GPT-6 (Codex). EFFORT: high. Independent source review of the rendezvous protocol and its scheduling boundaries.

**Verdict: changes requested.** The core owed-tail repair passes the valid-peer protocol walk (items 2–5). The unconditional determinism claim does not hold (1 and 7), and the release-grant tick has bounded work per pass but no finite lifetime (6). The standing prior-art/pitfall-section requirement is also open. No existing scenario assertion was relaxed (8).

## Scope and verification

Fetched origin and read the standing dispatch and relay 811 on `origin/main`. Reviewed precisely:

- `2b80e8af4..d93a44bb12ad258b76d0e5d0741e8ff8b70347ac`, branch `claude/lend-hold-bounded`.
- `d93a44bb1..ca49495de49556cd456d3196591877e8e64f5ab4`, branch `claude/lend-owed-tail`.

Both fetched branch tips matched the named commits. RETURN branch starts at fetched `origin/main`, `9922ba1a685b1e36ed9b2c2cbc7dfddd1c50fad4`. All source line references below are at **ca49495de**, unless explicitly labeled d93a44bb1. Unchanged kernel files were checked against that tree as well.

Ran `cargo test -p atrium-logic-tests` against a detached ca49495de worktree, using a separate target directory: **191 passed, 0 failed**, including all seven `lend_kats::given_up` tests and the existing lend/decision tests. Ran `git diff --check 2b80e8af4 ca49495de`: passed. Did not run a kernel/userland image build, QEMU, the login scenario, a negative-control image, or a close gate; `qemu-system-x86_64` is not installed. Boot outcomes below are source-derived interleavings, not claimed executions or borrowed seat results.

Semantic search: `http://127.0.0.1:8404/health` refused the connection; used direct reads.

## 1. FAIL — hold is route-sensitive, but still fails open on time; the described latch gap is repaired

At d93a44bb1, `userland/neo-arthur/src/showcase_surface.rs:1329` checks the route, but `:1337`–`:1340` also exits the hold at its deadline. The cap is set to 4 s by `userland/neo-arthur/src/desktop_actions.rs:292`. At ca49495de the corresponding predicate is `showcase_surface.rs:1354`. `tools/xtask/src/login_scenarios.rs:342` removes PAUSE and sends Super+L on the armed marker. That reduces latency; it does not establish an ordering guarantee.

**Concrete counterexample:** Arthur logs armed while routed. The host script is delayed for 4.2 guest seconds; WM and Arthur continue running. At 4 s Arthur's timer expires with the route unchanged. He receives O, sends R, receives G and the cap, and sends A before the 5 s lend bound. Super+L arrives afterward. The expected status 31 / refused-lend sequence (`login_scenarios.rs:344`, `:1877`–`:1880`) is absent; the cap can already have been used. A longer Arthur scheduling delay can instead let the WM give up before he receives O. Commit 2 prevents that receive from hanging, but produces 36 rather than this leg's required 31. A timeout should fail the probe explicitly, rather than advance its successful protocol leg.

The seat's **specific** race is real: the kernel can take Arthur's route before the WM has consumed SAK_LOCK. Pre-fix, Arthur can observe route loss, send R, and reach `may_grant` while WM LOCKED is still false. The added `desktop_session.rs:7382` calls `lock::guard_input` before `permission::may_grant`. `lock.rs:338`–`:348` takes the latch; `desktop_session.rs:10470`–`:10477` publishes the lock request; `lock.rs:355`–`:360` locks and revokes; `permission.rs:239` rejects the lend; `atrium_lend.rs:195`–`:202` sends N. This closes the route-loss-before-R interleaving. No new held-lock order or recursive session access appears: guard_input reaches no scene and no ArthurOwed lock. As with any sampled decision, a key arriving after the latch sample is a later event; this is not an atomic kernel lock/grant transaction.

## 2. PASS — every receive in a valid permission exchange has its answer or an owed continuation

Arthur's blocking receives and the WM's corresponding obligations:

| Arthur receive at `userland/neo-arthur/src/showcase_surface.rs` | Normal answer | If the WM gives up |
|---|---|---|
| `:1315`, permission reply (also probe `:1445`) | Original reply | `desktop_session.rs:3483`–`:3484` saves the original reply, or status 36 when it would have lent. Status 36 returns at Arthur `:1318`; no path/lend follows. |
| `:1324`, picked path | Picked path | `desktop_session.rs:3486`–`:3490` owes Abandon; X is recognized at Arthur `:1330`. |
| `:1369`, offer | O | TimedOut(Offer) → Abandon, `atrium_lend.rs:122`; X ends Arthur's lend at `:1374`. |
| `:1387`, decision, following Arthur's R send `:1381` | G or N | TimedOut(Ready) → TakeReady, which takes exactly R then owes/sends X (`atrium_lend.rs:123`, `:152`–`:155`). A decision not sent before timeout directly owes X (`:125`). Arthur accepts X at `showcase_surface.rs:1395`. |
| `:1398`, grant receive after G | Cap | Failed grant after G → ReleaseGrant (`atrium_lend.rs:127`–`:128`); retry fails the parked receive with EPIPE; Arthur returns given-up at `showcase_surface.rs:1401`. |
| `:1558`, subsequent permission-done reply | Ordinary reply | Uses the existing owed-reply mechanism, `desktop_session.rs:2013`–`:2034`, `:2084`–`:2103`. No extra lend receive follows a successful A send. |

A timed-out A is a **send** Arthur is blocked making (`showcase_surface.rs:1404`), not another Arthur receive: TakeAck retries that exact receive until A lands (`atrium_lend.rs:130`, `:161`–`:164`). Only then can Arthur act and issue permission-done; a revoked cap will fail its operation.

`desktop_session.rs:3507`–`:3508` revokes/records before installing the obligation. `arthur_reply::flush` drives the tail every pass (`:2085`); `:3037`–`:3042` gates ordinary requests on `!owed()`, and `:2040`–`:2044` includes reply, Abandon, TakeReady and TakeAck. ReleaseGrant is deliberately special: it permits observing the next message, which proves the grant receive is past; `:3044` then clears it via `:1923`–`:1929`. The park is bounded to a retry tick at `:3120`–`:3123`. I found no unanswered receive for the valid, sequential Arthur implementation while this session loop continues to run. Channel failure/wrong control is a protocol failure, not a successful exchange owed further normal replies.

## 3. PASS — position separates old control bytes from new requests

`atrium_lend.rs:152` takes R only in TakeReady, then transitions to Abandon; it never looks for A there. `:161` takes A only in TakeAck. `desktop_session.rs:1949`–`:1961` checks both full message length and expected byte; there is no general drain loop or sequence-number heuristic.

For a valid peer, new request Q cannot overtake R: Arthur blocks sending R until taken, then blocks receiving X before returning to the request loop. Nor can Q overtake A: A's send must complete before `permission` returns (`showcase_surface.rs:1404`–`:1407`). Ordinary request reads remain gated until those tails clear. After a failed grant Arthur sends no A (`:1401` returns); Q is the evidence used by moved_on, and release_grant cannot consume Q (kernel `ipc/mod.rs:654`–`:658` restores every state except RecvGrantBlocked). Back-to-back requests therefore have no valid late-byte/wrong-step interleaving. An arbitrary wrong message is consumed as a protocol error and ends that tail; this is not a claim of recovery for a peer that violates its send/receive order.

## 4. PASS — grant release cannot confer authority or reuse the revoked index

`desktop_session.rs:1968` calls try-grant with **Handle(u32::MAX)** and rights `(0, 0)`, not with the old cap's numeric index. `kernel/src/arch/x86_64/syscall.rs:7003`–`:7010` looks up that source and, on EBADF, calls fail_recv_grant and returns before constructing a grant payload. `kernel/src/ipc/mod.rs:651`–`:665` extracts only a parked grant receive, drops the channel lock, then wakes it with EPIPE; no cap install occurs.

The current HandleTable uses actual vector indices (`kernel/src/sched/process.rs:2292`–`:2308`, `:2378`). There is no sparse install at u32::MAX. The fixed kernel heap is at most 2816 MiB (`kernel/src/mm/heap.rs:39`–`:68`, `heap_policy.rs:59`–`:80`), too small even for 2^32 one-byte entries; real handle entries are larger. Thus that index cannot exist in these builds. Zero offered rights additionally forbid any successful grant even if this memory invariant changed: `process.rs:4252`–`:4254` rejects an empty meta intersection. Reusing the revoked cap's low index cannot affect this call.

## 5. PASS — given-up lends are revoked and refused before their tail is driven

Every delivery failure returning an obligation reaches `desktop_session.rs:3506`–`:3508`. `permission::undelivered` at `permission.rs:815`–`:825` clones the action's identity, revokes the lend, then appends Refused/Undelivered through the existing audit path. `revoke_lent` at `:155`–`:163` clears lent_now, takes the retained cap and revokes its descendants, and records Done/Unreported. If the lock already revoked it, `:142`–`:149` settles Done/Locked instead. The original grant child therefore cannot survive an Ack timeout either. ReleaseGrant subsequently references only the impossible index, so cannot revive anything. Already-refused/undo answers have their existing record (`:816`–`:819`); no fictitious second lend is introduced. These are the normal audit-store guarantees, not a claim that writes can succeed despite storage failure.

## 6. FAIL for a finite lifetime bound; PASS for bounded per-pass work and no new service starvation

There is **no timeout or completion acknowledgement** for ReleaseGrant. `atrium_lend.rs:157`–`:159` returns ReleaseGrant unconditionally; `desktop_session.rs:1923` clears it only after a subsequent Arthur message. `retrying` at `:1935` remains true, forcing the 10 ms tick (`:1779`, `:3120`).

**Concrete sequence:** G lands; Arthur is descheduled before entering recv_grant; the WM's 5 s grant bound expires and it revokes the cap and owes ReleaseGrant. Arthur later enters recv_grant, is released with EPIPE, displays the given-up response, and waits for user input. The user sends no more input. Arthur sends no next request, so the WM continues scheduling this retry every 10 ms for the rest of the live session. Arthur need not be malicious or dead. No elapsed-time bound is present.

The cost **per pass** is bounded: one invalid-source try-grant, no retry loop in drive, and the existing park. This does not withhold input/lock service: the normal pointer/lock/busy work still runs (`desktop_session.rs:2975`–`:2980`, `:3052`–`:3059`), and ordinary Arthur requests remain eligible. Other-client builds retain their existing containment path (`:4729`–`:4741`). Thus this is an unbounded periodic-wakeup/power gap, not evidence of service starvation. If the intended acceptance is only bounded per-pass cost, this subitem is satisfied; do not describe its duration as bounded.

## 7. FAIL as an unconditional sequence-only regression claim; pure tests PASS

`atrium_lend::{Tail, tail, drive}` (`atrium_lend.rs:103`, `:120`, `:146`) implements ADR-060's table (`docs/ADR-060-ot18-arthur-grant-store-e1.md:197`–`:204`). All seven added tests (`tools/atrium-logic-tests/src/lend_kats.rs:399`–`:493`) ran green: literal X=0x58; error-to-tail mapping; delayed park; late R then X; wrong control; grant release; late A. Reply/path adapter behavior is checked by source review, not those pure tests. The actual grant adapter reports timeout-after-G as Failed(Grant), covered by the mapping test.

The new offer/ready legs are **normally** sequenced correctly: the script's g follows the WM's owe marker (`login_scenarios.rs:353`–`:359`), and Arthur holds before O or R (`showcase_surface.rs:1359`, `:1377`). Required status 36, successful next lend/done, audit entries and tail completion were added (`login_scenarios.rs:1885`–`:1901`, `:2092`–`:2098`, `:2254`). Without the owed-tail implementation they cannot produce those sequences and Arthur can block on O or R. However, hold_for_key still advances after 60 s without a key (`showcase_surface.rs:1463`–`:1468`); it does not fail the premise explicitly.

The changed **stallreply remains timer-driven**, not sequenced on WM give-up: `desktop_actions.rs:309` passes 12 s and `showcase_surface.rs:1437`–`:1440` releases on elapsed time. It then receives once, with no marker/key handshake. The script only checks the resulting status later (`login_scenarios.rs:2244`–`:2251`).

**Concrete failing interleaving:** the WM has tried the reply with EAGAIN before its 5 s deadline and enters between; it is descheduled until after Arthur's 12 s hold ends and Arthur parks for the reply. The WM resumes and tries sending **before checking time** (`desktop_session.rs:7351`–`:7355`); it successfully sends the original granted reply. The probe reports 30, not required 36, despite commit 2. It also fails to take the subsequent path/lend on that unexpected success. Analogously, pausing the WM before it starts its send deadline lets the probe's timer expire first. Therefore this leg cannot claim to force give-up by sequence. Make timeout/key-hold premise failures explicit, and release the reply-stall probe from an observed give-up event rather than a fixed delay.

Note: the extra assertion requiring two `done after=abandon` lines (`login_scenarios.rs:2260`–`:2261`) also assumes the R and X completion happens on different passes. The pure driver explicitly permits consuming R and sending X in one drive call (`atrium_lend.rs:153`, KAT `lend_kats.rs:458`–`:462`), which would log `done after=take-ready` at `desktop_session.rs:1983`. The kernel normally defers preemption after taking R (`kernel/src/ipc/mod.rs:880`–`:886`, scheduler defer credit), so this is an over-specific completion assertion worth removing; I did not execute a kernel schedule that falsifies it.

## 8. PASS — existing checks were not weakened

Reviewed both full diffs, including every change to login_scenarios and the existing KATs. No existing expected serial event, audit-chain verification, status-31 refusal, revocation check or scenario timeout was deleted/relaxed; new audit entries extend the expected chain. The done-stall checks still require lock and prompt before status=0 (`login_scenarios.rs:1904`–`:1908`, `:2233`–`:2237`). The script's 1 s PAUSE was removed from holdready to reduce delay; Arthur's hold safety cap changed 3.5→4 s, with the reason stated in commit 1. Neither changes the required denial or raises the WM's 5 s bound. stallreply now actually receives and requires 36, strengthening its previous log-only completion. Timing flaws in 1/7 are not an assertion relaxation.

## Standing prior-art item: FAIL — change-specific pitfall consultation is absent

This change modifies lock/atomic and rendezvous ordering, so the dispatch's standing item 4 and `CLAUDE.md:1030`–`:1034`, `:1124`–`:1131` require the applicable CP classes, introduce/guard/N-A disposition and discriminators. Neither reviewed commit carries such a section; the only new design section is ADR-060 `:191`–`:208`, a protocol table. Public GitHub pull listings for both branch heads returned no PR, so there was no PR-body section to inspect. The older permission survey (`docs/THINK-2026-10-30-l1.3-arthur-actions-prompt.md:111`–`:124`) has licenses and dates but does not address this cancellation/ordering change and cannot substitute for its CP consultation. This is a missing review artifact, not a runtime interleaving failure.

Relevant classes checked in this review: CP-57 (rendezvous send deadlock, bank `:2869`), CP-58 (tick rescuer versus real wake, `:2887`), CP-61 (numeric-index reuse, bank summary `:107`), CP-87 (revoke/install ordering, `:133`), CP-97 (kernel route versus userspace lock, `:143`). The source conclusions are in items 1–6 above. No external code is introduced by these commits; I did not re-verify unrelated historical license/freshness claims in the older survey.

Cleanup: removed the relay-only `.relay811-review` detached worktree, pruned worktrees, and ran `cargo clean --target-dir /home/logans/workers/janus/.relay811-target` in the worker folder; no build output was created outside the worker folder, and no pre-existing work was removed.

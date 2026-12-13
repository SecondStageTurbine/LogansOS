<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 839 — K2 r3 narrow re-read — Chad

**Verdict: all four checklist items CLOSED at design level.** Relay 814's two
item-7 proof gaps are closed; its earlier closures remain closed. These are
requirements for an unbuilt design, not executed K2 proof results.

Reviewed exactly `b270c406710853c45ce225cd0539e5cbbab7f2c0` (r3), also the fetched
`origin/backup/k2-cap-exit-tie-think` tip, end-to-end, with the r3 diff
`69c8e707d..b270c4067`. Read the standing dispatch, relay 839's queue line and
`Plans/RETURN-2026-12-07-k2-think-reread-chad.md`. The RETURN branch starts at
`origin/main`, `68c710013`; only this RETURN changes.

Below, `THINK:n` abbreviates
`docs/THINK-2026-12-07-k2-cap-exit-tie.md:n` at r3. Baseline source citations
refer to `158d2e3a6`, the design's explicit source baseline (THINK:31).

## 1. Gap 7a — identity — CLOSED

Sections 7.2 and 7.3 now require the same production selector, explicitly named
`ties_for(registry, target: &Weak<Process>)`, for kernel and host model
(THINK:328-336). E10i constructs distinct, unscheduled allocations Pa and Pb
with equal PIDs, retains Da's tie to Pa while selecting for Pb, then selects for
Pa (THINK:375). Its first oracle is no selection, Da live, registry 1 and no
firing; its second is Da fired once, registry 0 and fired +1.

A PID-keyed mutation necessarily selects Da at Pb's teardown, immediately
violating the first oracle. Correct allocation identity selects nothing for Pb
and Da for Pa. This fixes the old false-positive sequence: the old entry is
still present when the wrong allocation is examined. The host case demands the
same ordering and registry assertions through that shared selector, rather
than testing a separate identity predicate. The retained stale-Weak case still
covers allocation retention.

E10 is explicitly only cleanup/PID-reuse coverage (THINK:374); the incorrect
spawn-fires/double-fire mutation claim is removed (THINK:387-388). Section 8's
CP-12 row now cites E10i and the same-PID host case (THINK:412). The identity
discriminator is sufficient as a design obligation; implementation must route
the actual teardown selection through the specified helper.

## 2. Gap 7b — tensor witnesses — CLOSED

Section 7.3 explicitly supplies a tied tensor T, B's GRANT-less child, no
handles outside T's lineage, and the requirement that the revoke sink contain
the object's last handle (THINK:378). Each subleg requires B's child gone,
object freed, release count +1 via op 5 (THINK:355), and no held-graph witness.
The coverage is explicit:

| Path | Fixture and enforcing reference | Under-lock sink mutation |
|---|---|---|
| Target natural reap | Et1, THINK:378, :391; section 4.1 | Tensor release during reap's graph section trips the witness. |
| Target kill | Et2, THINK:378, :391; section 4.1 | Tensor release during kill's graph section trips the witness. |
| Tied close | Et3, THINK:378, :391; section 4.2 | Tensor release during close's graph section trips the witness. |
| Holder death | Et4, THINK:378, :391-392; section 4.2 | M's death revokes B's tensor child; releasing its sink under the guard trips the witness. |
| Immediate ESRCH | Et5, THINK:378, :392; section 4.2 | Tensor release in the immediate-revoke graph section trips the witness. |

Thus moving only one path's sink inside its guard fails that path's named leg,
even if all other paths remain correct. This does not require winning a tensor
migration race: baseline `kernel/src/sched/process.rs:2178` checks
`!cap_graph_held_here()` on every tensor release under neo-test, before the
arena release. `Detached::drop` invokes that release (:2041, :2066). A leaked
sink instead fails the explicit freed/count check (THINK:394). The fixture's
no-external-handle requirement prevents unrelated ownership from masking the
free oracle. These are fixture constraints to enforce when built.

Section 8's CP-92 row now names Et1-Et5 (THINK:420), consistent with the bank's
CP-92 last-handle/free plus held-lock-witness discipline
(`docs/concurrency-pitfalls.md:4209`). CP-111 and the explicit socket fixture
E12s remain present (THINK:379, :393, :422). The required pitfall consultation
remains adequate for this narrow change.

## 3. Three wording corrections — CLOSED

- **Allocator, section 3:** THINK:111-114 now permits spinning behind another
  CPU's leaf heap critical section while denying parking/lock cycles. Fatal
  exhaustion remains openly accepted. This removes the old claim that it
  cannot wait on another CPU; it adds no bounded-latency guarantee.
- **RST, section 5:** THINK:275-278 requires the reset queued after data by
  waitability and expressly makes peer receipt eventual. The K1 dependency
  and narrower K2 handle guarantee remain explicit.
- **Host proof, section 7.2:** THINK:310-312 states that host tests prove the
  functions, while scenario legs and call-site review establish integration.
  It expressly admits a caller could ignore a correct helper result.

## 4. Relay 814's closures — CLOSED / retained

Compared the whole r3 note and the bounded diff against the previous RETURN.
No protocol or traversal change reopens these items:

- **814 item 1, sections 3 and 4:** persistent lock payload and accepted fatal
  allocation failure remain (THINK:87-121). Every caller owns its sink before
  its guard, including close and immediate ESRCH (THINK:202-213). Remote
  removals never pass through peer-close (THINK:215-223). Explicit sink
  consumption after unlock and before natural/forced wait completion remains
  required (THINK:225-230); declaration order alone is not the wait barrier.
- **814 item 5, sections 2 and 4.2:** one fixed-point closure over live plus
  taken edges runs before re-parenting (THINK:151-188). For R -> D -> X in M
  and Y -> X in live B, seed D reaches X through M's taken map and then Y
  through B's map, including when M is unregistered. Every revoked registry
  id, including nested ties, is removed before retirement (THINK:183-188).
  Grant/derive still produce untied children (THINK:65-67); untied Q4 remains.
- **814 item 6, section 5:** the installed-handle/parent-install guarantee
  remains distinct from operation-local clones (THINK:238-254). E11 still
  allows the admitted receive to complete and requires the next lookup to
  fail; E12/E12s retain delayed-install refusal and installed-socket removal
  with the K1 dependency (THINK:259-278, :376-379).
- **814 retained item 2, sections 2-4 and 7.3:** graph serialization, ending
  targets, immediate revoke and full registry removal remain required
  (THINK:70-73, :169-195). E9a/E9b retain both serialized orders and their
  differing registration/firing oracles (THINK:372-373). The prior obligation
  to Acquire-read/recheck ending state and validate the source in the same
  graph acquisition as registration is not relaxed by r3.
- **814 retained item 3, section 3:** retained Weak allocation identity and
  `Weak::ptr_eq`, without upgrade or expired dereference, remain
  (THINK:102-104). E10i now tests that already-closed design argument.
- **814 retained item 4, section 6:** derive, broker with channels only,
  target spawn, tie, then grant remains the launch order. ESRCH grants
  nothing; death after tie makes the locked source re-read fail
  (THINK:282-294). E5a/E5b retain stale-source and parked-grant coverage
  (THINK:365-366).
- **814 item 7's closed portions, sections 7-8:** the other E-leg mutation
  oracles, untied compatibility guard E8, separate off-control survival
  expectations, and host graph/registry assertions remain
  (THINK:307-327, :360-400). The off control still lists its own executable
  subset; the added identity/tensor proof obligations concern the on build.
  The pitfall table retains the previously accepted lock order, work bound,
  waiter, kill-completion, taken-edge, process-pinning and object-drop classes
  (THINK:407-422). Only the identity/tensor discriminator references change.

## Evidence and limits

Ran fetch/show, exact-commit and diff reads, prior-RETURN comparison, baseline
Detached/tensor-witness and relevant pitfall-bank reads, and Git diff/status
checks. Semantic-search health refused connection; used direct reads as the
dispatch permits. Checked the identity mutation and five sink mutations by
tracing the specified sequences and baseline witness, not by executing tests.

No build, host Rust tests, QEMU, K2 scenario/control, close gate or disk reclaim
was run. No runtime result is claimed or attributed to this review. Existing
unrelated untracked content was left untouched.

Cleanup: removed nothing; created no throwaway checkout/worktree or build output, and performed no build requiring cargo clean.

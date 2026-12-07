<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 820 — lend owed tail re-check — Janus

**Verdict: changes requested.** Relay-811 items 1 and 7 are closed, and the missing pitfall consultation is supplied in the two fix commit messages. Item 6 now has a finite WM retry lifetime, but expiry can strand Arthur in a grant receive forever. Items 3–5 and 8 stand; item 2's original all-receives liveness pass needs the expiry exception below.

## Scope and verification

Fetched origin, read the standing dispatch and relay 820 queue line, and reviewed the exact named ranges:

- `claude/lend-hold-bounded`: `3bf0da297..e3c40dcb6`.
- `claude/lend-owed-tail`: `e3c40dcb6..05d7be5be`.

Fetched branch tips matched those named commits. RETURN branch `codex/lend-owed-tail-recheck-janus` starts at `origin/main`, `4c1de0a81e44e8c215c1c7df4ed10adee4fe3135`, and changes only this file.

Ran both requested identity checks:

```text
git range-diff d93a44bb1^..d93a44bb1 3bf0da297..080c8059c
1: d93a44bb1 = 1: 080c8059c

git range-diff ca49495de^..ca49495de e3c40dcb6..84dbc1029
1: ca49495de = 1: 84dbc1029
```

Thus both rebased original patches match what relay 811 read. Read the incremental fixes `080c8059c..e3c40dcb6` and `84dbc1029..05d7be5be`, including their commit messages, and the affected protocol, scenario and kernel paths. `git diff --check` passed for both full named ranges. No build, host tests, QEMU, login scenario, negative-control image or close gate was run in this narrow source re-check; relay 811's prior host-test results are not new executions here. Negative-control conclusions below are source-derived.

Semantic search health check refused the connection; used direct file reads.

Line references below are at **05d7be5be**, except where explicitly labeled **e3c40dcb6**. Commit-message pitfall sections are identified by their commit SHA because they have no source-file line numbers.

## Item 1 — CLOSED

The 4 s cap remains explicit at `userland/neo-arthur/src/desktop_actions.rs:294`. At **e3c40dcb6**, `userland/neo-arthur/src/showcase_surface.rs:1329` distinguishes initial route ownership, `:1338` waits for route loss subject to the cap, and `:1344` logs `DESKTOP arthur lend delay capped` if the route is still Arthur's after the wait. `tools/xtask/src/login_scenarios.rs:2223` explicitly rejects both capped and unrouted markers. The combined tree retains both exclusions at `login_scenarios.rs:2301`.

Rechecked the former counterexample: delay the host's Super+L past 4 s while Arthur keeps his route. Arthur may continue the probe, but he now emits the capped marker and the scenario fails; it cannot silently count that fallback as a pass. Starting unrouted emits the other rejected marker. The lock-latch repair remains at `userland/neo-init/src/desktop_session.rs:7400` before `permission::may_grant`, so the previously reviewed route-loss/latch gap remains closed. This is a named failure for a missed timing premise, not a guarantee that arbitrary scheduling meets the deadline.

## Item 7 — CLOSED

`stallreply` no longer supplies a 12 s duration (`userland/neo-arthur/src/desktop_actions.rs:310`). Arthur calls `hold_for_key` before `recv_reply` (`showcase_surface.rs:1441`, `:1445`). The script waits for the undelivered refusal, types the unlock password, then waits for `LOCK unlocked` before typing `g` (`tools/xtask/src/login_scenarios.rs:489`, `:492`). It waits for the stalled reply's completion before issuing the next command (`:497`). The give-up marker and status 36 remain required in order at `:2250`.

`hold_for_key` returns on a polled key (`showcase_surface.rs:1467`); exhausting 60 s logs `late hold capped` at `:1472`. The scenario rejects that marker in boot 2 at `login_scenarios.rs:2260` and boot 1 at `:2304`. A timer fallback therefore cannot pass either late-lend leg or the reply-stall leg.

The tail assertion's narrowing is honest: `userland/libneo/src/atrium_lend.rs:152` can consume R and recursively deliver X in one drive call. The completion is then logged under the incoming tail, `take-ready`, rather than `abandon` (`userland/neo-init/src/desktop_session.rs:1999`). The KAT at `tools/atrium-logic-tests/src/lend_kats.rs:449` explicitly allows this. Requiring two `given up done after=` lines (`login_scenarios.rs:2266`) permits either legitimate scheduling outcome. The surrounding checks still require each owe marker, late R, status 36, a subsequent successful lend and revocation (`:1891`), so generic completion lines do not replace the substantive protocol checks.

Without commit 2's owed-tail implementation, the scenario still fails: commit 1 has neither the owe markers that release the late-offer/late-ready keys nor the X/status-36 continuation. The script stalls waiting for `given up owes=abandon` (`:354`); independently, releasing a stalled reply after give-up cannot yield its required owed status 36. This is a source negative control, not an executed boot result.

## Item 6 — OPEN for Arthur liveness; CLOSED for finite WM retry lifetime

`TAIL_SINCE` is set when the obligation is installed (`userland/neo-init/src/desktop_session.rs:1920`). ReleaseGrant ends on the next Arthur request (`:1933`, called at `:3063`) or on the first drive pass at/after 30 s (`:1987`). Expiry clears the tail, logs `PERMISSION given up expired after=release-grant`, and returns before attempting a release. `retrying()` at `:1945` then no longer demands the 10 ms deadline (`:3139`) on this tail's behalf. This bounds retry duration subject to the WM getting another pass; it does not stop unrelated WM work or timers. ADR-060's table at `docs/ADR-060-ot18-arthur-grant-store-e1.md:203` accurately describes the new stop-and-log policy.

**Concrete remaining interleaving:** G lands; Arthur is descheduled before `sys_recv_grant` (`userland/neo-arthur/src/showcase_surface.rs:1405`). The WM's 5 s grant bound expires (`desktop_session.rs:7410`), it revokes/refuses and owes ReleaseGrant (`:3525`). Every invalid-source release while Arthur is not parked is a no-op: `kernel/src/ipc/mod.rs:654` restores any state other than RecvGrantBlocked. At 30 s after owing, the WM clears the tail. Arthur resumes afterward and enters recv_grant. The channel is still open; no grant or persistent cancellation was left behind. `kernel/src/ipc/mod.rs:607` parks him in RecvGrantBlocked. No remaining tail releases that receive, and Arthur cannot send the next request while blocked. He can wait forever even though the WM continues serving input.

There is a tighter boundary variant: Arthur parks after the last pre-expiry release attempt but before the expiry pass. That pass clears the tail without one final release, leaving an already parked receive behind. A final attempt alone would still not cure the later-entry variant.

If EPIPE already reached Arthur before expiry, he instead returns given-up (`showcase_surface.rs:1408`) and can be healthy, waiting for user input with no next request; expiry is harmless in that case. Thus the new comment at `desktop_session.rs:1854` is too strong: a tail still owed does not prove Arthur has never reached his receive or is hung. The expiry branch neither distinguishes these states nor closes/contains the stalled session. A durable cancellation or session termination that also releases a later receive is needed to retain the no-permanent-wait guarantee. The ADR's timing description matches implementation, but its session-continues explanation at `:206` cannot guarantee that outcome after expiry.

## Pitfall consultation — CLOSED as an artifact; expiry caveat remains item 6

Both fix commit messages now name the relevant classes and give inspectable discriminators. Checked their descriptions against `docs/concurrency-pitfalls.md:103`, `:104`, `:107`, `:133`, and `:143`:

- **e3c40dcb6:** CP-97 is guarded by the latch-before-decision path (`desktop_session.rs:7400`), with holdready exercising the route-loss seam; the message candidly says its unguarded control passed once, so this is source evidence, not a falsified boot control. CP-58 is discriminated by the cap marker and its scenario rejection (item 1). CP-57 is N/A for this patch: the new logging/assertions introduce no parking WM send.
- **05d7be5be:** CP-57 is guarded by try operations (`desktop_session.rs:1952`, `:1961`, `:1978`), with stallreply requiring lock service while reply delivery is owed. CP-58 distinguishes the protocol's deliberate retry mechanism from a hidden successful timeout fallback: cap markers fail, tails must finish, and ReleaseGrant expiry is explicitly logged. Its finite bound applies to ReleaseGrant, not every other tail. CP-61's mutable-index hazard is excluded by `Handle(u32::MAX)` instead of the revoked reusable slot (`:1978`; source lookup/failure at `kernel/src/arch/x86_64/syscall.rs:7003`). CP-87 is N/A to a new revoke/install race: `undelivered` precedes owing (`desktop_session.rs:3526`), and release uses an invalid source, installing nothing.

These are appropriate classes with source or scenario discriminators. The new expiry's liveness failure is not made safe by the consultation; it remains open above.

## Items 2–5 and 8 — retained passes, with the item 2 qualification

- **2 — OPEN only for the new expiry case in item 6.** The original step-to-continuation mapping still passes (`userland/libneo/src/atrium_lend.rs:120`; reply/path adapters at `desktop_session.rs:3502`; Arthur's X/EPIPE readers at `showcase_surface.rs:1330`, `:1402`, `:1408`). Before expiry these retain relay 811's valid-peer walk. Its unconditional all-receives liveness conclusion no longer stands after ReleaseGrant is discarded. The concrete counterexample and enforcing lines are item 6.
- **3 — CLOSED/pass stands.** Expected controls remain positional and length-checked (`desktop_session.rs:1959`); TakeReady consumes only R, TakeAck only A (`userland/libneo/src/atrium_lend.rs:152`, `:161`). New requests are gated on owed work (`desktop_session.rs:3056`), except the intentional next-message completion for ReleaseGrant. No new drain or request/control confusion was introduced.
- **4 — CLOSED/pass stands.** Release still uses the impossible source index and zero rights (`desktop_session.rs:1978`). EBADF triggers fail_recv_grant before payload creation (`kernel/src/arch/x86_64/syscall.rs:7003`), and that helper only wakes a parked receive with EPIPE (`kernel/src/ipc/mod.rs:651`). Expiry introduces no authority and cannot resurrect the revoked cap.
- **5 — CLOSED/pass stands.** Refusal/revocation still precede owing (`desktop_session.rs:3526`); `userland/neo-init/src/desktop_session/permission.rs:815` revokes through `revoke_lent` (`:155`) and records Refused/Undelivered. No change bypasses the existing lock-settlement/audit path.
- **8 — CLOSED/pass stands.** Incremental diffs preserve prior status-31, audit-chain, revoke and lock/prompt expectations. The only assertion narrowing is the legitimate final-step-name correction explained in item 7; exact status 36 and recovery expectations remain (`login_scenarios.rs:1891`, `:2250`), as do the boot-chain check (`:2293`) and the done-stall lock/prompt/status sequence (`:2239`). New cap exclusions strengthen the test.

Cleanup: created no throwaway checkout, worktree or build output; nothing required removal.

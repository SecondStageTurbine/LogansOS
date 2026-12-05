<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-133: Arthur can't hold off the lock in image A

**The problem.** In image A (no client table), the WM still waits on Arthur at five points after login has started
(Chad's round 5 security read, `Plans/RETURN-2026-12-05-pr138-round5-security-chad.md` §2). An Arthur that stops
answering at any of them parks the WM, so Super+L and the idle lock don't engage. All five are on `main`; none came
from #138. This is a pre-ship blocker.

**The goal.** At every point where the WM waits on Arthur in image A:
- the wait serves the lock (`lock::service`) and the pointer between tries;
- the wait has a bound;
- at the bound, Arthur is ended and the WM goes back to Home.

The lock always engages, and a stuck Arthur costs at most the bound.

The client table (`atrium-apps`) already does this for its own clients, and it contains a failure of Arthur's
before his session serves (PR #15 re-check item 3). This change brings image A to the same shape, using the same
code where it can.

## 1. Contain an Arthur failure in image A first

Today, without `atrium-apps`, a failure of Arthur's ends the WM's session (`arthur_session` returns its code). The
change makes it his failure alone:
- The block that ends him (close his session, kill, bounded reap, release his handles; `desktop_session.rs`,
  `arthur_session`) runs in image A too.
- `arthur_failed_starting(code)` is shared. A failure before his session serves goes back to Home and logs
  `DESKTOP arthur failed code=<n>`. The WM keeps running.
- A fault once his session serves (today `return code` without `atrium-apps`) also ends him and goes back to Home.
  There are no other clients to keep serving.
- `apps::reap_bounded` moves to the root, so both builds use it.

This step comes first because every later step turns a stall into a failure of Arthur's, and the WM must survive
that failure.

## 2. One served link for every wait on Arthur

`Link` gains a lock-serving variant, `Link::Served { deadline }` (built where `login` and `desktop-pointer` are on).
Its `retry` runs the same tries as `Bounded`, and between tries it runs:
- `lock::service(scene)`;
- the pointer tick.

This is what `poll_control` does today, plus the bound. `poll_control` becomes a call on this link.

The five points, each moved onto it:

| # | Point (Chad §2) | Today | After | Bound | Failure code |
|---|---|---|---|---|---|
| 1 | Handshake: surface, buffer, focus (`connect`, `Link::Blocking`) | blocking send/recv/grant | `Link::Served` | `HANDSHAKE_NS` (2 s, as the client table) | 7-13, 16-20 (existing) |
| 1b | `G` and `M` (`M` follows the model load) | `G` blocking; `M` lock-serving, no bound | both served | `G`: `HANDSHAKE_NS`; `M`: a model-load bound (below) | 21 |
| 2 | Handoff: `K`, the intent, `D` | blocking | served | `DISCARD_NS` (1 s) | 23, 31, 35 |
| 3 | Mailbox grant (`resize::mint`, `grant_over`) | blocking | `link.grant_over` | `DISCARD_NS` | new code, counted as Arthur's |
| 4 | Home's `send_intent` / resume `D` | blocking in image A | served (the `atrium-apps` branch, with the lock served too) | `DISCARD_NS` | 33, 36 |
| 5 | `sys_wait` on Arthur's exit | no bound | `reap_bounded`, lock served while polling | `EXIT_NS` (1 s), then kill | none: he is killed, the session ends normally |

**The model-load bound.** Between `G` and `M`, Arthur loads his vocabulary and model, which takes real time on slow
machines (the Zenbook ask-freeze). Its bound is generous, for example 120 s, and the lock is served throughout, so a
long bound never holds off the lock. The value goes in a named constant, and the scenario uses a test-only shorter
one.

**Also audited.** Before the PR goes up, I check the DS-1b LaunchCap mint (`launch::mint`, `PROOF_DEADLINE_NS`) and
the Lens: whether either waits on Arthur's channel without serving the lock. If one does, it moves onto the served
link too.

**Single-threaded.** The WM is single-threaded and the change adds no cross-CPU code. The pitfall bank doesn't
apply.

## 3. Stall legs, one per point

The legs use a test-only Arthur probe (`desktop-actions-probe`, extended). Each round, it stalls at one point and
never answers there. The WM's test build launches Arthur once per point, from Home. Each round:
1. Arthur stalls at its point.
2. The scenario presses Super+L. The lock engages and draws within the bound: the `LOCK engaged` line and the
   lock frame appear before Arthur's failure line.
3. At the bound, `DESKTOP arthur failed code=<n>` is logged, with that point's code. Arthur is reaped.
4. The scenario unlocks, and Home is back.
5. The last round launches a healthy Arthur, which answers an intent, to show the session still works after five
   failures.

Point 5 (exit) has its own probe line: Arthur sends his destroy and never exits. The assert is the `killed` line,
then Home.

**How the probe picks its point.** Arthur is spawned fresh each round, so the stall can't be taken from the intent,
which arrives after points 1 to 3. It comes from the spawn instead: the test WM passes the round's stall point
(`spawn_arthur`'s argument, or a probe file the WM writes before the spawn, whichever the spawn path supports).

**The control.** A control feature keeps one point blocking (the handoff's `D`). That leg then fails: the lock line
never appears. The pairing test keeps the control out of image A.

## 4. Kill-switch

The served link and the containment are built only where `login` and `desktop-pointer` are on, which is where there
is a lock to serve. Without them, `Link::Blocking` and the old `return code` stay as they are, bit for bit. Every
existing scenario without `login` is the regression proving that.

## 5. Order of work

1. This plan (draft PR).
2. After #138 lands, rebase onto it, because the code builds on its `arthur_reply` module.
3. Containment (§1), and its leg (point 4, the simplest).
4. The served link, then points 1 to 5, each with its leg.
5. The full tier, then the cross-family security read (Chad on Daybreak Blue, or Dexter).

Seat M's I1b waits on this, and A0b-2 waits behind it.

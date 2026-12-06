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
| 1 | Handshake: surface, buffer, focus, and the first commit (`connect`, `Link::Blocking`) | blocking send/recv/grant | `Link::Served`, the commit's receive and reply too | `ARTHUR_HANDSHAKE_NS` (10 s, the whole handshake) | 5, 7-13, 16-20, 50-52 (existing) |
| 1b | `G` and `M` (`M` follows the model load) | `G` blocking; `M` lock-serving, no bound | both served | `G`: `ARTHUR_HANDSHAKE_NS`; `M`: `bound_ns(size)` (below) | 21 |
| 2 | Handoff: `K`, the intent, `D` | blocking | served | `ARTHUR_STEP_NS` (5 s) | 23, 31, 35 |
| 2b | The LaunchCap grant (`launch::mint`; found by relays 574/575) | blocking | `link.grant_over`; on failure its broker slot and both ends are given back | `ARTHUR_STEP_NS` | 82, now counted as Arthur's |
| 3 | Mailbox grant (`resize::mint`, `grant_over`) | blocking | `link.grant_over`; on failure the LaunchCap, its slot and the buffer handle are given back | `ARTHUR_STEP_NS` | 94, counted as Arthur's |
| 4 | Home's `send_intent` / resume `D` | blocking in image A | served | `ARTHUR_STEP_NS` | 33, 36 |
| 5 | `sys_wait` on Arthur's exit | no bound | polled, the lock served; then killed, and reaped by polling too (a killed process isn't reaped at once); past that grace the WM stops waiting | `ARTHUR_STEP_NS`, then kill, then `ARTHUR_STEP_NS` | 30 when he is killed |

The bounds are longer than the client table's (2 s, 1 s): every one of these waits serves the lock, so the bound only
decides when a hung Arthur is declared dead, and Arthur on a slow machine is slower to answer than a probe app.

**The model-load bound (PM, 2026-12-05).** Between `G` and `M`, Arthur loads his vocabulary and model. The lock is
served throughout, so this bound only decides when a hung Arthur is declared dead. It is generous, and it grows with
the model, because backlog B-12 has Arthur loading larger models on capable machines:

```
bound_ns(size) = FLOOR_NS + ceil(min(size, MODEL_BYTES_MAX) / MiB) * NS_PER_MIB
FLOOR_NS        = 120 s
NS_PER_MIB      = 250 ms        (4 MiB/s)
MODEL_BYTES_MAX = 64 GiB
```

- **The rate** is for the slowest machine we target: the Lenovo 80E3 (AMD A8-6410), reading the model from a USB 2.0
  stick and preparing it on its CPU. 4 MiB/s is an assumed, deliberately low figure, not a measurement. When Seat N's
  measured baseline (OT-128 phase 1) has the Lenovo's load time, `NS_PER_MIB` becomes the measured time per MiB,
  doubled for margin. The KAT changes with it.
- **The size** comes from Arthur's `G`. It grows from `G` to `G` plus the model file's size, a little-endian u64. The
  WM clamps the size to `MODEL_BYTES_MAX`, so a lying or hung Arthur gets a finite bound, about 4.6 hours at most.
  That costs nothing but his own session: the lock and the input are served throughout, and Super+Escape gives the
  keyboard back to Home.
- A bare `G` (an Arthur that couldn't learn his model's size) is bounded as a 4 GiB model (`UNREPORTED_MODEL_BYTES`):
  1 144 s. Giving it only the floor would declare a slow, healthy Arthur dead: today's model needs about 247 s at the
  assumed rate.
- The arithmetic saturates: no size can overflow it.
- The function is a pure `const fn` in a host-testable crate, and the KAT pins it.

| Size (bytes) | MiB (ceil) | `bound_ns` |
|---|---|---|
| 0 | 0 | 120 000 000 000 |
| 1 | 1 | 120 250 000 000 |
| 1 048 576 (1 MiB) | 1 | 120 250 000 000 |
| 1 048 577 | 2 | 120 500 000 000 |
| 531 000 000 (about Qwen2.5-0.5B Q8_0, today's model) | 507 | 246 750 000 000 |
| 4 294 967 296 (4 GiB; also a bare `G`) | 4 096 | 1 144 000 000 000 |
| 68 719 476 736 (64 GiB) | 65 536 | 16 504 000 000 000 |
| `u64::MAX` (clamped to 64 GiB) | 65 536 | 16 504 000 000 000 |

The scenario's legs use a test-only floor (a few seconds) so a stalled-`M` leg doesn't wait two minutes.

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

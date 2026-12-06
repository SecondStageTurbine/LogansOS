<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 573-575: the action-log sequence fix, and OT-133 (Arthur contained in image A), before their PRs open

Seat L's (Claude-authored) work, pushed as branches with no PR. Read with
`git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relays-573-575-actionlog-ot133.md`, then fetch the
branch named in your section. RAG: `http://127.0.0.1:8404/health`; if it's down, note it. Answer pass/fail with
`file:line`, and a concrete input for any fail. Push your RETURN (docs-only: no close-gate run, no disk reclaim).

## Relay 573: the action-log sequence fix (Atlas, GPT-6-Luna, high)

`claude/action-log-seq-exhausted` @ `ce9944550774f95f6b93fe12eeb38e87be782967`, range `208f22d0..ce994455` (two commits:
the verify fix, then the same fix in the writer, `Pending::push_at`). Correction from Seat L: the window manager
doesn't refuse a broken log, it repairs it by appending a CHAIN_BROKEN marker at `head.records`, so the writer had the
same overflow; it now refuses to write at `u64::MAX` and the action is refused as unlogged.
BRANCH: `codex/action-log-seq-atlas`. RETURN: `Plans/RETURN-2026-12-06-action-log-seq-atlas.md`.
The bug (found by #166's property tests): `action_log_core::verify` overflowed its sequence count after a record at
`u64::MAX`, panicking in a dev build and wrapping to 0 otherwise.

1. Every add on the sequence path is checked; a record at `u64::MAX` is refused as broken (`broken_at = Some(u64::MAX)`)
   and the walk stops, in every build profile.
2. The head reported is the last good record's; the writer (`Pending::push_at`) refuses a record at `u64::MAX`, and the
   action is then refused as unlogged (fail closed). The writer and reader agree.
3. The 128-byte reproducer test fails without the fix and passes with it; the `u64::MAX - 1` leg still chains.
4. No other caller of the log's sequence arithmetic has the same overflow.

## Relay 574: OT-133 code review (Jarvis, GPT-6.1-Sol, high)

`claude/ot133-wip` @ `a26a521d`, range `19fe8fc9..a26a521d` (13 commits, 15 files, +1077/-73), mostly
`userland/neo-init/src/desktop_session.rs`. OT-133 (`docs/OPEN-THREADS.md`) is a pre-ship blocker: an Arthur that
stops answering could hold off the screen lock in image A, through five blocking points on his channel (session-start
handshake and others; Chad's relay 514 lists them). The branch contains Arthur's failures (`arthur-contained`), bounds
the model-load wait by the model's size, and serves the handoff, mailbox grant and Home's resume. The THINK is in the
branch's first commits.
BRANCH: `codex/ot133-review-jarvis`. RETURN: `Plans/RETURN-2026-12-06-ot133-review-jarvis.md`.

1. Each of the five blocking points named in relay 514 is now bounded or non-blocking; cite each.
2. The model-load bound grows with the model's reported size, and a bare or absurd size can't make it unbounded (the
   4 GiB rule for a bare G).
3. The window manager can't be left waiting forever on Arthur at any point, including after his process dies or
   stops reading.
4. `login_arthur_contained` has one stall leg per blocking point, and each leg would fail without its fix.
5. The `arthur-contained-control` keeps the handoff's wait blocking, as a control should, and fails the scenario.
6. No test weakened; with `arthur-contained` off, behaviour is unchanged.

## Relay 575: OT-133 lock-screen safety read (Depak, DeepSeek, high)

Same branch and range as 574. BRANCH: `codex/ot133-security-depak`. RETURN:
`Plans/RETURN-2026-12-06-ot133-security-depak.md`.

1. With Arthur hung, crashed or hostile, the screen still locks on time and on demand, and stays locked.
2. Nothing Arthur sends (handshake, G or M replies, mailbox grant, resume) can unlock the screen, skip the lock, or
   hold keyboard focus past a lock.
3. The resume path gives Arthur's surface the keyboard only after the owner has unlocked.
4. A failure in Arthur leaves the session usable without him, and says so on screen.

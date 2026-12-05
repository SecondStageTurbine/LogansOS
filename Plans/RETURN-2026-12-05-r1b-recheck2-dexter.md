<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 556 — audio R1B re-check 2 (Dexter)

**MODEL:** DeepSeek. **EFFORT:** high. **This is the same DeepSeek seat that wrote relay 551's
security read and relay 553's re-check; this is a narrow re-check of its own F5 and N2, not a new
independent review. The PM should still list the relay-551 stand-in for J.c.'s later Muse pass.**

- **Reviewed head:** `84da0ea74db6bcff8103243c9111f4ddf4be64ad` on `claude/ot126-audio-r1b`.
- **Range:** `3bf81d813..84da0ea74` only (one commit, 2 files, +34/−4:
  `kernel/src/drivers/audio/stream.rs` and `kernel/src/test_harness.rs`).
- **Dispatch:** `Plans/DISPATCH-2026-12-05-relays-550-551-audio-r1b.md`; relay 556's scope is the
  `Plans/RELAY-QUEUE.md` line (the dispatch file's own sections end at relay 551). F5 and N2 are the
  two findings from my relay-553 RETURN (`Plans/RETURN-2026-12-05-r1b-recheck-dexter.md` on `main`).
- **RETURN base:** `origin/main` at `9857b82a466cc53c8c750fd6ecf52a4e987d821b` (branch
  `codex/r1b-recheck2-dexter`, created with `git checkout -B codex/r1b-recheck2-dexter origin/main`).
  All implementation line numbers below are the reviewed head's, not this docs branch's.
- **Method:** read the whole one-commit diff, the full `stream.rs` at the head, the
  `audio_revoke_legs` cell and its writer/revoker helpers, the HDA service loop / stall seam / revoke
  tick reads in `hda.rs`, and `revoke_handle` + `release_audio` in `process.rs`. No file on
  `claude/ot126-audio-r1b` was changed.
- **RAG:** `http://127.0.0.1:8404/health` refused (connection refused). Used direct reads; not a
  blocker.
- **No QEMU and no cargo run:** this relay is docs-only per the dispatch. The verdicts are code
  reads. The commit message reports `audio_hda_revoke: 5/5 passes at NEO_SMP=4; stalled residual
  180-190 ms`; I did not independently reproduce that run.
- **Scope:** F5 and N2 only. I did not re-review Chad's relay-552 item 6 or the rest of R1B.
- **Worktree:** `/home/logans/workers/dexter`. The untracked `pr59-review/` directory was already
  present and is untouched.

## Verdict

**Both requested items are CLOSED.** The F5 proof is now structural (the publish marker is inside
the window the kill waits out, and the cell asserts a flag the kill sets only while actually
waiting), and the N2 stalled leg now fails the cell if the stall was not in effect instead of
printing a small residual and passing.

| # | Item | Verdict |
|---|---|---|
| F5 | The two-CPU write/revoke race: `published` before the decrement, `KILL_WAITING` asserted | **CLOSED** |
| N2 | The stalled leg asserts `kill_to_clear > 100 ms` | **CLOSED** |

## F5 — CLOSED: the order marker is inside the window, and the wait is asserted structurally

**The marker moved to the right side of the decrement.** `publish()` now calls `race::published()`
before `self.state.fetch_sub(1, Ordering::AcqRel)`:
`kernel/src/drivers/audio/stream.rs:118-122` (`published()` at `:121`, `fetch_sub` at `:122`).
The old relay-553 failure was that `published()` ran after the decrement, so `kill` could leave its
spin on that same decrement and store `KILL_DONE` before the publisher stored `PUBLISH_DONE`. That
path is gone:

- `kill()` cannot leave the loop while the `PUBLISHING` bits are set
  (`stream.rs:84-88`), and only the publisher's `fetch_sub` clears them (`:122`).
- The kill's load is `Acquire` (`:84`) and the decrement is `AcqRel` (`:122`), so the load that
  sees the bits clear synchronizes with the decrement and therefore sees the prior `SeqCst`
  `PUBLISH_DONE` store.
- Both sequence numbers come from the same `SEQ.fetch_add` (`stream.rs:204-216`), so the marker's
  number is allocated before the kill's. `published >= killed` at
  `kernel/src/test_harness.rs:51345` is now a real assertion, not a race the cell loses
  spuriously.

**`KILL_WAITING` is set only in the wait loop, and the cell asserts it.** The flag and its
accessors are at `stream.rs:147-171`; `kill()` sets it inside the `while PUBLISHING != 0` body
(`:84-88`), and `race::arm()` clears it before the race (`:156`). The cell polls
`stream::race::kill_is_waiting()` for up to 500 ticks and folds it into `held`
(`test_harness.rs:51313-51323`), keeping the old `REVOKE_DONE == 0` and `order().1 == 0`
conjuncts. That is structural: the armed publisher is parked in `in_window()` until the cell calls
`release()` (`stream.rs:190-201`), and the cell calls `release()` only after computing `held`
(`test_harness.rs:51324`). A true flag therefore means a kill was inside the wait loop while the
publish count was non-zero; the old fixed `sleep(5)` is no longer doing the proving.

Two scope notes, neither a fail:

- `KILL_WAITING` is a single global, not per-stream. This leg races one stream and `arm()` resets
  the flag, so the cell's use is sound; it is test-only and compiled out without
  `neo-test-audio-hda-revoke`.
- The writer's `in_window()` spin is bounded at `stream.rs:194-199`. If that bound expired before
  the cell released, the cell would fail `held`/`race_order` rather than pass falsely.

## N2 — CLOSED: the stalled leg now requires the residual to exceed the prompt bound

The leg arms the 20-tick service stall, gives the service two ticks to take it, then revokes:
`kernel/src/test_harness.rs:51240-51244` (`debug_stall_service(20)` at `:51242`, `sleep(2)` at
`:51243`, `revoke_handle` at `:51244`). The service loop swaps the stall and naps **before** it
takes `CTRL` and runs the pass (`kernel/src/drivers/audio/hda.rs:1109-1118`). When the revoke lands
inside that nap (what the two-tick wait is for), the pass that observes the dead stream is after
the nap; if the stall is still pending at the revoke, that pass consumes it and naps first. Either
way RUN clear cannot precede the nap that covers the revoke, so the residual is past 100 ms. If the
stall was consumed and its nap already finished before the revoke, the new assertion below fails
the cell instead of passing it.

The new guard is exactly the N2 ask:
`test_harness.rs:51260-51263` returns `Err("stall_not_in_effect")` when
`cleared.saturating_sub(killed) <= 10`. The tick is 100 Hz (`kernel/src/arch/x86_64/timer.rs:46-47`),
so 10 ticks is 100 ms and the guard requires `kill_to_clear > 100 ms`. The fields are the right ones:
`killed` is this revoke's `last_kill_tick` (`test_harness.rs:51245`), `cleared` is
`RUN_CLEAR_TICK` set when `hw_stop` reads RUN clear (`hda.rs:1407-1411`), and `seen` is the pass
that first observes the dead stream (`hda.rs:1502-1508`). The prompt-bound check on
`seen -> clear` is retained at `test_harness.rs:51257`.

The relay-553 N2 failure mode — the stall armed so late that the current pass sees the revoke
without it, printing a small `kill_to_clear_ms` and still passing — now fails the cell. A service
pass already in flight across the arm and the two-tick wait could still clear promptly, but then
the assertion fails loudly instead of letting the log claim a stalled run. That is the correct
direction for the test, and I do not treat it as an open finding.

## What I did not run

No QEMU, no cargo, no WAV oracle. The dispatch is docs-only; the commit message's `5/5` and
`180-190 ms` figures are the author's run, not mine. RAG was down. The ordering arguments above
are code and memory-ordering reads, not observed runs; the first independent numbers at this head
would still be the gate's.

## Verdict for the PM

- **F5 CLOSED at `84da0ea74`:** `race::published()` is before the freeing decrement
  (`stream.rs:119-122`), and `held` asserts the kill's own `KILL_WAITING` flag
  (`stream.rs:84-88`, `test_harness.rs:51313-51323`) instead of a fixed sleep.
- **N2 CLOSED at `84da0ea74`:** the stalled leg arms a pass ahead and requires
  `cleared - killed > 10` ticks (`test_harness.rs:51240-51244`, `:51260-51263`).
- No further code change is requested for these two items.

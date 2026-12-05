<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 553 — audio R1B narrow re-check (Dexter)

**MODEL:** DeepSeek. **EFFORT:** high. **This is the same DeepSeek seat that wrote relay 551's
security read; a narrow re-check of that read, not a new independent review. The PM should still
list the relay-551 stand-in for J.c.'s later Muse pass.**

- **Reviewed head:** `175146bec281f896420c7637efbfea5d7f26cde6` on `claude/ot126-audio-r1b`.
- **Range:** `ce1bea20f0a4eeafe89a8058256c89d886878a71..175146bec` only (2 commits, 13 files,
  +894/−61).
- **Dispatch:** `Plans/DISPATCH-2026-12-05-relays-550-551-audio-r1b.md`, relay 553 (the dispatch's
  relay-551 checklist supplies the five findings and item 8.5; the re-check range and the F2
  option-(i) ruling are the relay-553 line's).
- **RETURN base:** `origin/main` at `b8a32696f` (branch `codex/r1b-recheck-dexter`, created with
  `git checkout -B codex/r1b-recheck-dexter origin/main`). All implementation line numbers below
  are the reviewed head's, not this docs branch's.
- **Method:** read the whole 2-commit diff and the head of `stream.rs`, `hda.rs`, `hda_logic.rs`,
  the syscall audio/close path, `process.rs`'s close/release/revoke paths, the revoke and playback
  cells in `test_harness.rs`, the neo-init close fixture, and the xtask scenario wiring. No file
  on `claude/ot126-audio-r1b` was changed.
- **RAG:** `http://127.0.0.1:8404/health` refused (connection refused). Used direct reads and
  exact-symbol search; not a blocker.
- **No QEMU and no cargo run:** this relay is docs-only per the dispatch. The verdicts below are
  code reads; where a run is the missing evidence I say so.
- **Scope note:** I did not re-review Chad's relay-552 item 6 (the response-fence case); his
  RETURN on `main` already records it open. This RETURN covers only F1–F5 and item 8.5.
- **Worktree:** `/home/logans/workers/dexter`. The untracked `pr59-review/` directory was already
  present and is untouched.

## Verdict

**Three findings are closed (F1, F2, F4), one is closed at the code level with only a dispatch
wording item left (F3), and one is open with a new, concrete defect in the new gate (F5). Item 8.5
is closed.** The F1 close path and the F2 measurement are real fixes, not re-labelling. The F5
barrier is in the right place, but the new cell's proof does not hold: the "publish finished"
marker is written after the decrement that releases the killer, so the asserted
`published < killed` order is a race, and the `held` check is timing-only.

| # | Item | Verdict |
|---|---|---|
| F1 | `SYS_CLOSE` for audio streams and caps | **CLOSED** |
| F2 | 100 ms RUN-clear bound, measured; stalled service recorded | **CLOSED in code** — mechanism and assertions are real; no run of the cell at this head is visible to me (N2/N3 below) |
| F3 | No `AUDIO_STREAM` lock above `AUDIO_DRIVER` | **CLOSED (code)** — there is no such lock; the checklist wording is the PM's to drop |
| F4 | No-IOMMU playback cell | **CLOSED** |
| F5 | Two-CPU write/revoke race is gated | **OPEN** — barrier added, but the cell's order assertion is racy and `held` does not prove the kill is waiting |
| 8.5 | A granted stream outlives its opener's exit until an ancestor revoke, stated in the ABI | **CLOSED** |

## F1 — CLOSED: both audio kinds close from any slot, and the last stream entry kills

The close path now admits both variants, both in the reserved 0/1/2 slots and in the general path:

- `kernel/src/arch/x86_64/syscall.rs:7842-7853` tries `close_handle(&proc, fd, is_audio)` before
  the stdin/stdout refusals; `syscall.rs:7916-7920` is `is_audio`; `syscall.rs:7891-7892` adds
  `AudioStream | AudioPlayback` to the general close predicate.
- `kernel/src/sched/process.rs:3630-3651` removes the entry under the table `CAP_GRAPH`, retires
  the edge, and releases the detached handle after both locks.
- `process.rs:2341-2346` (`release_audio`) calls `stream.release()`; the last table entry calls
  `kill` at `kernel/src/drivers/audio/stream.rs:73-86`, which clears `ALIVE` before returning.
- `kernel/src/drivers/audio/hda.rs:1614-1622` tears down a dead-but-not-yet-serviced slot before a
  new `open`, and still returns `Busy` for a live one (`hda.rs:1615-1616`), so "close the last handle,
  open again" works even when the service has not run yet.

The fixture covers the four cases at `userland/neo-init/src/main.rs:11484-11525`: a derived stream
without `REVOKE` closes while its parent stays usable (`:11502-11505`), a second open is `EBUSY`
(`:11506`), closing the last entry permits a reopen (`:11507-11513`), and a derived cap without
`REVOKE` closes (`:11514-11523`). The previous concrete input — `sys_close(stream)` returning
`EBADF` and the next `audio_open` returning `EBUSY` — no longer holds.

One scope note, not a fail: closing an `AudioPlayback` cap with a live child re-parents the child
(`process.rs:3595-3617`, via `retire_one`) rather than revoking it, which is the existing CP-88
close/exit model (close is not revoke). The fixture closes a cap with no child, so that arm is
code-read, not fixture-covered.

## F2 — CLOSED in code: the bound is measured by driver ticks, and the stalled-service residual is recorded

The restated bound is exactly PM option (i): `kernel/src/drivers/audio/stream.rs:20-27` says DMA
stops (RUN clear) within 100 ms of the service pass that sees the stream dead, the mute verbs after
RUN clears are outside it, and a starved service's residual is measured and recorded, not claimed.

- The pass records when it saw the revoke: `hda.rs:1507-1518` (`REVOKE_SEEN_TICK` in
  `playback_step` when `!slot.obj.alive()`), before `teardown`.
- The stop records RUN clear: `hda.rs:1402-1425` stores `RUN_CLEAR_TICK` when
  `logic::stream_stop` returns true, then applies the test mute stall. `stream_stop` itself is a
  RUN-clear wait with a 10 ms deadline (`kernel/src/drivers/audio/hda_logic.rs:1124-1138`,
  `STREAM_RESET_DEADLINE_US = 10_000` at `hda_logic.rs:133`).
- `hda.rs:1907-1914` exposes `(seen, cleared)`; the 100 Hz tick (`kernel/src/arch/x86_64/timer.rs:46-47`)
  makes 10 ticks = 100 ms.
- Leg 1 sets a 300 ms mute stall (outside the bound), revokes, and asserts
  `seen >= killed`, `cleared >= seen`, `cleared - seen <= 10`, and `cleared - killed <= 10`
  (`kernel/src/test_harness.rs:51201-51232`). Leg 2 injects a 20-tick (200 ms) late service, then
  records `kill_to_clear_ms` in the log and asserts only `cleared - seen <= 10`
  (`test_harness.rs:51235-51256`) — the "recorded, not claimed" half.

This is a real measurement in the driver, not a timing claim in prose: it records the pass's own
tick and the RUN-clear tick. The cell is wired as a scenario (`tools/xtask/src/main.rs:6221-6229`,
`kernel/Cargo.toml:1042-1046`) and needs CPUs 1 and 2 (the gate's `NEO_SMP=4`).

Two honesty notes, neither a fail of the bound:

- **N2 (minor): the stalled leg's result is not asserted to be a stalled run.** The 20-tick stall is
  armed immediately before the revoke (`test_harness.rs:51240-51241`). If the service is already
  inside a pass when the stall is armed, that pass can see the revoke without the delay and the
  one-shot stall is consumed on the next loop; the leg then prints a small `kill_to_clear_ms` while
  still passing (`:51254` only checks `seen -> clear`). Asserting `cleared - killed > 10` in that
  leg, or arming the stall one pass before the revoke, would make the log a proof that the stalled
  case was the one recorded.
- **N3 (evidence gap): I found no run of `audio_hda_revoke` at `175146bec`.** The public GitHub
  check-runs and workflow-runs queries for the head returned `total_count: 0` (queried before the
  API rate limit). So the numbers are asserted in source but the first real numbers are still the
  gate's to produce. That is not a code fail; it is the reason I mark F2 "closed in code" rather
  than "demonstrated".

## F3 — CLOSED as code: there is no `AUDIO_STREAM` lock, and the branch now names the real guard

`kernel/src/sync/mod.rs:74` has only `AUDIO_DRIVER = 29`; there is no `AUDIO_STREAM` lock in the
tree. The only `AUDIO_STREAM` identifiers are handle-kind constants
(`kernel/src/sched/handle_info_logic.rs:55`, `kernel/src/sched/process.rs:1281`). The controller
lock is ordered at `AUDIO_DRIVER` (`kernel/src/drivers/audio/hda.rs:47`, `:534`), and the write-side
authority is the lock-free CP-117 window, which the branch now says explicitly at
`kernel/src/drivers/audio/stream.rs:20-27` ("this module's atomic window (CP-117), not a lock").

So there is nothing in the code to fix; the dispatch's relay-551 item 6 phrase "`AUDIO_STREAM` sits
above `AUDIO_DRIVER`" should be dropped or restated by the PM. The pitfall-bank guards from relay
551 are unchanged (CP-117 at `docs/concurrency-pitfalls.md:161`, CP-37 in the same table).

## F4 — CLOSED: an arena-only playback cell runs the same program and WAV oracle with no IOMMU

- The feature is `neo-test-audio-hda-playback-arena` (`kernel/Cargo.toml:1039-1041`), which inherits
  the playback cell.
- The scenario is registered as `audio_hda_playback_arena`
  (`tools/xtask/src/main.rs:6212-6220`), receives the WAV backend and WAV oracle
  (`main.rs:18028-18030`, `main.rs:13432-13434`), and is deliberately absent from
  `audio_hda_scenario_uses_iommu` (`main.rs:20366-20377`), so QEMU gets no `intel-iommu` for it
  (`main.rs:17918`).
- The fixture runs the same neo-init `audio-playback-test` program, and the kernel cell asserts the
  mode is exactly `DmaMode::ArenaOnlyNoIommu` (`kernel/src/test_harness.rs:4603-4613`); with no
  IOMMU, `hda::admit` maps `Isolation::NoIommu` to that mode (`kernel/src/drivers/audio/hda.rs:399-421`).
  The note-5 path is now a measured playback, not an inference from R1A's bring-up cells.

## F5 — OPEN: the race is driven, but the cell's proof is unsound

The barrier itself is in the right place: `publish` stops inside the counted window before the copy
(`kernel/src/drivers/audio/stream.rs:113-116`), `kill` waits while the count is non-zero
(`stream.rs:82-86`), and the cell places a writer on CPU 1 and a revoker on CPU 2, observes
`held`, releases, and checks the in-window write landed and the next write is `Gone`
(`kernel/src/test_harness.rs:51259-51343`). That part is a real improvement over relay 551.

The failure is the order marker. `race::published()` is called **after** the decrement that releases
the killer:

```
kernel/src/drivers/audio/stream.rs:116   let r = f();
kernel/src/drivers/audio/stream.rs:117   self.state.fetch_sub(1, Ordering::AcqRel);
kernel/src/drivers/audio/stream.rs:118-119   #[cfg(...)] race::published();
```

`kill`'s wait exits on that same `fetch_sub` (`stream.rs:83-86`), so CPU 2 may observe the zero,
leave the spin, and store `KILL_DONE` before CPU 1 reaches line 119 and stores `PUBLISH_DONE`. The
cell then fails `published >= killed` at `test_harness.rs:51330` with `Err("race_order")`, even
though the property under test held (`wrote == 480`, and the next write is `Gone`). Concrete input:
the `audio_hda_revoke` cell on a TCG run where CPU 2's spin exits immediately after the decrement;
`publish_seq` is 2 and `kill_seq` is 1.

The `held` check is also timing-only: `test_harness.rs:51308` tests `REVOKE_DONE == 0 &&
order().1 == 0` after a 5-tick sleep, which is also true if the revoker has not reached `kill` yet.
Nothing records "the killer is spinning on a non-zero publish count", so the cell does not prove the
wait except by the very sequence comparison that races.

Fix: move `race::published()` before `self.state.fetch_sub(...)` (the marker is then inside the
window the killer waits out, and `published < killed` is structural), and add a
`KILL_WAITING`/`killed_after_window` flag set in `kill` when it observes `PUBLISHING != 0` and
assert that flag instead of relying on the 5-tick timing. With those two changes the "race=linearized"
pass string is earned.

## Item 8.5 — CLOSED: the opener-exit behaviour is now stated, and it matches the code

`kernel/src/drivers/audio/abi_logic.rs:13-19` states the rule: a stream's authority is its table
entries; a granted stream outlives its opener's exit until an ancestor is revoked; the opener's
exit re-parents the grant rather than revoking it; a cap or stream closes like a file, from any
slot. That matches `process.rs:3595-3617` (`retire_one`/`teardown` re-parent children) and
`process.rs:2341-2346` + `stream.rs:73-86` (only the last entry kills). The residual note from relay
551 stands as a property, not a widening: a grant without `REVOKE` cannot self-revoke, but it can
now close (F1), and an explicit ancestor revoke still reaches it.

## What I did not run

No QEMU, no `cargo`, no WAV oracle run. The dispatch is docs-only and this environment has no QEMU.
The two CPU-dependent claims in F5 are code/ordering arguments, not observed runs; the F2 numbers
need the gate's `audio_hda_revoke` log (N3). The RAG was down.

## Verdict for the PM

- **F1, F2, F4 and item 8.5 are closed**; F2's measurement code is sound but its first run is still
  the gate's evidence (and the stalled-leg record would be stronger with N2's assertion).
- **F3 has no code defect**; drop the `AUDIO_STREAM` phrase from the checklist.
- **F5 stays open** until `published()` moves inside the publish window and the cell asserts a
  structural "kill is waiting" flag. The branch's substantive revoke path is otherwise the one
  relay 551 asked for.

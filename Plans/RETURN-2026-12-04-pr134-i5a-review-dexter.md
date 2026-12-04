<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 449: Dexter review of #134 (OT-127 I5a, latency baseline)

**Reviewed head:** `662ccfdbf179991c599e6ca948a4edc729c8c88c` (`claude/ot127-i5a-latency`).
**Gate cited:** [run 47280795569](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47280795569) — full tier
green on this head: 4/4 QEMU shards, host tests/format/lint, build checks, SPDX.
**Result:** **PASS** — all six items. Four non-blocking notes.

## Review

### 1. The measurement is honest — PASS

- **One clock.** Both stamps are `_rdtsc()` at `userland/neo-init/src/desktop_session.rs:8684-8687`: the receive
  stamp at `:6281-6282`, the end stamp at `:8725-8726`. The summary line declares it: `clock=tsc` (`:8755`). The
  conversion to µs uses `CLOCK_MONOTONIC` only as the calibration span (`:8707-8722`), not as a third stamp.
- **Start = the WM's receipt.** The stamp is taken after `sys_input_focus_recv` returns an event and before
  `keys::decode` (`:6279-6283`).
- **End = the present that drew this key.** Only the `home.line.edit(key)` path presents; it calls
  `repaint_chrome(field)` then `present(false, field)` (`:6432-6436`), and `record` runs only after `present`
  returns (`:6437-6439`). `present` → `commit_present` → `commit_present_rects` commits the field, calls
  `sys_fb_present`, and waits the fence on that present's own epoch (`:1047-1054`, `:1182-1214`). The pairing is
  therefore per-key and synchronous: this key's edit, this present, this fence.
- **Skipped/merged frames cannot make a short sample.** `Line::edit` returns true only when the text actually
  changed (`userland/neo-atrium/src/keys.rs:144-156`), and only that path records. Non-editing keys (including
  Enter, which returns at `:6424-6430`) never present and never record. Each edit gets its own present — this loop
  does not coalesce keystrokes.
- **Note (not a fail):** `present` can return `Ok` without committing when `compose` writes nothing
  (`:1047-1054`), and `record` does not inspect the returned rect. That is unreachable for these 13 field-edit
  keys (the field rect is non-empty and in bounds, and the lock path is not built in this scenario), so the
  samples are not falsely short. A `!written.is_empty()` guard would make the pairing explicit.

### 2. The statistics — PASS

- `userland/neo-atrium/src/latency.rs:54-69`: `count = min(pushed, 64)`, empty ⇒ `None`; `rank(pct) =
  ceil(count*pct/100) - 1` (nearest rank, `:62`). **For 13 samples p50 is the 7th smallest and p99 the 13th /
  largest**; the xtask check uses exactly `cycles[6]` and `cycles[12]` (`tools/xtask/src/main.rs:26195-26199`).
- **No overflow:** `count ≤ 64`, `pct ≤ 99`, so `count*pct ≤ 6336`; the µs conversion is `u128`
  (`desktop_session.rs:8717-8722`). The ring index is `pushed % 64` (`latency.rs:44`).
- **KATs cover empty, one sample, unsorted:** `latency.rs:78-105` (empty at `:81`, unsorted 10 at `:82`, one
  sample at `:94-104`), plus the oldest-dropped/wrap case at `:107-119`. I ran
  `cargo test -p neo-atrium latency` at the head: `2 passed` (`nearest_rank_by_hand`, `keeps_the_newest`).
- **Note:** `push`'s parameter is named `ns` (`latency.rs:43`) while the WM pushes TSC cycles
  (`desktop_session.rs:8727`). The value is unitless and the KATs use ns-scaled values; naming only.

### 3. The scenario can fail — PASS

- **p99 over budget:** `p99 > 1_000_000` (`main.rs:26211-26215`). Concrete input: a 13-key log plus
  `DESKTOP latency summary keys=13 ... p50_us=1000 p99_us=1000001 max_us=1000001 p50_cycles=<7th> p99_cycles=<13th>`
  with cycles matching the per-key ranks ⇒ fail.
- **Too few samples / no data:** `keys.len() < 13` (`:26173-26179`) and the required `summary keys=13`
  (`:26180-26188`). Concrete input: 12 `DESKTOP latency key_to_present_us=` lines and a `keys=12` summary ⇒ fail.
- **Summary disagrees with the samples:** `:26199-26204`. Concrete input: `p99_cycles` not the 13th smallest ⇒
  fail.
- **Unordered/uncalibrated µs:** `:26205-26210`. Concrete input: `p50_us=0`, or `p99_us < p50_us` ⇒ fail.
- With the feature off, the per-key lines are absent, so the scenario fails at `:26173` rather than passing on no
  data.

### 4. Kill-switch — PASS

Every new WM site is gated:

- Scene field: `desktop_session.rs:353-354`.
- Init: `:423-424`.
- Receive stamp: `:6281-6282`.
- Summary: `:6428-6429`.
- Record: `:6438-6439`.
- The whole `latency` module: `:8676-8677`.

With `desktop-latency` off, all of that is stripped and the present path is untouched. Kernel changes are only the
Cargo feature (`kernel/Cargo.toml:1104-1105`) and the scenario name/PASS line
(`kernel/src/test_harness.rs:527-529`, `:684-685`); `git diff --stat` confirms.

- **Note:** `neo-atrium::latency` itself is unconditional (`userland/neo-atrium/src/lib.rs:203`), so the pure
  samples module is compiled in every neo-atrium build. It has no runtime path and no WM call when the WM feature
  is off; the PR body's "off: no code" is accurate for the WM/kernel path, not for that library module.

### 5. xtask — PASS

- **Registered:** desktop row `main.rs:1308-1317`, test row `:4312-4322` (name, kernel feature, user feature,
  `ignored: false`).
- **PASS line:** `kernel/src/test_harness.rs:684-685`, emitted by the existing `pass(DESKTOP_PASS)` call
  (`:4958`); xtask's terminal-PASS gate is the general one (`main.rs:25581`).
- **Measured line:** `main.rs:26217-26219` prints `p50/p99/max` µs and the budget after the checks pass.
- **No other verdict changed:** the diff adds only the new scenario row/registration, the new feature's
  worker/Arthur feature routing (`:9635`, `:9853`), and the latency-only checks (`:23127-23129`). The shared
  sequence block gains the new scenario only (`:23130-23132`); no existing scenario's steps or assertions changed.

### 6. Nothing weakened; the body's numbers — PASS

- The diff is 7 files, +340/−2. The two deletions are the `DESKTOP_SCENARIOS` count and a match-arm line; no
  test, assert, timeout, budget or check was removed or relaxed.
- The PR body's local baseline `p50 81 ms, p99 97 ms` matches the code's own comment
  (`main.rs:26153-26154`) and the commit message.
- **Note:** the gate run's measured line (per the relay) was `p50 134 ms, p99 136 ms`. The body labels its figure
  "local QEMU/TCG", so the two are different machines, not a contradiction; the body does not quote the gate
  run's numbers. If the PM expects the body to carry the runner's figures, that is a body edit, not a code defect.

## What I verified

- Read the full diff at `662ccfdb` (7 files).
- `cargo test -p neo-atrium latency` at `662ccfdb` → 2 passed.
- GitHub API: run 47280795569 `conclusion=success`, `head_sha=662ccfdb...`; all four QEMU shard jobs `success`,
  plus host/build/SPDX.
- I could not download the CI serial log: the logs endpoint returns 403 ("Must have admin rights"). The
  134/136 ms runner figure is taken from the relay, not re-read from the log.

## Non-blocking notes

1. `present`'s empty-compose early return is not checked before `record` (item 1; unreachable for this scenario).
2. `Samples::push`'s `ns` name vs the WM's cycles (item 2).
3. The body quotes the local 81/97 ms, not the gate's 134/136 ms (item 6).
4. `neo-atrium::latency` is unconditional; the WM/kernel kill-switch is still complete (item 4).

**Verdict: PASS. No code change requested.**

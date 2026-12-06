<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 668 RETURN — A1b wiring steps 2–6 narrow re-check (Janus)

Reviewed `origin/claude/a1b-wiring` at `6cbb98875`, specifically commits `7ef5a2073` and `6cbb98875` over `ad1dcc856`. This re-check covers relay-668 FAILs (3) and (5), plus the requested build-profile and feature-off evidence.

**Verdict: PASS on the requested code changes.** The held Files request is not launched before thaw; the launch path refuses other app opens while locked/locking; and the title-band move grab is invalidated when its original front changes. The two revised scenarios assert the corrected behavior. No QEMU scenarios or feature-off sweep were rerun here.

## Checks

1. **PASS — no path opens or reorders a window while frozen.** `apps::turns` samples `lock::locking()` and calls `scene.win_hold(locking)` before servicing client requests (`userland/neo-init/src/desktop_session.rs:5164-5170`). The held Files request is withheld while `locking` is true and can only be released after the thaw on the first unlocked turn (`:5005-5031`, `:5347-5370`). Every other launch goes through `apps::open`, which returns `STATUS_SPAWN_FAILED` before either switching an existing app or spawning a new one when locked/locking (`:5039-5061`). `win_open` no longer thaws around an open; `Windows::open` therefore refuses an accidental frozen open (`:11691-11715`). `login_windows_open_with_lock` requires the frozen/held/unlocked/thawed/released/open ordering, and checks no window raise/minimise/restore/move/open between freeze and thaw (`tools/xtask/src/login_scenarios.rs:2255-2301`). The refused Arthur/other-launch path has no scenario; this part is source-reviewed.

2. **PASS — a held request cannot launch after Files ends or leave its file handle behind.** The held record retains the Files slot and generation (`userland/neo-init/src/desktop_session.rs:4316-4338`). On release it checks both that the slot is still live and that the generation still matches; otherwise it calls `drop_file`, logs the dropped request, and returns no launch (`:5019-5028`). `drop_file` closes the file handle (`:6135-6137`); ending Files removes its live client and clears its pending reply (`:5463-5475`). A held handle can remain intentionally retained until the first unlocked turn if Files ends while the session stays locked; it is closed then, and the stale request is not launched.

3. **PASS — move-grab ownership and both scenario oracles now match THINK §7.** A move grab records `ctx.activator` at title-band press (`userland/neo-init/src/desktop_session.rs:9515-9522`). On a later event, if the front differs, it becomes `Grab::Consumed` before move/release handling (`:9571-9579`), so release cannot move the new front's window. The drag-death script releases the initial mouse state, moves to the title band, presses, moves while held, and sends the probe's exit key before releasing (`tools/xtask/src/main.rs:1521-1554`, with byte mappings at `:20200-20225`). Its oracle requires the move-grab reset and rejects any `DESKTOP windows moved` line (`:24868-24898`). `desktop_windows_two_boot` captures after the probe's second committed key frame and compares the logged frame FNV with the capture FNV over the probe client rect (`:752-769`, `:31944-31994`). THINK §7 now accurately names the checked probe frame and states the Arthur-FNV, separated-window, glow-pixel and repaint-damage gaps (`docs/THINK-2026-12-06-a1b-n-windows.md:478-481`).

4. **PASS — dev profile scope and reported feature-off sweep.** The added override is only `[profile.dev.package.neo-init] opt-level = 1` (`Cargo.toml:245`); it changes neo-init's dev build and does not alter the kernel stack setting or release profile. The requested Seat J sweep result (50/50 pass and 56/56 capture SHA-256 matches) was supplied in the re-check instruction; I did not reproduce it. Note that THINK §3.4 still records an earlier sweep with 55/56 matching captures and a timing-variance account (`docs/THINK-2026-12-06-a1b-n-windows.md:318-327`), so it does not yet document the newer 56/56 result.

## Verification limits

- Reviewed the requested two-commit diff and source/scenario assertions. `git diff --check ad1dcc856..6cbb98875` passed.
- Did not rerun QEMU scenarios, the feature-off sweep, or builds. The Seat J sweep figures above are reported evidence from the request, not a fresh result.

## Dispatch

The fetched `Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md` describes the older Arthur-store review. This RETURN follows the A1b scope, source range, branch, and RETURN path specified in the re-check instruction; the branch is based on `origin/main`.

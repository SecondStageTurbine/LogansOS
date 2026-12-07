<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 813: WM park SAK re-check

Reviewed `claude/wm-park-sak` at the requested range `304dcb78d..1cdaf1b13`, exactly the named one-commit range. The RAG endpoint at `127.0.0.1:8404` was unavailable; I read the target commit's source directly. I did not build or run QEMU or the scenario; conclusions below are source review, not a run result.

## Checklist

1. **CLOSED — PASS, item 7.** A claimed pointer route still appends one `WAIT_KIND_SAK` item independently of the probe result (`userland/neo-init/src/desktop_session.rs:478-507`). For no-pointer builds, `SakWait` distinguishes `Yes`, `No`, and `Unknown`; `EAGAIN` maps to `Unknown`, and only `Unknown` triggers another probe at the next park (`userland/neo-init/src/desktop_session.rs:499-507`, `1365-1373`, `1393-1420`). There is no path for a build that had the item to lose it: `Yes` is not reprobed, while a pointer route adds the item regardless of `No`/`Unknown`. The prior loss sequence (all four startup probes returning `EAGAIN`, leaving a pointer build without the item for the session) is closed.

2. **CLOSED — PASS, item 1.** The code comment now explicitly says the probe is not read-only and explains that the wait pumps routed input (`userland/neo-init/src/desktop_session.rs:1375-1383`). If the probe sees a queued Super+L, `rc > 0` logs `pending=1` and returns `Yes`, without taking the latch (`:1399-1420`). Session startup stores that answer (`:1457-1460`); the loop services the latched chord (`:571` and `userland/neo-init/src/desktop_session/lock.rs:323-354`) before the first park, and `Yes` includes the SAK wait item there. The press remains latched until the service take, which occurs once; no probe take can consume it and the immediate ready park does not take it again.

3. **CLOSED — PASS, item 6.** The scenario scripts `z`, then Super+L, then `a` after three pauses, followed by Backspace and the password (`tools/xtask/src/login_scenarios.rs:530-556`). Its ordered assertions require the Home `z`, lock, password prompt, a key reaching the lock field, and successful unlock (`:2764-2780`); it also rejects a lock handoff whose discard count is nonzero (`:2782-2792`). Without the fix, Super+L is not in the no-pointer park set; `a` wakes the WM, causes lock engagement, and is discarded as pre-lock input, so the discard check fails (and the `a` cannot reach the password field). This is sequence-based with no elapsed-time threshold. The scripted order and discard count have no timing race in source, so I see no slow-runner timing flake in the check. I did not run it.

The prior relay 791 items 2–5 remain **CLOSED — PASS**, as requested:

- **Item 2 (errno mapping):** errors are not treated as answered; `EAGAIN` is explicitly transient (`userland/neo-init/src/desktop_session.rs:1399-1420`).
- **Item 3 (bounded item set):** the wait-item construction stays within its reserve and adds at most one SAK item (`userland/neo-init/src/desktop_session.rs:471-507`; caller reserve at `:2998-3001`).
- **Item 4 (no tick/poll):** no tick or poll was added; the probe is one zero-deadline call and `Unknown` is retried at a later park (`userland/neo-init/src/desktop_session.rs:1393-1420`).
- **Item 5 (refused take):** a refused take exits before arming keyboard or idle lock (`userland/neo-init/src/desktop_session/lock.rs:120-164`, as reviewed in relay 791).

No new driver, SMP, or prior-art requirement is introduced by this change; it reuses existing wait and SAK behavior.

## Notes

No build or test was run. I made and removed the registered review worktree; no build output was created.

Removed the review worktree and pruned its registration; no other files or build output were created or removed.

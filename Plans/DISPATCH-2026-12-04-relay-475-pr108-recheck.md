<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 475: Janus, #108 (A3p, the WM's parked loop), a re-check (2026-12-04)

**MODEL** GPT-6.1-Sol, **EFFORT** medium.
Why: it re-checks your own relay-412 guard 2 finding, plus one new fix in the same loop. The WM is single-threaded
userland, but the loop decides when a dead client is ended.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `e659885c` on `claude/a3p-parked-loop`. The branch was rebased onto `main` and is now carried by
  Seat J (Seat I stopped). The earlier work is `868be01e..852cb036` after the rebase; `e659885c` is the new fix.
  Full tier green on all 4 shards: run 47405926872.
- **Your earlier RETURNs:** `Plans/RETURN-2026-11-12-pr108-review-janus.md`, `…-recheck3-janus.md`,
  `…-recheck4-janus.md`, and relay 412's guard 2.

**Items:**
- [ ] **Relay 412's guard 2** is closed as your last RETURN asked. Give the lines.
- [ ] **The new fix, a client whose session closed:** the first run went red on `desktop_apps_reuse_boot` because
  the kernel closes a dying client's session at thread exit and its surface only at process teardown, and the
  parked wait stayed ready on the closed session, so the WM spun. `turns()` now tries the session: `EPIPE` ends the
  client; any other message is dropped and logged `session-dropped`. Check:
  - the `EPIPE` branch ends the client exactly once, and nothing else in the same turn touches it afterwards;
  - dropping an unprompted session message is safe: name every message a client legitimately sends on its session
    (the seat says only the WM's own grant handshake) and show none can arrive in `turns()`;
  - the change replaces the documented "loop polls until the client ends" behaviour: say whether anything relied on
    the old behaviour;
  - the parked wait can't spin on any other closed handle in its item list.
- [ ] **The 16-item wait** (`wait_any`): the bound is enforced and an item beyond it is refused, not dropped.
- [ ] **Nothing weakened;** the three flags from the test-weakening guard are each named and justified in the body.

**RETURN:** `Plans/RETURN-2026-12-04-pr108-recheck-janus.md` on `codex/pr108-recheck-janus`
(`git fetch origin && git checkout -B codex/pr108-recheck-janus origin/main`).

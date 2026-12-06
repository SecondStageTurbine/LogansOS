<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Return: A1b rebase re-check (Janus)

Branch: `codex/a1b-rebase-recheck-janus`
Target: PR #197 `claude/a1b-wiring` at `44fa10ba0`, rebased onto `62fb5a160`.

## Results

1. **PASS — range-diff.** `git range-diff 62fb5a160..6cbb98875 origin/main..44fa10ba0` maps every retained commit with `=` except `50ecc0bce → 88d03eed9`, `9e84a8752 → 1357cd6c6`, and `c37208afc → 355b98e63`; `7ef5a2073 → 99c243433` has context-only differences. `6cbb98875` is dropped as upstream, and its sweep is recorded at `44fa10ba0`.

2. **PASS — link calls and commit/reply control flow.** In step 1, `handle_commit` receives with `Some(&mut *scene)`, commits with A1b's `ARTHUR` argument, and replies with `Some(scene)` (`userland/neo-init/src/desktop_session.rs:3626-3635`). In the relay-655 fix, it keeps the same main link calls and A1b's `index, 0` arguments (`.../desktop_session.rs:3693-3706` in `355b98e63`; final head: `.../desktop_session.rs:3699-3711`). The final function has one receive followed by `?` on commit errors, then one reply; receive/commit error branches exit before replying, and reply failure returns once (`.../desktop_session.rs:3699-3714`). Main's neighboring link calls also pass the scene (`.../desktop_session.rs:2048,2118,2195`).

3. **PASS — xtask mapping.** The resolved mapping keeps `lock-terminal-test` with `wm-stack-watermark` and `lock-windows-test` with `atrium-windows` (`tools/xtask/src/main.rs:10565-10568` at `44fa10ba0`). The `9e84a8752 → 1357cd6c6` range-diff hunk shows these combined mappings and no additional change in the conflict hunk.

## Dispatch note

The fetched `origin/main:Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md` is Relay 570 and specifies the Arthur-store-followups branch and RETURN path. It does not name this A1b re-check branch or RETURN path. I followed the explicit A1b branch and path in the request.

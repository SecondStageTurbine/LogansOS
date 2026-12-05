<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 490-491: #155 (OT-88 F1b, Files as a desktop app), the re-checks (2026-12-05)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

- **Head:** `68bf337c` on `claude/f1b-files-app`. **Fix range since your reviews:** `c0f7c107..68bf337c` after a
  rebase (the seat's comment on the PR lists the commits). Full tier green on all 4 shards: run 47429061976.
- **The PM's rulings since your reviews:** Files is rooted at `/neofs/Documents` until the kernel gate for
  Arthur's private tree lands (design in review as #167), and refuses the reserved names `.arthur` and `.system`;
  the broker checks the received handle's kind with a `readdir` probe (only `ENOTDIR` passes), and the
  meta-mirror mask is bits 24-25.

## Section 490: Chad, the code and the wording
**MODEL** GPT-6.1-Sol, **EFFORT** medium. Your last RETURN: `Plans/RETURN-2026-12-04-pr155-f1b-review-chad.md`.
- [ ] Each of your findings is fixed, with its test: P1 (a reopened folder that isn't provably the same is
  reported, not shown silently), P2 (a failed lend answers failure), the reply byte oracle, the hand-worked frame
  oracles, the five reworded rows in English and Spanish, and the corrected body claims.
- [ ] The new first-turn setup in `neo-worker/src/files_app.rs` (the window and text layer made after the `D`):
  nothing uses them before they exist, and a failure there ends Files cleanly.
- [ ] The scenario's split F2 step can still fail if the rename dialog never appears.
- [ ] Nothing weakened.

**RETURN:** `Plans/RETURN-2026-12-05-pr155-recheck-chad.md` on `codex/pr155-recheck-chad`.

## Section 491: Janus, the security re-read
**MODEL** Daybreak Blue, **EFFORT** medium. Your last RETURN: `Plans/RETURN-2026-12-04-pr155-security-standin-janus.md`.
Start the RETURN with one line saying this is the security read for #155.
1. **Your items 3 and 5:** a directory, a scope or a stale handle can't pass the broker's check; the editor gets
   exactly one regular file. Check the `readdir` probe against the kernel's kind-before-rights order, and the
   accepted residual (a read-only model file).
2. **Your item 6:** Files' root no longer contains `.arthur` or `.system`, and Files can't open a path outside it
   (the kernel refuses).
3. **Your item 4:** the name is escaped or refused in every log line.
4. **Your item 2:** the judge's truth table now covers every right bit and an unknown module.
5. **Nothing weakened.**

**RETURN:** `Plans/RETURN-2026-12-05-pr155-security-recheck-janus.md` on `codex/pr155-security-recheck-janus`.

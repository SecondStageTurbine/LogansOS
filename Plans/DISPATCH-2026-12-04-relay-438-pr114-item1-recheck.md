<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 438: Janus, a narrow re-check of #114 item 1 (F1a's F0 errors and file writes)

**MODEL** GPT-6.1-Sol, **EFFORT** medium. Why: a narrow re-check of the reviewer's own earlier finding.

- **Head:** `9342f1d4` on `claude/f1a-files-core` (two commits on the `d2ee3f84` you reviewed: `a20c34a7` for item 1,
  `9342f1d4` for the wording). Read at the head SHA: `git fetch origin && git show 9342f1d4:<path>`; the fix is
  `git diff d2ee3f84 a20c34a7`. Your finding: `Plans/RETURN-2026-12-03-pr114-review-janus.md`, item 1.
- **Runs:** push CI 47234568143 on `9342f1d4` (host-only crate; check its result on the PR).

Pass or fail with the enforcing `file:line`, and a concrete input for any fail:
1. [ ] **Writes.** The trait's write is now a whole-file replace with `sys_file_replace`'s contract (0 or a negative
   errno, the whole content in one commit, no partial write), and nothing in files-core still assumes `sys_write` or a
   partial write.
2. [ ] **Paste.** Paste reads at most 32 KiB + 1, refuses over the limit before creating anything, creates the
   destination and replaces it once; a failed replace leaves no destination.
3. [ ] **The fake matches F0.** It returns `EINVAL` where F0 does (a full folder at 64 entries, a name over 47 bytes,
   no space, a replace past 4 MiB), not `FolderFull`/`NoSpace`, so the KATs go through `from_errno` and Files' context
   reading.
4. [ ] **Context reading.** An `EINVAL` from `mkdir_at` or a paste's create, with a fresh listing at 64 entries, shows
   folder full; an `EINVAL` from a paste's replace shows no space; any other `EINVAL` stays invalid. Your two races
   (another process adds the 64th entry; a replace that runs out of space) each have a KAT that fails without the
   context reading.
5. [ ] **Nothing weakened.** No KAT was dropped or loosened beyond the partial-write KAT becoming "a failed replace
   leaves no destination", and the PR body's error-set paragraph matches the code.

**RETURN:** `Plans/RETURN-2026-12-04-pr114-item1-recheck-janus.md` on `codex/pr114-item1-recheck-janus`. Commit it
and push it.

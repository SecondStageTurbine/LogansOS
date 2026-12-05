<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 494-495: #155 (OT-88 F1b), the round-3 re-checks (2026-12-05)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

- **Head:** `86d09cc9` on `claude/f1b-files-app`. **Fix range:** `007c9706..86d09cc9`. Its full tier is running
  as this is queued; review the code now, and the PM checks the run before landing. Only your own round-2 findings
  are in scope.

## Section 494: Chad
**MODEL** GPT-6.1-Sol, **EFFORT** medium. Your last RETURN: `Plans/RETURN-2026-12-05-pr155-recheck-chad.md`.
- [ ] **P1, the reopen after Files' own create:** Files says the folder changed unless the reopened listing is
  exactly the previous listing plus the entries Files itself created (`files_core::fs::same_after_own_creates`).
  Your interleaving now reports the change; the host leg replays it and fails without the fix. Say whether any
  interleaving still binds a replaced folder silently.
- [ ] **Arthur's replies** for the `files` intent come from the catalog (`ArthurFilesOpened`,
  `ArthurFilesRefused`), English and Spanish, and the stray-literal scan now covers that file and counts byte
  strings.
- [ ] **The body:** "64-byte request and 56-byte reply"; the files-core heading corrected; the broker's comment
  names each step's deadline.
- [ ] **The copy leg** compares the copied bytes and the source's with the fixture.
- [ ] Nothing weakened.

**RETURN:** `Plans/RETURN-2026-12-05-pr155-round3-chad.md` on `codex/pr155-round3-chad`.

## Section 495: Janus, the security re-read
**MODEL** Daybreak Blue, **EFFORT** medium. Your last RETURN: `Plans/RETURN-2026-12-05-pr155-security-recheck-janus.md`.
Start it with one line saying this is the security read for #155.
1. **Reserved names:** files-core refuses `.arthur` and `.system`, case-folded as FAT folds, for create and rename,
   with the message row. Try the forms that might slip past (a trailing dot or space, mixed case, a name that
   folds to it).
2. **U+2028 and U+2029** are refused by `open_with_name_ok`, and `libneo::log_escape` writes every name in the
   editor's and Files' log lines as printable ASCII. Say whether any other log line still takes the raw name.
3. Nothing weakened.

**RETURN:** `Plans/RETURN-2026-12-05-pr155-round3-security-janus.md` on `codex/pr155-round3-security-janus`.

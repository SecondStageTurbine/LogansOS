<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 504: Janus, #155, the one-change security re-check (2026-12-05)

**MODEL** Daybreak Blue, **EFFORT** medium. Your last RETURN: `Plans/RETURN-2026-12-05-pr155-round3-security-janus.md`.
Start the RETURN with one line saying this is the security read for #155.

- **Head:** `e70d9fe9` on `claude/f1b-files-app`. The one change since `86d09cc9`: Files' view log (the location,
  the rows, the footer, the message, the rename field and the delete dialog) goes through
  `neo-files::log::view_lines`, which escapes every part that can hold a name with `log_escape`, now in its own pure
  module (`userland/libneo/src/log_escape.rs`). Its full tier is running; the PM checks it before landing.

Items, each PASS or FAIL with the `file:line`, and a concrete input for any fail:
1. Every Files log line that can carry a name escapes it: your U+2028 and U+2029 rows, the rename field and the
   delete dialog. The KAT `the_view_log_escapes_every_name` drives them.
2. Nothing else in Files, the editor or the broker writes a name to a log line raw. Name any line left.
3. ASCII names log byte for byte as before, so no scenario's expectation changed silently.
4. Nothing weakened.

**RETURN:** `Plans/RETURN-2026-12-05-pr155-round4-janus.md` on `codex/pr155-round4-janus`
(`git fetch origin && git checkout -B codex/pr155-round4-janus origin/main`).

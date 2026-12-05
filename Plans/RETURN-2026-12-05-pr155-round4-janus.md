This is the security read for #155.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #155 round-4 one-change security re-check (Janus)

Reviewed head `e70d9fe9` (`claude/f1b-files-app`), the one change since `86d09cc9`.

## 1. PASS — every Files view-log field that can carry a name is escaped

`view_lines` sends the location, rendered rows, footer, message, rename field, and delete-dialog name through the
same escaped branch in `userland/neo-files/src/log.rs:35-75`; that branch calls `log_escape` at
`userland/neo-files/src/log.rs:17-27`. The worker no longer constructs those records itself: it consumes only
`view_lines` at `userland/neo-worker/src/files_app.rs:364-386`.

The KAT supplies `a\u{2028}FILES message=|x|` and `b\u{2029}.txt`, checks that every produced byte is printable
ASCII, checks both UTF-8 separator sequences become `\xe2\x80\xa8` / `\xe2\x80\xa9`, and rejects the forged
message line at `userland/neo-files/src/tests.rs:518-552`. It then opens rename and delete and applies the same
printable-line check at `userland/neo-files/src/tests.rs:553-565`.

## 2. PASS — no other Files, editor, or broker name log remains raw

Files' separate open-with record still escapes `name` at `userland/neo-worker/src/files_app.rs:413-420`. The
editor's only name record still escapes its received note at `userland/neo-worker/src/editor_app.rs:446-475`.
The broker escapes the received name before validation at `userland/neo-init/src/desktop_session.rs:5127-5149`,
using the byte escaper at `userland/neo-init/src/desktop_session.rs:5280-5298`. The other dynamic records in those
three components carry counters, hashes, status/error values, editor document text, or fixed seed names—not an
unescaped file name. No raw name-bearing log line remains.

## 3. FAIL — not every legal ASCII name logs byte for byte as before

`log_escape` deliberately rewrites ASCII backslash to `\x5c` at `userland/libneo/src/log_escape.rs:12-24`, but
Files permits backslash: its name check rejects `/` and controls, not `\`, at
`userland/files-core/src/name.rs:48-64`. Before this change, the view logger concatenated rendered rows and dialog
fields raw; the new builder applies that escaper to them at `userland/neo-files/src/log.rs:41-47,63-73`.

Concrete input: a regular file named `a\b.txt`. Before `e70d9fe9`, its row and rename/delete dialog logged
`a\b.txt`; at `e70d9fe9` they log `a\x5cb.txt`. Thus this printable-ASCII scenario expectation changes unless
the compatibility claim is narrowed to ASCII names without backslash (or the expected escaped representation is
explicitly updated and pinned).

## 4. PASS — nothing security-relevant was weakened

The change centralizes the previously reviewed escaper without relaxing it: printable ASCII other than backslash
is copied, and every other byte is rendered as `\xNN` in `userland/libneo/src/log_escape.rs:12-24`.
`atrium_launch` only re-exports that function at `userland/libneo/src/atrium_launch.rs:457-459`; the open-with
name admission and broker validation path are unchanged. The failure above is compatibility wording/coverage,
not a weakening of the separator-injection defense.

Verification at `e70d9fe9`: `cargo test -p neo-files -p atrium-logic-tests` passed all 11 and 171 tests,
respectively, including `the_view_log_escapes_every_name`.

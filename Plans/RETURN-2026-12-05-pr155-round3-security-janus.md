This is the security read for #155.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #155 round-3 security re-read (Janus)

Reviewed head `86d09cc9` (`claude/f1b-files-app`), scoped to the two findings in my round-2 RETURN.

## 1. PASS — reserved names are refused on every Files-controlled naming route

`files-core` defines exactly `.arthur` and `.system` as reserved and compares both sides with the FAT driver's
character-by-character Unicode-uppercase fold in `userland/files-core/src/name.rs:30-46`; the FAT driver uses the
same fold in `kernel/src/fs/fat.rs:313-319`. `name::check` maps such a match to `NameError::Reserved` in
`userland/files-core/src/name.rs:48-64`. Rename calls that check before reaching `rename_at` in
`userland/files-core/src/files.rs:511-529`; create-by-number routes (new folder and paste) use `numbered`, which
admits only a name that passes the same check, in `userland/files-core/src/name.rs:80-98` and
`userland/files-core/src/files.rs:492-508,612-633`.

The adversarial forms behave correctly. `.ARTHUR`, `.Arthur`, `.SYSTEM`, and `.sYsTeM` are refused by the KAT in
`userland/files-core/src/tests.rs:534-542`; any string that FAT's fold equates to a reserved row is refused by the
identical `flat_map(char::to_uppercase)` comparison. `.arthur.` and `.arthur ` are allowed, but they do not slip
into `.arthur`: path normalization preserves the trailing byte in `kernel/src/fs/mod.rs:2464-2486`, and FAT's
lookup compares the complete folded strings in `kernel/src/fs/fat.rs:298-319`. They are distinct entries, as the
near-name KAT also pins for `.arthur ` in `userland/files-core/src/tests.rs:543-554`.

The refusal has its own message mapping in `userland/files-core/src/files.rs:131-140`, and the English and Spanish
catalog row is `userland/i18n-core/src/lib.rs:576-585` (`That name is reserved.` / `Ese nombre está reservado.`).

## 2. FAIL — open-with is closed, but other Files log lines still take raw names

The requested separator fix itself is correct. `open_with_name_ok` explicitly refuses U+2028 and U+2029 in
`userland/libneo/src/atrium_launch.rs:441-455`, and the KAT exercises both in
`tools/atrium-logic-tests/src/lib.rs:1877-1915`. `log_escape` emits printable ASCII or `\\xNN` for every input byte
in `userland/libneo/src/atrium_launch.rs:457-476`, with separator/Unicode oracles in
`tools/atrium-logic-tests/src/lib.rs:1918-1947`. The editor's `EDIT ready name=` line calls it in
`userland/neo-worker/src/editor_app.rs:446-450`, Files' `FILES open-with name=` line calls it in
`userland/neo-worker/src/files_app.rs:439-446`, and the broker escapes its ask line before validating the name in
`userland/neo-init/src/desktop_session.rs:5137-5149`.

The exhaustive claim is still false: Files' general view logger constructs the location, rendered rows, rename
field, and delete-dialog name directly from `as_bytes()` and sends those vectors to `log` in
`userland/neo-worker/src/files_app.rs:361-409`. A row preserves the raw filename in
`userland/files-core/src/view.rs:110-128` and `userland/neo-files/src/paint.rs:203-221`; no `log_escape` lies on
that path.

Concrete input: place a regular file named `notes\u{2028}FILES forged.txt` in `/neofs/Documents` and launch Files.
The name is valid NeoFS input, but the `FILES row=...` record embeds the UTF-8 U+2028 bytes verbatim and can be
interpreted as a second line. Selecting F2 or Delete also puts the same raw name into the dialog log at
`userland/neo-worker/src/files_app.rs:391-397`. U+2029 has the same result. The open-with broker now refuses either
name before launch, so the editor line is safe; the remaining injection is in Files itself.

## 3. PASS — nothing else in the reviewed security path was weakened

The fix range adds the reserved-name rule, separator refusal, shared escaping, and unrelated stale-folder/copy
oracles; it does not relax the broker. Files remains rooted at `/neofs/Documents` in
`userland/libneo/src/atrium_launch.rs:357-377`. The manifest judge still accepts only a nonzero subset of the
editor's rights in `userland/libneo/src/atrium_launch.rs:381-405`, and the received handle still must be file-kind,
answer `ENOTDIR` to the directory probe, and carry exactly the asked semantic rights in
`userland/libneo/src/atrium_launch.rs:417-439`. The broker continues to apply those checks and discard a mismatch
in `userland/neo-init/src/desktop_session.rs:5160-5209`.

Verification at `86d09cc9`: `cargo test -p files-core -p atrium-logic-tests` passed all 48 and 171 tests,
respectively. The failure above is an uncovered caller of the otherwise-correct escaping helper.

This is the security read for #155.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #155 security re-check (Janus)

Reviewed head `68bf337c` (`claude/f1b-files-app`).

## 1. PASS — a directory, scope, or stale handle cannot pass; the editor gets one file

The broker receives one grant under a `USE | GRANT` plus judged-rights ceiling, probes it with
`sys_readdir`, requires file kind, `ENOTDIR`, the exact semantic rights (apart from mapped meta mirrors), and
`GRANT`, and closes a mismatch in `userland/neo-init/src/desktop_session.rs:5039-5090`. The kernel path is the
claimed discriminator: `sys_readdir_impl` calls `OpenFile::readdir_one` in
`kernel/src/arch/x86_64/syscall.rs:7517-7524`; `readdir_one` checks current generation first, inode kind second,
and `READDIR` rights third in `kernel/src/fs/mod.rs:742-758`. Thus a stale handle returns `ESTALE`, a current
directory/scope returns a listing or `EACCES`, and only a current non-directory returns `ENOTDIR`.

The accepted handle is the single value stored in `Taken` and passed into the editor launch
(`userland/neo-init/src/desktop_session.rs:4994-5002,5097-5102`). The editor is spawned without a directory cap
and is lent that one handle only in `userland/neo-init/src/desktop_session.rs:3811-3827,3851-3901`; its receive
side accepts one lend only while `file.is_none()` in `userland/neo-worker/src/editor_app.rs:258-267`.

The stated residual is real and limited: a NeoFS model inode also answers `ENOTDIR`, but its available rights
are exactly `READ` in `kernel/src/fs/neofs/inode.rs:2010-2024`. It can therefore pass only a read-only ask, not a
write or read-write ask. That is the accepted read-only model-file residual.

## 2. FAIL — the scope is fixed, but the reserved names are still accepted

The private trees themselves are outside Files' reach. `FILES_ROOT` is `/neofs/Documents` in
`userland/libneo/src/atrium_launch.rs:357-377`, and the WM passes only that scope in
`userland/neo-init/src/desktop_session.rs:3912-3942`. Root-form opens require a held scope containing the
normalized path and otherwise return `EPERM` in `kernel/src/sched/process.rs:1395-1431`; the component-bound
comparison is in `kernel/src/fs/mod.rs:2451-2462`. Consequently `/neofs/.arthur/...` and
`/neofs/.system/...` cannot be opened by Files.

The PM's companion ruling that Files refuses the reserved names `.arthur` and `.system` is not implemented.
`name::check` rejects empty, long, slash/control, `.` and `..`, but accepts every other value in
`userland/files-core/src/name.rs:10-40`; both folder creation and rename rely on that check in
`userland/files-core/src/files.rs:500-507,510-527`. The existing tests even establish the general leading-dot
policy by accepting `.hidden` in `userland/files-core/src/tests.rs:515-531`, with no reserved-name exception.

Concrete input: in `/neofs/Documents`, choose **New Folder**, enter `.arthur`, and confirm (or rename a file to
`.system`). `name::check` returns `Ok(())` and Files sends the create/rename to the volume instead of refusing
the reserved name.

## 3. FAIL — one accepted Unicode name can still split the editor's log

Files escapes every non-printable-ASCII byte in its open-with log in
`userland/neo-worker/src/files_app.rs:439-458`, and the broker does the same before validation in
`userland/neo-init/src/desktop_session.rs:5015-5028,5159-5177`. The broker refuses Unicode control and selected
bidirectional-format characters in `userland/libneo/src/atrium_launch.rs:441-452`.

That predicate does not refuse Unicode line separator U+2028 or paragraph separator U+2029: neither is a Rust
`char::is_control()` character and neither is in the explicit bidi ranges. After acceptance, the editor reads
the name note and appends the name bytes verbatim to `EDIT ready name=` in
`userland/neo-worker/src/editor_app.rs:428-460`, then writes the bytes directly in
`userland/neo-worker/src/editor_app.rs:695-697`. Therefore the name is neither escaped nor refused in every log
line.

Concrete input: create/open-with a regular file named `notes\u{2028}EDIT forged.txt`. Files and the broker escape
it, but `open_with_name_ok` accepts it and the editor emits the U+2028 byte sequence verbatim inside its log
record. U+2029 is the same case.

## 4. PASS — the judge's tests cover every rights bit and unknown modules

The judge admits only a nonzero subset of the editor's `READ | WRITE` manifest and rejects every other module in
`userland/libneo/src/atrium_launch.rs:381-405`. The KAT covers `READ`, `WRITE`, both, zero, and each individual
bit 2 through 31 (alone and combined with allowed bits) in
`tools/atrium-logic-tests/src/lib.rs:1775-1803`. It then refuses every non-editor module in 0 through 63 across
representative rights, and explicitly checks unknown 31 and `u32::MAX`, in
`tools/atrium-logic-tests/src/lib.rs:1804-1835`.

The received-rights check masks only mapped meta-mirror bits 24-25; bit 26 and real excess rights remain refused
in `userland/libneo/src/atrium_launch.rs:408-439` and
`tools/atrium-logic-tests/src/lib.rs:1862-1874`.

## 5. PASS — nothing else weakened

The earlier security properties remain enforced. Only the live Files client-table slot reaches the broker; all
other slots receive `CapRequired` in `userland/neo-init/src/desktop_session.rs:4352-4370`. The request/grant
exchange remains deadline-bounded and closes a rejected received handle in
`userland/neo-init/src/desktop_session.rs:5004-5090`; editor spawn/lend cleanup remains in
`userland/neo-init/src/desktop_session.rs:3790-3808,3837-3840,3895-3901`. The test hooks remain separately gated
by `files-stale-test` and `files-open-with-refusal-test` in `userland/neo-init/Cargo.toml:130` and
`userland/neo-worker/Cargo.toml:101`.

Verification: `cargo test -p atrium-logic-tests` at `68bf337c` passed all 170 tests. The two failures above are
missing cases, not failures of an existing KAT.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
This security read stood in for Muse.

# RETURN: PR #155 F1b security read (Janus standing in for Muse)

Reviewed head `c0f7c107` (`claude/f1b-files-app`).

## 1. PASS — only Files' client-table slot may ask

The WM assigns Files module 9 to client-table slot 5 in
`userland/neo-init/src/desktop_session.rs:3623-3644`. Dispatch is by the slot being serviced: an
`OpenWith` request reaches the broker only when that loop's `index` equals Files' `index_of`, in
`userland/neo-init/src/desktop_session.rs:4187-4195,4242-4255`. It does not trust the request's
sender-written `Identity`. The catch-all `OpenWith` arm for every other slot returns
`ProtocolError::CapRequired.status()` in `userland/neo-init/src/desktop_session.rs:4256-4260`, and that status is
7 in `userland/libneo/src/atrium_protocol.rs:193-218`.

## 2. FAIL — the judge is correct, but the advertised per-bit truth table is incomplete

`accepts_files` names only `MODULE_EDITOR` in `userland/libneo/src/atrium_launch.rs:296-301`.
`judge_open_with` therefore returns 40 for every non-file-taking/unknown module and 41 for zero or any bit
outside the editor manifest's `READ | WRITE`, in `userland/libneo/src/atrium_launch.rs:370-394`. The tests do
include reachable unknown module 31 and refuse it in `tools/atrium-logic-tests/src/lib.rs:1746-1763`.

The test is not a truth table covering each right bit, however. It proves valid `0b01` and `0b11`, then tests
`0b100`, `0b111`, `0b1011`, `0xff`, and `0x100` in
`tools/atrium-logic-tests/src/lib.rs:1733-1745`. It omits the valid write-only input `0b10`, does not isolate
bit 3, and groups bits 4-7 into `0xff`; a regression that admitted one of bits 4-7 could still leave the
`0xff` case rejected because another forbidden bit remains.

Concrete missing inputs: `judge_open_with(MODULE_EDITOR, 0b10)` should be `Ok(0b10)`, and each of
`0b1000`, `0b1_0000`, `0b10_0000`, `0b100_0000`, and `0b1000_0000` should independently return status 41.

## 3. FAIL — the ceiling attenuates rights, but a directory/scope passes as the promised regular file

The positive rights bound is real. The broker receives with `USE | GRANT` plus only the judged semantic bits
in `userland/neo-init/src/desktop_session.rs:4924-4929`; the kernel intersects source, offer, and receive ceiling
in `kernel/src/sched/process.rs:4099-4107`, and `with_cap` intersects the source file-right bits with that result
in `kernel/src/sched/process.rs:1273-1291`. `granted_matches` rejects every bit other than the exact asked bits
and 24-26 in `userland/libneo/src/atrium_launch.rs:397-410`. Thus MOUNT (27), EXECUTE (4), MMAP (5), and any
other unmasked real bit do not arrive as extra authority and fail the exact check if reported.

The masked kernel bits are `GRANT_RESERVED` 24, `DERIVE_RESERVED` 25, and `RETYPE_RESERVED` 26 in
`kernel/src/fs/mod.rs:61-73`. The active file-cap mapping encodes/decodes GRANT and DERIVE only; RETYPE is not
mapped at all, in `kernel/src/sched/file_cap_logic.rs:139-151,161-190`. This receive ceiling excludes DERIVE,
and the kernel attenuation prevents a sender from using any of 24-26 to smuggle semantic file authority.

The kind check is insufficient. `SYS_HANDLE_INFO` reports both regular files and directories as the same generic
`HandleKind::File` (`kernel/src/sched/process.rs:1201-1207,1244-1257`), and the broker passes only that boolean to
`granted_matches` in `userland/neo-init/src/desktop_session.rs:4937-4944`. Attenuation preserves the underlying
`OpenFile`, including its directory scope, while changing only its rights
(`kernel/src/sched/process.rs:1273-1291`). A handle to a different regular file with the same rights likewise
passes; the broker performs no object/name binding.

Concrete input: from Files' slot, ask for editor rights `0b11`, send name `notes.txt`, then grant Files' root
scope `/neofs` with offered `USE | GRANT`, `READ | WRITE`. The receive ceiling turns its reported rights into
`0x0100_0003`; the current `granted_matches(true, 0x0100_0003, 3)` accepts exactly that case, as pinned at
`tools/atrium-logic-tests/src/lib.rs:1765-1775`. A directory or scope must instead be refused as status 42.

## 4. FAIL — the name is not path authority, but control characters are logged unescaped

The name cannot be long enough to overrun the WM: the decoder limits it to 47 bytes in
`userland/libneo/src/atrium_protocol.rs:849-867`, and the broker receives into fixed 47/48-byte arrays and checks
the exact byte count and UTF-8 in `userland/neo-init/src/desktop_session.rs:4897-4905`. It is used only for the
editor's bounded title note (`userland/neo-init/src/desktop_session.rs:4982-4992`); there is no lookup or open by
that string.

But the broker writes the bytes verbatim into its log in
`userland/neo-init/src/desktop_session.rs:4906-4914`; `Line::s` copies them without escaping and `emit` writes
them directly in `userland/neo-init/src/desktop_session.rs:5428-5468`. UTF-8 validation admits control
characters. NeoFS itself also permits every UTF-8 control other than NUL in
`kernel/src/fs/neofs/dir_ops_logic.rs:43-60`, so this is not limited to a fabricated protocol peer.

Concrete input: send `name_len = 1`, then the name byte `b'\n'`, module editor, rights `0b11`, and a valid file
grant. It inserts a newline into the WM log (and forwards the control character into the title) rather than
being refused or escaped.

## 5. FAIL — the normal editor has no ambient directory, but item 3 lets it receive one and reach siblings

The intended spawn is narrow: `spawn_editor` uses plain `sys_spawn`, passing only its session and optional
read-only name note, in `userland/neo-init/src/desktop_session.rs:3807-3823`. The editor otherwise receives one
lent handle (`userland/neo-worker/src/editor_app.rs:258-267`) and its own root-form-open probe is expected to be
refused (`userland/neo-worker/src/editor_app.rs:475-495`). Files' normal path grants its selected file and closes
its own copy in `userland/neo-worker/src/files_app.rs:395-424,431-475`; it does not normally pass its directory.

That does not survive the broker flaw above. A granted directory scope remains a scope even after its rights are
narrowed. The kernel authorizes a root-form open when any held scope contains the path and its rights cover the
requested file rights in `kernel/src/sched/process.rs:1395-1431`; it does not require the attenuated scope still
to carry LOOKUP. Therefore the editor can open a sibling by path after receiving the disguised `/neofs` scope.

Concrete input: use the directory grant from item 3 but name it `bait.txt`. Once the editor receives it, its
built-in `sys_open("/neofs/notes.txt", ..., READ)` at `userland/neo-worker/src/editor_app.rs:479-495` succeeds.
The editor has received a directory and acquired a sibling file, violating both claims in this item.

## 6. FAIL — `/neofs` includes both private trees; `.arthur` is neither kernel-refused nor hidden by Files

Files is spawned with a scope on all of `/neofs`, with READ, WRITE, LOOKUP, and READDIR, in
`userland/libneo/src/atrium_launch.rs:357-368` and `userland/neo-init/src/desktop_session.rs:3906-3941`. That scope
contains `/neofs/.system/` and `/neofs/.arthur/` by the kernel's component-bound scope rule in
`kernel/src/fs/mod.rs:2181-2192`.

`.system` has a kernel boundary: root-form opens and directory-handle operations construct the path and require
the non-delegable SystemStore cap in `kernel/src/arch/x86_64/syscall.rs:7946-7966,10178-10190`. Files does not
receive that cap. The directory name is still visible through `readdir`, which has no SystemStore filter
(`kernel/src/arch/x86_64/syscall.rs:7502-7539`); Files then calls `stat_at` on every listed name and treats an
`EPERM` as failure of the whole listing in `userland/files-core/src/files.rs:289-315`.

There is no corresponding kernel gate for `.arthur`, and Files does not hide it. Its adapter appends every UTF-8
dirent in `userland/neo-worker/src/files_app.rs:624-643`, while `files-core` turns every entry into a row without
a dot-name filter in `userland/files-core/src/files.rs:305-323`. Its name policy expressly accepts leading-dot
names (`userland/files-core/src/name.rs:26-40,56-74`).

Concrete input: place `/neofs/.arthur/memory/secret.txt` on the volume. Files lists `.arthur`, permits entering
it, and can rename/delete/copy beneath it. If `/neofs/.system` is present, its root listing instead reaches
`stat_at(".system")`, gets `EPERM`, and clears the entire listing rather than hiding only that entry.

## 7. PASS — failures close what was taken, and the peer cannot park the WM indefinitely

One `Link::within(DISCARD_NS)` is used for the name, ready byte, and grant in
`userland/neo-init/src/desktop_session.rs:4894-4929`. `Link::retry` uses only try syscalls and stops at its
monotonic deadline in `userland/neo-init/src/desktop_session.rs:1444-1466`; the grant receive is the same bounded
retry in `userland/neo-init/src/desktop_session.rs:1496-1509`. Invalid module/rights and an already-running
editor are refused before any grant is requested (`userland/neo-init/src/desktop_session.rs:4915-4922`). A
received handle that fails validation is closed at `userland/neo-init/src/desktop_session.rs:4937-4956`.

After acceptance, spawn/handshake failure closes the prepared file and note in
`userland/neo-init/src/desktop_session.rs:4097-4149`; a lend is try-only, bounded by `DISCARD_NS`, and closes the
WM copy whether it succeeds or fails in `userland/neo-init/src/desktop_session.rs:3840-3903`. The outer launch
also closes both atomics on every return path in `userland/neo-init/src/desktop_session.rs:4999-5018`. A final
reply uses nonblocking `sys_try_send` and the existing owed-reply timeout rather than parking the WM
(`userland/neo-init/src/desktop_session.rs:4197-4208,4289-4296`).

## 8. PASS — the two refusal/stale hooks are scenario-only and absent from the product image

The feature declarations label and isolate `files-stale-test` in `userland/neo-init/Cargo.toml:124-130` and
`files-open-with-refusal-test` in `userland/neo-worker/Cargo.toml:98-101`. Xtask enables them only for the two
Files scenarios in `tools/xtask/src/main.rs:9654-9657,9826-9831`. The product userland is built through
`desktop-with-model` (`tools/xtask/src/main.rs:11659-11664`), whose init feature list contains neither test hook
(`tools/xtask/src/main.rs:9545-9571`) and whose worker is only `desktop-lens`
(`tools/xtask/src/main.rs:9840-9861`).

## Observations for a second reviewer

- The regular-file/type check needs kernel-observable inode kind, or a broker operation that proves regular-file
  behavior without consuming authority. Checking generic `HandleKind::File` cannot distinguish files from
  directory scopes, and checking rights after the receive ceiling has already attenuated them cannot reveal the
  source was broader.
- Masking RETYPE bit 26 is harmless today because the kernel cap mapping cannot transfer it, but it is a latent
  future-authority bypass if RETYPE becomes active. Tie the mask to the kernel's actually mapped meta mirrors or
  reject bit 26 until it has defined semantics.
- The name and handle intentionally are not bound: a different regular file with the judged rights is accepted
  under any valid display name. That is safe only while Files itself is trusted to preserve the owner's selected
  object; the slot check authenticates the process, not the relationship between its two messages.
- Add host discriminators for (a) a directory/scope grant, (b) each individual rights bit and write-only, (c) a
  mismatched display name/object, and (d) newline/tab/bidi controls in the name. The current grant KAT explicitly
  blesses the rights shape a narrowed directory scope reports.

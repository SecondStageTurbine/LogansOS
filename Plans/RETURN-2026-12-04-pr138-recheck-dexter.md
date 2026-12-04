<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 464, #138 OT-125 A0a narrow re-check (Dexter)

Reviewed head: `claude/ot125-a0a-actions-image-a` at
`33d916fa346761a0bc797ed3bb533b18ef5dfe70` (`33d916fa`).
Fix range: `d3165b0b..33d916fa` (four commits, 11 files, +646/−111). Base: `36110fa5`.
Dispatch: `Plans/DISPATCH-2026-12-04-relays-464-466-pr138-recheck-pr154.md`, Section 464.
Reviewer: Dexter (DeepSeek). This is a review only: no file on the PR branch was changed.
Worktree: `/home/logans/workers/dexter` (this RETURN's branch). The PR head was read in a detached
review worktree, `/tmp/pr138-recheck`, created from that tree; nothing from it was committed.

**Gate evidence checked.** CI run
[`47347218090`](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47347218090) is on exactly
`33d916fa346761a0bc797ed3bb533b18ef5dfe70`, `conclusion: success`: all four QEMU shards (1/4–4/4),
`Host Tests, Format & Lint`, `Build Checks (product build, feature clippy, SPDX, identity)`, the product
kernel boot, the RNG seed boot and the decoder fuzz all succeeded; `Batch report` is skipped on a plain PR
run. Locally at the head: `cargo test -p picker-core` = 19 passed, 0 failed;
`cargo test -p xtask product_image_pairs_arthur_actions` = 1 passed.

## Verdict

| Item | Status |
|---|---|
| F1 — no dot-leading component reaches a listing or a lend | **PASS** |
| F2 — `APK1` refuses `..`, `.`, relative and outside paths; encode bounded | **PASS** |
| F3 — a failed or short undo-copy read refuses the write; no empty/partial copy | **PASS** (with new N1 below) |
| F4 — image A ships without "whenever"; the pairing test asserts it | **PASS** |
| O1 — an undo while a cap is out | **PASS** |
| O2 — a failed used-marker write | **PASS** |
| O4, O6, O7, O8 — the seat's calls | **PASS**; no call leaves a defect in this image |
| The stack change — `serve()` buffers and the undo chunk on the heap | **PASS** (bounded, no unwrap) |
| Nothing weakened in the fix range | **PASS for tests/guards and the four fixes**; one new boundary defect, N1 |

The four relay-458 findings are fixed. I found one new, fail-closed boundary defect (N1) in the same
read-back path, and one lock-path gap outside this section's checklist (N2, for the Section 465 reviewer).

## Checklist

### F1 — PASS: a dot-leading component is refused everywhere.

- `picker_core::valid_path` refuses a component that starts with `.` **at any position**, not only a first
  `.system`: `userland/picker-core/src/lib.rs:145-158`, the component test at `:155-157`. `split_suggestion`
  now calls it before splitting (`:170-177`), and `shown_name` still drops a leading-dot listing entry
  (`:179-188`).
- The WM delegates its path check to the same function: `userland/neo-init/src/desktop_session/permission.rs:291-293`.
  A hidden suggestion is refused at `:546-550`, before `ask`; `ask` splits only a validated suggestion
  (`:930-936`); the picked path is checked again at `:614-619`; the listing uses that validated folder
  (`:876-908`).
- Host tests cover both the suggestion and the pick:
  `valid_path_refuses_every_hidden_component`, `userland/picker-core/src/tests.rs:301-334`;
  `a_hidden_suggestion_opens_no_picker_folder`, `:336-347`;
  `hidden_and_unusable_entries_are_never_shown`, `:108-121`.
  **Concrete inputs now refused:** `/neofs/.arthur/memory/fact.mem` (`valid_path` false, `split_suggestion`
  `None`, no listing), `/neofs/.arthur/`, `/neofs/docs/.private/secret.txt`, `/neofs/docs/.hidden`.
  The old relay-458 input `split_suggestion("/neofs/.arthur/fact")` now returns `None`.
  **A pick under a hidden folder cannot be built:** the picker's folder is the suggestion's folder, and the
  only entry names it can add are from `shown_name`, which rejects a leading dot.

### F2 — PASS: the decoder refuses every path class the WM would not lend, and encode is bounded.

- `Outcome::encode` refuses a picked path that `valid_path` refuses, before writing:
  `userland/picker-core/src/lib.rs:355-360`; it writes the path only after that (`:361-374`). The path length
  is therefore at most `PATH_MAX` 255 (`:114`), so the `u16` length cannot produce a record the decoder
  refuses.
- `decode` checks short, magic, version, mode, outcome, standing, reserved and the exact length
  (`:379-401`), then validates the path with the same `valid_path` (`:403-412`). `..`, `.`, a relative path,
  a path outside `/neofs/`, a hidden component, a non-ASCII path and a path over 255 all return
  `DecodeError::Path` or `DecodeError::Length`.
- The hand-laid negative vectors are independent of the encoder:
  `PICKED_DOTDOT` (`tests.rs:260-262`, the relay-458 14-byte `..` record) and `PICKED_HIDDEN`
  (`:264-269`, `/neofs/.arthur/memory/fact.mem`). `apk1_refuses_paths_the_wm_would_never_lend`
  (`:271-299`) checks both the hand-laid records and ten paths (including `..`, `../x`, `relative.txt`,
  `/etc/passwd`, `/neofs/../.system/x`, `/neofs/a/../b`, `/neofs/./a`, `/neofs/`) in both directions:
  `encode` returns `Err(Path)` and a hand-built record returns `Err(Path)`.
- **Concrete input:** `41 50 4b 31 01 00 01 00 00 00 02 00 2e 2e` now returns `Err(DecodeError::Path)`, not
  `Ok((Mode::Open, Outcome::Picked { path: "..", .. }))`.

### F3 — PASS for the failed/short read; the write is refused and no empty/partial copy is saved.

- `picker_core::undo::read_all` treats any negative read as `ReadError::Failed(n)`, never end-of-file:
  `userland/picker-core/src/undo.rs:65-87`, the negative branch at `:75-77`. It loops on a positive short
  read, so a partial-then-failed read is caught rather than returned.
- `keep_for_undo` reads through `read_checked(path, DATA_MAX)`: `permission.rs:187-198`;
  `read_checked` returns `Err` on any failed read and on a file over `max` (`:300-312`). On failure
  `keep_for_undo` returns false **before** `write_undo`, so no empty or partial `AUN1` is written.
- `serve` refuses the write with `REASON_NO_UNDO` when the copy cannot be kept or armed:
  `permission.rs:628-633` and `:673-678`.
- `the_undo_copy_is_refused_on_any_failed_read` (`tests.rs:349-393`) covers a first-read failure, a
  partial-read-then-failure, a whole file, a genuinely empty file and the over-cap case. I verified the
  "fails without the fix" claim with a temporary local edit: making `read_all` return `Ok` on a negative
  read (the old `read_small_up_to` shape) makes `first_fails` return `Ok([])` and the test fails; the edit
  was reverted (`git status` clean). **Concrete input:** a file whose first `sys_read` returns `-5` now
  gives `Err(Failed(-5))`, `keep_for_undo` false, `STATUS_PERMISSION_PATH` with `REFUSED`/`REASON_NO_UNDO`;
  the old code wrote an `AUN1` with `data_len = 0` and lent the write.
- Caveat, below: reading a saved record back has the new N1 boundary bug.

### F4 — PASS: image A ships with "whenever" unavailable, and nothing writes a standing grant with it off.

- `STANDING` is `cfg!(feature = "arthur-actions-standing")`: `permission.rs:329-330`. With it off,
  `recorded()` returns false before reading the record (`:338-343`), and `ask` removes the standing row
  with `Picker::without_standing` (`:944-947`). The picker's `ToggleStanding` is a no-op when
  `standing_offered` is false (`userland/picker-core/src/lib.rs:267-272`), so a forged toggle cannot set
  `standing`.
- The only `record()` call is the `Choice::Always` branch (`permission.rs:648`), and `Choice::Always` can
  only come from `from_record` (`:578-581`, false when `STANDING` is off) or a picker outcome with
  `standing == true` (`:1013-1033`, impossible with `without_standing`). So with the feature off there is
  no path to a standing grant.
- Image A's WM list is `tools/xtask/src/main.rs:9448-9450`: `arthur-actions`, `arthur-action-log`,
  `arthur-actions-write`, **no** `arthur-actions-standing`. The feature is defined in
  `userland/neo-init/Cargo.toml:319`; the boot test turns it on through `arthur-actions-test`
  (`Cargo.toml:331`), so standing is still exercised where it is safe.
- The pairing test asserts the absence: `tools/xtask/src/main.rs:30545-30547`
  (`assert!(!init.contains("\"arthur-actions-standing\""))`). It passes locally.

### O1 — PASS: an undo while a cap is out revokes the cap first.

`serve`'s `PERMISSION_UNDO` branch calls `session.revoke_lent()` before the read-only, lock and undo
handling: `permission.rs:530-533`. That logs the outstanding action as done unreported and drops the cap,
matching the other request paths (`:565-566`). No undo runs with a previous cap still live.

### O2 — PASS: a failed used-marker write is not ignored.

`undo` writes the `Used` record first and refuses on failure: `permission.rs:242-256` logs
`refused reason=mark`, notes `REFUSED`/`REASON_NO_UNDO`, and returns `STATUS_PERMISSION_PATH`; the copy is
not restored, and a later undo still sees an armed copy. A restore failure re-arms the copy and logs the
refusal (`:262-267`). The normal path marks used, logs `Undone`, restores, then logs `undone`
(`:257-269`).

### O4 — PASS (the seat's call leaves no defect in this image).

The root is still not pickable: `valid_path` rejects `/neofs/` (`lib.rs:145-158`, the `!rest.is_empty()`
at `:150`), `split_suggestion` returns `None`, and `ask` denies (`permission.rs:930-936`). That is the
pre-existing behaviour, and it is a refusal, not a lend of the volume. Subfolders work. The seat's call
("not changed; A0b can add it as an explicit row") leaves a documented limitation, not a hole.

### O6 — PASS: the read-only switch is now a host-tested function the WM calls.

`picker_core::refused_before_picker` (`lib.rs:160-165`) is exactly the old rule — with writes off, action 3
(write) and action 4 (undo) are refused. The WM calls it before the picker for both the undo branch
(`permission.rs:534`) and the normal branch (`:551`), replacing the old `cfg!` checks in place. The host
test `the_read_only_switch_refuses_writes_and_undo_before_any_picker` (`tests.rs:410-418`) checks actions
1–4 both ways. Image A has writes on, so the switch is still not exercised in QEMU, but the rule is
host-tested and called.

### O7 — PASS: the pinning test now checks Arthur's list too.

`product_image_pairs_arthur_actions` refuses `-test` and `-control` in Arthur's list:
`tools/xtask/src/main.rs:30542-30544`, in addition to the WM list (`:30538-30539`). Arthur's product list
(`:9844-9859`) is clean. The assertion is no longer narrower than the PR body's claim.

### O8 — PASS: an unreadable record is not overwritten.

`record()` now does `let Ok(existing) = read_checked(RECORD, RECORD_MAX) else { return false; }`:
`permission.rs:359-364`. A read error (not a malformed record) means the Always is not saved; the caller
reports it as a once-grant and logs it (`:645-653`). A malformed record still parses to zero entries and is
replaced, as its comment says. The grant then lasts this action only; no grants are dropped by an I/O
error.

### The stack change — PASS: the allocations are bounded and none is unwrapped.

- `serve`'s two path buffers are heap vectors of `PERMISSION_PATH_MAX` = 255 bytes each:
  `permission.rs:474-476` and `:488-489`; the request decoder already bounds `path_len` and `intent_len`
  to 255 (`userland/libneo/src/atrium_protocol.rs:775-783`), so the slices at `:478` and `:490` are in
  bounds. The intent `String` is bounded by `intent_len` (255) (`:500-509`).
- `undo::read_all` grows the `Vec` by a 4 KiB chunk and refuses over `DATA_MAX`:
  `undo.rs:65-87`; the largest allocation before the refusal is `DATA_MAX + 4096`, and the target-file
  path is capped at `DATA_MAX`. `read_checked` and `read_undo` only wrap that (`permission.rs:300-312`,
  `:207-213`). No 4 KiB stack chunk remains.
- No `.unwrap()` in these paths. `alloc::vec!`, `Vec::resize` and `String` allocation on OOM go to
  libneo's `alloc_error_handler`, which writes an OOM line and exits 137
  (`userland/libneo/src/lib.rs:2946-2951`); that is the WM's existing policy for every `Vec`, not a new
  unwrap or a stack fault. The allocations are bounded by 255 bytes (paths) and ~16 KiB (undo data).

### Nothing weakened — PASS for tests/guards; N1 is a new defect, not a looseness.

- The fix range removes no assertion without replacing it. The only changed old assertion is
  `bad(6, 2)` → `bad(6, 3)` in `undo_record_rejects_malformed_bytes` (`tests.rs:240-242`), because 2 is now
  the valid `Pending` state; the three valid states are covered by the hand-laid test (`:202-237`).
- The scenario got stricter: pickers 12 → 13 (`login_scenarios.rs:1695-1706`), failed appends 1 → 2
  (`:1693-1697`), lock/unlock count 3 → 4 (`desktop_session/lock.rs:686`), plus the new lock-hold and
  refused-write legs and their log records (`login_scenarios.rs:269-286`, `:1597-1645`). No timeout or
  budget was changed in this range; the ISO ceiling change (`b1ddb7b7`) is the first round's, not this
  range's.
- The new N1 is a boundary bug in the read-back of `AUN1`, not a test or guard being weakened.

## New finding (in this fix range)

### N1 — Medium, fail-closed: an `AUN1` record over 16 KiB cannot be read back, so the top of the 16 KiB write range is refused.

`undo::DATA_MAX` is the **file-data** cap, 16 KiB (`userland/picker-core/src/undo.rs:30`). An `AUN1`
record is `16 + path_len + data_len` (`undo.rs:7-20`), and both `Record::encode` and `decode` allow
`data_len == DATA_MAX` (`:102-103`, `:142-147`). But `read_undo` reads the record through
`read_checked(UNDO_RECORD, HEADER_LEN + 256 + DATA_MAX)` (`permission.rs:207-213`), which calls
`read_all` — and `read_all` refuses at `data.len() > DATA_MAX` (`undo.rs:83-85`), i.e. it caps the **whole
record** at 16384, not the data at 16384. The `max` passed by `read_undo` never takes effect.

**Concrete input:** a write to a 16 KiB `/neofs/notes.txt`. `keep_for_undo` reads 16384 bytes and writes
the pending record: `16 + 16 + 16384 = 16416` bytes. `arm_undo` then calls `read_undo`; `read_all` reads
the 5th chunk (32 bytes), reaches 16416 > 16384 and returns `Err(TooLarge)`; `read_undo` returns `None`,
`arm_undo` returns false, and `serve` refuses the write with `REFUSED`/`REASON_NO_UNDO`
(`permission.rs:673-678`). The same record is unreadable by `undo`, so the copy cannot be restored. The
write is not lent, so this is fail-closed (no data loss), but the PR's contract is that only files *over*
16 KiB are refused, and the top `16 + path_len` bytes of the allowed range (32 bytes for `/neofs/notes.txt`;
24 bytes for a one-character name) are refused too.

I confirmed it with a throwaway host probe (not committed, PR branch untouched): a
`Record { state: Armed, path: "/neofs/notes.txt", data: vec![0; DATA_MAX] }` encodes to 16416 bytes,
`undo::decode` accepts it, and `undo::read_all` over those bytes returns `Err(TooLarge)`. The existing
tests do not cover a record at exactly `DATA_MAX`; `undo_record_rejects_malformed_bytes` only tests
`DATA_MAX + 1` (`tests.rs:246-253`).

**Fix:** give `read_all` a `max` parameter (or add `read_all_up_to`) and pass `DATA_MAX` for the target
file and `HEADER_LEN + PATH_MAX + DATA_MAX` for the `AUN1` record; add host tests at exactly `DATA_MAX`
and `DATA_MAX + 1`. Until then, a file at the documented 16 KiB boundary cannot be written.

## Outside this section's checklist (for the Section 465 reviewer)

### N2 — the lock revoke does not cover a lock that engages inside `recv_part` while a previous cap is out.

The new `permission::revoke_if_locked` runs at the outer session loop's top and on every pass of the
pointer inner loop (`permission.rs:733-744`; called at `userland/neo-init/src/desktop_session.rs:2079-2081`
and `:2091-2095`). But `serve` reads a new request's path and intent through `recv_part`
(`permission.rs:420-446`, `:478`, `:490`) **before** it revokes the previous cap at `:565-566`, and
`recv_part` calls `lock::service` through `Scene::pointer_tick` (`desktop_session.rs:483-497`). If Arthur
holds a cap and sends a new request whose path or intent never arrives, and the lock engages and is
unlocked inside `recv_part`, the cap is not revoked; when `serve` returns, the outer loop's
`revoke_if_locked` sees the screen already unlocked and does nothing. The scenario's stall legs do not
have a cap out when they stall (the new lock-hold probe sends DONE before the stall:
`login_scenarios.rs:295-325`), so this path is not exercised.

This is a code-read hypothesis, not a QEMU result, and it is Section 465's item 2 rather than a 464 item.
**Falsification test:** Arthur holds a cap (the existing lock-hold probe), then sends a header plus an
incomplete path; Super+L, unlock, then read through the held cap. If the read succeeds, the gap is real;
if it fails, the 465 placement is sound. The cheap fix if it is real is to call `revoke_if_locked` (or
`session.revoke_lent()`) inside `recv_part` after `lock::service`, or to revoke at the start of `serve`
before the path is read.

## What I ran

- Read every changed file at `33d916fa` from a detached worktree (`git worktree add /tmp/pr138-recheck
  33d916fa`), plus the PR body's "Review fixes" section and the seat's last comment, the design
  `docs/THINK-2026-12-04-arthur-acts.md` §A0/§A0.1, and the dispatch.
- `cargo test -p picker-core` at the head: 19 passed, 0 failed.
- `cargo test -p xtask product_image_pairs_arthur_actions`: 1 passed.
- A temporary local edit to `read_all` (negative read treated as EOF) made
  `the_undo_copy_is_refused_on_any_failed_read` fail as expected; reverted, worktree clean.
- A throwaway host probe (not committed) confirmed N1: a 16384-byte `Record` encodes to 16416 bytes,
  decodes `Ok`, and `read_all` returns `Err(TooLarge)`.
- Verified CI run `47347218090` through the GitHub API: head `33d916fa346761a0bc797ed3bb533b18ef5dfe70`,
  base `36110fa5`, `conclusion: success`, all four QEMU shards green.

**Bottom line:** F1–F4 are fixed, and O1/O2/O4/O6/O7/O8 and the heap move are handled as the PR says.
N1 is the one thing I would fix before merge: it makes the documented 16 KiB write boundary fail
(fail-closed, no data loss, but a real behaviour bug and an untested boundary). N2 is a lock-placement
question for the Section 465 read; the existing lock-hold probe does not cover it.

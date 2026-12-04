<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 458, #138 OT-125 A0a code review (Dexter)

Reviewed head: `claude/ot125-a0a-actions-image-a` at `c1333a094cfe13ab60d541e93a533aed546fef70` (`c1333a09`).
Base: `397330c6a` (the PR base). `main` has moved since; the review is at the stated head.
Dispatch: `Plans/DISPATCH-2026-12-04-relays-458-459-pr138-a0a.md`, Section 458.
Reviewer: Dexter (DeepSeek). This is a review only: no code on the PR branch was changed.

**Gate evidence checked.** CI run `47298408345` is green on exactly `c1333a09`: all four QEMU shards,
`Host Tests, Format & Lint`, `Build Checks (product build, feature clippy, SPDX, identity)`, and the other jobs succeeded
(the `Batch report` job is skipped on a plain PR run, as expected). This matches the dispatch's "full tier green".

## Verdict

| Item | Status |
|---|---|
| 1. `picker-core` (modes, suggestion, hidden names, standing, strings) | **FAIL** — hidden `.arthur/` reachable through a suggestion |
| 2. `APK1` (encode/decode, hand-laid vectors) | **FAIL** — `..` (and relative/outside) paths decode `Ok` |
| 3. The undo store (save-before-lend, 16 KiB, restore, used) | **FAIL** — a failed read of the copy is saved as an empty/partial undo |
| 4. The WM's path (picked path, revoke at done, `whenever`, Esc) | **PASS** |
| 5. Arthur's path (picked path, write truncates) | **PASS** |
| 6. The scenario (can fail, action log record by record) | **PASS** |
| 7. Kill-switch and `product_image_pairs_arthur_actions` | **PASS** (O7: one assertion is narrower than the PR body) |
| 8. Deferred items (grants view, forged choice, turn reuse) | **PASS on disclosure**; the grants view leaves a real revoke hole (F4) |
| 9. Nothing weakened; prior art present and its claims hold | **PASS** (O6: read-only refusal is compile-only now) |

## Checklist

1. **FAIL — `picker-core`: modes and suggestion are right; hidden `.arthur/` is reachable through a suggestion.**
   - The three modes map to the right action ids: `Mode::Open = 1`, `Folder = 2`, `Edit = 3` at
     `userland/picker-core/src/lib.rs:38-45`; the ids are `PERMISSION_READ = 1`, `PERMISSION_LIST = 2`,
     `PERMISSION_WRITE = 3` at `userland/libneo/src/atrium_protocol.rs:106-116`; `Mode::from_action` is at
     `userland/picker-core/src/lib.rs:49-60`.
   - Arthur's path only pre-selects: `Picker::new` only compares `preselect` to an entry name at
     `userland/picker-core/src/lib.rs:182-185`; `selected_path` builds the path from the listing at `:204-213`; the WM
     replaces the suggestion with the owner's `picked` at `userland/neo-init/src/desktop_session/permission.rs:504-507`
     and uses `picked` from `:527-590`. **PASS.**
   - Hidden names and unusable entries: **FAIL.** `shown_name` hides a leading-dot entry and rejects `..`, a slash and
     malformed names (`userland/picker-core/src/lib.rs:149-158`), and the mode's `shows` filter drops the wrong kinds
     (`:84-90`). But the WM's path check excludes only `.system` as the first component:
     `userland/neo-init/src/desktop_session/permission.rs:246-259` (`rest.split('/').next() != Some(".system")`). It does
     not exclude `.arthur`. `split_suggestion` accepts it (`userland/picker-core/src/lib.rs:140-147`), and `ask` lists
     the suggested folder (`userland/neo-init/src/desktop_session/permission.rs:811-824`, listing at `:759-789`).
     **Concrete input:** Arthur asks `read` for `/neofs/.arthur/memory/fact.mem` (the real memory path scheme is
     `userland/neo-arthur/src/memory_logic.rs:10,163-167`). It passes `valid_path`; `split_suggestion` returns
     `("/neofs/.arthur/memory/", "fact.mem")`; the picker shows the hidden directory's contents, and a pick can be lent
     and recorded from it. I confirmed the smaller case with a throwaway host probe (not committed):
     `split_suggestion("/neofs/.arthur/fact") == Some(("/neofs/.arthur/", "fact"))`.
     This is a hidden-name/privacy hole, not a privilege escalation: `ARTHUR_SCOPES` already gives Arthur READ|WRITE on
     `/neofs/.arthur` (`userland/libneo/src/lib.rs:1239-1254`). The THINK is explicit that the suggestion is checked
     "not under `.system/` or `.arthur/`" (`docs/THINK-2026-12-04-arthur-acts.md`, §A0.1 "The request").
     Fix: reject a first component of `.arthur` as well as `.system`, and add a host test for the suggestion
     `/neofs/.arthur/...`.
   - "Whenever" is off unless the owner turns it on: **PASS.** `Picker::new` starts `standing: false`
     (`userland/picker-core/src/lib.rs:191`); only `Input::ToggleStanding` flips it (`:217-225`); tests at
     `userland/picker-core/src/tests.rs:133-155`.
   - Every shown string comes from the mode, never from Arthur's request: **PASS** for the title, the standing label and
     the key legend (`userland/picker-core/src/lib.rs:240-267`). The only request-derived text is the folder row
     (`self.dir`), which is the path `valid_path` has checked; entry names come from the WM's own listing. If the
     intent is to include the folder path in "strings", note that it is the suggestion's folder (by design, §A0.1).

2. **FAIL — `APK1`: the decoder accepts a path with `..` (and paths outside `/neofs/`).**
   - The decoder rejects short, long, bad magic, bad version, bad mode, bad outcome, bad standing, non-zero reserved,
     a length mismatch, a length over `PATH_MAX`, and a non-ASCII/non-UTF-8 path: `userland/picker-core/src/lib.rs:325-365`;
     the tests cover those cases at `userland/picker-core/src/tests.rs:59-78`.
   - **FAIL on `..`.** `decode` only checks `len == 0` and `path.iter().all(|b| (0x20..0x7f).contains(b))`
     (`userland/picker-core/src/lib.rs:351`). It never rejects a `..` component (or a relative path, or a path outside
     `/neofs/`). **Concrete input:** the 14-byte record
     `41 50 4b 31 01 00 01 00 00 00 02 00 2e 2e` (APK1, version 1, mode open, outcome picked, standing 0, reserved 0,
     path length 2, path `..`) decodes to `Ok((Mode::Open, Outcome::Picked { path: "..", standing: false }))`. I also
     confirmed `../x`, `/neofs/../.system/x` and `/etc/passwd` all decode `Ok` in a throwaway host probe. The existing
     test set has no `..` vector, so it does not catch this.
   - The test vectors themselves are hand-laid, not encoder output: `userland/picker-core/src/tests.rs:10-56` (the
     constants `PICKED_ONCE`, `PICKED_FOLDER_STANDING`, `CANCELLED`, with the field-by-field comment). **PASS** for that
     part.
   - Scope note: `picker_core::decode` is not on the WM's authority path today (a grep at the head finds it only in
     `picker-core`'s tests and its own module); the WM uses the typed `Outcome`. It is still the canonical seam the
     return names, and the dispatch asks for it. Fix (or document APK1 as display-only and validate at every consumer):
     reject non-absolute paths, `..`/`.` components, and paths outside `/neofs/`; add a hand-laid negative vector.

3. **FAIL — the undo store: the named normal path is right, but a read error can lend a write with an empty undo.**
   - The copy is saved before the write is lent: `keep_for_undo` is called at
     `userland/neo-init/src/desktop_session/permission.rs:540-546`, before `session.lent`/`Answer` at `:584-590`; the
     reply and cap are sent after `serve` returns (`userland/neo-init/src/desktop_session.rs:2443-2487`). **PASS.**
   - A file over 16 KiB is refused: `DATA_MAX = 16 * 1024` at `userland/picker-core/src/undo.rs:39`; `keep_for_undo`
     reads at most `DATA_MAX + 1` and returns false when `data.len() > DATA_MAX`
     (`userland/neo-init/src/desktop_session/permission.rs:178-185`). **PASS.**
   - A failed **save** is refused when `login::write_whole(UNDO_RECORD, ...)` returns false
     (`userland/neo-init/src/desktop_session/permission.rs:191-193`). **PASS** for that failure.
   - **FAIL on a failed read of the copy.** `login::read_small_up_to` treats a negative `sys_read` as end-of-file:
     `if n <= 0 { break; }` at `userland/neo-init/src/desktop_session/login.rs:219-221`, then returns
     `Some(buf[..len])` at `:226-227`. `keep_for_undo` accepts that as a valid copy
     (`userland/neo-init/src/desktop_session/permission.rs:180-193`). **Concrete input:** a file whose open succeeds but
     whose first read returns `-EIO` produces `Some(vec![])`; `keep_for_undo` writes an `AUN1` record with `data_len = 0`
     and returns true; the write is lent; `undo` later `write_whole`s an empty slice and truncates the file to zero
     (`permission.rs:211-215`) instead of restoring it. That is a data-loss hole and contradicts "a failed save refuses
     the write". The checked pattern already exists: `read_small_checked` at
     `userland/neo-init/src/desktop_session/login.rs:230-260` distinguishes `ENOENT` and a failed read. Use a checked
     read for the undo copy (or return `None` on any negative `n`), and add a host test with a failing reader.
   - `undo` restores the exact bytes, marks the copy used and a second `undo` restores nothing on the normal path:
     `userland/neo-init/src/desktop_session/permission.rs:198-225`; tests at `userland/picker-core/src/tests.rs:196-249`.
     **PASS**, with observation O2 (the used-marker write's result is ignored).
   - Hand-laid `AUN1` KATs: **PASS** (`userland/picker-core/src/tests.rs:196-249`, the `UNDO_NOTES` constant and the
     byte-flip expectations). The KAT set also has no read-error case, which is why the failure above is uncovered.

4. **PASS — the WM's path: the pick is what is lent, recorded and logged; done revokes; `whenever` is `picker`; Esc lends nothing.**
   - The picked path replaces the suggestion at `userland/neo-init/src/desktop_session/permission.rs:497-507`, is
     re-checked at `:527-532`, and is the path used by `derive` (`:535-539`), `keep_for_undo` (`:541-545`), `record`
     (`:549-567`) and `note` (`:568-583`). It is sent to Arthur between reply and cap by `Answer.picked` (`:586-590`;
     `userland/neo-init/src/desktop_session.rs:2443-2487`).
   - A per-request cap is revoked at done: `permission::done` takes and revokes `session.lent`
     (`userland/neo-init/src/desktop_session/permission.rs:613-631`); the scenario's
     `DESKTOP arthur lent cap after done read=-` confirms it.
   - "Whenever" is written with `granted_by: "picker"` at `userland/neo-init/src/desktop_session/permission.rs:304-309`.
   - Esc is a deny and lends nothing: `Choice::Deny` returns `refuse` at `permission.rs:509-522`; the picker's
     `Outcome::Cancelled` maps to `Choice::Deny` at `:887-912`; no cap exists on that path.
   - Cross-reference: the `.arthur` hole is item 1; observation O1 is the undo request's cap-lifetime edge.

5. **PASS — Arthur acts on the WM's picked path, and a write ends where its text ends.**
   - `ArthurSurface::permission` reads the picked path after the reply and before the cap
     (`userland/neo-arthur/src/showcase_surface.rs:1249-1276`); `desktop_actions::respond` uses that `picked` string, not
     `asked`, for the action and the reply (`userland/neo-arthur/src/desktop_actions.rs:76-140`); a differing pick is
     logged at `:88-95`.
   - `read`/`list`/`write` are the explicit command lines only (`userland/neo-arthur/src/desktop_action_logic.rs:62-83`);
     `undo` alone is a separate action (`:44-49`, `:63-67`).
   - The write ends the file where the text ends: `sys_write` then `sys_ftruncate(file, n)`
     (`userland/neo-arthur/src/desktop_actions.rs:131-139`). If the truncate fails, the outcome is an error and Arthur
     reports it (`:140-153`).

6. **PASS — the scenario can fail on both new legs, and the action log is recomputed record by record.**
   - The pick-another-file leg types `read /neofs/zz-one.txt`, then Down+Enter in the picker
     (`tools/xtask/src/login_scenarios.rs:357-363`). The two files are seeded with different sizes, 4 bytes and 2 bytes,
     at `userland/neo-init/src/desktop_session/permission.rs:680-699`; the expected read outcome is 2
     (`tools/xtask/src/login_scenarios.rs:1500-1511`). If the suggestion were lent/read instead, the outcome would be 4
     and the expected `PERMISSION picked path=/neofs/zz-two.txt` / `DESKTOP arthur picked other` lines would be absent.
   - The write-then-undo leg writes 5 bytes ("hello") over todo.txt's 8 ("call ada"), then undoes and reads back:
     `tools/xtask/src/login_scenarios.rs:277-288`; the expected read after the undo is 8
     (`:1567-1574`). A non-restoring undo gives 5 (or 0), so the leg fails.
   - The NAL1 log is rebuilt with `ActionLog` record by record, including `Undone`, the empty-undo `Refused`, and the
     zz-one Asked / zz-two AllowedOnce+Done (`tools/xtask/src/login_scenarios.rs:1543-1617`); the picker count is
     asserted as 12 (`:1635-1639`).

7. **PASS — the kill-switch compiles the changed code out; the pinning test checks the main claims.**
   - `arthur-actions` is the only feature that pulls `picker-core` (`userland/neo-init/Cargo.toml:311-315`);
     `permission.rs` is behind it (`userland/neo-init/src/desktop_session.rs:6128-6130`); Arthur's modules are behind
     `desktop-actions` (`userland/neo-arthur/src/main.rs:20-23`); the `OP_PERMISSION` arm and the picked-path send are
     behind `arthur-actions` (`userland/neo-init/src/desktop_session.rs:2392-2487`). With both off, the picker, the
     `permission` module and Arthur's action path are not compiled into the image.
   - `product_image_pairs_arthur_actions` asserts `cap-rooted-open` in the product kernel list, the WM's
     `arthur-actions`/`arthur-action-log`/`arthur-actions-write`, no `-test`/`-control` in the WM list, Arthur's
     `desktop-actions` and no `desktop-actions-probe` (`tools/xtask/src/main.rs:30480-30500`). The current lists are
     clean and the full product build passed.
   - Caveat O7: the `-test`/`-control` assertion covers the WM list only; Arthur's list is checked only for the specific
     `desktop-actions-probe`. A future `arthur-...-test`/`-control` addition to Arthur's list would not fail the test.

8. **PASS on disclosure; one deferred item does leave a hole in this PR's image — the grants view / revoke path.**
   - **Grants view (check 4): yes, a hole.** Image A can create a standing grant ("whenever"), but there is no WM
     `revoke` operation and no grants view. `permission.rs` has `record` (`userland/neo-init/src/desktop_session/permission.rs:295-315`)
     but no `revoke`; `grant_store::revoke_grant` exists (`userland/libneo/src/grant_store.rs:1518`) and is called only
     from the serial shell (`userland/neo-shell/src/main.rs:863`), which image A does not put in front of the owner.
     So a "whenever" grant is permanent in this image; the owner cannot take it back. That contradicts §A0.1's "any
     standing grant can be taken back" and the PR body's "A0b and Seat M's I1 draw it over `revoke()`" — the
     `revoke()` operation itself is not in this PR, so A0b needs to add it as well as the view.
   - **Forged-choice probe (check 8): no hole in this PR.** The picker loop reads only `focus.events` and only the WM's
     own focus (`userland/neo-init/src/desktop_session/permission.rs:843-867`); Arthur is parked in
     `recv_reply`/`sys_recv` waiting for the picked path and cap (`userland/neo-arthur/src/showcase_surface.rs:1249-1274`),
     and `ask` never services Arthur's channel. The construction holds; the probe is still worth adding.
   - **Turn-scoped reuse: no hole.** Current behavior is stricter: a fresh cap per action, revoked at DONE
     (`permission.rs:485-486`, `613-631`); it does not reuse a cap across actions. It may prompt more, not less.

9. **PASS with a coverage caveat — nothing in the shipped authority path is weakened; the prior-art section is present and its claims hold.**
   - Prior art: `docs/THINK-2026-12-04-arthur-acts.md` §5 and §A0.1 cite CapDesk/Polaris (the powerbox), macOS
     security-scoped bookmarks, Android SAF and xdg-desktop-portal, with no code taken; `picker-core` has no
     dependencies (`userland/picker-core/Cargo.toml`), and the new code is original. The claims are consistent with the
     implementation (trusted WM picker, pick confers the object, standing is explicit and revocable in design).
   - Scenario guards were tightened, not relaxed: the picker count went 10 → 12, the kernel gained `cap-rooted-open`
     (`kernel/Cargo.toml:1179-1185`), and the size budget was raised with the measured delta and reason
     (`tools/size-budget.toml`).
   - Caveat O6: the read-only refusal leg was replaced by the write/undo legs (`tools/xtask/src/login_scenarios.rs:277-288`);
     `arthur-actions-write` off is now compiled by CI (`ci.yml:1431-1436`) but not exercised in QEMU. That is a coverage
     weakening of the read-only switch, though image A ships writes on and the product path is covered.

## Findings to fix (in priority order)

- **F1 (Medium; item 1). `.arthur` is not excluded from a picker suggestion.** `valid_path` rejects `.system` only
  (`userland/neo-init/src/desktop_session/permission.rs:246-259`); `/neofs/.arthur/...` passes and its contents are
  listed. Fix: reject a first component of `.arthur` too; add a host test for `split_suggestion`/`valid_path`.
- **F2 (Medium; item 2). `APK1::decode` accepts `..` and relative/outside paths.** `userland/picker-core/src/lib.rs:325-365`.
  Fix: validate the path component-wise (absolute, under `/neofs/`, no `.`/`..`) and add the hand-laid negative vector.
- **F3 (High; item 3). A failed read of the undo copy is accepted as an empty/partial copy.** `read_small_up_to`
  swallows a negative read (`userland/neo-init/src/desktop_session/login.rs:219-221`) and `keep_for_undo` saves it
  (`permission.rs:180-193`), so a write can be lent without a real undo. Fix with a checked read and a failing-reader
  test.
- **F4 (Medium; item 8, deferred). No revoke path for a standing grant in image A.** There is no WM `revoke`; the only
  caller of `grant_store::revoke_grant` is the serial shell. A0b must add the operation, not only the view.

## Observations for the next reviewer (not blockers in this PR's product path)

- **O1 — an undo request bypasses `session.revoke_lent()`.** The `PERMISSION_UNDO` arm returns at
  `userland/neo-init/src/desktop_session/permission.rs:453-465`, before the "a request while a cap is still out" revoke
  at `:485-486`. Arthur can therefore ask for an undo while the previous action's cap is still lent, leaving that cap
  live across the undo. The normal Arthur path sends DONE first, and this is not a privilege escalation (the cap is
  already Arthur's), but the cap-lifetime rule should be uniform: revoke before the undo or refuse an undo while a cap
  is out.
- **O2 — the used marker's write is ignored.** `undo` writes the `used` record and discards the result
  (`userland/neo-init/src/desktop_session/permission.rs:220-222`). If that write fails, a second `undo` can restore the
  same bytes again. The normal path is fine; consider logging/refusing when the mark cannot be persisted.
- **O3 — a lock does not revoke an already-lent cap.** `done` revokes (`permission.rs:613-631`) and `Session::Drop`
  revokes (`:126-134`, `:633-637`), but the session loop's `lock::service` (`userland/neo-init/src/desktop_session.rs:2076`)
  never calls `permission::end`/`revoke_lent`. A lock while Arthur is mid-action leaves the cap live until DONE or the
  next request. The lock-outranks-the-picker path is handled; an in-flight cap is not. (This is also relevant to
  Section 459 item 5.)
- **O4 — the root folder cannot be picked.** `valid_path` rejects `/neofs/` because `rest` is empty
  (`permission.rs:246-259`), and `split_suggestion` returns `None` for `/neofs/` (`picker-core/src/lib.rs:140-147`).
  `list /neofs/` therefore gets `STATUS_PERMISSION_PATH` without a picker. Subfolders work. If the root is meant to be
  selectable in `folder` mode, special-case it.
- **O5 — `APK1::encode` does not bound the path.** `Outcome::encode` casts `path.len()` to `u16` and writes the whole
  path (`picker-core/src/lib.rs:306-321`), while `decode` rejects a path over `PATH_MAX` or a length mismatch
  (`:344-346`). Only `Picker::selected_path` bounds the path today; a direct caller can encode a record its own decoder
  rejects.
- **O6 — the read-only switch is compile-only now.** The QEMU read-only refusal leg was removed with the write/undo
  legs (`tools/xtask/src/login_scenarios.rs:277-288`); `ci.yml:1431-1436` builds `arthur-actions,arthur-action-log`
  without write, but no scenario exercises the `STATUS_PERMISSION_READ_ONLY` behavior. Consider a small host test or a
  second-boot control for the switch.
- **O7 — the pinning test's `-test`/`-control` check covers one list.** `product_image_pairs_arthur_actions` asserts
  `!init.contains("-test\"")` / `-control` for the WM list and only `desktop-actions-probe` for Arthur
  (`tools/xtask/src/main.rs:30496-30499`). The current lists are clean; the assertion is narrower than the PR body's
  "no `-test` or `-control` feature in the product lists".
- **O8 — `record()` treats an unreadable record as empty and rewrites it.** `read_record().unwrap_or_default()` at
  `permission.rs:296-299` means a read error (not just a malformed record) can replace the existing grants with only the
  new entry. That loses grants (fail-closed, not an escalation), but the comment "A malformed record is replaced" does
  not cover an I/O error. Consider distinguishing the two before overwriting.

## What I ran

- Read every changed file at `c1333a09` through `git show`, plus the design `docs/THINK-2026-12-04-arthur-acts.md`
  §A0, §A0.1, §4, §4b and §6, and the PR body.
- `cargo test -p picker-core` at the head: 12 passed, 0 failed.
- A throwaway host probe in a detached worktree (not committed to any branch) confirmed the `APK1` `..` acceptance and
  the `.arthur` suggestion split. The probe is not part of this RETURN and no PR file was modified.
- Verified the full-tier run `47298408345` through the GitHub API: head `c1333a094cfe13ab60d541e93a533aed546fef70`,
  `conclusion: success`, all four QEMU shards and the host/build jobs green.

**Bottom line:** the picker design is sound and the QEMU scenario genuinely exercises the pick-not-suggestion and
write-then-undo properties. F3 is the one I would not merge without fixing (a write can run without a real undo on a
read error); F1 is a hidden-path/privacy fix; F2 is a small format/test fix; F4 is the explicitly deferred revoke path.

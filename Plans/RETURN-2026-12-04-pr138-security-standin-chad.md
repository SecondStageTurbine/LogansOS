<!-- SPDX-License-Identifier: CC-BY-4.0 -->
This security read stood in for Muse.

# RETURN: PR #138 A0a security read (Chad standing in for Muse)

Reviewed head `c1333a09` (`claude/ot125-a0a-actions-image-a`) against `docs/THINK-2026-12-04-arthur-acts.md` §A0, §A0.1, §4 and §6.

## 1. PASS — Arthur reaches an owner's file only through a capability the WM lent

Arthur is spawned with only `/neofs/.arthur` read-write and `/boot` read-only in `userland/libneo/src/lib.rs:1236-1253`; `spawn_arthur` passes exactly those scopes in `userland/neo-init/src/desktop_session.rs:2926-2954`. With `cap-rooted-open`, `SYS_OPEN` normalizes the requested path and requires a held directory scope that contains it in `kernel/src/arch/x86_64/syscall.rs:7312-7324`. The scope walk returns `EPERM` when no held scope contains the path, and `EACCES` when a containing scope lacks the requested rights, in `kernel/src/sched/process.rs:1395-1431`. Thus an owner path outside Arthur's two scopes cannot be reopened by name; Arthur must use the file cap the WM sends.

The shipped product kernel includes `cap-rooted-open` in `tools/xtask/src/main.rs:8440-8443`, and `product_image_pairs_arthur_actions` pins it together with the WM and Arthur feature pair in `tools/xtask/src/main.rs:30474-30500`.

## 2. PASS — only the owner's input chooses

The WM activates its own focus, discards input queued before and during drawing, and draws the trusted picker in `userland/neo-init/src/desktop_session/permission.rs:825-841`. While the picker is live, its only state-changing path is `sys_input_focus_recv(focus.events)` followed by the fixed key-to-`Input` mapping in `userland/neo-init/src/desktop_session/permission.rs:843-866`; `Picker::input` is the only selection/standing/confirm mutator in `userland/picker-core/src/lib.rs:214-237`. Kernel receive accepts only a RECEIVE-only handle whose focus is currently receivable in `kernel/src/arch/x86_64/syscall.rs:10138-10159`.

Arthur sends the request parts and then parks waiting for the reply in `userland/neo-arthur/src/showcase_surface.rs:1244-1251`. The synchronous `ask` loop does not dispatch Arthur's or another client's protocol messages, so such messages can queue or fail but cannot move a row, toggle standing, or confirm. I agree this holds by construction. The forged-choice check 8 is not implemented as a probe in this PR; the present scenario probes locking, incomplete request parts and identity substitution, not a picker-choice message.

## 3. FAIL — Arthur can steer the picker's content through the suggestion

The title is fixed by the mode in `userland/picker-core/src/lib.rs:53-60`, and the standing/key labels are fixed in `userland/picker-core/src/lib.rs:263-270`. Controls and paths outside `/neofs/` are refused, as are empty, `.` and `..` components and exact lowercase `.system`, in `userland/neo-init/src/desktop_session/permission.rs:243-259`; protocol path lengths over 255 are rejected in `userland/libneo/src/atrium_protocol.rs:771-781`. A nonexistent suggested basename cannot be picked directly: it merely falls back to row zero in `userland/picker-core/src/lib.rs:182-185`.

But the suggestion does more than pre-select a row. `ask` splits the suggestion into both directory and basename, lists that request-derived directory with the WM's root, and gives it to `Picker` in `userland/neo-init/src/desktop_session/permission.rs:811-824`; the directory itself is displayed in `userland/picker-core/src/lib.rs:240-246`. `valid_path` excludes only an exact first component `.system`, not `.arthur` or any other hidden directory (`userland/neo-init/src/desktop_session/permission.rs:246-259`). `shown_name` filters hidden basenames only after the selected directory has already been entered (`userland/picker-core/src/lib.rs:149-157`).

Concrete input: `list /neofs/.arthur/memory/` passes `valid_path`, opens the folder picker inside `/neofs/.arthur/`, shows its non-dot `memory/` entry, and preselects it. Likewise `read /neofs/.private/secret.txt` exposes a hidden `.private/` directory if it exists. This violates the design's “not under `.system/` or `.arthur/`” and “only uses it to pre-select a row” requirements.

## 4. PASS — the pick, with exactly the mode's rights, is what is lent

When the owner picks, the returned path replaces the suggestion and is revalidated in `userland/neo-init/src/desktop_session/permission.rs:503-531`. `derive` opens that path and attenuates the cap to USE plus only the file bits in `userland/neo-init/src/desktop_session/permission.rs:317-330`. The rights mapping is exact: `READ` for open, `LOOKUP|READDIR` for folder, and `READ|WRITE` for edit in `userland/neo-init/src/desktop_session/permission.rs:228-240`. The answer returns that same picked path and cap in `userland/neo-init/src/desktop_session/permission.rs:584-590`.

Arthur receives the WM-sent picked path before the cap in `userland/neo-arthur/src/showcase_surface.rs:1255-1276`, then reads, lists or writes only through that cap and reports the picked path in `userland/neo-arthur/src/desktop_actions.rs:76-164`. A standing-record path is a path previously picked by the owner; it is freshly derived with the same action rights rather than retaining a broad cap.

## 5. FAIL — a live per-request cap is not revoked when the screen locks

`DONE` revokes the cap in `userland/neo-init/src/desktop_session/permission.rs:610-630`; a next request revokes an unreported prior action in `userland/neo-init/src/desktop_session/permission.rs:485-486`; and session end/drop revoke it in `userland/neo-init/src/desktop_session/permission.rs:123-141,633-637`. Arthur failure flows to the session cleanup call at `userland/neo-init/src/desktop_session.rs:2646-2711`, so a dead process loses its client handle and the WM ultimately revokes its parent cap.

There is no corresponding lock hook. The session loop calls `lock::service` in `userland/neo-init/src/desktop_session.rs:2071-2078`, but `Session::lent` remains untouched; its declared revocation points are only DONE, next request and session end in `userland/neo-init/src/desktop_session/permission.rs:109-141`. Concrete sequence: approve an open or edit, have a compromised Arthur retain the cap and omit `OP_PERMISSION_DONE`, then press Super+L. The lock engages, but the file cap remains live and Arthur can continue using it while locked.

The standing grant itself is correctly only a record: `record` writes `granted_by: "picker"` in `userland/neo-init/src/desktop_session/permission.rs:293-315` to `/neofs/.system/arthur-grants.json` (`:46-50`). The product enables `system-store` in `tools/xtask/src/main.rs:8432-8435`, and the kernel returns `EPERM` to any process without the non-delegable SystemStore cap in `kernel/src/arch/x86_64/syscall.rs:10178-10190`.

## 6. FAIL — a refused write can leave an undo record for a cap Arthur never received

The positive boundary is sound: the undo record is `/neofs/.system/arthur-undo.bin` in `userland/neo-init/src/desktop_session/permission.rs:170-178`, SystemStore prevents Arthur from opening it, and an undo request supplies no target path—the WM decodes its own record and restores exactly its stored bytes in `userland/neo-init/src/desktop_session/permission.rs:198-225`. Arthur therefore cannot directly choose either the undo path or bytes.

The ordering leaves an orphan record, however. After deriving a candidate cap, the WM saves the undo snapshot in `userland/neo-init/src/desktop_session/permission.rs:535-546`. Only later does it append the mandatory lend record; if that append fails, it revokes the candidate cap and refuses the action in `userland/neo-init/src/desktop_session/permission.rs:568-582`, but it does not erase or mark the just-written undo record. A later `undo` accepts that record in `userland/neo-init/src/desktop_session/permission.rs:198-225`, even though Arthur never received the write cap.

Concrete sequence: make `actions.log` unreadable or oversized so the undo-record write succeeds but the subsequent action-log append fails; ask to edit `/neofs/todo.txt`; observe that no cap is lent; then send `undo`. The WM writes the saved bytes to `todo.txt` anyway. The deterministic test-feature equivalent is an edit of the configured no-log path with standing selected, which makes the allowed-record append fail after the snapshot. This violates “cannot undo a file it was never lent,” although the restored bytes remain WM-chosen rather than Arthur-chosen.

## 7. FAIL — Arthur cannot mutate the log, but not every refusal/undo effect is recorded

The log is protected from Arthur by its `.system/actions.log` path in `userland/action-log-core/src/lib.rs:31-34` and the kernel SystemStore check above. Successful lends are fail-closed on their Allowed/Lent record in `userland/neo-init/src/desktop_session/permission.rs:568-589`, and the append path writes at the verified end and fsyncs in `userland/neo-init/src/desktop_session/action_log.rs:333-348`.

The universal recording claim does not hold. A missing request part returns a refusal without calling `note` in `userland/neo-init/src/desktop_session/permission.rs:405-422`; a request naming another surface does the same in `userland/neo-init/src/desktop_session/permission.rs:436-445`. Concrete input: send a valid `OP_PERMISSION` header with `path_len=1` and withhold the path until timeout; the WM emits `PERMISSION refused reason=incomplete`, but appends no NAL1 refusal. Alternatively, put a different surface identity in the header; it is refused but unrecorded.

Undo is also not fail-closed on logging: the WM restores the file first and ignores the boolean result of `note(UNDONE, ...)` in `userland/neo-init/src/desktop_session/permission.rs:211-225`. Concrete state: make `actions.log` append fail while the undo record remains readable, then request `undo`; the file changes but no Undone record is guaranteed. Other denial/refusal `note` results are likewise ignored (for example `userland/neo-init/src/desktop_session/permission.rs:466-483`).

## 8. PASS — a lock cancels a live picker and locked requests lend nothing

The picker loop services the lock before receiving each owner event; a lock breaks the loop with no outcome in `userland/neo-init/src/desktop_session/permission.rs:843-867`. That becomes `Choice::Locked` in `userland/neo-init/src/desktop_session/permission.rs:887-912`, and the common deny path returns an answer with no cap in `userland/neo-init/src/desktop_session/permission.rs:509-522`. Requests made while already locked, including standing grants and undo, are denied before deriving or lending anything in `userland/neo-init/src/desktop_session/permission.rs:451-464,485-493`. The kernel additionally drops an event if Super+L changes the route between the receive check and queue pop in `kernel/src/atrium/focus.rs:290-300`.

## Observations for a second reviewer

- Re-check the lock immediately before `derive`/lend, not only inside the picker. There is no explicit `lock::locked()` check between the return from `ask` at `userland/neo-init/src/desktop_session/permission.rs:503` and `derive` at `:535`; the kernel route closes the stale-input race, but an explicit authority check would make the no-lend-while-locking invariant local and auditable.
- `undo` restores the file before marking the record used, and ignores failure of the used-record write in `userland/neo-init/src/desktop_session/permission.rs:211-222`. An I/O failure there leaves the old record replayable, so repeated undo requests can repeatedly rewrite the old bytes.
- With `atrium-apps`, Arthur failure is contained at `userland/neo-init/src/desktop_session.rs:2646-2673`, while `permission::end` is delayed until after the remaining clients end at `:2675-2711`. The dead Arthur has lost its received handle, but a second reviewer should decide whether the WM's cap-graph root and DONE_UNREPORTED record should be revoked/logged immediately on containment rather than at whole-session cleanup.

Host checks run at the reviewed head: `cargo test -p picker-core` passed 12/12; `cargo test -p xtask product_image_pairs_arthur_actions` passed 1/1. Those checks do not cover the four failures above.

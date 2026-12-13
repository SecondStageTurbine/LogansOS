<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 1011 — I1 combined unreviewed parts

Reviewed `claude/ot127-i1-combined` at `91bac6270` exactly, per the relay. Scope was the grants view and login scenarios, merge `8d9eb953f`, spring seam `3e8de11b7`, and the grants-view note. Previously cleared content was not re-reviewed.

## A. Grants view

1. **FAIL — does not show all grants Arthur holds.** `userland/neo-init/src/desktop_session/grants_view.rs:50-60` hardcodes `grants_list()` to an empty vector and `revoke()` to `NotFound`; `:199-201` builds the displayed list from that stub. Concrete input: if Arthur holds any valid lent or standing grant when Super+G opens the view, both displayed sections still have zero rows. The row renderer exposes only the object path, rights, scope and WM context (`userland/neo-atrium/src/grants_panel.rs:209-235, 758-796`); I found no handle values, addresses or secret contents rendered. The missing live data source is decisive for “exactly what Arthur holds.”

2. **FAIL — revoke behavior is not integrated, though the result painter is consistent.** `grants_view.rs:59-60` always returns `NotFound`, and the empty-list stub prevents selecting a grant. The result branch at `:282-305` removes rows for `Revoked` and `NotFound`, retains and marks the row for `Failed`, and preserves selection only for `Failed`; that is consistent with the three result meanings. It cannot establish that a refused/partial backend revoke never reports success because the Seat L revoke implementation is absent here. Concrete input: with any real grant present, Down then Backspace cannot reach a real revoke through this branch. For input isolation, the view activates the WM focus and drains its queue both before and after drawing (`:194-199, 222-224`), so Arthur's focus cannot deliver the confirm key and the pre-open queue is discarded. The scenarios do not exercise that stale-key boundary or a selected row.

3. **FAIL — lock works; the SAK escape action does not.** The modal loop calls `lock::service` before reading each event (`grants_view.rs:225-230`), so Super+L engages the lock while the view is open; the scenario includes this path. The same service takes SAK with `arthur_focused=false` (`desktop_session/lock.rs:342-357`, especially `:349-350`), while this view only treats plain Escape as a close (`grants_view.rs:240-243`) and returns to the prior owner (`:320-325`). Concrete input: while the view is open, Super+Escape (the documented SAK escape-to-Spine chord) is consumed without the escape-to-Spine action; if its plain Escape event is delivered, it closes to Arthur instead. Thus the secure-attention escape does not take effect as it does in the session loop. The view is entered from the session loop before the request handler can open a permission panel (`desktop_session.rs:2955-2984`), and its blocking loop cannot be painted over by that nested panel. On lock, the lock service takes over presentation; the view exits with `closed_by_lock` and does not repaint over the lock (`grants_view.rs:225-227, 320-325`).

4. **PASS at source/config level — feature-off path is gated.** `desktop_session.rs:8863-8865` gates the module on `desktop-caps`; `userland/neo-init/Cargo.toml:274-282` keeps the panel and view behind their features, and `neo-atrium/Cargo.toml:39-42` makes the panel dependency optional. I checked the fixed module placement in `e6933a915` and rustfmt ordering in `8698017e4`; `permission` retains its separate `arthur-actions` gate. I did not compile the feature-off image, so this is a source-level check, not a measured binary comparison.

5. **FAIL as full coverage.** `login_grants_view` asserts open/close, no Arthur keystroke while open, and lock; `login_grants_owed` asserts the owed-reply, Home and lock-screen gating (`tools/xtask/src/login_scenarios.rs:636-660, 2642-2738`). They would fail if those routing paths stopped working. The grants-view scenario hardcodes an empty list and checks serial messages, not rendered row contents; neither scenario covers a non-empty list, any of the three revoke results, a revoke refusal/partial failure, stale input at open, or the SAK escape action. They therefore do not assert all of A(1)-(3), nor would they fail for the gaps above.

## B. I4b merge `8d9eb953f`

**PASS — both sides are present once in each named resolution.** In `userland/neo-init/src/desktop_session/lock.rs:644-651` the grants-owed teardown and spring-lock teardown are combined in the one unlock path; the unlock-count cfg groups include both `grants-owed-test` and `lock-spring-test` (`:789-796, 824-829`). The scenario selector has one grants-owed arm and one spring arm, each routed to its own script and check (`tools/xtask/src/login_scenarios.rs:1621-1623, 1647-1653, 1676-1681`). `userland/neo-atrium/Cargo.toml:36-45` retains the confirm/grants feature groups and the spring feature group exactly once. I compared the merge result with both parents for these paths; neither side was dropped or duplicated.

## C. Grants-view spring cut (`3e8de11b7`)

**PASS; non-blocking.** `grants_view::open` calls `spring_guard!(scene, scene.geo.screen, b"panel")` at entry (`grants_view.rs:179-184`), before taking the room snapshot from `scene.base` (`:197-200`). The I4b wait-scan table adds the grants-view loop as a panel cut before the room snapshot (`docs/THINK-2026-12-13-interface-i4b-lens-spring.md:160, 199`); the note's §3.3/§3.4 tables were updated. The macro is cfg-gated on `desktop-lens-spring` and expands to nothing otherwise (`desktop_session.rs:48-55`).

What remains unproven is the combined runtime image: no current grants-view scenario also enables `desktop-lens-spring`, and no spring image opens the grants view. Thus no QEMU frame test demonstrates that the spring cut and the grants panel compose correctly together. This does not block this review: the guard precedes the room snapshot, uses the existing panel cut path, and is compiled out when the spring feature is absent. A combined-feature scenario should cover that seam before a product image enables both features.

## D. Prior art

**PASS — present.** The grants-view note has §7 “Prior art” (`docs/THINK-2026-12-04-interface-i1-capabilities.md:169-180`), naming the capability-interface survey and Seat L's picker survey, plus stating no code is taken. The referenced interface survey provides licenses and last-commit dates for Qubes, CapDesk/E, Genode, Fuchsia and macOS (`docs/THINK-2026-12-04-interface-gap-and-ladder.md:270-279`); Seat L's A0.1 prior-art paragraph covers the picker (`docs/THINK-2026-12-04-arthur-acts.md:186-190`).

## What I ran

Fetched origin and inspected the named commit, source, scenario definitions/checks, note tables and merge diffs with `git show`/`git diff`. The RAG health endpoint was unavailable, so I used direct reads. I did not run a build, QEMU, or tests.

Cleanup: removed the temporary return worktree `janus-relay-1011` after pushing this RETURN.

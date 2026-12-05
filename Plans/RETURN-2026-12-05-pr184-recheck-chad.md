<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 533 — PR #184 narrow re-check (Chad)

Reviewed PR #184 at `c4c9f57052d3a4ebbf501c89fe3c6b0fe8509d54`, fix range
`9ff43b8f..c4c9f570`, against the five relay-531 FAILs and Seat M's numbered
mapping in the PR body. Original RETURN:
`Plans/RETURN-2026-12-05-i1c-confirm-panel-chad.md` (reviewed `bf2442b8c`).
Dispatch: `Plans/DISPATCH-2026-12-05-relay-531-i1c-confirm-panel.md`.
This RETURN uses the relay-533 branch and filename explicitly requested by the user.
All source line references below are at the reviewed head.

**Result: three items CLOSED; two items OPEN against the dispatch as written.**

1. **Safe default — CLOSED.**
   `userland/neo-atrium/src/confirm_panel.rs:140`: BackTab now unconditionally
   returns Cancel focus (`:151`); Enter confirms only from Confirm focus when
   confirmable (`:143`), and only Tab can move Cancel focus to Confirm (`:147`).
   The original `Shift+Tab, Enter` sequence cancels. The direct regression and
   exhaustive runs of up to five keys are at
   `userland/neo-atrium/src/confirm_panel_tests.rs:200` and `:222`.

2. **Truthful display — OPEN in part.**
   The original fourth-mismatch input still lacks its side-by-side values,
   outline, and individual reason: `mismatches()` retains `.take(MAX_SAID)` at
   `userland/neo-atrium/src/confirm_panel.rs:202`, and `reason_lines()` retains
   the same cap at `:290`. Concrete input: the four differing amount, payee,
   item, and date fields in
   `userland/neo-atrium/src/confirm_panel_tests.rs:364`; the date values
   `today` / `tomorrow` have no side-by-side row or individual reason. The new
   `reason_display()` substitutes “And 1 more difference not shown here.”
   (`userland/neo-atrium/src/confirm_panel.rs:212`) and `confirmable()` disables
   confirmation (`:251`). This safely refuses approval over hidden content,
   but does not satisfy the dispatch's “a mismatched field always shows both
   values and its reason.” The new test explicitly expects only three rows
   (`userland/neo-atrium/src/confirm_panel_tests.rs:376`); its passing result
   does not establish that original requirement. Close this remainder by
   making every mismatch inspectable with its values and reason, or obtain an
   explicit change to the dispatch's requirement.

   **Long-value sub-failure — CLOSED.** The original 2,000-`X` amount is now
   fitted with an explicit ellipsis by `fit()` at
   `userland/neo-atrium/src/confirm_panel.rs:157`, used in painting at `:525`
   and `:532`; truncation disables Confirm (`:251`) and paints the fixed
   explanation (`:567`). The regression is at
   `userland/neo-atrium/src/confirm_panel_tests.rs:398`. It no longer silently
   clips the value into an apparently complete match or displaces buttons.

3. **Bounds — CLOSED for the reported failures.**
   `userland/neo-atrium/src/confirm_panel.rs:329` checks centered coordinates
   and far edges; `:365` rejects every row index at or above three before
   multiplication. The original `Rect::new(usize::MAX - 100, 0, 824, 424)`
   is refused by the increased minimum height; the updated otherwise-large-
   enough height of 484 is also refused through checked arithmetic.
   `said_row(usize::MAX)` returns `None`. Both axes and the row boundary are
   covered at `userland/neo-atrium/src/confirm_panel_tests.rs:419`.
   The long-field containment part is addressed by the fitted rendering
   described above. This is a narrow closure of the reported inputs, not a
   new audit of every public rendering argument.

4. **Repaint — CLOSED.**
   `userland/neo-atrium/src/confirm_panel.rs:343` supplies damage covering
   both buttons. The new KAT at
   `userland/neo-atrium/src/confirm_panel_tests.rs:430` first paints Cancel
   focus, repaints only that damage with Confirm focus, and compares the
   entire resulting framebuffer with a full Confirm-focus paint (`:455`).
   It passes, as does the existing split-damage comparison (`:278`).

5. **Kill-switch — OPEN in test builds.**
   `userland/neo-atrium/src/lib.rs:217` still uses
   `cfg(any(test, feature = "confirm-glass"))`, and `:220` still enables the
   test module under `cfg(test)` alone. Concrete reproduction:
   `cargo test -p neo-atrium --lib --no-default-features confirm_panel_tests`
   compiles and runs the panel's tests with the feature disabled. Seat M's
   explanation deliberately retains this exception to keep KATs in the quick
   tier; it does not meet the dispatch's unqualified “with confirm-glass off,
   nothing is compiled in.” Non-test feature-off exclusion remains intact.
   Close by gating the test compilation too, or obtain an explicit
   non-test-only qualification of the requirement.

Validation in a detached worktree at the exact reviewed head:

- `cargo test -p neo-atrium --lib --no-default-features confirm_panel_tests`:
  18 passed, 0 failed, 1 ignored (the existing opt-in preview).
- `cargo test -p neo-atrium --lib --no-default-features --features confirm-glass confirm_panel_tests`:
  18 passed, 0 failed, 1 ignored (the same preview).
- `cargo check -p neo-atrium --lib --no-default-features`: passed.
- `git diff --check 9ff43b8f c4c9f570`: passed.

The original PASS items were not reopened. Geometry expectations remain explicit
hand-derived coordinates at `userland/neo-atrium/src/confirm_panel_tests.rs:4`
and `:89`; the height update accounts for the new warning line. No implementation
or tests were changed for this re-check.

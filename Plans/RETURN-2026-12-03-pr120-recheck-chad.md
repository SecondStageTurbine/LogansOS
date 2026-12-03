<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 419 — PR #120 narrow re-check (Chad)

Reviewed `18fd8309c21fbe7f5ed215d841153e67282918ab` on
`claude/s16-test-weakening-guard`, comparing the fixes with `17285f37` and
my relay 416 RETURN. All source line references below are at the reviewed head.
This RETURN changes no implementation files.

1. **FAIL — Rust block comments.** The original single-line and multiline
   reproducers are now clean, and code after a closed comment is checked
   (`scripts/check-test-weakening.py:45-71`, `:132-137`, `:249-250`, `:278-281`).
   However, the boolean state closes at the first `*/` (`:56-63`), so a nested
   Rust block comment is not skipped correctly. This entirely commented input
   produces `ignored-test` and fails with the body below; expected no findings.

   ```diff
   diff --git a/kernel/src/a.rs b/kernel/src/a.rs
   --- a/kernel/src/a.rs
   +++ b/kernel/src/a.rs
   @@ -0,0 +1,3 @@
   +/* outer /* inner */
   +#[ignore]
   +*/
   ```

   PR body:

   ```markdown
   ## Weakened:
   none
   ```

2. **PASS — Weakened section termination.** The lookahead recognizes both hash
   headings and bold-only heading lines (`scripts/check-test-weakening.py:160-165`).
   Independently checked `## Tests`, `**Tests**`, and `**Tests:**`: a flagged path
   occurring only after each terminator remains unexplained. The original hash
   case is retained and a bold case is added (`:265-270`).

3. **FAIL — Whole-path naming.** The exact `docs/scripts/check.sh` reproducer
   now fails as required (`scripts/check-test-weakening.py:168-175`, `:271-274`).
   But the right boundary excludes word characters, slash, and hyphen, and omits
   dot (`:170`). Consequently `scripts/check.sh.bak` still names
   `scripts/check.sh`. For the diff and body below, the guard reports a finding
   but considers it explained; expected unexplained weakening.

   ```diff
   diff --git a/scripts/check.sh b/scripts/check.sh
   --- a/scripts/check.sh
   +++ b/scripts/check.sh
   @@ -0,0 +1 @@
   +false || true
   ```

   PR body:

   ```markdown
   ## Weakened:
   - `scripts/check.sh.bak`: unrelated backup file
   ```

4. **PASS — Every ADDED pattern has a firing self-test.** All seven kinds at
   `scripts/check-test-weakening.py:32-42` have positive cases at `:214-223`,
   including `[skip ci]` at `:223`. The loop requires each expected kind to fire
   (`:234-238`). Confirmed coverage programmatically and ran the head's full
   self-test: `self-test: PASS` (return 0).

5. **FAIL — Nothing weakened; earlier tests retained.** The earlier tests are
   retained and pass: AST comparison confirms all 11 earlier positive cases and
   all 9 earlier clean cases are unchanged (now 12 and 11 respectively), and
   running the complete earlier `self_test()` against the head's implementation
   also returns 0. The diff adds assertions without removing the earlier body
   and notice checks (`scripts/check-test-weakening.py:214-289`).
   Nevertheless, the new comment scanner treats `//` inside a Rust string as
   a comment (`:54-68`); the resulting assertion counts at `:132-142` miss a
   removal that the earlier implementation detected. This concrete diff returns
   `asserts-removed` at `17285f37`, but no findings at `18fd8309`, so the new
   guard passes despite the body below. Expected unexplained assertion removal.

   ```diff
   diff --git a/kernel/src/a.rs b/kernel/src/a.rs
   --- a/kernel/src/a.rs
   +++ b/kernel/src/a.rs
   @@ -1 +1 @@
   -let url = "https://example.org"; assert!(ok);
   +let url = "https://example.org";
   ```

   PR body:

   ```markdown
   ## Weakened:
   none
   ```

Validation used Python 3 to load the exact committed script blobs, execute the
head self-test and the earlier self-test against the head functions, compare
case ASTs, verify all ADDED kinds have positive cases, and run the concrete
reproducers above through `findings()` and `unexplained()`. No kernel/QEMU gate
was needed for this review-only RETURN.

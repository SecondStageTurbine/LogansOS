<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Review: PR #120 test-weakening guard (S16)

Reviewed head `17285f379029e371b8e5207606044c9a56a9eeb1` against base `66ddadb5606f60b0f868db4ee25c7ac9ddb13ee0`. The findings below are code-review inspection; I did not run the self-test.

1. **Diff parsing**
   - **PASS** — Paths are collected from file headers before the hunk; added/deleted `--`/`++` content is handled as hunk data (`scripts/check-test-weakening.py:66-97`).
   - **PASS** — `/dev/null` on either header leaves the other header's path in `cur`, covering deleted and new files (`scripts/check-test-weakening.py:78-87`).
   - **PASS** — Git output is captured as bytes then decoded with `errors="replace"`, so binary/non-UTF-8 output does not crash decoding (`scripts/check-test-weakening.py:160-163`).

2. **What is flagged**
   - **FAIL** — Comment filtering recognizes Rust `//` comments and leading `#` comments, but not Rust block comments (`scripts/check-test-weakening.py:45-50`, `110-115`). For example:

     ```diff
     diff --git a/kernel/src/lib.rs b/kernel/src/lib.rs
     --- a/kernel/src/lib.rs
     +++ b/kernel/src/lib.rs
     @@ -1,0 +2 @@
     +/* #[ignore] */
     ```

     PR body: `## Weakened:\nnone` (the file is still flagged as `ignored-test`). The same comment-filter gap can count a removed assertion inside a block comment.
   - **PASS** — Assertion and test-attribute counts are compared per file, so a moved assertion with equal counts is clean (`scripts/check-test-weakening.py:116-124`).
   - **PASS** — Limit findings require matching nonnumeric line shape and at least one corresponding number to increase; lowering alone does not fire (`scripts/check-test-weakening.py:125-135`).
   - **NOTE** — A realistic miss is changing `assert!(condition)` to `assert!(true)`: the assertion count stays the same. The PR body does not claim to detect always-true assertions.

3. **The body check**
   - **PASS** — A path found only outside the captured `Weakened:` section does not pass; this has a self-test (`scripts/check-test-weakening.py:138-146`, `233-235`).
   - **FAIL** — The section terminator recognizes hash headings but not bold-form headings (`scripts/check-test-weakening.py:140`). Reproducer:

     ```diff
     diff --git a/kernel/src/a.rs b/kernel/src/a.rs
     --- a/kernel/src/a.rs
     +++ b/kernel/src/a.rs
     @@ -1,0 +2 @@
     +#[ignore]
     ```

     PR body:

     ```markdown
     ## Weakened:
     - other.rs
     **Tests**
     - kernel/src/a.rs
     ```

     `kernel/src/a.rs` is outside the Weakened section, but is included by the parser through end-of-body and passes.
   - **FAIL** — The file check is substring membership, not a path entry match (`scripts/check-test-weakening.py:144-146`). For a finding on `scripts/check.sh`, this unrelated body path passes:

     ```diff
     diff --git a/scripts/check.sh b/scripts/check.sh
     --- a/scripts/check.sh
     +++ b/scripts/check.sh
     @@ -1,0 +2 @@
     +false || true
     ```

     PR body: `## Weakened:\n- docs/scripts/check.sh`. The unrelated path contains the finding path as a substring.
   - **PASS** — Notice kinds are excluded from failures; other kinds require their file string in the section (`scripts/check-test-weakening.py:52-54`, `144-146`), subject to the substring issue above.

4. **The workflow**
   - **PASS** — The job blocks by default, has no `continue-on-error`, and runs self-test before the diff check (`.github/workflows/test-weakening.yml:26-47`).
   - **PASS** — PR body is put in `PR_BODY` via the step environment and expanded as a quoted argument to `printf '%s'`; `$(...)` and quotes in the body are not evaluated as shell syntax (`.github/workflows/test-weakening.yml:40-47`).
   - **PASS** — `fetch-depth: 0` requests full history for the base/head comparison, and `edited` is included in the pull-request event types (`.github/workflows/test-weakening.yml:15-17`, `32-36`).

5. **The self-test**
   - **FAIL** — There is no `[skip ci]` case, so not every `ADDED` pattern has a firing case despite the PR body's “one hand-written diff per pattern” claim (`scripts/check-test-weakening.py:185-201`). For example, adding `release_tag="[skip ci]"` in `scripts/release.sh` is a matching diff input that lacks a KAT; a body naming `scripts/release.sh` under `Weakened:` lets the guard pass it. The listed clean cases are checked for no findings (`scripts/check-test-weakening.py:209-224`).
   - **NOTE** — The PR body says “`--self-test` runs on every invocation”; the CLI runs it only when the exact argument is supplied (`scripts/check-test-weakening.py:149-151`). The workflow explicitly invokes it before the check (`.github/workflows/test-weakening.yml:37-47`).

6. **Was anything weakened?**
   - **PASS** — This PR adds only the guard script and its workflow; it does not change existing tests, budgets, timeouts, or checks. `SKIP_FILES` contains only those two exact paths (`scripts/check-test-weakening.py:23-26`), so those entries do not suppress findings in other paths (`scripts/check-test-weakening.py:62-64`). The separately declared `third_party/` and unsupported-suffix exclusions are disclosed in the PR body; the new additions are neither vendored nor outside the recognized suffixes. The deliberate self-exemption means future edits to the guard itself are not checked by this guard.

7. **Prior-art section**
   - **PASS** — The PR body states why no library applies and points to §A1 of the robustness survey for the tool landscape; it also marks the concurrency pitfall bank not applicable.

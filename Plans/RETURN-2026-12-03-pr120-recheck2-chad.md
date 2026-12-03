<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 422 — PR #120 second narrow re-check (Chad)

Reviewed `bc5ea73f132718906d6a3dd2033dda93accd7e51` on
`claude/s16-test-weakening-guard`, comparing with `18fd8309` and the earlier
`17285f37`. All source references below are at the reviewed head. This RETURN
changes no implementation files.

1. **PASS — Nested Rust block comments.** Depth increments and decrements at
   `scripts/check-test-weakening.py:55-65` and persists between lines via `:51-52`.
   The exact `/* outer /* inner */` / `#[ignore]` / `*/` reproducer is clean.
   Independently checked nesting opened and closed on separate lines, nesting
   wholly on one line, and removed assertions inside nested comments: all clean.
   An actual `#[ignore]` after the outer closing delimiter still fires. The
   original nested reproducer is retained as a self-test at `:269`.

2. **PASS — Comment markers inside literals.** Raw strings are consumed at
   `scripts/check-test-weakening.py:68-73`, quoted strings with escapes at
   `:74-80`, and char literals at `:81-84`. The exact removal of the assertion
   from `let url = "https://example.org"; assert!(ok);`, leaving the URL assignment,
   now produces exactly one `asserts-removed` finding and is unexplained with
   `## Weakened:` followed by `none` (`:150-160`, `:191-193`). Independently
   repeated that replacement for ordinary strings containing `/*`, raw strings
   (`r#"…"#`), byte strings, raw byte strings, escaped quotes, the char literal
   `'"'`, and an escaped quote char. Each counts the removed assertion. A
   reference lifetime (`&'a str`) and paired generic lifetimes (`<'a, 'b>`) also
   leave the subsequent assertion visible; they are not consumed as char
   literals. The added literal regression checks pass (`:304-312`).

3. **PASS — Whole-path naming.** The right boundary rejects a dot followed by a
   word character (`scripts/check-test-weakening.py:186-188`). For a finding on
   `scripts/check.sh`, a Weakened section naming only `scripts/check.sh.bak`
   leaves the finding unexplained; `docs/scripts/check.sh` also fails to name
   it. A bare `scripts/check.sh.` ending a sentence and the exact path both
   explain it. Independently exercised all four through `unexplained()`;
   regression cases at `:291-303` pass.

4. **PASS — Nothing weakened.** AST comparison confirms that every earlier
   positive and clean case remains unchanged: all 11 positive / 9 clean cases
   from `17285f37`, and all 12 positive / 11 clean cases from `18fd8309`. The head
   has 12 positive / 13 clean cases (`scripts/check-test-weakening.py:233-277`),
   and retains the earlier body, notice, and resumed-code checks (`:278-320`).
   The head's complete self-test passes. Executing each earlier complete
   `self_test()` against the head's functions also passes, including their body
   and notice checks.

   Compared both `findings()` and `unexplained()` with an empty body between
   `18fd8309` and this head over each of the latest 40 first-parent landings on
   `origin/main`, inclusive from `3e84fe208` to `c01085ad9`, using each commit's
   `git diff -U0 --no-color COMMIT^ COMMIT`. Every result is identical. The only
   nonclean landing is `3c55054de`: two `non-blocking` findings and one
   `error-swallowed` finding in `.github/workflows/ci.yml`, unchanged in both
   versions. The other 39 are clean. Relevant enforcement remains at
   `scripts/check-test-weakening.py:144-175` and `:191-193`.

Validation used Python 3 to execute exact committed script blobs, compare case
ASTs, run the earlier and current complete self-tests, exercise the independent
reproducers above, and compare recent landing diffs. All checks passed; no
remaining failure reproducer or corrective diff is required within this dispatch.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 431 — #126 narrow re-check, Janus

Reviewed `claude/ot61-s1-script-thread` at `ff7ff7c3c840fa3cc65bcb9734c2d3b68138e4a9` against `e0c4f82b`, limited to the four dispatch checklist items. Worker: `/home/logans/workers/janus`; delivery branch: `codex/pr126-recheck-janus` (based on `origin/main` at `48cd7dd67`). All source line references below are at the reviewed head.

## Checklist

1. **PASS — fixed, independent literal.** `userland/script-closure-probe/src/script_page.rs:67` defines `EXPECTED` as one raw string literal, without interpolation or calls to `SCRIPT` or `page()` (`:56`, `:58-61`). It matches THINK §4 (`docs/THINK-2026-12-02-ot61-s1-script-thread.md:67-82`): `#a` has `id` then `class`, raw script text remains in the script element, appended `#b` follows it, attribute values have double quotes, and `documentElement.outerHTML` excludes the doctype. The original shared-oracle finding is fixed.

2. **FAIL — substring membership does not require an unchanged script.** `userland/script-closure-probe/src/script_page.rs:91-94` asserts only `contains(EXPECTED, SCRIPT)`. Concrete input: leave `EXPECTED` unchanged and replace `SCRIPT` with:

   ```rust
   const SCRIPT: &str = r#"const p=document.createElement("p");p.id="b";p.textContent="two";document.body.appendChild(p);document.getElementById("a").setAttribute("class","x");"#;
   ```

   This deletes `console.log(document.documentElement.outerHTML)` from the current script. The shortened script is still a substring of `EXPECTED`, so the compile-time assertion succeeds, although the script changed and no oracle was re-derived. `SCRIPT = ""` also compiles. These mutations would still fail the runtime console check; the failure here is specifically the requested build-time guarantee. Require equality with the complete script text bounded by `<script>` and `</script>` in the literal, rather than unbounded substring membership.

   **The `contains` helper itself is correct** (`:70-87`): a longer needle returns false before indexing (`:72-74`); an empty needle returns true on the first iteration (`:76-82`), including for an empty haystack; each candidate start, including the last valid one, is visited. Its byte indexing stays within the haystack for the bounded loop.

3. **PASS — comparison and failure behavior preserved.** `userland/script-closure-probe/src/script_page.rs:432-441` compares the received `String` directly with `EXPECTED`, without normalization, and passes `got == want` to check 4. `:96-102` prints `FAIL(4)` and exits with code 4 for a mismatch. The only change here is replacing `expected()` with `EXPECTED`; the comparison and failure path are unchanged.

4. **PASS — no other changes.** `git diff --stat e0c4f82b ff7ff7c3` reports exactly one file, `userland/script-closure-probe/src/script_page.rs`, with 30 insertions and 5 deletions. The complete diff changes only the oracle/helper/assertion region (`:64-94`) and the expected-value binding (`:433`). `git diff --check e0c4f82b ff7ff7c3` passes.

## Validation and disposition

Extracted the actual `SCRIPT`, `EXPECTED`, `contains`, and compile-time assertion from the reviewed Git object into temporary standalone Rust programs, compiled with `rustc 1.97.0-nightly (e8e4541ff 2026-04-15)`. The unchanged version compiles; changing `two` to `three` fails with E0080 and the expected assertion message; deleting the console call and using an empty script both compile. Compile-time helper checks pass for empty/empty, nonempty/empty, empty/nonempty, needle longer than haystack, exact equality, suffix match, missing match, and overlapping candidate starts. Temporary files were removed. This validates the extracted compile-time logic, not a full probe build or QEMU run.

RAG health check: `http://127.0.0.1:8404/health` refused the connection; used direct Git/file reads as instructed. The THINK path named in the earlier dispatch is absent from `origin/main`; read it from the reviewed head instead.

Outcome: item 1 is repaired; item 2 fails the stated compile-time edit-detection requirement; items 3 and 4 pass. No action taken on earlier items 6 or 9, per the PM rulings in relay 431.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 945 — rung 2b.2 third-round narrow review

Reviewer: jarvis. Date: 2026-12-13. Independent source review: GPT-6-Astra, medium,
as dispatched; execution and report assembly by the coordinating agent.
**Overall: CLOSED. Both relay 924 open points are resolved.**

Reviewed `claude/ot129-pq-2b-2` at exactly
`022b447d9e3958a6a10c9df0c4c0f21f0afcef63`, the fetched branch tip, one commit in
`4e4cd98f3..022b447d9`. Read relay 924's RETURN and the complete three-file diff.
All code references below are at that endpoint. No implementation changes.

1. **Constructor evidence — CLOSED.** All five `BootRoot` fields are private
   (`userland/signed-manifest-core/src/admit.rs:312`). The accessors at `:345`,
   `:350`, `:356`, and `:361` return shared references or copied scalars, never
   mutable access to the stored evidence. The record-backed constructor sets
   the slot and its recorded manifest hash together at `:422`; the no-record
   construction at `:397` supplies neither. `BootRoot::running` requires both
   and compares the verified manifest hash with the stored hash at `:368`.
   A caller therefore cannot insert B's checked hash into A's result through
   this safe API. The distinct-manifest cross-pair rejection test remains at
   `tools/signed-manifest-tests/src/admit.rs:408`.

   Alternative paths checked: `boot_root` is the only public construction path
   for `BootRoot`; its two struct literals are at core `admit.rs:397` and `:422`.
   `BootRoot::running` is the only construction path for `Running` (`:371`),
   whose three fields remain private (`:331`). Neither type implements
   `Default`, decoding/deserialization, conversion, setters, or mutable-reference
   accessors. Both derive `Clone` (`:295`, `:330`): cloning or replacing a whole
   value preserves its slot/hash association; there is no subsequent field
   mutation path. `Running::slot` returns a copied slot (`:338`). The shared
   `TrustedRoot` accessor does not expose interior mutation: its metadata is
   borrowed read-only and advancement returns a separate root
   (`userland/signed-manifest-core/src/verify.rs:110`, `:153`). `BootableRelease`
   also retains private evidence (`verify.rs:274`), constructed only after the
   verifier succeeds (`:334`). No test-only construction path is compiled into
   the library. The crate forbids unsafe code (`userland/signed-manifest-core/src/lib.rs:29`).
   Arbitrary unsafe caller memory fabrication is outside this safe-API guarantee;
   the crate has no unsafe escape hatch for either value.

   All three compile-fail doc tests pass: assigning the boot hash at core
   `admit.rs:301`, assigning its slot at `:307`, and assigning a running-value
   field at `:325`. Each snippet names the public type from outside the module;
   source inspection confirms the intended private-field violation.

2. **Every successful admission test reaches good — CLOSED.** Both formerly
   incomplete cases now call `admitted` at
   `tools/signed-manifest-tests/src/admit.rs:704` and `:796`. That helper (`:164`)
   immediately calls `carry` (`:153`), which applies placing, placed, trial, and
   good through `step`. `step` checks the transition, record invariants, and
   encoding round-trip (`tools/signed-manifest-tests/src/trust.rs:115`). Keeping
   the earlier placed snapshot for the original assertions does not omit this
   completed path.

   Audited the actual admission call sites, including helper callers: all other
   direct calls assert refusal except relay 909's deliberate success at test
   `admit.rs:344`. That sequence applies placing/placed/trial at `:350`, tests
   both target refusals while trial, then manually marks A good at `:377`.
   Its subsequent successful admission into B uses the helper at `:383`.
   Every `try_fresh` use expects refusal. The local closure called `admit` in
   `trust.rs:1209` is a release-verifier test, not the admission API.

3. **No other admission behavior changed — PASS.** The complete production diff
   contains only field visibility, read-only accessors, and documentation.
   The decision body (`userland/signed-manifest-core/src/admit.rs:225`), running
   constructor (`:368`), and boot-root selection (`:390`) are unchanged. The
   other changes migrate test field reads to accessors, finish the two positive
   paths, clarify the helper comment, and update the seat's report. This narrows
   the source API intentionally; it changes no admission gates, ordering,
   records, or verdicts for existing valid evidence.

Standing prior-art item: this narrow change adds no primitive, driver,
concurrency, or new feature. The inherited dated source/licence surveys remain
at `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md:25` and
`docs/THINK-2026-12-07-ot129-2b1-trust-record.md:289`, with their stated freshness
limits. Their consecutive authenticated root steps and commit-at-good model
are unchanged by this diff. No new upstream freshness audit is claimed.

Validation at the reviewed endpoint, with `CARGO_TARGET_DIR=target` inside the
detached review worktree:

- `cargo test -p signed-manifest-tests`: 84 passed, including 24 admission tests;
  zero failures; zero doc tests in that test crate.
- `cargo test -p signed-manifest-core`: zero unit tests and all three compile-fail
  doc tests passed.
- `cargo test -p signed-manifest-core --doc`: all three passed explicitly.
- `git diff --check 4e4cd98f3 022b447d9`: passed.

Only existing workspace profile warnings for unmatched `alloc`, `core`, and
`compiler_builtins` package specifications appeared. Semantic search was
unavailable; used direct reads. No QEMU, kernel/image build, stack probe,
mutation run, clippy, fmt, neo-sign tests, close gate, or CI was run. The seat's
reported checks beyond those above are not results of this review. Only this
RETURN is committed, on the named branch based on `origin/main`.

Cleanup: after the initial RETURN push, verified the detached review worktree had no uncommitted or unpushed work, ran `cargo clean` there, removed `.relay-945-review`, and ran `git worktree prune`; no outside-worker build output was created and unrelated files were left untouched.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 968 — revoke 1c build recheck 2 — Atlas

Reviewed exactly `beb71f0dd..64ce2deca`, one commit, on
`claude/ot125-a0b2-check4`. Fetched tip was
`64ce2deca9a10340157954fdd7a35350ab7278b4`. RETURN branch starts at
`origin/main`. All source references below are at the reviewed tip.

**F1 CLOSED. Item 4 CLOSED. The revoke build is clear by source from
`be4f91e51` through `64ce2deca`.** This is the requested narrow follow-up to
relay 951 and its earlier source reviews, not a new guest-execution claim.

## F1 — CLOSED

- Exact upsert: `userland/neo-init/src/desktop_session/permission.rs:766`
  calls `holds_grant`; `userland/libneo/src/grant_store.rs:1519` requires
  scope, resource and rights equality together. A same-scope LOOKUP entry
  cannot satisfy a READ upsert. The new entry retains its own rights at
  `permission.rs:772`; serialization/write failure returns false.
- In-hand lookup: `permission.rs:1808` passes the selected rights into
  `find`; `:1622` uses that same exact predicate. A different-rights entry
  on the same path cannot count as the selected grant.
- Removal and durable absence: `permission.rs:1684` calls
  `grant_store::revoke_grant_exact`, whose predicate is at
  `userland/libneo/src/grant_store.rs:1534`. It removes all exact copies
  while preserving different-rights entries. Both the post-write read at
  `permission.rs:1698` and deferred absence check at `:1596` pass rights
  into `find`. The flush/replace prerequisite still precedes the read.
- Regression tests: `tools/arthur-grant-logic-tests/src/lib.rs:454`
  (`an_upsert_never_merges_different_rights`) distinguishes LOOKUP from READ;
  `:488` (`a_revoke_takes_only_the_exact_grant`) checks that removing READ
  leaves the LOOKUP entry and round-trips the result. See validation below
  for positive and old-rule negative controls.

Remaining consumers checked explicitly:

- **View:** `permission.rs:1544` deduplicates by path and rights; `:1563`
  adds standing obligations by lifetime scope, path and rights. Neither
  compares only scope/path. This-request rows remain separate (`:1572`).
- **History:** `userland/arthur-view-core/src/from_log.rs:58` preserves each
  AllowedAlways event; `:101` changes all active matching path/rights
  events on GrantRevoked. Rights are derived from the logged action. This
  is the existing action-based history model, not a new arbitrary-record
  scope/rights representation.
- **Picker:** `permission.rs:743` tests scope/path plus rights coverage
  before bypassing the picker (`:1008`); this is an authorization subset
  test, not identity equality. A pick uses its selected path (`:1040`),
  action-derived rights (`:666`), and the exact upsert (`:1068`).
- **Crash-recovery read:** `permission.rs:59` completes interrupted record
  replacement before the checked read. `login.rs:385` in the same directory
  tests file existence and completes the rename; it does not compare grants.
  Downstream identity checks use `find` or `holds_grant`; ordinary lending
  uses the rights-aware `recorded` check.
- **Remaining scope/path-only API:**
  `userland/libneo/src/grant_store.rs:1555` deliberately retains the old
  `revoke_grant` predicate. Its production caller is the shell command at
  `userland/neo-shell/src/main.rs:863`; the existing legacy helper tests
  also call it. The WM no longer calls it. None of the four consumers above
  retains that scope/path-only identity comparison. The narrower WM finding
  closes; this is not a claim that the legacy shell API changed.

## Item 4 — CLOSED

The statement at `docs/THINK-2026-12-04-arthur-acts-A0b2.md:308` is accurate
and complete for **regrant supersession in this revoke build**:

1. `permission.rs:1068` selects AllowedAlways only after `record` returns
   true. Exact matching now proves the requested grant is present, either
   already there or successfully written. A new write uses checked write,
   truncate and fsync results (`login.rs:270` in the same directory).
2. `permission.rs:1076` attempts the log append; only `noted && kind ==
   ALLOWED_ALWAYS` ends the matching obligation (`:1081`). Obligation lookup
   itself includes rights (`:358`).
3. Failed recording selects AllowedOnce (`:1072`), which cannot enter the
   supersession branch. Failed logging leaves that branch untaken, revokes
   the temporary cap and attempts to restore the previous record (`:1085`).
   Neither failure supersedes the outstanding obligation. Once and lending
   from record also do not supersede it.

This is a condition on **recording again**, not on every way an obligation
can end: completed hand revokes and confirmed cap disappearance retain
their existing completion paths. Nor does an already-present upsert claim
a fresh fsync. The build under review enables logging through
`userland/neo-init/Cargo.toml:264`; `permission.rs:99` therefore returns the
actual append result. The generic no-log configuration's `note` fallback
(`:103`) is outside this log-enabled claim.

## Scope and unchanged expectations — PASS

The entire one-commit diff touches only the THINK clarification, the two
new grant-logic tests/import, the exact-match helpers/shared rewrite loop,
and the WM's upsert/find/removal/read-back wiring. No other files changed.
The old scope/path API retains its behavior through the shared loop.

All twelve revoke scenarios remain registered at
`tools/xtask/src/login_scenarios.rs:66`: base, done, early, once, overlap,
regrant, upsert, and crash new/unlinked/renamed/undrained/revoked. The complete
scenario file, registration file `tools/xtask/src/main.rs`, and
`userland/neo-init/Cargo.toml` have zero diff across this range, including
all expectations and fault/control feature wiring. For example, crash
restart expectations still distinguish new/undrained from the later cuts
at `login_scenarios.rs:3505`, and still require the sibling grant at `:3528`.
This is source confirmation of unchanged expectations, not twelve VM runs.

## Validation and limits

- `cargo test -p arthur-view-core -p neo-atrium -p picker-core -p action-log-core -p xtask -p arthur-grant-logic-tests`:
  **497 passed, 6 ignored, 0 failed** (22 + 140 + 21 + 13 + 275 + 26).
  Doc-tests passed. Both new tests and the existing regrant-history regression
  passed in this run.
- Old-rule negative controls: in the disposable checkout, temporarily changed
  only the two exact helper predicates back to scope/resource equality,
  retaining the new APIs so the new tests compile. Each named test failed
  independently (exit 101): upsert said “a LOOKUP entry is not a READ grant”;
  revoke found zero survivors instead of one. These are executions against
  the old matching rule, not a claim that the new API names existed in the
  parent commit. Restored the file byte-for-byte; all 26 grant-logic tests
  and its doc-tests passed again.
- `git diff --check beb71f0dd 64ce2deca`: passed. Verified the range contains
  one commit and `be4f91e51` is an ancestor of the reviewed tip.
- No kernel/guest build, QEMU, crash-cut or close-gate run. The twelve VM
  expectations were inspected, not executed. No seat-reported VM results
  are presented as my own.

Semantic search was unavailable; used direct reads and exact searches.
The narrow identity correction introduces no driver, concurrency/SMP
mechanism or new feature. The existing pitfall table remains at
`docs/THINK-2026-12-04-arthur-acts-A0b2.md:520`; its single-threaded-state,
cap-to-record obligation conversion and retained-row claims remain consistent
with `permission.rs:427`, `:1560`, and the always-performed record step at
`:1829`. No new prior-art section is required for this correction.

Cleanup: ran Cargo clean in `.relay-968-review`; after pushing, removed that disposable worktree with its test logs and pruned worktrees; preserved all pre-existing files. No build output was created outside the worker folder.

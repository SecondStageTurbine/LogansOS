<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH: relay 430: #127 S2b browser-closure advisory bumps review, Chad

MODEL: GPT-6-Luna
EFFORT: high

Why this model: a contained dependency change (pins, patch paths and lockfiles in the browser closures), the same kind as S2a's relay 428.

- PR: https://github.com/SecondStageTurbine/LogansOS/pull/127
- Branch under review: `claude/s2b-url-libz` @ `3353fd36`
- Author: the PM (Claude family), so this is the cross-family check.
- RETURN: `Plans/RETURN-2026-12-03-pr127-review-chad.md`, pushed on branch `codex/pr127-review-chad`

```
WORKTREE: E:\AI Automation\workers\chad      (yours alone; never another coder's folder, never the repo root)
BRANCH:   codex/pr127-review-chad             (git fetch origin && git checkout -B codex/pr127-review-chad origin/main)
git fetch origin
git show origin/main:Plans/DISPATCH-2026-12-03-relay-430-pr127-s2b-review.md
git fetch origin claude/s2b-url-libz
```

RAG (semantic code search) is available for this project. Use it for conceptual "where is X done?" questions; grep still wins for exact symbols. Health-check first: `Invoke-RestMethod http://127.0.0.1:8404/health`. If it's down, note that in your RETURN and use direct file reads; the PL manages the RAG. Example query: `$body=@{query='browser closure patch url libz-sys'; top_k=5}|ConvertTo-Json; Invoke-RestMethod -Uri http://127.0.0.1:8404/search -Method POST -Body $body -ContentType "application/json"`

## Checklist

Answer each item pass/fail, with the enforcing `file:line`. Give a concrete input for any fail.

1. **The advisories are fixed.** Using the raw `rustsec/advisory-db` tree (git, never a summarizing fetch), check that RUSTSEC-2026-0544 (libz-sys) and RUSTSEC-2026-0592 (url) are patched by the locked versions in every closure lockfile the PR changes.
2. **No closure is missed.** Check every first-party `userland/*/Cargo.lock` on main (not the vendored crates' own lockfiles) for url < 2.5.9 or libz-sys < 1.1.33. Check any other advisory in the raw tree that applies to a package in those lockfiles, and list it with its patched range.
3. **The vendored trees are the published crates.** Check that `third_party/ot61-browser/vendor/url-2.5.9`, `libz-sys-1.1.33` and `form_urlencoded-1.2.3` match the published crates.io sources (fetched raw), and that the `[patch]` paths in the changed `Cargo.toml`s point at them.
4. **Behaviour changes.** Compare url 2.5.8→2.5.9, libz-sys 1.1.31→1.1.33 (including its bundled zlib) and form_urlencoded 1.2.2→1.2.3 upstream. List any change in API, default features or behaviour the closures could see.
5. **Nothing else changed.** Check that the diff touches only the named pins, patch paths and lockfile entries; no new dependency, no licence change.
6. **Nothing weakened.** No test, budget, timeout or guard changes.
7. **Gate evidence.** Check that CI run 47103116762 is green, on the full tier (all four QEMU shards), on exactly the reviewed head.

## Close condition

Commit `Plans/RETURN-2026-12-03-pr127-review-chad.md` (SPDX header first) and push branch `codex/pr127-review-chad`. A RETURN delivered only in chat doesn't count. Then run the tree-state audit for your worker folder (Dirty = 0, Unpushed = 0).

Disk reclaim: this is a review, and your persistent tree stays. `cargo clean` it if space is short; never delete it.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 457: Atlas, #153, no test-only feature can reach a product image (2026-12-04)

**MODEL** GPT-5.6-Luna, **EFFORT** medium.
Why: it is a light review of one test module. It matters more than its size suggests: it guards every scenario-only
grant in the kernel.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `aa1b51f5` on `claude/ot61-no-test-in-product` (use the PR's current head if it was rebased).
- **What it adds:** `tools/xtask/src/product_features_tests.rs`. It walks `kernel/Cargo.toml`'s `[features]` graph
  from three roots, and fails if any `neo-test*` feature is reachable.

**Items:**
- [ ] **The three roots are the real ones:**
  - `product`;
  - `default`;
  - image A's kernel feature set, exactly as `build_product_image_kernel` in xtask builds it (default, plus
    `PRODUCT_IMAGE_KERNEL_FEATURES`, plus `boot-time`).

  Check that the test reads that list from the same constant the build uses, not from a copy that can drift.
- [ ] **The walk is complete:** it follows every feature a feature enables, transitively. It skips `dep:` entries
  and `crate/feature` entries correctly, and a cycle can't hang it.
- [ ] **It fails closed:** a root that names a feature the manifest lacks fails; a manifest with no `[features]`
  table, or a parse that finds nothing, fails. An empty parse can't pass.
- [ ] **It catches the real case:** with a `neo-test-*` feature added to `product`, directly or two steps away, it
  fails and names the path.
- [ ] **What it doesn't cover:** say whether a test-only path could reach a product image some other way: a
  `cfg` that isn't a feature, a userland crate's own features, or a feature passed on the command line by another
  xtask subcommand. Anything you find is a note for the PM, not a fail of this PR.
- [ ] **It runs in CI's host job.**

**RETURN:** `Plans/RETURN-2026-12-04-pr153-no-test-in-product-review-atlas.md` on
`codex/pr153-no-test-in-product-review-atlas`
(`git fetch origin && git checkout -B codex/pr153-no-test-in-product-review-atlas origin/main`).

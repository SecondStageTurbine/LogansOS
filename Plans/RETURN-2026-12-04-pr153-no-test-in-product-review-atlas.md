<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 457 — #153 no test-only feature in a product image

Reviewed head `aa1b51f5f79cab34bc16a8004ecf32f0a8c9a064` on
`claude/ot61-no-test-in-product`, against the dispatch checklist.

1. **PASS — the three roots are the real ones.** The test starts from `product`
   and `default`, and constructs image A as `default`, `boot-time`, plus
   `crate::PRODUCT_IMAGE_KERNEL_FEATURES` (`tools/xtask/src/product_features_tests.rs:116-121`).
   The image list is the build's shared constant, not a copy: the constant is
   at `tools/xtask/src/main.rs:8368-8460`, and
   `build_product_image_kernel_with` consumes it at `:8504-8514`.

2. **PASS — the walk is complete.** `closure` follows every bare feature name
   transitively, skips `dep:` and `crate/feature` entries, and terminates on
   cycles through its `seen` set (`tools/xtask/src/product_features_tests.rs:79-97`).
   The hand-written test verifies the two-step case and both skip forms at
   `:138-163`.

3. **PASS — it fails closed.** The real-manifest test requires parsed `product`
   and `default` roots and at least one `neo-test-*` feature, then requires every
   root to exist before walking (`tools/xtask/src/product_features_tests.rs:103-135`).
   Thus a missing `[features]` table, an empty parse, or a missing root cannot
   pass.

4. **PASS — it catches the real case.** A directly reachable or transitively
   reachable `neo-test*` feature is collected by `test_features` and fails the
   root assertion with the offending feature names and root
   (`tools/xtask/src/product_features_tests.rs:99-101,129-134`). The fixture
   proves a leak two steps away at `:141-160`.

5. **PASS — scope notes, not failures of this PR.** A product-only path through
   a non-feature `cfg`, a userland crate's own feature graph, or a feature
   supplied on the command line by another xtask subcommand is outside this
   kernel `[features]` reachability check. Those are PM follow-ups; this PR's
   stated guarantee is the kernel feature graph used by the three product roots.

6. **PASS — it runs in CI's host job.** `product_features_tests` is registered
   under `#[cfg(test)]` in `tools/xtask/src/main.rs:89-93`, and the CI
   `host-checks` job runs `cargo test --workspace --exclude neoplutarch-kernel`
   (`.github/workflows/ci.yml:927-932,1013-1017`), which includes the xtask
   host tests.

## Review outcome

All six checklist items pass. No local test run was performed; this is a source
review of the specified PR head.

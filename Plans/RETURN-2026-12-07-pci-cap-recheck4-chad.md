<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PCI capability re-check 4 (Chad, relay #816)

**Verdict: item 1 closed; item 2 open; item 3 closed.**

Reviewed `claude/pci-cap-extent-check`, exactly `3832a752b..8cd7b5fbe` (the two named test-only commits), and confirmed that PR #208 head `925080c87` on `claude/pci-cap-extent-rebased` has the same test-file tree. The RETURN branch starts at `origin/main` `2cf536486`.

## Checklist

1. **Closed — exact configuration-write traces are enforced.** `tools/pci-logic-tests/src/lib.rs:748-780` records every fake configuration write as `(offset, width, value)` in order. The MSI success test asserts the complete 64-bit/no-mask trace at `:854-876`, and `msi_setup_writes_the_previous_trace_in_every_form` asserts all four MSI forms at `:880-924`; MSI-X success asserts its sole configuration write at `:966-976`. A changed or reordered write fails these assertions. Refusal helpers also verify the single silencing write at `:801-806`.

2. **Open — trap bank and discriminating tests are present, but source-date support is incomplete.** PR #208's body section `## Trap bank (PCI capability handling)` has a trap/source/test table, and each listed trap maps to tests in `tools/pci-logic-tests/src/lib.rs` (for example the exact success traces at `:880-924`). The body also states the licence context: no BSD source was read and Linux EHCI material was GPL and not copied. However, the body’s `Sources:` paragraph names PCI Local Bus 3.0 and PCI Bus Power Management Interface 1.2 without an explicit publication or access date; the `rg` check of the fetched body found no date/year. Under the standing dispatch’s licence-and-date requirement, this item remains open until dates are supplied.

3. **Closed — range scope is test-only and one-file.** `git diff --name-status 3832a752b..8cd7b5fbe` reports only `M tools/pci-logic-tests/src/lib.rs`; the diff is 72 added lines. The rebased head’s blob for that file is identical to `8cd7b5fbe` (`c8619531843c2e363a38a4ff4692fbaca9ad8f69`).

## Validation

Ran `cargo test --manifest-path tools/pci-logic-tests/Cargo.toml` at rebased head `925080c87`: 32 tests passed, 0 failed; doc-tests passed (0 tests). No QEMU, kernel build, clippy, or close-gate run was performed. The semantic-search endpoint at `127.0.0.1:8404/health` was unavailable, so I used direct Git/file reads. PR data was fetched with the GitHub REST API because `gh` is not installed.

Removed the throwaway worktree `/home/logans/workers/chad-pci-recheck4` and its cleaned Cargo target; no other build output or worktree was created.

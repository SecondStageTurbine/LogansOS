<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay #766: `sak-lock` desktop build guard

**Reviewer:** Chad (Codex)
**Review branch:** `codex/sak-lock-guard-chad`
**Reviewed branch:** `claude/sak-lock-guard`
**Reviewed range:** `968cfc5b1..02c15b0f3` (one commit, `02c15b0f3`)
**Overall verdict: PASS.**

## Checklist

1. **PASS — the condition is exactly the broken combination.** `kernel/src/main.rs:42-48` requires all three conditions: `sak-lock`, `desktop-session`, and absence of `atrium-pointer-forward`. `sak-lock-route` supplies both `sak-lock` and `atrium-pointer-forward` (`kernel/Cargo.toml:1105-1109`), so any configuration including it is accepted. A bare `sak-lock` without `desktop-session` is accepted. `sak-grants` implies `sak-lock` (`kernel/Cargo.toml:1110-1113`), so a desktop `sak-grants` build without the pointer route is caught as required.

2. **PASS — no current CI, scenario kernel, or shipped image builds the refused combination.** The CI kernel matrix's SAK entry uses `sak-grants,sak-lock-route`, not the refused set (`.github/workflows/ci.yml:1632-1639`); its separate `atrium-logic-tests` `sak-grants` command is a host test, not a kernel build (`.github/workflows/ci.yml:1120-1123`). The product image includes `sak-lock` and `sak-lock-route`, with the route's pointer dependency (`tools/xtask/src/main.rs:9455-9459`, `:9528-9533`). The lock/login scenario feature sets use `sak-lock-route` (`kernel/Cargo.toml:1296-1303`), and the remaining lock scenarios do likewise (`:1307-1312`). The xtask desktop kernel build has only `desktop` by default or adds `atrium-pointer-forward` for pointer mode; it does not add `sak-lock` (`tools/xtask/src/main.rs:31140-31148`).

3. **PASS — the diagnostic is actionable.** `kernel/src/main.rs:47-48` names the missing `atrium-pointer-forward` feature and explicitly recommends adding `sak-lock-route`; it also explains the swallowed Super+L consequence.

4. **PASS — scope is limited.** `git diff --stat 968cfc5b1..02c15b0f3 -- kernel/src/main.rs` reports only `kernel/src/main.rs | 17 +++++++++++++++++`; the range contains one commit and no other changed file.

## Verification

- Fetched `origin` and read `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md` from `origin/main` as requested.
- Reviewed the pinned commit and feature definitions directly; no production or scenario files were changed by this review.
- `git diff --check 968cfc5b1..02c15b0f3` passed.

Disposition: **PASS; no changes requested.**

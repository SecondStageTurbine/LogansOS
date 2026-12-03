<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 428: Chad, a review of S2a (#125, advisory bumps in the root workspace)

**MODEL** GPT-6-Luna, **EFFORT** high. Why: a lockfile-only change, but one crate (heapless) compiles into the kernel
through smoltcp and two are in the TLS path, so the versions and their changes need checking, not just the numbers.

- **Head:** `6d42caaf` on `claude/s2a-advisory-bumps`, on `main` `d1b1cb1`. Full four-shard gate dispatched on the
  branch. Plan step S2 of `Plans/PLAN-2026-12-02-robustness-survey.md`.

Pass or fail with the enforcing source (the crate file at the version, from the raw crate or upstream git), and a
concrete input for any fail:
1. [ ] Each advisory the PR body lists is real and fixed by the new version: read the advisory files in
   `rustsec/advisory-db` (raw, via git) and compare their `patched` ranges with the new versions.
2. [ ] No other advisory in `rustsec/advisory-db` applies to any crate in the root `Cargo.lock` at its new version,
   apart from `rustls-webpki` 0.102.8, which the PR names as not fixed. List any you find.
3. [ ] The bumps don't change behaviour we rely on: read the changelogs or diffs between old and new for rustls
   (0.23.40 → 0.23.47) and heapless (0.9.3 → 0.9.4), and name any API or default that changed.
4. [ ] smoltcp 0.13.1 uses only `heapless::Vec` and `heapless::LinearMap`, so none of the lock-free types the
   heapless advisories name are on our kernel path.
5. [ ] No new dependency and no licence change: the lockfile diff touches only these four packages.
6. [ ] Was anything weakened? (CLAUDE.md, 2026-12-02.)

**RETURN:** `Plans/RETURN-2026-12-03-pr125-review-chad.md` on `codex/pr125-review-chad`. Commit it and push it.

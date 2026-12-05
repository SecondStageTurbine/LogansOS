<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 518: #177 round 2, Jarvis re-checks his own findings (2026-12-05)

**MODEL** GPT-6.1-Sol, **EFFORT** medium. Why: a narrow re-check of the reviewer's own earlier findings (relay 516).

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push the RETURN to its branch
(`git fetch origin && git checkout -B codex/pr177-round2-recheck-jarvis origin/main`).

- **Head:** `465013586` on `claude/arthur-store-gate`, rebased on `main` `2f3ed25`. Full-alone run
  https://github.com/SecondStageTurbine/LogansOS/actions/runs/47482323283 (the PM checks it before landing).
- **Your round-1 RETURN:** `Plans/RETURN-2026-12-05-pr177-gate-review-jarvis.md` on `main`. Dexter's security read
  (`Plans/RETURN-2026-12-05-pr177-gate-security-dexter.md`) was PASS on all five.
- **The PR comment listing what changed:** https://github.com/SecondStageTurbine/LogansOS/pull/177#issuecomment-7432418833

## Checklist
- [ ] **Kernel-behaviour tests** exist and each fails under its mutation: the `complete_grant` kind arm (a direct
  leg in `arthur_store_gate`), FAT matching (`fat_matches` is the kernel's own function; host KAT plus a rust-fatfs
  fixture with a later `ARTHUR~1`/`SYSTEM~1` entry), the ancestor walk (`subtree_holds_private`, called by the
  kernel), and feature-off equality (`store_check` against `.system`'s old rule, written independently).
- [ ] **ENOSYS sweep:** with the feature off the syscall returns -38 for the bad-pointer argument sets and creates no
  handle; with it on the raw call reaches the implemented arm.
- [ ] **Concurrency table** in the PR body: each row has a discriminator that exists at this head
  (`neofs_dir_ops_arthur`, the xtask check `store_cap_table_reads_run_with_interrupts_off`, the spawn-inherit legs,
  the root cap that can't be closed or revoked from userland).
- [ ] **Binding is byte-exact**, the THINK's §1.2/§1.3/§1.5 say so, and a KAT pins it.
- [ ] **Control coverage:** every cap-less leg runs under the control and the scenario fails as designed.
- [ ] **The neo-init flush on every path** (the frame-leak fix) changes no behaviour except the flush.
- [ ] The prior-art section the build needed (the CP table) is present and its claims hold.
- [ ] Nothing weakened since `2b9aef9b`: no test, assert or gate removed.

Your earlier item 7 (the Files root volume) is deferred by agreement to the Files commit after #155; don't fail it here.

**RETURN:** `Plans/RETURN-2026-12-05-pr177-round2-recheck-jarvis.md` on `codex/pr177-round2-recheck-jarvis`.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 478: Dexter, a re-read of the kernel gate design for Arthur's private tree (2026-12-04)

**MODEL** DeepSeek. A design re-read before any code; still the security read of the design.

**Read:** the revised design on PR #167: `git fetch origin claude/arthur-gate-think-r2 && git show
FETCH_HEAD:docs/THINK-2026-12-04-arthur-private-tree-gate.md` (head `38127dbe`). The PR body maps each of your
relay-471 findings to the section that answers it. Your last RETURN:
`Plans/RETURN-2026-12-04-arthur-tree-gate-design-dexter.md`.

**Items:** for each of your six failed items (1, 2, 4, 5, 8, 9), PASS or FAIL against the revised text, with the
section, and a concrete input for any fail. Then check the design's main new decisions:
- [ ] **The cap names one tree by path, not by inode,** because a NeoFS directory gets a new identity on every
  write (`kernel/src/fs/neofs/dir_ops.rs`, as cited). Check the citation, and say whether a path binding plus the
  rename rule below keeps the bound path naming the same tree.
- [ ] **The mint:** only inside `sys_spawn`, on an explicit flag, when the caller holds the root directory cap and
  the every-tree cap and passes exactly one private-scoped directory cap. Spawn and grant refuse the cap by its
  kind. Say whether any route obtains it without the session root's authority.
- [ ] **A directory rename** by a caller without the every-tree cap walks the moved subtree and is refused if it
  finds a private name. Say what that walk costs on a large tree and whether it can be made to stall the caller.
- [ ] **Names fold case like FAT and are otherwise compared as bytes;** nothing normalises Unicode. Say whether two
  names that render the same can still reach the tree.
- [ ] **Files gets its `/neofs` root only together with `arthur-store`** in the same image.
- [ ] **The PM's answers to its new questions:** Q3, yes: `.system` gets the same case fold, in the same build, in
  its own commit with its own KATs. Q4, yes: both requirements (the broker never renames a live account's home or
  its parent; each session is handed a cap on its own home only) go into the L3 dispatch. Say if either is wrong.

**RETURN:** `Plans/RETURN-2026-12-04-arthur-gate-design-reread-dexter.md` on
`codex/arthur-gate-design-reread-dexter` (`git fetch origin && git checkout -B codex/arthur-gate-design-reread-dexter origin/main`).
Start it with one line saying this is the security read of the design.

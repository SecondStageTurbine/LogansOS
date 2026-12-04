<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 471: Dexter, a design and security read of the kernel gate for Arthur's private tree (2026-12-04)

**MODEL** DeepSeek. This is a design read before any code: one kernel path rule and one capability. It is the
security read for the design; the author is a Claude seat, so yours is from a different model family.

**Read:** `git fetch origin && git show origin/main:docs/THINK-2026-12-04-arthur-private-tree-gate.md`, and the
existing gate it is modelled on: `is_system_store_path` and `system_store_check` in `kernel/src/fs/mod.rs` and
`kernel/src/arch/x86_64/syscall.rs`, and `scope_contains` in `kernel/src/fs/mod.rs`.

**Background:** your relay-458 review and the relay-463 security read found that any program given a scope on
`/neofs` can read, rename and delete Arthur's memory under `/neofs/.arthur`, because nothing in the kernel
protects that tree. `.system` is protected by a path rule plus a capability that can't be delegated. The design
proposes the same for `.arthur`. Until it lands, the Files app is rooted at `/neofs/Documents`.

Answer each item pass or fail against the design text, with the section, and give a concrete input for any fail.
1. **The rule is complete.** Every kernel path that can reach an object under the tree is covered: open by path,
   every directory-handle operation (`readdir`, `stat_at`, `mkdir_at`, `unlink_at`, `rename_at` in **both**
   directions, replace), an open relative to a handle already inside the tree, and a rename that moves the tree
   itself or its parent. Name any path the design leaves out.
2. **The capability can't spread.** Only Arthur's spawn carries it; it can't be granted, inherited by a child, or
   obtained through a scope. Say what a process Arthur launches gets.
3. **Arthur loses nothing it needs,** and gains nothing: with the gate on, Arthur's reach is what it is today.
4. **It survives the planned move** of the tree under `/neofs/home/<account>/`: the rule is stated so the path can
   change without a second design, and one account's Arthur can't reach another account's tree.
5. **Path forms:** case, a trailing slash, `.`/`..` components, a long path, and a name that differs only in
   Unicode normalisation can't reach the tree around the rule. The design normalises before it matches.
6. **What other programs see:** the name is hidden from listings, or listed and refused. Say which the design
   chooses, whether that is consistent with `.system`, and that a listing of the parent can't fail because of it.
7. **The alternative in §2** (a scope-rooted rule with no new capability) is rejected for a sound reason.
8. **The invariant** it extends is named, the ledger doesn't grow without a reason, and the kill-switch (feature
   off is the previous kernel, bit for bit) is stated. Say what "off" means once a volume was written with it on.
9. **The gate in §6** has a discriminator for each of items 1 to 5, including a negative test that an ordinary
   scope on `/neofs` is refused, and the byte-level equality with the feature off.
10. **The two open questions** (§7): the PM took both recommendations (Files refuses the reserved names with a
    plain message; Files returns to `/neofs` when this lands, and to the account's home later). Say if either is
    wrong.

**RETURN:** `Plans/RETURN-2026-12-04-arthur-tree-gate-design-dexter.md` on
`codex/arthur-tree-gate-design-dexter` (`git fetch origin && git checkout -B codex/arthur-tree-gate-design-dexter origin/main`).
Start it with one line saying this is the security read of the design.

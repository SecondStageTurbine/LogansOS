<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 516-517: #177, the kernel gate for Arthur's private tree (2026-12-05)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

- **Head:** `2b9aef9b` on `claude/arthur-store-gate`. Its full tier is running; the PM checks it before landing.
- **Design (landed and reviewed three times):** `docs/THINK-2026-12-04-arthur-private-tree-gate.md` on `main`. Its
  §1.7 is the nine-point ABI checklist for the new syscall; the PR body answers it item by item and has the CP table.
- **What it adds:** a capability kind `Handle::ArthurStore` (kind 21) bound to one tree; an every-tree cap at the root
  path; a new syscall `SYS_SPAWN_ARTHUR_STORE` (`0x1C2`); the private-tree check at open, model load, the directory
  operations and readdir; the ancestor walk on a directory move; refusal of the new kind at spawn, grant, try-grant,
  `complete_grant` and derive. The WM now spawns Arthur through the new syscall.

## Section 516: Jarvis, the code and the new syscall's ABI
**MODEL** GPT-6.1-Sol, **EFFORT** high. Why: a new syscall and a new capability kind in the kernel.
- [ ] **§1.7, all nine points:** answer each against the code, not the body's claims.
- [ ] **The rule is applied on every path the design names:** open by path and by handle, model load, each
  directory operation (`readdir`, `stat_at`, `mkdir_at`, `unlink_at`, `rename_at` both ways, replace). Name any path
  that reaches an object under a private tree without the check.
- [ ] **The ancestor walk** runs in the read phase before the lock, is bounded, and refuses a move of a folder that
  holds a private tree. Say what bounds it on a large tree.
- [ ] **The case fold** is one shared function used by the path rule and FAT's lookup; FAT refuses a reserved short
  name.
- [ ] **Kill-switch:** with `arthur-store` off, the syscall returns `ENOSYS` and nothing else changes. The SystemStore
  try-grant arm, in its own commit, closes a real gap and changes nothing else.
- [ ] **Concurrency:** the CP table in the body covers the walk against concurrent renames and the cap's lifetime
  across spawn; each row has a discriminator.
- [ ] Nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-pr177-gate-review-jarvis.md` on `codex/pr177-gate-review-jarvis`.

## Section 517: Dexter, the security read
**MODEL** DeepSeek. You read the design three times. Start with one line saying this is the security read.
1. **No route obtains the cap without the session root:** the mint's conditions as built, and refusal by kind at
   every transfer (spawn, grant, try-grant, `complete_grant`, derive). Try a GRANT-carrying cap through each.
2. **The account boundary** comes from the cap's bound tree, not from a path the caller supplies.
3. **A process with an ordinary `/neofs` scope** can't open, list, rename or move anything inside a private tree,
   and the raw `/neofs` listing still shows the `.arthur` row (the design's choice).
4. **Aliases:** case, FAT short names, `.`/`..`, trailing slashes and long paths can't reach a tree around the rule.
5. **The test-only features** reach no product image.
**RETURN:** `Plans/RETURN-2026-12-05-pr177-gate-security-dexter.md` on `codex/pr177-gate-security-dexter`.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: a kernel gate for Arthur's private tree (`.arthur`)

**Seat J, 2026-12-04.** Asked for by the PM's ruling on relay 463 item 6 (#155): option (b), its own rung after
#155. Tracked under OT-88 (Files' root) and OT-125 (Arthur acts).

**The one-line finding.**
- **The gap:** nothing in the kernel keeps a process out of `/neofs/.arthur` if it holds any scope above it.
  - Arthur's memory, grants and undo copies live there (`libneo::ARTHUR_SCOPES`, `lib.rs:1239`).
  - A scope on `/neofs` contains it, by the K1b component rule (`kernel/src/fs/mod.rs`, `scope_contains`).
  - So #155 had to root Files at `/neofs/Documents` for now.
- **The precedent:** the kernel already closes `.system` this way. A path rule (`is_system_store_path`) is checked
  on every open and every directory-handle op (`system_store_check`, `syscall.rs:10184`). It refuses with `EPERM`
  unless the caller holds a `SystemStore` cap, which only the session root is minted.
- **The proposal:** do the same for `.arthur`, with a cap that only Arthur's spawn carries, and that Arthur cannot
  pass on.

## 1. The rule

**Which paths it covers.** A path is in Arthur's private tree when one of its normalized components is exactly
`.arthur` (`is_arthur_store_path`).
- `/neofs/.arthur/memory/x` is covered.
- `/neofs/home/<account>/.arthur/grants.json` is covered too: that's the layout the login THINK plans
  (`docs/THINK-2026-10-27-ot66-login-session.md:458-459`).
- `/neofs/.arthurx` and `/neofs/Documents/arthur` are not.
- Normalization comes first, as for `.system` (`normalize_absolute_path`), so `//`, `/./` and `/x/../` can't slip
  past.
- **Why any component, and not only a mount's top level:** the rule must survive the move to per-account homes
  without a kernel change. The cost is that a user folder named exactly `.arthur` anywhere becomes private.
  - Files' name policy refuses to make or rename to that name (`files-core` `name.rs`, a one-line rule with a KAT).
  - An existing one becomes unreachable to Files and readable only to Arthur and the session root.
  - That is the safe direction.

**Who passes.** A caller passes only if it holds an `ArthurStore` cap with `USE` and its one semantic right
`STORE`.
- It's a new `Handle` kind, `KIND_ARTHUR_STORE = 21` in `handle_info`.
- **The session root** is minted one by the kernel root path, as for `SystemStore`. It needs one to make Arthur's
  folders, to open his memory folder for his spawn, and for the WM-owned undo copies Seat L is moving.
- **Arthur** is spawned with a copy derived to `USE` and `STORE` only: no `GRANT` and no `DERIVE`. So he can't hand
  it on, and a process he spawns doesn't inherit it. `sys_spawn_impl` already refuses to pass a non-file handle
  without `GRANT`.
- **Nobody else ever holds one.** Files, the editor, the browser, the terminal and every probe app are spawned
  without it.

**Where it is checked:** at every site that checks `SystemStore` today, by generalizing `system_store_check` to a
`private_tree_check` that tests both rules.
- `open_path_and_install` (`syscall.rs:7299`): every root-form open, and every create.
- `model_load_path` (`:3606`): a model load by path.
- `dir_op_handle` (`:7962`): `stat_at`, `mkdir_at`, `unlink_at` and `rename_at`. The path checked is the handle's
  scope path joined with the name, so a `/neofs` scope naming `.arthur` is refused.
- **`rename_at`'s destination too.** `sys_rename_at_impl` already runs `dir_op_handle` on both sides
  (`syscall.rs:8026` and `:8030`). So renaming a file *into* `.arthur`, or a folder *to* the name `.arthur`, is
  refused by the same rule, and nobody can plant content in Arthur's tree. The scenario pins this.
- `readdir` is not gated. A listing of `/neofs` still names `.arthur`. Files' `stat_at` on it is refused, and since
  #155 Files skips an entry it can't stat instead of failing the listing. The name is not a secret; its contents
  are.

## 2. Alternative considered: a scope-rooted rule with no new cap

Under this rule, a path beneath a `.arthur` component opens only through a scope at or beneath that `.arthur`, or
for the root cap.
- **For:** it adds no `Handle` kind. Arthur's spawn scope (`/neofs/.arthur`) already passes it.
- **Against:**
  - It changes what a K1b scope means: one scope would reach some of its subtree and not the rest.
  - It ties "may read Arthur's memory" to "holds a scope rooted there". Any future grant of such a scope (a
    picker pick inside `.arthur`, a lend from Arthur) then confers the private tree with no separate authority to
    revoke.
- **Recommended: the cap.** It's the shape the kernel already has for `.system`. It reviews as a copy of a reviewed
  pattern, and the authority is one object that can be revoked.

## 3. The invariant

**No new ledger row: this extends I-15** ("file handles are first-class capabilities": a derived, granted or
inherited file handle carries a subset of its parent's rights).
- What a scope confers is now also bounded by a cap the holder must separately hold, as `.system` already is. The
  ledger has no row for `SystemStore` either: it was shipped under the same reading.
- The guard ships in the same build (Rule 2):
  - the path-rule KATs;
  - the cap's mapping row in `file_cap_logic`'s oracle, which must stay exhaustive;
  - the scenario below.
- If the PM reads it as a new invariant, the I-14/I-15 page-fit alarm applies first (`complexity-governance.md`
  §1).

## 4. Kill-switch

The feature is `arthur-store`, default off (Rule 1).
- **Off:** `is_arthur_store_path` is never called, no cap is minted, and `private_tree_check` is
  `system_store_check`. That's today's behaviour, bit for bit.
- **The proof:**
  - a host KAT that the generalized check with the switch off answers exactly as `system_store_check` for every
    path in the KAT table;
  - every existing scenario unchanged.
- **The revert-check:** a `neo-test-arthur-store-control` feature makes every process pass, the
  `neo-test-mount-authority-control` precedent. It shows the scenario's refusals come from the rule and not from
  something else.

## 5. What Files, Arthur and the picker see afterwards

- **Files** goes back to rooting at `/neofs` (the owner's whole space), or at the account home once L3 lands.
  - `.system` and `.arthur` are named by `readdir`, refused by `stat_at`, and skipped by the listing, so the
    owner doesn't see them.
  - Files can't open, rename, delete, copy out of, or plant into either.
- **Arthur** is unchanged: his spawn scopes are the same, and the cap he now also carries is what the new check
  asks for.
  - His own `sys_open` probes of other places stay refused as before.
  - A process he spawns can't reach his tree.
- **Seat L's picker** reads from the WM's own root and already hides `.system/` and `.arthur/` by name (Arthur-acts
  THINK §A0.1).
  - The WM holds the cap, so the hiding stays a WM policy, not a kernel refusal. It has to: the WM is what manages
    Arthur's tree.
  - A pick can't land inside `.arthur`, because the picker never lists it. If one ever did, the lent handle would
    still need the cap for directory ops, and only Arthur and the WM hold it.

## 6. The gate

**Host KATs:**
- the path rule over a table, each case both ways:
  - `/neofs/.arthur`, `/neofs/.arthur/memory/x` and `/neofs/home/a/.arthur/g`;
  - `/neofs//.arthur`, `/neofs/./.arthur/x` and `/neofs/x/../.arthur`;
  - `/neofs/.arthurx`, `/neofs/Documents/arthur`, `/.arthur`, `.arthur` with no leading `/`, and a 47-byte name
    ending `.arthur`;
- the cap's derivation: `USE`/`STORE` only, and a refused `GRANT` and `DERIVE`;
- the switch-off equality.

**A QEMU scenario, `arthur_store_gate`**, with Files rooted back at `/neofs` on the scenario's own image:
- Files' listing has no `.arthur` row;
- Files' root-form open of `/neofs/.arthur/memory/files-probe.txt` is `EPERM`;
- through its `/neofs` scope, `stat_at`, `unlink_at` and `rename_at` on `.arthur` are each `EPERM`;
- renaming a file of Files' *into* `.arthur`, and a folder of Files' *to* `.arthur`, are both `EPERM`;
- Arthur, in the same boot, still writes and reads back a memory record;
- the control build passes every one of Files' attempts, which shows the refusals are the rule's.

**Reviews:**
- a cross-family code review of the kernel diff;
- a security read, DeepSeek or Daybreak Blue first, with Muse last, per J.c.'s current rule;
- the AAG: kernel-touching, though not the SMP core.

**Prior art:**
- The pitfall bank doesn't apply: no new lock, atomic or cross-CPU path. The check runs where `.system`'s does,
  under the same handle-table lock.
- The trap-mining pass is `.system`'s own history: the normalization cases, and the destination side of a rename
  (already checked for `.system`, and pinned here for `.arthur`).

## 7. Open questions for the PM

- **Q1. Files' name rule.** Should Files refuse to make or rename to `.arthur` and `.system`?
  - Without it, an owner who names a folder `.arthur` finds it vanish from Files.
  - **Recommended: yes**, with a plain message row: "That name is reserved."
- **Q2. Where Files roots after this lands:** `/neofs` until L3's per-account home, then the home.

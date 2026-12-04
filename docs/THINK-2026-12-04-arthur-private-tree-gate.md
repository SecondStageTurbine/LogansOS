<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: a kernel gate for Arthur's private tree (`.arthur`)

**Seat J, 2026-12-04.** Asked for by the PM's ruling on relay 463 item 6 (#155): option (b), its own rung after
#155. Tracked under OT-88 (Files' root) and OT-125 (Arthur acts).

**Revision 2 (after Dexter's design read, relay 471,
`Plans/RETURN-2026-12-04-arthur-tree-gate-design-dexter.md`: 4 pass, 6 fail).** The shape stays: a path rule
plus a cap that can't be passed on. What changed, by finding:

| Finding | What was missing | Where it is now |
|---|---|---|
| F1 (item 1) | `readdir` through a handle inside the tree; renaming an *ancestor* of a tree | §1.3, §1.4 |
| F2 (item 2) | How and where the cap is minted, so that a name can't get it | §1.2 |
| F3 (item 4) | The account boundary, and where it comes from | §1.2 (the cap is bound to one tree), §1.5 |
| F4 (item 8) | What "off" means for a volume written with the gate on; Files' root tied to the feature | §4 |
| F5 (item 5) | Case and Unicode handling, against what the filesystems actually do | §1.1 |
| F6 (item 9) | The missing gate legs | §6 |

Dexter's passes (items 3, 6, 7, 10) stand. Their notes are folded in: §1.6 (Arthur's scopes), §5 (other
listers), §2 (the move), and §7 (Q1 and Q2's conditions).

**The one-line finding.**
- **The gap:** nothing in the kernel keeps a process out of `/neofs/.arthur` if it holds any scope above it.
  - Arthur's memory, grants and undo copies live there (`libneo::ARTHUR_SCOPES`, `lib.rs:1239`).
  - A scope on `/neofs` contains it, by the K1b component rule (`kernel/src/fs/mod.rs`, `scope_contains`).
  - So #155 had to root Files at `/neofs/Documents` for now.
- **The precedent:** the kernel already closes `.system` this way. A path rule (`is_system_store_path`) is checked
  on every open and every directory-handle op (`system_store_check`, `syscall.rs:10184`). It refuses with `EPERM`
  unless the caller holds a `SystemStore` cap, which only the session root is minted.
- **The proposal:** do the same for `.arthur`, with a cap that is bound to one tree, is minted by the kernel only
  at a spawn the session root asks for, and can't be passed on.

## 1. The rule

### 1.1 Which paths it covers, and how names compare

A path is **private** when one of its normalized components names `.arthur` (`is_arthur_store_path`). Its
**tree** is the path up to and including that component.
- `/neofs/.arthur/memory/x` is private; its tree is `/neofs/.arthur`.
- `/neofs/home/<account>/.arthur/grants.json` is private too: that's the layout the login THINK plans
  (`docs/THINK-2026-10-27-ot66-login-session.md:458-459`). Its tree is `/neofs/home/<account>/.arthur`.
- `/neofs/.arthurx` and `/neofs/Documents/arthur` are not private.
- **Syntax first.** `normalize_absolute_path` (`kernel/src/fs/mod.rs:2464-2483`) folds `//`, `/./` and `/x/../`
  and drops a trailing slash before the rule looks at components.
- **Why any component, and not only a mount's top level:** the rule must survive the move to per-account homes
  without a kernel change. The cost is that a user folder named `.arthur` anywhere becomes private. Files' name
  policy refuses that name (§7 Q1); an existing one becomes unreachable to Files. That is the safe direction.

**How a component is compared (F5).** What the filesystems do, read at `79a728cd8`:
- **NeoFS compares names byte for byte** (`entry.name == *part`, `kernel/src/fs/neofs/inode.rs:359`). `.ARTHUR` is
  a different directory there.
- **FAT folds case**, by Unicode uppercase, character by character (`same_name`, `kernel/src/fs/fat.rs:313-319`).
  On a FAT volume, `.ARTHUR` and `.Arthur` open `.arthur`.
- **Nothing normalizes Unicode.** Neither the VFS, nor NeoFS, nor FAT applies NFC or NFD. So `.arthur` spelled with
  a decomposed or look-alike character is a different name on every filesystem in the tree.

**The rule:**
- **It folds case exactly as FAT does** (`char::to_uppercase` on both sides), and otherwise compares bytes.
  - Folding is the strict direction: on NeoFS it makes `.ARTHUR` private too, though it could never reach the
    tree.
  - It means no case-folding volume mounted inside a tree, or above one, can alias the tree's name.
- **It does not normalize Unicode,** because no filesystem here does: a name that differs in bytes after the case
  fold is a different directory everywhere.
- **The condition this rests on:** a filesystem that normalizes Unicode (or folds case differently from FAT) must
  not be mounted until the rule applies the same normalization. This is a mount-authority rule. Only the session
  root can mount (`mount-authority`), and the build adds a comment and a KAT at `is_arthur_store_path` saying so.

The same FAT alias exists for `.system`, which compares exact bytes today. That's §7 Q3, not this build.

### 1.2 The cap: bound to one tree, minted only by the kernel at a spawn the session root asks for (F2, F3)

**Kind and rights.**
- A new `Handle` kind, `ArthurStore { cap_id, rights, tree }`, reported as `KIND_ARTHUR_STORE = 21` by
  `handle_info`.
- Its rights are `USE` and one semantic right, `STORE`: **no `GRANT` and no `DERIVE`**, ever.
- It sits in `sched::process` next to `SystemStore` (`process.rs:1059`), not in `file_cap_logic` (which maps
  `Handle::File` rights only).
- **`tree`** is either:
  - **one tree**: the normalized path of one `.arthur` directory, e.g. `neofs/.arthur`. This is Arthur's copy;
  - **every tree**: the session root's copy.

**Who passes the check.** A caller passes for a private path when it holds an `ArthurStore` whose `tree` is
*every tree*, or equals the path's tree under §1.1's comparison.
- An `ArthurStore` bound to `/neofs/home/a/.arthur` does not pass for `/neofs/home/b/.arthur/x`, whatever scopes
  its holder has.
- That is the account boundary for Arthur: **it comes from the cap, not from his scopes** (F3). §1.5 covers what
  keeps the bound path pointing at the same tree.

**The session root.**
- It is minted the *every-tree* cap on the kernel root path, as for `SystemStore` (`process.rs:1476`).
- It needs it to make Arthur's folders, to open the scope it passes to his spawn, and for the WM-owned undo copies
  Seat L is moving.
- It is trusted with every tree, as it already is with `.system` and with `/` itself (`root_dir_cap()`,
  `process.rs:1382-1392`). It is the WM; there is no process above it to protect a tree from.

**The mint: Arthur's copy is made only inside `sys_spawn`, and only when all of these hold** (F2).
1. **The spawn asks for it explicitly.** `SPAWN_FLAG_ARTHUR_STORE`, a new bit in the spawn call's flags; the build
   picks the exact encoding. The kernel never mints one because of the child's executable name: names are
   resolved with no ACL (`spawn_user_by_name`, `process.rs:4727-4736`), so a name-keyed mint is the spread Dexter
   found.
2. **The caller holds the `/` `RootDirCap`** (scope `""`), which is minted only into the session root.
3. **The caller holds the every-tree `ArthurStore`.**
4. **The inherited handles include exactly one directory cap whose scope is private** (at or beneath a tree). The
   minted cap's `tree` is that scope's tree. So the cap is bound to the tree the child is actually given, and
   "Arthur's tree" never has to be guessed from a name.

**What fails at the mint, and with what:**
- A spawn with the flag that fails any of the four is refused with `EPERM`, and nothing is spawned.
- A spawn without the flag mints nothing, whatever it passes.
- **Arthur can't mint one for a child:** he holds no `/` cap (condition 2), and his copy is bound, not every-tree
  (condition 3).
- **A `/neofs`-scoped process can't mint one either:** it fails conditions 2 and 3, and it can't open a private
  scope to pass (condition 4), because opening one is gated (§1.3).

**What stops it spreading after the mint:**
- **By kind, not only by rights.** `sys_spawn`'s inherit loop and `sys_grant` get explicit `ArthurStore` arms that
  return `EPERM`, as `SystemStore` has (`syscall.rs:2123`, `:9253`). A later change that gave the kind `GRANT`
  would then still not open delegation.
- **By rights.** `derive_handle` refuses without `DERIVE` (`process.rs:3603-3605`), and `sys_grant` without
  `GRANT` (`syscall.rs:9240-9243`).

**What a process Arthur launches gets.** No `ArthurStore`, ever (the kind arm), and no plain file handle
(`syscall.rs:2154`).
- **If Arthur passes it his scope handle,** it gets a directory cap at his tree. Every path operation through it
  is still `EPERM`, because the check runs before the operation and the child has no cap. With §1.3, so is
  `readdir` through it.
- **If Arthur opens one record and `SYS_GRANT`s it,** the receiver can use that one file handle. That is
  delegation by the cap's holder, the same as any file he chooses to share, not a path bypass. §5 says "a process
  he spawns can't *reach* his tree", not "can never be handed a record from it".

### 1.3 Where it is checked

The check is `private_tree_check(proc, path)`: the `.system` rule under `system-store`, and the `.arthur` rule
under `arthur-store`, each compiled and tested under its own feature (§4). It runs at every site that checks
`SystemStore` today, before anything resolves, so a refusal says nothing about whether the path exists.
- `open_path_and_install` (`syscall.rs:7299`): every root-form open, and every create.
- `model_load_path` (`:3606`): a model load by path.
- `dir_op_handle` (`:7951`, check at `:7962`): `stat_at`, `mkdir_at`, `unlink_at` and `rename_at`.
  - The path checked is the handle's scope joined with the name, so a `/neofs` scope naming `.arthur` is refused.
  - **`rename_at` runs it on both sides** (`:8026`, `:8030`). Renaming the tree itself, moving a file out of it,
    and moving a file or folder into it (or to the name `.arthur`) are all refused.
- **New: `readdir` when the handle's own scope is private** (F1a). `sys_readdir_impl` (`:7502`) gets
  `private_tree_check(proc, "/" + scope)`.
  - So a child holding Arthur's scope handle can't list his tree.
  - A listing of `/neofs` is unaffected: `/neofs` is not private, so it still names `.arthur`, and §5 covers what
    listers do with that row.
- **Unchanged and already safe:**
  - there is no `openat`: the only handle-relative path operations are the dir ops above;
  - `SYS_FILE_REPLACE` takes an fd, and a plain file handle can't be inherited.

### 1.4 Moving an ancestor of a tree (F1b)

`dir_op_handle` checks the scope plus one name, so `rename_at(/neofs/home, "a" -> "b")` checks `/neofs/home/a` and
`/neofs/home/b`, neither of them private. Yet NeoFS moves the whole subtree, `.arthur` and all
(`dir_ops.rs:265-267` refuses only an existing destination). Moving a tree's path changes which tree a bound cap
names (§1.5), so it is gated as well.

**The rule.** A `rename_at` whose source is a directory, by a caller that does not hold the every-tree cap, walks
the moved subtree. If any entry's name is a private component (§1.1's comparison), the rename is `EPERM` and
nothing is written.
- **The walk** is NeoFS's own `subtree_height` pattern (`dir_ops.rs:419-433`), bounded by `MAX_DEPTH` (16). It
  runs under the rename's existing lock, on the plan it already reads.
- **It answers about the caller's own subtree.** A directory the caller can rename is under its scope, so "this
  folder contains a reserved name" is not a leak; the error is the same `EPERM` as any refusal.
- **Its cost:**
  - one read of each directory in the moved subtree, on a directory move by a cap-less caller;
  - file renames, and every move by the WM, skip it.
- **`unlink_at` needs no walk:** NeoFS refuses to unlink a non-empty directory (`NotEmpty`, `dir_ops.rs:197`), so
  an ancestor of a tree can't be removed while the tree exists.
- **A mount root can't be renamed:** across mounts `rename_at` is `CrossDevice` (`fs/mod.rs:636-638`), and the VFS
  root's `rename_at` is `Unsupported` (`fs/mod.rs:190`). So before L3, `/neofs/.arthur`'s only ancestor, `/neofs`,
  can't be moved at all.
- **The KAT case** is a host test of the walk over a fixture tree: a folder with `.arthur` three levels down is
  refused, a sibling without one is not.

### 1.5 The account boundary, stated (F3)

- **For Arthur and every app, the boundary is the cap's `tree`** (§1.2). An Arthur is spawned with a cap bound to
  one tree and a scope at that tree. A second account's tree is a different path, so his cap doesn't pass there.
  This holds even if a future change gave him a scope above his tree (Dexter item 3's caution).
- **For the session root, there is no boundary:** it holds every tree, as it holds `/` and `.system` (§1.2).
  Account separation *between sessions* is L3's, and the login THINK places it in the broker: "the broker passes
  the session a directory cap on it in place" (`docs/THINK-2026-10-27-ot66-login-session.md` §6.1).
- **What keeps a bound path naming the same tree.** A NeoFS directory has no identity that survives a change
  beneath it: copy on write gives every version a new inode block (`dir_ops.rs:17-22`). So the cap is bound to a
  *path*, not an inode, and the path stays the tree's only because:
  - no cap-less process can move the tree or any ancestor of it (§1.3 and §1.4);
  - only the WM can, and it is trusted with every tree.
- **The re-point Dexter describes** (move `home/a` aside, rename `home/b` to `home/a`) is therefore a WM-only
  action. L3's broker must not do it while a session for either account is live. That is a requirement on L3,
  recorded in §7 Q4.
- **Before L3 there is one account and one tree,** `/neofs/.arthur`, whose only ancestor is a mount root.

### 1.6 Arthur keeps his reach

`ARTHUR_SCOPES` is `/neofs/.arthur` (`READ|WRITE|LOOKUP|READDIR`) and `/boot` (`READ|LOOKUP|READDIR`)
(`lib.rs:1239-1253`). Everything he opens under his tree is inside his scope and inside his cap's tree, so both
checks pass and his reach is unchanged. **His scopes stay at his own tree and `/boot`.** A future change that
handed Arthur a scope above his tree would still not reach another tree (§1.5), but it would let him list and
reach everything else under that scope. That is a scope decision, reviewed as one.

## 2. Alternative considered: a scope-rooted rule with no new cap

Under this rule, a path beneath a `.arthur` component opens only through a scope at or beneath that `.arthur`, or
for the root cap.
- **For:** it adds no `Handle` kind. Arthur's spawn scope (`/neofs/.arthur`) already passes it.
- **Against:**
  - It changes what a K1b scope means: one scope would reach some of its subtree and not the rest.
  - It ties "may read Arthur's memory" to "holds a scope rooted there". Any future grant of such a scope (a
    picker pick inside `.arthur`, a lend from Arthur) then confers the private tree with no separate authority to
    revoke.
  - It gives no account boundary that survives a scope above the tree. The cap's `tree` binding does.
- **Recommended: the cap.**
  - It's the shape the kernel already has for `.system`, so it reviews as a copy of a reviewed pattern.
  - The authority is one object that can be revoked.
  - With the binding, it also names *which* tree.

## 3. The invariant

**No new ledger row, following `SystemStore`**, which shipped without one (`process.rs:1057-1060`). I-15 bounds
what a file handle confers; this is a second authority, checked on a path, in front of it.
- **The guard ships in the same build (Rule 2):**
  - the path-rule and walk KATs;
  - the kind's arms in `sys_spawn` and `sys_grant`;
  - the mint KATs;
  - the scenario below.
- If the PM reads it as a new invariant, the I-14/I-15 page-fit alarm applies first (`complexity-governance.md`
  §1).

## 4. Kill-switch, and what "off" means (F4)

The kernel feature is `arthur-store`, default off (Rule 1).

**Off, in the kernel:**
- `is_arthur_store_path` is never called, no `ArthurStore` is minted, and the readdir and rename checks of §1.3
  and §1.4 are not compiled.
- `private_tree_check` is `system_store_check`, so the kernel's answers are today's.
- **"Bit for bit" means a host KAT, not an image comparison.** For every `(path, cap held)` pair in the KAT
  table, the check with the switch off answers exactly as `system_store_check`. A dead branch still moves code
  layout, so the built image is not claimed byte-identical (`.system` never claimed that either).

**Off, on a volume that was written with it on.** The tree is ordinary NeoFS entries: no format change and no
marker.
- Booting a kernel with the switch off on that volume loses the protection, not the data. Every `/neofs` scope
  can then open `/neofs/.arthur/...`, which is today's behaviour.
- Turning it on later makes every existing `.arthur` folder private retroactively, including a user's folder of
  that name, which Files then can't reach.

**Off, in Files: its root is tied to the same switch.**
- Files goes back to `/neofs` only in an image whose kernel has `arthur-store` on. Otherwise #155's hole reopens
  (Dexter item 8's input: switch off, Files at `/neofs`, `SYS_OPEN /neofs/.arthur/memory/files-probe.txt` → 0).
- **The mechanism:**
  - a userland feature, `files-root-volume`, selects `FILES_ROOT_NAME` `/neofs` over `/neofs/Documents`;
  - it is enabled only through a feature that also enables the kernel's `arthur-store` in the same image build
    (the xtask image's feature plan);
  - the `Build Checks` job fails an image plan that has one without the other.
- With both off, Files stays at `/neofs/Documents`, exactly as #155 ships it.

**The feature matrix.** `system-store` and `arthur-store` are independent, and each rule is compiled under its
own feature.
- With `arthur-store` on and `system-store` off, nothing tests the `.system` rule. Testing it there would make
  `/neofs/.system` `EPERM` for every process, because no `SystemStore` would exist.
- `Build Checks` builds the kernel in all four combinations.

**The revert-check:** a `neo-test-arthur-store-control` feature makes every caller pass both the `.arthur` check
and the ancestor walk. That is the `neo-test-mount-authority-control` precedent, and it shows the scenario's
refusals come from the rule.

## 5. What Files, Arthur, the picker and other listers see afterwards

- **Files** goes back to rooting at `/neofs` (the owner's whole space), or at the account home once L3 lands, in an
  image with `arthur-store` on (§4).
  - `.system` and `.arthur` are named by `readdir`, refused by `stat_at`, and skipped by the listing, so the
    owner doesn't see them.
  - Files can't open, list, rename, delete, copy out of, or plant into either. It can't move a folder that
    contains a tree (§1.4).
- **Arthur** is unchanged (§1.6). His own `sys_open` probes of other places stay refused. A process he spawns
  can't reach his tree.
- **Seat L's picker** reads from the WM's own root and already hides `.system/` and `.arthur/` by name (Arthur-acts
  THINK §A0.1).
  - The WM holds the every-tree cap, so the hiding is a WM policy, not a kernel refusal. It has to be: the WM is
    what manages Arthur's tree.
  - Its hide list and Files' reserved list become one shared list (§7 Q1).
- **Any other program that stats every row** (a shell `ls`, a future picker without the WM's cap) gets `EPERM` for
  a reserved row.
  - The userland rule, stated once: *a lister that gets `EPERM` from `stat_at` on a row skips the row.* Files does
    this since #155.
  - The build checks each in-tree lister against this rule and lists them in its PR.

## 6. The gate

**Host KATs:**
- **The path rule,** each case both ways:
  - private: `/neofs/.arthur`, `/neofs/.arthur/memory/x`, `/neofs/home/a/.arthur/g`;
  - private after syntax: `/neofs//.arthur`, `/neofs/./.arthur/x`, `/neofs/x/../.arthur`;
  - private by the case fold: `/neofs/.ARTHUR/x`, `/neofs/.Arthur`;
  - not private: `/neofs/.arthurx`, `/neofs/Documents/arthur`, `.arthur` with no leading `/`;
  - not private, being a different name: a decomposed or look-alike spelling of `.arthur` (exact bytes in the KAT);
  - a 47-byte dir-op name ending `.arthur`; a 256-byte path (`MAX_OPEN_PATH_LEN`) whose last component is
    `.arthur`; the same path one byte longer, refused for its length before the rule.
- **The tree and the binding:**
  - the tree of each private case;
  - a cap bound to `neofs/home/a/.arthur` passes `home/a`'s paths and fails `home/b`'s;
  - the every-tree cap passes both.
- **The mint:**
  - with the flag, each of the four conditions failed alone is `EPERM`;
  - all four met mints one cap bound to the inherited scope's tree, `USE`/`STORE` only;
  - without the flag, nothing is minted.
- **Spreading:** `sys_spawn` and `sys_grant` with an `ArthurStore` are `EPERM` by kind, whatever its rights;
  `derive_handle` is refused.
- **The ancestor walk:** over a fixture tree, a folder with `.arthur` three levels down is refused, and a sibling
  without one is not.
- **The switch-off equality** of §4, over the whole path table.

**A QEMU scenario, `arthur_store_gate`,** with Files at `/neofs` on the scenario's own image.
- **The image setup (WM):** a fixture `/neofs/home/a/.arthur/g` and `/neofs/home/b/.arthur/g`, made with the
  every-tree cap, beside Arthur's own `/neofs/.arthur`.
- **Files, through its `/neofs` scope, all refused:**
  - its listing has no `.arthur` row;
  - its root-form open of `/neofs/.arthur/memory/files-probe.txt` is `EPERM`;
  - `stat_at`, `mkdir_at`, `unlink_at` and `rename_at` on `.arthur` are each `EPERM`;
  - **positive control:** `mkdir_at(/neofs, "x")` is 0;
  - renaming a file of Files' *into* `.arthur`, and a folder of Files' *to* `.arthur`, are both `EPERM`;
  - `SYS_MODEL_LOAD("/neofs/.arthur/m")` is `EPERM`;
  - **the ancestor rename:** `rename_at(/neofs/home, "a" -> "c")` is `EPERM`, and a folder without a tree in it
    renames (0).
- **Arthur, in the same boot:**
  - he still writes and reads back a memory record;
  - he spawns a test child with his scope handle: the child's `SYS_READDIR` and `stat_at` through it are
    `EPERM`, and its `handle_info` shows no `KIND_ARTHUR_STORE`.
- **The mint, refused:**
  - a test process with a `/neofs` scope spawns `arthur` with the flag: refused, `EPERM`;
  - without the flag: it runs, and `handle_info` shows no `ArthurStore`.
- **Across accounts:** a test child the WM spawns with a cap bound to `/neofs/home/a/.arthur` and a scope on
  `/neofs/home` opens `home/a/.arthur/g` (0) and is refused `home/b/.arthur/g` (`EPERM`). That is the boundary
  coming from the cap, not the scope.
- **The control build has its own expectations:**
  - Files' listing *does* show the `.arthur` row, and every refusal above is 0, or the operation's own error;
  - the mint, the binding and the kind refusals are unchanged, because the control only opens the path rule and
    the walk.

**Reviews:**
- a cross-family code review of the kernel diff;
- a security read, DeepSeek or Daybreak Blue first, with Muse last, per J.c.'s current rule;
- the AAG: kernel-touching, though not the SMP core.

**Prior art:**
- The pitfall bank doesn't apply: no new lock, atomic or cross-CPU path. The check runs where `.system`'s does,
  and the walk under the rename's existing lock.
- The trap-mining pass is `.system`'s own history, plus this read:
  - the normalization cases;
  - the destination side of a rename;
  - the ancestor move;
  - a case-folding filesystem as an alias;
  - a name-keyed mint as a spread.

## 7. Open questions for the PM

- **Q1. Files' name rule (accepted, with Dexter's conditions).**
  - Files refuses `.arthur` and `.system`, by the same case fold as §1.1, with "That name is reserved."
  - It refuses them as a create name, a rename target, and a copy or paste destination name (a pasted folder
    named `.arthur` must not surface a raw `EPERM`).
  - The list is one list, shared with the picker's hide list.
  - Files refusing `.system` at any depth is stricter than the kernel, which reserves only a mount's top-level
    `.system`. That is intended: one rule for the owner to learn.
- **Q2. Where Files roots (accepted, with two conditions):**
  - `/neofs` only in an image with `arthur-store` on (§4);
  - after L3, the account home, because `/neofs` would then hold every home.
- **Q3. `.system` and the case fold.** The `.system` rule compares exact bytes, so a FAT volume mounted at a
  mount's top level would let `.SYSTEM` open `.system`. Only the session root can mount, so this isn't live.
  Should the build give `.system` the same fold? **Recommended: yes, in the same build, as its own commit with
  its own KATs.**
- **Q4. A requirement on L3:**
  - the broker never renames an account home, or its parent, while a session for that account is live;
  - each session is handed a cap on its own home only.

  This is what keeps §1.5's bound paths naming the same trees. **Recommended: written into the L3 dispatch.**

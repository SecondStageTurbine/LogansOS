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

**Revision 3 (after Dexter's re-read, relay 478,
`Plans/RETURN-2026-12-04-arthur-gate-design-reread-dexter.md`).** Items 1, 4 and 8 now pass. Three narrow fails
remain, and this revision answers them, along with the notes Dexter raised beside them:

| Re-read item | What was wrong | Where it is now |
|---|---|---|
| 2: the mint | Condition 4 refused Arthur's real spawn (two private scopes, one tree). Condition 2 was named as the gate, but `/` caps are delegable. `SYS_TRY_GRANT` had no kind arm. The ABI was unnamed. | §1.2 |
| 5: names | FAT's 8.3 short name is a second alias, which the case fold doesn't cover | §1.1 |
| 9: gate legs | The control build contradicted the cross-account leg; no raw `readdir` of `/neofs` | §4, §6 |
| Notes | The ancestor walk runs *before* the lock, not under it. The tree of a nested `.arthur` is the first one. The `arthur-store` prerequisites. The flag with the feature off. Q4(a) was too weak. Mounts belong outside a home. The `dir_ops.rs` path. | §1.1, §1.4, §4, §7 |

**Revision 4 (after Dexter's re-read of revision 3, relay 493,
`Plans/RETURN-2026-12-05-arthur-gate-design-r3-dexter.md`: all four items pass).** This revision fixes three stale
lines and folds in his notes and his ABI checklist, so the build carries them:
- **Stale lines:**
  - §6's prior art said the walk runs under the lock;
  - §3's guard list lacked `SYS_TRY_GRANT` and `derive_handle`;
  - §1.2's `spawn_arthur` lines were stale.
- **Notes folded in:**
  - §1.1: the fold is one shared function, and FAT's `find` skips past a refused short name;
  - §1.2: the kernel call is a variant of `SYS_SPAWN`, with a libneo wrapper; `complete_grant` refuses too;
  - §1.4: the walk runs for every directory move, not only a deeper one;
  - §1.7: the ABI checklist;
  - §4: the control's shape;
  - §6: the mint leg isolates condition 2, and the cross-account child has a private scope;
  - §7: Q1 is not a listing filter; Q4 says "any ancestor".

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
**tree** is the path up to and including the **first** such component.
- So `/neofs/.arthur/x/.arthur/y` is in the tree `/neofs/.arthur`. A cap bound to Arthur's tree reaches a folder
  he names `.arthur` inside it, and a nested name can never select a second tree.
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
- **FAT folds case**, by Unicode uppercase, character by character (before this build `same_name` in `kernel/src/fs/fat.rs`; now `private_tree_logic::fat_matches`).
  On a FAT volume, `.ARTHUR` and `.Arthur` open `.arthur`.
- **Nothing normalizes Unicode.** Neither the VFS, nor NeoFS, nor FAT applies NFC or NFD. So `.arthur` spelled with
  a decomposed or look-alike character is a different name on every filesystem in the tree.

- **FAT also resolves a second name** (relay 478 item 5). `find` matches an entry's 8.3 short name as well as its
  long name (`fat.rs:300-311`). So a FAT directory whose long name is `.arthur` is also reachable as its short name
  (e.g. `ARTHUR~1`), a component the path rule never sees as `.arthur`.

**The rule:**
- **It folds case exactly as FAT does** (`char::to_uppercase` on both sides), and otherwise compares bytes.
  Folding is the strict direction: on NeoFS it makes `.ARTHUR` private too, though it could never reach the tree.
- **It does not normalize Unicode,** because no filesystem here does: a name that differs in bytes after the case
  fold is a different directory everywhere. Two names that only *render* alike can't reach the tree.
- **A filesystem must not resolve an alias to a reserved name.** The case fold closes case aliases only. For the
  short name, FAT's `find` refuses to match an entry *by its short name* when the entry's long name, folded, is
  `.arthur` (or `.system`, §7 Q3): the result is `NotFound`. That entry is still found by its long name, which
  the path rule sees.
  - One check in `find`, with a host KAT over a FAT fixture: `.arthur` by its long name resolves, and is
    private; by `ARTHUR~1` it is `NotFound`; by `.ARTHUR` it resolves (FAT folds), and is private.
  - `find` **skips past** a refused short-name match and keeps looking, rather than returning `NotFound` at
    once: a later entry whose own name matches must still resolve.
  - FAT refuses the short name of a `.system` entry at any depth. That is stricter than the kernel's
    `.system` rule (a mount's top level only), and intended: it is the one-name policy of Q1 and Q3. A user's
    nested `.system` folder is still reached by its long name.
- **One fold function, shared.** The path rule and FAT's lookup (`fat_matches`, which `fs::fat::find` calls) must fold the same way:
  `a.chars().flat_map(char::to_uppercase)` against the same for `b`, never `to_uppercase().next()` and never
  ASCII-only. The build moves the fold into one function that both call. Then a long name FAT would fold to
  `.arthur` is already private by the path rule, and a name that differs after the fold matches in neither.
  - The look-alike KAT picks bytes that differ *after* the fold. A character whose full uppercase is a
    reserved letter (e.g. U+1D00, if the toolchain maps it to `A`) is private by the rule.
  - **The second FAT reader, `fs::fat32` (the read-only mount), keeps its own match** (PM's AAG on #177). Its
    `find_entry` compares an entry's one name (its long name, or its 8.3 name when it has none: it never
    resolves an entry by its short name when a long name exists) with `eq_ignore_ascii_case`. That is narrower
    than the fold: ASCII case-equality implies the fold's equality, so any entry it resolves under a looked-up
    name is one the fold also matches, and a tree it reaches was already private by the path rule. KAT
    `fat32s_ascii_match_never_reaches_a_name_the_fold_misses` pins that, including characters whose
    uppercase is ASCII or changes length. "One fold" therefore means: the rule's fold is the widest match of
    any reader, not that every reader calls `fold_eq`. Keeping `fat32` as it is leaves the default build's
    matching unchanged.
- **Trailing dots and spaces aren't aliases here.** `normalize_absolute_path` doesn't trim them, and FAT returns
  the long name verbatim, so `.arthur.` and `.arthur ` are different entries and different names. A driver that
  trimmed on lookup would be an alias, under the mount condition below.
- **The mount condition, stated generally:** no filesystem that resolves a name by anything but its own bytes (a
  short name, a hard-linked directory, Unicode normalization, a case fold other than FAT's) may be mounted until
  it applies the same refusal.
  - This is a mount-authority rule. Only the session root can mount (`mount-authority`), so nothing here is live
    today.
  - The build puts it in the comment and the KAT at `is_arthur_store_path`, and in the mount syscall's doc.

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
*every tree*, or equals the path's tree **byte for byte**.
- **Which comparison where (Jarvis, #177 review item 4).** §1.1's case fold decides *whether* a path is private
  and *where its tree ends*: it is the strict direction, so `.ARTHUR` is private too. The binding is then exact
  bytes: the path's tree, as the path spells it, must be the cap's `tree`. On NeoFS `neofs/.arthur` and
  `neofs/.ARTHUR` are two directories, so a fold here would let a cap bound to one reach the other. A path
  under `.ARTHUR` is therefore private *and* outside a cap bound to `.arthur` (`permits`,
  `kernel/src/fs/private_tree_logic.rs`; KAT `the_binding_is_byte_exact`). On FAT, where the two spellings are
  one directory, the cost is only that a bound holder must spell its tree as minted; Arthur's paths come from
  the WM in one spelling.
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

**The mint: Arthur's copy is made only inside a new spawn syscall, and only when all of these hold** (F2;
relay 478 item 2).
1. **The spawn asks for it explicitly, through its own syscall.** `SYS_SPAWN_ARTHUR_STORE` is a variant of
   `SYS_SPAWN` (`sys_spawn_impl`), with exactly its arguments and the mint added. It follows the budgeted and
   stdio precedent: `sys_spawn_impl` has no flags word today (`syscall.rs:2040-2060`), and overloading an
   existing feature word could let an old caller set the mint by accident.
   - It takes **no tree or path argument**: the tree comes from the inherited private scopes, never from the
     caller.
   - `sys_spawn_scoped` is userland (`libneo/src/lib.rs:1262-1283`). The build adds a libneo wrapper,
     `sys_spawn_arthur_store_scoped`, that opens the scopes exactly as `sys_spawn_scoped` does and then calls the
     new number. It never falls back to a plain spawn.
   - §1.7 is the ABI checklist.
   - The kernel never mints one because of the child's executable name. Names are resolved with no ACL
     (`spawn_user_by_name`, `process.rs:4727-4736`), so a name-keyed mint is the spread relay 471 found.
   - With `arthur-store` off, the syscall number is not compiled, so the call is `ENOSYS`. A caller that asks for
     the cap never silently gets a child without it.
2. **The caller holds the every-tree `ArthurStore`.** This is the condition the security rests on. The kind has
   no constructor but the kernel's root path, no `DERIVE`, and every spawn and grant syscall refuses it by kind
   (below). So only the session root can meet it.
   - Revision 2 named the `/` `RootDirCap` here as the gate, which was wrong. That cap is an ordinary `File` cap
     with `GRANT_RESERVED|DERIVE_RESERVED` (`process.rs:1368-1392`), and `sys_spawn_client` derives a `/` cap
     into every client (`CLIENT_ROOT_CAP_RIGHTS`, `libneo/src/lib.rs:1204-1235`). It is not required.
3. **The inherited private scopes name exactly one tree.** The inherited handles include at least one directory
   cap whose scope is private, and every such cap's scope is under the same tree (§1.1's first `.arthur`,
   compared byte for byte as in the check: `neofs/.arthur` and `neofs/.ARTHUR` are two trees). The minted cap's
   `tree` is that tree.
   - **Arthur's real spawn meets this.** `spawn_arthur` (`desktop_session.rs:2955-2982`) passes his memory
     folder (`/neofs/.arthur/memory`, `LOOKUP|READDIR`), and `sys_spawn_scoped` adds the `/neofs/.arthur` scope
     and `/boot`. Two private scopes, one tree. Revision 2's "exactly one cap" would have refused it.
   - Two private scopes in *different* trees are `EPERM`: no cap could be bound to both.
   - So the cap is bound to the tree the child is actually given, and "Arthur's tree" never has to be guessed
     from a name.

**What fails at the mint, and with what:**
- A `SYS_SPAWN_ARTHUR_STORE` that fails any of the three is refused with `EPERM`, and nothing is spawned.
- Every other spawn syscall mints nothing, whatever it passes.
- **Arthur can't mint one for a child:** his copy is bound, not every-tree (condition 2).
- **A client holding a `/` cap can't either:** it fails condition 2. Even if it got past that, it can't open a
  private scope to pass (condition 3), because opening one is gated (§1.3).

**What stops it spreading after the mint:**
- **By kind, not only by rights, at every transfer syscall.**
  - `sys_spawn`'s inherit loop (and so every spawn variant that shares it) gets an explicit `ArthurStore` arm
    returning `EPERM`, as `SystemStore` has (`syscall.rs:2123`).
  - So does `sys_grant` (`:9253`).
  - **So does `SYS_TRY_GRANT`** (`sys_try_grant_impl`, `:6926-6963`). Today it has only the `Installer` arm, and
    only the missing `GRANT` right stops a cap at `:6943`.
  - The build lists every syscall that moves a handle between processes and gives each the arm. The KAT checks
    each with a test-only `ArthurStore` that *does* carry `GRANT`, so the refusal is shown to be the kind's.
    A later change that gave the kind `GRANT` would then still not open delegation.
  - `SystemStore` has the same gap at `SYS_TRY_GRANT` today. It is not live (no `GRANT`), and the build adds its
    arm too, in its own commit.
  - **And `complete_grant`** (`process.rs:4068`), as defence in depth. It installs only what a donor-side
    syscall put in the channel, so the two donor arms are sufficient today; but it is the one place every future
    grant path shares.
  - In `sys_spawn`'s inherit loop, the kind arm comes **before** the generic `GRANT` branch (`:2155`). A KAT pins
    the order, with the test-only `GRANT` cap.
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

**What the `.arthur` rule compares** (`private_tree_logic::permits`, through `store_check`):
1. The path is normalized (`normalize_absolute_path`: `//`, `.`, `..` and a trailing `/` folded).
2. Its tree is the prefix up to and including its **first** component that names `.arthur` under §1.1's fold
   (`tree_of`). A path with no such component is not private and passes.
3. A caller holding the every-tree cap passes. A caller holding a bound cap passes only if the cap's `tree` is
   **byte for byte** equal to that prefix, as the path spells it. A caller holding no cap is refused (the
   control lifts only this case).

So `Holder::Tree("neofs/.arthur")` passes `neofs/.arthur/memory/x` and is refused `neofs/.ARTHUR/memory/x`:
the fold makes the second path private, and the byte comparison keeps it outside the cap (§1.2). The KAT
`the_binding_is_byte_exact` pins exactly this input.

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
(`kernel/src/fs/neofs/inode/dir_ops.rs:265-267` refuses only an existing destination). Moving a tree's path changes which tree a bound cap
names (§1.5), so it is gated as well.

**The rule.** A `rename_at` whose source is a directory, by a caller that does not hold the every-tree cap, walks
the moved subtree. If any entry's name is a private component (§1.1's comparison), the rename is `EPERM` and
nothing is written.
- It runs for **every** such directory move, at any depth. `subtree_height` runs only for a move deeper
  (`if dst_parts.len() > src_parts.len()`, around `:273`). The name walk sits beside that call, not inside its
  `if`. A same-depth move (`/neofs/home/a` → `/neofs/home/c`) is the KAT's case, and the scenario's.
- **The walk** is NeoFS's own `subtree_height` pattern (`kernel/src/fs/neofs/inode/dir_ops.rs:419-433`), bounded in depth by `MAX_DEPTH`
  (16). It runs where `subtree_height` already runs (`:273`): **in the read phase, before the lock.**
  - `after_reads` (`:94-114`) runs its reads with no lock held, takes `DirOpLock` after, and re-runs the reads if
    the generation moved. It never reads under the lock (#106 relay 399).
  - Revision 2 said "under the rename's existing lock", which was wrong, and would have held the namespace lock
    across device reads.
  - A concurrent commit re-runs the walk with the rest of the plan. After `READ_BEFORE_LOCK_TRIES` (8) misses,
    the rename is `Contended` (`EAGAIN`) and nothing is written.
- **It answers about the caller's own subtree.** A directory the caller can rename is under its scope, so "this
  folder contains a reserved name" is not a leak; the error is the same `EPERM` as any refusal.
- **Its cost:**
  - one cached inode and directory read per directory in the moved subtree, on a directory move by a cap-less
    caller. Depth is bounded, the number of directories is not;
  - no lock is held, so other callers aren't blocked; the caller stalls only itself, on a subtree its own scope
    contains;
  - file renames, and every move by the WM, skip it.
- **It crosses no mount.** A mount point inside the moved directory is an entry on the parent volume; the walk
  doesn't enter the mounted volume. Moving it moves the mount point's path, and the path-keyed mount table then
  goes stale. Only the WM mounts, so that is availability, not a route into a tree. It is why L3 keeps mounts out
  of a home (§7 Q4).
- **`unlink_at` needs no walk:** NeoFS refuses to unlink a non-empty directory (`NotEmpty`, `kernel/src/fs/neofs/inode/dir_ops.rs:197`), so
  an ancestor of a tree can't be removed while the tree exists.
- **A mount root can't be renamed:** across mounts `rename_at` is `CrossDevice` (`fs/mod.rs:636-638`), and the VFS
  root's `rename_at` is `Unsupported` (`fs/mod.rs:190`). So before L3, `/neofs/.arthur`'s only ancestor, `/neofs`,
  can't be moved at all.
- **The KAT case** is a host test of the walk over a fixture tree: a folder with `.arthur` three levels down is
  refused, a sibling without one is not.

### 1.5 The account boundary, stated (F3)

- **For Arthur and every app, the boundary is the cap's `tree`** (§1.2). An Arthur is spawned with a cap bound to
  one tree and a scope at that tree. A second account's tree is a different path, so his cap doesn't pass there.
  The comparison is exact bytes (§1.2), so a tree spelled in another case is a different tree too.
  This holds even if a future change gave him a scope above his tree (Dexter item 3's caution).
- **For the session root, there is no boundary:** it holds every tree, as it holds `/` and `.system` (§1.2).
  Account separation *between sessions* is L3's, and the login THINK places it in the broker: "the broker passes
  the session a directory cap on it in place" (`docs/THINK-2026-10-27-ot66-login-session.md` §6.1).
- **What keeps a bound path naming the same tree.** A NeoFS directory has no identity that survives a change
  beneath it: copy on write gives every version a new inode block (`kernel/src/fs/neofs/inode/dir_ops.rs:17-22`). So the cap is bound to a
  *path*, not an inode, and the path stays the tree's only because:
  - no cap-less process can move the tree or any ancestor of it (§1.3 and §1.4);
  - only the WM can, and it is trusted with every tree.
- **The re-point Dexter describes** (move `home/a` aside, rename `home/b` to `home/a`) is therefore a WM-only
  action. L3's broker must never do it, whether a session is live or not (relay 478: a swap while both accounts
  are signed out re-points the next sign-in's cap). That is a requirement on L3, recorded in §7 Q4.
- **A scope is a path too (Dexter, relay 517 note 3a).** A process holding a directory handle at a plain path
  keeps that scope if a holder of the tree's cap later moves the directory into the tree (the walk refuses only
  a moved subtree that holds a reserved name). That is K1b's path-scope rule, not a reach across accounts: the
  mover already holds the tree's authority, and it is the one that chose to move the folder in.
- **The mint's authority is read once (Jarvis #177 §4, Dexter 517 §1).** `SYS_SPAWN_ARTHUR_STORE` checks
  condition 2 against the caller's table and keeps the answer; the minted cap is installed with no parent. So
  authorization takes effect at that check. The window after it can't be opened from userland: the every-tree
  cap can't be closed (`SYS_CLOSE` is `EBADF` for the kind) or revoked (it carries no `REVOKE` right), so it
  ends only with the session root's process. A minted cap has no parent, so it doesn't end with the root's
  cap either: it ends with its holder (Arthur's process). The scenario checks both while a minted holder runs.
- **Before L3 there is one account and one tree,** `/neofs/.arthur`, whose only ancestor is a mount root.

### 1.6 Arthur keeps his reach

`ARTHUR_SCOPES` is `/neofs/.arthur` (`READ|WRITE|LOOKUP|READDIR`) and `/boot` (`READ|LOOKUP|READDIR`)
(`lib.rs:1239-1253`). Everything he opens under his tree is inside his scope and inside his cap's tree, so both
checks pass and his reach is unchanged. **His scopes stay at his own tree and `/boot`.** A future change that
handed Arthur a scope above his tree would still not reach another tree (§1.5), but it would let him list and
reach everything else under that scope. That is a scope decision, reviewed as one.

### 1.7 The ABI checklist for the build (relay 493)

The build's ABI review checks each of these, and its PR lists them.
1. **Number and gate.**
   - The number is free; 0x1C2 to 0x1C7 are the next free slots.
   - It is the same in the kernel and in libneo.
   - Its dispatch arm is `#[cfg(feature = "arthur-store")]`, so with the feature off it reaches the `ENOSYS`
     default (`syscall.rs:1542`).
   - The libneo wrapper never falls back to a plain spawn.
2. **Arguments.** Exactly `SYS_SPAWN`'s `(name, len, handles, n)`. No tree, no path, no flags, no scope list. The
   tree is derived, never supplied.
3. **Validation, reused.** It goes through `sys_spawn_impl`'s checks and the same inherit loop, with no second
   path that skips one:
   - the name length;
   - the user buffers;
   - `MAX_SPAWN_HANDLES`;
   - the stdio role;
   - the budget and the object quota.
4. **Failure is atomic.** Any of §1.2's three conditions failed is `EPERM`, with no child registered, no
   parent-side `Process` handle, and no partly built cap. Success returns `SYS_SPAWN`'s packed pid and handle
   index.
5. **The cap's shape.**
   - Its rights are exactly `USE|STORE`.
   - Its `tree` is the normalized first-`.arthur` prefix of the inherited private scopes.
   - It is installed after the inherited handles, at a documented index.
   - `handle_info` reports `KIND_ARTHUR_STORE = 21`.
6. **The transfer refusals.** Each of these refuses it, and the test-only `GRANT` cap proves the kind is the
   reason:
   - `sys_spawn` (its kind arm before the generic `GRANT` branch);
   - `sys_grant`;
   - `SYS_TRY_GRANT`;
   - `derive_handle`;
   - `complete_grant`.
7. **Feature composition.**
   - `arthur-store` implies `cap-rooted-open` and `neofs-dir-ops` (the latter already implies the former,
     `kernel/Cargo.toml`).
   - The image plan rejects the feature without them, and rejects `files-root-volume` without `arthur-store`.
   - The control feature never ships in a product image.
8. **Tests.** The host KATs include:
   - the real `spawn_arthur` inherit set;
   - each condition failed alone;
   - two trees;
   - no private scope;
   - a plain spawn minting nothing;
   - the kind refusals.

   The scenario's raw `readdir` of `/neofs` is the positive leg.
9. **Documentation.**
   - The syscall table and ABI doc include the new number, and so does the "every number is implemented or
     `ENOSYS`" sweep.
   - `SYS_HANDLE_INFO`'s v1 record stays 16 bytes, with no tree field.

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
  - the kind's arms in `sys_spawn`, `sys_grant`, `SYS_TRY_GRANT` and `complete_grant`, and `derive_handle`'s
    refusal, each tested with a test-only cap that carries `GRANT` (§1.2, §1.7 item 6);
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

**Its prerequisites.** `arthur-store` requires `cap-rooted-open` (which implies `file-caps`,
`kernel/Cargo.toml:102-111`) and `neofs-dir-ops`, and enables them in `kernel/Cargo.toml`.
- Without `cap-rooted-open` there is no private-scope inheritance, so the mint's condition 3 can never hold and
  Arthur would get no cap.
- The image plan rejects `arthur-store` without them, as a hard build error.
- The pairing with Files' `files-root-volume` is also a hard error, not a comment.

**The feature matrix.** `system-store` and `arthur-store` are independent, and each rule is compiled under its
own feature.
- With `arthur-store` on and `system-store` off, nothing tests the `.system` rule. Testing it there would make
  `/neofs/.system` `EPERM` for every process, because no `SystemStore` would exist.
- `Build Checks` builds the kernel in all four combinations.

**The revert-check:** a `neo-test-arthur-store-control` feature makes a caller that holds **no** `ArthurStore` pass
the `.arthur` check and the ancestor walk. That is the `neo-test-mount-authority-control` precedent, and it shows
the scenario's cap-less refusals come from the rule.
- **The tree match is not opened.** A caller that holds a *bound* cap is still checked against its tree under the
  control.
  - So the check's shape is: no `ArthurStore` held → the control passes (otherwise `EPERM`); a cap held → its
    `tree` is compared.
  - The control must not return `Ok` at the top of the function, before it looks for a cap. If it did, the
    cross-account leg would read 0 in the control build and prove nothing.
- So the control lifts "no cap" refusals and keeps "the wrong tree" refusals, and the cross-account leg has the
  same expectation in both builds (§6).
- The mint and the kind refusals don't depend on the path rule, so they are also unchanged.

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
  - the tree of each private case, including a nested one: `/neofs/.arthur/x/.arthur/y` is in `/neofs/.arthur`;
  - a cap bound to `neofs/home/a/.arthur` passes `home/a`'s paths and fails `home/b`'s;
  - the every-tree cap passes both.
- **The mint:**
  - `SYS_SPAWN_ARTHUR_STORE` with each condition failed alone is `EPERM`;
  - private scopes in two trees are `EPERM`;
  - Arthur's real inherit set (the memory folder and the `.arthur` scope, one tree) mints one cap bound to
    `neofs/.arthur`, `USE`/`STORE` only;
  - the plain spawn mints nothing.
- **Spreading:** `sys_spawn`, `sys_grant` and `SYS_TRY_GRANT` with an `ArthurStore` are each `EPERM` by kind,
  tested with a test-only cap that carries `GRANT`. `derive_handle` is refused.
- **FAT's short name:** over a FAT fixture, `.arthur` by its long name resolves and is private; by its short name
  (`ARTHUR~1`) it is `NotFound`. The same holds for `.system`.
- **The ancestor walk:** over a fixture tree, a folder with `.arthur` three levels down is refused, and a sibling
  without one is not.
- **The switch-off equality** of §4, over the whole path table.

**A QEMU scenario, `arthur_store_gate`,** with Files at `/neofs` on the scenario's own image.
- **The image setup (WM):** a fixture `/neofs/home/a/.arthur/g` and `/neofs/home/b/.arthur/g`, made with the
  every-tree cap, beside Arthur's own `/neofs/.arthur`.
- **The raw parent listing, positive:** `SYS_READDIR` on Files' `/neofs` handle returns the `.arthur` row (a
  positive byte count, not `EPERM`). Files' own listing skips that row, so it can't show this; the raw call is
  what shows the gate in `sys_readdir_impl` matched the handle's scope, and not a prefix.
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
  - he is spawned through `SYS_SPAWN_ARTHUR_STORE` with his normal inherit set, and `handle_info` in Arthur shows
    one `KIND_ARTHUR_STORE`;
  - he still writes and reads back a memory record;
  - he spawns a test child with his scope handle: the child's `SYS_READDIR` and `stat_at` through it are
    `EPERM`, and its `handle_info` shows no `KIND_ARTHUR_STORE`.
- **The mint, refused, on condition 2 alone:**
  - a test client is spawned with `sys_spawn_client` (so it holds a `/` cap) and with a private scope under
    `/neofs/.arthur` in its inherited set. So condition 3 holds for it, and only condition 2 can refuse;
  - its `SYS_SPAWN_ARTHUR_STORE` for `arthur`, passing that scope, is `EPERM`;
  - its plain spawn of `arthur` runs, and `handle_info` shows no `ArthurStore`.
  - Without the private scope the leg would also fail condition 3, and wouldn't show that condition 2 is
    enforced.
- **Across accounts:**
  - The WM spawns a test child through `SYS_SPAWN_ARTHUR_STORE`, passing two caps:
    - a private scope at `/neofs/home/a/.arthur`, so condition 3 holds and the cap is bound to that tree;
    - a scope on `/neofs/home`.
  - The child opens `home/a/.arthur/g` (0) and is refused `home/b/.arthur/g` (`EPERM`). The two opens differ
    only by the cap's tree, so this is the boundary coming from the cap, not the scope.
  - A `/neofs/home` scope alone would fail condition 3, and the child would never be spawned.
- **The control build has its own expectations:**
  - every *cap-less* refusal above (Files' legs, the child of Arthur's legs, the ancestor rename) becomes 0, or
    the operation's own error, and Files' listing shows the `.arthur` row. Files lists every `readdir` row and
    skips only a row whose `stat_at` is refused (§5, Q1), so under the control the row shows;
  - **the cross-account leg is unchanged:** that child holds a cap bound to `home/a`, so it is still refused
    `home/b` (`EPERM`). This is the leg that shows the boundary comes from the cap;
  - the mint and the kind refusals are unchanged.

**Reviews:**
- a cross-family code review of the kernel diff;
- a security read, DeepSeek or Daybreak Blue first, with Muse last, per J.c.'s current rule;
- the AAG: kernel-touching, though not the SMP core.

**Prior art:**
- The pitfall bank: no new lock, atomic or cross-CPU path, and the check runs where `.system`'s does. The
  build's concurrency table (PR #177's body: the walk against a concurrent publish, the walk's reads outside the
  lock, table reads with interrupts off, scope lifetime at spawn, the mint's authority) names each concern with
  its discriminator.
  The walk runs in the read phase, **before** the rename's lock (§1.4); it never holds `DirOpLock`.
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
  - The list is one list, shared with the picker's hide list. In Files it is a **name policy** (create, rename,
    paste) and never a listing filter: Files lists every `readdir` row and skips only a row whose `stat_at` is
    refused (§5). The picker's hiding stays the picker's policy.
  - Files refusing `.system` at any depth is stricter than the kernel, which reserves only a mount's top-level
    `.system`. That is intended: one rule for the owner to learn.
- **Q2. Where Files roots (accepted, with two conditions):**
  - `/neofs` only in an image with `arthur-store` on (§4);
  - after L3, the account home, because `/neofs` would then hold every home.
- **Q3. `.system` and the case fold.** The `.system` rule compares exact bytes, so a FAT volume mounted at a
  mount's top level would let `.SYSTEM` open `.system`. Only the session root can mount, so this isn't live.
  Should the build give `.system` the same fold? **Recommended: yes, in the same build, as its own commit with
  its own KATs.**
  - It keeps `.system`'s scope: a mount's top level only. Adding the fold must not make it any-component.
  - FAT's short-name refusal (§1.1) covers `.system` as well.
- **Q4. Requirements on L3** (strengthened after relay 478):
  - **The broker never renames an account home, or any ancestor of it, at all.** Revision 2 said "while a session for
    that account is live", which was too weak. With both accounts signed out it allowed `home/a` →
    `home/a.old` and `home/b` → `home/a`. A's next sign-in would then get a cap bound to `/neofs/home/a/.arthur`,
    which is B's tree. A cap is bound to the path the broker gives it, and can't tell the path was re-pointed.
    - If L3 ever needs to move a home, it does so only with an atomic update of the account-to-home mapping, and
      never lets another account's home take the old path.
  - **Each session is handed a cap on its own home only.**
  - **Mounts stay out of a home** (§1.4: moving a directory leaves a mount inside it stale).
  - **The broker is the session root** and holds every tree, so the boundary is between app sessions, not
    against the WM. The dispatch says so.

  This is what keeps §1.5's bound paths naming the same trees. **Recommended: written into the L3 dispatch.**

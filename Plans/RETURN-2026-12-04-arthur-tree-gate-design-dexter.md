<!-- SPDX-License-Identifier: CC-BY-4.0 -->
This is the security read of the design; it stands in for Muse while J.c. is away (DeepSeek, a different model
family from the Claude author).

# RETURN: design and security read — the kernel gate for Arthur's private tree

Reviewed: `docs/THINK-2026-12-04-arthur-private-tree-gate.md` at `origin/main` `79a728cd8` (relay 471), against
`kernel/src/fs/mod.rs`, `kernel/src/arch/x86_64/syscall.rs`, `kernel/src/sched/process.rs`, the NeoFS dir-ops,
`userland/libneo/src/lib.rs` (`ARTHUR_SCOPES`) and `userland/neo-arthur/src/main.rs` at the same tree. The branch
is rebased onto `f3881a969`; the three commits between the two touch no file cited here.

**Verdict: 6 fail, 4 pass.** The shape is right — a path rule plus a non-delegable cap, copied from
`.system` — but the design leaves operational holes (F1-F4) and gate/text gaps (F5-F6):

- **F1 (item 1).** `readdir` on a handle whose own scope is inside the tree is not gated, and a directory
  **ancestor** of the tree can be renamed. The design covers the tree itself and rename *into* it, not these two.
- **F2 (item 2).** The cap's mint is unspecified and, as written, impossible: a `USE|STORE`-only cap cannot pass
  `sys_spawn` (it needs `GRANT`), and a SystemStore-shaped root cap has no `DERIVE` to derive Arthur's copy. The
  likely fallback — mint by executable name — is a spread path via any `SYS_SPAWN("arthur")`.
- **F3 (item 4).** The rule survives the path move, but cross-account isolation does not follow from the cap: the
  cap is ambient and passes for every `.arthur`. The account boundary is the directory scope, which the design
  never says.
- **F4 (item 8).** "Off is bit for bit" does not say what off means for a volume written with it on, and the
  Files root flip is not tied to the feature: Files back at `/neofs` with `arthur-store` off re-opens `.arthur`
  (the #155 hole). The `.system`/`.arthur` cfg matrix is also unstated.
- **F5 (item 5).** Normalisation is syntactic only; the design does not state that names are compared as bytes,
  and §6 has no case or Unicode-normalisation row.
- **F6 (item 9).** The gate has no `mkdir_at` leg, no model-load leg, no readdir-of-tree leg, no case/Unicode/
  long-path row, no ancestor-rename leg and no cross-account leg.

Everything below is against the design text and the code at the reviewed tree.

## 1. FAIL — the rule covers every path form, but not every handle form, and not an ancestor rename

**Covered, and the code backs it.** `open`/create goes through `open_path_and_install`
(`kernel/src/arch/x86_64/syscall.rs:7299`); model load through `model_load_path` (`:3606`); the four dir ops
through `dir_op_handle` (`:7951`, check at `:7962`), which `mkdir_at`, `unlink_at`, `stat_at` and both sides of
`rename_at` use (`:8026`, `:8030`). The check runs on the normalised path before anything resolves, so it is an
existence-blind `EPERM`. A rename of the tree itself is the source side of `rename_at` and is covered; a rename
of a file *out* of the tree is the source side under an inside-the-tree scope and is covered; a rename *into* the
tree is the destination side and is covered. There is no `openat`: the only handle-relative path operations are
the gated dir ops, so "an open relative to a handle already inside the tree" has no syscall to leave out. `replace`
is `SYS_FILE_REPLACE(fd, …)` (`:7840`), fd-only; a plain file handle cannot be inherited at spawn
(`:2154`), so it is not an outsider route.

**F1a — `readdir` on a handle inside the tree.** §1 says "readdir is not gated" and justifies it with the
`/neofs` listing. That is only the *parent* case. A directory handle whose own scope is inside the tree lists the
tree, and one is obtainable without the cap. Arthur's spawn scope is opened at `/neofs/.arthur` with
`READ|WRITE|LOOKUP|READDIR` (`userland/libneo/src/lib.rs:1239-1246`); `open_path_and_install` roots a scope handle
with `GRANT_RESERVED` (`syscall.rs:7349-7354`) and masks it only by the root cap's bits, which include
`GRANT_RESERVED|DERIVE_RESERVED` (`kernel/src/sched/process.rs:1371-1375`). `is_spawn_inheritable_dir_cap`
therefore accepts it (`process.rs:1441-1451`), and Arthur has a `spawn_process` action that passes a caller-chosen
handle index (`userland/neo-arthur/src/main.rs:4677-4681,4817`, under `agentic-actions-a3`). Concrete input: spawn
`worker` from Arthur with his `/neofs/.arthur` scope handle, then `SYS_READDIR(fd)`; `sys_readdir_impl`
(`syscall.rs:7502`) never checks a path and returns `memory`, `grants.json`, `stakes.json`, `undo`. Contents stay
closed; the names are the leak the design says it accepts only for `.arthur` itself.

**F1b — renaming the parent moves the tree.** `dir_op_handle` builds the check path from the *handle's scope plus
the one name* (`:7956-7963`). Concrete input: with a `/neofs/home` scope and no `ArthurStore`,
`rename_at(fd=/neofs/home, "a", fd=/neofs/home, "b")` checks `/neofs/home/a` and `/neofs/home/b` — neither has a
`.arthur` component — and NeoFS performs it (`kernel/src/fs/neofs/inode/dir_ops.rs:265-267` refuses only an
existing destination). `/neofs/home/a/.arthur` becomes `/neofs/home/b/.arthur`. The contents stay gated, but the
tree's path can be moved out from under Arthur (availability), and it is the mechanism that item 4's
cross-account re-point needs. This is the "rename that moves … its parent" the dispatch names explicitly. The design needs to
either gate an operation whose source inode is an ancestor of a `.arthur` (a subtree walk, or a refusal to move a
directory that contains a reserved component), or state the residual and stop relying on path identity (see 4).

**F1c — what "not gated" must say.** Readdir of `/neofs` must keep working (item 6). So the check should be
"gate `readdir` when the *handle's own scope* is a private path", not "when scope + name is": `/neofs` is not
private, `/neofs/.arthur` and below are. That one predicate closes F1a without touching the parent listing.

## 2. FAIL — the cap cannot spread *from Arthur*, but the mint is unspecified, unimplementable as written, and a name-keyed mint spreads it

**From Arthur's copy, the property holds.** No `GRANT` meta means `sys_grant` refuses it
(`syscall.rs:9240-9243`) and `sys_spawn` falls through to `Some(_) => EPERM` (`:2163`); no `DERIVE` means
`derive_handle` refuses (`process.rs:3603-3605`). A scope gives a `File` handle, never an `ArthurStore`. That
part is sound — but it is sound only because of the rights bits, not because of the kind. `.system` is denied by *kind* in both places
(`syscall.rs:2123`, `:9253`). Add the same explicit arms for `ArthurStore`; otherwise a later change that gives
the cap `GRANT` (for a new spawn path) silently opens delegation.

**The mint is the hole.** §1 says the session root is minted one "as for SystemStore", and Arthur "is spawned
with a copy derived to `USE` and `STORE` only". Both cannot hold:
- `system_store_cap_rights()` is `USE|STORE` with no `DERIVE` (`process.rs:395-397`), and `derive_handle`
  requires `DERIVE` on the parent (`:3603`). A SystemStore-shaped root cap cannot derive Arthur's copy.
- Even if the root's cap carried `DERIVE` and Arthur's copy existed, `sys_spawn` refuses any non-file handle
  without `GRANT` (`:2155-2163`). So neo-init cannot pass the derived `USE|STORE` cap to Arthur either.

So the implementation has to mint **inside the kernel at spawn**. If it keys only on the executable name, any
process can ask for one: `spawn_user_by_name` resolves `/neo-<name>` with no ACL (`process.rs:4727-4736`), and the
tree's own boot test records that "a direct `sys_spawn` that bypasses the broker still succeeds today"
(`userland/neo-arthur/src/main.rs:1679-1683`).
Concrete input: a process holds a `/neofs` scope that carries READ and `GRANT_RESERVED` — Files' root scope is
opened with `FILES_ROOT_RIGHTS = 0b1111` (`claude/f1b-files-app`, `userland/libneo/src/atrium_launch.rs:372-379`),
and after Q2 it is `/neofs` — so
`SYS_SPAWN("arthur", [that cap])` is admitted; a kernel that mints ArthurStore for a child named `arthur` hands
the child the cap and the `/neofs` scope, and the child's own `ARTHUR_GRANTS_STORE_PATH` open
(path `/neofs/.arthur/grants.json`, `userland/neo-arthur/src/main.rs:179,4941-4948`, under `arthur-grants`) then
passes. The attacker cannot use the cap itself, but the design's "only Arthur's spawn carries it" is false and the child is a live
holder of the authority.

Fix: mint exactly one cap into the child at spawn, and bind the mint to two things: the caller holds the `/`
`RootDirCap` (minted only into neo-init, `root_dir_cap()`), and the child's inherited handles include a directory
cap opened at or beneath the private tree. Only the session root can produce the first, and only a caller that has
itself passed the gate can produce the second (opening `/neofs/.arthur` is gated), so Arthur cannot mint one for a
child and an ordinary `/neofs`-scoped process cannot ask for one. Arthur's copy then stays `USE|STORE`, no
`GRANT`/`DERIVE`, and the kernel-side install is the only constructor. State that in §1 and add the two
spawn/grant refusals to the KAT.

**What a process Arthur launches gets:** no `ArthurStore`; no plain file handle (refused at `:2154`). If Arthur
passes his scope handle it gets a directory cap at the tree root with `GRANT_RESERVED` and the tree's rights, and
can `readdir` the names (F1a); `stat_at`, `open`, `mkdir_at`, `unlink_at` and `rename_at` remain `EPERM` because
`private_tree_check` runs before the op and the child has no cap. A file Arthur opens and then `SYS_GRANT`s is a
different matter: with `cap-rooted-open` implying `file-caps`, the opened file handle carries `GRANT_RESERVED`
(`file_cap_logic.rs:230-239`), so Arthur can deliberately lend one record. That is delegation by the cap holder,
not a path bypass — but say so, because §5's "a process he spawns can't reach his tree" is stronger than what the
design delivers.

## 3. PASS, with one sentence to add — Arthur keeps his reach

`ARTHUR_SCOPES` is `/neofs/.arthur` (`READ|WRITE|LOOKUP|READDIR`) and `/boot` (`READ|LOOKUP|READDIR`)
(`userland/libneo/src/lib.rs:1239-1253`). Every path Arthur opens under his tree is under his scope, so the new
check is satisfied by the cap and the K1b check by the scope; his memory dir is passed as handle 3
(`neo-arthur/src/main.rs:173`), which needs no new open; his `..`/`.arthurx` probes still fail on the scope
(`:987-991`). The gate is additional, not a substitute, so his reach is unchanged. A future scope above the
tree — e.g. handing Arthur `/neofs` or `/neofs/home` — would make the cap pass for every `.arthur` beneath it.
Say that his scopes stay at his own tree/home, or the "gains nothing" property is a property of today's spawn
arguments, not of the design.

## 4. FAIL — the path rule survives the move; the account boundary is not stated and does not come from the cap

Any-component matching is the right choice for the move: `/neofs/home/<account>/.arthur/grants.json` is covered
by the same predicate with no kernel change. But "one account's Arthur can't reach another account's tree" is not
established:
- The cap is ambient. `holds_arthur_store` will answer yes for *any* `ArthurStore` holder, and the path rule
  passes for *any* `.arthur`. The only thing separating account A's Arthur from account B's tree is A's
  `RootDirCap` scope. The design never says that, and the login THINK's account model is where it comes from:
  "the broker passes the session a directory cap on it **in place**, without copying it"
  (`docs/THINK-2026-10-27-ot66-login-session.md` §6.1). That is the real boundary and it needs a cross-reference
  here.
- The session root holds the `/` `RootDirCap` (`root_dir_cap()`, `process.rs:1382-1392`), so it contains every
  home, and it holds the ArthurStore cap because the design mints it one. Concrete input, after L3: account B's
  session root opens `/neofs/home/a/.arthur/grants.json` — path rule true, cap true, scope `/` contains it — it
  opens. Either the session root is trusted with every account's tree (say so; it is the WM), or the design must
  give each account's session only its own home cap and stop treating the cap as an account boundary.
- Files at `/neofs` after Q2 is the same scope question for a *client*: with one account before L3 it is the
  owner's whole volume; with two accounts it is both homes unless the scope is the home.
- The F1b rename sequence re-points a *path*-scoped Arthur: move `/neofs/home/a` aside, rename `/neofs/home/b`
  to `/neofs/home/a`. A's next path-based open of `/neofs/home/a/.arthur` then reaches B's tree (cap and scope
  both pass). The login THINK's "in place" cap does not settle this: a NeoFS directory handle names the path it
  was opened at and goes `Stale` when that path is renamed (`kernel/src/fs/neofs/inode/dir_ops.rs:19-22`), so the
  broker either fails (availability) or re-opens the moved path at the next sign-in (cross-account read),
  depending on when it takes the cap. Say which one the design relies on.

Fix: one paragraph in §1 — "the cap is machine/session authority, not per account; the account boundary is the
`RootDirCap`; the broker hands each session a cap on its own home only; before L3 there is one account." Then
gate the ancestor rename or state the residual.

## 5. FAIL (narrow, text) — the syntactic forms are normalised; case and Unicode are asserted, not established

`normalize_absolute_path` folds `//`, `.` and `..` and drops a trailing slash (`kernel/src/fs/mod.rs:2464-2483`),
so the §6 table covers those. The rest:
- **Long path:** `MAX_OPEN_PATH_LEN` is 256 (`syscall.rs:1706`); a dir-op name is 47
  (`kernel/src/fs/neofs/dir_ops_logic.rs:22`). A 256-byte path with `.arthur` as the last component is inside the
  copy bound, but §6 has no such row (only the 47-byte name).
- **Case:** NeoFS compares names byte-exactly (`entry.name == *part`, `kernel/src/fs/neofs/inode.rs:359`), so
  `.ARTHUR` is a different directory and cannot reach. But FAT compares case-insensitively
  (`kernel/src/fs/fat.rs:313`) and is mountable under `/neofs` by the mount authority. Only the session root
  holds that (`mount-authority`, and root also holds the ArthurStore cap), so it is not a live bypass — but a
  byte-exact rule over a case-folding filesystem is exactly the kind of alias a later mount would reopen.
- **Unicode:** nothing in the VFS normalises, so an NFD `.arthur` is a different name and cannot reach. That is
  the correct behaviour, but it is empirical, not stated, and "the design normalises before it matches" could be
  read as Unicode normalisation, which the kernel does not do.

Fix: §1 says "components are compared as bytes; the VFS does not case-fold or Unicode-normalise, so `.ARTHUR` and
an NFD `.arthur` are different names; if a case-insensitive volume is ever mounted in the tree, the rule must
fold first." Add the case/NFD/256-byte rows to §6 (item 9).

## 6. PASS — listed and refused, consistent with `.system`, and the parent listing cannot fail because of it

§1 and §5 choose listed-and-refused: `readdir` of `/neofs` still returns the `.arthur` row, `stat_at` on it is
`EPERM`, and Files (since #155) skips an entry it cannot stat. That is the same policy `.system` has today, and
the parent listing syscall itself cannot fail because the gate is not in `sys_readdir_impl`. The name is not the
secret; the contents are. Note for the reviewer of the build: any other program that stats every row (a shell
`ls`, a picker that does not share Files' skip) will show an error line unless it adopts the same skip — the
design should name that userland rule once, not only Files'. And §6's "Files' listing has no `.arthur` row" is a
Files assertion, not a kernel one.

## 7. PASS — the scope-rooted alternative is rejected for a sound reason

§2's two objections hold. A scope-rooted rule overloads K1b ("one scope reaches some of its subtree and not the
rest") — the scope would stop being a plain prefix authority; and it ties the private tree to possession of a
scope rooted there, so any future grant of such a scope (a picker pick inside `.arthur`, a lend from Arthur)
silently confers the tree with no separate object to revoke. The cap is the shape the kernel already reviews
(`SystemStore`) and one object can be revoked. The one thing §2 should add is the argument that actually carries
the move: the cap is not the account boundary either (item 4), so the account story still has to be told.

## 8. FAIL — invariant named, but "off" is undefined for a volume already written, and the Files flip is not tied to the feature

**Invariant.** §3 names I-15 and argues no new ledger row, with `.system` as the precedent. The `.system`
precedent is the honest one (`Handle::SystemStore` has no row; `process.rs:1057-1060`). The I-15 link is thinner:
I-15 is about a derived/granted/inherited *file handle* carrying a subset, while this is a second authority
checked on a *path*. Say "no new row, following `SystemStore`; I-15 bounds what a scope confers" rather than
stretching I-15 to cover a path rule. §3 also says the cap's "mapping row in `file_cap_logic`'s oracle" — that
module maps `Handle::File` rights only (`file_cap_logic.rs:110-163`); `ArthurStore` is a new `Handle` kind with
`CapRights`, and its mapping belongs in `sched::process`, next to `SystemStore`. Correct the text before someone
adds a meaningless row to the file oracle.

**Off, bit for bit.** §4 says off means `is_arthur_store_path` is never called, no cap is minted and
`private_tree_check` is `system_store_check` — today's behaviour. That is true only for the kernel check. It does
not answer the dispatch's question:
- A volume written with the feature on contains ordinary NeoFS entries under `.arthur` (no format change, no
  marker). Boot the feature-off kernel on it: every `/neofs` scope can open `/neofs/.arthur/memory/x` again.
  That is today's behaviour, and it is the protection that is lost, not the data. Turning it on later makes the
  existing tree private retroactively, and an existing *user* folder named `.arthur` becomes unreachable to
  Files (the design says this in §1 but not in §4's off-statement). Say both.
- **The Files root flip is the sharper case.** §5 returns Files to `/neofs` "when this lands". If that ships
  with `arthur-store` off (the default), the build is `system_store_check`-only, `/neofs/.arthur/...` is not a
  `.system` path, and Files can read it — #155's `/neofs/Documents` mitigation is reverted while the gate is
  dark. Concrete input: feature-off product build, Files at `/neofs`, `SYS_OPEN
  "/neofs/.arthur/memory/files-probe.txt"` with `READ|LOOKUP` → 0 (open succeeds). The Files flip must be
  compiled under the same feature (or the product must enable `arthur-store` in the same image), and §4's "bit
  for bit" must name Files' root as part of "off".
- **Feature matrix.** `private_tree_check` "tests both rules": with `arthur-store` on and `system-store` off,
  there is no `SystemStore` cap anywhere, so testing the `.system` rule makes `/neofs/.system/...` `EPERM` for
  every process — an unrelated store becomes unreachable. Each rule must be compiled and tested under its own
  feature (`#[cfg(feature = "system-store")]` / `#[cfg(feature = "arthur-store")]`), and the gate should build
  the four combinations.

## 9. FAIL — good discriminators, but missing legs for items 1, 4 and 5, and the control's listing expectation

§6's path table covers the syntactic forms and the 47-byte name; the cap-derivation leg covers item 2; the
switch-off equality covers item 8; the scenario's Files legs are a real `/neofs`-scope negative test and the
control build is the right shape. Missing:
- **`mkdir_at`.** The dispatch's item 1 names it; the scenario lists `stat_at`, `unlink_at`, `rename_at` only
  (§6, QEMU bullets). Concrete missing input: `SYS_MKDIR_AT(fd=/neofs, ".arthur")` from Files → `EPERM`, and
  `SYS_MKDIR_AT(fd=/neofs, "x")` → 0 (positive control).
- **`model_load_path`.** §1 says it is checked; §6 has no leg. Concrete: `SYS_MODEL_LOAD("/neofs/.arthur/m")
  → EPERM` for Files.
- **Readdir of the tree.** No leg for the F1a handle (readdir through Arthur's scope handle). If F1c is adopted,
  the leg is: child with the scope handle → `SYS_READDIR` → `EPERM`; `/neofs` → still lists `.arthur`.
- **Ancestor rename.** No leg for F1b.
- **Case / Unicode / 256-byte row** for item 5.
- **Cross-account** for item 4 (even a host KAT of the predicate alone cannot show it; it needs the scope
  argument or a scenario with two homes).
- **The control build's listing.** §6 says the control "passes every one of Files' attempts"; with the control
  on, `stat_at` on `.arthur` succeeds, so Files' listing *does* contain the row. Give the control its own
  expectation, or the two legs contradict each other.
- **Name the byte equality precisely.** "The switch-off equality" is a host KAT over `(path, cap-held)` inputs,
  not a byte comparison of a built image. Say that; a dead branch still changes layout, and `.system`'s own
  history has no byte-identical-image test.

## 10. PASS — both recommendations are right; two caveats to write down

**Q1 (Files refuses `.arthur` and `.system`).** Not wrong, but it is UX, not the boundary: the kernel already
refuses `.arthur` anywhere (§1) and `.system` at a mount's top level, so the Files rule only turns `EPERM` into
"That name is reserved." Apply it on create, rename **and** copy/upload destinations (otherwise a paste of a
folder named `.arthur` surfaces a raw `EPERM`), and share one reserved list with the picker's existing
`.system/`/`.arthur/` hide list so the two cannot drift. Note that Files refusing `.system` *everywhere* is
stricter than the kernel, which reserves only the top-level name — intended, but say so, or a deep user folder
named `.system` is refused by Files and allowed by the kernel.

**Q2 (root at `/neofs` now, the account home after L3).** Not wrong, with two conditions: (a) only in a build
with `arthur-store` on — see item 8; (b) after L3 the home, because `/neofs` is the whole volume and, with the
F1b rename hole, Files at `/neofs` is exactly the process that can move a home's parent. Before L3 there is one
account, so that is the owner moving their own folder; after L3 the home scope is the boundary.

## What would falsify the blocking findings

- **F1a:** spawn `worker` from Arthur with his scope handle and `SYS_READDIR` it with `arthur-store` off. If the
  listing is refused, the scope handle is not inheritable as I read it and the finding is falsified; if it lists
  `memory`/`grants.json`, F1a stands.
- **F2:** an implementation where `SYS_HANDLE_INFO` on a second `arthur` spawned by a `/neofs`-scoped process
  reports `KIND_ARTHUR_STORE` is the spread. If the mint is refused for that spawn (the caller is not the session
  root, or the inherited scope is not inside the tree), the finding is falsified.
- **F3:** a scenario that signs in two accounts and shows the second session root cannot open the first home's
  `.arthur` — if the session root has only its home scope, the boundary is real and only the text is missing.
- **F4:** a product image with `arthur-store` off and Files at `/neofs` where `SYS_OPEN
  /neofs/.arthur/memory/x` is `EPERM` — it cannot be, because the compiled check is `system_store_check`; the
  finding stands unless the Files flip is feature-gated.

## Scope of this read

Design text and the code it names, at `origin/main` `79a728cd8` (identical for those files at `f3881a969`), read
before the branch was rebased. No build, no QEMU run, no edit to the design.
This is a docs-only RETURN (`Plans/`), so the code close-gate does not apply; the branch is cut from current
`origin/main` and carries only this file.

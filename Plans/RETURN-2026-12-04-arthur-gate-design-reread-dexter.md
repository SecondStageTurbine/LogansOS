<!-- SPDX-License-Identifier: CC-BY-4.0 -->
This is the security read of the design; it stands in for Muse while J.c. is away (DeepSeek, a different model
family from the Claude author).

# RETURN: security re-read — the kernel gate for Arthur's private tree (design r2)

Reviewed: `docs/THINK-2026-12-04-arthur-private-tree-gate.md` at `38127dbe` (PR #167,
`claude/arthur-gate-think-r2`), against the code at the same tree. Every file cited below is byte-identical at
`origin/main` `849cb44f3` (checked with `git diff 38127dbe origin/main -- <file>`), so the line numbers hold on
current `main`. Previous read: relay 471, `Plans/RETURN-2026-12-04-arthur-tree-gate-design-dexter.md`
(4 pass, 6 fail).

**Verdict on the six failed items:**

| Item | What it was | r2 verdict |
|---|---|---|
| 1 | `readdir` through a handle inside the tree; ancestor rename | **PASS** (§1.3, §1.4 cover both) |
| 2 | The cap's mint | **FAIL (narrow)** — mint is now possible and unforgeable, but the by-kind list and the normal Arthur spawn are wrong as written (§1.2) |
| 4 | The account boundary | **PASS** (§1.5: the cap's `tree`, the session root exempt) |
| 5 | Names compared as bytes / case / Unicode | **FAIL (narrow)** — the byte/case/Unicode text and KATs are right, but FAT's 8.3 short name is a second alias the design's claim does not cover (§1.1) |
| 8 | What "off" means; Files' root tied to the feature | **PASS** (§4; two prerequisites to add) |
| 9 | Gate legs | **FAIL (narrow)** — the legs are added, but the control build's expectations contradict the cross-account leg, and the raw `/neofs` `readdir` positive leg is still missing (§6) |

The revision is a real improvement: the two operational holes I raised (F1a/F1b) are closed, the account boundary
is now stated and comes from the cap, "off" is defined, and the Files flip is tied to the switch. The four passes
from relay 471 (items 3, 6, 7, 10) still stand; the one note on item 6 is folded into item 9 below (the gate is now
inside `sys_readdir_impl`, so the parent listing needs its own positive leg).

## 1. PASS — `readdir` inside the tree and an ancestor rename are both covered

**F1a, `readdir`.** §1.3 adds `private_tree_check(proc, "/" + scope)` in `sys_readdir_impl`
(`kernel/src/arch/x86_64/syscall.rs:7502`). The scope is available on every directory `File` handle:
`open_root_temporary` sets `file.scope = Some(normalized)` for any directory (`kernel/src/fs/mod.rs:2101-2103`),
and `file_lookup_with_rights` returns the handle's `Arc<OpenFile>` (`syscall.rs:8202-8218`). So Arthur's child,
spawned with the `/neofs/.arthur` scope, now gets `EPERM` from `SYS_READDIR`; a `/neofs` handle still lists
(scope `neofs`, not private). The predicate is the handle's own scope, which is the right cut: it closes the tree
listing without touching the parent listing.

**F1b, ancestor rename.** §1.4's walk is the right shape. The tree's own name is already caught by the per-name
check on both sides of `rename_at` (`dir_op_handle`, `syscall.rs:7951-7963`; both sides at `:8010-8038`); a rename
*into* the tree is the destination path; a rename of the tree itself is the source name `.arthur`; a rename of an
ancestor is the only hole left, and the subtree walk closes it. `unlink_at` needs no walk because NeoFS refuses a
non-empty directory (`kernel/src/fs/neofs/inode/dir_ops.rs:197`), and `/neofs` — the only ancestor before L3 — is
a mount root (`fs/mod.rs:190`/`:636-638`). Pass.

Implementation notes, not coverage fails: the walk's lock statement is wrong (new decision 3), and "the path's
tree" for a nested `.arthur` is unspecified (new decision 1).

## 2. FAIL (narrow) — the mint is specified and unforgeable, but condition 4 and condition 2's reason are wrong, and the by-kind list misses a grant syscall

The shape is right. Only the kernel can construct the cap; it is minted at a spawn the session root asks for, on
an explicit flag, bound to the inherited private scope's tree; it carries `USE|STORE` with no `GRANT`/`DERIVE`;
`sys_spawn` refuses the kind and `sys_grant` would refuse it. The name-keyed spread is gone.

**No route gets the every-tree cap without the session root's authority.** The only constructor is the kernel
root path (`process.rs:1475-1490` pattern); `sys_spawn`'s inherit loop refuses `SystemStore` by kind and would
refuse `ArthurStore` (`syscall.rs:2121-2123`); `sys_grant` refuses it by kind (`:9251-9256`); `derive_handle`
needs `DERIVE` (`process.rs:3603-3605`), which the kind never has; there is no dup syscall. So the answer to the
dispatch's question is **no route today**. What is wrong is *why*:

**(a) Condition 4 refuses the WM's actual Arthur spawn.** The current `spawn_arthur`
(`userland/neo-init/src/desktop_session.rs:2905-2927`) opens `MEMORY_DIR` = `/neofs/.arthur/memory`
(`:104`) and passes it in `inherited`, then `sys_spawn_scoped` adds `/neofs/.arthur` and `/boot`. That is **two
private-scoped directory caps**, not one. Both are inheritable: the memory handle is opened with exactly
`LOOKUP|READDIR`, so `is_spawn_inheritable_dir_cap` takes the `own_dir` arm (`process.rs:1441-1451`); the
`.arthur` scope carries `GRANT_RESERVED` under `cap-rooted-open`/`file-caps`. With the flag, condition 4 sees two
and answers `EPERM`, so Arthur is spawned without a cap and every `.arthur` open fails. Concrete input:
`spawn_arthur` as written, with `SPAWN_FLAG_ARTHUR_STORE`; expected `EPERM` under "exactly one". Fix: make the
condition "exactly one private **tree**, and every private-scoped inherited cap is under it" (both of Arthur's
are under `/neofs/.arthur`), and bind the cap to that tree. That also removes the need to drop the memory handle
and move Arthur's handle indices.

**(b) The by-kind claim misses `SYS_TRY_GRANT`.** §1.2 says `sys_spawn` and `sys_grant` get explicit
`ArthurStore` arms. `SYS_TRY_GRANT` is a second grant syscall (`syscall.rs:6926-6963`) and its body has only the
`Installer` arm; it does not carry the `SystemStore`/`MountAuthority`/`PowerControl` arms that `sys_grant` has
(`:9245-9265`). Today the cap's lack of `GRANT` blocks it at `:6949-6953`, so there is no live route — but the
design's stronger claim ("by kind, whatever its rights") is false. Concrete input: the exact future change §1.2
anticipates, an `ArthurStore` carrying `GRANT` (a test-only build); `SYS_TRY_GRANT(chan, arthur_h, …)` passes the
meta check, finds no kind arm, and the recipient receives the cap. Add the arm to `sys_try_grant_impl` as well,
and add it to the KAT. (The same is true of `SystemStore` today; this is not a new hole, but the design is
extending the pattern and should close it.)

**(c) Condition 2's reason is false.** The `/` `RootDirCap` is not "minted only into the session root". It is an
ordinary `File` cap carrying `GRANT_RESERVED|DERIVE_RESERVED` (`process.rs:1368-1392`), and `sys_spawn_client`
derives a `/` RootDirCap with `CLIENT_ROOT_CAP_RIGHTS` (`meta_rights::USE|DERIVE|GRANT|REVOKE`; `libneo/src/lib.rs:1204-1235`)
into any client it spawns. So condition 2 is satisfiable by many processes. The non-delegable gate is
**condition 3**, the every-tree `ArthurStore`: kind-refused at spawn and grant, no `DERIVE`, no constructor. Today
condition 3 holds, so no route exists; but the text should say the security rests on condition 3, or a future
delegation of the every-tree cap would open the mint to every `/`-capped client.

**(d) The ABI is unnamed.** `sys_spawn` has no flags word today: `sys_spawn_impl` takes the name, the handle
array and feature-gated extra words (`syscall.rs:2040-2060`; the budgeted/stdio variants are separate
wrappers). §1.2's "a new bit in the spawn call's flags; the build picks the exact encoding" is acceptable only if
the build dispatch names it: a new syscall variant (the budgeted/stdio precedent) or a zero-defaulted flags word.
Do not overload an existing feature word, or an old caller can set the mint bit by accident.

Verdict: **FAIL (narrow)** — the mint is possible and unforgeable today, but (a) breaks Arthur's normal spawn, (b)
leaves a grant path outside the by-kind rule, and (c) states the wrong non-delegable condition.

## 3. PASS — the account boundary is stated and comes from the cap

§1.5 does what the finding asked: the boundary is the cap's `tree`, not the holder's scopes; an Arthur spawned
with a cap on `/neofs/home/a/.arthur` does not pass for `/neofs/home/b/.arthur/x` even with a scope above both;
the session root is the one every-tree holder and is trusted, as it already is with `.system` and `/`; before L3
there is one account and one tree. This is the missing paragraph from relay 471, and it is right. The residual
(WM-only path moves) is stated and carried into Q4. Pass.

## 4. FAIL (narrow) — the byte/case/Unicode text is right, but FAT aliases by short name as well as case

The normalisation gap is closed: §1.1 says names are compared as bytes, with FAT's `char::to_uppercase` fold and
no Unicode normalisation; §6 adds `.ARTHUR`/`.Arthur`, a decomposed/look-alike spelling, a 47-byte dir-op name
and a 256-byte path. NeoFS compares `entry.name == *part` byte-exactly (`fs/neofs/inode.rs:359`); FAT folds case
(`fs/fat.rs:313-319`); nothing in the VFS normalises. Two names that *render* the same — an NFD or confusable
spelling — are different byte strings, hence different directories on every filesystem here, so they **cannot**
reach the tree. That answers the dispatch's question, and it is correctly stated.

What the claim does not cover is FAT's **short-name alias**. `FatDir::find` matches either the long name or the
8.3 short name (`fs/fat.rs:306-310`), so a directory whose long name is `.arthur` has a short name (e.g.
`ARTHUR~1`), and `SYS_OPEN("/neofs/data/ARTHUR~1/x")` resolves to the same directory. The folded path check sees
`ARTHUR~1`, not `.arthur`, and passes. Concrete input: a FAT volume mounted at `/neofs/data` with a directory
`.arthur`; a `/neofs/data` scope opens `ARTHUR~1/x` -> 0, then the tree's contents. Only the session root can
mount (`mount-authority`), so this is not live today; but §1.1's claim "no case-folding volume mounted inside a
tree, or above one, can alias the tree's name" is false, and the mount-authority rule should say "no filesystem
that resolves aliases (FAT 8.3, hard links, or any normalisation) at or above a tree" rather than only "no
Unicode-normalising filesystem". (Hard-linking a directory is not creatable through the current syscalls, but
say "alias" generally, because the rule is about the filesystem, not about today's syscall list.)

## 5. PASS — "off" is now defined, and Files' root is tied to the switch

§4 answers relay 471's F4:
- **Off, in the kernel:** no `is_arthur_store_path`, no mint, no readdir/rename checks; `private_tree_check` is
  `system_store_check`; "bit for bit" is explicitly a host KAT over the `(path, cap held)` table, not an image
  comparison. Correct — a dead branch changes layout, and `.system` never claimed otherwise.
- **Off, on a volume written with it on:** the tree is ordinary entries, no format change and no marker; booting
  off loses the protection, not the data; turning it on later makes existing `.arthur` folders private
  retroactively, including a user's own folder of that name. Both are stated.
- **Off, in Files:** the `files-root-volume` userland feature selects `/neofs`, enabled only through an image plan
  that also enables the kernel's `arthur-store`, and `Build Checks` fails a plan with one without the other. That
  is the right mechanism (the userland feature cannot enable a kernel feature by itself, so the image plan is the
  enforcement point).
- **Feature matrix:** each rule under its own feature; four combinations built. Correct.

Two additions required, neither a fail of item 8:
- **Name the prerequisite.** `arthur-store` needs `cap-rooted-open` (which already implies `file-caps`,
  `kernel/Cargo.toml:102-111`) and `neofs-dir-ops`. Without `cap-rooted-open` there is no `/` RootDirCap and no
  private-scope inheritance, so conditions 2 and 4 can never be met and Arthur gets no cap; the path check still
  protects Files (the every-tree cap is a plain kernel mint), but Arthur's own reach is broken. The image plan
  and the four-way matrix should include the prerequisite, or reject `arthur-store` without it.
- **The flag with the feature off.** Say the spawn is refused (`EINVAL`/`EPERM`) rather than silently ignoring
  `SPAWN_FLAG_ARTHUR_STORE`; a caller that asks for the cap and gets a child without it is a silent failure.

## 6. FAIL (narrow) — the added legs are real, but the control build contradicts the cross-account leg and the raw `/neofs` `readdir` positive is still missing

The new legs cover the old gaps: `mkdir_at`, `SYS_MODEL_LOAD`, readdir through Arthur's scope, the ancestor
rename, the case/NFD/256-byte rows, the cross-account bound cap, the control's Files listing, and the host-KAT
meaning of switch-off equality. Good.

**The control contradiction.** §4: `neo-test-arthur-store-control` "makes every caller pass both the `.arthur`
check and the ancestor walk." §6's cross-account leg expects a child with a cap bound to
`/neofs/home/a/.arthur` and a scope on `/neofs/home` to open `home/a/.arthur/g` (0) and be refused
`home/b/.arthur/g` (`EPERM`) — "the boundary coming from the cap, not the scope." Under the control the path
check passes for that child, so the same `home/b` open returns 0, not `EPERM`. Yet §6 also says "the mint, the
binding and the kind refusals are unchanged, because the control only opens the path rule and the walk." The
binding *is* the path rule's tree comparison, so it is not unchanged. Concrete input: control build, cross-account
child as above, `SYS_OPEN "home/b/.arthur/g"` -> 0. Fix by saying the control opens only the cap-presence refusal
(a cap-less caller passes) but keeps the tree match, or by exempting the cross-account/binding leg from the
control and giving it its own expectation. As written, the gate cannot both keep the binding and make "every
refusal above 0".

**The parent listing has no raw leg.** The scenario's "Files' listing has no `.arthur` row" is a *userland skip*,
not the syscall. Because the gate is now inside `sys_readdir_impl`, an over-broad predicate (e.g. a prefix test
rather than component matching) would refuse the `/neofs` listing, and Files would still show no row (it skips on
`EPERM`). §1.3 claims a `/neofs` listing is unaffected; §6 does not test it. Concrete missing leg:
`SYS_READDIR(fd opened at /neofs)` returns a positive byte count for the `.arthur` row, not `EPERM`.

## The main new decisions

### The cap names one tree by path, not by inode — PASS, with the citation's path corrected

**Citation.** The file is `kernel/src/fs/neofs/inode/dir_ops.rs`; the dispatch's path,
`kernel/src/fs/neofs/dir_ops.rs` (and §1.5's shorthand `dir_ops.rs`), points at a file that does not exist. Lines
17-22 are the module doc, and the claim is right: copy on write
gives every new directory version a new inode block and generation, so a NeoFS directory has no identity that
survives a change beneath it. The other cited lines (`:197` `NotEmpty`, `:265-267` `Exists`, `:419-433`
`subtree_height`) are in that same file and correct.

`KIND_ARTHUR_STORE = 21` is free: `KIND_PIPE` is 20 (`kernel/src/sched/handle_info_logic.rs:47-49`). The v1
record has no field for the tree path, only kind/rights/flags, so `SYS_HANDLE_INFO` does not leak which tree a
cap names. That is the right shape; keep the tree out of the record.

**Does a path binding plus the rename rule keep the bound path naming the same tree?** For every caller without
the every-tree cap, yes:
- the tree's own name is caught by the per-name check on both sides of `rename_at`;
- every ancestor move is caught by the walk;
- `unlink_at` cannot remove a non-empty ancestor, and the tree cannot be emptied without the cap;
- before L3 the only ancestor is `/neofs`, a mount root, which cannot be renamed (`fs/mod.rs:190`,
  `:636-638`).

The only actor that can move or re-point a tree is the every-tree holder (the session root/WM), and §1.5/Q4 say
it must not while a session is live. That is the honest residual: a *path* binding is only as stable as the WM's
rename policy, so it must live in the L3 dispatch, not only in this THINK.

Two text gaps:
- **The walk crosses one filesystem.** It is a NeoFS traversal of the moved directory; a mount point under that
  directory is a `DirEntry` on the parent volume, not the mounted volume's contents. Moving the directory moves
  the mount point's path, and the mount table is path-keyed, so the mount is lost/stale rather than re-pointed.
  That is an availability issue for the WM (the only actor that can mount), not a cross-account route, but say
  "keep mounts out of a home" in the L3 requirements.
- **Nested `.arthur`.** §1.1 says the tree is "the path up to and including that component" but does not say
  *which* component when a path has two (`/neofs/.arthur/x/.arthur/y`). It must be the **first** `.arthur`
  (the outermost tree), or a cap bound to `/neofs/.arthur` will not pass for a nested `.arthur` under it and
  Arthur cannot reach his own folder. State it, and add a KAT case.

### The mint — FAIL (narrow); see item 2

No route obtains the cap without the session root's authority today, because the every-tree cap is the only
non-delegable thing in the chain (condition 3). But (a) condition 4 refuses the existing `spawn_arthur` (two
private scopes under the same tree), (b) `SYS_TRY_GRANT` has no kind arm, (c) condition 2's "only the session
root" is false — root caps are delegable, and `sys_spawn_client` hands `/` caps to clients. Fix the condition to
"exactly one private tree, every private scope under it", add the `ArthurStore` arm to both grant syscalls, and
say the every-tree cap is the gate. The ABI needs a named encoding.

### A directory rename by a caller without the every-tree cap — FAIL as written: the walk does not run under the lock, and the text would make it do so

§1.4 says the walk "runs under the rename's existing lock, on the plan it already reads." The code it cites says
the opposite. `after_reads` (`dir_ops.rs:94-114`) takes the root entries under a short lock, runs the `read`
closure **with no lock held** (`:101`), and only then takes `DirOpLock` (`:106`); the module doc states "it never
reads under the lock, on any path (#106 relay 399)" (`:88-93`). The existing `subtree_height` call is inside that
read closure (`:273`), so a name walk added there runs pre-lock. That is the correct shape: moving a large walk
under `entries` would hold the namespace spinlock across device reads (the #106 F2 hazard) and block every
directory op on the volume for the duration. Fix the sentence and the KAT; the implementation must run the walk
in the read phase and let the generation check re-run it.

**Cost and stall.** One cached inode + directory read per directory in the moved subtree, depth bounded by
`MAX_DEPTH` = 16, entries per directory bounded by `FS_BLOCK_SIZE / DIRENT_SIZE` (64), but the *number of
directories* is not bounded by `MAX_DEPTH`; a large tree is O(directories). Correctly done, the namespace lock is
not held, so other callers are not blocked; the caller itself can be stalled (a self-DoS on its own subtree), and
a concurrent commit forces up to `READ_BEFORE_LOCK_TRIES` = 8 full re-walks, after which the rename returns
`Contended` (EAGAIN) (`:50`, `:98-113`). Done as written (under the lock), it can stall every directory op on the
volume, not just the caller. The cap-less caller can only trigger it on a directory its own scope contains, so
this is not a cross-tenant stall; say that.

### Names fold like FAT, otherwise bytes; no Unicode normalisation — the render-alike answer is no, but the FAT short-name alias is a second door

Two names that *render* the same cannot reach the tree: no filesystem here normalises, so an NFD or confusable
spelling is a different byte string and a different directory. The fold is the strict direction on NeoFS
(`.ARTHUR` is refused even though it is a different directory). That part is right.

The FAT alias is the gap: `find` matches the 8.3 short name as well as the long name (`fat.rs:306-310`), so
`.arthur`'s short name (`ARTHUR~1`) opens the same directory while the folded check sees a different component.
Mount authority (root only) means it is not live today. Either ban alias-capable filesystems at or above a tree
in the mount rule, or state the residual and stop claiming the case fold alone makes a case-folding volume safe.
The same applies to `.system` in Q3.

### Files gets its `/neofs` root only with `arthur-store` — PASS

§4's `files-root-volume` + xtask image plan + `Build Checks` pairing satisfies the dispatch's check. Make the
pairing a hard build error, not a comment, and add the `cap-rooted-open`/`neofs-dir-ops` prerequisite to the
image plan (see item 8). With both off, Files stays at `/neofs/Documents` as #155 ships it; with `arthur-store`
on and the Files feature on, the gate is compiled. Good.

### Q3: `.system` gets the same case fold — right

`is_system_store_path` compares exact bytes today (`fs/mod.rs:2441-2448`), and FAT folds, so a FAT volume mounted
at a mount's top level would let `.SYSTEM` open `.system`. Only the session root mounts, so it is not live, but
the fold is the strict direction and costs nothing. Own commit and own KATs is right. Two notes: keep `.system`'s
existing top-level/mount-top-level scope (do not silently make it any-component while adding the fold), and the
same FAT short-name alias applies — the fold is not the whole answer for FAT.

### Q4: the L3 requirements — (b) is right; (a) is too weak

(b) "each session is handed a cap on its own home only" is right, and it is what makes the cap's `tree` the
account boundary.

(a) "the broker never renames an account home, or its parent, while a session for that account is live" is not
enough. It permits the re-point while the account is signed out, and that is exactly when the next sign-in's cap
is minted. Concrete input: both accounts signed out; the broker renames `home/a` -> `home/a.old` and `home/b` ->
`home/a` (no live session, so (a) allows it); account A signs in, the broker hands A a scope on `/neofs/home/a`
and a cap bound to `/neofs/home/a/.arthur`, which is now **B's** tree; A reads B's memory. The cap binds to the
path the broker gives it; it cannot tell that the path was re-pointed. Strengthen to "the broker never renames a
home or its parent at all, or does so only with an atomic account→home mapping update and no other account's home
taking the path", and say in the L3 dispatch that the broker is the session root and still holds every tree, so
the boundary is between app sessions, not against the WM.

Q3 and Q4(b) are right; Q4(a) needs the stronger wording above before it goes into the L3 dispatch.

## What would falsify the blocking findings

- **`SYS_TRY_GRANT`:** a test build that gives `ArthurStore` an explicit `GRANT` and a `SYS_TRY_GRANT` of it to a
  recipient. If the recipient does not receive it, the by-kind list is complete and the finding is falsified; as
  the code stands, only `sys_grant` would refuse.
- **Condition 4:** run `spawn_arthur` with the flag without changing the caller. If it mints one cap, the
  two-scope reading is wrong; with `MEMORY_DIR` and the `.arthur` scope both present, it should be `EPERM`.
- **Condition 2:** spawn a client with `sys_spawn_client`, then try the mint from it. If condition 2 alone
  refuses it, the `/` cap is not delegable as I read; if it fails only on condition 3, the text's reason is
  falsified and the cap's `tree` is the real gate.
- **The walk's lock:** instrument `after_reads` / the walk. If the walk executes while `entries` is held, my read
  of `:94-114` is wrong; the code as written runs it before `DirOpLock::new`.
- **FAT short name:** mount a FAT volume with `.arthur`, open it by its 8.3 short name. If the path check refuses,
  the alias finding is falsified; `find` matches `short_file_name` as well as `file_name`.
- **Control contradiction:** build `neo-test-arthur-store-control` and run the cross-account leg. If `home/b`
  still refuses, the binding survived the control and the contradiction is only wording; if it opens, the leg
  needs its own control expectation.
- **Q4(a):** sign both accounts out, swap their homes, sign A in. If A cannot reach B's tree, the broker's
  account→home mapping is stable despite the renames and my concern is falsified.

## Scope of this read

Design text and the code it names, at `38127dbe` (PR #167), with the cited files identical at current
`origin/main` `849cb44f3`. No build, no QEMU run, no edit to the design. This is a docs-only RETURN (`Plans/`), so
the code close-gate does not apply; the branch is cut from current `origin/main` and carries only this file.

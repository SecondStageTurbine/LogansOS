<!-- SPDX-License-Identifier: CC-BY-4.0 -->
This is the security read of the design; it stands in for Muse while J.c. is away (DeepSeek, a different model
family from the Claude author).

# RETURN: security re-read — the kernel gate for Arthur's private tree (design r3)

Reviewed: `docs/THINK-2026-12-04-arthur-private-tree-gate.md` at `06f96917` (PR #167,
`claude/arthur-gate-think-r2`), against the code at the same tree. Every code file cited below is byte-identical at
current `origin/main` `f9c610fd9` (`git diff 06f96917 origin/main -- <file>` prints nothing), so the line numbers
I give below are current-main ones; the design's own `spawn_arthur` range is stale (see item 5). The one exception
is the Files listing behaviour, which is #155's branch
(`claude/f1b-files-app`), not `main`: #155 is not merged, so I checked that branch for the design's "Files does
this since #155" claim. Previous read: relay 478, `Plans/RETURN-2026-12-04-arthur-gate-design-reread-dexter.md`
(7 pass, 3 fail; the three narrow fails were items 2, 5 and 9).

**Verdicts on the four items and the folded notes:**

| # | Item | r3 verdict |
|---|---|---|
| 1 | The mint (§1.2) — any route without the session root? | **PASS** — no route today; one QEMU leg under-specified (note) |
| 2 | Aliases (§1.1) — another alias left? | **PASS** — no alias to the reserved entry in this driver; fold must be the same function (note) |
| 3 | Gate legs (§4, §6) — control, cross-account, raw readdir | **PASS** — the r2 contradiction is gone and the readdir positive is the right leg; three gate-leg notes |
| 4 | The new syscall — smallest sound way? | **PASS** — yes; ABI review checklist below |
| 5 | The folded notes | **FAIL (narrow, text only)** — §6 Prior art still says the walk runs "under the rename's existing lock"; §3's guard list still omits `SYS_TRY_GRANT`; §1.2's `spawn_arthur` line range is stale |

The three r2 narrow fails are fixed: condition 3 now names one tree and fits `spawn_arthur`'s two private
scopes; the `/` `RootDirCap` is no longer called the gate; `SYS_TRY_GRANT` has an arm; the ABI is named; the FAT
short name is covered; the control build no longer contradicts the cross-account leg; the raw `/neofs` readdir is
a leg. The remaining fail is a text inconsistency, not a hole. Details and the concrete build checks follow.

## 1. PASS — the mint (§1.2): no route mints or obtains the cap without the session root

**No route today.** Taking the design's conditions in order:

- **No constructor but the kernel root path.** The every-tree copy follows `SystemStore`: it can only be built by
  the kernel (`root_system_store_cap()` pattern, `process.rs:1475-1491`) and installed through
  `root_inherited_caps()` (`main.rs:1122`, called at `main.rs:473` for the product's initial init spawn; the test
  harness calls it for its own root). There is no create syscall, and `SYS_HANDLE_INFO` only reports the kind and
  rights (`handle_info_logic.rs`), never a tree.
- **No `DERIVE`.** `derive_handle` refuses without it (`process.rs:3603-3605`), and the kind's rights are
  `USE|STORE` only. `with_cap` preserves the rights; there is no second derive path for this kind.
- **No `GRANT`.** `sys_grant` refuses it by kind (`syscall.rs:9240-9260` pattern) and `SYS_TRY_GRANT` now gets the
  same arm (`sys_try_grant_impl`, `:6926-6963`; the missing-`GRANT` stop is `:6943`). `complete_grant`
  (`process.rs:4068`) can only install what one of those two put in the channel, so it cannot be a bypass while
  both donor-side arms exist.
- **No inheritance.** Every spawn variant (`SYS_SPAWN`, `SYS_SPAWN_BUDGETED`, `SYS_SPAWN_BUDGETED2`,
  `SYS_SPAWN_STDIO`) calls `sys_spawn_impl` (`syscall.rs:2040`), and the inherit loop's explicit kind arm
  (`:2123` pattern) precedes the generic `GRANT` branch at `:2155`. That ordering matters for the test-only
  `GRANT` cap and must be a KAT.
- **No other cross-process move.** The only syscalls that install a handle into another process are spawn, grant
  and try-grant. `SYS_REVOKE`/`SYS_CLOSE` remove; `SYS_HANDLE_INFO` reports; `SYS_DERIVE` is the same-process
  derive. There is no dup-into-another-process and no `openat`.
- **The every-tree cap is the session root's, and only the session root's.** The root install gives it to the
  initial init process alone; a client spawned by `sys_spawn_client` gets a `/` `RootDirCap` (delegable, per r2's
  correction), not this kind. A client that receives Arthur's scope handle still has no `ArthurStore`, and every
  path operation through the scope is refused (§1.3).

**The real spawn still meets condition 3.** `spawn_arthur` (`desktop_session.rs:2955-2982`) opens
`/neofs/.arthur/memory` with exactly `LOOKUP|READDIR` (`MEMORY_DIR`, `:104`), and `sys_spawn_scoped` adds the
`/neofs/.arthur` scope plus `/boot` (`libneo/src/lib.rs:1239-1253`, `:1262-1283`). The memory handle is
inheritable by the `own_dir` arm (`process.rs:1441-1451`), and with `arthur-actions` the `plain_dir` derive keeps
exactly those file rights. Two private scopes (`neofs/.arthur/memory`, `neofs/.arthur`), one tree
(`neofs/.arthur`), so the mint binds to `neofs/.arthur`. `/boot` is not private and is ignored by condition 3.
The r2 (a) fail is closed. The design's citation for this function is stale, though: it says
`desktop_session.rs:2905-2927`, but at `06f96917` `spawn_arthur` is at `2955-2982` (the cited range is the end of
the damage/present code). The claim is unaffected; the line range needs updating.

**One note — the QEMU "mint, refused" leg does not isolate condition 2.** §6's test client is "spawned with
`sys_spawn_client` (so it holds a `/` cap)" and calls the new syscall. It passes no private scope, so it fails
condition 3 as well as condition 2. Concrete input: `SYS_SPAWN_ARTHUR_STORE("arthur", 0 handles)` returns
`EPERM`; delete condition 2 from the kernel and the same call still returns `EPERM` (condition 3). The leg passes
without condition 2. Fix: spawn that client with Arthur's `/neofs/.arthur` scope handle (a directory cap under
the tree) in its inherited set, so condition 3 holds and the only remaining refusal is condition 2. The host KAT
"each condition failed alone" can do this; the QEMU leg's "on condition 2" label should be either made true or
dropped. This is a gate-quality note, not a route.

**Defense in depth, for the build.** Put the kind refusal in `complete_grant` as well as the two donor-side
syscalls. The donor-side arms are sufficient today (the payload cannot exist otherwise), but that is the single
chokepoint every future grant path shares.

## 2. PASS — aliases (§1.1): no alias to the reserved entry remains in this driver

**The FAT short-name fix closes the r2 finding.** `FatDir::find` matches the long name *or* the short name
(`fat.rs:300-311`). A directory whose long name is `.arthur` has a short name such as `ARTHUR~1`; the design now
refuses that short-name match when the entry's long name folds to `.arthur`/`.system`. `.arthur` by its long name
still resolves, and is then private. The mount rule ("anything but its own bytes") covers any other filesystem
that resolves aliases.

**Trailing dot or space: no alias to the same entry in this driver.** `normalize_absolute_path`
(`fs/mod.rs:2464-2483`) does not trim trailing dots or spaces, `same_name` compares the raw strings, and
fatfs's `file_name()` returns the LFN verbatim (no trim). So `.arthur.` and `.arthur ` are different entries from
`.arthur` — they cannot reach the reserved tree, and are not made private by the rule (the design's strict
direction is about case, not about silently equating names the driver keeps distinct). A FAT driver that *did*
trim on lookup would be an "alias by anything but its own bytes" and is covered by the mount rule. Note the
mount rule is a policy plus a doc comment, not a generic enforcement; FAT's `find` is the only implemented driver
that needs the fix today.

**The fold must be the same function on both sides.** `same_name` uses
`a.chars().flat_map(char::to_uppercase).eq(b.chars().flat_map(char::to_uppercase))` (`fat.rs:315-319`). The path
rule must use the same `flat_map` form (not `to_uppercase().next()`, not ASCII-only). If it does, a name that FAT
would fold to `.arthur` is already a private component by the path rule, so there is no long-name alias; a name
that differs after the fold does not match `.arthur` in `find` either. Concrete input for the KAT: a FAT entry
with long name `.arthur`, short name `ARTHUR~1`: by `ARTHUR~1` -> `NotFound`; by `.arthur` -> resolves, then
private; by `.ARTHUR` -> resolves (FAT folds), then private. A multi-char expansion case is not needed for
`.arthur`, but the shared fold is the invariant; a look-alike KAT must pick bytes that differ *after* the fold,
or it is private by the rule (the design's own "differs in bytes after the case fold" sentence is the correct
one).

**Two build notes on the `find` change.** (i) `find` must `continue` past the refused short-name match, not
return `NotFound` immediately: a later entry whose long or short name matches the same requested name must still
resolve. (ii) Refusing the short name of any `.system` entry at any depth is stricter than the kernel's
top-level-only `.system` rule; if that is intended as the one-name policy (Q3 says it covers `.system`), say so,
because a nested user `.system` becomes unreachable by its short name.

## 3. PASS — the gate legs (§4, §6): the r2 contradiction is gone

**The control is now coherent.** §4 says the control lifts only the no-cap refusal and "the tree match is not
opened"; §6's cross-account child holds a bound cap, so `home/b` is `EPERM` in both builds. That matches a
`private_tree_check` of the shape: if no `ArthurStore` -> control passes (else `EPERM`); if a cap is held ->
compare its `tree`. The implementation must not return `Ok` at the top under the control feature before checking
whether a cap is held, or the cross-account leg becomes 0 and the leg proves nothing.

**The raw `/neofs` readdir positive is the right leg.** The gate is on the handle's own scope
(`sys_readdir_impl`, `:7502`), not on each row; `/neofs` is not private, so the `.arthur` row is returned. Files
cannot show this because its listing skips on `stat_at` `EPERM` — true on the Files app branch that carries
#155's root change (`claude/f1b-files-app`, `read_listing` skips `NotFound | Refused`); `main`'s `files-core` does
not skip `Refused` yet, so the scenario depends on #155 as the design says.

**Three gate-leg notes.**

- **The cross-account child needs a private scope to be minted at all.** §6 says the WM spawns it "with a cap
  bound to `/neofs/home/a/.arthur` and a scope on `/neofs/home`". Condition 3 requires an inherited private
  directory cap under that tree; a `/neofs/home` scope alone fails condition 3, so the spawn is `EPERM` and the
  leg never runs. Concrete input: `SYS_SPAWN_ARTHUR_STORE("test-child", [home_scope])` -> `EPERM`; add a private
  scope at `/neofs/home/a/.arthur` (or under it) -> 0, cap bound to `home/a/.arthur`, and the two opens then
  differ only by the cap's tree. The WM has the every-tree cap, so it can open that scope.
- **The condition-2 leg under-specification from §1 above** is the one remaining "closed for the wrong reason"
  risk in §6.
- **"Files' listing shows the `.arthur` row" under the control** holds only if Files' shared reserved list (Q1) is
  used for create/rename/paste and not as a listing filter. §5's rule is "skip on `stat_at` `EPERM`", and #155's
  branch does exactly that; Q1's "one list, shared with the picker's hide list" could be read as a name filter.
  Say the Files side lists every readdir row and skips only on `stat_at` refusal; the picker's hide list stays a
  picker policy.

## 4. PASS — the new syscall is the smallest sound way to mint this cap

**Yes, a separate syscall is sound and minimal.** `sys_spawn_impl` has no flags word (`syscall.rs:2040-2060`);
`SYS_SPAWN`'s ABI has no reserved argument a new bit could live in without changing what old callers pass (the
wrappers use only the registers they set; an added argument is not zero-guaranteed). Adding a flags word to
`SYS_SPAWN` is therefore an ABI break, and overloading one of the existing feature words (`budget`, `obj_budget`,
`stdio`) is exactly the "old caller sets the mint by accident" hazard the design names. The budgeted/stdio
precedent is a new number plus a wrapper; that is the smallest surface that cannot be reached by accident.

**One naming correction for the build.** `sys_spawn_scoped` is a *userland* function
(`libneo/src/lib.rs:1262-1283`), not a kernel syscall; the kernel-side variant is a variant of `SYS_SPAWN` /
`sys_spawn_impl`. The build should add a libneo wrapper (e.g. `sys_spawn_arthur_store_scoped`) that opens the
scopes exactly as `sys_spawn_scoped` does and then calls the new number; the new number itself should take
`SYS_SPAWN`'s arguments and **no tree/path argument** (the tree comes from the inherited private scopes). Naming
the kernel call a variant of `sys_spawn_scoped` is harmless prose, but the ABI must not grow a user-specified
tree.

**The ABI review at build time must check:**

1. **Number and gate.** The number is free (0x1C2-0x1C7 are the next free slots: 0x1C0/0x1C1 are the installer
   pair and 0x1C8/0x1C9 the clock pair), the same in the kernel and libneo, and the dispatch arm is
   `#[cfg(feature = "arthur-store")]`; with the feature off the number reaches the `_ => ENOSYS` default
   (`syscall.rs:1542`). The userland wrapper must not silently fall back to `sys_spawn` with the feature off.
2. **Arguments.** Exactly `SYS_SPAWN`'s `(name, len, handles, n)`: no tree path, no flags, no scope list. The
   minted tree is derived, never supplied.
3. **Validation and reuse.** It reuses `sys_spawn_impl`'s name length, user-buffer, `MAX_SPAWN_HANDLES`, stdio
   role and budget/object-quota checks, and the same inherit loop; no second path that skips one of them.
4. **Failure atomicity.** Any of the three conditions fails -> `EPERM`, no child registered, no parent-side
   `Process` handle installed, no partially built cap. Success returns `SYS_SPAWN`'s packed pid/handle index.
5. **Cap shape.** Rights exactly `USE|STORE`; `tree` is the normalized first-`.arthur` prefix of the inherited
   private scopes; the cap is installed after the inherited handles (or at a documented index); `handle_info`
   reports `KIND_ARTHUR_STORE = 21`.
6. **Transfer refusals.** `sys_spawn` (kind arm before the generic `GRANT` branch), `sys_grant`, `SYS_TRY_GRANT`,
   `derive_handle`, and `complete_grant` all refuse it; the test-only `GRANT` cap proves the kind is the reason.
7. **Feature composition.** `arthur-store` implies `cap-rooted-open` and `neofs-dir-ops` (the latter already
   implies the former, `kernel/Cargo.toml:2056`); the image plan rejects the feature without them and rejects
   `files-root-volume` without `arthur-store`; the control feature never ships in a product image.
8. **Tests.** The host KATs include the real `spawn_arthur` inherit set, each condition failed alone, two trees,
   no private scope, the plain spawn minting nothing, and the kind refusals; the scenario's raw readdir is the
   positive leg above.
9. **ABI documentation.** The syscall table / ABI doc and the "every number is implemented or `ENOSYS`" sweep
   include the new number; `SYS_HANDLE_INFO`'s v1 record stays 16 bytes with no tree field.

## 5. FAIL (narrow, text only) — the walk note is folded into §1.4 but not into §6, and §3's list still misses `SYS_TRY_GRANT`

**The walk's lock sentence is still wrong in §6.** §1.4 is correct: the walk runs where `subtree_height` runs
(`inode/dir_ops.rs:273`), in the read closure **before** `DirOpLock`; `after_reads` (`:94-114`) reads with no lock,
takes the lock after, and re-runs on a generation change. But §6's Prior art still says:

> "The check runs where `.system`'s does, and the walk under the rename's existing lock."

That is the r2 wording §1.4 says was wrong. Concrete input: follow §6 literally and implement the walk inside
`after_reads` **after** `DirOpLock::new`; the walk then holds `entries` across one cached inode and directory read
per directory in the moved subtree, the #106 F2 hazard, blocking every directory op on the volume for the
duration. Fix the line to "the walk in the read phase, before the lock."

**§3's guard list still omits `SYS_TRY_GRANT`.** §3 says the guard ships with "the kind's arms in `sys_spawn` and
`sys_grant`" (line 284); it omits `SYS_TRY_GRANT` and `derive_handle`. §1.2 has both, but §3 is the build's
checklist, and a build that follows it literally reproduces the exact r2 finding (a test-only `ArthurStore` with
`GRANT` passes `SYS_TRY_GRANT`). Add both to §3.

**§1.2's `spawn_arthur` citation is stale.** The design says `spawn_arthur` is at `desktop_session.rs:2905-2927`;
at `06f96917` that range is the tail of the damage/present code, and `spawn_arthur` is at `2955-2982`. Concrete
input: `git show 06f96917:userland/neo-init/src/desktop_session.rs | grep -n "fn spawn_arthur"` -> `2955`; the
memory open and the `sys_spawn_scoped` call are at `2956-2971`. The substance (two private scopes, one tree) is
unchanged; update the range so the build's reader finds the code the argument is about.

**The other folded notes are right.**

- The tree is the path up to and including the **first** `.arthur`; §1.1, §1.2's condition 3 and §6's nested KAT
  all say so. A cap bound to `neofs/.arthur` reaches Arthur's nested folder; a nested `.arthur` never selects a
  second tree.
- The prerequisites and the Files pairing are stated as hard build errors in §4; `neofs-dir-ops` already implies
  `cap-rooted-open` (`kernel/Cargo.toml:2056`), so "requires both" is redundant but correct. The Cargo implication
  and the image-plan rejection are both fine.
- Q4(a) is now strong enough: "never renames an account home, or its parent, at all", plus the atomic
  account-to-home mapping and "no other home takes the old path", closes the signed-out swap that r2's input used.
  If L3 nests a home deeper than one level, say "any ancestor" rather than "its parent".
- The mount statement, the `.system` fold's own commit/KATs, and the `dir_ops.rs` path are correct.
- One wording note: §1.4 cites `:273` as where `subtree_height` runs, but that call is inside
  `if dst_parts.len() > src_parts.len()`. The new name walk must run for **every** directory move by a cap-less
  caller, not only a move deeper; the §6 scenario's `rename_at(/neofs/home, "a" -> "c")` (same depth) catches it,
  and the host KAT should add a same-depth case too.

## What would falsify the remaining notes

- **Condition 2 leg:** spawn the test client with a private scope under `/neofs/.arthur` but no every-tree cap. If
  it can mint, condition 3 alone was not the only stop and my read of the leg is wrong; as written, the leg's
  `EPERM` is not evidence for condition 2.
- **Cross-account leg:** `SYS_SPAWN_ARTHUR_STORE("test-child", [home_scope])` with no private scope. If it mints
  a cap, condition 3 does not require a private scope and my note is wrong; as the design says, it should be
  `EPERM`.
- **FAT short name:** a FAT fixture with long `.arthur`, short `ARTHUR~1`; `SYS_OPEN(".../ARTHUR~1/x")` returns
  `NotFound`, `SYS_OPEN(".../.arthur/x")` returns `EPERM` for a cap-less caller. If the short name still resolves,
  the `find` refusal is missing or on the wrong branch.
- **Fold:** a long name that differs only by a character whose full Unicode uppercase is one of the reserved
  letters, e.g. `.\u1D00rthur` (U+1D00 LATIN LETTER SMALL CAPITAL A, if the toolchain maps it to `A`). If
  `same_name` resolves it to `.arthur` but the path rule says it is not private, the path rule's fold is
  ASCII/`next()` rather than `char::to_uppercase`, and the long-name alias is real.
- **Control:** build the control with a top-of-function `Ok` before the cap check; the cross-account `home/b` open
  becomes 0. If it stays `EPERM` with that implementation, my read of the control's required shape is wrong.
- **Walk lock:** instrument `after_reads`; if the walk executes while `entries` is held in the design's §6 shape,
  the prior-art sentence is the bug; §1.4's read-phase description is the fix.

## Scope of this read

Design text and the code it names, at `06f96917` (PR #167), with the cited code files byte-identical at current
`origin/main` `f9c610fd9`. The Files skip-on-`Refused` claim was checked on `claude/f1b-files-app` because #155 is
not merged. No build, no QEMU run, no edit to the design. This is a docs-only RETURN (`Plans/`), so the code
close-gate does not apply; the branch is cut from current `origin/main` and carries only this file.

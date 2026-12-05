<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 517 — security read — PR #177 (the `.arthur` gate)

**This is the security read for PR #177, standing in for Muse (DeepSeek/Dexter, a different model family from
the Claude author).**

- **Reviewed head:** `2b9aef9b9f92147005ff915006375e0e18ad787d` on `claude/arthur-store-gate`. That is the head
  the dispatch names.
- **Dispatch:** `Plans/DISPATCH-2026-12-05-relays-516-517-pr177-arthur-store-gate.md`, Section 517.
- **Design:** revision 4 of `docs/THINK-2026-12-04-arthur-private-tree-gate.md` on `main`.
- **RETURN base:** `5c83ec3b6da4848207a78f28365d75704525dcb1`, on the requested branch
  `codex/pr177-gate-security-dexter`. All code line numbers below refer to the reviewed head, not this branch.
- **Method:** read the code at the head, from the repo, not from the PR body's claims. Traced each of the
  five items to its enforcing site, then tried the inputs the item names. Ran the host KATs (below). Did not
  run QEMU: the dispatch assigns the full-tier landing check to the PM, and I am not representing the PR's
  scenario passes as my own runs.
- **Overall: PASS on all five items.** I found no route into a private tree without an `ArthurStore`, no way to
  obtain the cap without the session root, and no test-only feature in a product image. The notes below are
  contract/test-quality points, not observed unauthorized access.

| # | Item | Verdict |
|---|---|---|
| 1 | No route obtains the cap without the session root; the kind is refused at every transfer | **PASS** |
| 2 | The account boundary comes from the cap's bound tree, not a caller-supplied path | **PASS** — binding is byte-exact (stricter than §1.2's wording; note 2a) |
| 3 | An ordinary `/neofs` scope reaches nothing inside a private tree; the raw `/neofs` listing still names `.arthur` | **PASS** — one path-scope observation (note 3a) |
| 4 | Case, FAT short names, `.`/`..`, trailing slashes and long paths do not reach a tree around the rule | **PASS (code)** — no FAT fixture KAT at this head (note 4a) |
| 5 | The test-only features reach no product image | **PASS** — the control's own scenario is partial (note 5a) |

## 1. PASS — no route to the cap without the session root; every transfer refuses it by kind

**There are two constructors and only two.**

- `root_arthur_store_cap()` builds `tree: None`, the every-tree copy (`kernel/src/sched/process.rs:1525-1531`).
  It is called from `root_inherited_caps()` (`kernel/src/main.rs:1201-1205`), which is used for the one
  neo-init spawn (`kernel/src/main.rs:473`, spawned at `:502`). No syscall names it.
- `bound_arthur_store_cap(tree)` builds `tree: Some(..)` (`kernel/src/sched/process.rs:1536-1552`), and its
  only caller is the mint at `kernel/src/arch/x86_64/syscall.rs:2233-2235`.
- `with_cap` preserves `tree` (`kernel/src/sched/process.rs:1293`, its `ArthurStore` arm at `:1361-1370`), so
  it cannot turn a bound copy into an every-tree copy either.

**The mint's conditions as built.** `SYS_SPAWN_ARTHUR_STORE` (`syscall.rs:452`) dispatches to `sys_spawn_impl`
with `mint_arthur = true` (`:1148-1159`). The mint is after the inherit loop and the stdio check and before any
spawn (`:2220-2238`):

1. **Condition 2** — `caller.handles.lock().holds_every_tree_arthur_store()` (`:2222-2227`). That predicate
   requires `tree: None` plus usable `USE|STORE` (`kernel/src/sched/process.rs:2643-2652`), so a bound-cap
   child can never satisfy it.
2. **Condition 3** — the inherited `Handle::File` scopes are passed to `mint_tree` (`:2228-2232`), which returns
   `NoPrivateScope` or `TwoTrees` (`kernel/src/fs/private_tree_logic.rs:100-113`). Either is `EPERM`, and the
   function returns before the spawn at `:2253`, so no child, parent-side `Process` handle or cap exists.

The syscall takes no tree, path, flags or scope list: the dispatch passes exactly `a0..a3` and the boolean
(`:1148-1159`); `sys_spawn_impl`'s parameters are name/len/handles/count (`:2068-2082`). The tree is derived
from the inherited scopes, never supplied.

**Every transfer, tried with a GRANT-carrying cap.** The scenario's bound cap deliberately carries `GRANT` and
`DERIVE` (`kernel/src/sched/process.rs:1540-1544`), and the worker checks that before the refusals
(`userland/neo-worker/src/main.rs:2942-2949`), so each refusal below is the kind's, not a missing right's:

| Transfer | Enforcing site | Result with the GRANT/DERIVE cap |
|---|---|---|
| spawn inherit loop | `syscall.rs:2154-2159`, before the generic `GRANT` branch at `:2191` | `EPERM` (scenario `neo-worker/src/main.rs:2967`) |
| `SYS_GRANT` | `syscall.rs:9375-9380` | `EPERM` (`:2976`) |
| `SYS_TRY_GRANT` | `syscall.rs:7030-7037` | `EPERM` (`:2979`) |
| `derive_handle` | `kernel/src/sched/process.rs:3733-3738`, before the `DERIVE` check | `EPERM` (`:2972`) |
| `complete_grant` | `kernel/src/sched/process.rs:4236-4242`, before the `GRANT` check; `GrantorMissingGrant` maps to `EPERM` at `kernel/src/ipc/mod.rs:415-417` | defence in depth; not exercised by the scenario (its donor arms stop first) |

I also checked the cross-process moves the design does not list as grant paths: `ipc_lookup`,
`channel_lookup` and `process_handle_lookup_pinned` return `EBADF` for the kind (`syscall.rs:6766`, `:6821`,
`:6892`), so it cannot ride an fd-transfer path; there is no `openat`, and `SYS_FILE_REPLACE` takes an fd.
`SYS_REVOKE`/`SYS_CLOSE` remove, `SYS_HANDLE_INFO` reports. `root_inherited_caps()` is called once for neo-init
and, in test builds, by the test harness; there is no second production caller.

**One lifetime note (not a self-mint).** Condition 2 keeps only a boolean from the caller's every-tree cap; the
minted cap is installed with `parent: None` (`syscall.rs:2233-2235`), and the authority cap is not revalidated
when the child is published. A revoke/close of the root cap in that window does not stop the mint. Only the
trusted session root can enter the window, so this is not a route for another process; the contract should say
whether authorization linearizes at the boolean check (Jarvis's concurrency item reached the same point).

## 2. PASS — the boundary is the cap's bound tree, not a caller path

The mint derives the tree from the inherited directory caps' own scopes: `inherited.iter().filter_map(..)` at
`syscall.rs:2228-2231`, then `mint_tree` (`private_tree_logic.rs:100-113`). `tree_of` takes the path up to the
first `.arthur` (`:41-51`). Nothing in the syscall takes a path from the caller.

The check reads only the cap's `tree` field: `arthur_store_permits` walks the handle table, maps
`tree: None → Holder::EveryTree` and `tree: Some(t) → Holder::Tree(t)` (`process.rs:2601-2617`), and `permits`
returns true for a bound cap only when the path's tree is byte-equal to the bound tree
(`private_tree_logic.rs:75-84`). A caller's scopes are not consulted for this decision.

**Concrete boundary input.** Scenario C is spawned with two caps — a private scope at
`/neofs/home/a/.arthur` and an ordinary scope on `/neofs/home` (`userland/neo-init/src/main.rs:10473`). Its
`open_read("/neofs/home/a/.arthur/g")` succeeds and `open_read("/neofs/home/b/.arthur/g")` is `EPERM`
(`userland/neo-worker/src/main.rs:2953-2959`). The two calls differ only in the cap's bound tree, not in any
scope it holds.

**Note 2a — the binding is byte-exact, not §1.1's fold.** Design §1.2 says the bound tree "equals the path's
tree under §1.1's comparison". The code compares the complete tree paths as bytes
(`private_tree_logic.rs:81`, and `mint_tree` groups by the same equality at `:108`). The host KAT pins it:
`permits("neofs/home/a/.ARTHUR/g", Holder::Tree("neofs/home/a/.arthur"), ..)` is false
(`tools/private-tree-logic-tests/src/tests.rs:95`). This is the strict direction — on NeoFS those are two
distinct directories — so it is not a widening. The design text should be reconciled to the intended
exact-path contract; do not case-fold whole bound paths and collapse distinct NeoFS names.

## 3. PASS — an ordinary `/neofs` scope reaches nothing in the tree; the raw listing still names it

The check is at every site the design names:

- root-form open/create: `private_tree_check` before root-cap selection and VFS resolution
  (`syscall.rs:7384-7387`);
- model load: `:3670-3673`, before the boot-module and preloaded fast paths;
- the four dir ops: `dir_op_handle` joins the handle's scope and the name and calls
  `private_tree_check` (`:8053-8065`); `stat_at`, `mkdir_at` and `unlink_at` all go through it
  (`:8081`, `:8101`, `:8183`), and `rename_at` does so on both the source and destination handles
  (`:8128-8135`);
- `readdir` through a handle whose own scope is private: `syscall.rs:7611-7622`.

`arthur_store_check` normalizes first and checks before anything resolves (`:10323-10335`), so a refusal says
nothing about existence.

**The raw listing is the positive leg.** A `/neofs` handle's scope is `neofs`, which is not private, so the
readdir check does not run and the `.arthur` row is named. Scenario A asserts that directly
(`userland/neo-worker/src/main.rs:2854`). The same worker's refusals cover open `:2857`, `stat_at` `:2862`,
`mkdir_at` `:2867`, `unlink_at` `:2876`, a rename to `.Arthur` `:2881`, a model load `:2886`, an ancestor
move at the same depth `:2900`, an ancestor move above it `:2904`, and a plain folder move as the control
`:2909`. B (a private scope, no cap) gets `EPERM` from `readdir` and `stat_at` (`:2919-2927`). There is no
`openat`; dir-op names cannot contain `/`, NUL, `.` or `..` (`kernel/src/fs/neofs/dir_ops_logic.rs:43-60`,
reached through `kernel/src/fs/mod.rs:711`), and `unlink_at` of a non-empty directory is `NotEmpty`
(`kernel/src/fs/neofs/inode/dir_ops.rs:196-197`), so an ancestor cannot be removed while a tree exists.

**Note 3a — the gate is path-scope based, not inode based.** A process holding a directory handle at a
non-private path keeps that scope if a *cap-holding* actor later moves the directory into the tree. The mover
needs a bound cap for the destination tree and a scope with `WRITE` above it (the scenario-C shape is one,
though C's own `/neofs/home` scope is read-only), and the walk does not refuse the move because the moved
subtree has no reserved name. The holder can then list/stat/rename through its stale scope. This is not a
cross-account reach and the mover already holds the tree's authority; it is K1b's path-scope semantics, and
design §1.5 states the cap is bound to a path rather than an inode. Worth one sentence in §1.5 if the PM wants
the contract explicit; it is not an item-3 bypass for a cap-less process.

## 4. PASS (code) — the aliases do not get around the rule

- **Syntax.** `normalize_absolute_path` folds `//`, `.` and `..` and drops the trailing slash
  (`kernel/src/fs/mod.rs:2483-2506`); `arthur_store_check` calls it before `tree_of`
  (`syscall.rs:10324`). A path open is capped at `MAX_OPEN_PATH_LEN` before the check (`:7354-7355`).
- **Case.** The rule and FAT share one fold: `fold_eq` (`private_tree_logic.rs:26-30`), used by
  `is_private_name` (`:33-35`) and by FAT's `same_name` (`kernel/src/fs/fat.rs:328-330`). `tree_of` applies
  it to every component.
- **FAT 8.3 short names.** `find` computes both matches, refuses a short-only match whose long name folds to
  `.arthur` or `.system`, and skips past it rather than returning `NotFound`
  (`kernel/src/fs/fat.rs:300-320`; the predicate is `private_tree_logic.rs:120-122`). A later entry whose own
  name matches still resolves; the reserved entry is still reachable by its long name, which the path rule
  sees. FAT's path components reject `.` and `..` (`fat.rs:253-264`).
- **The host KATs.** The private-path rows include `//`, `./`, `x/../`, `.ARTHUR`, `.Arthur`, the look-alike
  and decomposed spellings, `.arthurx`, trailing dot/space, the 47-byte dir-op name and the 256-byte path
  (`tools/private-tree-logic-tests/src/tests.rs:22-77`); the short-name rows are `:131-143`. I ran
  `cargo test -p private-tree-logic-tests`: 7 passed.

**Note 4a — no FAT-fixture KAT at this head.** The pure `short_name_refused` is tested, but nothing mounts a
FAT fixture and calls `find`, so the six-line wiring at `fat.rs:306-318` is code-read rather than
fixture-proven. The design's §6 wants that fixture; Jarvis's item 8 records the same gap. Also, the call site
is gated on `arthur-store` (`fat.rs:313`), so a `system-store`-only build does not get the `.system` half of
the short-name refusal, and `.system` itself still compares exact bytes
(`is_system_store_path`, `kernel/src/fs/mod.rs:2460-2468`: Q3's fold was not built). That is not a `.arthur`
bypass, and it is not live today (only the session root mounts, and the sign-in store is on NeoFS, where
`.SYSTEM` is a different name); it is a combination the CI's `system-store`-alone leg does not exercise.

## 5. PASS — the test-only features reach no product image

- **The kernel test features are `neo-test*`.** `neo-test-arthur-store-gate` and
  `neo-test-arthur-store-control` are at `kernel/Cargo.toml:869-880`; the control implies the gate, which
  implies `neo-test`. The scenario-only `GRANT|DERIVE` rights on the bound cap are behind
  `neo-test-arthur-store-gate` (`process.rs:1540-1544`); the production constructor is `USE|STORE` only
  (`:406-412`).
- **The product-roots walk is a check, not a reading.** `tools/xtask/src/product_features_tests.rs:104-135`
  walks the kernel `[features]` graph from `product`, `default`, and image A's kernel
  (`default` + `boot-time` + `PRODUCT_IMAGE_KERNEL_FEATURES`) and fails on any reachable `neo-test*` feature.
  I ran `cargo test -p xtask no_product_root_reaches_a_neo_test_feature`: 1 passed. The product kernel list
  (`tools/xtask/src/main.rs:8564-8654`) names neither `arthur-store` nor any test feature.
- **The userland test features are not in the product user build.** `arthur-store-test`
  (`userland/neo-init/Cargo.toml:434`, `userland/neo-worker/Cargo.toml:144`) and
  `desktop-arthur-store-test` (`userland/neo-init/Cargo.toml:88`) are scenario features. The product user
  build is `build_user_with_feature(Some("desktop-with-model"))` (`tools/xtask/src/main.rs:11721-11723`), and
  its neo-init list (`:9615-9634`) and Arthur list (`:10020-10032`) name neither.
- Kind 21 / libneo's decoder agree (`kernel/src/sched/handle_info_logic.rs:49-51`,
  `userland/libneo/src/handle_info.rs:41-43`, `:68-71`); `cargo test -p handle-info-logic-tests`: 4 passed.
- The product image ships with `arthur-store` off (the kernel list at `main.rs:8564-8654` does not name it),
  so Files' `/neofs` root and its `files-root-volume` pairing remain the deferred rung the PR body says waits
  for #155. That is the kill-switch's default, not a test-feature leak.

**Note 5a — the control's own scenario is partial.** The worker's `want` helper ignores its `_control`
argument (`userland/neo-worker/src/main.rs:2825`) and always expects `EPERM`; under the control B fails at its
first leg (`:2921`), so A's control legs never run. This does not put anything in a product image. It does
mean the control proves the cap-less path-rule refusal and the bound-cap cross-tree refusal, but not every
cap-less leg the design's §4/§6 lists. (Jarvis's item 8 records this as a test gap.)

## Validation performed here

Source was read at the exact head; no implementation file was changed. This RETURN only adds this file.

- `cargo test -p private-tree-logic-tests`: **PASS**, 7 tests.
- `cargo test -p handle-info-logic-tests`: **PASS**, 4 tests.
- `cargo test -p xtask no_product_root_reaches_a_neo_test_feature`: **PASS**, 1 test.
- Head CI at the time of the read: `Host Tests, Format & Lint` and `Build Checks` green; the four QEMU
  shards in progress (run `47475694657`). I did not run QEMU, and I do not represent the scenario's reported
  passes as observed here; the dispatch assigns the full-tier landing check to the PM.

**Verdict: PASS on Section 517's five items.** No route into a private tree without the cap, no route to the
cap without the session root, and no test-only feature in a product image. The notes above are the design
text's byte-exact binding wording, the missing FAT fixture KAT, the partial control scenario, and the
path-scope/inode observation; none is an observed unauthorized access.

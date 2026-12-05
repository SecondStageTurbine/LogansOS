<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 516, PR #177 gate code and syscall ABI — Jarvis

**Reviewed head:** `2b9aef9b9f92147005ff915006375e0e18ad787d` (`claude/arthur-store-gate`).
**Dispatch:** `Plans/DISPATCH-2026-12-05-relays-516-517-pr177-arthur-store-gate.md`, Section 516.
**Design:** revision 4 of `docs/THINK-2026-12-04-arthur-private-tree-gate.md` on main.
**RETURN base:** `5c83ec3b6da4848207a78f28365d75704525dcb1`, on the requested branch
`codex/pr177-gate-review-jarvis`. All code line numbers below refer to the reviewed head, not this branch.

**Verdict: FAIL the complete dispatch checklist.** The kernel enforcement read passes: I found no missing
`.arthur` check on the named path operations, no transfer of the new kind, and no ancestor-walk bypass.
The remaining failures are incomplete required tests, the absent implementation-or-ENOSYS sweep, the deferred
image-plan portion of ABI item 7, and an incomplete concurrency table. These are distinguished below from
an observed unauthorized-access bug; I found none. The byte-exact tree binding also needs reconciliation
with the design's wording about case-folded tree comparison.

## 1. Section 1.7: all nine ABI points

| # | Result | Code evidence and conclusion |
|---|---|---|
| 1. Number and gate | **PASS** | `kernel/src/arch/x86_64/syscall.rs:452` and `userland/libneo/src/lib.rs:1294` both use `0x1C2`; no other definition occupies it. The new dispatch arm is feature-gated at `syscall.rs:1147`; the default is `ENOSYS` at `:1570`. The wrappers propagate errors at `lib.rs:1314` and `:1345`, with no retry through plain spawn. |
| 2. Arguments | **PASS** | `syscall.rs:1148` passes precisely `(a0: name, a1: len, a2: handles, a3: n)` to `sys_spawn_impl`, with internal mint=true. `lib.rs:1306` emits the same four arguments. There is no caller-supplied tree, flags word, or additional scope argument. |
| 3. Shared validation | **PASS** | Same function and inherit loop as plain spawn: name length `syscall.rs:2083`, name buffer `:2086`, handle count `:2089`, handle buffer `:2093`, actual user copies `:2116` and `:2136`, inheritance `:2140`, stdio roles `:2212`, budget selection `:2253`. Child object charges still run at `kernel/src/sched/process.rs:4695`, including the added handle. |
| 4. Atomic mint refusal / return | **PASS** | The every-tree test at `syscall.rs:2222` and one-tree test at `:2232` finish before spawn at `:2253`; either mint condition returns `EPERM` without registering a child or installing a parent Process handle. The bound cap is constructed only on `Ok(tree)` at `:2233`. Plain spawn passes mint=false at `:1145`. Success uses the ordinary packed pid/handle at `:2319`. This verdict concerns the specified mint-condition failures; the existing later Process-handle-install failure behavior is shared with ordinary spawn. |
| 5. Cap shape and index | **PASS** | Production rights are exactly `USE\|STORE` at `process.rs:410`; the scenario-only extra rights are isolated at `:1540`. `private_tree_logic.rs:41` selects the first private component; scopes are normalized when opened at `fs/mod.rs:2121`. The syscall appends the cap at `syscall.rs:2233`; deterministic installation at `process.rs:4692` puts it at index `n`. Kind 21 is returned at `process.rs:1251` and defined at `sched/handle_info_logic.rs:51`. |
| 6. Transfer refusals | **PASS (code)** | Explicit kind refusals: spawn `syscall.rs:2159`, before generic GRANT at `:2191`; grant `:9377`; try-grant `:7034`; derive `process.rs:3736`; complete_grant `:4240`, before its generic rights path. The scenario checks GRANT/DERIVE are present before testing the first four (`userland/neo-worker/src/main.rs:2942`, `:2967`). The complete_grant test requirement remains failed under item 8. |
| 7. Feature composition | **FAIL (full delivery)** | Cargo prerequisites are correct at `kernel/Cargo.toml:129`: arthur-store enables cap-rooted-open and neofs-dir-ops. Neither test-only feature is in the ordinary product feature list (`tools/xtask/src/main.rs:8564`). However, the required image-plan validation and files-root-volume pairing are absent; `build_product_image_kernel_with` at `:8700` assembles features without these checks. The PR explicitly defers the Files flip until #155. This is a safe current deferral, but does not satisfy the full item as dispatched. Concrete acceptance input: an image plan with userland files-root-volume enabled and kernel arthur-store disabled must be rejected by the image planner. This head has no such userland feature or pairing validator to exercise; an unknown Cargo feature error is not that planner check. |
| 8. Required tests | **FAIL** | The seven host KATs (`tools/private-tree-logic-tests/src/tests.rs:23`, `:109`, `:131`) test pure path/mint predicates, not all specified kernel behaviors. The scenario supplies useful additional legs (`neo-init/src/main.rs:10463`, `:10473`, `:10489`, `:10492`), but there is no direct complete_grant kind test, FAT lookup fixture, host ancestor-walk fixture, or feature-off equality KAT. Concrete inputs and distinguishing mutations are in section 3. |
| 9. Documentation and sweep | **FAIL (sweep only)** | The SDK row exists at `docs/SDK-ABI.md:431`; the inventory drift test at `tools/xtask/src/main.rs:32371` passes. The record remains version 1 / 16 bytes with no tree (`kernel/src/sched/handle_info_logic.rs:11`, `:24`, `:67`). I found no implementation-or-ENOSYS behavioral sweep covering the new number. The inventory test parses constant/document rows; it never invokes the dispatcher. Concrete missing input: raw syscall `0x1C2` with arthur-store off must return `-38`, even with invalid argument pointers, and create no child/cap. With it on, a valid one-tree root spawn must take the implemented arm. |

## 2. Every named path, ancestor move, fold, and kill-switch

The every-tree cap is installed only on the root inheritance path at `kernel/src/main.rs:1201`,
using `process.rs:1525`; the mint requires its usable rights via `process.rs:2643`.

**Path coverage: PASS.** The enforcing sites are:

| Operation | Enforcing file:line / result |
|---|---|
| Root-form open, create, and opening a directory scope | `kernel/src/arch/x86_64/syscall.rs:7385`: private_tree_check precedes root-cap selection and VFS resolution. |
| Open using inherited directory authority | There is no separate openat syscall. Root-form open selects a directory cap at `syscall.rs:7407`, after the same private-tree check. Directory scopes are recorded at `kernel/src/fs/mod.rs:2121`. |
| Model load, including preloaded fast paths | `syscall.rs:3671`, before root-cap selection and the boot/preloaded/NeoFS branches. |
| readdir on a handle inside the tree | `syscall.rs:7612` constructs the handle's own scoped path and calls arthur_store_check at `:7619` before reading a row. Parent `/neofs` is not private and still lists `.arthur`; the positive scenario input is `neo-worker/src/main.rs:2854`. |
| stat_at | `syscall.rs:8183` calls dir_op_handle, whose joined scope/name is checked at `:8064`. |
| mkdir_at | `syscall.rs:8081`, through the same helper. |
| unlink_at | `syscall.rs:8101`, through the same helper. Removing an ancestor cannot remove its nonempty subtree: `fs/neofs/inode/dir_ops.rs:196` returns NotEmpty. |
| rename_at source, including moving out | `syscall.rs:8128`, through the helper. |
| rename_at destination, including moving in or naming a folder `.arthur` | `syscall.rs:8132`, through the helper independently of the source. |
| file replace | This is fd-based, with WRITE lookup at `syscall.rs:7946`, then `:7998`; it does not resolve a new path. Plain files cannot be spawn-inherited (`:2190`). An authorized holder may deliberately grant one opened file; design §1.3 permits that delegation. |

I found no named operation that resolves an object under a private tree without the check. Malformed
relative paths are rejected by normalization; dir-op names cannot introduce `/`, NUL, `.` or `..` through
the VFS name validator (`kernel/src/fs/mod.rs:711`). The new readdir code checks Arthur's rule only; it does not add a new `.system`
listing restriction, preserving the feature-off behavior.

**Ancestor walk: PASS.** `syscall.rs:8143` requires the walk for every caller without usable every-tree
authority (including a bound-cap holder), except the explicit cap-less test control. It reaches the NeoFS
read closure at `kernel/src/fs/neofs/inode/dir_ops.rs:245`. The private walk at `:276` is outside the
deeper-destination condition at `:284`, so same-depth and shallower moves are checked too. `:435` recursively
checks names, returning PrivateTree; `syscall.rs:8376` maps that to `EPERM`.

`after_reads` reads at `dir_ops.rs:101`, then takes DirOpLock at `:106`, accepts only the unchanged
generation at `:107`, and repeats the whole read closure otherwise. This includes failed walks. The bound
is **depth 16** (`fs/neofs/dir_ops_logic.rs:27`, tested at `dir_ops.rs:442`) and **eight read attempts**
(`dir_ops.rs:50`, `:98`). There is **no independent total-node or elapsed-time budget**. Each attempt is
O(entries in the moved subtree), with inode/directory reads per visited directory; capacity is bounded
per directory by `inode.rs:1900` (64 entries), and ultimately by the finite volume. A large broad tree can
still be expensive, up to eight traversals under contention. This is the cost the design expressly accepts;
the namespace lock is not held during that traversal. File moves do not traverse children.

**Shared case fold and FAT refusal: PASS (code).** `fs/private_tree_logic.rs:26` implements the full
char::to_uppercase iterator fold; is_private_name uses it at `:34`, and FAT same_name calls it at
`fs/fat.rs:329`. FAT find computes both matches, then refuses the reserved short-only match at `:314`
and continues, allowing a later genuine match. The predicate covers `.arthur` and `.system` at
`private_tree_logic.rs:121`. The required fixture test is still missing (section 3).

**Kill-switch: PASS (code), with test coverage failure recorded separately.** The syscall arm and kind
are compiled out; readdir's extra check is under arthur-store at `syscall.rs:7611`; refuse_private is
false at `:8149`; the walk is compiled out at `dir_ops.rs:275`. The shared check runs only each enabled
store's rule at `syscall.rs:10341`. FAT's new refusal is gated at `fat.rs:313`, while the extracted fold
is expression-equivalent to the former implementation. Ordinary product defaults do not enable the new
feature (`kernel/Cargo.toml:81`).

**SystemStore try-grant change: PASS.** Actual separate commit
`7d71bc215b4770c96302d59e7b4064ee3a0c43f6` adds only the guarded SystemStore kind arm and its comment
(the PR body names a stale pre-rebase commit). At this head the arm is `syscall.rs:7026`, with the same
fail_recv_grant/EPERM handling as the adjacent forbidden kinds. It closes the missing kind-defense leg;
today's real SystemStore already lacks GRANT and was refused at `:7014`. No unrelated behavior changes.

## 3. Concrete missing test discriminators

These are failures of the promised evidence, not assertions that the inspected implementation produces
the unsafe result. Each row gives an input that the required test should exercise.

| Gap | Concrete input and discriminator |
|---|---|
| complete_grant kind refusal | Construct the scenario's GRANT-carrying ArthurStore in a donor table, call process::complete_grant directly by cap id with USE\|STORE offered and accepted, and assert GrantorMissingGrant plus no recipient install. Current worker checks at `neo-worker/src/main.rs:2967` stop at donor-side refusals, so removing only `process.rs:4240` is invisible to them. |
| FAT integration fixture | FAT directory with LFN `.arthur`, short `ARTHUR~1`: long and folded-long lookups resolve, short-only lookup is NotFound. Also place a later entry whose own long name is `ARTHUR~1`: that later entry must resolve. Repeat for `.system`. Existing `tests.rs:131` supplies precomputed booleans to short_name_refused; it never calls FAT find and would not catch replacing its continue with an early NotFound. |
| Host ancestor fixture | Directory `p/a/b/.arthur`, sibling `plain/sub`; same-depth rename p→q is EPERM and plain→plain2 succeeds. Existing host tests never mount `subtree_holds_private`. The QEMU fixture at `neo-init/src/main.rs:10409` is useful, but does not supply the promised host fixture or concurrent-walk discriminator. |
| Off equality | For each path-table row, especially `/neofs/.arthur/x` and `/neofs/.system/x`, compare the feature-off combined check with the old system_store_check for absent/present SystemStore. Existing permits(..., control=true) at `tests.rs:104` is the feature-ON test control, not the feature-OFF implementation. It cannot detect an accidental unguarded Arthur check. |
| Control coverage | Run the full arthur_store_gate with neo-test-arthur-store-control. `neo-worker/src/main.rs:2825` ignores its `_control` argument and always expects EPERM. The body documents failure at B's first leg (`:2921`); execution therefore never reaches A's control legs. This is a useful local falsification, but not the design's complete control expectations for all cap-less legs and ancestor moves. Add control-specific expectations so all legs run while home/b remains EPERM. |

## 4. Concurrency table

**FAIL the requested body-table coverage/discriminators.** I read the body of
[PR #177](https://github.com/SecondStageTurbine/LogansOS/pull/177) with its head still equal to the reviewed
SHA. Its three rows cover lock/I/O, IRQ-safe table reads, and path/walk TOCTOU. They describe mechanisms,
but do not identify executable discriminators for each row, and contain no cap-lifetime-across-spawn row.

The code read supports the following analysis; the body should state it and supply discriminators:

| Concern | Code and concrete schedule to distinguish it |
|---|---|
| Concurrent namespace changes during the walk | `dir_ops.rs:99` snapshots generation, `:107` revalidates under DirOpLock. Pause after a walk of a plain subtree; have the root insert or move a `.arthur` beneath it and publish; resume. The first plan must be discarded, and the retry must refuse. For eight intervening publishes expect EAGAIN with no rename. Existing scenario calls are sequential. |
| Lock held over I/O | The walk is at `dir_ops.rs:276`, before the lock in `:106`. Force a cold directory read during the walk and assert the existing entries-held/read probe remains clear. A mutant that moves the walk under the lock must fail. |
| Table locking with interrupts | Every new caller of the table helpers uses without_interrupts, e.g. `syscall.rs:2222`, `:8141`, `:10331`. A lock/IRQ probe should distinguish removal of that wrapper; the PR table does not name one. |
| Inherited scope lifetime during spawn | Scope handles are cloned at `syscall.rs:2183` with parent cap ids. `process.rs:4677` checks live parents under CAP_GRAPH and installs/registers under that same graph lock (`:4700`, `:4724`). Pause after cloning, close/revoke the private scope, then resume: spawn must reject ParentGone; if spawn wins first, revocation must find the registered descendant. |
| Mint-authority lifetime during spawn | `syscall.rs:2222` retains only a boolean from the root's every-tree cap. The new bound cap has parent=None at `:2235`; the original authority cap id is not revalidated by `process.rs:4681`. Concrete schedule: pause after the boolean check, close/revoke the root's every-tree cap on another thread, then resume spawn. The code can still mint. Document whether authorization linearizes at that check and the minted authority is intentionally independent, or require a graph-protected revalidation at publication; test the chosen contract. This is an unresolved concurrency contract, not a demonstrated untrusted self-mint: only the trusted root can enter this window. |

## 5. Design clarification and unchanged guards

**FAIL literal folded-tree comparison wording; no widening found.** Design §1.2 says a bound tree equals
the path's tree under §1.1's comparison. The implementation deliberately compares complete tree paths as
bytes at `fs/private_tree_logic.rs:81`, also for mint grouping at `:108`. Concrete input:
`permits("neofs/home/a/.ARTHUR/g", Holder::Tree("neofs/home/a/.arthur"), false)` returns false, as pinned
by `tools/private-tree-logic-tests/src/tests.rs:95`; two inherited scopes differing that way produce
TwoTrees. FAT can resolve those spellings to the same directory, but NeoFS can contain two distinct
directories. Reconcile the design to the intended filesystem-aware/exact-path contract; do not blindly
case-fold whole bound paths and collapse distinct NeoFS account/tree names. This is a stricter refusal,
not an observed cross-tree access.

**Nothing weakened: PASS.** Against the reviewed head's merge base `6bea4db19cbda129295ae598007041f43f5358f3`,
no existing test/assert/budget/timeout/guard was relaxed. The existing root-cap selection, ordinary-file
spawn refusal, quota charges, namespace generation validation and depth limits remain. The new test
rights/control exceptions are under explicit scenario features. Missing new evidence above is not a
claim that an old guard was removed.

## 6. Validation performed here

Source was read from an archive of the exact head, leaving the RETURN branch on origin/main.

- `cargo test -p private-tree-logic-tests -p handle-info-logic-tests -p neofs-dir-ops-logic-tests`:
  **PASS**, respectively 7, 4 and 15 tests.
- `cargo test -p xtask sdk_abi_doc_covers_every_kernel_syscall`: **PASS**, 1 test.
- From kernel/, `cargo -Zjson-target-spec check`: **PASS** for default/both-off, system-store alone,
  arthur-store alone, both stores, neo-test-arthur-store-gate, and
  arthur-store,fat-fs,mem-quota,obj-quota,pipe.

QEMU is not installed on this worker, so I did not rerun arthur_store_gate, its control, or
desktop_arthur_store. The dispatch assigns the full-tier landing check to the PM; the PR's reported
scenario passes are not represented here as my own observed runs. No implementation files were changed.

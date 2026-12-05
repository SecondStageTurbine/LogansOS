<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 518, PR #177 round-2 re-check — Jarvis

**Reviewed head:** `465013586696e5cedaaf8a8f01e7240db18ec916` (`claude/arthur-store-gate`).
**Dispatch:** `Plans/DISPATCH-2026-12-05-relay-518-pr177-round2-recheck.md`.
**RETURN branch:** `codex/pr177-round2-recheck-jarvis`, based on `origin/main` at
`fc418456e`. Source was read from an archive of the exact reviewed head; code line numbers below
refer to that head. The PR body and round-2 comment were read through GitHub's API.

**Verdict: FAIL the literal complete checklist, on one documentation omission only.** The code,
new test discriminators, ENOSYS sweep, concurrency table, control coverage and flush read pass.
Binding is byte-exact and tested, and THINK §1.2 and §1.5 now say so. However, §1.3 does not contain
the requested statement. I found no new unauthorized-access route. Files' root-volume pairing is
excluded as the dispatch instructs; it is not a failure here.

## Checklist

| Item | Result | Enforcing file:line and evidence |
|---|---|---|
| Kernel-behaviour tests, including their mutations | **PASS** | Direct `complete_grant` leg: `kernel/src/test_harness.rs:1072`, called before userland at `:5816`; actual kind arm `kernel/src/sched/process.rs:4244`. FAT uses `fat_matches` at `kernel/src/fs/fat.rs:311`; host KAT `tools/private-tree-logic-tests/src/tests.rs:162`, real rust-fatfs fixture `tools/fat-logic-tests/src/lib.rs:449`. NeoFS calls the tested walk at `kernel/src/fs/neofs/inode/dir_ops.rs:435`; fixture `tests.rs:235`. Kernel combined check calls `store_check` at `kernel/src/arch/x86_64/syscall.rs:10357`; independent old-rule comparison `tests.rs:268` / `:280`. Mutation results and the kernel-run limitation are below. |
| ENOSYS sweep, off and on | **PASS (source)** | `userland/neo-init/src/main.rs:10282` invokes raw `0x1C2` with `(1,6,1,1)`, `(0,0,0,0)`, and `(u64::MAX,6,8,64)`, requires `-38` for all three, then checks unchanged live-handle count at `:10293`. It runs before mount-authority's workers (`:10304`). The dispatch arm is under `arthur-store` at `kernel/src/arch/x86_64/syscall.rs:1147`; absent it, `:1570` returns ENOSYS without reading arguments. With it on, raw `(1,6,0,0)` must return EFAULT at `neo-init/src/main.rs:10566`, distinguishing the implemented arm. Successful minted spawns D and C separately cover the positive path. |
| PR-body concurrency table: every row has an existing discriminator | **PASS** | The live PR body's “Prior art and the pitfall bank” table has all five rows. Each maps to code at this head; see the table below. |
| Byte-exact binding, THINK §1.2 / §1.3 / §1.5, and KAT | **FAIL (documentation only)** | Binding is exact at `kernel/src/fs/private_tree_logic.rs:84`, and mint grouping is exact at `:111`. KAT `tools/private-tree-logic-tests/src/tests.rs:312` pins it. THINK §1.2 explicitly states it at `docs/THINK-2026-12-04-arthur-private-tree-gate.md:137` and §1.5 at `:293`. The complete §1.3 (`:228` through the next heading at `:248`) lists enforcement sites but never states the bound-tree comparison. Concrete input and correction below. |
| Every cap-less leg runs under the control; scenario fails as designed | **PASS (source)** | `userland/neo-worker/src/main.rs:2845` accumulates both normal/control results without stopping on a changed refusal. A runs its eight gated legs (`:2896` through `:2927`), B runs listing and stat (`:2940` through `:2945`); B's mint remains refused on condition 2 (`:2947`). Both return the accumulated code. `neo-init/src/main.rs:10599` saves B's result and runs A at `:10606` before propagating B at `:10611`. Under the control both cap-less roles return 77; the scenario returns `66*1000+77 = 66077`. C/D's bound-cap checks and kind refusals remain enforced. |
| neo-init flush on every path changes only flush-related behaviour | **PASS (source)** | `userland/neo-init/src/main.rs:10638` saves `steps()`'s result, calls `flush()` unconditionally at `:10639`, then uses `result.and(flushed)` at `:10640`. A prior failure keeps its original code; a successful run can newly fail only on flush/open error 60/61. `flush` opens the added plain `/neofs/sync` fixture (`:10455`, `:10627`), fsyncs and closes it. No gate, leg or result is skipped. “Every path” here means every returning path from `steps`, not a kernel panic or a hung process. |
| Required prior-art / CP table is present and its claims hold | **PASS** | The PR body's “Prior art and the pitfall bank” section contains the trap list and the five-row concurrency concern/where/discriminator table. Its long-lock row addresses the CP-63 class (`docs/concurrency-pitfalls.md:3013`); the scope-publication row addresses CP-87 (`:4051`), enforced at `kernel/src/sched/process.rs:4676`. No new lock primitive, atomic or cross-CPU mechanism is introduced. The existing lock protocol is reused; that does not exempt the new lock-taking sites from review. The THINK's older blanket “pitfall bank doesn't apply” at `docs/THINK-2026-12-04-arthur-private-tree-gate.md:561` should be read with the PR's actual table; replacing that sentence with a pointer to the table would make the record clearer. |
| Nothing weakened since `2b9aef9b`: no test, assert or gate removed | **PASS** | Read the full implementation/test/config diff against `2b9aef9b`. Removed inline FAT matching and ancestor traversal are replaced by calls to the same host-tested rules (`fat.rs:311`, `dir_ops.rs:435`); the old system-only helper is replaced by the feature-selected combined rule (`syscall.rs:10336`). The old worker's early-return assertions become accumulated checks (`neo-worker/src/main.rs:2845`), with every non-EPERM outcome still producing a nonzero scenario result. Depth bounds, generation validation, transfer kind arms, quota charges and product feature boundaries remain. CI adds the new dir-ops configuration; no existing gate is dropped. |

## Kernel-behaviour tests and mutations

- **complete_grant:** the registered donor receives the scenario's bound cap with GRANT; the leg checks
  that right at `kernel/src/test_harness.rs:1092`, offers and accepts the full rights at `:1099`, and
  requires both `GrantorMissingGrant` and unchanged recipient count at `:1107` / `:1110`. Deleting only
  `process.rs:4243`–`:4246` reaches the generic GRANT path, a nonempty rights intersection and recipient
  install (`:4247`, `:4252`, `:4275`), so the leg returns `not_refused`. This discriminator passes the
  source trace. I did **not** execute that QEMU mutation here.
- **FAT:** disabling the reserved-entry refusal in `fat_matches` made both the pure lookup KAT and the
  real-image fixture fail (each command exited 101). The real fixture patches later entries named
  `ARTHUR~1` and `SYSTEM~1`, checks that lookups skip the reserved directory and resolve the later entry,
  and also checks folded long names and feature-off old matching. This exercises the kernel's own match
  function; the kernel's surrounding `find` loop was also read to verify it continues after a false match.
- **Ancestor walk:** checking only the top entry made `the_ancestor_walk_finds_a_tree_at_any_depth` fail.
  Separately disabling `depth > max_depth` made its bounded-depth row fail. Both exited 101. The kernel
  invokes this exact generic function with NeoFS children and `MAX_DEPTH`; it runs in `after_reads`' read
  closure at `kernel/src/fs/neofs/inode/dir_ops.rs:245` / `:276`.
- **Feature-off equality:** adding an unguarded Arthur refusal for `arthur == None` made
  `with_arthur_store_off_the_check_is_systems_old_rule` fail (exit 101). Its independent oracle collects
  components and checks the first two directly; it does not call the module's system predicate.
- **Binding:** replacing the bound-tree byte comparison with `fold_eq` made
  `the_binding_is_byte_exact` fail (exit 101).

All mutations were confined to the disposable archive and restored. The two mutated source files were
compared byte-for-byte with `git show 465013586:<path>` after restoration.

## Concurrency rows traced

| PR-body row | Discriminator at this head and enforcing code |
|---|---|
| Namespace publication during the walk | `neofs_dir_ops_arthur` is registered at `tools/xtask/src/main.rs:8069`. Its eight-publish EAGAIN/no-move checks and two-publish retry are `kernel/src/test_harness.rs:34977` / `:34991`. `after_reads` repeats the entire closure on a generation mismatch (`kernel/src/fs/neofs/inode/dir_ops.rs:98`–`:113`); the private walk remains inside that closure. The writer changes a plain root entry, as the body candidly states; this is a generation-retry discriminator, not a test that inserts a private name during the walk. |
| I/O under the namespace lock | The cold-cache rename requires `walk_reads > 0` and `held_reads == 0` at `kernel/src/test_harness.rs:34961` / `:34965`. The walk is before `DirOpLock` at `dir_ops.rs:101` / `:106`. |
| Store table reads with interrupts on | `tools/xtask/src/main.rs:32394` checks all six read call sites within five IRQ-off wrappers. Baseline passed. Masking each wrapper's `without_interrupts` name separately made this source test fail and name its read site (wrappers at `syscall.rs:2222`, `:8141`, `:10316`, `:10341`, `:10350`). This is a textual regression check; the actual wrappers were read too. |
| Inherited scope lifetime | `userland/neo-init/src/main.rs:7393` spawns a descendant, then revokes its ancestor. `kernel/src/test_harness.rs:48149` tests a missing-parent install and requires ParentGone at `:48159`. Actual spawn checks every live parent, installs derivations and registers the child under one CAP_GRAPH guard (`kernel/src/sched/process.rs:4681` through `:4729`). These existing legs cover the two outcomes, not a new Arthur-specific paused-spawn schedule. |
| Mint authority read once | `syscall.rs:2222` reads the root's authority; `:2235` gives the minted cap no parent. Root rights are USE/STORE only (`process.rs:410`, constructor `:1529`); revoke requires REVOKE at `:3858`. Close's allowed-kind paths exclude ArthurStore (`syscall.rs:7853`, `:7889`, `:7901`). `neo-init/src/main.rs:10496` runs C, requires close EBADF and failed revoke, checks the root cap remains, then releases C to open its tree again (`neo-worker/src/main.rs:3009`). THINK §1.5 now explicitly specifies authorization at the check (`:310`). |

## Remaining documentation failure: concrete input and fix

Use `Holder::Tree("neofs/.arthur")` to check `"neofs/.ARTHUR/memory/x"`. The kernel returns false,
correctly; the exact-binding KAT at `tools/private-tree-logic-tests/src/tests.rs:323` proves it. THINK
§1.2 and §1.5 explain this result. Reading §1.3 alone supplies only the enforcement sites and feature
selection, with no statement of the comparison. The PR body nevertheless claims that §1.2, §1.3 and
§1.5 all now say it.

To satisfy this dispatch literally, add to §1.3 that the fold identifies private components, while a bound
cap passes only when the normalized first-private-component tree prefix equals its tree byte for byte.
This is a documentation completion, not a request to change enforcement or weaken the bound comparison.

## Validation and limits

Final tests on the restored exact head:

- `cargo test -p private-tree-logic-tests -p fat-logic-tests -p neofs-dir-ops-logic-tests`:
  **PASS**, 11 + 7 + 15 tests.
- `cargo test -p xtask store_cap_table_reads_run_with_interrupts_off`: **PASS**, 1 test.
- Host mutations listed above: each targeted test failed as expected; restored baseline passed.

QEMU is not installed on this worker. The complete_grant mutation, ENOSYS runtime sweep, normal/control
scenario exits, walk probes and frame audit are source-verified here, not claimed as my own local QEMU
observations. The author's [round-2 comment](https://github.com/SecondStageTurbine/LogansOS/pull/177#issuecomment-7432418833)
reports those runs; the dispatch assigns the [full-alone landing run](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47482323283)
to the PM. No implementation files were changed on the RETURN branch.

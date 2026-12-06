<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 570, Arthur store follow-ups — Janus

**Verdict: PASS all six dispatch items.** No blocking finding in the reviewed diff.

Dispatch: `Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md`.
Reviewed `0e026c3c4..a9ff6420ce473cd923df0aee9775f89fbf87d1d2` on
`claude/arthur-store-followups`: 16 files, +404/-26. All source references below
are at that exact head. Review and execution used a detached disposable worktree;
the RETURN branch is `codex/arthur-store-followups-janus`, based on fetched
`origin/main` at `382a235fa39dcc9d6204f7e4cf9090b96ce77785`.

## Checklist

| Item | Result | Evidence at reviewed head |
|---|---|---|
| 1. Module admission, identity and ordering | **PASS** | `kernel/src/arch/x86_64/syscall.rs:10311` admits exactly `arthur`, plus `worker` only with `neo-test-arthur-store-gate`. The check at `:2225` precedes the ArthurStore constructor at `:2240` and child creation. `:2116` copies the selector into kernel-owned bytes once; the same `name` drives module resolution. `kernel/src/sched/process.rs:4965` and `:4982` construct `/neo-<name>` and obtain ELF bytes from kernel-held Limine modules through `kernel/src/main.rs:293` (or `kernel/src/boot_modules.rs:133` with model boot modules). The caller chooses the module selector but cannot substitute its own ELF bytes or change the copied selector after admission. A process display name is not used as identity. |
| 2. One helper for all desktop/showcase spawn paths | **PASS** | Both desktop branches call `sys_spawn_arthur_scoped`: `userland/neo-init/src/desktop_session.rs:3321` and the missing-memory fallback at `:3332`. All three compositor sites do too: `userland/neo-init/src/arthur_compositor.rs:69`, `:87`, `:102`. None directly invokes the mint syscall or its lower wrapper. `userland/libneo/src/lib.rs:1359` owns the decision: close the successful tree probe and return the mint result directly at `:1368`; otherwise use the plain scoped spawn at `:1370`. A mint refusal cannot fall through to a plain spawn. Shell/console clients intentionally use the cap-less client API (`neo-shell/src/main.rs:239`, `:329`; console scenario at `neo-init/src/main.rs:10401`); raw mint calls in the gate test are intentional syscall discriminators. |
| 3. FAT32 narrowing, KAT and documentation | **PASS** | `kernel/src/fs/fat32.rs:386` selects one entry name, LFN or short-name fallback; `:431` uses precisely `eq_ignore_ascii_case`, with no second short-name lookup. `tools/private-tree-logic-tests/src/tests.rs:339` exercises that predicate against the shared gate fold over ASCII variants and Unicode/expansion rows, checks private-name agreement for matching pairs, and pins the strict converse with `straße`/`STRASSE`. All 12 private-tree KATs passed. `docs/THINK-2026-12-04-arthur-private-tree-gate.md:113` explicitly describes this second reader and limits the shared-fold claim; `kernel/src/fs/private_tree_logic.rs:11` and `fat32.rs:417` agree. The KAT is a predicate/rule proof; the driver's LFN selection and lookup loop were also read directly, rather than claiming the host KAT mounts this driver. |
| 4. Console without store; desktop requires bound store | **PASS** | `userland/neo-arthur/src/main.rs:540` detects the startup cap, prints the console notice when absent and logs its tree probe; `:589` runs it before conversation handling. `userland/neo-init/src/main.rs:10374` creates the private tree, spawns cap-less Arthur, exchanges the exit request and waits for exit zero. `tools/xtask/src/main.rs:24002` requires the notice, `store=none tree_probe=-1`, normal return and PASS in order. At `:24043` the desktop requires `ARTHUR store=bound`; `:24051` rejects either a no-memory notice or a `store=none` marker even if bound was also logged. Both QEMU scenarios and the altered-log rejection checks passed. |
| 5. Removing the module check fails with exit 214 | **PASS, executed** | `userland/neo-init/src/main.rs:10660` asks the authorized session root to mint for `notarthur`, with a valid channel and one valid private scope. The intact kernel returns EPERM. Removing only `syscall.rs:2225`'s three-line admission guard makes module lookup return ENOENT, mapped at `syscall.rs:2293`; `neo-init/src/main.rs:10664` returns `14 + 100*2 = 214`. QEMU emitted the exact FAIL frame below. Restoring the guard restored a passing gate run. |
| 6. Tests retained; feature-off kernel boundary | **PASS** | The full diff retains all existing assertions and scenario entries. Gate serial validation adds a required marker at `tools/xtask/src/main.rs:24024`; desktop validation adds positive and negative requirements at `:24043`. CI adds the console configuration at `.github/workflows/ci.yml:1574`. The new admission call remains inside `#[cfg(feature = "arthur-store")]` at `syscall.rs:2220`, and its helper has the same guard at `:10310`. All new console kernel declarations/arms are behind `neo-test-arthur-store-console` (`kernel/src/test_harness.rs:1077`, `:5843`); the other kernel source edits are comments. Default features at `kernel/Cargo.toml:81` are unchanged. The default kernel built successfully with Arthur store off; its symbol table contained neither the new admission helper nor the console scenario. |

## Executed validation

Host commands at the reviewed head:

- `cargo test -p private-tree-logic-tests -p fat-logic-tests -p neofs-dir-ops-logic-tests`:
  **PASS**, respectively 12, 7 and 15 tests.
- `cargo test -p xtask store_cap_table_reads_run_with_interrupts_off`: **PASS**, 1 test.
- From `kernel/`, `cargo build -Zjson-target-spec`: **PASS**, default features, Arthur store off.
- `git diff --check 0e026c3c4 a9ff6420c`: **PASS**.

QEMU ran in the existing `neoplutarch-dev:latest` image with `NEO_SMP=4`, using
`cargo neo-test <scenario> --no-meta`:

| Scenario | Result | Observed evidence |
|---|---|---|
| `arthur_store_console` | **PASS**, QEMU status 33 | No-memory notice, `ARTHUR store=none tree_probe=-1`, child exit 0, terminal PASS; clean frame audit, baseline/final 1032. |
| `arthur_store_gate` | **PASS**, QEMU status 33 | New wrong-module refusal marker, all pre-existing worker/kind/mint legs, terminal PASS; clean frame audit, baseline/final 1032. |
| `desktop_arthur_store` | **PASS**, QEMU status 33 | `ARTHUR store=bound`, existing scope probe and desktop interaction checks, terminal PASS; clean frame audit, baseline/final 1160. |
| `arthur_store_gate`, admission guard removed | **Expected FAIL**, QEMU status 35; xtask exit 1 | `neo-init exit code 214` and exact FAIL frame below; clean frame audit. |
| `arthur_store_gate`, guard restored | **PASS**, QEMU status 33 | All required gate markers and terminal PASS again. |

The mutation's terminal frame was:

```text
NEO_TEST/1 event=FAIL name=arthur_store_gate reason=arthur_store_gate code=214
```

I also appended two temporary host tests in the disposable worktree to call the
actual `require_observed_pass` validator against the captured successful serial
logs. Both original logs passed. Seven altered logs were rejected despite supplied
successful QEMU status, BEGIN and terminal PASS: desktop bound marker missing;
bound replaced with none; bound plus a none marker; bound plus a no-memory notice;
console notice missing; console none/probe replaced by bound; console probe changed
from EPERM to success. **Both replay tests passed.** These additions and the kernel
mutation were restored byte-for-byte; the disposable worktree is clean at the
reviewed head. Only this RETURN file is changed on the RETURN branch.

RAG health at `http://127.0.0.1:8404/health` returned connection refused; source
discovery and review used direct reads and exact searches. Validation was focused
on this dispatch, not a full `neo-test all` run.

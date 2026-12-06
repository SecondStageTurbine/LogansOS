<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 671 — GDN reserve F1/F2 narrow re-check (Chad)

**F1: CLOSED. F2: CLOSED.** No remaining finding in the requested scope.
Validation rules match `resolve_schedule` when the view is consumed; descriptor
validation is deliberately lazy, as detailed below. Closure is based on source
inspection and focused host checks, not a kernel scenario execution.

Reviewed `claude/ot128-gdn-reserve`, `c22f33aaf..199d224bf` (one commit),
head `199d224bf7917f6535aeaddab37eb94a04390dd2`. All implementation line
references below refer to that head. Read the relay-667 RETURN on main.

Fetched and read the exact relay-636 dispatch requested. Its older M1d/e/h
scope, branch and RETURN destination differ from relay 671's explicit ones;
this report follows relay 671's GDN scope, `codex/gdn-reserve-recheck-chad`,
and `Plans/RETURN-2026-12-06-gdn-reserve-recheck-chad.md`. The RETURN branch
starts at fetched `origin/main` (`f39439a97`); inspected the target in a detached
worktree. RAG health at `127.0.0.1:8404` refused the connection; read files
directly. Docs-only RETURN; no close-gate run or disk reclaim.

## F1 — CLOSED

| Requested check | Evidence |
|---|---|
| In-place schedule, including synthesized v1/v2 | `kernel/src/ai/model_logic.rs:1339` returns a descriptor view or a homogeneous implicit view. `:1317` reads entries without allocation. `parse_schedule` builds its Vec from that same descriptor view at `:1230`. Reserve preparation uses `schedule_entries`, not `resolve_schedule`, at `kernel/src/ai/qwen_inventory.rs:907`. |
| Same validation rules | Both explicit paths share `v3_schedule_entries` (`model_logic.rs:1248`): schedule version, nonzero/max count, model-count equality, checked descriptor length/offset/total range, header exclusion and alignment. Both read kinds through `ScheduleEntries::get` (`:1329`) and preserve config_ref (`:1330`). Both implicit paths check identical count bounds (`:1347`, `:1374`) and synthesize attention/ref=0. See timing qualification below. |
| Stack names, overflow error, both callers | `qwen_inventory.rs:2214` is the shared candidate writer; `:2247` has the 96-byte NameBuf; `:2268` checks addition and capacity before copying. `gdn_tensor_in` formats on the stack and propagates write failure at `:2290`. `gdn_config_in` uses it at `:1029` and subsequent lookups. Preparation calls that config helper at `:799`; decode expectation uses the same `gdn_expected` at `:211`. The remaining String candidate helper at `:2197` is outside these preparation/expectation paths. |
| Every GDN preparation allocation fallible | `try_vec` calls `try_reserve_exact` and maps failure to OOM (`:748`). Expectation list (`:796`), layer list (`:872`), and both buffers per GDN layer (`:824`, `:825`, via `:766`) all go through it. Push/resize stay within pre-reserved capacities. No scratch schedule/name allocation remains. |
| Six after-KV fault cells and unwind | KV exists before GDN preparation (`kernel/src/ai/model.rs:143`, `:152`). For the two-GDN fixture, the hook visits expectation list, layer list, recurrent/conv for each layer: six sites. `kernel/src/test_harness.rs:15708` fails 1..=6; `:15723` requires OOM, consumed hook and zero heap/frame deltas. GDN OOM maps to the model OOM/ENOMEM path at `model.rs:154`; ordinary ownership drops partial GDN state and the KV set. |
| One past and zero-allocation host check | `test_harness.rs:15729` arms 7, requires successful load and remaining count 1. `tools/model-logic-tests/tests/schedule_entries_no_alloc.rs:39` counts allocation calls across construction and full consumption; the v3 and implicit fixture checks at `:62` passed with zero allocations. |

**Exact validation qualification:** `schedule_entries(...)` by itself does not
validate every kind or read every descriptor byte. For example, changing the
first descriptor kind in the valid GDN fixture to 99 still returns `Ok(view)`;
`view.get(0)` and `resolve_schedule` both return `UnknownLayerKind`.
Likewise a truncated backing slice is detected when the entry is read.
This is the documented view/get contract (`model_logic.rs:1245`, `:1335`),
not an admission bypass: `gdn_expected` visits every entry in its counting pass
before its first allocation (`qwen_inventory.rs:791`, `:796`), using
`schedule.get(i).ok()` at `:919`. Thus the complete reserve reader enforces the
same validation; the standalone constructor does not have the same eager
error timing as `resolve_schedule`. No additional header-version, table-overlap
or weight-presence validation was invented in the new reader.

The six-site count is specifically GDN preparation for this fixture. KV
allocation and the later fallible Arc slot (`model.rs:172`) remain separate;
the one-past counter counts hooked GDN allocation attempts, not every allocator
call made by the whole load. Source inspection establishes that every GDN
preparation allocation is hooked.

## F2 — CLOSED

| Requested check | Evidence |
|---|---|
| All ten logit vectors | `test_harness.rs:15785` saves each of four prompt forwards; `:15792` saves each of six generated-token forwards. `:15830` requires ten vectors and compares nested bit vectors and tokens with the per-call twin. Prompt-position-0 corruption can no longer be overwritten before comparison. |
| Every GDN buffer address/value/counter | `qwen_inventory.rs:943` iterates every layer and both buffers; hashes addresses, lengths and each value's bits, then layer index/ref, steps and carried flag (`:961`). GdnProbe equality includes layer count, clear flag, address hash and whole-state hash (`:928`). This is a fingerprint oracle, with ordinary hash collision limits. |
| Refusals use dirty state and catch reset-on-refusal | After the repeated decode returns, `test_harness.rs:15870` captures the dirty probe and rejects a clear reserve. Larger-context, perturbed-fit and real expectation-allocation OOM attempts each get their own after-probe (`:15880`, `:15883`, `:15887`); equality with the original dirty probe is required at `:15902`. Resetting a refused reserve changes clear/whole and reaches `reason=gdn_reserve_refusal_changed_reserve` (`:15906`). Busy-while-leased is separately exercised at `:15914`; there is no free reserve in that cell. |
| Error after real progress | `:15924` advances PROMPT[0] successfully before the invalid-token advance. `:15935` requires that progress, the error, a dirty returned state at the same buffer addresses, and a subsequent clear lease. |
| Accurate heap claim | `:15781` measures retained heap after construction; `:15843` requires zero. The comment explicitly acknowledges temporary expectation-list allocation (`:15839`), and the success marker says `lease_retained_heap=0` (`:15944`). |

## Validation performed and limits

- `cargo test -p model-logic-tests --test schedule_entries_no_alloc`: **1 passed**, zero allocations for both fixture schedule reads.
- `cargo test -p model-logic-tests`: **22 unit tests + 1 integration test passed**, including unknown kind, version, count mismatch, zero count, v4 schedule and nonzero config_ref coverage.
- Temporary host probe path-mounted the actual reviewed `model_logic.rs`: **728 differential cases passed**, comparing fully consumed views with `resolve_schedule` for entries/errors. Cases varied schedule version, count, offset, model count, unknown kinds at every descriptor, truncated byte slices and synthesized count boundaries. It also explicitly confirmed the lazy-kind-validation example above.
- Temporary host probe extracted the actual candidate writer, NameBuf and GdnProbe bodies verbatim with minimal state containers: **135 name cases passed** (all nine config suffixes, all five candidates, layer 0/1/usize::MAX); oversized suffix returned a write error. Probe changes to contents and both counters changed equality. Simulated reset-on-refusal preserved addresses but changed the dirty probe, satisfying the scenario's rejection predicate for `gdn_reserve_refusal_changed_reserve`.

QEMU is unavailable here. The six ENOMEM/heap/frame cells, ten-vector decode
comparison, and full kernel reset-on-refusal mutation were inspected, not run.
The extracted host fingerprint check is not claimed as a kernel mutation run.
No implementation edits; temporary probes stayed outside the repository and
the reviewed target worktree remained unchanged.

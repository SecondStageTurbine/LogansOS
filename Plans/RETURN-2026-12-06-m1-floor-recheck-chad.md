<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 658: M1 floor re-check and GDN reserve design (Chad)

**PASS: relay-652 F1, F2 and the NOTE correction are CLOSED.** The default-clippy repair is CLOSED. The five refusal cells retain their original meaning. **GDN NOTE verdict: accept the design for the later Qwen3.5 rung**, with the implementation checks below; this does not certify an implemented GDN reserve or unconditional decode admission.

Read the relay-636 dispatch exactly with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md`. Relay 658 supplies the replacement scope, branch and RETURN path: `codex/m1-floor-recheck-chad`, based on `origin/main` at `e2195754a5524555e6a83cc50d68ef599cf374e3`. Reviewed exactly **`06a15f65d..2f9568e1c`**, the two commits `1f58c5a0c549ac805afc3affab096ee0101c0a9f` and `2f9568e1ca5c1c075a0596551e6e61b53a9ab0ca`, on `claude/ot128-m1-kv-reserve`. The GDN design read is commit **`06a15f65d62609dd29278ef6b23af5981ddab667`**, `docs/NOTE-2026-12-06-ot128-gdn-reserve.md`. All source line references below use `2f9568e1c`; the GDN NOTE is unchanged from `06a15f65d`.

## Narrow correction checks

- **F1 — CLOSED:** `kernel/src/ai/model_stream.rs:321` copies `*FLOOR.lock()` in a completed statement; the guard is gone before the match at `:322` and fallback at `:324`. The override still returns its copied value. `kernel/src/drivers/accel/mod.rs:423` likewise snapshots driver Arcs before invoking capacity callbacks at `:424`. Neither FLOOR nor REGISTRY remains held across those callbacks. A host check using the endpoint's extracted, unmodified `debug::floor` function and spin 0.9.8 verified callback `FLOOR.try_lock()` succeeds, the `{0,u64::MAX}` override is preserved, and resetting to None restores the fallback. This closes the concrete callback/deadlock counterexample from relay 652.
- **F2 — CLOSED:** table validation ends at `kernel/src/ai/model_stream.rs:128`; the next operation selects the floor at `:134`–`:137` and maps None to `Streamed::Refused(ENOMEM)` at `:138`–`:140`. KV preparation begins at `:145`; plan allocations at `:154`–`:168`, plan construction at `:170`, and the weight claim at `:195` follow. The old late calculation is removed. The relay-652 input (valid tables with one 4,096-byte tensor and a driver reporting 2 GiB) now requests order 20, yields None with MAX_ORDER 18, and refuses before KV preparation, plans or any weight claim. Header/table reads and validation still precede this decision, as requested.
- **NOTE/page-unit correction — CLOSED:** `docs/NOTE-2026-12-06-ot128-m1-floor.md:22` explicitly rejects the old byte inequality using the 4-byte victim. `:25`–`:32` states the bound using page-rounded victim lengths and host blocks; `:33`–`:38` makes page-aligned residency and the sum-of-page-rounded-lengths bound a requirement for future capacity-reporting drivers. The code comment agrees at `kernel/src/ai/model_region_logic.rs:163`–`:171`. For positive page count p, the host block is `2^ceil_log2(p) < 2p`; with the stated residency requirement the summed blocks fit below twice the capacity in pages, covered by the single order-(k+1) region. The existing one-region packing argument is unchanged. Today's 64-page simulator still yields `{7,1}` (`NOTE:53`); the correction needs no formula change. A future driver packing subpage residents without that bound needs a new derivation, as the NOTE now says.
- **Default-clippy regression — CLOSED:** `kernel/src/ai/model.rs:560` puts `#[allow(dead_code)]` directly back on `model_config` at `:561`; the cfg-gated `kv_reserve` accessor is separate at `:554`–`:558`. Ran default kernel clippy at the exact endpoint: `cargo clippy -Zjson-target-spec --offline -- -D warnings`, exit 0.

## Refusal cells remain substantive — PASS

`kernel/src/test_harness.rs` is byte-identical across the reviewed two-commit range. Moving the floor earlier does not turn these cells into early None-floor refusals: the initial live check still requires `Some({7,1})` at `:15489`–`:15496`, and the other refusal cells use that ordinary value after the explicit override is reset.

| Cell | Endpoint source | What it still proves |
|---|---|---|
| below_floor | `kernel/src/test_harness.rs:15563` | Installs `{0,u64::MAX}`; the Some floor reaches the claim and fails its budget with ENOMEM. It is not the new None-floor path. Reset at `:15568`. |
| fragmented | `kernel/src/test_harness.rs:15571` | Drains orders 17 through MAX_ORDER, then tries the existing order-17 tensor at `:15579`; ENOMEM and the drained frame baseline are still required. Held blocks are restored afterward. |
| read_failure_halfway | `kernel/src/test_harness.rs:15588` | Injects at the first tensor's midpoint, requires EIO at `:15589`, and checks `0 < filled < tensor_len` at `:15600`. It must still reach the reads. |
| truncated_mid_load | `kernel/src/test_harness.rs:15627` | The pre-commit hook truncates through a second writable handle; the refusal at `:15628` must equal VFS Stale/ESTALE. |
| appended_mid_load | `kernel/src/test_harness.rs:15635` | A fresh inode grows without changing generation; the hook and `:15643` still require EIO from the length check. |

All five use the exact-errno and unchanged-frame-baseline checks at `kernel/src/test_harness.rs:15297`–`:15323`. Read/commit failure cleanup still releases the claimed blocks at `kernel/src/ai/model_stream.rs:247`–`:253`. Race floors remain explicit `{16,1}` at `kernel/src/test_harness.rs:15428` and reset at `:15479`. The new floor-None refusal itself is established by source order and the formula's host cases, not by claiming these five cells newly cover it. No QEMU refusal-cell rerun was performed.

## GDN reserve design — ACCEPT for the later rung

The problem is real: `kernel/src/ai/qwen_inventory.rs:151`–`:170` constructs GDN state before the KV lease; `GdnLayerCache::new` uses infallible vectors at `:479`–`:480`. `GdnStateSet::new` also grows its layer vector at `:498`–`:505`. The state sizes match the formulas cited by `docs/NOTE-2026-12-06-ot128-gdn-reserve.md:12`–`:13` (`kernel/src/ai/ops/gdn.rs:422` and `:426`). Moving this persistent state into the same prepared reserve removes another per-call heap failure without broadening the allocator claim hold.

The proposed combined reserve, fallible preparation before claims, one lease taken last, mismatch as Busy, and joint Drop return are coherent (`GDN NOTE:20`–`:39`). Today's constructor has its last injected failure before the take (`qwen_inventory.rs:180`–`:190`); the future code must preserve that ordering for the combined resource. The zero reset is required: recurrence reads previous state (`ops/gdn.rs:106`), convolution reads the old cache (`:234`–`:236`), and the decode tracks both steps and carried state (`qwen_inventory.rs:671`–`:672`). KV's used-length reset alone cannot serve GDN.

Build requirements implied by the design, to check in that rung:

- Make the layer vector, both buffers and the reserve slot fallible, with checked shape/size arithmetic. `state_size` currently multiplies unchecked (`ops/gdn.rs:423`); replacing only the two `vec!` calls is insufficient for fully fallible preparation from tables.
- Mirror the complete existing config validation, not just the three named projections: `gdn_config_for_entry` also checks alpha, dt, A, norm, convolution and output shapes (`qwen_inventory.rs:563`–`:609`). Include schedule indices/config refs and buffer geometry in fits. Return the whole reserve unchanged on mismatch; do not silently allocate.
- Release the per-model slot guard after taking ownership and before the roughly 19.3 MiB reset. Do not copy today's tiny KV reset inside the slot lock into a large GDN memset. Reset must be allocation-free and clear both buffers plus both counters before publishing the state.
- Test reset state directly (or compare logits), as well as equal tokens: stale state need not change an argmax token. Keep the NOTE's feature equivalence, admission/no-claim, Busy, error/drop return and heap-accounting cells (`GDN NOTE:55`–`:62`). Include partial-allocation cleanup and fit-mismatch return.

**Sparse KV is a sensible companion, but separable.** Today `Qwen2KvCacheSet::try_new` allocates every configured layer (`kernel/src/ai/forward_logic.rs:577`–`:594`), and lookup indexes the dense vector (`:620`). With the NOTE's 24-layer/6-attention, 2-KV-head, 256-wide, 2304-token geometry, `2*24*2*256*2304*4 = 216 MiB`, versus 54 MiB for six layers: 162 MiB saved (`GDN NOTE:41`–`:45`). Sparse fits and lookup must retain original schedule layer identity rather than treating dense schedule indices as sparse vector positions. This reserve only guarantees persistent KV/GDN availability; per-token scratch and unrelated heap consumers remain outside it (`ops/gdn.rs:235` is one remaining allocation). No claim of unconditional decode success follows.

## Validation and scope

- Default kernel clippy on the exact endpoint in detached worktree `/tmp/chad-relay658-build`: **PASS**, exit 0 (only Cargo profile-package notices).
- `cargo test --manifest-path /tmp/chad-relay658-checks/Cargo.toml --offline -- --nocapture`: **12 passed, 0 failed**: all 11 unmodified endpoint model-region tests plus the exact extracted FLOOR-helper callback/override check. Scratch uses cached spin 0.9.8 by path; product dependencies unchanged.
- `git diff --check 06a15f65d..2f9568e1c`: **PASS**. Checked the complete two-commit diff and unchanged harness.
- RAG health at `127.0.0.1:8404` returned connection refused; used direct pinned reads. Docs-only RETURN, no close-gate run or disk reclaim. No product edits or sub-agents; existing untracked workspace content left untouched.

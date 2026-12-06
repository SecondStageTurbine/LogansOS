<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 644: KV reserve F1–F3 re-check (Chad)

**F1 CLOSED; F2 allocation/cleanup CLOSED, feature-gate build issue OPEN; F3 CLOSED.** Keep the review open only for the unconditional `allocator_api` gate at `kernel/src/main.rs:27`: two feature configurations that passed relay 641 now fail the required Clippy flags. Retain `Arc::try_new`; scope its feature gate to the reserve's two features.

Read the relay-636 dispatch with the exact requested `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md` command. Relay 644 replaces that dispatch's older assignment, branch and RETURN path. This docs-only re-check uses `codex/kv-reserve-recheck-chad`, based on `origin/main` at `7565a2180`, and writes this RETURN. Reviewed exactly **`a901f4d5b..1fff9197b`** on `claude/ot128-m1-kv-reserve`: `63cfbb5d3`, `e1dc29582`, `1fff9197b`. All source citations below refer to **`1fff9197b2e8460f7dab3e0dcb14c9543157e889`**, not this RETURN branch.

## F1 — CLOSED: constructor errors precede the lease

`kernel/src/ai/qwen_inventory.rs:152`, `:154` and `:169` finish the fallible schedule/GDN setup before the reserve take at `:193`. The successful take/reset/Arc clone at `:194`–`:196` reaches `Ok(Self)` at `:210` without another fallible operation. `DecodeCursor::new` (`kernel/src/ai/decode_logic.rs:37`) just constructs two integer fields. The constructed state's Drop returns the cache at `qwen_inventory.rs:123`–`:124`.

The one-shot hook at `qwen_inventory.rs:180`–`:182` returns `InvalidGraph` immediately after setup and before the lease. The cell at `kernel/src/test_harness.rs:47131`–`:47143` requires that error, then requires the next constructor to **succeed**, drops it, and requires a free slot. It therefore checks more than merely rejecting Busy.

**The hook is equivalent to my walker fixture for the F1 ownership invariant; the literal malformed-GDN fixture is not needed to close F1.** Both exit the constructor at the final setup boundary where no returning `InventoryDecodeState` exists yet. The real GDN `?` at `:169` and its internal failures (`:502`, `:504`) are visibly before the take. The hook does not test GDN tensor validation or partial GDN cleanup; those are separate coverage questions.

**Negative-control reasoning:** put the lease before the injected setup failure, as in the `a901f4d5b` ordering. The first call takes the cache, then returns `InvalidGraph` without constructing the Drop owner. Its local cache is freed while the Model's slot remains empty. The one-shot hook is consumed, so the next call returns Busy at `qwen_inventory.rs:202`; `after_setup_failure.is_some()` fails the cell at `test_harness.rs:47135`. This is a source-proven mutation result, not a QEMU mutation run claimed here.

## F2 — allocation CLOSED; feature gate OPEN

The complete prepared object is now `Option<KvReserveSlot>` (`kernel/src/ai/model.rs:112`, `:727`), whose Arc contains the SwitchMutex and Option (`:96`–`:97`). `prepare_kv_reserve` first builds the cache fallibly at `:122`, then allocates the owned slot with **`Arc::try_new` at `:134`**, mapping failure to tensor OutOfMemory at `:136`. `SwitchMutex::new` (`kernel/src/sync/switch_mutex.rs:150`) itself just constructs inline fields. Both the injected early return and a real Arc allocation failure drop the already built cache.

Whole-file preparation at `model.rs:183` precedes weight-vector setup at `:205` and weight allocation at `:229`/`:236`. Streamed preparation at `kernel/src/ai/model_stream.rs:130` precedes the claim at `:184`; errors refuse immediately through `model_errno` at `:132`. The prepared slot transfers directly at `:265`, with no late `reserve_slot` allocation. `model.rs:770` maps tensor OutOfMemory to numeric ENOMEM.

The slot hook at `model.rs:131`–`:132` runs after cache construction and immediately before `Arc::try_new`. Its cell (`kernel/src/test_harness.rs:47147`–`:47162`) requires tensor OutOfMemory and signed heap delta **exactly zero**. This is a helper-level injected failure, not actual allocator fault injection or a full-load numeric-errno measurement. Source review establishes the real fallible allocation, cleanup and errno/claim ordering. The pinned toolchain's local `alloc/src/sync.rs:587` implements `Arc::try_new` with `Box::try_new(...)?`; the kernel allocator returns null on exhaustion (`kernel/src/mm/heap.rs:130`–`:137`).

**OPEN, concrete reproducer:** `kernel/src/main.rs:27` enables `allocator_api` unconditionally, while its only use is gated on both `model-stream-load` and `real-lm`. From `kernel/`, either of these commands fails at that line with `error: feature allocator_api is declared but not used` (`-D unused-features` implied by `-D warnings`):

```sh
cargo clippy -Zjson-target-spec --offline --no-default-features --features neo-test-real-lm-generate -- -D warnings -A dead_code
cargo clippy -Zjson-target-spec --offline --no-default-features --features neo-test-model-stream-load -- -D warnings -A dead_code
```

**Preferred route:** keep the standard fallible Arc API on this already pinned nightly; no custom refcount allocation or unsafe Arc layout construction is warranted. Replace the unconditional feature attribute with:

```rust
#![cfg_attr(
    all(feature = "model-stream-load", feature = "real-lm"),
    feature(allocator_api)
)]
```

That exact scratch-only change makes both failing configurations pass the same Clippy commands. It is not included as a product-code change in this docs-only RETURN. Do not suppress `unused_features` globally.

## F3 — CLOSED: signed lease heap delta must equal zero

`kernel/src/test_harness.rs:47099` samples before construction; `:47104` computes `used_bytes() as i64 - heap0 as i64`; `:47187` rejects **every nonzero delta**. Positive 4,096 bytes, the former tolerated 65,536 bytes, and negative deltas all fail. The previous saturating subtraction and growth allowance are gone. This establishes the requested net used-byte equality, not absence of transient allocations; no allocation-counter guarantee is claimed.

## Validation and scope

- At the unmodified pinned endpoint, kernel Clippy passes with `-D warnings -A dead_code` for `neo-test-real-lm-generate,model-stream-load` and for those features plus `ot16-graph-walker`.
- At that same endpoint, the two configurations reproduced above fail solely on the unconditional unused feature. After only the proposed `cfg_attr` edit in the scratch checkout, both pass. Logs: `/tmp/chad-relay644-logs/clippy-*.log`; scratch checkout: `/tmp/chad-relay644`.
- `git diff --check a901f4d5b..1fff9197b` passes. These are source checks and compile/lint results; no QEMU scenario, mutation boot, close-gate run, disk reclaim, or product-code commit was performed.
- `e1dc29582` documents why GDN reservation is deferred (`docs/NOTE-2026-12-06-ot128-m1-working-set.md:65`–`:73`). That exclusion remains: GDN vectors are still per-call infallible allocations (`qwen_inventory.rs:479`–`:480`), now before KV leasing. The NOTE's older phrase “after the KV is leased” at `:61` is stale after `63cfbb5d3`; this is a documentation correction, not a reopened KV ownership defect. Full decode-memory admission remains outside this narrow re-check.
- RAG health returned connection refused; used pinned direct reads. No sub-agents. Pre-existing untracked workspace content was left untouched.

**Disposition:** F1 and F3 are closed, and F2's original infallible-slot defect is closed. The F2 feature-gate build regression above must be corrected before a clean overall pass.

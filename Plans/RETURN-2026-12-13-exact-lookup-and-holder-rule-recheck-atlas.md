<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: exact lookup and holder-rule re-check

Relay 857. Read `claude/exact-module-lookup` at `72684e60b` (parent `0f53254e2`) and `backup/netdial-holder-rule` at `5d7e8121b` (r4). The requested re-checks are closed.

## A. Exact module lookup

1. **Closed — the kernel-only decoy distinguishes suffix from exact lookup.** `tools/xtask/src/main.rs:6612-6621` registers `spawn_exact_lookup`; `:10372-10390` defines and injects `/modules/x/neo-worker` first. `kernel/src/main.rs:14602-14610` resolves both the old suffix lookup and `find_spawn_module("worker")`; the scenario requires the exact worker and init paths at `kernel/src/main.rs:14611-14622`. xtask independently requires `suffix=/modules/x/neo-worker exact=/modules/neo-worker init=/modules/neo-init` at `tools/xtask/src/main.rs:26460-26469`. A kernel reverted to the old first-suffix match would select the decoy for `exact` and fail this required serial line.

2. **Closed — relay 837 item 2 is covered for all generated image inputs and entries.** `LimineInputs` enumerates scenario, firmware, login cut, models, installer bundle, vocab, resolution, persist, and try-default (`tools/xtask/src/main.rs:30366-30406`). `write_limine_conf` calls `render_limine_conf`; that renderer checks the rendered final text (`:30409-30429`). `check_spawn_modules` iterates every boot entry (`:10288-10311`), so a persist image's second entry is checked too. The host test iterates product plus every scenario and all 32 combinations of the other inputs, renders via the shared renderer core, then checks that final text (`:33792-33835`); it also exercises the fully checked renderer for each scenario's ordinary configuration (`:33826-33834`). Thus a suffix-match regression or omitted/mismatched spawnable module in either persist entry is rejected.

3. **Closed — nothing else changed in the lookup branch.** `git range-diff f214d18884fecf7089fc09f7b7d6ec2bef309952..d4ac2cfce 3cc8a5786a2163fbee4e52628cec86b9c72b6e10..0f53254e2` maps the reviewed `d4ac2cfce` patch exactly to `0f53254e2`. The requested `0f53254e2..72684e60b` delta is one commit and changes only `kernel/Cargo.toml`, `kernel/src/main.rs`, `kernel/src/test_harness.rs`, and `tools/xtask/src/main.rs`; it contains the scenario, decoy, end-to-end assertion, and expanded renderer/check coverage described above.

## B. Holder-rule THINK, r4

4. **Closed — relay 837 item 2.** The note's inventory is the renderer's input inventory and cites the implementation at §5, “Every staged image, every input” (`docs/THINK-2026-12-07-netdial-holder-rule.md:221-251`). The exact implementation evidence is `LimineInputs` and `render_limine_conf` at `tools/xtask/src/main.rs:30366-30429`, with per-entry checking at `:10288-10311` and the product/scenario input matrix at `:33792-33835`. The persist try entry is included in the per-entry loop.

5. **Closed — relay 837 item 3.** §5's X6 row stages `/modules/x/neo-shell` before `/modules/neo-shell`, explains exact lookup and the kernel's printed suffix answer, and identifies `spawn_exact_lookup` as the separate control (`docs/THINK-2026-12-07-netdial-holder-rule.md:274-280`). The corresponding control stages its decoy first and requires different suffix and exact selections (`tools/xtask/src/main.rs:6612-6621, 10372-10390, 26460-26469`).

The existing prior-art survey remains in §5a (`docs/THINK-2026-12-07-netdial-holder-rule.md:289-312`); this r4 diff changes its framing neither materially nor substantively. I read the source and documentation; I did not run host tests, build, or QEMU.

Removed the relay's throwaway worktree after pushing this RETURN; no other worktree or build output was created.

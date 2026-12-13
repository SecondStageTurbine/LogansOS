<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 705: FB present build-fix addendum

Reviewed `claude/fb-present-irq-window` at `ab8004061c34e6cfa8d9ff331b23b9669698a97a`, one commit past the Relay 702 head `bce8dbc9576685314ce29895afadb057b39851a4`. Relay 702 was already returned at that earlier head, so this addendum checks the new commit and confirms its earlier findings still apply.

## Findings

1. **Only match-arm bracing changed — PASS.** The commit changes only `kernel/src/atrium/buffer.rs`, wrapping the `LongLine::Line` and `LongLine::Capped` arms in blocks and terminating each `serial_println!` invocation with a semicolon (`:843-857`). The match cases, log strings, values, and control flow are unchanged. The `LongLine::Counted` arm is unchanged. No behavior change found.

2. **Desktop compositor kernel build — PASS for kernel compilation.** Ran `cargo xtask neo-test --build-only desktop_pointer_boot`. It built the `desktop_pointer_boot` scenario kernel, including `neoplutarch-kernel` with the scenario's compositor features; compilation finished successfully. The xtask command then exited 1 because `/home/neo/limine` is absent (`xtask: Limine directory /home/neo/limine does not exist. Set $LIMINE_DIR or build the dev container.`). Thus the kernel compile passed, but the command could not complete later image/build setup on this machine.

3. **Relay 702 findings at this head — PASS; no regressions from this commit.** The three reviewed `present_logic`/copy-path commits are ancestors of `ab8004061`; the new commit touches only `note_blit` in `kernel/src/atrium/buffer.rs`. Relay 702's accepted-geometry construction and checked span remain at `kernel/src/drivers/fb/present_logic.rs:27-53,62-82`; the kernel constructs geometry through `Geometry::new` and returns before copying on refusal at `kernel/src/drivers/fb/mod.rs:539-562`. The prior `usize::MAX - 1` rejection and bounded span cases remain covered by `tools/boot-identity-logic-tests/src/lib.rs:152-191`. Relay 702's earlier history-equivalence finding remains unchanged because this commit is strictly a later, separate fix.

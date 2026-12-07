<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 691: OT-127 rebase stack re-check

Branch: `codex/ot127-stack-rebase-jarvis`

Base checked: `d99720b6098683a31692babf64dba9a20a73183e`.

## Results

1. **Range-diff — PASS.** The cleared #184 and #185 commits match (`=`); their added scrim commits are also preserved. The conflict-resolution hunks are limited to `userland/neo-atrium/Cargo.toml` and `userland/neo-atrium/src/lib.rs`. The #186–#188 series matches throughout (`=`). #134's three commits match (`=`); its only code change is the scenario-count adjustment from 61 to 64, matching the rebased table's 64 `desktop(...)` rows at `tools/xtask/src/main.rs:1417`.

2. **Features and modules — PASS.** The five heads retain each feature in stack order: `confirm-glass` at #184; `grants-panel` at #185; `undo-trail = ["workfield", "dep:arthur-view-core"]` at #186; `presence` at #187; and `spring` at #188. The view-core dependency is optional and each feature is opt-in. Each module retains its feature/test cfg; `spring_tests` remains `#[cfg(test)]`. At #188, see `userland/neo-atrium/Cargo.toml:33-49` and `userland/neo-atrium/src/lib.rs:212-249` (corresponding additions are present at the earlier heads).

3. **Confirm and grants scrims — PASS.** At #184, `userland/neo-atrium/src/confirm_panel.rs` is byte-identical to the passed scrim commit `216c7ca1f`; at #185, `userland/neo-atrium/src/grants_panel.rs` is byte-identical to `fd6cff5e1`. Both preserve the every-text-pixel contrast KATs left open in relay 628: `confirm_panel_tests.rs:566` and `grants_panel_tests.rs:674`. Their module registrations are at `userland/neo-atrium/src/lib.rs:220-221` and `228-229` at #185.

## Dispatch availability

`git show origin/main:Plans/DISPATCH-2026-12-07-relay-691-ot127-stack-rebase-jarvis.md` failed because that path is absent from fetched `origin/main`. `git show origin/main:Plans/DISPATCH-2026-12-06-relay-615-i1b-picker-glass.md` returned Relay 615, a different task. This re-check and RETURN follow the requested criteria, branch, and path supplied in the Relay 691 instruction.

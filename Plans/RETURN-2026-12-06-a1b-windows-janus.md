<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 629 — A1b window-set code review

Reviewer: Janus (Codex).
Dispatch: relay 629, queued in `Plans/RELAY-QUEUE.md` (the queue uses the legacy relay-570 dispatch path; that file is unrelated to this code review).
Source: `claude/a1b-windows`, `28a6dd668..4e3131255` (two commits, four files, `userland/neo-atrium` only).
Contract: `docs/THINK-2026-12-06-a1b-n-windows.md` §2.1 as cleared at `f69d2d86f` (relay 626).
RETURN branch: `codex/a1b-windows-janus`, based on `origin/main` `1a61459bf`.

**Verdict: FAIL — one concrete boundary defect.** The operation/state behavior, identity checks, bounded geometry, freeze behavior, and the 20 host KATs otherwise match the cleared contract. The four mutations attributed to Seat J are not reproducible from the supplied branch: no mutation list, runner, or results are present in the two commits, so I cannot confirm that claim.

## Review

1. **FAIL — `open` dimensions can overflow instead of refusing.** `frame_size` uses unchecked additions (`windows.rs:192-193`), and `open` uses the result without a checked fit calculation (`windows.rs:326-327`). Concrete input on a 1920×1080 area: `open(Id { client: 0, generation: 0 }, usize::MAX, 1)`. In a release build the frame width wraps from `usize::MAX + 16` to 15, so the request can be accepted as a tiny frame; `client_rect` then underflows `frame.w - 2 * PAD` (`windows.rs:197-203`). In a debug build the addition panics. Return `NoRoom` for dimensions that cannot be represented or fit.

2. **PASS — operation effects, focus/order, and refusals.** The order is bottom-to-top and focus derives from the top shown window (`windows.rs:243-271`). Open cascades and pushes on top (`:291-341`); raise, minimise, restore and remove implement the table's state/order transitions and damage (`:344-419`); move clamps the entire frame plus glow while preserving order/focus (`:421-454`); Super+Tab selects the bottom shown window only when at least two are shown and the set is not frozen (`:456-467`); hit walks top-down with title/client/border priority (`:469-481`). Frozen and state refusals are applied by the operation guards (`:319-327`, `:347-350`, `:365-369`, `:382-385`, `:424-426`).

3. **PASS — stale and reused generations.** `get` compares the complete generation (`windows.rs:255-260`); all mutating live-window operations use that check, while `remove` performs it directly (`:401-403`). `is_live`, `uncovered`, and `commit_damage` return false/empty for stale IDs (`:262-267`, `:486-508`). The reused-slot KAT covers the old and new IDs (`windows_tests.rs:285-304`, `:478-494`).

4. **PASS — bounded region and damage.** `minus` emits at most four disjoint pieces in above, below, left, right order (`windows.rs:169-181`). `Region` caps at 16 and on overflow replaces its pre-cut pieces with their bounding rectangle (`:127-166`); the fallback is a conservative superset. `Damage` drops contained rectangles, replaces held rectangles contained by a new one, and keeps a release-build union fallback after its two-rect debug bound (`:88-116`). Each table operation adds at most its two light rectangles (`:338-340`, `:357-360`, `:371-377`, `:390-393`, `:404-417`, `:445-449`).

5. **PASS — freeze, thaw, and removal.** Ordinary mutations refuse while frozen; `remove` remains permitted (`windows.rs:281-289`, `:396-418`). Focus is recomputed from the remaining shown stack, with no saved-focus state. The KAT removes the focused client while frozen, checks the next focus and preserved order, then thaws (`windows_tests.rs:314-336`, `:497-520`).

6. **PASS — 20 KATs and hand-computed rectangles.** `windows_tests.rs` contains exactly 20 tests. Spot checks: the first cascade in the 1920×1080 area gives frame `(674,337,656,442)` and light `(660,323,684,470)` (`windows_tests.rs:13-23`, `:56-67`); subtracting `(3,4,2,2)` from `(0,0,10,10)` yields the stated four ordered pieces (`:383-401`); the six-fragment commit case has total area `256000 − 64000 − 284×200 = 135200` (`:433-471`). The full expected arrays follow the declared half-open geometry and fixed cut order.

7. **NOT VERIFIED — Seat J's four mutation runs.** The reviewed commits contain the tests but no mutation names or run log. I did not infer mutation failures from the unmutated passing run.

8. **PASS — feature/build gating.** The module is declared only under `cfg(any(test, feature = "windows"))` (`src/lib.rs:215-218`); the `windows` feature is empty and is not enabled by default (`Cargo.toml:33-35`). On this source revision, `cargo test -p neo-atrium --lib windows::tests` passed all 20 tests, `cargo check -p neo-atrium --lib --no-default-features` passed, and `cargo check -p neo-atrium --lib --features windows` passed. Thus the default non-test feature-off build does not compile the module, while the requested test and explicit feature builds do.

The pure module remains isolated from the desktop runtime: the two commits add the feature declaration and the cfg-gated module/tests only.

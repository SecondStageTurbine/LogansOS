<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 626 — A1b THINK narrow re-check

Reviewer: Janus (Codex).
Dispatch: relay 626, queued in `Plans/RELAY-QUEUE.md` (the queue points at the legacy relay-570 dispatch path; that file is unrelated to this re-check).
Source: `claude/a1b-think`, `67a6e7d1d..f69d2d86f`, `docs/THINK-2026-12-06-a1b-n-windows.md`.
Chain check: `67a6e7d1d`'s THINK is byte-identical to reviewed `6a2a6dc01`; the later document commits are `9508eaf2c` (PM decisions) and `f69d2d86f` (the relay-624 fixes).
RETURN branch: `codex/a1b-think-recheck-janus`, based on `origin/main`.

**Verdict: PASS — all five relay-624 findings are closed.** The fallback is pixel-safe, and §7 specifies oracle coverage for the corrected behavior.

1. **PASS — §2.1 and §4, window-set contract and CP-54 bounds.** Rectangles are half-open and identities include client plus generation. The operation table specifies order/focus changes and refusal cases, including frozen operations, duplicate slots, stale generations, minimised state, and no-room cases. Placement clamps the complete frame and light to the work area; hit priority is title, client, then border. `minus` produces at most four disjoint pieces in a fixed order. `Region` is capped at 16; overflow replaces the pieces before the next cut with their bounding rectangle. CP-54 now bounds the stack walk and cuts separately from output fragment count. §7 item 8 requires oracle cases for boundaries, six-fragment visibility, and overflow; item 1 covers stack refusal.

   **Fallback pixel check:** all pieces being bounded are within the input rect, so their bounding rectangle is also within that input. It may add pixels to the damage region but cannot omit any previously covered pixel. Compose repaints each damaged pixel from the layers, so this can increase work but preserves the resulting pixels. §2.1 states this argument and requires an overflow KAT; §7 item 8 names the region-overflow oracle.

2. **PASS — §2.3, live identity before snapshot/present.** The stored handshake `Id` must pass `windows.is_live(id)` before any snapshot or presentation. For `(5,g)` removed and `(5,g+1)` allocated before an old commit is handled, the old ID is stale: its commit damage is empty, and the snapshot is skipped. The registry identity check remains. §7 item 8 explicitly tests slot reuse, refusal of every old-ID operation, and an empty stale commit.

3. **PASS — §3.1, change and commit bounds.** Window-set changes are at most two separately presented rectangles. The coalescing rule drops a contained rectangle or replaces contained held rectangles. Each change in the table is covered by no more than two light rectangles; title, frost, and client changes lie inside their window's light. Repainting the resulting superset from the scene yields the same pixels. The debug bound and release fallback union preserve that superset property. Commit damage is a separate `Region` bound of 16 rectangles with §2.1's overflow handling, rather than being incorrectly constrained by the two-rectangle change bound. §7 item 4 asks for hand-computed damage oracles for every change.

4. **PASS — §5, removal while frozen.** Removal is the sole set mutation permitted during a trusted view; its damage is discarded because nothing is presented while frozen and close repaints the full screen. Focus derives from the top shown window, so removal leaves the next shown window as focus without a saved-focus copy; order of other windows is preserved. A stale queued commit still fails §2.3's live-ID guard. §7 item 7 covers an end during freeze and checks focus/order after thaw.

5. **PASS — §3.4, rebaseline list.** The PR must list every rebaselined capture's scenario, old hash, new hash, and reason. Changes with the feature off are explicitly failures. §7's final kill-switch leg requires every existing desktop scenario to retain captures and logs with the feature off; the table's feature-on legs enumerate the changed captures/scenarios whose hashes need accounting in the PR.

No open findings among the five requested items.

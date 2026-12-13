<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 727 RETURN: pointer-order re-check

Reviewed `claude/desktop-pointer-order-check` at `78fc473ac` (parent `0dff4df3a`), one commit, `tools/xtask` only. The RAG endpoint was unavailable; direct source inspection and the targeted host tests were used.

1. **CLOSED — exact pairing rejects duplicates and drops.** `forwards_paired` now requires `presses.len() == forwards.len()` and then compares each local coordinate in order (`tools/xtask/src/main.rs:28152-28175`). Thus forwards A, B with presses A, B, B fails, as does a missing press. The host tests cover the duplicate (`tools/xtask/src/main.rs:35671-35676`) and missing press (`35665-35669`). The targeted suite passed 7/7.

2. **CLOSED — the three-forward, three-press account is correct in both scenarios.** The shared guard covers `desktop_pointer_boot` and `desktop_resize_boot` (`tools/xtask/src/main.rs:24840-24844`). The WM sequence has forwards at `24867`, `24873`, and `24875`; the latter is the drag grab's forward. Arthur's sequence has presses at `24889`, `24891`, and `24896`. The pairing check is invoked at `24899-24902`, so the grab's forward is part of the WM sequence and no extra press is permitted.

3. **CLOSED — no unrelated change.** The commit changes only `tools/xtask/src/main.rs`; the parent-to-head diff has no other paths. The other three relay-718 items remain passing: within-process sequences and the enter-refocus assertion (`tools/xtask/src/main.rs:24848-24908`), host coverage (`35651-35682`), and the ordering explanation in the WM/client logging path (`userland/neo-init/src/desktop_session.rs:10131-10134`, `10523-10532`).

**Result:** closed. The former relay-718 partial is resolved.

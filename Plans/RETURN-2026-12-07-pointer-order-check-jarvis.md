<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 718 RETURN: pointer-order check

Reviewed `claude/desktop-pointer-order-check` at `0dff4df3a` (parent `7c3411cd6`), tools/xtask only.

1. **PASS — required lines and within-process order remain.** The WM chain and Arthur chain each retain the lines from the former mixed sequence, in their original per-process order: `tools/xtask/src/main.rs:24848-24898`. The only removed ordering constraints were between the two processes. The other checks, including the enter-refocus assertion, remain (`24899-24906`).

2. **PARTIAL — drops, mismatched coordinates, and differently ordered presses fail; the broad duplicate claim is not fully enforced.** A missing corresponding press fails the count check, a coordinate mismatch fails the zipped comparison, and swapped distinct presses fail that comparison (`tools/xtask/src/main.rs:28156-28170`). A duplicate WM forward with no corresponding extra press also fails the count or pairing check. However, extra Arthur presses are accepted (`28156-28172`): with forwards `A, B` and presses `A, B, B, B`, `forwards_paired` succeeds. The serial sequence also accepts surplus copies because it searches for the required lines as an ordered subsequence (`24878-24898`). Thus I found no real defect the old assertion caught that the new one misses, but the stated requirement that a duplicated press fail is not met; the helper needs an explicit bound/accounting rule for the permitted extra title-band press if duplicates must be rejected.

3. **PASS — host cases are present.** `the_client_line_first_pairs` asserts success for client-first output (`tools/xtask/src/main.rs:35639-35645`), and `swapped_presses_fail` asserts failure for swapped distinct presses (`35667-35671`). The dropped-forward and wrong-coordinate cases are also covered (`35647-35665`). I inspected the test definitions; I did not run the test suite.

4. **PASS — stated cause is correct.** The WM calls `sys_input_pointer_forward` at `userland/neo-init/src/desktop_session.rs:9616`, then calls `log_forward` only after a successful return at `9617-9620`. The `DESKTOP pointer forward ...` line is emitted by `log_forward` at `9974-9983`, so Arthur can log receipt before the WM's post-return line.

**Result:** item 2 is partial due to surplus duplicate Arthur presses being accepted; items 1, 3, and 4 pass. No old assertion weakness/regression was identified.

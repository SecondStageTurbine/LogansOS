<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1064 — narrow fixed-point re-check

Reviewed `claude/ot129-pq-2b-3a`, exactly `4ee8f88ea..b14ef8315`;
fetched tip `b14ef8315fd4984cf61bdd116f27294faec15311` matched.
Scope: `tools/xtask/src/stack_depth.rs` and Seat Q RETURN section 12.7
(`Plans/RETURN-2026-12-23-ot129-2b3a-stack-swap-seat-q.md:1072`).
Source references below are at that tip. Delivery branch
`codex/ot129-2b3a-fixed-point-chad` starts at `origin/main` (`aab8d0e7e`)
and changes only this RETURN.

The three original reproductions are fixed. One narrower, hand-built-input
limit remains in the universal table-coverage claim: a selected slot can be
outside the section containing the named base. No compiler-emitted-kernel
wrong number was demonstrated. This is a report-only tool and gates nothing;
the residual belongs in its printed limits and backlog, not a new kernel gate.

1. **Original item 6 CLOSED; universal superset claim OPEN only for the
   hand-built section-boundary case below.**
   `tools/xtask/src/stack_depth.rs:1791` restricts discovery to functions
   with shapes; `:1797` requires a table step. For each named data address,
   `:1808` chooses its phase modulo four relative to the containing section;
   `:1809` reads every complete word on that grid, including preceding
   words. `:1811` adds the signed word relative to the named base, with
   wrapping address arithmetic; `:1814` retains instruction destinations.
   There is no early stop or guessed selectable index range. Thus every
   complete selected slot **within that section** is covered, even across
   intervening non-target words.

   Independently ran the committed regression at `:5888`: the conditional
   caller with `[-0xfeb, 0x7000, -0xfe9]` now fails on the run-time stack
   move; changing the last word to `-0xfea` is clean. Ran `:5857` and
   `:5866`: a nonlanding word no longer hides later entries, and naming
   `0x402008` finds the preceding slot at `0x402000`, whose `-0xff6`
   displacement lands on `0x401012`. The no-shape control at `:5875` passes.

   **Concrete residual input, independently reproduced:** keep the exact
   whole-check text, sizes and conditional caller of `:5888` unchanged.
   Its jump sets EAX to 2, names base `0x402000`, loads a signed word at
   `base + EAX*4`, adds base and jumps. Split the fixture's data into two
   adjacent allocated, non-executable PROGBITS sections:

   | Section | Address | Size | Signed 32-bit words |
   | --- | --- | --- | --- |
   | A | `0x402000` | 8 | `-0xfeb, 0x7000` |
   | B | `0x402008` | 4 | `-0xfe9` |

   Section B is not separately named by the function. The selected slot
   still computes `0x402000 - 0xfe9 = 0x401017`, the MOV after CLI.
   `:1803` chooses only A, and `:1809` never reads B. Observed report:
   **zero failures, zero unbounded arrivals, stack-left-after-CLI shape
   still held**. With the same bytes in one section, the committed test
   correctly refuses. This is an ELF-reader/checker fixture, not an executed
   kernel or a claim about a malformed control-flow mnemonic.

   The recognized three instructions do not constrain a memory access to
   the ELF section containing its base. Seat section 12.7 at `:1082`
   therefore still overstates “a real entry is one of those slots whatever
   its index.” Compiler jump-table objects ordinarily occupy one section;
   this reproduction deliberately splits one across section headers. I have
   no evidence the pinned compiler emits this layout, and classify the
   demonstrated residual as **hand-built input only**, not a demonstrated
   wrong number for either compiler-produced kernel. This narrow review
   does not prove every future compiler/linker layout.

2. **CLOSED — exact hexadecimal comment-number grammar.**
   `tools/xtask/src/stack_depth.rs:1255` strips exactly one `0x`; `:1257`
   requires a nonempty sequence of ASCII hexadecimal digits before calling
   the general reader. A second prefix, plus, minus, nonhex digit or empty
   suffix cannot reach it. The independently run test at `:5687` refuses
   `# 0x0x2003 <g>`, `# 0x+2003 <g>`, `# 0x-2003 <g>`,
   `# 0x20g3 <g>` and the original malformed controls, while the four
   well-formed controls remain accepted. Seat section 12.7 `:1088` agrees.

3. **CLOSED — revocation reaches a fixed point in either discovery order.**
   `tools/xtask/src/stack_depth.rs:1898` repeats the pass;
   `:1930` permanently revokes a failing shape and records progress;
   `:1958` exits only after an entire pass revokes nothing. A revoked far
   return adds Wild and unread at `:1950` and `:1952`, so `:1918` rejects
   every remaining shape in that function on that or the next pass.
   Termination follows from the finite set of shapes and monotone revocation;
   revoked shapes are skipped, so side effects are not applied twice.
   Independently ran `reviewer_1062_a_later_revocation_reaches_an_earlier_shape`:
   original item 5B and the other discovery order both finish with no held
   shapes and an unread far return; the original also has no CLI exemption.
   Seat section 12.7 `:1090` is accurate.

4. **CLOSED as seat-reported evidence; independent real-image result unverified.**
   Seat RETURN `:1084` reports line-for-line equality, dev 4 shapes and
   product 9; `:1100` reports exit 0 for both. These are Seat Q's measurements.
   I did not locate the matching ELF/report pairs in this worker, rebuild
   the kernels, or independently compare their reports. The source change
   and synthetic passes do not substitute for that comparison. This is a
   validation limitation, not an observed kernel regression.

## Printed limit and backlog disposition

The existing `taken on trust` output at
`tools/xtask/src/stack_depth.rs:3305` describes heuristic table recognition
and in-function targets, but does not state section confinement. The residual
above satisfies those two premises, so it needs an additional printed limit.
Proposed exact addition:

> Jump-table landing coverage assumes the base is an address named by the
> function in loaded, non-executable file-backed data, and every selectable
> 4-byte slot lies wholly in that same ELF section. Cross-section tables
> are not covered.

| Backlog | Class | Follow-up and acceptance check |
| --- | --- | --- |
| OT-129 2b.3 / relay 1064: section-confined table landing scan | Hand-built input; no demonstrated compiler-kernel wrong number | Print the section-confinement limit for this PR. Later cover selected slots outside the base section or refuse unsupported coverage; preserve the two-section input above, the one-section control, and the preceding-slot regression. |

This RETURN records the backlog row and proposed output text. It does **not**
claim that the production report has already been changed: the dispatch
permits only this RETURN file to be committed.

## Validation and decision

Ran the exact tip's standalone checker suite using
`rustc --edition=2024 --test tools/xtask/src/stack_depth.rs`: **69 passed**.
Then compiled and ran one temporary reviewer test for the split-section
whole-report case: **1 passed**, asserting the erroneous acceptance above.
An initial extraction into a shallower scratch directory failed to compile
because its relative module path did not resolve; the successful runs used
an exact-tip detached worktree. No Cargo build/test, kernel build, actual
kernel report run, QEMU, hardware test, clippy, workspace fmt, close-gate or
disk reclaim was performed. Semantic search was unavailable; direct reads
were sufficient for these known files. This is a correction to an existing
host checker, not a new driver, concurrency/SMP feature or third-party import;
no new prior-art survey is required for this delta. Unrelated untracked
content was preserved.

**What remains before the 2b.3 PR:** no demonstrated compiler-emitted-kernel
correctness blocker in this narrow re-check; the hand-built cross-section
case needs the printed limit above, with the backlog row recorded here.
Real-kernel equality/counts/exits remain attributed to Seat Q. The original
three relay-1062 reproductions are closed; do not turn this residual into a
gate for the report-only first PR.

Cleanup: removed the temporary reviewer probe, extracted source and standalone binaries, removed the detached `.relay-1064/review` worktree and pruned its metadata; no Cargo output or build output outside the worker folder was created.

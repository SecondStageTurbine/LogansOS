<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 680 — #178 rebase onto #194 (Jarvis)

**CLOSED / PASS** — all three narrow re-checks. Reviewed
`claude/ot133-arthur-contained` at
`8450e8f4e5a7e5cc5ebd94369eb790def89505b7`, rebased onto main
`942ca3d20`. References below are to the reviewed tip. This follows the
relays 573–575 dispatch's docs-only RETURN procedure, with relay 680's
explicit branch, RETURN path, and narrowed scope.

1. **PASS — 19 commits retained; only two context changes.** Ran exactly:

   ```text
   git range-diff 11bb25eee..1b9cb6700 942ca3d20..8450e8f4e
   ```

   The output has 19 pairs: 17 `=` and precisely two `!`, with no added
   or dropped commit. The changed pairs are `83dacb65f ! 04e95a705`
   (`model_bytes`) and `655adb6dc ! 605d74d1c` (stall probe). In both,
   `_start` / `sys_exit(run())` hunk context becomes the adjacent local
   `sys_exit` / `libneo::sys_exit(code)` context. Independently compared
   every added/deleted line in each pair's zero-context patch: identical
   (46 and 294 lines respectively, across all files). Both sides survived:
   `userland/neo-arthur/src/main.rs:525` has `_start`, `:531` has #194's
   flushing wrapper first, `:541` has the stall module, and `:587` and
   `:620` have the two cfg variants of `model_bytes`.

2. **PASS — all Arthur exits use the local flushing wrapper.**
   `userland/neo-arthur/src/main.rs:531` calls `stage_b_log_flush` at
   `:533` when `arthur-real-brain-boot` is enabled, then calls
   `libneo::sys_exit` at `:534`. Both this wrapper and the flush function
   (`:2300`) are byte-for-byte unchanged from `942ca3d20`.
   All eight call sites resolve to that local function: `_start` (`:526`),
   desktop session (`:752`), compositor (`:777`), IPC exit command
   (`:827`), failed lock probe (`:1979`), console exit command (`:2111`),
   console read failure (`:2169`), and panic (`:6825`). Normal returns
   from `run` also reach it through `_start`. Audited the complete Arthur
   source tree for exit calls/imports and raw syscall/assembly bypasses:
   no import of libneo's `sys_exit`, no other qualified call to it, and
   no direct exit syscall. The sole qualified call is inside the wrapper.
   The existing flush intentionally skips a reentrant panic while the
   log writer holds `busy` (`:2302`); this rebase preserves #194's policy.

3. **PASS — the stall probe does not exit holding a partial log line.**
   `userland/neo-arthur/src/main.rs:547` (`stall::load`) ends its marker
   with `stage_b_log_newline` at `:559`. `stall::at` (`:567`) returns
   before writing when the point does not match; a matching point ends
   its marker with a newline (`:573`) before yielding forever (`:574`).
   There is no exit call in the module. Even the `x` leg destroys the
   surface and enters this same loop (`:1610`–`:1612`); it does not exit.
   The other call sites (`:635`, `:648`, `:1130`, `:1135`, `:1170`,
   `:1619`) all use that same marker completion. Newline reaches the
   assembler through `:2315`; `userland/neo-arthur/src/log_line_logic.rs:35`
   writes and empties the buffer on newline. On ordinary error/return
   exits outside the stall loop, the wrapper flushes any pending bytes
   (`main.rs:2307`; `log_line_logic.rs:44`). The probe enables the buffered
   logging configuration through `userland/neo-arthur/Cargo.toml:102`,
   `:64`, and `:55`.

Validation: direct source/call-site audit, requested range-diff, programmatic
added/deleted-line comparison for the two changed pairs, wrapper/flush
comparison against the new base, and `git diff --check 942ca3d20 8450e8f4e`
(clean). No failing input found within this narrow rebase scope. No build,
QEMU, close-gate, or disk reclaim performed. RAG health at
`http://127.0.0.1:8404/health` refused the connection; used direct Git reads
and exact-symbol searches.

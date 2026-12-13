<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 931 — K1 first-boot fix recheck — Jarvis

**Verdict: checks 4 and 5 CLOSED as narrowly specified; the additional no-remaining-quiet-wait requirement is OPEN.** The reader still converts a negative probe result into polling without a failure diagnostic. This is source review, not boot clearance.

Fetched first and read the standing dispatch, relay-931 queue entry and relay-916 RETURN. Reviewed exactly the single commit `1b8bcdb12..d5000293e` on `claude/k1-dial-socket-lineage`; fetched tip was `d5000293e1c57170a39f37e6c1ed05c79a4edeb8`. All source references below are at that tip. The RETURN branch starts from fetched `origin/main` and changes only this file.

Semantic search health connection failed; used direct file reads and exact-symbol searches.

## 4. Acceptor early-return diagnostics — CLOSED

All four specified failures now call `say` before returning: grant at `userland/neo-worker/src/main.rs:2694` (77), listen at `:2699` (78), send at `:2703` (79), and go at `:2708` (80). Each message names the acceptor and failed operation and ends with a newline. `say` writes the supplied bytes at `:2430`. Checked each condition, including short send, short receive and incorrect go payload. No early return among these four bypasses the diagnostic. The final accept result still goes through `report` at `:2711`; it is outside these four early returns.

## 5. Init seam waits — CLOSED

`wait_receiver_parked` matches a negative raw syscall result at `userland/neo-init/src/main.rs:9447` and immediately returns `seam_failed(..., r, 118)`. `wait_parked` does the same with 119 at `:9644`. Neither reaches its following yield after an error. The shared formatter at `:9458` prints the original signed errno using `errno={errno}`, identifies the operation, and returns the supplied code unchanged. For example, a result of -38 produces `errno=-38` and code 118 or 119, without consuming the polling budget. The outer runner also prints the returned code at `:9005`.

Successful result 1 still returns immediately; pending results still yield. Exhausting the receiver wait retains 112 (`:9452`); exhausting the seam wait retains 89 (`:9649`). Exact-number searches found no other uses of 118 or 119 in neo-init or in the lineage worker module. Scope note: unrelated worker compositor code already uses these numbers at `userland/neo-worker/src/main.rs:1501` and `:1513`; they are unique within these scenarios, not globally reserved process exit codes.

## Additional requirements

- **CLOSED — assertions, wait order and kernel preservation.** The complete diff changes only `userland/neo-init/src/main.rs` and `userland/neo-worker/src/main.rs`: two negative-result branches, their formatter, and four prints. No kernel or harness file changes. Init's WANT_ON/OFF (`:8998`, `:9000`) and exact comparison (`:9316`) are unchanged. Receiver parking still precedes grant and receipt (`:9428`); in-flight parking still precedes revoke and result receive (`:9566`, `:9619`). Retry limits and successful-path yields are unchanged. Error paths intentionally return sooner; diagnostic writes add execution time.
- **CLOSED — expectation compatibility.** Checked the exact summary requirement, eleven seam strings, refusal strings and forbidden timeout/control strings at `tools/xtask/src/main.rs:27290`, `:27299`, `:27323`, `:27529` and `:27533`. None of the five added message formats contains a required or forbidden lineage string or equals either summary. Every new message is newline-terminated and issued with one write, solely on an error path. Successful runs emit none of them; no new write splits the summary or a successful handshake. This is a source-level compatibility result, not a claim of globally atomic concurrent serial output.
- **OPEN — no other unexpected-error-to-quiet-wait path.** `probe` discards a negative raw result as `None` at `userland/neo-worker/src/main.rs:2438`. The reader's `matches!` at `:2664` treats that exactly like a successful probe with no unread byte, then yields at `:2668`. Concrete sequence: T12's grant and dial succeed; the reader's first probe returns a negative error (for example -38). It emits no error line and continues polling. Repeated errors consume all 4096 iterations and return 74 without a diagnostic (`:2670`), never reaching the read seam. Init is meanwhile polling `wait_parked` after `:9566`; if that seam query answers pending normally, it eventually reports its old timeout 89, masking the reader's original errno. Even one transient probe error is silently ignored. This is the remaining probe path identified by relay 916, not introduced by this commit.

The three scenarios share these helpers: on and UP select the same init feature, off selects its control variant (`tools/xtask/src/main.rs:7177`, `:7186`, `:7195`), and both init features select `socket-lineage-peer` (`:11005`). Reviewed both complete lineage modules, including peer query, accept/dial retries, grant receiver, child, reader, writer and acceptor. Ordinary dial/accept retry loops distinguish EAGAIN; peer query propagates probe failure at `userland/neo-worker/src/main.rs:2557`. The reader above does not. Other silent worker setup exits also remain, including reader grant/dial failures (`:2656`) and writer grant/dial failures (`:2723`), which can leave init waiting for a seam until timeout. The narrow acceptor repair does not establish general diagnostic completeness.

Prior-art item: not applicable to this single-commit diagnostic repair; it adds no driver, concurrency algorithm or new feature. No broader K1 design/prior-art closure is claimed or reopened.

Validation: ran fetch, exact-commit source/diff reads, commit-count and changed-file checks, exact-number searches, and `git diff --check 1b8bcdb12 d5000293e` (passed). Did not run builds, tests, QEMU, runtime fault injection or the close gate. Prior relay test/build results are not executions for this relay.

Cleanup: removed nothing; created no throwaway checkout, worktree or build output. Left pre-existing untracked content untouched.

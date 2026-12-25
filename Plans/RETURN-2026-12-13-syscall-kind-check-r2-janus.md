# RETURN 1013 — syscall kind check re-check

Reviewed `backup/syscall-kind-check`, range `eec2e928b..68427b42f` (the one rebased commit). This is a host-side xtask check plus libneo declarations; there is no kernel change in the range.

## Findings

1. **OPEN — the condition name can be satisfied vacuously.** The reviewer’s slot-1-only input is now treated as guarded: `handle_sorts` records `if` and `else` guards (`tools/xtask/src/syscall_closure.rs:2870-2928`), nested `matches!` is collected, and the verdict reports `AcceptedUnder` (`:3183-3225`). The declaration must name an identifier present in the guard (`:2260-2288`), and the tests cover bare, correctly named, and wrong-name declarations (`tools/xtask/src/syscall_kind_tests.rs:650-773`). The fetch broker’s real declaration passes without a condition because `NetDial` is accepted on its main path too (`syscall_kind_tests.rs:775-799`).

   But name membership does not establish that the condition constrains the argument passed to the syscall. For example, if the handler does `if STDOUT_FD == 1 { take(fd, |h| matches!(h, Handle::NetDial { .. })) }`, then `kernel_accepts!(SYS_CLOSE, NetDial, when = STDOUT_FD)` passes even though the branch is independent of `fd` and accepts the kind for any slot. The check confirms spelling, not the argument relationship.

2. **CLOSED — kind-level scope is stated.** The declaration documentation explicitly says this is a kind check, not proof for a particular slot, rights, or runtime state (`userland/libneo/src/lib.rs:782-797`). The emitted finding also labels it as a kind-only check (`tools/xtask/src/syscall_closure.rs:2310-2318`), and the command summary says “by kind only” (`tools/xtask/src/main.rs:10270-10282`).

3. **CLOSED — limits 2–4 each have a test.** Limit 2’s fall-through cases are pinned at `tools/xtask/src/syscall_kind_tests.rs:807-832`; limit 3’s outside-file and too-deep helper cases at `:834-866`; limit 4’s pooled-handler case at `:868-886`.

4. **OPEN — the match-scrutinee scan fix is not guaranteed to make the check only stricter; main result could not be compared.** Continuing the scan after `match` reads nested scrutinee sorts (`tools/xtask/src/syscall_closure.rs:3083-3087`), including the previously skipped `matches!`. Those sorts are pooled with the outer sorts (`:3183-3225`). Thus a scrutinee `matches!(h, Handle::NetDial { .. })` can add an unguarded accepting sort even when the outer result match refuses `NetDial`; with the previous scanner this would be refused, and with the new scanner the pooled verdict can be accepted. This makes the check more permissive for that shape, so “only stricter” is not established.

   Ran `cargo test -p xtask --bin xtask syscall_kind_tests` on `68427b42f`: all 20 targeted tests passed. Ran `cargo run -p xtask -- syscall-closure` on that range: 612 scenarios, 350 program builds, 119 kind declarations, 0 findings, 0 traps, 0 problems, and 0 stale allow-list entries. Current `origin/main` has no `syscall-closure` command; running it there reports `unknown command`, so I could not confirm that cleared result on main.

**The range is not clear for its PR:** item 1’s named condition can pass vacuously, and item 4 is not strictly conservative as stated.

Removed: both temporary review worktrees; no build output was created outside those worktrees.

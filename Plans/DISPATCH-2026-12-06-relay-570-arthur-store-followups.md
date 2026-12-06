<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 570: #177's follow-ups (Arthur's store mint), reviewed before the PR opens (Janus, GPT-6.1-Sol, high)

MODEL: GPT-6.1-Sol, EFFORT: high. A capability check in the syscall path (who may mint Arthur's store), plus userland.

BRANCH: `codex/arthur-store-followups-janus` (`git fetch origin && git checkout -B codex/arthur-store-followups-janus origin/main`).
RETURN: `Plans/RETURN-2026-12-06-arthur-store-followups-janus.md`.

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md`, then
`git fetch origin claude/arthur-store-followups && git diff 0e026c3c4 a9ff6420ce473cd923df0aee9775f89fbf87d1d2`.
Seat J's branch, 16 files, +404/-26, on main `0e026c3c4`. #177 (Arthur's private store) landed as `8808de16b`; these
are the follow-ups its reviews asked for. RAG: `http://127.0.0.1:8404/health`; if it's down, note it.

Answer pass/fail with `file:line`; a concrete input for any fail.

1. `arthur_store_mintable_for` in `syscall.rs` admits exactly the modules it should ("arthur", plus "worker" only
   under the gate feature), reads the module identity from a source the caller can't forge, and runs before anything
   is minted.
2. Every Arthur spawn goes through the one mint helper, including the desktop session's no-memory fallback and
   `arthur_compositor`'s three; no path mints directly.
3. The FAT32 ASCII-match narrowing: the host KAT pins the real behaviour, and the docs no longer claim a one-fold
   match the code doesn't do.
4. A console Arthur with no store runs and says so (scenario `arthur_store_console`), and `desktop_arthur_store`
   fails unless the store is bound.
5. The mutation leg really fails (exit 214) when the module check is removed.
6. No test weakened; with the feature off nothing new is compiled into the kernel.

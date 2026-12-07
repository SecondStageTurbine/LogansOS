# RETURN — relay 815: by-kind refusals re-check

Reviewed `origin/backup/by-kind-refusals` at `d8602104e`, range `e29881b8e..d8602104e` (the one named commit); I did not substitute the branch tip. Source review only: no build, test, mutation run, CI, or QEMU run. The seat reports that the ignored-result mutation fails the xtask pin; I confirmed the source assertion that enforces this, but did not run that mutation.

## Checklist

1. **CLOSED — the syscall result-use pin now rejects an ignored result.** Both syscall bodies use `if let Err(e) = grant_source_check(&source) { channel.fail_recv_grant(side); return e; }`: `kernel/src/arch/x86_64/syscall.rs:6997-7010` (`sys_try_grant_impl`) and `:9413-9430` (`sys_grant_impl`). The helper retains the GRANT check and returns `Err(EPERM)` on `process::refused_by_kind(source)`: `syscall.rs:10320-10333`. The xtask assertion requires the exact fail-receiver/return-errno guard for each body and separately checks the helper’s EPERM branch: `tools/xtask/src/main.rs:35305-35332`. A path that merely calls the helper and discards its result cannot match the required guard. Thus the earlier relay-796 item-5 gap is closed.

2. **CLOSED — the `complete_grant` behavior change is stated and pinned.** The code comment states that a direct kernel call with a GRANT-bearing root Installer, which used to install, is now refused, and describes the callers: `kernel/src/sched/process.rs:4270-4277`. The production callers are the four channel handoff branches in `kernel/src/ipc/mod.rs:394-400,453-459,509-515,572-578`; they complete grants submitted through the donor-side syscalls, which now refuse the by-kind source first. The other direct kernel caller is the `cap_graph_revoke` test helper at `process.rs:4029`; its test rights are only `USE | DERIVE` at `process.rs:4019-4021`, so it does not make the GRANT-bearing Installer call in question. The scenario pins the behavior: it creates a GRANT-bearing root Installer copy at `kernel/src/test_harness.rs:1165-1174`, runs it through `complete_grant_installs` and requires refusal at `:1185-1198`; the helper checks the returned `GrantorMissingGrant` and unchanged recipient handle count at `:1211-1246`. The GRANT-bearing NetDial control must install at `:1200-1208`.

3. **PASS — prior item 1 stands.** The shared refusal list retains every old per-path refusal and adds the missing ones; see relay 796 RETURN, `Plans/RETURN-2026-12-07-by-kind-refusals-jarvis.md:7` (reviewed source locations `kernel/src/sched/process.rs:4208-4220`).

4. **PASS — prior item 2 stands.** Installer-to-shell remains the only spawn exception, and it is spawn-only; see relay 796 RETURN, `Plans/RETURN-2026-12-07-by-kind-refusals-jarvis.md:9` (`kernel/src/arch/x86_64/syscall.rs:2143-2155,10316-10324`).

5. **PASS — prior item 4 stands.** The decision remains inside the existing CAP_GRAPH section without a new allocation or lock drop; see relay 796 RETURN, `Plans/RETURN-2026-12-07-by-kind-refusals-jarvis.md:13` (`kernel/src/sched/process.rs:4241-4253,4267-4268`).

6. **PASS — prior item 6 stands by cfg/source inspection, not build verification.** Feature-gated variants and match arms remain paired; see relay 796 RETURN, `Plans/RETURN-2026-12-07-by-kind-refusals-jarvis.md:15` (`kernel/src/sched/process.rs:4210-4219`; `syscall.rs:10316-10324`).

7. **PASS — prior item 7 stands.** The one-commit diff contains only the shared grant-source check, its syscall call sites, the complete-grant comment, and the xtask pin; see `git show --stat d8602104e` and relay 796 RETURN, `Plans/RETURN-2026-12-07-by-kind-refusals-jarvis.md:19`.

Cleanup: no throwaway checkout/worktree or build output was created, so nothing was removed; the pre-existing untracked `<a path under the user profile, redacted by the PM>` was left untouched.

# RETURN 882 — T0c parts 3a and 3b

Reviewed the exact range `9887d4e57..78d65f1ac` (`ebb0d579b` 3a, `78d65f1ac` 3b) on `claude/ot128-t0c-hardware-facts`, against design `edcce124f`. The branch had advanced after the named commit; I reviewed the named range only. I did not review the kernel work below the range.

## Review

1. **PASS — session-start transaction.** `userland/neo-init/src/desktop_session.rs:1365-1370` loads settings before calling `tier::at_session_start`; `userland/neo-init/src/desktop_session/tier.rs:74-92` reads machine-report v2, reads stored facts/run/notice, calls the pure `facts::boot`, applies the result and calls `commit_tier` once. On v2 refusal it logs and returns before reading or writing settings (`tier.rs:75-80`). The commit writes the alternate record and only selects it after read-back (`userland/neo-init/src/desktop_session/settings.rs:387-407`); record checksum/decode and two-copy selection mean a cut selects the old valid record or the complete new record, never a partial transaction (`userland/settings-core/src/lib.rs:518-565,590-627`).

2. **PASS — answer and acknowledgment writes.** A stray answer exits before `commit_tier` (`userland/neo-init/src/desktop_session/tier.rs:137-149`); a valid answer applies its transaction and commits once (`tier.rs:150-161`). Acknowledgment exits if no notice is pending; otherwise it applies the cleared notice and commits once (`tier.rs:164-172`).

3. **PASS — load check remains unapplied.** `may_run` checks the frozen feature mask (`userland/neo-init/src/desktop_session/tier.rs:175-179`); no caller of `tier::may_run` exists in the reviewed range. The module says the choice is Q-only and the check is for a later larger build (`tier.rs:11-12`). This is an unused check and does not apply a model choice.

4. **FAIL — packed-field unpacking accepts malformed values.** The known-answer test uses hand-written constants independent of the packers (`userland/tier-core/src/tests_facts.rs:319-336`), and settings-record decoding rejects invalid `TierChoice` values (`userland/settings-core/src/lib.rs:254-256,558-560`). But the tier packed-field unpackers do not reject semantically out-of-range fields: `facts_from_keys` accepts `FactsCpus=0x0000_0001` as `A=1, admitted_max=0` (`userland/tier-core/src/facts.rs:333-342`), although a running boot necessarily admits at least its boot CPU. Likewise, `notice_from_keys` masks unsupported notice bits instead of rejecting them (`facts.rs:352-366`).

5. **FAIL — failed write can leave WM cache stale versus disk.** Concrete sequence: start with a valid old record; write the complete alternate record; `sys_fsync` reports failure. `userland/neo-init/src/desktop_session/login.rs:262-276` returns false after writing and truncating, and `settings.rs:387-397` then short-circuits `written && resync(next)`, so the landed record is not selected into the cache. The existing `setup-tz-fsync-fail-test` models this “bytes land but write reports failure” case (`settings.rs:52-57,65-75`); with tier keys in `TIER`, `current()` continues returning the old tier values (`settings.rs:157-168`), while the next boot can select the new record. The failed-write path therefore does not guarantee cache/store agreement.

6. **PASS — two-boot scenario assertions.** `tools/xtask/src/login_scenarios.rs:2878-2925` requires boot 1's first class, `first=1`, `write=one`, the generation-2 facts record between generation 1 and the setup menu, all reported CPUs admitted, and exactly four total setup/facts writes. It requires boot 2's generation 4 and complete class, compares reported/admitted/features against boot 1, requires no-write fields, and checks absence of successful writes, write attempts, resync and migration (`login_scenarios.rs:2927-2971`). The absence helper reads the serial log and fails on any matching needle (`login_scenarios.rs:830-845`). Removing the start/read/write behavior, persistence, or any checked second-boot invariant causes an assertion failure. I did not boot this scenario.

7. **PASS — v2 refusal control is test-gated.** `kernel/src/arch/x86_64/syscall.rs:8991-8995` returns `EINVAL` for the 56-byte record only under `neo-test-machine-report-v1-control`; `kernel/Cargo.toml:2059-2063` documents it as an explicit extra test feature. The scenario turns boot 1's `TIER unavailable` into a failure naming the refused v2 record (`tools/xtask/src/login_scenarios.rs:2879-2885`). The feature is absent from shipped feature configurations in the reviewed tree. The control was not booted.

8. **FAIL — main confirms the lint noise, but CI does not lint this configuration.** On `origin/main`, `cargo clippy -Zjson-target-spec --manifest-path <main-worktree>/kernel/Cargo.toml --features neo-test-login-two-boot -- -D warnings` reports the dead-code errors (136 errors, plus an unused-import error), confirming they predate this change. CI's neo-test clippy step explicitly allows dead code and uses `neo-test,neo-test-arthur-agentic-actions` (`.github/workflows/ci.yml:1202-1207`); the feature-gated matrix also uses `-A dead_code` and has no login two-boot or tier-facts entry (`ci.yml:1611-1645`). Thus CI does not lint the scenario configuration with dead-code warnings enabled.

9. **PASS — tier keys are WM-only.** `settings-core` marks `TierChoice` and all eight facts/run/notice keys client-unwritable (`userland/settings-core/src/lib.rs:279-290`); the client request path refuses non-writable keys (`userland/neo-init/src/desktop_session/settings.rs:589-593`).

10. **PASS — no unrelated changes or weakened checks found.** The range changes the tier WM logic and settings cache, its facts packing tests, and the test scenario/control wiring. `git diff --check 9887d4e57..78d65f1ac` is clean. I found no weakening of existing production behavior in the reviewed diff.

## What I ran

- Ran the requested main-branch clippy baseline for `neo-test-login-two-boot`; it fails with the pre-existing dead-code diagnostics described in item 8.
- Did not run the two-boot scenario, the refusal control, QEMU or a firmware boot. The pinned OVMF image needed by these scenarios was unavailable, so their behavior is assessed from the code and assertions only.
- Semantic-search health endpoint was unavailable; I used direct reads of the named commits and files.

Removed the temporary main worktree and its build output; left pre-existing untracked content untouched.

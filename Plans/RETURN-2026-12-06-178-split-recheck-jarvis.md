<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 675: #178 scenario split re-check (Jarvis)

**PASS — all five requested checks.** Reviewed
`claude/ot133-arthur-contained` at
`1b9cb6700c02a21262694245dc72d81b3dfda219`, split commit
`0f425d254..1b9cb6700`, rebased on `11bb25eee8d760da5fe30d31c1a2cb80baea8593`.
All source file:line references below are at `1b9cb6700`.

Read the dispatch with the requested fetch/show command:
`origin/main:Plans/DISPATCH-2026-12-06-relays-573-575-actionlog-ot133.md`.
Relay 675 supplies this follow-up's scope, RETURN path, and branch:
`codex/178-split-recheck-jarvis`. Docs-only RETURN; reviewed the implementation
in a detached worktree at the exact target. RAG health on `127.0.0.1:8404`
returned connection refused; used direct Git/source reads.

1. **PASS — every failure leg and per-leg check preserved, partitioned once.**
   `tools/xtask/src/login_scenarios.rs:1583` contains the six original
   `(point, code, locks)` entries `h/5/true`, `c/50/true`, `g/21/true`,
   `m/21/true`, `d/23/true`, `l/82/true`.
   `login_scenarios.rs:1591` contains the remaining seven: `r/94/true`,
   four `r/94/false`, `y/33/true`, `x/30/true`. Concatenating these tables
   exactly reproduces the old ordered 13-entry table, including all five
   distinct mailbox rounds. The shared oracle body at
   `login_scenarios.rs:1606` is byte-identical to the parent's: plan round
   and successful write, selected stall point, actual stall, lock and prompt
   when required, exact contained failure code, two-row notice, and successful
   unlock when required. The ordered `require_serial_sequence` remains at
   `login_scenarios.rs:1637`.

   Compared both input scripts mechanically to the parent's script:
   `login_scenarios.rs:1475` keeps the original h-through-l steps and appends
   the original healthy/final-lock steps; `login_scenarios.rs:1519` adds the
   login prelude and keeps the original r-through-healthy suffix, replacing
   only the first launch trigger with `LOGIN session started view=home`.
   Every old failure's input actions remain. Each scenario now checks its own
   healthy Arthur and final lock/unlock/completion (`login_scenarios.rs:1625`).
   The WM selects `hcgmdl` or `rrrrryx`, with a zero-initialized round counter
   (`userland/neo-init/src/desktop_session.rs:3773`, `:3778`, `:3780`);
   oracle enumeration restarts at zero (`login_scenarios.rs:1605`) and the
   healthy round is 6 or 7 (`:1627`). Unlock thresholds are exactly six locked
   failures plus healthy = 7, and three locked failures plus healthy = 4
   (`userland/neo-init/src/desktop_session/lock.rs:748`, `:753`).

2. **PASS — F4's five-failure LaunchCap-leak proof still holds in one session.**
   The mailbox script logs in once (`login_scenarios.rs:1520`), launches the
   first r (`:1525`), and launches four more through successive failure-94
   triggers (`:1531`). The runner makes one `boot1` call for the entire script
   (`:1567`); no reboot or second login separates the five failures. The oracle
   requires rounds 0–4 all reach contained code 94 (`:1592`, `:1619`).
   The broker is initialized once for the WM session
   (`desktop_session.rs:1345`), has four slots
   (`userland/libneo/src/atrium_launch.rs:89`), and refuses mint when full
   (`atrium_launch.rs:190`). With a slot leaked per mailbox failure, the fifth
   launch cannot reach its required mailbox failure 94. Actual failure cleanup
   still revokes the slot and closes both LaunchCap endpoints
   (`desktop_session.rs:2661`). Splitting before the first r leaves this
   counterfactual intact.

3. **PASS — control remains on the first scenario and fails at d for blocking K.**
   The control association remains documented with the first scenario
   (`tools/xtask/src/main.rs:4874`); its WM build arm enables
   `arthur-stall-test` and `arthur-contained-control`, without the mailbox
   feature (`main.rs:10059`). Its feature dependency is still
   `arthur-contained-control = ["arthur-stall-test"]`
   (`userland/neo-init/Cargo.toml:391`), so it selects `hcgmdl` and seven
   unlocks. Handshake containment stays enabled
   (`desktop_session.rs:2457`), while the control specifically selects the
   blocking handoff discard (`:2559`): `sys_send(session, &k_msg)` at `:2564`.
   Arthur stalls at d before receiving K
   (`userland/neo-arthur/src/main.rs:1126`, `:1130`). Super+L therefore cannot
   produce the required lock prompt at this leg
   (`login_scenarios.rs:1502`, `:1614`); the control times out rather than
   satisfying the oracle. Earlier h/c/g/m legs retain their contained paths.

   Relay 606's sized-G pairing closure also survives: the control and both
   scenario Arthur builds share the `arthur-stall-probe` arm
   (`main.rs:10636`), whose dependency enables `arthur-ready-size`
   (`userland/neo-arthur/Cargo.toml:102`); each corresponding WM reaches
   `arthur-contained` through `arthur-stall-test`
   (`userland/neo-init/Cargo.toml:387`). The actual build/feature-graph
   regression test passes, including the new mailbox name. Thus the control
   remains a handoff discriminator, with no newly introduced sized-G mismatch.

4. **PASS — registration, shard coverage, full CI tier, and budgets.**
   Both nonignored registrations pair the right kernel and WM features
   (`main.rs:4876`, `:4887`); the mailbox WM arm is at `main.rs:10050`.
   The login dispatcher recognizes both (`login_scenarios.rs:104`, `:903`).
   Both kernel features have identical dependency lists
   (`kernel/Cargo.toml:1313`, `:1315`), and each has its own SCENARIO string
   (`kernel/src/test_harness.rs:580`, `:582`). Both timeouts remain 600 seconds
   (`main.rs:3311`).

   Ran `cargo run -p xtask -- shard-coverage 4` and `... shard-coverage 8`
   at the target: both PASS, 578 scenarios, complete and pairwise disjoint.
   At four shards, the first scenario is in 4/4 and mailbox in 1/4; at eight,
   first is in 4/8 and mailbox in 3/8, each exactly once. The default/full suite
   includes both nonignored entries (`main.rs:14584`); CI executes that suite
   with `--shard "$SHARD/8"` (`.github/workflows/ci.yml:658`, `:660`).
   Full-tier selection and subsequent partitioning are at `main.rs:13480`.
   These are full-tier scenarios, outside the quick tier's 35-second cost rule
   (`main.rs:14729`). `no_tier_is_the_full_tier` passes.

5. **PASS — rebase changes none of #178's earlier 18 commits.**
   Ran exactly:

   ```text
   git range-diff 0edce3809..7cf65695e 11bb25eee..1b9cb6700~1
   ```

   All 18 entries are `=`, none changed, added, or dropped. The first is
   `6b300d5f5 = 596c15841`; the last is `7cf65695e = 0f425d254`.
   The merge base of the reviewed head and `11bb25eee` is `11bb25eee`.
   Thus the pre-split scenario/oracle (`login_scenarios.rs:1475`, `:1606`)
   and the underlying containment/control (`desktop_session.rs:2550`) retain
   their earlier patches; the only subsequent commit is this seven-file split.

Validation: source/diff review; mechanical script/table/oracle comparisons;
exact requested range-diff; clean `git diff --check 1b9cb6700~1 1b9cb6700`;
both shard-coverage commands; focused xtask tests
`every_sized_g_arthur_pairs_with_a_contained_wm` and
`no_tier_is_the_full_tier` (one pass each). No failing input found in scope.
No VM scenario/control execution, close-gate run, or disk reclaim performed.
The reported 148.9/178.7-second local runs and CI timing improvement were
not independently reproduced; this PASS covers preservation and wiring.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: scenario syscall-closure review (relay 942)

Reviewed `backup/scenario-syscall-closure` at `33d0bdbfa` (the requested range `d490d8da7..33d0bdbfa`), including the NOTE's “As built” section. The review found one kernel-side false negative; details are item 1 below.

## 1. Kernel side — FAIL

The scenario kernel feature list is shared with the harness: `scenario_kernel_features` supplies the same `neo-test`, scenario feature, and either defaults or FXSAVE replacement list consumed by `build_test_kernel` and `syscall_closure_scenarios` (`tools/xtask/src/main.rs:10117-10120,10211-10225`). The closure resolves declared kernel features recursively; scenario defaults are explicitly added, and default-disabled FXSAVE builds use the replacement list (`tools/xtask/src/syscall_closure.rs:1727-1738`; `tools/xtask/src/main.rs:10104-10120`). Constants and dispatch arms carry/evaluate their `#[cfg]`; unknown arm shapes, bindings, missing constants, and catch-all pattern traps fail loudly (`tools/xtask/src/syscall_closure.rs:1600-1717,1743-1765`).

Fail: refusal detection only recognizes the exact token form `SYS_X => ENOSYS,` (`tools/xtask/src/syscall_closure.rs:1688-1695`). A valid arm `SYS_B => { ENOSYS },` has a body that only answers “no such syscall,” but is marked as a handler and inserted into K (`tools/xtask/src/syscall_closure.rs:1750-1756`). Concrete counterexample: with `SYS_B` compiled and that arm present, plus a user program calling `sys_b()`, the checker treats B as compiled and reports no missing syscall. The test covers only the bare form (`tools/xtask/src/syscall_closure_tests.rs:318-328`).

## 2. Feature-list refactor — PASS

`scenario_kernel_features` preserves the original build list and default-feature boolean; `build_test_kernel` consumes both, with `fxsave_kernel` reconstructed as `!default_features` (`tools/xtask/src/main.rs:10211-10225`). `user_feature_plan` retains the original match arms and post-processing; it only converts the four `Vec<&str>` lists to owned strings, while `build_user_with_feature` converts them back to the same string slices (`tools/xtask/src/main.rs:10707-10721,10721-10728,11615-11633`). Comparing the pre/post diff shows the feature match and the FXSAVE decision unchanged. This means examples such as `None`, `mount-authority-test`, `desktop-with-model`, and the login feature cases yield the same lists; the committed parity test additionally checks all four programs for `mount_authority` and its kernel list (`tools/xtask/src/syscall_closure_tests.rs:644-677`).

## 3. User-side over-approximation — PASS within stated limits

The scanner applies `#[cfg]` to modules/items/statements/arms and models the supported `if cfg!(...)` branch shapes (`tools/xtask/src/syscall_closure.rs:475-620`); cross-crate feature resolution follows path dependencies, defaults, optional dependencies and feature links (`tools/xtask/src/syscall_closure.rs:620-770`). Trait methods are rooted by their implementing type; method/function names are intentionally matched by name (`tools/xtask/src/syscall_closure.rs:890-1050`). Raw entry points accept a literal number or a `SYS_*` name and report unreadable numbers as problems (`tools/xtask/src/syscall_closure.rs:1408-1514`). Tests cover cfg attributes, `cfg!`, cross-crate features, trait methods, literal raw calls, and dynamic raw numbers (`tools/xtask/src/syscall_closure_tests.rs:215-348,519-592`).

The NOTE's stated limits are: name-matched methods (including a missed method in an unseen library module reached only through a handed value), function pointers stored in library statics, registry crates assumed syscall-free, only the four always-built programs (`neo-init`, `neo-worker`, `neo-shell`, `neo-arthur`), skipped `phase3_aarch64_virtio_barrier_lane`, and unmodelled `NEO_TEST_EXTRA_FEATURES`/bare-metal extras (`Plans/NOTE-2026-12-13-scenario-syscall-closure-check.md:180-189`). Another possible missed call is a syscall introduced only by expanding a userland macro invocation: this source scanner does not expand declarative/procedural macros. The raw-call and parse-error paths otherwise fail instead of silently accepting an unknown number or cfg predicate (`tools/xtask/src/syscall_closure.rs:555-560,1465-1514`).

## 4. K1 known answer — PASS

Reproduced by applying the checker to a disposable checkout of `1240b32ca`: exactly five findings, comprising `SYS_HANDLE_INFO` and `SYS_SCHED_YIELD` for init and worker, plus `SYS_TRY_RECV` for worker; each covers `net_socket_lineage`, `net_socket_lineage_up`, and `net_socket_lineage_off`. Replacing only `kernel/src/arch/x86_64/syscall.rs` with the version at `d124e2ce3` yields zero findings. This agrees with the NOTE's stated three syscall names / five program-syscall findings (`Plans/NOTE-2026-12-13-scenario-syscall-closure-check.md:191-194`).

## 5. Allow-list — PASS, source confirms all entries

All entries have a reason; stale matches fail and are tested (`tools/xtask/src/syscall_closure.rs:1786-1838,1996-2013`; `tools/xtask/src/syscall_closure_tests.rs:395-405`). The `when` predicate excludes a feature-enabled build from coverage, with a regression test proving the enabled build still reports (`tools/xtask/src/syscall_closure.rs:1853-1865`; `tools/xtask/src/syscall_closure_tests.rs:375-393`).

All 24 non-defect entries are deliberate probes as described in `tools/xtask/data/syscall-probes.tsv:19-42`: `SYS_STDIO_INFO` and `SYS_SPAWN_STDIO` (shell stdio fallback/selection); `SYS_FILE_REPLACE` (record-guard fallback); `SYS_INPUT_POINTER_CLAIM`, `SYS_INPUT_POINTER_FORWARD`, `SYS_INPUT_SAK_TAKE` (ADR-074 pointer/SAK ENOSYS behavior); all four `SYS_TRY_*` entries (feature-gated bounded/served links, protected by `when`); `SYS_NET_IF_STATUS` (net-off page); literal `SYS_0x1c2` (mount-authority ENOSYS sweep); and each of `SYS_SOCKET_CREATE`, `SYS_SOCKET_BIND`, `SYS_SOCKET_SENDTO`, `SYS_SOCKET_RECVFROM`, `SYS_NET_CONNECT_TCP`, `SYS_NET_RESOLVE` for both `phase4_https_fetch` and `net_dial_public_only` (raw-socket ENOSYS controls). The scenarios and corresponding source assertions support those reasons (`tools/xtask/src/main.rs:7197,7225,8711,8936`; `userland/libneo/src/lib.rs:3258-3292,3336-3508`; `userland/neo-init/src/desktop_session/setup.rs:24`; `userland/neo-init/src/main.rs:8711-8815`).

The six `KNOWN DEFECT` entries are confirmed by source:

- `desktop_apps_reuse_boot` / worker `SYS_FUTEX_WAIT`: `probe_app` calls `idle_ns(2_000_000_000)` to park (`userland/neo-worker/src/probe_app.rs:316,363`); the defect reason is consistent with the absent `browser-runtime` scenario kernel.
- `mount_authority` / init `SYS_HANDLE_INFO`: `live_handles()` counts `sys_handle_info` results, and its before/after comparison can never detect a created handle when the syscall is absent (`userland/neo-init/src/main.rs:10288-10314`).
- `exit_codes_bounded` / init `SYS_SCHED_YIELD`: both `exited` and `reaped` loop between inspect polls with yield (`userland/neo-init/src/main.rs:10134-10159`).
- `exit_codes_bounded` / worker `SYS_SCHED_YIELD`: the worker's `exited` wait uses the same yield-between-inspects behavior (`userland/neo-worker/src/main.rs:2770-2782`, especially the yield at 2777).
- `kill_ready_in_kernel` / worker `SYS_SCHED_YIELD`: it yields 200 times before sending, then yields in a loop (`userland/neo-worker/src/main.rs:2683-2700`).
- `login_arthur_*` / Arthur `SYS_STAT_AT`: Arthur's size-report feature stats the model and falls back to the unsized READY on error (`userland/neo-arthur/src/main.rs:595-608,650-660`); `login_arthur_permission`, `login_arthur_contained`, and `login_arthur_contained_mailbox` are the three matched scenarios (`tools/xtask/src/main.rs:3778-3786`; `tools/xtask/data/syscall-probes.tsv:48`).

## 6. Mutation controls — PASS

The kernel-parser mutation test rejects all five concrete mutations: `other =>` binding the syscall number, a missing `SYS_MISSING` constant, numeric pattern `1 =>`, removing the `_` arm, and defining `SYS_A` twice (`tools/xtask/src/syscall_closure_tests.rs:470-503`). The configured-out constant/arm trap has a separate fixture (`tools/xtask/src/syscall_closure_tests.rs:444-468`). Each mutation is asserted to produce a parser error or trap, rather than a passing report.

## 7. Cost and gate — PASS with timing note

The focused syscall-closure tests passed 22/22; the full xtask suite passed 306, failed 0, ignored 1. The whole-scenario test took 48.77 s on this run, versus the NOTE's ~35 s estimate; that is still an acceptable host-only cost. The current-main check passed at 612 scenarios / 342 program builds, with zero findings, traps, parser problems, or stale entries (the six defect entries remain visible as documented allow-list use). `cargo xtask syscall-closure` is dispatched explicitly (`tools/xtask/src/main.rs:9195`), and the same check is in the xtask test suite; CI runs `cargo test --workspace --exclude neoplutarch-kernel` (`.github/workflows/ci.yml:1072`), so it cannot be skipped silently in the normal host-test job.

Commands/results: `cargo test --manifest-path tools/xtask/Cargo.toml syscall_closure_tests -- --nocapture` — 22 passed; `cargo test --manifest-path tools/xtask/Cargo.toml` — 306 passed, 1 ignored; current-main overlaid `cargo run --manifest-path tools/xtask/Cargo.toml -- syscall-closure` — clean; K1 before/fix reproductions as above. No kernel/userland build or QEMU run was performed. The semantic-search health endpoint was unavailable; the named files were read directly.

Temporary worktrees and their build outputs were removed after the RETURN push; the original worker folder and its pre-existing untracked item were left alone.

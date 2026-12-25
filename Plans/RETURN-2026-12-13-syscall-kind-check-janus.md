# RETURN: syscall handle-kind check review

Reviewed `backup/syscall-kind-check` commit `55151d9c1` against parent `742093481`, as dispatched. The RETURN branch started at `origin/main` (`f2d86b801`).

## 1. Soundness and the four listed limits — FAIL (one blocking limitation)

I found no additional false-accept class beyond the four in section 7 of the design note. The four are present in the implementation:

- A kind accepted only on a side path is pooled with other sorts: `tools/xtask/src/syscall_closure.rs:3071-3085`. This is serious enough to block a general claim that the check proves the actual invocation will accept the handle. Concrete input: a handler has `if fd == 1 { matches!(h, Handle::NetDial { .. }) }` and then a main match whose `other` arm returns `false`; for `fd == 2`, the kernel refuses `NetDial`, while the check sees the `matches!` list and returns `Accepted`. The side-path shape is present in the close fixture at `tools/xtask/src/fixtures/sys_close_k1_before.rs.txt:48-54`. The current fetch-broker pair is not this failing input: its dial capability is closed through the slot-1 path.
- A fall-through with logic other than a recognized refusal or a followed helper is counted as accepting unnamed kinds: `tools/xtask/src/syscall_closure.rs:3140-3149`. For example, `other => if has_rights(other) { true } else { EBADF }` can refuse an unnamed kind but is treated as accepted.
- A handler can hide a refusal outside `syscall.rs` or beyond the two helper levels: the scan starts from calls resolved in `syscall.rs` at `tools/xtask/src/syscall_closure.rs:3155-3178`, and follows at most two helper levels at `:3120-3138`.
- Multiple functions called by one dispatch arm have their sorts pooled; any accepting sort wins at `tools/xtask/src/syscall_closure.rs:3161-3178` and `:3083-3085`, even if a different handler refuses the kind.

These are the four documented limits, not newly found cases. The first is block-worthy if the check is presented as a proof for arbitrary syscall arguments. It should remain explicitly scoped as a kind-level check; it does not establish acceptance for a particular slot, rights set, or runtime state.

## 2. Known answer — PASS

At `d5000293e`, the fixture reader reports `SYS_CLOSE(NetDial)` refused in `neo-test-net-socket-lineage` and `neo-test-net-socket-lineage-off`, and accepted in `neo-test-fetch-broker`; at `787b1d2d0`, it accepts all three. `tools/xtask/src/syscall_kind_tests.rs:74-102` checks these answers. The fixture functions match the real `kernel/src/arch/x86_64/syscall.rs` function ranges at both commits byte for byte. The in-tree scenario fixture reports one finding naming both lineage scenarios before the fix, and none after (`tools/xtask/src/syscall_kind_tests.rs:394-431`).

## 3. `cannot tell` and staleness — PASS

`CannotTell` is converted to a check problem, not a finding that passes, at `tools/xtask/src/syscall_closure.rs:2264-2297`; the test asserts no clean result and no accepted/refused finding at `tools/xtask/src/syscall_kind_tests.rs:523-542`.

Each of the three stale cases fails: a declaration for a syscall the program cannot call (`tools/xtask/src/syscall_closure.rs:2187-2199`), a kind absent from the kernel `Handle` enum (`:2200-2204`), and an in-program declaration reached by no scenario (`:2300-2374`). The corresponding tests are at `tools/xtask/src/syscall_kind_tests.rs:466-521`.

## 4. Configured-out match-arm scanner fix — PASS

`extent` now continues through `|`, `if`, and `=>` after a struct-pattern brace, so `#[cfg]` removes the whole arm including its body: `tools/xtask/src/syscall_closure.rs:443-455`, applied at `:606-608`. This only removes tokens that belong to a configured-out arm; it cannot add calls to the syscall-closure scan. I ran `cargo xtask syscall-closure` at both `742093481` and `55151d9c1`: both report 610 scenarios, 350 program builds, 0 findings, 0 traps, 0 problems, 0 stale entries, and 1,530 allowed calls. Thus the cleared closure result on main is unchanged.

## 5. Declaration tokens — PASS

The scanner masks declaration tokens before collecting user syscall references (`tools/xtask/src/syscall_closure.rs:2725-2759`); `user_reach` skips those tokens when collecting calls (`:1299-1308`). The regression is called out in the design note and covered by `a_stale_declaration_fails` at `tools/xtask/src/syscall_kind_tests.rs:468-479`.

## 6. libneo declarations and wrapper — PASS

`kernel_accepts!` and `kernel_refuses!` each expand to a constant whose tuple type checks the syscall constant and `KernelHandleKind` variant (`userland/libneo/src/lib.rs:782-803`). `libneo_names_the_kernels_handle_kinds` compares the enum with the kernel variants (`tools/xtask/src/syscall_kind_tests.rs:547-572`). The wrappers are free functions, including `sys_close_net_dial` and `sys_close_process` (`userland/libneo/src/lib.rs:746-758`, `:814-822`), and the channel close declaration is on its free function (`:1244-1249`). Fetch-broker now calls `sys_close_net_dial(ROOT_DIAL)` (`userland/fetch-broker/src/main.rs:124`); the wrapper passes the same `SYS_CLOSE` number and `cap.0.0` handle index as the replaced `sys_close(FileHandle(ROOT_DIAL.0.0))`, preserving behavior (`userland/libneo/src/lib.rs:746-758`).

## 7. Cast warnings — PASS

Cast findings are stored in `warnings` and printed with the explicit “warning (not a failure)” prefix (`tools/xtask/src/syscall_closure.rs:2066-2084`, `:1317-1319`, and `:10261-10285`). The run printed the 28 existing casts as warnings and ended with 0 problems; the fixture test confirms a cast warning leaves the report clean (`tools/xtask/src/syscall_kind_tests.rs:636-647`).

## 8. Existing checks — PASS

The only scanner change is the additional match-arm extent handling (`tools/xtask/src/syscall_closure.rs:443-455`); the before/after main closure report is identical as recorded in item 4. The 14 handle-kind tests passed (`cargo test -p xtask syscall_kind_tests -- --nocapture`).

Prior-art survey: not applicable; this is host-side validation tooling and declaration metadata, with no driver, concurrency/SMP, or runtime kernel feature change. QEMU was not run.

Removed after push: temporary registered worktrees `janus-review` and `janus-review-parent`; ran `cargo clean` in the review worktree before removing it.

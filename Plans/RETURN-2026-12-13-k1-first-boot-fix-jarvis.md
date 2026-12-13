<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 916 — K1 first-boot fix — Jarvis

**Verdict: FAIL for diagnostic completeness (items 4 and 5); PASS for the diagnosis, syscall-gate repair, regression test and preservation of K1 kernel behavior (items 1, 2, 3 and 6).** The original startup deadlock is addressed by source review. Relay-860's kernel closures stand. This is not boot clearance.

Fetched first; read the standing dispatch and relay-916 queue entry. Reviewed exactly `1240b32ca..1b8bcdb12` on `claude/k1-dial-socket-lineage`: `d124e2ce3` and `1b8bcdb12`, the fetched branch tip. References below are at `1b8bcdb12` unless labeled **base** (`1240b32ca`). The RETURN branch starts at fetched `origin/main` (`8d7d714c0`) and changes only this file.

Semantic search: health connection refused; used direct file reads and exact-symbol searches.

| Item | Verdict | Finding |
|---|---|---|
| 1. Original diagnosis | **PASS** | Both kernels lack all three syscalls; the old worker misclassifies the handle-info error and receives while init also receives. |
| 2. Gates, helpers, other configurations | **PASS** | Both kernels type-check with the complete helper closure. Other configurations retain their source behavior. No dispatch arm can lose its named constant. |
| 3. Regression test | **PASS** | Six tests pass; all six independent dispatch-gate mutations are rejected. |
| 4. Diagnostics and timing | **FAIL** | The specified startup messages and 17 leg-group markers exist, but the acceptor's failed listen still has no worker failure print. Assertions and synchronization are unchanged. |
| 5. Startup and remaining error-to-wait paths | **FAIL** | The peer reaches readiness on the successful syscall path. Negative seam/probe results still become quiet polling, followed by timeout rather than an immediate diagnostic. |
| 6. K1 behavior / relay 860 | **PASS** | Kernel changes are exclusively cfg gates and comments. No K1 implementation or test-seam behavior changed. |

## 1. Diagnosis — PASS

At **base**, these constants, dispatch arms and bodies have the same respective gates:

| Syscall | Original gate | Base `kernel/src/arch/x86_64/syscall.rs` constant / arm / body |
|---|---|---|
| `SYS_HANDLE_INFO` | `browser-runtime OR cap-rooted-open OR installer` | `:201` / `:1232` / `:9326` |
| `SYS_SCHED_YIELD` | `browser-runtime OR atrium-pointer-forward OR desktop-session` | `:177` / `:1216` / `:9538` |
| `SYS_TRY_RECV` | `atrium-pointer-forward` | `:379` / `:1488` / `:7371` |

Computed the transitive Cargo feature closures from the unchanged manifest. The on kernel is `{neo-test-net-socket-lineage, neo-test, net-socket-lineage, net-dial-cap, ipc-try-send}`; the off kernel is `{neo-test-net-socket-lineage-off, neo-test, net-dial-cap, ipc-try-send}` (`kernel/Cargo.toml:2347`, `:2348`, `:304`, `:296`, `:534`). Defaults add `kernel-diagnostic`, `accel-sim`, `inference-preemptible`, `xsave-fpu`, `user-copy-fixup`, and `neofs-cache-index` (`:81`, `:308`). None enables any original gate above. `ipc-try-send` does not imply `atrium-pointer-forward`.

The runner selects exactly those kernel features, including the same on kernel for UP (`tools/xtask/src/main.rs:7177`, `:7186`, `:7195`). At **base**, init spawns `[peer_remote, Handle(0)]` and waits for `ready` (`userland/neo-init/src/main.rs:9063`). Handle-info falls through the kernel dispatcher to ENOSYS (`kernel/src/arch/x86_64/syscall.rs:1607`); libneo preserves that negative errno (`userland/libneo/src/lib.rs:1367`). The worker's `if let Ok(...)` simply fails, then it blocks receiving a role on handle 0 (**base** `userland/neo-worker/src/main.rs:2390`, `:2396`). Init sends no role to its peer: both sides wait to receive. This substantiates the reported cause, not an independent reproduction of the four reported hangs.

## 2. Repair and configuration isolation — PASS

`d124e2ce3` adds both lineage-test features consistently:

- Handle-info: constant/arm/body at `kernel/src/arch/x86_64/syscall.rs:205`, `:1246`, `:9351`; module at `kernel/src/sched/mod.rs:29`; method at `kernel/src/sched/process.rs:1254`.
- Yield: constant/arm/body at `kernel/src/arch/x86_64/syscall.rs:179`, `:1227`, `:9565`; the existing unconditional scheduler implementation is `kernel/src/sched/scheduler.rs:1411`.
- Try-receive: constant/arm/body at `kernel/src/arch/x86_64/syscall.rs:387`, `:1507`, `:7394`; channel method at `kernel/src/ipc/mod.rs:294`.

Followed the helpers as well: buffer validation, process lookup and user copy (`kernel/src/arch/x86_64/syscall.rs:1734`, `:2039`, `:1815`), IPC lookup (`:7157`), and cross-address-space copy / sender wake (`kernel/src/ipc/mod.rs:924`, `:888`) are available. Both scenario kernel checks pass.

The only newly enabled configurations contain one of the two lineage-test features. Enumerating manifest closures found no other feature that implies either. In particular, this does not broaden `net-socket-lineage`, `net-dial-cap`, `ipc-try-send`, defaults, or product by themselves. The `product` closure (`kernel/Cargo.toml:168`) contains neither lineage-test feature. In all four changed kernel files, removing comments/cfg attributes gives identical executable source before and after; setting the two lineage-test features absent also gives equivalent original cfg predicates. Thus any product/other feature combination without those test flags retains its compiled source selection and bodies. **No binary identity claim:** I did not compare linked product images.

Checked the catch-all-binding concern across the entire dispatcher, not just these three arms. A Boolean audit covered 136 constant references with 376 per-arm assignments, including `n @ (SYS_TEST_IDLE_TICKS | SYS_TEST_BLOCK_CUT)` (`kernel/src/arch/x86_64/syscall.rs:1576`). The remaining six references in the grouped legacy-denial arm name unconditional constants. Every enabled arm implies that its constants are defined; the three repaired arms have exactly the same predicates as their constants. The intended wildcard remains `_ => ENOSYS` (`:1626`). This proof covers arbitrary Boolean feature combinations, beyond the two builds.

## 3. Regression test — PASS

`tools/xtask/src/main.rs:34746` finds each of the three dispatch arms, takes its preceding cfg, rejects borrowing a cfg from an earlier arm (`:34759`), and requires both feature names (`:34763`). The trailing quote distinguishes the on name from the off name.

Ran all six `net_socket_lineage_line_tests`: **6 passed**. Then, in the disposable checkout, removed each feature independently from each dispatch gate: **all six mutations failed** with the expected named-syscall assertion. Restored the exact source and reran the test: **PASS**. The test protects these dispatch gates; it does not itself verify constants/helpers or replace compilation, which item 2 checks separately.

## 4. Diagnostics and timing — FAIL (remaining listen diagnostic)

The new startup paths are correct: peer role at `userland/neo-worker/src/main.rs:2397`; non-EBADF handle-info error prints and exits 69 at `:2401`; failed role receive prints and exits 70 at `:2407`; received role and five-digit port print at `:2412` (the byte indexes are correct); peer listen failure prints at `:2465`; readiness prints after sending `ready` at `:2474`. The worker entry exits with the returned code (`:638`).

**Concrete uncovered input:** the T11i acceptor's `sys_net_listen_tcp_with_cap` returns an error. `userland/neo-worker/src/main.rs:2697` returns 78 without calling `say`. Its earlier `role=a port=04444` message identifies the role, but does not say that listen failed; init is waiting for `l` at `userland/neo-init/src/main.rs:9593`. Therefore the unqualified requirement that a failed listen prints is not met. This path predates the range. Add a failure diagnostic to this listen branch as well as the peer's.

Verified 17 **leg-group** markers: T1–T6, T6t, T7, T7b, T8–T10, T11, T11r, T11a, T11i, and T12–T14, plus `start` and `peer_ready` (`userland/neo-init/src/main.rs:9075`, `:9083`, `:9099`, `:9282`). T12, T13 and T14 share one marker; subsequent worker role/port messages distinguish their starts. These are not three separate init markers.

Printing necessarily adds execution time and scheduling opportunities; timing is not bit-identical. However, no retry bound, explicit yield count, seam, or handshake changed. Markers precede the leg operations rather than splitting the critical revoke-to-query/use sequences (`:9120`, `:9138`, `:9230`). WANT_ON/OFF are byte-identical (`:8998`, `:9000`); init's exact comparison remains at `:9316`, and xtask still requires the full summary line and seam evidence (`tools/xtask/src/main.rs:27290`). Diagnostic output does not satisfy or relax those requirements. `mark` uses three writes (`userland/neo-init/src/main.rs:9062`), so concurrent diagnostics can interleave; these markers are not an atomic logging guarantee.

## 5. First legs and remaining quiet waits — FAIL (error handling)

The repaired successful startup reaches readiness by source trace. Init supplies the root dial capability at child slot 1 (`userland/neo-init/src/main.rs:9077`); kernel handle-info identifies `NetDial` (`kernel/src/sched/process.rs:1263`) and encodes/copies its record (`kernel/src/arch/x86_64/syscall.rs:9369`). The worker selects peer, creates its six listeners, sends `ready`, and prints `peer ready` (`userland/neo-worker/src/main.rs:2395`, `:2461`, `:2471`). Init's matching receive prints `peer_ready` (`userland/neo-init/src/main.rs:9079`). This is conditional on successful listen/send, not an observed boot.

The next worker inherits only its control endpoint, gets the intentional EBADF for slot 1, receives `g`, and enters `receiver` (`userland/neo-init/src/main.rs:9089`; `userland/neo-worker/src/main.rs:2400`, `:2421`, `:2587`). Init derives/dials, reads T1 rights, and waits for the grant receiver to park before T2/T3 (`userland/neo-init/src/main.rs:9095`, `:9428`). The peer now polls through a real try-receive and yields only for EAGAIN (`userland/neo-worker/src/main.rs:2481`); other try-receive errors exit through `:2516`. There is no remaining ENOSYS-to-role-wait on the corrected startup path.

**Concrete remaining error-to-wait sequences:**

- A negative `SYS_TEST_LINEAGE_SEAM` result in `wait_receiver_parked` or `wait_parked` is treated exactly like “not yet parked.” Each helper silently yields up to **1,000,000** times before returning a generic timeout code (`userland/neo-init/src/main.rs:9445`, `:9628`). For example, a negative probe result on every iteration produces code 112 or 89 without reporting the actual syscall failure. Check negative returns immediately instead of polling them.
- A negative worker socket probe becomes `None` (`userland/neo-worker/src/main.rs:2439`). In T12, that becomes **4,096** quiet retries, then an unprinted exit 74 (`:2664`, `:2670`), while init is waiting for a seam that this worker will never enter. The peer query path already handles `None` as an error (`:2557`); the reader should do so too.

These are bounded waits, not proof of another infinite hang in the corrected normal run. They are pre-existing error-masking paths that prevent clearing the requested absence of unexpected-error-to-silent-wait behavior. Other failed dial/accept calls leave their bounded loops on non-EAGAIN (`userland/neo-init/src/main.rs:9367`, `:9398`; `userland/neo-worker/src/main.rs:2573`, `:2633`).

## 6. K1 implementation / prior review — PASS

The exact range changes seven files: four kernel files containing only cfg/comment edits, the two user programs, and xtask. No manifest, TCP implementation, capability-graph algorithm, release ordering, or kernel seam changed. Source normalization confirmed unchanged bodies in all four kernel files. Relative to relay-860's `ce924e215`, the TCP difference before this range was comment-only; its executable tokens remain identical.

Thus relay-860's request/release, accept pinning/refusal cleanup, retransmission, errno, retirement, closed-read, feature-off and observation closures remain source closures, with the diagnostic limitations above and the newly discovered boot prerequisite corrected. The concurrency table and local prior-art statement remain present (`docs/THINK-2026-12-07-k1-dial-socket-lineage.md:438`, `:446`, `:468`); this gate-only change adds no external implementation or new concurrency mechanism requiring a new licence/date survey.

## Checks actually run

- Fetch; exact range/log/diffs and relevant function reads; `git diff --check 1240b32ca 1b8bcdb12` passed.
- Python manifest-closure, cfg implication, executable-source equality, diagnostic-index/marker and expected-summary comparisons described above.
- `cargo test -p xtask net_socket_lineage_line_tests -- --nocapture`: **6 passed**; six direct invocations of its compiled test binary against independently mutated dispatch gates: **6 expected failures**; restored-source invocation: **passed**.
- In `kernel`: `cargo check -Zjson-target-spec -p neoplutarch-kernel --features neo-test-net-socket-lineage` and the corresponding `neo-test-net-socket-lineage-off` command: **passed**, with warnings. Final on-kernel check after restoring mutation inputs also passed. An initial invocation without `-Zjson-target-spec` was rejected before compilation and was corrected.
- In `userland/neo-init`: `cargo check -Zjson-target-spec -p neo-init -p neo-worker --features neo-init/net-socket-lineage-test,neo-worker/socket-lineage-peer`, then `cargo check -Zjson-target-spec -p neo-init --features net-socket-lineage-control`: **both passed**.

**Not run:** linked kernel/product build or binary comparison, ISO/QEMU boots, integration scenarios, runtime fault injection, mutation boots, or the close gate. The four failed boot attempts are the seat's report, not my execution. The failures above are source findings, not newly observed guest hangs.

Cleanup: ran cargo clean in the disposable checkout; removed `.relay916-review`, its logs and build output; pruned worktrees. Created no output outside the worker folder and left pre-existing untracked content untouched.

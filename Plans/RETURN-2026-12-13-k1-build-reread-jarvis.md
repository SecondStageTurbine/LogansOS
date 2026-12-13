<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 860 — K1 build re-read — Jarvis

**Verdict: CLOSED for the eleven requested checks, by source review and the checks below. This is not boot clearance.** The r5 request/release protocol closes the earlier waiting-close problem; the accept, retransmission, errno, retirement and scenario fixes address relay 842. Design wording notes remain below; no QEMU or mutation boot is claimed.

Fetched first and read the standing dispatch, relay-860 queue line, relay-842 RETURN, and r5 design. Reviewed exactly **`3e304c68f..ce924e215`** on `backup/k1-dial-socket-lineage`: kernel `5cddcaf4c`, scenarios `7bb3a0c0a`, design `ce924e215`. All references are at `ce924e215` unless explicitly marked main. The RETURN branch starts at fetched `origin/main`, **`22b37212c`**, and changes only this file. The relevant kernel files on that main are unchanged from K1's base `3ff30fcaf`.

Semantic search: health connection refused; used direct file reads and exact-symbol searches.

| Item | Verdict | Result |
|---|---|---|
| 1. Request/release, exactly-once consumption, ordering | **CLOSED** | Both sides are fenced; the pending swap is serialized by tx. |
| 2. Pump/receive/nested-reap waiting for tx | **CLOSED** | Their closes request service; only send and shutdown use the yielding acquisition loop. |
| 3. F1: accept recipient disappearance | **CLOSED** | One process pin; all install refusals request reset. |
| 4. F4: retransmission and missed try | **CLOSED** | Copy and enqueue share tx; a failed try leaves the due work untouched. |
| 5. F5: revoked send errno | **CLOSED** | The K1 path preserves lookup's EBADF. |
| 6. F6: listener retirement and dequeue | **CLOSED** | Retirement and queue detachment share the queue lock; retired accept is ENOTCONN. |
| 7. F7: off-mode accept seam/control | **CLOSED** | Dequeue precedes revoke; EINVAL/open:0 matches main's refusal and silent close. |
| 8. Closed receive | **CLOSED** | Both receive APIs check Closed before copying. |
| 9. Scenario observations, F8/F9 | **CLOSED** | Full rights, parked receivers, receipts and sentinel are observed; whole-line and alias tests pass. |
| 10. Feature-off behavior | **CLOSED** | Production off paths preserve main; scenario-only instrumentation is excluded from this equality. |
| 11. Prior art and changed-design applicability | **CLOSED** | Internal accept-lineage precedent remains valid; CP-9 and revised caller/retransmit mapping are present. |

## 1. Request/release — CLOSED

The requester publishes with `pending_close.fetch_max(kind, SeqCst)` at `kernel/src/net/tcp.rs:481`. `TxGuard::drop` releases tx before calling `serve_pending` (:912). Every serve iteration starts with a **SeqCst fence**, then a SeqCst pending load (:499), a strong try-lock (:503), and a SeqCst swap to NONE under tx (:506). A nonzero swap alone calls `close_locked` and, for RESET, enqueues RST (:507/:511). The raw guard used by the serving loop is explicitly released at :513, and the loop rechecks pending after disposal; it does not recursively invoke `TxGuard::drop`.

Checked the release/request cases:

- Request published while the original holder still owns tx: a failed requester try leaves the request intact. The holder's release/fence/recheck either takes it, or a successor holder owns tx and inherits the release obligation.
- Holder releases and checks NONE before the request: the requester subsequently finds tx free and serves it, or finds a new holder with that same obligation.
- Both sides see pending and race to acquire: only one owns tx. If the other later acquires after the request was consumed, its swap returns NONE, so it does not close or enqueue a duplicate reset.
- A new request arrives during service: a request before the swap is included in its value; one after the swap remains pending for the post-unlock loop or another holder. `fetch_max` preserves RESET over CLOSE while they are pending together.

The missing store-to-load ordering from the earlier proposed handoff is covered on **both** sides. I checked the locked `spin` dependency's strong Acquire compare-exchange and Release unlock: the mutex alone would not supply the release-to-pending-load full fence. r5 explicitly supplies it. This matches `docs/THINK-2026-12-07-k1-dial-socket-lineage.md:175` and its CP-9 row (:430), against `docs/concurrency-pitfalls.md:404`.

An in-memory exhaustive sequentially consistent model of one requester versus one releasing holder visited **38 states for CLOSE and 38 for RESET**; every terminal state had one service, no held lock and no pending request. This is an abstract interleaving check, not a weak-memory or kernel execution test; the fence argument above is a separate source review.

“Exactly once” here means one consumption of a pending request, not one RST for every caller: simultaneous requests deliberately coalesce. Separate later reset requests can cause separate services. The progress claim assumes holders execute their release path; it is not a fairness theorem for arbitrary infinite contention. Also, close-request return is not close completion: r5 deliberately permits service by the holder later.

## 2. Receive/pump and nested reap — CLOSED

Only `send_stream` and `shutdown_write` call `lock_tx` (`kernel/src/net/tcp.rs:575`, :744); it retries `try_tx` with `yield_now` (:455). Other acquisitions are the single attempts in `try_tx` (:468) and the serving loop (:503), which returns immediately on contention.

Followed the previous F2 paths again: half-open RST goes through receive :1457 to `close_connection` :1026, then `close` :446 and `request_close`; refused handshake enqueue goes through :1610 to `reset_and_close` :954 and `reset_close` :948. Both loopback pumps reach these paths, but neither path waits for tx. Followed F3's nested reap through `kernel/src/sched/scheduler.rs:3138`, `kernel/src/sched/process.rs:5302` and `release_net` (:2312) to that same request-based close. A contended tx therefore causes return to the filesystem caller, not a yield while its locks remain held.

The passing source test at `tools/xtask/src/main.rs:34698` checks direct acquisition sites; the transitive caller trace above supplies the part a spelling test cannot establish. This verdict concerns waiting for **tx**, not a claim that these paths acquire no other existing locks.

## 3. F1: accept pins its recipient and disposes refusals — CLOSED

`kernel/src/arch/x86_64/syscall.rs:6152` returns the process Arc together with the listener/id/rights from the first lookup. Dequeue is :6185; install uses that same pin at :6215. There is no intervening second process lookup that can abandon the dequeued connection. Every install error reaches `tcp::reset_close` at :6218; RecipientGone retains EINVAL, ParentGone becomes EACCES.

Checked the kill-between-dequeue-and-install case against `kernel/src/sched/process.rs:6519` (publishes exiting), :6597 (graph-serialized removal/drain), and :3739/:3757 (installation checks exiting, including after reacquiring handles). A kill that wins causes RecipientGone and reset of the still-pinned socket. If install wins the graph/handle ordering, teardown drains the newly installed child. `install_cap` drops the refused, uninstalled handle after CAP_GRAPH (:3721), without pretending it had an installed network count. Reset service clears socket resources and removes only the matching connection object (`kernel/src/net/tcp.rs:524`, :920). No dequeued socket is stranded by the old second-lookup return.

## 4. F4: retransmission — CLOSED

`kernel/src/net/tcp.rs:1339` acquires `try_tx` before `retransmit_due` (:1342) and keeps its guard through every enqueue (:1344). Thus the old pause-between-copy-and-publication case cannot let a **served local reset** overtake the saved data. If reset wins first, `close_locked` has taken `unacked` out (:531), so a later timer copy is empty. If timer wins, its copied segments are published before guard release services a pending reset.

A failed try executes `continue` before touching `unacked` or any deadline. `retransmit_due` advances `retransmit_at` only when actually copying a due segment (:1623/:1631). The retained connection is visited again: without net-tick, by the next snapshot; with net-tick, by a later budgeted round (:1332, :1380). The comment's “next tick” should be read as the next visit when the table exceeds the round budget. Contention does not drop due work. This does not promise successful enqueue into a full outbound queue or expand the verdict to unrelated remote-RST behavior.

## 5. F5: revoked send — CLOSED

For a valid nonempty buffer and a removed socket handle not reused in the meantime, `tcp_socket_lookup` returns EBADF at `kernel/src/arch/x86_64/syscall.rs:5911`. The new K1 match arm returns that error at :6857, before the net-dial-cap ENOSYS fallback (:6865). EPERM retains its own arm. The feature-off arm remains the old fallthrough. Invalid flags, lengths or buffers still undergo the existing earlier validation; this is not an errno-precedence change for malformed calls.

## 6. F6: retire and take queue — CLOSED

`kernel/src/net/tcp.rs:1064` holds `accept_queue` while publishing retired and taking the entire queue (:1066/:1067). Individual sockets are reset only after releasing that lock (:1083). `dequeue_accept` acquires the same lock (:814), checks retired regardless of queue length (:820), then pops (:823). `enqueue_accept` checks retired under it too (:802).

Checked a listener with two queued sockets and a pinned accept racing retirement: if retirement wins the queue lock, it owns both sockets and accept returns Closed, mapped to ENOTCONN by `kernel/src/arch/x86_64/syscall.rs:2927`. If accept wins, its dequeued socket remains subject to the exact-parent installation check and refusal reset. The old partially drained, retired-but-dequeueable interval is gone.

## 7. F7: off seam and main — CLOSED

The off implementation dequeues at `kernel/src/arch/x86_64/syscall.rs:6247`, performs the test-only revoke at :6260, then installs against the saved listener id at :6272. This is the same seam position as the on path (:6185/:6195/:6215).

On fetched **main**, `kernel/src/arch/x86_64/syscall.rs:6032` already parents an accepted socket to its listener and handles a refusal with `close_connection` and EINVAL (:6036). Therefore revoking that parent after dequeue must refuse in the off control too. Off `close_connection_now` merely closes/removes locally (`kernel/src/net/tcp.rs:1037`, :438); it sends no RST. The peer consequently reports open:0. The new expected `mid_accept=EINVAL/open:0` in `userland/neo-init/src/main.rs:9000` and `tools/xtask/src/main.rs:27531` is faithful to that baseline. It does not weaken main's parent check to manufacture an installed result.

## 8. Receive after Closed — CLOSED

The syscall-facing `recv_stream_with` checks Closed under inner before either staging bytes or invoking delivery (`kernel/src/net/tcp.rs:690`, :694, :704). The kernel-buffer `recv_stream` now checks it before popping bytes too (:715/:719/:727). For valid nonempty receive buffers, both return Closed without modifying the destination; the syscall propagates ENOTCONN rather than retrying it (`kernel/src/arch/x86_64/syscall.rs:6936`, :6940, :2927).

A reader that obtained inner before close can finish its copy. A requested but not yet served close has not set Closed; the new asynchronous-close design must not be read as forbidding all reads immediately after a request returns.

## 9. Scenario observations and matching — CLOSED

These are source-level discrimination checks, not successful scenario boots.

| Leg/fix | Evidence and missing-behavior check |
|---|---|
| T1 | `userland/neo-init/src/main.rs:9086`, :9450 enumerate the full meta and semantic masks, including unknown bits. The exact expected masks are :8998/:9000. Removing DERIVE while leaving GRANT attenuation intact now changes the result. |
| T2/T3 | `offer` waits for the peer endpoint to be RecvGrantBlocked before each offer (:9396/:9411), using the scenario-only syscall at `kernel/src/arch/x86_64/syscall.rs:1535` and the channel-state check at `kernel/src/ipc/mod.rs:683`. It then consumes the receiver's receipt. The worker checks the received handle kind and reports tcp/listener/other, or an error (`userland/neo-worker/src/main.rs:2563`). Missing refusal wakeup prevents a receipt; missing/wrong delivery changes it. Existing donor failures wake the parked receiver via `fail_recv_grant` (syscall.rs:7427/:9844; ipc/mod.rs:651). The next offer cannot proceed until the receiver has re-parked. |
| T4 | Init spawns with control plus socket, requests the child role, consumes its report and checks exit status (`userland/neo-init/src/main.rs:9424`). The child reports handle 1's actual kind or absence, then closes it (`userland/neo-worker/src/main.rs:2588`). Successful spawn without inherited socket now yields none/other rather than the required ok/got:tcp. |
| T11 | Listener and accepted socket each use the same parked-offer/receipt helper independently (`userland/neo-init/src/main.rs:9190`, :9195). The off control distinguishes got:listener from got:tcp. Losing attenuation changes the on rights/result; a missing refusal wakeup or wrong transferred kind cannot supply the expected receipt. |
| T12 | The worker first observes staged data, fills its one-byte destination with 0xAA, and reports ENOTCONN only if that sentinel survives (`userland/neo-worker/src/main.rs:2638`, :2649). A data copy followed by ENOTCONN produces ENOTCONN:copied, which fails init's exact comparison (:9285). Omitting Closed handling also fails via a different result or timeout. |
| F9 | All three scenarios call `require_serial_line` (`tools/xtask/src/main.rs:27290`). `serial_has_line` compares complete lines after trimming trailing whitespace (:27568); it does not accept a non-whitespace prefix or suffix. The test at :34760 rejects both junk-prefix and trailing-garbage inputs and accepts CRLF. |
| F8 | `serial_frame_name` maps net_socket_lineage_up to net_socket_lineage (:23411); both runner parser call sites use it (:15770/:19090). The test at :34744 feeds actual BEGIN/PASS frame syntax through the parser and checks the terminal count. |

Init's complete assembled summary is still compared against WANT (:9285), and xtask independently requires it. All **five** `net_socket_lineage_line_tests` pass, including the frame parser, whole-line matcher, source acquisition audit, summary agreement and one-CPU selection.

## 10. Feature-off equality — CLOSED, structural

Compared the K1 changes against main, including the earlier implementation whose off-path equality relay 842 reviewed. The changed production TCP fields and handoff, timer try-lock and receive/retired checks require `net-socket-lineage` (`kernel/src/net/tcp.rs:298`, :445, :718, :819, :1338). Its off close/reset wrappers retain the original bodies (:438, :968, :1037), and off listener drain retains the original loop (:1069/:1086).

Accept and shutdown keep separate off implementations (`kernel/src/arch/x86_64/syscall.rs:6229`, :6344); send's new error arm is false off (:6857). Off listen still checks the root pattern and existing rights, with `lineage_may_listen` returning true (:6040); off dial retains its root install and original refusal cleanup. Root LISTEN contributes zero off (`kernel/src/sched/process.rs:445`), and revoke disposal reduces to the original Detached (:2123/:2134). The expanded IPC probe is test-gated.

The off-scenario deliberately includes seam/probe syscalls, including the relocated T11a seam; those are not a promise of equality with an uninstrumented main build. No binary-equivalence or feature-off runtime claim is made. Both scenario kernels compile in this review.

## 11. Prior art and design applicability — CLOSED

The prior-art statement remains at `docs/THINK-2026-12-07-k1-dial-socket-lineage.md:452`: no external code borrowed; the repository's own accept lineage generalized. That precedent is still real on fetched main (`kernel/src/arch/x86_64/syscall.rs:6032`). The new pending-close protocol is described as new local design in THINK :149/:171, not attributed to an external implementation. There is no new claimed external source whose licence/date citation is missing.

The concurrency table now includes CP-9's store-to-load handoff (:430), limits yielding acquisition to send/shutdown (:429), and covers the retransmit producer (:437). Checked those against the implementation, not merely the table's presence. Deferred destruction still occurs outside inner/tx/CAP_GRAPH (`kernel/src/net/tcp.rs:513`, :517, :928; `kernel/src/sched/process.rs:3713`, :3721, :3949). The I-14 statement now acknowledges the production retry/service loops (THINK :443). These resolve the substantive all-caller and omitted-producer concerns in relay 842's item 9.

**Design wording notes, not additional code failures:**

- THINK :356 and :370 still describe a reset taking tx through the old yield loop; `kernel/src/net/tcp.rs:618` has similar stale commentary. The authoritative r5 algorithm at THINK :157/:195 and the implementation use handoff. Update those remnants.
- THINK :375/:384 says any reset that waits for tx would hang T13 on one CPU. A **spinning** reset would; the old yielding `lock_tx` can let W resume and complete. UP runtime success therefore does not distinguish handoff from every possible waiting implementation. The source audit does enforce the no-waiting-close rule, and the requested T1/T2/T3/T4/T11/T12 observations are independent of this wording.
- THINK :188's bounded-holder-work statement alone is not a general starvation-freedom proof for a nonfair mutex. Another actor can repeatedly acquire at each release before a waiting sender's next try. The protocol review above establishes no lost pending notification, not a fairness bound under arbitrary continuing contention. State the scheduling/finite-contention assumptions rather than claiming fairness is unnecessary in all executions.
- The tx-to-CONNECTIONS edge listed at THINK :146/:429 is conservative: service actually releases tx before removing the registry entry (:209; tcp.rs:513/:515). The pointer comparison prevents an old socket from removing a replacement entry.

## Checks actually run

- Fetch, exact commit log/diffs, full relevant function reads and transitive caller checks; `git diff --check 3e304c68f ce924e215` passed. Compared the relevant main kernel sources against `3ff30fcaf`; no intervening differences.
- At the reviewed tip: `cargo test -p xtask net_socket_lineage_line_tests -- --nocapture`: **5 passed**.
- In kernel: `cargo check -Zjson-target-spec --features neo-test-net-socket-lineage` and `--features neo-test-net-socket-lineage-off`: **both passed**, with warnings.
- In neo-init: `cargo check -Zjson-target-spec --features net-socket-lineage-test` and `--features net-socket-lineage-control`: **both passed**.
- In neo-worker: `cargo check -Zjson-target-spec --features socket-lineage-peer`: **passed**.
- In-memory SC handoff enumeration: **38 reachable states per request kind**, every terminal state served once with no pending request. No files or kernel mutations were needed for this abstract check.

**Not run:** QEMU, ISO/link/boot, any of the three integration scenarios, weak-memory tooling, mutation boots, separate default/product checks, or the close gate. No seat-reported runtime result is presented as mine. In particular, compilation and the runner tests do not establish that the scenarios complete in a guest.

Cleanup: removed the relay's detached `.relay860-review` worktree, its check logs and generated build output after cargo clean; pruned worktrees; created no output outside the worker folder; left pre-existing untracked content untouched.

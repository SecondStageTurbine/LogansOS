<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 574: OT-133 code review (Jarvis)

**Verdict: FAIL — keep OT-133 open.** Reviewed `19fe8fc98..a26a521db2fb75e859386500485ebe960ddbf288`
on `claude/ot133-wip` (13 commits, 15 files), against Section 574 of
`Plans/DISPATCH-2026-12-06-relays-573-575-actionlog-ot133.md` from `origin/main`.
All source line references below are at the reviewed head. This RETURN is docs-only.

RAG: `curl --max-time 5 http://127.0.0.1:8404/health` returned connection refused.
Used direct source/diff reads, including Chad's relay-514 RETURN and the OT-133 THINK.

## Findings

### F1 — P1: LaunchCap delivery still parks the WM indefinitely

`userland/neo-init/src/desktop_session.rs:2550` still calls `launch::mint` without a served link or scene.
At `desktop_session.rs:6059`, it calls `grant_surface`, which reaches the blocking `grant_over`
at `desktop_session.rs:6287-6297`: blocking offer send, control receive, capability grant, and acknowledgment.
`PROOF_DEADLINE_NS` only bounds a subsequent launch proof (`desktop_session.rs:6219`), not this grant.

**Concrete input:** complete the surface handshake, G/M, K/intent/D, then stop reading immediately before
Arthur's `recv_launch_cap()` (`userland/neo-arthur/src/main.rs:1152`). Type Super+L, or let the idle deadline
pass. The WM stays in `sys_send(session, b"O")` forever, with no lock-screen service. Alternatively take O,
send R, then never receive the grant. The existing mailbox leg stalls later and cannot catch this.

Route LaunchCap delivery through the served grant exchange, contain its peer-failure code, and clean up
both endpoints and the broker entry on failure. Add a stall leg here.

### F2 — P1: the first-commit wait bypasses lock service

The handshake calls `handle_commit` with its served link (`desktop_session.rs:2047-2055`), but
`handle_commit` passes `None` to both `recv_request` and `send_reply`
(`desktop_session.rs:3440`, `desktop_session.rs:3447`). `Link::retry` interprets `None` as yield-only
(`desktop_session.rs:1536-1543`), so this part of the handshake does not call `lock::service`.

**Concrete input:** complete Create and ImportAttach, accept the import reply, then never send the first
Commit; press Super+L immediately. The WM cannot draw/serve the lock until the remaining handshake deadline
expires (up to almost 10 seconds). Sending Commit and then refusing its reply exercises the second gap.
The kernel's SAK route can protect input independently; that does not make the WM serve/draw the lock,
and an idle lock also depends on WM service.

Pass the available scene into both link operations. The h probe stalls before Create
(`userland/neo-arthur/src/main.rs:621-623`), so it misses these waits.

### F3 — P1: feature-off builds reject a healthy Arthur's sized G

Arthur now sends a sized G whenever `model_bytes` succeeds, independent of the WM's feature
(`userland/neo-arthur/src/main.rs:638-646`). A WM without `arthur-contained` still receives G in a one-byte
buffer (`desktop_session.rs:2425-2437`, `desktop_session.rs:6435-6455`). Kernel rendezvous IPC returns
`min(sender_len, receiver_capacity)` to **both** participants (`kernel/src/ipc/mod.rs:175-183`,
`kernel/src/ipc/mod.rs:307-313`).

**Concrete input:** build the desktop pair with `arthur-contained` off, stage a model whose stat succeeds
(e.g. 531,000,000 bytes), and launch Arthur from Home. Arthur sends nine bytes, gets return value 1,
and exits with code 35 because `1 != ready.len()`. The WM accepts the initial G but never gets M,
then takes its unchanged failure path. A bare G still works, which can hide this when no model is staged.

Preserve the old wire behavior for feature-off pairs, or make the old WM consume the sized message too.

### F4 — P1: repeated contained mailbox failures exhaust the persistent broker

The newly contained mailbox failure returns early at `desktop_session.rs:2569`, after LaunchCap minting.
The outer cleanup (`desktop_session.rs:2138-2163`) releases the Client's handles only; it neither closes
`launch_cap`/`launch_cap_client` nor revokes the broker entry. That release/revoke exists only in the normal
session tail (`desktop_session.rs:3351-3356`), which the early return skips. The failed mailbox's newly
created buffer handle also escapes without a close (`desktop_session.rs:6790-6806`); Plane has no handle
ownership/Drop (`desktop_session.rs:160-185`).

**Concrete input:** launch four consecutive Arthurs that complete LaunchCap delivery but refuse the
mailbox offer (the r behavior). Each returns contained code 94, leaving one entry in the same broker
created at `desktop_session.rs:1315`. `MAX_LAUNCH_CAPS` is 4 and `mint` consumes a fresh slot even for the
same provenance (`userland/libneo/src/atrium_launch.rs:89`, `atrium_launch.rs:190-207`). On the fifth launch,
`launch::mint` returns 81 (`desktop_session.rs:6056-6057`); 81 is not contained
(`desktop_session.rs:2346-2349`), so the desktop ends instead of recovering.

Make resources acquired after connect participate in early-error cleanup, including broker revocation
and the mailbox buffer. A single r round followed by a successful session does not catch this:
the later normal session revokes all entries with that provenance.

## Section 574 checks

### 1. Five original blocking points — FAIL as a complete bound guarantee

| Relay-514 point | Result at reviewed head |
|---|---|
| Session-start surface/buffer/focus handshake | **PASS for a finite IPC bound:** `Link::served(ARTHUR_HANDSHAKE_NS)` at `desktop_session.rs:2370-2383`, 10 s at `desktop_session.rs:2224`. Sends/receives/grants use try calls at `desktop_session.rs:1550-1640`. **Lock service incomplete:** F2. |
| G/K/D handoff, including M | **PASS for these waits:** G gets 10 s and M gets the size-derived bound (`desktop_session.rs:2245-2266`); K, intent and D share a 5 s served link (`desktop_session.rs:2463-2505`). The separate LaunchCap exchange immediately afterward still fails: F1. |
| Configure mailbox grant | **PASS for the exchange:** served try-send/receive/grant/ack, one 5 s deadline (`desktop_session.rs:6795-6806`, `desktop_session.rs:1622-1640`). **Recovery incomplete:** F4. |
| Home send_intent/resume D | **PASS in image A:** served send and D receive share a 5 s deadline (`desktop_session.rs:7983-7993`); codes 33/36 become Arthur faults (`desktop_session.rs:3202-3206`, `desktop_session.rs:3324`, `desktop_session.rs:3394`). |
| Wait on Arthur's exit | **FAIL for a strict end-to-end bound:** WNOHANG polling serves the lock for 5 s, but after kill the function calls blocking `sys_wait(process, 0)` (`desktop_session.rs:2309-2323`). Early cleanup and fault cleanup do the same (`desktop_session.rs:2145`, `desktop_session.rs:2275-2277`, `desktop_session.rs:1865`). |

The exit qualification is substantive: kill need not mean reap has completed. The kernel explicitly keeps
killed processes in DYING until the last surviving kernel thread is reaped
(`kernel/src/sched/process.rs:6398-6404`, `process.rs:2878-2890`), and a zero-flag wait can park on DYING
(`process.rs:4402-4405`, `process.rs:4447-4456`). **Concrete state to inject:** hold a killed Arthur's
in-kernel survivor before its final reap, then enter the post-kill wait and request the lock. Until that
survivor is released, the WM no longer serves it; there is no remaining WM deadline. This is a source-level
bound gap, not a reproduced permanent kernel hang. Keep reaping non-blocking/served after kill as well.

### 2. Model-size bound and bare/absurd G — PASS

`userland/libneo/src/arthur_ready.rs:36-51` clamps to 64 GiB, rounds MiB upward, and uses saturating arithmetic.
The product bound is `120 s + ceil(clamped bytes / MiB) * 250 ms`: zero = 120 s,
531,000,000 bytes = 246.75 s, bare G = 4 GiB = 1,144 s, and `u64::MAX` = 16,504 s.
The WM uses it in `desktop_session.rs:2259-2266`, with a saturating deadline at `desktop_session.rs:1505-1508`.
Only `arthur-stall-test` substitutes the 6 s floor (`desktop_session.rs:2231-2234`).
All six `arthur_ready_kats` passed, including the hand-laid byte oracle, bare G, clamp, and monotonicity.

### 3. WM never waits forever on Arthur, including death/stopped reading — FAIL

F1 is a direct indefinite wait on a living Arthur that stops reading. F2 still delays lock service;
the post-kill waits above also lack the claimed bound. Normal served-link errors do stop on non-EAGAIN
(`desktop_session.rs:1532-1534`), and the session loop uses try-receive and owed try-replies
(`desktop_session.rs:2679-2687`), but these do not cover the missing LaunchCap exchange or cleanup waits.
F4 additionally defeats repeated recovery from an Arthur failure.

### 4. One stall leg per original point, each sensitive to its fix — PASS by source; execution unverified

The seven legs cover all five original categories: h (handshake), g and m (ready/model), d (handoff),
r (mailbox), y (resume), x (exit). The plan is `desktop_session.rs:3612`; probe sites are
`userland/neo-arthur/src/main.rs:621`, `main.rs:637`, `main.rs:1113`, `main.rs:1119`,
`userland/neo-arthur/src/showcase_surface.rs:515`, `main.rs:1599`, and `main.rs:1592`.
`tools/xtask/src/login_scenarios.rs:1470-1521` drives them, then a healthy Arthur.

The validator requires stall -> lock -> password prompt -> exact contained failure code -> unlock,
in order for every leg (`login_scenarios.rs:1543-1574`): h=5, g/m=21, d=23, r=94, y=33, x=30.
Restoring a blocking wait prevents the required lock/prompt at that stage; retaining lock service but
removing the timeout prevents its required failure/unlock. That gives each leg a relevant negative
condition. It does not cover F1, F2's later handshake substeps, F4's repeated r failures, or a delayed
post-kill reap. These executions/mutations were not run here.

### 5. arthur-contained-control remains blocking and fails the scenario — PASS by source; execution unverified

The control enables the stall test (`userland/neo-init/Cargo.toml:382-385`) and selects the old discard
closure (`desktop_session.rs:2472-2488`), including blocking K/intent sends. The d probe never receives K,
so the control parks at `sys_send` and cannot produce the lock/password/failure sequence required for
d. Its D wait also remains the old, unbounded `recv_control`; on login builds that polls/guards input
but does not serve/draw the lock screen (`desktop_session.rs:6446-6456`).

The builder maps both control and normal test to the same Arthur stall probe
(`tools/xtask/src/main.rs:9935-9940`, `main.rs:10489-10497`). The product feature list excludes controls;
`product_image_pairs_arthur_actions` passed, including its existing exclusions and new contained assertion
(`main.rs:32065-32094`). I did not run the control VM and do not claim an observed scenario failure.

### 6. No test weakened; off behavior unchanged — FAIL

No existing test assertion was removed or relaxed in the reviewed diff. The permission scenario gains
containment, the new scenario is enabled, and the product pairing check is strengthened. However,
feature-off behavior changes for every sized G: F3 gives the concrete failing input and exact path.
Also, ordinary tests without a staged/stat-able model can retain the bare-G behavior and miss it.

## Verification and limits

- `git diff --check 19fe8fc9..a26a521d`: passed.
- `cargo test -p atrium-logic-tests arthur_ready`: 6 passed.
- `cargo test -p xtask product_image_pairs_arthur_actions`: 1 passed.
- Temporary host harness using the exact reviewed `Link::retry` body: an always-EAGAIN operation with
  `None` reached its deadline with zero lock-service calls; with a scene it made ten service calls
  under the same deterministic clock. The harness also used the exact Arthur G-send decision with
  the documented kernel truncation contract: the sized-G/one-byte-receiver case returned Arthur code 35.
- Temporary host harness mounting the actual LaunchBroker/protocol modules: four unrevoked mints
  succeeded, the fifth failed, and revoking the provenance restored capacity. This verifies the broker
  consequence of the audited early-return path, not a VM recovery run.
- QEMU is not installed on PATH here. No VM scenario/control, full tier, or close-gate was run;
  no disk reclaim was performed. No implementation/test source was changed.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 594: OT-133 narrow re-check (Jarvis)

**Verdict: FAIL — F3 remains OPEN for two control build pairings. F1, F2, F4 and the exit-wait row are CLOSED by source inspection.**

Reviewed `claude/ot133-wip` at `1dddb2acd`, fix range `a26a521d..1dddb2ac`, against my relay-574 F1–F4 and exit-wait row. Read the dispatch at `origin/main:Plans/DISPATCH-2026-12-06-relays-573-575-actionlog-ot133.md`; this is the narrow follow-up requested by relay 594. All file:line references are at `1dddb2acd`. RETURN branch: `codex/ot133-recheck-jarvis`. Docs-only review; no implementation changes.

RAG health at `http://127.0.0.1:8404/health` returned connection refused. Used direct source/diff reads.

## F1 — CLOSED / PASS: LaunchCap served, bounded, contained, slot returned

`userland/neo-init/src/desktop_session.rs:6144` now grants through `Link::served(ARTHUR_STEP_NS)` with `Some(scene)`; the constant is 5 s at `desktop_session.rs:2246`. The same link/deadline covers offer, ready, try-grant and acknowledgment (`desktop_session.rs:1643`). Retry serves the scene (`desktop_session.rs:1547`), reaching `lock::service` through `serve_wait` (`desktop_session.rs:6565`). A failed exchange revokes the broker entry and closes both endpoints before returning 82 (`desktop_session.rs:6150`); a WM service fault is preserved instead. Code 82 is classified as Arthur's starting failure (`desktop_session.rs:2397`) and contained back to Home (`desktop_session.rs:2188`). Broker revoke actually clears matching slots (`userland/libneo/src/atrium_launch.rs:204`).

The new l probe stops immediately before `recv_launch_cap` (`userland/neo-arthur/src/main.rs:1159`). Its validator requires lock/prompt followed by contained code 82 (`tools/xtask/src/login_scenarios.rs:1568`, `login_scenarios.rs:1586`). This covers the original stop-before-offer input; later exchange stalls share the same bound. VM execution unverified.

## F2 — CLOSED / PASS: first commit serves the lock

The handshake passes its link into the first `handle_commit` (`userland/neo-init/src/desktop_session.rs:2065`), and Arthur's link is served (`desktop_session.rs:2423`). Both the request receive and reply send now receive the scene (`desktop_session.rs:3511`, `desktop_session.rs:3520`), so neither wait takes the old yield-only path. The handshake's existing deadline remains shared.

The c probe stalls after import and before first commit (`userland/neo-arthur/src/showcase_surface.rs:203`); the validator requires lock/prompt and code 50 (`tools/xtask/src/login_scenarios.rs:1564`, `login_scenarios.rs:1586`). Refusing the commit reply uses the same served link, returning 52. VM execution unverified.

## F3 — OPEN / FAIL: sized G still reaches feature-off control WMs

The ordinary feature-off Arthur is fixed: `arthur-ready-size` gates model lookup and the sized message, while off selects `None` and sends bare G (`userland/neo-arthur/src/main.rs:643`). Product pairing is correct (`tools/xtask/src/main.rs:9880`, `main.rs:10324`), as is the normal permission test (`main.rs:9924`, `main.rs:10491`). Stall/control pairing for `arthur-contained-control` is also correct through `arthur-stall-test` (`userland/neo-init/Cargo.toml:378`).

However, the shared Arthur build arm enables `arthur-ready-size` for **both `arthur-actions-revoke-control` and `arthur-action-log-chain-control`** (`tools/xtask/src/main.rs:10479`, `main.rs:10491`). Their WM build arms omit `arthur-contained` (`main.rs:9942`, `main.rs:9950`). Their feature dependencies do not add it: `userland/neo-init/Cargo.toml:340`, `Cargo.toml:348`, `Cargo.toml:352`, `Cargo.toml:354`, `Cargo.toml:358`.

**Concrete failing input:** build either of those two controls with the existing builder, and stage a regular/model file at Arthur's active model path whose stat succeeds (for example, 531,000,000 bytes). `model_bytes` returns that size (`userland/neo-arthur/src/main.rs:585`), Arthur sends nine bytes (`main.rs:644`, `main.rs:652`), but the feature-off WM takes G via its one-byte `recv_control` (`userland/neo-init/src/desktop_session.rs:2479`, `desktop_session.rs:6546`). IPC returns the truncated length to both peers (`kernel/src/ipc/mod.rs:175`, `ipc/mod.rs:307`). Arthur receives return value 1, compares it with 9 and exits 35 (`userland/neo-arthur/src/main.rs:652`). The control fails before reaching its intended revoke/log-chain defect. No staged/stat-able model means bare G and can hide this mismatch.

Pair containment into both control WM arms, or omit sized G from those Arthur builds. The product-only pairing test does not cover these two arms; its passing result does not close this finding. This is a source-derived reproducer, not an observed VM run.

## F4 — CLOSED / PASS: mailbox failure returns the broker slot and handles; five-run leg present

A failed mailbox exchange now closes its newly created buffer handle (`userland/neo-init/src/desktop_session.rs:6901`). Its caller revokes the LaunchCap entry and closes both LaunchCap endpoints before returning (`desktop_session.rs:2626`). Outer cleanup kills/reaps Arthur, closes his remaining client handles and clears his slot (`desktop_session.rs:2157`, `desktop_session.rs:2181`). Code 94 remains contained (`desktop_session.rs:2401`). This closes the specific broker/handle leaks in F4.

The plan is `hcgmdlrrrrryx` (`desktop_session.rs:3688`): five consecutive mailbox failures, exceeding the four-slot broker capacity (`userland/libneo/src/atrium_launch.rs:89`). The script launches all five (`tools/xtask/src/login_scenarios.rs:1508`, `login_scenarios.rs:1514`); the validator requires five distinct r rounds at code 94 (`login_scenarios.rs:1569`) and then healthy round 13 (`login_scenarios.rs:1599`). The first r retains its lock assertions; the four new r legs are unlocked to exercise repeated recovery. Restoring the broker leak would prevent the fifth mailbox round from reaching 94. VM execution unverified.

This closure concerns the reported slot/handle leaks. Mailbox mappings still have the documented no-unmap limitation (`userland/neo-init/src/desktop_session.rs:6912`); this review does not claim all per-session mapped memory is reclaimed.

## Exit-wait row — CLOSED / PASS: post-kill reaps poll, serve, and expire

`reap_served` uses only WNOHANG, serves the lock/pointer between EAGAIN polls, and returns EAGAIN after a saturating grace deadline (`userland/neo-init/src/desktop_session.rs:2297`). It never falls back to a blocking wait. The normal exit allows 5 s, kills on expiry, then gives reaping another served 5 s (`desktop_session.rs:2360`, `desktop_session.rs:2374`): at most two grace windows in this path, subject to the service calls completing. A service failure terminates the wait with EIO.

Failed-handshake cleanup (`desktop_session.rs:1881`), early session cleanup (`desktop_session.rs:2163`) and failed active-session cleanup (`desktop_session.rs:2321`, `desktop_session.rs:3394`) now use the same served reap. The remaining connect-time zero-flag wait is restricted to `Link::Blocking` (`desktop_session.rs:1874`), which image A's contained Arthur does not use (`desktop_session.rs:2423`). A killed Arthur held in DYING can therefore exhaust the grace but cannot park this WM waiting for its final reap. The x leg is retained (`tools/xtask/src/login_scenarios.rs:1575`); it does not inject a delayed kernel survivor, so the post-kill qualification is source-verified only.

## Verification and limits

- `git diff --check a26a521d..1dddb2ac`: passed.
- `cargo test -p atrium-logic-tests arthur_ready`: 6 passed.
- `cargo test -p xtask product_image_pairs_arthur_actions`: 1 passed.
- QEMU is not installed on PATH. No VM scenario/control or delayed-reap injection was run. No close-gate run and no disk reclaim.
- No new failures found in the other four requested closures. Overall narrow verdict remains FAIL because the requested sized-G/contained pairing is incomplete.

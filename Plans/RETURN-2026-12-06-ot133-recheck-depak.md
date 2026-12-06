<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 595 — OT-133 narrow re-check: items 1 and 4 (Depak)

**MODEL:** DeepSeek. **This is the narrow re-check of my relay-575 items 1 and 4, not a new full
security read.**

- **Reviewed head:** `1dddb2acd4a86c5406b865cd616e6668a200d8cf` on `claude/ot133-wip`.
- **Range:** `a26a521d..1dddb2ac` (the two re-check commits, `65019c2f4` and `06c56e9a9`); the original
  reviewed range was `19fe8fc9..a26a521d`.
- **Dispatch:** `Plans/DISPATCH-2026-12-06-relays-573-575-actionlog-ot133.md`, Section 575; relay 595
  in `Plans/RELAY-QUEUE.md`.
- **RETURN base:** `origin/main` at `f4b8bc2367af7d8e4c45ba7992b3db4e3462071f`; branch
  `codex/ot133-recheck-depak`. All source line numbers below are the reviewed head's.
- **Method:** read the fix range and the head's full paths (`desktop_session.rs`, `desktop_session/lock.rs`,
  `neo-arthur/src/main.rs`, `neo-arthur/src/showcase_surface.rs`, the xtask feature lists and
  `tools/xtask/src/login_scenarios.rs`). Ran `cargo check` of `neo-init` with the image-A feature set,
  the `arthur_ready` host tests, the product-pairing test, and `git diff --check` (results below).
  **No QEMU/boot-gate run; I am not representing `login_arthur_contained`'s VM result as observed.**
- **RAG:** `http://127.0.0.1:8404/health` refused; direct reads and exact-symbol search. Not a blocker.
- **Verdict: item 1 CLOSED; item 4 CLOSED.** Both closures are source-verified with the compile/host-test
  evidence below; the boot scenario's own VM run is unverified here.

| # | Relay-575 item | Verdict |
|---|---|---|
| 1 | With Arthur hung, crashed or hostile, the screen still locks on time and on demand, and stays locked | **CLOSED** — every wait on Arthur is now on a served `Link`, and the two gaps I found (the LaunchCap grant and the first-commit wait) are gone |
| 4 | A failure in Arthur leaves the session usable without him, and says so on screen | **CLOSED** — contained failures return to Home and `intro::show_notice` puts a two-row card in Home's card slot; a key closes it and Home continues |

## 1. CLOSED — no Arthur wait left that can delay the lock

The fix puts every wait on Arthur's session/surface on `Link::Served` (or the session loop's try
calls), and `Link::retry` runs `serve_wait` between tries; `serve_wait` calls `lock::service`, which
checks `due()` (SAK/idle), paints the lock and runs its password tick:

- `Link::retry`, served arm: `userland/neo-init/src/desktop_session.rs:1537-1558`; `serve_wait`:
  `desktop_session.rs:6565-6571`; `lock::service`: `desktop_session/lock.rs:268-292` (paint `show`
  `lock.rs:341`, tick `lock.rs:380`).
- **Handshake** (surface create, reply, grant, `B`, import, import reply, grant, first commit, focus,
  activator): the handshake link is `Link::served(ARTHUR_HANDSHAKE_NS)` (`desktop_session.rs:2423`; the
  bound is 10 s at `:2242`), and every step passes `Some(scene)` (`desktop_session.rs:1928-2095`).
- **First commit** (my previous secondary finding): the commit's receive and reply now take the scene
  (`desktop_session.rs:3507-3520`), so the old unserved 10 s window is gone.
- **`G` and `M`**: `arthur_ready` at `desktop_session.rs:2259-2286` uses `Link::served` for both.
- **Handoff (`K`, intent, `D`)**: served at `desktop_session.rs:2524-2559`; `send_intent_on` at
  `desktop_session.rs:8026-8035`.
- **LaunchCap** (my previous primary finding): `launch::mint` grants over
  `Link::served(ARTHUR_STEP_NS)` with `Some(scene)` (`desktop_session.rs:6144-6149`; 5 s at `:2246`);
  failure is 82, contained as Arthur's (`:2397`, `:2189`), and the just-minted broker slot plus both
  ends are given back (`:6151-6160`).
- **Mailbox**: `resize::mint` grants over the served link (`desktop_session.rs:6895-6903`); failure is
  94, contained, and its caller revokes the LaunchCap and closes both ends (`:2626-2637`).
- **Home's resume**: served at `desktop_session.rs:8090-8096`.
- **Exit wait / reaps**: `wait_arthur` polls with `WNOHANG`, serves the lock, and kills on grace
  (`desktop_session.rs:2348-2378`); `reap_served` is WNOHANG-only and serves the lock between polls
  (`:2297-2316`); `end_arthur` kills then reaps served (`:2321-2325`). The failed-handshake and
  early-session cleanups use the same served reap (`:1870-1886`, `:2160-2163`).
- **Session loop**: `try_recv_request` (`desktop_session.rs:3854-3867`) and the armed reply path
  (`reply_send`/`arthur_reply::defer`, `:3921-3927`) are tries; there is no blocking send/receive on
  Arthur's channels once he is serving.

The remaining blocking grant helpers are not on Arthur's path: the non-`arthur-contained`
`grant_surface` (`desktop_session.rs:6142`) and the Lens's own grants (`:10058`, `:10069`).

**On demand / on time / stays locked.** `lock::service` runs `due()` and `show`/`tick` on every served
retry, so Super+L and the idle timer are serviced *during* each Arthur wait, not after it; the 5 s/10 s
link bounds only decide when a hung Arthur is declared dead. The notice path (item 4) makes no unlock
call, and while locked `compose`/`commit_present_rects` refuse every non-lock frame
(`desktop_session.rs:1067-1070`, `:1193`); `LOCKED` is cleared only by `unlock` after a successful
`attempt` (`lock.rs:427-520`). The new `c` and `l` stall legs assert lock-then-prompt at exactly the
first-commit and LaunchCap waits (`tools/xtask/src/login_scenarios.rs:1482-1512`); the five `r` legs
(`:1507-1527`) cover the mailbox and the `x` leg (`:1529-1537`) the exit wait, with the validator
expecting their codes at `:1561-1577`.

## 2. CLOSED — an Arthur failure leaves the session usable, with Home's on-screen notice

- The flag and its set sites: `ARTHUR_FAILED` is defined at `desktop_session.rs:2328` and set in
  `log_arthur_failed` (`:2333-2341`). That is called for a start failure (`:2188-2190`), a contained
  active-session failure (`:3463-3466`), and a bad/killed exit (`:3486-3490`). The failure codes
  `82` and `94` are classified as Arthur's (`:2397-2399`).
- After the contained failure returns 0, `run()` returns Home and then shows the card:
  `desktop_session.rs:1409-1418` (after `home::return_home`, `:8228`).
- `intro::show_notice` (`desktop_session.rs:8665-8687`) sets `Card::Notice` and Home's two-row card
  ("Arthur stopped responding, so I closed him." / "Type to start him again."), calls `present_slot`,
  and logs `DESKTOP notice shown arthur=failed rows=2`. `Card::Notice` is in the card enum
  (`:8431-8440`) and `close` names it (`:8623-8629`).
- The session stays usable: `run()` continues its Home loop, and `read_intent` closes any card on a key
  then processes the key (`desktop_session.rs:7853-7860`), so typing starts the next Arthur. The
  contained scenario does exactly that after every failure and expects a healthy round 13 with no
  notice (`tools/xtask/src/login_scenarios.rs:1542-1615`); the notice line is asserted for each
  contained failure (`login_scenarios.rs:1594`).
- **On screen, lock first:** when the failure happens while locked, `show_notice` paints the card into
  Home's base but the output stays the lock (`desktop_session.rs:1067-1070`, `:1193`); `unlock`
  presents the whole scene after the password (`lock.rs:520-528`), so the card is there the moment the
  owner unlocks, and the lock is not bypassed. When the failure happens unlocked, `present_slot` puts
  the card on screen immediately.

## Verification run

- `cargo check -Zjson-target-spec --package neo-init --bin neo-init` with the image-A feature set
  (`desktop-intro, desktop-clock, desktop-busy, desktop-wheel, atrium-app-icons, login,
  cap-rooted-open, power-menu, atrium-settings-store, arthur-actions, arthur-action-log,
  arthur-actions-write, arthur-contained`): **passed** (exit 0).
- `cargo test -p atrium-logic-tests arthur_ready`: **6 passed**.
- `cargo test -p xtask product_image_pairs_arthur_actions`: **1 passed**.
- `git diff --check a26a521d..1dddb2ac`: **clean**.
- No QEMU/boot run, no close-gate, no disk reclaim (docs-only RETURN, as the dispatch says).

## Boundary / not in this re-check

- The probe wait in `launch::serve` (`desktop_session.rs:6281`, `sys_wait(process, 0)` after spawning
  `MODULE_PROBE`) and the Lens bloom's blocking handshake (`:10044`, `:10062`, `:10094`, `:10113`) are
  waits on *other* processes, not on Arthur; they are unchanged and are not counted as Arthur waits here.
- Relay 594's F3 (sized `G` paired into two control WM arms that lack `arthur-contained`) is Jarvis's
  item, not one of items 1/4; I did not re-open it. The image-A product pairing is present
  (`tools/xtask/src/main.rs:9880`, `:10324`).

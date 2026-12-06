<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 575 — OT-133 lock-screen safety read (Depak)

**MODEL:** DeepSeek. **This is the security read for the OT-133 branch; Depak (DeepSeek), a
different model family from the Claude author, standing in for Muse.**

- **Reviewed head:** `a26a521db2fb75e859386500485ebe960ddbf288` on `claude/ot133-wip`, range
  `19fe8fc9..a26a521d` (13 commits, 15 files, +1077/−73).
- **Dispatch:** `Plans/DISPATCH-2026-12-06-relays-573-575-actionlog-ot133.md`, Section 575.
- **RETURN base:** `origin/main` at `5a1760909105fbec6b36468109a6fdfd2c3fdda9` (the branch was cut
  from `d70c2254d` and rebased onto current `main`); branch `codex/ot133-security-depak`. All source
  line numbers below are the reviewed head's.
- **Method:** read `desktop_session.rs`, `desktop_session/lock.rs`, `libneo/src/arthur_ready.rs`,
  the handoff/resume paths, `neo-arthur/src/main.rs`, the xtask `login_arthur_contained` scenario and
  its feature wiring at the head. **No build or gate run:** the dispatch is docs-only; I am not
  representing the scenario's own QEMU result as mine.
- **RAG:** `http://127.0.0.1:8404/health` refused. Direct reads and exact-symbol search; the RAG is a
  convenience, not a blocker.
- **Overall: FAIL on items 1 and 4. PASS on items 2 and 3.** The five points relay 514 named are
  genuinely served and bounded. The failure is a sixth wait on Arthur's session that the change left
  raw-blocking (the DS-1b LaunchCap grant), plus the missing containment of its failure code and the
  absent on-screen notice.

| # | Item | Verdict |
|---|---|---|
| 1 | With Arthur hung/crashed/hostile, the screen still locks on time and on demand, and stays locked | **FAIL** — the LaunchCap grant is an unbounded, unserved wait; a handshake first-commit wait is a 10 s unserved window |
| 2 | Nothing Arthur sends can unlock, skip the lock, or hold focus past a lock | **PASS** (the LaunchCap stall delays the lock; it does not give Arthur the route on the shipped kernel) |
| 3 | The resume path gives Arthur the keyboard only after the owner unlocked | **PASS** |
| 4 | A failure in Arthur leaves the session usable without him, and says so on screen | **FAIL** — code 82 at the LaunchCap grant ends the WM's session; the failure is serial-log only, not on screen |

## 1. FAIL — a sixth wait on Arthur's session is still raw blocking: the LaunchCap grant

The five relay-514 points are covered: the handshake (`Link::served(ARTHUR_HANDSHAKE_NS)`,
`desktop_session.rs:2369-2373`), `G`/`M` (`arthur_ready`, `:2241-2269`), the handoff (`:2494-2513`),
the mailbox (`resize::mint`, `:2560-2576`), Home's resume (`:7982-7994`) and the exit wait
(`wait_arthur`, `:2297-2334`). Each is bounded and runs `serve_wait`/`lock::service` between tries.

**The gap is the DS-1b LaunchCap grant, between the handoff's `D` and the mailbox.** `arthur_session_turns`
calls `launch::mint` with no link and no scene (`desktop_session.rs:2549-2553`). `launch::mint` then calls
the free function `grant_surface(session, client_end)` (`:6059-6060`), which is `grant_over` (`:6287-6298`):
a blocking `sys_send(session, b"O")`, `recv_control(session, b'R')`, `sys_grant`, `recv_control(session, b'A')`.
The `recv_control` used here (`:6446-6461`) loops on `EAGAIN` with only `lock::guard_input()`; it never
calls `lock::service`. `guard_input` (`lock.rs:294-310`) sets `LOCKED`/`PAINT_PENDING` and activates the
WM's own focus, but the paint and the password tick live in `lock::service` (`lock.rs:268-292`), which this
wait never reaches. `sys_send(b"O")` can block before even `guard_input` runs (the CP-57 rendezvous send).

**Concrete input.** Arthur sends the handoff `D` (`neo-arthur/src/main.rs:1945`) and then stops reading
(his very next step is `recv_launch_cap`, `main.rs:1150-1156`). The WM leaves `hand_over` and parks in
`grant_surface`. Then:

- **Super+L:** on the shipped kernel `sak-lock-route` latches the route, but no `LOCK prompt=password` is
  drawn and no `tick` ever reads the password, so the screen keeps Arthur's last frame and cannot be
  unlocked. On the WM-only fallback (`lock::arm` took the `route=wm` path), Super+L is not serviced at
  all, because neither `guard_input` nor `service` runs while the WM is in the blocking send.
- **Idle lock:** `due()` is not checked while blocked in `sys_send`; if the wait reaches `recv_control`,
  `guard_input` locks the input but still cannot paint, so the prompt never appears.
- **No bound:** there is no deadline in `grant_surface`, and Arthur is never ended. The WM stays there
  until Arthur answers or the channel closes.

This is not one of the scenario's legs. `CONTAINED` (`tools/xtask/src/login_scenarios.rs:1470-1552`) has
`h, g, m, d, r, y, x`; the LaunchCap grant sits between `d` and `r` and has no leg, so
`login_arthur_contained` can pass while this wait is unbounded.

**Secondary, same class but bounded:** the handshake's first commit goes through `handle_commit` with
`serve = None` (`desktop_session.rs:3439, 3448`), so that wait does not serve the lock for up to
`ARTHUR_HANDSHAKE_NS` (10 s, `:2224`). A hostile Arthur can stall there after `ImportAttach`; the lock
then waits out the whole 10 s before the containment returns Home. The handshake's other steps do serve
the lock.

The fix shape is the one already used for the mailbox: pass the served link/scene into `launch::mint`
and use `Link::served(ARTHUR_STEP_NS).grant_over(Some(scene), session, client_end, FULL_CHANNEL_RIGHTS)`
(the same `Link::Served::grant_over` at `:1622-1640`); do the same for `handle_commit`'s first receive and
reply, or pass `Some(scene)` through `connect`'s handshake link.

## 2. PASS — Arthur's messages cannot unlock, skip the lock, or keep the route past a lock

- The only `LOCKED.store(false)` is in `unlock` (`lock.rs:482-486`), reached only from `attempt`
  (`lock.rs:427-480`) after `login::check_password` succeeds. `attempt` is fed only by `tick`
  (`lock.rs:380-425`), which reads the WM's own focus (`wm_focus`, `lock.rs:227-232`).
- Arthur holds only an ACTIVATE-only focus handle: the handshake proves its read side is refused
  (`desktop_session.rs:2086-2090`), so he cannot type into the lock or call the unlock path.
- `Link::Served`'s `retry` (`:1516-1545`) only runs `lock::service`; no message path sets the lock
  state. `WM_FAULT` is used to keep a WM failure from being reported as Arthur's (`:1482-1495`).
- Route changes go through `home::swap_to` (`:8022-8030`), which calls `lock::defer_route`
  (`lock.rs:213-222`) and makes no activation while locked; the kernel's `sak-lock-route` also latches
  the route at Super+L. A hostile `G`/`M`/mailbox/`D` is either consumed by a served wait or fails as
  his code; it cannot unlock or take the focus during a lock.

The LaunchCap block in item 1 **delays** the lock and the paint; it does not hand Arthur the route on
the shipped kernel (the kernel latch has already moved it to the WM's focus). On the WM-only fallback
it is a real hold-past-Super+L, which is part of why item 1 is a fail.

## 3. PASS — resume activates Arthur only after the owner has unlocked

`home::resume`'s only activation is `swap: || swap_to(activator, 77)` (`desktop_session.rs:7959`).
`swap_to` (`:8022-8030`) first calls `lock::defer_route` (`lock.rs:213-222`): while `locked()` it stores
`ROUTE` and returns `Ok(())` without calling `sys_input_focus_activate`. The stored `ROUTE` is activated
only in `unlock` (`lock.rs:482-520`), after `attempt` has verified the password (`lock.rs:427-480`).
The `present` step can call `scene.set_focused(true)`, but it cannot make the keyboard route; that is
`swap`/`unlock` alone.

Concrete check: lock the screen while Home is held, then submit an intent. `swap_to` returns without
activating Arthur's activator; the route is restored only by the password path. The same holds for the
`d` and `y` served waits.

## 4. FAIL — one Arthur failure still ends the session, and no failure is reported on screen

**(a) No on-screen notice.** `log_arthur_failed` (`desktop_session.rs:2283-2288`) builds a `Line` and
`.emit()` (`:6541-6543`), which is `log` → `sys_write(1, ...)` (`:6503-6504`), the serial console. The
return path is `clients.slots[ARTHUR] = None` followed by `home::return_home` → `show_home`
(`:8124-8160`, `:7625-7660`), which has no notice field or message. Concrete input: hang Arthur at the handshake
(the scenario's `h` leg, `login_scenarios.rs:1544`). After the 10 s bound the serial says
`DESKTOP arthur failed code=5 contained=1` and the screen is Home, but nothing on screen says Arthur
failed. (If "says so on screen" was intended as "the screen returns to Home", this sub-item is
satisfied; as written it is not.)

**(b) A LaunchCap-grant failure is not contained.** `launch::mint` returns `82` when `grant_surface`
fails (`:6059-6060`). `arthur_failed_starting` (`:2346-2350`) lists `5 | 7..=13 | 16..=21 | 23 | 31 |
35 | 50..=52`, plus `94`; it does not list `82`. So `if !serving && arthur_failed_starting(code)`
(`:2169-2173`) does not turn it into `return 0`, and `arthur_session_turns`'s
`Err(code) => return take_wm_fault().unwrap_or(code)` (`:2384-2386`) plus the outer
`if code != 0 { return code; }` (`:1395-1400`) ends the WM's session rather than going back to Home.
Concrete input: Arthur sends `D`, then its session closes (crash) before `R`/`A`; `grant_surface`
returns false and the desktop ends. Treat `82` as Arthur's failure (it is his grant ack that failed),
or route the grant through the served link so it reports `94`-like.

**What does pass in item 4:** a failure at the five named points ends Arthur alone and returns Home —
`arthur_failed_starting` covers the handshake/`G`/`M`/handoff codes, `94` covers the served mailbox,
`end_arthur` kills and reaps (`:2273-2278`), and the session clears his slot (`:3390-3420`). The
`x` leg's kill-past-grace also returns Home (`wait_arthur`, `:2297-2334`; the final `_` arm logs code
30 at `:3414-3420`).

## Notes (not fails, but worth reading before the PR)

1. **The constants differ from the THINK's table.** `ARTHUR_HANDSHAKE_NS` is 10 s and
   `ARTHUR_STEP_NS` is 5 s (`desktop_session.rs:2224-2228`), while THINK §2 says `HANDSHAKE_NS` 2 s and
   `DISCARD_NS` 1 s. The lock is served on those waits, so the longer bound only delays declaring a
   hung Arthur dead — except at the unserved first-commit/LaunchCap waits above, where it is
   user-visible.
2. **Add the missing stall legs.** A LaunchCap leg between `d` and `r` (Arthur reads the handoff `D`,
   then never reads `O`/sends `R`) and a first-commit leg (after `ImportAttach`, before `Commit`) would
   fail now and would pin the fixes. Without them `login_arthur_contained` does not exercise the two
   gaps this read found.
3. **`arthur_ready` itself is sound.** `load_bound_ns` clamps to `MODEL_BYTES_MAX` and saturates
   (`userland/libneo/src/arthur_ready.rs:36-45`); a bare `G` is bounded as 4 GiB
   (`ready_bound_ns`, `:47-52`), and `decode_ready` rejects wrong lengths (`:62-75`). The KAT
   (`tools/atrium-logic-tests/src/arthur_ready_kats.rs`) pins the THINK's table and the hand-laid `G`
   bytes.
4. **`WM_FAULT` is the right shape:** a `serve_wait` failure in a served link records the WM's code and
   returns `EIO` (`desktop_session.rs:1529-1541`), and the callers take it before reporting the client's
   code (`:2245`, `:2496`, `:3331`), so a WM fault is not mislabelled as Arthur's.
5. **RAG was down** at `127.0.0.1:8404`; no impact on this read.

**Verdict: FAIL on items 1 and 4; the branch should not go to PR until the LaunchCap grant is served and
bounded, `82` is contained, and the failure has an on-screen notice (or the PM confirms Home-only is the
intent).**

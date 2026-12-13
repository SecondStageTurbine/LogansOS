<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Return: WM park H2/H6 design read (Chad)

Reviewed Seat J's docs-only note at `claude/wm-park-notes` commit
`f7d6eb510`, and the cited `userland/neo-init/src/desktop_session.rs` and
kernel code at that same commit. This is a design read; no implementation was
built.

## H2 — serve clients while Home is in front

1. **FAIL — the HOLD list is incomplete.** `Request::OpenWith` is marked HOLD,
   but `apps::turns` calls `open_with::take` before the later `hold_open_with`
   deferral. `take` receives Files' file capability with `recv_grant`, checks
   it, and logs the grant before the launch is held. That is authority transfer
   while Home is shown, contrary to the no-grants rule. Gate/defer the request
   before `open_with::take`, or explicitly exclude and justify this grant.
   References: note §H2 table and shape (`docs/NOTE-2026-12-07-wm-park-h2-h6.md:113-120,134-143`);
   turn dispatch (`userland/neo-init/src/desktop_session.rs:5691-5703`), grant
   receive (`:6599-6610`), and deferred launch (`:5771-5794`).

2. **FAIL — the resume-front invariant is assumed, not established.** The
   proposal describes setting `apps.front = ARTHUR` from `end`, but has no
   explicit assignment/saved-front step on the ordinary Yield/resume path.
   `Request::Yield` is accepted from Arthur's channel and settles Arthur while
   `apps.front` can still name another client; `home::resume` routes input back
   to Arthur without updating that field. Sequence: client X is front; Arthur
   sends Yield; X remains alive throughout Home; Arthur resumes. The route is
   now Arthur's while `apps.front == X`, so X is still treated as shown (and
   its commits can be presented). Record/restore the intended front explicitly
   at Yield/resume. If the front client dies while Home is shown, the Behind
   path must remove it and set the resume front without calling `fall_back` or
   `switch`; `end` currently calls `fall_back` whenever the ended client is
   front. References: note §H2 table/shape (`docs/NOTE-2026-12-07-wm-park-h2-h6.md:109-110,134-138`);
   Yield and resume (`userland/neo-init/src/desktop_session.rs:3393-3445,3461-3469`),
   `end`/`fall_back` (`:6330-6374`), and front assignment (`:6236-6252`).

3. **PASS, provided thaw is ordered after the final behind-Home turn.** The
   window set's frozen `commit_damage` returns no present region; the commit
   still copies pixels, and `win_remove` drops damage while frozen. Thaw
   repaints the entire screen from the current set, so an app removed before
   thaw cannot contribute a half-applied or stale commit. The proposal puts
   thaw at resume, which gives the required ordering if all Home loops stop
   serving before thaw. References: note §H2 shape (`docs/NOTE-2026-12-07-wm-park-h2-h6.md:138-143`);
   commit copy/present (`userland/neo-init/src/desktop_session.rs:3842-3873,12400-12440`),
   removal (`:12293-12309`), and thaw (`:12312-12338`).

4. **PASS by the proposed bounded-turn design.** `turns` caps requests per
   client at `TURN_REQUESTS`, iterates a finite client table, and reaps with
   `WNOHANG`; the Home loop consumes its own input one event at a time. A
   readable client can make the wait return immediately, but cannot prevent
   the next Home iteration from checking Home input. `OpenWith::take` also has
   a bounded retry deadline. Keep the Home input check on every pass and do
   not add an unbounded client wait. References: note §H2 shape
   (`docs/NOTE-2026-12-07-wm-park-h2-h6.md:140-143`); bounded turn and reaping
   (`userland/neo-init/src/desktop_session.rs:5657-5660,6377-6405`), Home input
   (`:8531-8589`), and bounded OpenWith exchange (`:6564-6571`).

5. **FAIL — the H2 scenario only tests the SERVE side.** Two commits answered
   without presentation and a client exit/reap can fail if serving is absent
   or a commit leaks to the screen. Nothing in the scenario attempts a HOLD
   action, so it passes even if `OpenWith` launches behind Home, a queued
   switch changes the front, or input is handed to an app. Add a second phase
   during the same Home hold: have Files issue OpenWith and assert no grant or
   launch, and queue a front-changing action/input attempt and assert no route
   or front change; then verify the held action is handled or dropped according
   to policy after resume. Reference: note §H2 proposed scenario
   (`docs/NOTE-2026-12-07-wm-park-h2-h6.md:144-150`).

## H6 — SAK wait when pointer claim fails

6. **FAIL — the kernel-kind description omits gates and overstates the EPERM
   case.** The `WAIT_KIND_SAK` arm is compiled under `atrium-pointer-forward`
   inside the `wait-multiplex` implementation; pointer-forward alone does not
   imply `wait-multiplex`. Also, that arm calls `caller_holds_input_system`.
   Thus a pointer claim failing `EPERM` because the WM lacks that authority
   does not mean the SAK wait is answered: the probe returns `EPERM`, and
   `SYS_INPUT_SAK_TAKE` checks the same authority. Finally, `atrium-sak`
   without pointer-forward fills the latch but has no `SYS_INPUT_SAK_TAKE`
   dispatch (that syscall is also gated by pointer-forward), so a tick cannot
   consume it. A supported pointer-forward `WAIT_KIND_SAK` probe itself is
   read-only: wait-any calls `sak_pending`, while only `take_sak` clears the
   latch, so the probe does not consume the pending key. References: note §H6
   kernel kinds/proposal (`docs/NOTE-2026-12-07-wm-park-h2-h6.md:37-67`);
   wait gates and authority (`kernel/src/arch/x86_64/syscall.rs:7193-7240,7225-7229`;
   read-only check/take (`kernel/src/atrium/focus.rs:812-822`)),
   feature dependencies (`kernel/Cargo.toml:1100-1125`), and take dispatch/
   authority (`kernel/src/arch/x86_64/syscall.rs:1464-1471,10597-10609`).

7. **FAIL — the false-probe tick is not a complete fallback.** In the
   `sak-lock`/no-pointer-forward kernel row, the latch can fill, but the take
   syscall is `ENOSYS`; the proposed condition explicitly skips the tick in
   that case, and enabling a tick would still not give the WM a way to take
   the chord. In the pointer-forward/`EPERM` case, ticking likewise cannot
   take the chord because the syscall returns `EPERM`. The SAK latch is
   level-pending until taken, so a 50 ms poll would not miss a press in a
   configuration where both latch production and take are available, but the
   proposal has not established that for its false-probe cases. Concrete
   sequence: boot with `sak-lock` and without `atrium-pointer-forward`, send
   Super+L, and wait; the latch fills, but `sys_input_sak_take` is unavailable,
   so no tick can engage the lock. References: note §H6 rules 2–3
   (`docs/NOTE-2026-12-07-wm-park-h2-h6.md:63-67`); kernel syscall gates
   (`kernel/src/arch/x86_64/syscall.rs:1464-1471,10600-10608`) and feature
   dependencies (`kernel/Cargo.toml:1100-1125`).

8. **PASS for the stated claim-failure regression; it does not cover the
   fallback.** On a pointer-forward kernel with the input-system authority
   retained, forcing `Pointer::claim` to return `None` (for example, an
   existing route / `EEXIST`) leaves `WAIT_KIND_SAK` supported. After a quiet
   idle, Super+L should wake the SAK item and lock well before the idle-lock
   deadline; the pre-change code omits the SAK item when `pointer` is `None`,
   so the scenario can fail on the old behavior. This is a discriminating
   regression test for that path, but it does not validate the false-probe
   tick path identified in item 7. Reference: note §H6 proposed proof
   (`docs/NOTE-2026-12-07-wm-park-h2-h6.md:70-72`).

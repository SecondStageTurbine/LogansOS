<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: WM Yield-front re-check (Janus)

Reviewed `claude/wm-yield-front`, `92f4ef15d..955aef71b` (one commit), as named in relay 797. The target branch tip was the named commit when fetched.

1. **CLOSED — mechanism and placement remain as found.** Arthur's session processes the Yield after settling, then calls `apps::arthur_front_at_yield` before `home::hold` (`userland/neo-init/src/desktop_session.rs:3445-3455`). The session's turns can switch the front before it reads Arthur's Yield; the helper corrects that final switch. No app turn runs between the helper and Home holding the route.

2. **CLOSED — the stale Terminal chip is refreshed at Yield.** The helper sets `apps.front = ARTHUR`, logs `via=yield`, retitles, and calls `refresh_chips` before returning (`userland/neo-init/src/desktop_session.rs:6195-6206`). `refresh_chips` derives each app look from `apps.front`, changes Terminal from `Front` to `Background`, and emits that look (`:6000-6027`). Thus the required chip state is reached before `home::hold` (`:3451-3455`).

   The tightened `yield_front_checks` requires, in order, the Yield-front marker, the Terminal background look, and Home's hold (`tools/xtask/src/main.rs:28800-28811`; it also checks the visible sequence at `:28787-28799`). Against `92f4ef15d`, the helper has no `refresh_chips` call, so the Terminal look stays `Front` until a later `turns`; the background-look line cannot satisfy the required before-hold sequence. Against `origin/main`, the Yield-front marker is absent (the Yield correction is not present), so the ordered check fails at that earlier requirement. This is a source/predicate re-check; I did not run the boot scenario or QEMU.

   The call is safe here: it occurs before `home::hold` and does not swap the input route (`:3451-3455`, `:6205-6206`). It repaints and presents only the Spine when a look changed (`:6017-6025`); Home does not yet hold the route. The later end-of-turn refresh sees the already-updated look and performs no second repaint or look change (`:5873`, `:6003-6025`). Retitling presents only its title damage, when Home is not showing (`:6125-6130`), so it does not duplicate the Spine draw.

3. **CLOSED — resume assertion remains sound.** No client turns run while Home holds and reads the intent; resume gives the route back to Arthur without changing the front, and the assertion follows resume in the same path (`userland/neo-init/src/desktop_session.rs:3454-3475`, `:8831-8904`). A client's death or a launch behind Home cannot change `apps.front` in that interval.

4. **CLOSED — scenario still covers the visible symptom and test-only delay.** The HID sequence arranges the Terminal switch after Arthur reads Esc and before the WM reads Yield (`tools/xtask/src/main.rs:1162-1184`); the tightened checks now require the background chip look before Home holds (`:28800-28811`). The two-second Arthur delay remains gated by `yield-delay-test` (`userland/neo-arthur/src/main.rs:1614-1622`), enabled for the dedicated xtask scenario (`tools/xtask/src/main.rs:11194-11200`), and absent from default features (`userland/neo-arthur/Cargo.toml:33`).

5. **CLOSED — overlap with PR #206 remains as found.** `drop_latched` and the front correction are independent operations in the Yield path; either ordering still leaves Home to take the route next. This one-commit delta does not alter that interaction (`userland/neo-init/src/desktop_session.rs:3445-3455`).

6. **CLOSED — no new unrelated change.** The commit adds the helper refresh and tightens the existing scenario's expected order and wording (`userland/neo-init/src/desktop_session.rs:6183-6206`; `tools/xtask/src/main.rs:1162-1170,28761-28811`).

No tests, build, or QEMU run. The local RAG health endpoint was unavailable; this review used direct source reads. No throwaway worktree or build output was created, so there was nothing to remove.

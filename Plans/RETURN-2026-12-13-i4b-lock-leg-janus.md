<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 991 — janus

Reviewed the dispatched endpoints, not the moved branch tips:

- `claude/ot127-i4b-lens-spring` at `ef22fc67b` (`11f251ba0..ef22fc67b`)
- `claude/ot127-i4b-think` at `3bd340e50` (`8c3b3c1e8..3bd340e50`)

## 9. Lock scenario — PASS

- **Order: PASS.** `userland/neo-init/src/desktop_session/lens_spring.rs:224-229` checks `requested_or_locked()` before the next frame and emits `spring_cut(b"lock")`; `userland/neo-init/src/desktop_session/lock.rs:341-347` then engages the lock. The host checker requires and verifies `DESKTOP spring cut reason=lock` before `LOCK locked` at `tools/xtask/src/login_scenarios.rs:2424-2436,2443-2455`.
- **No frame after hold through unlock: PASS.** The checker rejects any `DESKTOP spring frame` from the hold through `LOCK unlocked` at `tools/xtask/src/login_scenarios.rs:2457-2468`. The held state also returns before stepping at `userland/neo-init/src/desktop_session/lens_spring.rs:230-233`.
- **Two locked captures compared: PASS.** `cap0.ppm` and `cap1.ppm` are read and compared byte-for-byte at `tools/xtask/src/login_scenarios.rs:2470-2478`; the scenario takes them two seconds apart at `tools/xtask/src/login_scenarios.rs:544-564`.
- **Test-only hold and no product-path change: PASS.** The hold is isolated as `desktop-spring-hold-test` and `lock-spring-test` at `userland/neo-init/Cargo.toml:203-205,431-434`. The widened `cfg`s only add that test feature in the Arthur bookkeeping at `userland/neo-init/src/desktop_session.rs:2665-2670` and lock test teardown at `userland/neo-init/src/desktop_session/lock.rs:628-664,767-809`; the kernel wiring is test feature selection at `kernel/Cargo.toml:1299-1300` and `kernel/src/test_harness.rs:564-565`.
- **Mutation control: PASS/fair.** The reviewed commit message records that removing the tick lock cut and the three lock-path guards caused the plane guard to cut with `reason=repaint` after `LOCK locked`, making the order check fail. This is a fair control for the ordering assertion.
- **Adequacy with stated limit: PASS, with limitation noted.** The hold itself suppresses frames, so it cannot independently prove that a missing lock cut would not produce a frame. The order check is the effective detector for that mutation, and it catches the missing cut before `LOCK locked`; together with the no-frame interval and equal captures, this adequately proves the lock leg’s stated property. It does not constitute an independent runtime proof that the hold cannot mask every possible missing-cut defect.

## 10. Prior art — PASS

Section 6b is present at `docs/THINK-2026-12-13-interface-i4b-lens-spring.md:315-340`. It contains the project table, licence, last commit SHA/date, design-only/no-vendoring statement, and the GPL project (`niri`) explicitly marked “Not read: GPL” at lines 324-330 and 338-339.

I checked two rows against raw upstream sources:

- Flutter: raw commit API reports full SHA `13b903dafb14e67ca2bcd693aeddcccc4588d378` and `2026-12-13T09:51:25Z`; the raw `LICENSE` is BSD 3-Clause, and the raw `AnimationController` contains the value/velocity spring construction. This agrees with the table’s `13b903daf`, `2026-12-13`, and BSD-3-Clause.
- AndroidX: raw commit API reports full SHA `e644fd530e4dac02ea41359ffc29d00ff118ba14` and `2026-12-13T10:37:08Z`; the raw `LICENSE.txt` is Apache 2.0, and raw `SpringAnimation.java` contains `animateToFinalPosition`, `mPendingPosition`, and carried value/velocity update logic. This agrees with the table’s `e644fd530`, `2026-12-13`, and Apache-2.0.

## Runs and cleanup

I ran `git fetch origin`, inspected the exact commit ranges and diffs, read the relevant source files directly, and checked the two upstream raw sources. I did not run QEMU, a kernel build, or the scenario; these are static/light re-check results. The semantic-search health endpoint was unavailable, so no RAG query was used. No throwaway checkout, build output, or other cleanup artifact was created; nothing was removed.

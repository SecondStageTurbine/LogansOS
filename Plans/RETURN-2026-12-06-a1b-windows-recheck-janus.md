<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Return: a1-windows sizing re-check (Janus)

Reviewed `claude/a1b-windows` at `851b55092420e4c0f4eee9dbb15484d16c623c29`, against the requested comparison base `40197bed5` (the rebased tree is identical to reviewed `4e3131255`).

## Result: PASS

- `userland/neo-atrium/src/windows.rs:194-201`: `frame_size` returns `Option` and uses checked additions for both width and height.
- `userland/neo-atrium/src/windows.rs:303-306,334`: cascade GLOW additions are checked; `open` maps an unrepresentable frame and any frame that cannot fit to `Refused::NoRoom` before insertion or focus changes.
- `userland/neo-atrium/src/windows_tests.rs:538-565`: `a_size_that_cannot_be_framed_has_no_room` covers `usize::MAX` in either dimension, the largest overflow sizes, one pixel too wide/high, and the largest fitting client (1792 x 974), including its frame geometry.
- Baseline `cargo test -p neo-atrium windows` on `851b55092`: **21 passed, 0 failed**.

## Mutation re-run

Performed each recorded mutation separately in a disposable worktree at `851b55092`, running `cargo test -p neo-atrium windows` each time, then restored the source. All five mutations failed the documented KATs:

| Mutation | Observed failing KATs |
|---|---|
| M1 generation filter removed | `a_dead_generations_commit_presents_nothing`; `removal_ends_every_reference_to_that_generation` |
| M2 frame subtraction used instead of client rect | `a_commit_repaints_only_what_shows`; `two_clients_above_fragment_what_shows`; `uncovered_takes_away_the_client_rects_above` |
| M3 frozen guard removed | `a_frozen_set_changes_nothing_but_an_ended_client` |
| M4 focus sampled after minimise | `minimise_and_restore` |
| M5 width checked add changed to wrapping add | `a_size_that_cannot_be_framed_has_no_room` (observed wrapped frame width 15 versus expected `None`) |

## Dispatch note

The requested `git show origin/main:Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md` yielded a dispatch for Arthur store follow-ups. Its `BRANCH` and `RETURN` name different paths and it contains no a1-windows instructions. This return follows the concrete a1-windows branch and return path specified in the relay message.

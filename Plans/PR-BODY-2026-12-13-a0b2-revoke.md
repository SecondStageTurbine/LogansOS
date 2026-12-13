<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# PR body draft: OT-125 A0b-2, the owner's revoke from the grants view

*(Branch-local draft for the PM. Not opened. Tier: `full-alone`, a batch of one.)*

## What this does

The owner can revoke a standing grant from "What Arthur holds" (the grants view). The revoke removes the grant from
the durable record first, then revokes any capability lent from it, then logs `GrantRevoked`. When a step fails, the
grant keeps a row the owner can retry, and the history never shows a grant revoked that isn't.

Design and state model: `docs/THINK-2026-12-04-arthur-acts-A0b2.md` §1, §1a and §1c. §1c is the authority.

## The state model (THINK §1c)

- **A grant is its exact (scope, path, rights)** (Atlas 951 F1). Recording is an upsert on that identity, and a revoke
  removes only that grant (`grant_store::holds_grant`, `grant_store::revoke_grant_exact`). An entry for the same path
  with other rights is a different grant, never merged with it or revoked along with it.
- **At most one obligation per grant**, of one of two kinds:
  - `CapOwed { cap, grant, record_durable }`: evidence about that exact lent cap only;
  - `RecordOwed { grant }`: evidence about the record only, never about a capability, and above all not a later one.
- **Created** only by a hand revoke that fails partway. **Ended** by:
  - a hand revoke that finds the record, re-read, lacking the grant;
  - the owed cap going, by any path, when the re-read record lacks the grant;
  - the owner recording the grant again, but only when `record` returned true and the log took `AllowedAlways`
    (Atlas 951 item 4).
- **`GrantRevoked` is logged exactly once**, by the event that ends the obligation with the record verified to lack
  the grant. The obligation is removed before the append.
- **`from_log`** marks every active entry of a revoked grant as revoked, so a re-granted grant revoked once shows
  revoked in the history.
- **Capacity:** eight slots. A new revoke is admitted only with a free slot (`Busy` otherwise, before anything is
  touched), so a failure always has room for its obligation.

## Tests first

Each reviewer finding became a test that failed on the code before its fix:

| Finding | Test | Failed before as |
|---|---|---|
| Atlas 898 F1a: a `RecordOwed` took a later Once grant | `login_grants_revoke_once` | the Once cap revoked; Arthur's read refused |
| Atlas 898 F1b: two obligations for one grant, logged twice | `login_grants_revoke_overlap` | a second `GrantRevoked` |
| PM 898: the view and history disagree on a re-grant | `a_regranted_grant_revoked_once_is_revoked` (host); `login_grants_revoke_regrant` | the history showed the re-grant active after the revoke |
| Atlas 934 R1: a re-pick appended a duplicate entry | `login_grants_revoke_upsert` | `GRANTS fill rows=3 standing=3` |
| Atlas 951 F1: the upsert merged grants with different rights | `an_upsert_never_merges_different_rights`, `a_revoke_takes_only_the_exact_grant` (host, `tools/arthur-grant-logic-tests`) | the scope-and-path rule merged and revoked the other grant |

## Scenarios (local QEMU, all pass on `64ce2deca`)

- `login_grants_revoke`: the owner's revoke of a standing grant, end to end;
- `login_grants_revoke_done`: the owed cap goes at DONE;
- `login_grants_revoke_early`: the early (`.new` write) failure;
- `login_grants_revoke_once`: F1a;
- `login_grants_revoke_overlap`: F1b;
- `login_grants_revoke_regrant`: the re-grant;
- `login_grants_revoke_upsert`: R1;
- the five crash cuts: `_crash_new`, `_crash_unlinked`, `_crash_renamed`, `_crash_undrained`, `_crash_revoked`.

Host: `arthur-grant-logic-tests` 26 passed; xtask 275 passed; clippy `-D warnings` and fmt clean.

## Reviews that cleared it

| Relay | Reviewer | Result |
|---|---|---|
| 720, 721 | Janus, Depak | the order (record first, then cap, then log); a refused cap revoke is `Failed` |
| 735, 736 | Janus, Depak | power-cut-safe record replace; per-cap pending |
| 754, 755 | Janus, Depak (and Seat M) | a mark never skips the record; every revoke clears marks; `Busy` |
| 893 | Atlas | F1: the cap going is no proof of the record |
| 898 | Atlas, PM | the §1c state model written before the code; F1a, F1b, the re-grant |
| 934 | Atlas | R1: recording is an upsert |
| 951 | Atlas | F1: exact identity; item 4: what re-recording proves |
| 968 | Atlas | **clear by source**, `be4f91e51` through `64ce2deca` |

Janus (Codex) and Depak (DeepSeek) are cross-family against the Claude author; the PM routed the Atlas relays.

## Not in this PR

**B-21** (`docs/BACKLOG.md`): a revoke the WM finished but couldn't log (the WM stopped between the record's removal
and the log append) shows the grant active in "What Arthur did" while the grants view has no row for it. That is the
safe direction (the grant is gone; nothing is lent from it). The fix, a start-time comparison of the record with the
log, is a separate item.

## Weakened anything?

No test, budget, timeout or guard was weakened. One control scenario's script was changed so it follows its pair's
steps (the same first-try failure and a generic result step); it had hung on a prompt its pair never shows. Its check
is unchanged.

## Stacking

This branch carries Seat M's OT-127 I1 WM integration (`claude/ot127-i1-caps-wm`: Super+G, the grants panel, the
confirm panel), which the grants view is drawn in. That work isn't on main, and no open PR contains all of it
(#240, #225 and #226 hold parts). This PR lands after it, or together with it; see the RETURN to the PM.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

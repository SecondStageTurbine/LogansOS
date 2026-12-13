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

No test, budget, timeout or guard was weakened. One control changed: `arthur-actions-revoke-record-control`, the
control of `login_grants_revoke`. Its first revoke now fails as the scenario's injected fsync failure makes the real
one fail, and the script's step after the retry accepts any result. Both changes only let the control reach the step
it is meant to fail on.

**Why that isn't a weakening:** the control must still fail on the same thing as before. It leaves the read entry in
the record, so Arthur's next read is lent from the record and the picker the scenario waits for
(`PERMISSION picker action=read path=/neofs/todo.txt`) never opens. The checks also still require the retry's result
to be `not-found`, which the control can't produce. Before the change it hung one prompt earlier, which proved
nothing about the record.

## Stacking, and the commits that are this build

This branch also carries Seat M's OT-127 I1 WM integration (`claude/ot127-i1-caps-wm`: Super+G, the grants panel,
the confirm panel), which the grants view is drawn in. PM decision (2026-12-13): that work lands first, on its own.
This build is then **rebased onto main by replaying exactly the commits below, in this order**, so its diff is only
what its reviewers cleared. The PM checks the result against this list by patch-id (`git patch-id --stable`).

Seat M's branch already contains commits 1–5: its merge `6ffc2c7bb` took this branch at `73d3c2f7a`, and
`398a54490` took `327e66fe7`. If Seat M's PR lands with them, the replay starts at commit 6. If it lands without
them, all 17 are replayed.

| # | Commit | Title | Already in Seat M's branch | patch-id |
|---|---|---|---|---|
| 1 | `3466dab5ee70` | A0b-2 (WIP, stacked on #154): what a hand revoke does, as a host-tested plan | yes | `aed5434bb424` |
| 2 | `fa89a12cdbb7` | A0b-2 (WIP): the view model's history from the action log | yes | `4a8ebaa7c3d5` |
| 3 | `1e69004ca877` | A0b-2 THINK: the seam as agreed with Seat M | yes | `c5d4073a5324` |
| 4 | `73d3c2f7a6a7` | A0b-2: the grants view's rows and the hand revoke (Seat M's seam) | yes | `b4adc6222b3b` |
| 5 | `327e66fe70f0` | A0b-2: collapse the hand revoke's nested if (clippy::collapsible_if) | yes | `887149b19fc1` |
| 6 | `c081ae2089d3` | A0b-2 check 4: login_grants_revoke, the owner's revoke from the grants view | no | `0f4bf363c987` |
| 7 | `d59b0e4455e3` | A0b-2 check 4: the log is listed after the boot test's end line | no | `23eca7e70730` |
| 8 | `8fd6721e9357` | A0b-2: a refused cap revoke is reported Failed; NAL1 oracle for the revoke records (Janus 720) | no | `35d004d33c06` |
| 9 | `8d694e406409` | A0b-2: durable removal first, then the cap, then the log (Depak 721 F1, F2) | no | `64959f9f79d4` |
| 10 | `d1fe2a982061` | A0b-2: power-cut-safe record replace, per-cap pending, own refusal detail (Janus 735, Depak 736) | no | `8ca132b37c6c` |
| 11 | `03a56e64dd69` | A0b-2 revoke round 3: a mark never skips the record, every revoke clears marks, Busy (Janus 754, Depak 755, Seat M) | no | `dc49b344e389` |
| 12 | `be4f91e51ac3` | A0b-2 revoke: the cap going is no proof of the record (Atlas 893 F1) | no | `42ff78108692` |
| 13 | `3d5f87b64811` | THINK A0b-2 §1c: owed revokes as a state model, before the code (Atlas 898) | no | `a3cf3d661e8a` |
| 14 | `4c1b5bc34d94` | A0b-2 revoke §1c tests first: F1a, F1b, the re-grant (Atlas 898, PM) | no | `3c2355a9bae4` |
| 15 | `517f32eee9a6` | A0b-2 revoke §1c: obligations per grant, two kinds (Atlas 898, PM) | no | `67b5a1daac7f` |
| 16 | `beb71f0ddc3d` | A0b-2 revoke: recording a grant is an upsert, one row per grant (Atlas 934 R1) | no | `d81bda91a850` |
| 17 | `64ce2deca9a1` | A0b-2 revoke: a grant is its exact scope, path and rights (Atlas 951 F1) | no | `6002af7aafc9` |

Not part of the replay: the merges `812c02517` and `398a54490`, and Seat M's commits, which land with Seat M's PR; and
this file's own commit.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

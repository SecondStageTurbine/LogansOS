<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Draft PR body: OT-127 I1, the grants and confirm panels and Super+G, as one PR

**Title:** OT-127 I1: What Arthur holds (host panels, Super+G in the park rule, the WM's grants view), one PR

**Branch:** `claude/ot127-i1-combined`, on #238's head (the park rule). It rebases onto main once #238 lands.
**Supersedes:** #225, #226 and #240. One full-alone PR costs 2 full runs instead of about 7 for the three PRs plus a
remainder (PM decision, 2026-12-13).

---

## What each superseded PR contributes, and what cleared it

The three PRs are merged in unchanged, so every reviewed commit keeps its SHA.

| From | What | Commits (as merged) | Cleared by |
|---|---|---|---|
| #225 | I1c host: the confirm for a consequential act, drawn as a trusted panel (`neo-atrium` `confirm_panel`, feature `confirm-glass`), with its Reduce Transparency form, every-text-pixel 4.5:1 KAT and scrim | `886186118..d1a68ac98` (6) | Relays 531 and 533 (Chad), 628 (Jarvis), 677 (scrim, PASS), 691 (the rebase) |
| #226 | I1a host: What Arthur holds, the grants panel beside the Spine (`neo-atrium` `grants_panel`, feature `grants-panel`), its RT form, KAT and scrim | `e5bd5011e..d3d4d2184` (7) | Relays 525 and 534 (Atlas), 628 (Jarvis), 676 (scrim, PASS), 691 (the rebase) |
| #240 | I1a: Super+G latched and served by the WM in the one park rule (held for a reply owed to Arthur, dropped at the lock and over Home; one SAK latch take for every reader) | `8c46e6011..20306258c` (10) | Relay 612 (Chad, item 1 fixed here), relay 774 (Janus, PASS at `782e4debe`, on the park rule) |

## New in this PR, and not yet reviewed

| Commit | What |
|---|---|
| `b4aded70f` (from `6693be982`) | The WM's grants view: Super+G, once served, opens `grants_panel` modal in the WM's focus. Up and Down select, Backspace asks to revoke, Esc closes; the lock closes it. Scenario `login_grants_view`. |
| `<as rebased>` (from `8b8f58c84`) | The view draws the three revoke results Seat L's A0b-2 defines (revoked, already gone, failed closed), over the base plane. |
| `e6933a915` | A fix to `b4aded70f`: `mod grants_view` had been placed between `mod permission`'s cfg and the module, so `permission` lost its `arthur-actions` gate (images without it failed to build) and the view gained a second gate. |

The view's list and revoke are a stub seam: an empty list, and nothing to revoke. Seat L's A0b-2 revoke replaces the
stubs in Seat L's own PR, on top of this one. Seat L's five A0b-2 commits are not in this PR.

The WM half of the confirm panel (#225's host panel drawn by the WM for a consequential act) is not in this PR. It
is a later item: the hand revoke's confirm is the grants view's own selection (THINK A0b-2 §1, "the owner
confirms there"). The I1c panel belongs to Arthur's consequential acts (the §A5.1 matcher).

## Revert

A revert of this PR takes all of it: the two host panels, Super+G and the grants view.

## Tests

- **Host:** everything #225, #226 and #240 carried (the panel KATs, the 4.5:1 KATs, the park rule's pinned list,
  `neo_init_sak_latch_reads_only_in_sak_latch`).
- **Local QEMU:**
  - `login_grants_view`, `login_grants_owed`;
  - the pointer and motion sessions the WM change touches: `desktop_pointer_boot`, `desktop_motion_boot`,
    `desktop_full_boot`.
- **Close-gate:** (to be filled in).

## Gate tier

Full-alone (xtask and the test harness): one PR run plus a batch of one.

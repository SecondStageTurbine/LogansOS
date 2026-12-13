<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Draft PR body: OT-127 interface, one PR (I1 grants and confirm, Super+G, the grants view, I4a springs, I4b Lens spring)

**Title:** OT-127 interface: What Arthur holds, Super+G and the grants view; springs and the Lens bloom on a spring

**Branch:** `claude/ot127-i1-combined`, built on #238's head (the park rule). Main is merged in, and the branch rebases
onto main once #238 lands.
**Supersedes:** #225, #226 and #240, and carries I4a and I4b, which had no PR. One full-alone PR costs 2 full runs
instead of one pair per PR (PM decision, 2026-12-13).

---

## What each part contributes, and what cleared it

Every part is merged in unchanged, so every reviewed commit keeps its SHA.

| From | What | Commits (as merged) | Cleared by |
|---|---|---|---|
| #225 | I1c host: the confirm for a consequential act, drawn as a trusted panel (`neo-atrium` `confirm_panel`, feature `confirm-glass`), with its Reduce Transparency form, every-text-pixel 4.5:1 KAT and scrim | `886186118..d1a68ac98` (6) | Relays 531 and 533 (Chad), 628 (Jarvis), 677 (scrim, PASS), 691 (the rebase) |
| #226 | I1a host: What Arthur holds, the grants panel beside the Spine (`neo-atrium` `grants_panel`, feature `grants-panel`), its RT form, KAT and scrim | `e5bd5011e..d3d4d2184` (7) | Relays 525 and 534 (Atlas), 628 (Jarvis), 676 (scrim, PASS), 691 (the rebase) |
| #240 | I1a: Super+G latched and served by the WM in the one park rule (held for a reply owed to Arthur, dropped at the lock and over Home; one SAK latch take for every reader) | `8c46e6011..20306258c` (10) | Relay 612 (Chad, item 1 fixed here), relay 774 (Janus, PASS at `782e4debe`, on the park rule) |
| I4a | Interruptible springs stepped in integers (`neo-atrium` `spring`, feature `spring`): Flutter's duration-and-bounce model as a Q30 per-frame matrix, a stated integer domain, an independent oracle and KATs. Host only. | `b021d4e1b..b03759af2` (3) | Relays 919, 932 and 940 (Atlas), cleared at `b03759af2` |
| I4b note | The design: the Lens bloom driven by the spring, its cuts, the park rule's frame, the off mode, Reduce Motion, the lock leg; §6b prior art | `docs/THINK-2026-12-13-interface-i4b-lens-spring.md` at `853dca82b` | Relays 930, 941 and 955 (Janus); 991 (§6b and the scan sentence, PASS) |
| I4b build | The Lens bloom on a spring in the WM (feature `desktop-lens-spring`; off is DM-1 bit for bit): the weighted iris and frame, the guards and cuts, five scenarios (`desktop_spring_lens_boot`, `_esc_`, `_rm_`, the kill, `login_spring_lock`), the two source scans, the oracle fixture and frame strips | `b03759af2..ef22fc67b` (non-merge commits) | Relay 981 (Janus, PASS 1 to 8), relay 991 (items 9 and 10, PASS) |

## New in this PR, and not yet reviewed

| Commit | What |
|---|---|
| `b4aded70f` (from `6693be982`) | The WM's grants view: Super+G, once served, opens `grants_panel` modal in the WM's focus. Up and Down select, Backspace asks to revoke, Esc closes; the lock closes it. Scenario `login_grants_view`. |
| `aa8e6581a` (from `8b8f58c84`) | The view draws the three revoke results Seat L's A0b-2 defines (revoked, already gone, failed closed), over the base plane. |
| `e6933a915`, `8698017e4` | Fixes to `b4aded70f`: `mod grants_view` had been placed between `mod permission`'s cfg and the module (so `permission` lost its `arthur-actions` gate), then the two modules in rustfmt's order. |
| `8d9eb953f` (merge of I4b) | Three additive conflicts resolved by keeping both sides: `lock.rs` (the grants-owed test's `end_client` and the spring lock test's `end_arthur` cfg), `login_scenarios.rs` (the grants and spring scenarios in `lock()`), `neo-atrium/Cargo.toml` (the panel features and `spring`). |
| `3e8de11b7` | The composition seam I4b's wait scan caught: the grants view (`grants_view::open`) is a modal loop that serves the scene, so it cuts a moving Lens spring on entry (a `panel` cut, as permission's picker), before it takes its room from the base plane. The scan table and the I4b note's §3.3 and §3.4 tables gain its row. Compiles to nothing without the spring feature. |
| `cd634c081`, `2e64fde11` | On the I4b branch: removes 24 empty rustc crash files that `ef22fc67b` committed by mistake. They never reach this PR's tree. |

The view's list and revoke are a stub seam: an empty list, and nothing to revoke. Seat L's A0b-2 revoke replaces the
stubs in Seat L's own PR, on top of this one. Seat L's five A0b-2 commits are not in this PR.

The WM half of the confirm panel (#225's host panel drawn by the WM for a consequential act) is not in this PR. It
is a later item: the hand revoke's confirm is the grants view's own selection (THINK A0b-2 §1, "the owner
confirms there"). The I1c panel belongs to Arthur's consequential acts (the §A5.1 matcher).

## Kill switches

Each part is behind a feature whose off mode is the previous layer: `confirm-glass`, `grants-panel`, `desktop-caps`
(the view), `spring` and `desktop-lens-spring`. With `desktop-lens-spring` off, `desktop_motion_boot`,
`desktop_motion_rm_boot` and `desktop_full_boot` are unchanged in steps, checks and oracle.

## Revert

A revert of this PR takes all of it: the two host panels, Super+G, the grants view, the springs and the Lens spring.

## Tests

- **Host:** everything the parts carried (the panel KATs, the 4.5:1 KATs, the park rule's pinned list,
  `neo_init_sak_latch_reads_only_in_sak_latch`, the spring KATs and oracle, DM-1 weighted equality, the spring
  source scans).
- **Local QEMU, on this branch (`d012ca769`; the later commits are docs, main's docs and `3e8de11b7`, whose guard is
  compiled out of every one of these images but the spring ones):** all PASS: `login_grants_view`, `login_grants_owed`,
  `login_spring_lock`, `desktop_spring_lens_boot`, `desktop_spring_esc_boot`, `desktop_spring_rm_boot`,
  `desktop_pointer_boot`, `desktop_motion_boot`, `desktop_full_boot`.
- **Close-gate:** SATISFIED at `91bac6270` against main `bc1ae803b` (37 files, +7430 −70).

## Weakened

Nothing in the parts' own ranges beyond what their reviews passed. I4b's oversleep bound is two frame periods
(33 ms), because the WM clock ticks every 10 ms (relay 981 item 8, PASS).

## Gate tier

Full-alone (xtask and the test harness): one PR run plus a batch of one.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Draft PR body: OT-127 interface, one PR (the I1 host panels, Super+G's latch, I4a springs, I4b Lens spring)

**Title:** OT-127 interface: the grants and confirm panels, Super+G's latch, springs and the Lens bloom on a spring

**Branch:** `claude/ot127-interface-combined`, built on #238's head (the park rule). Main is merged in, and the branch rebases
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
| I4b build | The Lens bloom on a spring in the WM (feature `desktop-lens-spring`; off is DM-1 bit for bit): the weighted iris and frame, the guards and cuts, five scenarios (`desktop_spring_lens_boot`, `_esc_`, `_rm_`, the kill, `login_spring_lock`), the two source scans, the oracle fixture and frame strips | `b03759af2..ef22fc67b` (non-merge commits), then `cd634c081` and `2e64fde11`, which remove 24 empty rustc crash files `ef22fc67b` committed by mistake | Relay 981 (Janus, PASS 1 to 8), relay 991 (items 9 and 10, PASS) |

## Nothing new

Every commit here was cleared in its own review. The only new content is in the merge commits:
- **The I4b merge** (`4132a8b00`): three conflicts, each additive, resolved by keeping both sides:
  - `lock.rs`: the grants-owed test's `end_client` and the spring lock test's `end_arthur` cfg;
  - `login_scenarios.rs`: the grants-owed and spring arms of `lock()`;
  - `neo-atrium/Cargo.toml`: the panel features and `spring`.
  Relay 1011 checked the same resolution in the earlier assembly (`8d9eb953f`, PASS).
- **The reassembly check:** reverting the five grants-view commits (`b4aded70f`, `aa8e6581a`, `e6933a915`,
  `8698017e4`, `3e8de11b7`) from that earlier assembly (`91bac6270`) gives this branch's tree outside `Plans/`,
  `docs/` and `*.md`. The only exception is the revert's own conflict in `login_scenarios.rs`, and resolving it by
  dropping the view lines gives the same file.

**What is not here.** The WM's grants view (Super+G opening *What Arthur holds*) was taken out after relay 1011. Its
list is still a stub, so it would tell the owner Arthur holds nothing. It continues on `claude/ot127-grants-view`
against the acceptance list in `docs/THINK-2026-12-04-interface-i1-capabilities.md` §6a. Seat L's five A0b-2
commits are not here either: the revoke follows as Seat L's own PR.

**Super+G without the view.** #240's latch is behind the kernel's `sak-grants`, which no product kernel enables
(`PRODUCT_IMAGE_KERNEL_FEATURES` has `sak-lock` and `sak-lock-route` only). In a product image Super+G is not a
chord and nothing changes. In the test images that enable it, the WM takes the chord and logs
`GRANTS served view=pending`. Nothing on screen claims anything.

The WM half of the confirm panel is a later item: #225's host panel is for Arthur's consequential acts (the §A5.1
matcher).

## Kill switches

Each part is behind a feature whose off mode is the previous layer: `confirm-glass`, `grants-panel`, `sak-grants`,
`spring` and `desktop-lens-spring`. With `desktop-lens-spring` off, `desktop_motion_boot`,
`desktop_motion_rm_boot` and `desktop_full_boot` are unchanged in steps, checks and oracle.

## Revert

A revert of this PR takes all of it: the two host panels, Super+G's latch, the springs and the Lens spring.

## Tests

- **Host:** everything the parts carried (the panel KATs, the 4.5:1 KATs, the park rule's pinned list,
  `neo_init_sak_latch_reads_only_in_sak_latch`, the spring KATs and oracle, DM-1 weighted equality, the spring
  source scans).
- **Local QEMU, on this branch (`7b0238e85`; the later commit is a merge of main):** all PASS: `login_grants_owed`,
  `login_spring_lock`, `desktop_spring_lens_boot`, `desktop_spring_esc_boot`, `desktop_spring_rm_boot`,
  `desktop_pointer_boot`, `desktop_motion_boot`, `desktop_full_boot`.
- **Close-gate:** SATISFIED at `fe61d97c3` against main `c3d761c27`.

## Weakened

Nothing in the parts' own ranges beyond what their reviews passed. I4b's oversleep bound is two frame periods
(33 ms), because the WM clock ticks every 10 ms (relay 981 item 8, PASS).

## Gate tier

Full-alone (xtask and the test harness): one PR run plus a batch of one.

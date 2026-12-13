<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: I4b Lens-spring note re-check 2

Reviewed `claude/ot127-i4b-think` at `5b4e7aa08` (the requested range was `71ea96762..5b4e7aa08`), and checked the note's main-tree claims against `b51c04631`. This is a narrow re-check of relay 941 items 2 and 4; the branch contains a design note, not an implementation.

## Item 2 — §3.4, serving waits: CLOSED

Re-ran the note's search on `userland/neo-init/src` at `b51c04631`:

```
git grep -n -E 'lock::service\(|\.park\(|sys_wait_any\(|guard_input\(|serve_wait\(|wait_until\(' b51c04631 -- userland/neo-init/src
```

Every serving site in the result is accounted for in §3.4: `Scene::park`'s `sys_wait_any` is its own step (`desktop_session.rs:470,502`); pointer/service callers map through `pointer_tick` (`:543,551`); park callers include `desktop_session.rs:7122,8574,8611,11081,11092`, plus `installer_view.rs:141`, `power_view.rs:113`, `login.rs:525`, and `setup.rs:613`; direct `serve_wait` uses at `:1665,2424,2486` and its `poll_control` spin at `:7374` map through `serve_wait` (`:7344-7346`). The picker loop is `permission.rs:1097`; control receive is `desktop_session.rs:7325-7334`; DM-1's `wait_until` sites are `:8098,8186,8210`. These are the exceptional sites the table classifies as panel/view/handoff cuts or no-session/old-transition cases. The result has no serving wait absent from the table. In particular, the reviewer's `poll_control` spin and the served-link, reap, and Arthur-exit waits are listed.

The deadline wording is properly scoped: §3.4 says the spring deadline is on main, while the combined spring/light deadline is a claim about the stated I3b-0 tree. On main, `Scene::park` is `desktop_session.rs:470` and its existing lock deadline fold is at `:492`; adding the spring tick and deadline there would cover new park callers structurally. The pointer and `serve_wait` placements are also identified at their service points.

The source-scan test described in the note is a proposed implementation guard, not a test present in this docs-only change. Its proposed allowed-caller list covers the search above; a newly matching call site would need classification. No open sequence remains for this item.

## Item 4 — §3.3, presents and plane writes: CLOSED

Re-ran both searches against `b51c04631`:

```
git grep -n -E 'commit_present_rects\(|commit_present\(' b51c04631 -- userland/neo-init/src
git grep -n -E 'base\.slice_mut|scene\.base\b|glow\.slice_mut|mem::replace\(&mut scene\.base' b51c04631 -- userland/neo-init/src
```

The only `sys_fb_present` call in the desktop-session WM is `desktop_session.rs:1323`, inside `commit_present_rects` (`:1306`). The callers found are `:722` (pointer frame), `:1162`/`:1296-1297` (ordinary commit forwarding), and `:8203` (DM-1 player). The ordinary `Scene::present` path composes before committing (`:1162`); the pointer frame composes its damage before commit (`:722`); and the DM-1 player is the transition path described by the note. Thus the present/caller completeness claim holds for the specified tree, and a present over the moving Lens does not itself require a cut if the future compose path draws the spring frame.

The plane-write search yields every listed base/glow site. The exact current source lines for two glow entries are `:911` and `:947` (the note's table labels these `:909` and `:945`); this is a line-reference offset, not an omitted write. The remaining listed writes are `:990`, `:1086`, `:1092`, `:1112`, `:1121`, `:1138`, `:1143`, `:8548`, `:8554`, `:11185`, `:11317`, and `:12578`. The lock swaps at `desktop_session/lock.rs:677,711` are also found. The Workfield-sync write at `desktop_session.rs:11317` is explicitly included. I found no matching plane write missed by the table.

As with item 2, the source-scan test and accessors are a design requirement for the future implementation, not an existing test or implementation in the reviewed note range. The stated pattern detects these current writes; the future test must account for the two lock swaps as well as the slice writes to enforce the claimed invariant. No concrete open sequence remains for this item.

## Commands and limits

I read the note at `5b4e7aa08` and ran the searches above against `b51c04631`. I did not build or run tests; this is a docs-only re-check of search completeness and stated invariants. No QEMU run was applicable.

No throwaway checkout/worktree or build output was created, so nothing was removed.

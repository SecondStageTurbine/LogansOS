<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 686 RETURN — A1b park-latch narrow re-check (Janus)

Reviewed only `claude/a1b-wiring` commit `e7dc39ec7bbdb7614c766b9d1e572086b8a4ec3e`
(`e7dc39ec7`, parent `67ad168e9`), the one new commit after the previously
cleared `44fa10ba0`. The source coordinates below refer to that reviewed
commit. No unrelated A1b work is re-opened.

**Verdict: all three checks PASS.**

1. **PASS — latched chip/window clicks cannot be parked indefinitely.**
   `Scene::park` retains the existing immediate deadline for
   `next_client`, and under `atrium-apps` also sets the deadline to zero for
   `chip_click` at `userland/neo-init/src/desktop_session.rs:497-507`.
   Under `atrium-windows`, it does the same for `window_click` at `:508-513`.
   These checks are in the single `Scene::park` implementation, so every
   caller gets them. The main desktop loop orders `apps::turns` before
   `pointer_tick` and park (`:2844-2857`, `:2906-2917`): a click latched by
   that tick therefore forces an immediate timeout/return from the park,
   and is consumed on the next `apps::turns` at `:5832-5848`. The pointer
   route has already drained the press/release, so this immediate deadline
   is needed to avoid waiting for an unrelated wake. `park` does not loop
   on this deadline; after the next turn takes the latch, a later park uses
   its normal deadline. Only the pre-existing `EAGAIN` handling performs a
   single `spin_loop` (`:531-533`); the latch logic adds no spin.

2. **PASS — chip protection remains with `atrium-windows` disabled.**
   The chip check is guarded by `atrium-apps` (`:502`) and the window check
   separately by `atrium-windows` (`:508`), so the chip latch still forces
   an immediate wake in an apps-enabled, windows-disabled build. With
   `atrium-windows` off, the new `window_click` code is compiled out. The
   feature-off result is not bit-for-bit identical to the pre-fix build when
   `atrium-apps` is enabled: the existing apps deadline condition now also
   tests `chip_click` (`:503`; previously only `next_client`). That is the
   intended A2 behavior change; no other code in `Scene::park` changes
   runtime behavior for this feature combination. I did not build and
   compare artifacts, so this is a source/configuration finding, not a
   measured binary comparison.

3. **PASS — no other pending input has this deferred-action shape.**
   Super+Tab's deferred client selection is already covered by
   `next_client` (`:497-507`) and consumed in `apps::turns` (`:5812-5830`).
   Other key events remain on their input/channel wait paths; the loop adds
   the WM focus input item when escaped (`:2938-2943`), while active-client
   work is represented by `apps::wait_items` (`:2948-2951`). Pointer drag
   actions are resolved during pointer processing, and wheel records are
   forwarded or dropped in that processing path (`:9974-10000`); neither
   leaves a click-like action latch for the following `apps::turns`.
   The deferred pointer actions found here are precisely `chip_click` and
   `window_click`, both checked before sleeping.

The reported landing evidence supplied with this relay says the failure
reproduced 4/4 on the batch runner (and 2/2 under local CPU load), the fix
passed 3/3 under the same load, and full branch run `47714887162` is green.
Those run results were not independently rerun for this narrow source review.

## Dispatch and checkout

Fetched origin and read the requested
`Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md`; that file
contains the older Arthur-store assignment. This RETURN follows the explicit
Relay 686 scope, reviewed commit, branch, and destination supplied in the
current request. Checked out `codex/a1b-park-latch-janus` from `origin/main`.

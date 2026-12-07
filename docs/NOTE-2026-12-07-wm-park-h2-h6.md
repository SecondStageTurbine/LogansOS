<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: the WM's park, audit findings H6 and H2 (Seat J), 2026-12-07

The park audit (relay 739's branch, `claude/wm-park-pending-work`) found seven places where the WM's session
loop sleeps with work it hasn't done. H1 is #206. H5 is fixed on the park-rule branch. H3 and H4 are on
`claude/wm-park-ticks`. H7 is test-only and is left alone. This note covers the two the PM asked to read before
any code:
- H6, the secure-attention key, which needs its own check;
- H2, a change to who runs while Home has the screen.

Line references are to `userland/neo-init/src/desktop_session.rs` at `8816fa61a` and to the kernel at the same
head.

## H6: the SAK latch isn't watched when the pointer route can't be claimed

### What happens

`Scene::park` adds two items to its `SYS_WAIT_ANY` set: the pointer route (`WAIT_KIND_INPUT`) and the SAK latch
(`WAIT_KIND_SAK`). It adds them only `if let Some(pointer) = self.pointer` (around line 478). If
`Pointer::claim` fails, there is no pointer, so neither item is in the wait. The keyboard's focus queue is still
watched, but the SAK latch isn't. A chord the kernel latches (Super+L, Super+Tab, Super+Space, Super+Escape)
then wakes nothing:
- **Super+L** is taken only by `lock::service`'s `take_sak`, which runs after the park returns. The lock waits for
  an unrelated wake: a client's message, a timer, or the idle-lock deadline, which is minutes away.
- **Super+Tab** can't be acted on at all without a pointer. `pointer_tick` returns early, and
  `lock::service`'s `take_sak(false)` passes `arthur_focused = false`, so it never yields `NextClient`. This is a
  smaller, separate gap.

### When the claim fails

`sys_input_pointer_claim` (kernel `syscall.rs`, `sys_input_pointer_claim_impl`) fails in four cases:
- `ENOSYS`: the kernel has no `atrium-pointer-forward`, or input routing is off.
- `EPERM`: the caller isn't the input-system holder. That's never the WM, unless its cap was lost.
- `EEXIST`: a route already exists and this isn't a reclaim. That happens when the WM restarts without reclaiming.
- `EINVAL`: a bad flag, or the process lookup failed.

### Which kernels serve the SAK wait

The kernel answers a `WAIT_KIND_SAK` item only when it's built with `atrium-pointer-forward` (syscall.rs, the
`WAIT_KIND_SAK` arm). Without that feature the item hits `_ => Err(EINVAL)`, and the whole `SYS_WAIT_ANY` fails.
With the feature, the caller must still hold the input system (`caller_holds_input_system`).

The latch itself is filled under `atrium-sak`. `atrium-pointer-forward` implies `atrium-sak`, and `sak-lock`
implies `atrium-sak` too. So there are three kinds of kernel:

| Kernel | SAK latch filled | `WAIT_KIND_SAK` answered | `Pointer::claim` |
|---|---|---|---|
| No `atrium-sak` (no `desktop-session`, or a bare session) | no | no (`EINVAL`) | `ENOSYS` |
| `atrium-sak` without `atrium-pointer-forward` (for example `sak-lock` alone) | yes | **no** (`EINVAL`) | `ENOSYS` |
| `atrium-pointer-forward` (every gated desktop image; `sak-lock-route`) | yes | yes | normally `Ok` |

The H6 gap is real in two cases:
- **Row 3 when the claim fails anyway** (`EEXIST` after a WM restart, or `EPERM`). The kernel would answer the SAK
  item, but the WM doesn't add it.
- **Row 2.** The latch fills, but the WM can't wait on it at all. Adding the item would make every park fail
  (`EINVAL`). The current `park` turns a failed wait into one spin, which would be a busy loop.

### The rule I propose (not built)

1. **Probe once, at session start, whether the SAK wait is answered.** That's a `SYS_WAIT_ANY` with only the SAK
   item and deadline 0. `rc >= 0` or `ETIMEDOUT` means it's answered; `EINVAL`, `ENOSYS` or `EPERM` means it isn't.
   Record the result as `sak_wait: bool` on the scene and log it once (`DESKTOP park sak wait=yes|no`).
2. **`park` adds the SAK item whenever `sak_wait` is true, with or without a pointer route.** The route item stays
   tied to the pointer, as now. This closes row 3's failed-claim case.
3. **When `sak_wait` is false but the latch can fill** (`sys_input_sak_take` doesn't return `ENOSYS`), the park's
   deadline is bounded by a short SAK tick, so a latched Super+L is taken within that tick. I propose 50 ms. Row 2's
   kernels have no desktop image today; the tick keeps them correct without a kernel change.
4. **Super+Tab without a pointer** stays out of scope: there's no pointer, so no session view to switch in.
   `lock::service` keeps passing `false`. It's noted so nobody reads (2) as fixing it.
5. **The proof** is a scenario with a test feature that makes `Pointer::claim` return `None` on a
   pointer-forward kernel. Super+L is sent after a long idle with no other input, and the lock must engage within
   1 s. On main, it engages only at the idle-lock deadline.

Two open questions for the PM:
- Is the 50 ms tick in (3) acceptable, or should row 2's kernels simply be refused a desktop session?
- Should the probe's result also gate the "idle lock" claims in the lock's own log?

**The PM's answers (2026-12-07):**
- **The 50 ms tick is accepted, for the degraded cases only:** the claim failed, or the kernel fills the latch but
  can't answer the wait. Such a session isn't refused; a lock shortcut that answers within 50 ms beats no session.
  The shipped images have `atrium-pointer-forward`, so their normal path stays a real wait with no tick. The
  session logs which path it is on, once: `DESKTOP park sak path=wait|tick|none`.
- **The probe gates the lock shortcut's claims.** If the probe finds the SAK wait isn't answered and the latch
  doesn't fill either (no SAK at all, row 1), the session must not present a lock shortcut as available.
  Everything that tells the user the screen can be locked from the keyboard follows the probe: the lock's own log
  and any keyboard hint the session shows. The idle lock, a timer, isn't affected.

## H2: clients aren't served while Home shows

### What happens

When Arthur yields (`Request::Yield`, around line 3393), the session loop hands the screen to Home
(`home::hold`, then `lens::choose` or `home::read_intent`). It doesn't come back until Home resumes Arthur. While
Home shows:
- no `apps::turns` runs;
- Home's park watches only the WM's own focus, the route and SAK;
- `apps::needs_tick` isn't applied.

So every other client waits for as long as the user stays in Home:
- its requests aren't read;
- replies owed to it aren't retried;
- a hung client isn't detected;
- a dying client isn't reaped. Its exit fires nothing, and `EXIT_NS` only matters once `reap_dying` runs.

### The PM's direction

Home showing must not stall a client. Requests get their replies, and dying clients are reaped, while Home is in
front. Nothing may happen behind Home that **changes what the user sees or grants**: no front change, no launch,
no grant prompt, and no input routed to a client.

### Every kind of work in a client turn, and its side of that line

"Serve" means it runs behind Home. "Hold" means it waits for the resume, or is dropped where it says so.

| Work in `apps::turns` (and what `end` reaches) | Behind Home | Why |
|---|---|---|
| Retrying an owed reply (`apps.pending`) | **Serve** | a reply is the client's own channel; nothing shows |
| Hung or gone detection (`REPLY_NS`, `EPIPE`) | **Serve**, but see `end` | detecting it changes nothing the user sees |
| `end` of a client: removing its window, freeing its slot | **Serve**, minus the parts below | the slot and process work is invisible |
| `end`'s `fall_back`/`switch` to another client (a handoff, a `K`) | **Hold** | it changes the front and routes input. The front is recorded as Arthur, and the resume puts him back |
| `end`'s repaint of the window view | **Hold** | Home owns the screen; the view is repainted whole at the resume |
| `reap_dying` (`EXIT_NS` kill and wait) | **Serve** | invisible; it frees the slot |
| `Request::Commit` / `CommitDamage`: check, copy the pixels, reply | **Serve** | the client's frame is taken and answered |
| …presenting that commit's pixels | **Hold** | what the user sees. The window set is frozen behind Home, as under the lock (A1b `win_hold`), and thawed whole at the resume |
| `Request::OpenWith` (Files) | **Hold** | a launch. It's held as under the lock (`held_open_with`), and Files waits for its reply |
| Unknown or wrong-state requests (`BadState`) | **Serve** | a refusal in the reply; nothing shows |
| Session-channel note or EPIPE (`desktop-park`) | **Serve** | it detects an end |
| The editor's Reduce Motion note (`sync_editor_motion`) | **Serve** | a setting delivered to the app; nothing shows |
| `resume_front` after an unlock | **Hold** | it routes input to a client. Home's resume does it instead |
| The held "open with" release (`hold_open_with`) | **Hold** | a launch |
| `next_client`, `chip_click`, `window_click` | dropped at the Yield (H1, #206) | they change the front or launch |
| `refresh_chips` | **Hold** | Home's ctx has no chips; they're refreshed at the resume |
| `win_hold` thaw | **Hold** | it presents; the set stays frozen until the resume |
| `tick_others` (`windows-tick-test`) | **Serve** | test only: frames for windows that aren't in front, not presented while frozen |

Not in `apps::turns`, but checked:
- **Arthur's own requests** aren't in the client table. He's the one Home holds, and his reply is settled before
  the hold (`settle_arthur`), so there's no change.
- **Grant prompts** (the permission picker, Seat M's grants view) come only from Arthur's session or Super+G, never
  from a client turn, so nothing in the table reaches one. `GrantsRequested` is dropped at the Yield.

### The shape I propose (not built)

- **A mode on the client table, `Behind::Home`, passed to `apps::turns`.** In that mode turns serves only the
  "Serve" rows. Every "Hold" row is skipped or deferred by an explicit check, and each check is logged once
  (`DESKTOP apps behind-home held what=`). `end` under the mode does the slot and process work, sets
  `apps.front = ARTHUR` without a handoff, and doesn't repaint.
- **The window set is frozen while Home shows** (`win_hold(true)` at the Yield) and thawed at the resume, the
  same mechanism the lock uses. That's why a commit can be taken and answered without being presented.
- **Home's loops** (`home::read_intent`, `lens::choose` and `lens::view`) take the client table, run
  `apps::turns(Behind::Home)` once per pass, add the clients' wait items, and apply `apps::needs_tick` to their
  park. That plumbs `&mut Apps` through `home::hold` → `read_intent` / `lens::choose`. In image A (no
  `atrium-apps`) nothing changes.
- **A test for each side of the line**, one scenario. A probe app is running when Arthur yields, and Home holds
  for 3 s, during which:
  - the probe app commits twice: each commit must be answered (`PROBEAPP` logs the reply), and no `present`
    happens;
  - the probe app exits: it must be reaped behind Home (`client ended`, `reaped`) with no front change and no
    repaint.

  After the resume, the window view shows Arthur's window and the screen is repainted once. On main, the replies
  wait for the resume and the reap is late.
- **The kill-switch:** without `atrium-apps` it isn't compiled. With it, Home's loops behave as today unless a
  client is live.
- **A bound on the work done per pass behind Home** (added at the PM's request, 2026-12-07). Without one, a client
  flooding requests could keep Home's loop busy serving it and starve Home's own input. Behind Home, one pass of
  `apps::turns(Behind::Home)` takes:
  - at most `TURN_REQUESTS` (one) request per client, as today;
  - in all, at most `BEHIND_HOME_REQUESTS` requests per pass, a small total such as 4, whichever clients they
    come from. The slot the pass starts at rotates, as `apps.start` does now, so no client always goes first.

  A client with more queued keeps its surface ready, so the next pass serves it (the wait is level-triggered).
  Home reads its own input and repaints every pass, between the client turns, so a flood slows only the clients
  behind Home and never Home's keys. The scenario adds a third leg: a client sends a burst of commits behind Home,
  and Home's typed intent must still echo each key within the usual frame budget (`DESKTOP home keystroke`
  lines, one per key, in time).

Because this changes who runs while the screen belongs to Home, it needs a cross-family read before code. The
things to check:
- the "Hold" list is complete;
- the per-pass bound keeps Home's input first under a flood;
- `end` behind Home can't hand input to a client;
- a commit taken while frozen can't reach the screen before the resume.

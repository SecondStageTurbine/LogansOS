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

### Which kernels serve the SAK wait (revised after relay 746, items 6 and 7)

Four gates decide it. Each is checked in the kernel at main `968cfc5b1`:
- **The latch fills** under `atrium-sak`. `sak-lock` and `atrium-pointer-forward` both imply it
  (`kernel/Cargo.toml`, the `atrium-sak`, `sak-lock` and `atrium-pointer-forward` lines).
- **`SYS_WAIT_ANY` exists** only under `wait-multiplex` (`syscall.rs`, `wait_any_scan`). `atrium-pointer-forward`
  does not imply it; every `desktop` kernel turns it on (the `desktop` feature list).
- **A `WAIT_KIND_SAK` item is answered** only under `atrium-pointer-forward` (the `WAIT_KIND_SAK` arm of
  `wait_any_scan`), and only for a caller that holds the input system (`caller_holds_input_system`, else `EPERM`).
  Anything else is `EINVAL`, and the whole wait fails. The check is read-only: it calls `sak_pending`, and only
  the take clears the latch (`focus.rs`, `sak_pending` and `take_sak`). So a probe consumes no chord.
- **The latch can be taken** (`SYS_INPUT_SAK_TAKE`) only under `atrium-pointer-forward`: the syscall isn't
  dispatched otherwise, so it is `ENOSYS`. It also needs routing on (`ENOSYS` otherwise) and the input-system
  authority (`EPERM` otherwise).

| Kernel, and the WM's authority | Latch fills | `WAIT_KIND_SAK` | Take | `Pointer::claim` | Keyboard lock |
|---|---|---|---|---|---|
| No `atrium-sak` | no | `EINVAL` | `ENOSYS` | `ENOSYS` | none |
| `atrium-sak` without `atrium-pointer-forward` (`sak-lock` alone) | yes | `EINVAL` | `ENOSYS` | `ENOSYS` | **none**, and the chord is swallowed |
| `atrium-pointer-forward`, WM without the input-system authority | yes | `EPERM` | `EPERM` | `EPERM` | none |
| `atrium-pointer-forward` + `wait-multiplex`, WM with the authority | yes | answered | works | `Ok`, or `EEXIST` after a WM restart | **yes** |
| `atrium-pointer-forward` without `wait-multiplex` | yes | (no `SYS_WAIT_ANY`) | works | `Ok` | out of scope: the WM's park can't run at all, and no image is built this way |

So the earlier "50 ms tick" (rule 3 of the first version) couldn't take the chord in any case where the probe is
false: the take is `ENOSYS` or `EPERM` exactly where the wait isn't answered. **The tick is dropped.** The only
real gap is row 4 with a failed claim (`EEXIST`): the kernel answers the SAK item, and the WM doesn't add it.

Row 2 is worse than a slow lock. The kernel takes Super+L out of the key stream (no client sees it), and nothing
can take it from the latch. That is a kernel build that shouldn't exist with a desktop. I'd make it a build error
(`sak-lock` in a `desktop-session` kernel requires `atrium-pointer-forward`), but that's a kernel change, so I've
left it as a question for the PM.

### The rule (revised; not built)

1. **Probe once, at session start:** a `SYS_WAIT_ANY` with only the SAK item and deadline 0. `rc >= 0` or
   `ETIMEDOUT` means the wait is answered. Any error (`EINVAL`, `EPERM`, `ENOSYS`) means it isn't. The probe is
   read-only, so a chord pressed during it stays latched.
2. **Answered: `park` adds the SAK item in every park, with or without a pointer route.** The route item stays tied
   to the pointer, as now. This closes row 4's failed-claim case. Log once: `DESKTOP park sak path=wait`.
3. **Not answered: there is no keyboard lock in this session.** Log it once, with the reason:
   `DESKTOP park sak path=none errno=<e>`. Nothing presents the lock shortcut as available: not the lock's own log
   and not any keyboard hint. The idle lock, a timer, still works. There is no tick and no polling of the take.
4. **Super+Tab without a pointer** stays out of scope, as before: no pointer, no session view to switch in.
5. **The proof** is the claim-failure scenario relay 746 item 8 passed. A test feature makes `Pointer::claim` return
   `None` on a pointer-forward kernel with the authority. Super+L comes after a quiet idle with no other input, and
   the lock must engage within 1 s. On main it engages only at the idle-lock deadline. A second, host-side check
   covers rule 3: the probe's result for each errno maps to `path=none`, and the hint and log builders take that
   result as an input.

One question for the PM: should row 2 (`sak-lock` without `atrium-pointer-forward` in a desktop kernel) become a
build error?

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
"Refuse" means the client gets a status at once and nothing is kept.

| Work in `apps::turns` (and what `end` reaches) | Behind Home | Why |
|---|---|---|
| Retrying an owed reply (`apps.pending`) | **Serve** | a reply is the client's own channel; nothing shows |
| Hung or gone detection (`REPLY_NS`, `EPIPE`) | **Serve**, but see `end` | detecting it changes nothing the user sees |
| `end` of a client: removing its window, freeing its slot | **Serve**, minus the parts below | the slot and process work is invisible |
| `end`'s `fall_back`/`switch` to another client (a handoff, a `K`) | **Not called** | it changes the front and routes input. Behind Home the front is Arthur (see "The front" below), so `end` of any other client has nothing to fall back from |
| `end`'s repaint of the window view | **Hold** | Home owns the screen; the view is repainted whole at the resume |
| `reap_dying` (`EXIT_NS` kill and wait) | **Serve** | invisible; it frees the slot |
| `Request::Commit` / `CommitDamage`: check, copy the pixels, reply | **Serve** | the client's frame is taken and answered |
| …presenting that commit's pixels | **Hold** | what the user sees. The window set is frozen behind Home, as under the lock (A1b `win_hold`), and thawed whole at the resume, after Home's last behind-Home turn (relay 746 item 3) |
| `Request::OpenWith` (Files) | **Refuse, before any grant** | see "OpenWith behind Home" below |
| Unknown or wrong-state requests (`BadState`) | **Serve** | a refusal in the reply; nothing shows |
| Session-channel note or EPIPE (`desktop-park`) | **Serve** | it detects an end |
| The editor's Reduce Motion note (`sync_editor_motion`) | **Serve** | a setting delivered to the app; nothing shows |
| `resume_front` after an unlock | **Hold** | it routes input to a client. Home's resume does it instead |
| The held "open with" release (`hold_open_with`) | **Refused at the Yield** | the relay 739 fix answers a held ask with a refusal at the Yield, so none is held behind Home |
| `next_client`, `chip_click`, `window_click` | dropped at the Yield (H1, #206) | they change the front or launch |
| `refresh_chips` | **Hold** | Home's ctx has no chips; they're refreshed at the resume |
| `win_hold` thaw | **Hold** | it presents; the set stays frozen until the resume |
| `tick_others` (`windows-tick-test`) | **Serve** | test only: frames for windows that aren't in front, not presented while frozen |

Not in `apps::turns`, but checked:
- **Arthur's own requests** aren't in the client table. He's the one Home holds, and his reply is settled before
  the hold (`settle_arthur`), so there's no change.
- **Grant prompts** (the permission picker, Seat M's grants view) come only from Arthur's session or Super+G, never
  from a client turn, so nothing in the table reaches one. `GrantsRequested` is dropped at the Yield.

### OpenWith behind Home (relay 746 item 1)

`apps::turns` reaches `open_with::take` before anything can hold the launch, and `take` does the
`recv_grant` of Files' file. The exchange is: Files' request and the name bytes, then the WM's `OPEN_WITH_READY`,
then Files' grant. So the grant can't happen before the WM sends `READY`.

Behind Home, `take` is called with `behind_home = true`. It reads the request and the name as now (no authority
moves in those) and returns the refusal **before it sends `READY`**, exactly where `editor_busy` refuses today.
No grant is received, nothing is kept, and Files gets `STATUS_OPEN_WITH_LAUNCH` at once. That's the same status
the relay 739 fix gives an ask held at the Yield, so Files sees one answer for "not launched now". It's logged as
`DESKTOP apps open-with refused why=behind-home`. The user can ask again after the resume. No launch happens later
on its own: an ask from before the hold isn't remembered, so the resume can't launch something the user didn't see
asked for.

Leaving the request unread on Files' channel isn't an option. `turns` reads one request at a time and can't see the
opcode without reading it, so Files' commits would wait behind it.

### The front, at the Yield and the resume (relay 746 item 2)

Home's resume always gives the keyboard to Arthur (`home::resume`, `swap_to` with his activator). Nothing sets
`apps.front` to match, so if another client X was in front when Arthur's Yield was read, X is still "front" after
the resume. That's reachable on main without H2 (sent to the PM separately, with a repro): Arthur has an Esc queued
while the user presses Super+Tab to X, and the WM's turn does the switch before it reads Arthur's Yield.

The rule:
- **The front is Arthur from the Yield to the resume.** At the Yield the WM sets `apps.front = ARTHUR` with no
  handoff (the route is about to be Home's anyway) and logs `DESKTOP apps front client=0 via=yield` when it
  changed. The window that was in front stays in the set, unfocused.
- **The resume makes it real:** route to Arthur (as now), his window to the top of the set, then the thaw. It's
  logged as `via=resume` only when the front had moved, which it can't once the Yield sets it.
- **A client that dies behind Home** is removed by `end` without `fall_back` or `switch`. The front is already
  Arthur, so there is nothing to fall back from, and the resume front is unchanged.
- The H2 build adds `debug_assert!(apps.front == ARTHUR)` to every behind-Home turn, and the scenario checks it from
  the log.

### The shape I propose (not built)

- **A mode on the client table, `Behind::Home`, passed to `apps::turns`.** In that mode turns serves only the
  "Serve" rows. Every "Hold" row is skipped or deferred by an explicit check, and each check is logged once
  (`DESKTOP apps behind-home held what=`). `end` under the mode does the slot and process work and doesn't repaint;
  it never calls `fall_back` or `switch` (the front is Arthur, above).
- **The window set is frozen while Home shows** (`win_hold(true)` at the Yield) and thawed at the resume, after the
  last behind-Home turn. That's why a commit can be taken and answered without being presented.
- **Home's loops** (`home::read_intent`, `lens::choose` and `lens::view`) take the client table, run
  `apps::turns(Behind::Home)` once per pass, add the clients' wait items, and apply `apps::needs_tick` to their
  park. That plumbs `&mut Apps` through `home::hold` → `read_intent` / `lens::choose`. Home's input is checked on
  every pass, and no wait on a client is added that isn't bounded (relay 746 item 4). In image A (no
  `atrium-apps`) nothing changes.
- **A bound on the work done per pass behind Home** (added at the PM's request, 2026-12-07). Without one, a client
  flooding requests could keep Home's loop busy serving it and starve Home's own input. Behind Home, one pass of
  `apps::turns(Behind::Home)` takes:
  - at most `TURN_REQUESTS` (one) request per client, as today;
  - in all, at most `BEHIND_HOME_REQUESTS` requests per pass, a small total such as 4, whichever clients they
    come from. The slot the pass starts at rotates, as `apps.start` does now, so no client always goes first.

  A client with more queued keeps its surface ready, so the next pass serves it (the wait is level-triggered).
  Home reads its own input and repaints every pass, between the client turns, so a flood slows only the clients
  behind Home and never Home's keys.
- **The kill-switch:** without `atrium-apps` it isn't compiled. With it, Home's loops behave as today unless a
  client is live.

### The scenario: both sides of the line, in one Home hold (relay 746 item 5)

A probe app and Files are running, and X (the probe) is in front when Arthur yields. Home holds for several seconds.
Behind Home:
- **Serve:** the probe app commits twice. Each commit must be answered (`PROBEAPP` logs the reply), and no
  `present` happens. Then the probe app exits: it must be reaped behind Home (`client ended`, `reaped`) with no
  front change and no repaint.
- **Hold and refuse:** Files issues OpenWith from a timer started before the hold (test feature
  `files-open-with-later-test`). There must be `open-with refused why=behind-home` and Files' status 44, and never
  `open-with grant`, `READY` or a launch (`front client=4`).
- **Front-changing actions and input:** Super+Tab, a click where a chip would be, and keys are sent during the hold.
  They must reach Home only (`DESKTOP home keystroke`), with no `front client=`, no route change and no client key
  log (`PROBEAPP key`, `FILES key`).
- **The flood:** a client bursts commits behind Home, and each Home keystroke must still echo within the usual frame
  budget.

After the resume:
- the front is Arthur (`front client=0 via=yield` at the Yield, nothing at the resume);
- the window view shows Arthur's window and is repainted once;
- the refused OpenWith doesn't come back by itself. Files asking again, after the resume, launches the editor
  normally.

On main: the replies wait for the resume, the reap is late, and (the item 2 case) the front stays the probe's.

Because this changes who runs while the screen belongs to Home, it needs a cross-family read before code. The
things to check:
- the "Hold" and "Refuse" lists are complete;
- no authority moves behind Home (OpenWith refuses before `READY`);
- the front is Arthur from the Yield to the resume, and `end` behind Home calls no `fall_back` or `switch`;
- the per-pass bound keeps Home's input first under a flood;
- a commit taken while frozen can't reach the screen before the resume.

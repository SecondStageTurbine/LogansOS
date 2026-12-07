<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-61 S3b, a click through the input path (design details)

**Seat:** D. **Date:** 2026-12-04. **Status:** as built on `claude/ot61-s3b-click` (stacked on #151); the PR opens
after S3a (#151) lands. The PM confirmed the separate WM process (2026-12-04).
**Parent:** `docs/THINK-2026-12-04-ot61-s3-render-loop.md` (on #151) §3 D1 (b) and D2: a stand-in WM gets a
scenario-only input-system grant, claims the pointer route and forwards records to the probe's focus, so the client
side receives kind-3 absolute events, the shape the browser app gets from the real WM at S4. This note fills in the
grant, the negative legs and the pointer route's CP rows.

**One change from the first version of this note (§2).** The first version had the probe itself be the stand-in WM,
with three new calls in std. As built, **the stand-in WM is its own small process**: neo-worker's `script-click-wm`
role, on libneo. The probe grants it its ACTIVATE-only activator over a channel, as the browser at L5 grants its
activator to neo-init's WM (`userland/layout-smoke/src/browser.rs:226-231`). Why:

- **The content process never holds the input system**, not even in a test. That is the product's rule
  (parent THINK §7), and the scenario now runs it as the product does.
- **std doesn't change.** The probe's A4 check only allows syscalls inside std's trampolines, so the first version
  had to add `activate`, `claim_pointer_route` and `forward` to `std::os::neoplutarch::input` and to the PAL
  manifest. Every browser process would have carried three WM calls it never needs. They are kernel-gated, so they
  would grant nothing, but no addition is smaller still.
- **It runs one more piece of the real path**: the activator's grant over a channel, which S4's browser app uses.

D1 (b)'s substance is unchanged: the whole kernel path the browser app will use (records, consume-once forward,
kind-3 delivery, `input::recv`), with a stand-in WM.

## 1. The path, as the kernel has it (read from the code)

| Step | Call | Gate |
|---|---|---|
| Claim the pointer route | `SYS_INPUT_POINTER_CLAIM` (0x1B1), returns a RECEIVE-only route root | `caller_holds_input_system` (`kernel/src/arch/x86_64/syscall.rs:10511`), else `EPERM`; compiled only with `atrium-pointer-forward` (`:367`) |
| Make the client focus live | `input::create` (#28), `input::mint_activator`, then `SYS_INPUT_FOCUS_ACTIVATE` (0x1A7) on the activator | The same `caller_holds_input_system` (`sys_input_focus_activate_impl`, `:10022`); `atrium-compositor-g1` |
| A mouse report becomes a record | The usb-mouse driver stages reports; with a route claimed, `flush` mints kind-4 records for the route (`kernel/src/atrium/focus.rs:617`, `mint_records`) | Kernel only |
| The WM reads a record | `SYS_INPUT_FOCUS_RECV` on the route root (kind 4: buttons, relative motion, a sequence tag) | RECEIVE on the root |
| The WM forwards it | `SYS_INPUT_POINTER_FORWARD` (0x1B2): route, tag, target (an ACTIVATE handle), surface-local x, y | `caller_holds_input_system` (`:10567`); the route and the target are looked up by handle and right (`:10576`, `:10583`); `forward_record` consumes the tag exactly once (`focus.rs:710`) |
| The client reads it | `input::recv` on its focus: kind 3 (`INPUT_EVENT_POINTER_ABS`): buttons, phase, x, y | RECEIVE, only while the focus is the live route |

The host then sends Servo `SendInputEvent` with a `MouseButtonEvent` (`Down`, then `Up`) at (x, y), and
`hit_test_result.point_in_viewport` = (x, y): script hit-tests itself (`dom/window/window.rs:3407`).

## 2. The two processes

| Process | Holds (handle index) | Does |
|---|---|---|
| **The probe** (`script-click-probe`, std) | the browser runtime (0); a channel to the WM (1) | Loads the page; once the timer's change is drawn, creates a focus (`input::create`), checks `input::recv` on it is `PermissionDenied`, mints the activator (`input::mint_activator`, ACTIVATE only, `USE` and `GRANT`: `kernel/src/sched/process.rs:374-379`) and grants it to the WM (`channel::grant`, `script_click.rs:209`). Then it plays the compositor: each kind-3 event from `input::recv` goes to the script thread as `SendInputEvent` (`host.rs:600`, `send_input`) |
| **The stand-in WM** (neo-worker, `script-click-wm`, libneo) | the channel's other end (0); the input system (1) | Receives the activator (`sys_recv_grant`, ACTIVATE only), activates it, claims the pointer route, starts its cursor at the surface's origin and logs `CLICKWM route live`. Then it forwards each record to the activator at the cursor's surface-local point, logging each, and waits for the probe to close the channel (`userland/neo-worker/src/click_wm.rs:98`) |

The probe's std is unchanged: `input::create`, `mint_activator` and `recv`, and `channel::grant`, are all already
in the PAL manifest (`tools/ot61-pal-manifest.toml`, rung 6 and rung 4 S3b).

## 3. The grant: scenario-only, to the WM, and provably not in the product

- **Where it is made.** The kernel mints the input system for the session root at spawn
  (`process::root_input_system_cap`, `kernel/src/sched/process.rs:1598`, "no syscall twin"). S3b's harness block,
  under `#[cfg(feature = "neo-test-script-click-smoke")]` (`kernel/src/test_harness.rs:4013`), mints a second one
  and passes it to the **stand-in WM** as an `InheritedHandle`. The probe gets the browser runtime and its channel
  end, as S1-S3a's probes get the runtime.
- **Why the product can't reach it.** `test_harness` is compiled only with `neo-test` (`kernel/src/main.rs:127-128`),
  and the `product` feature set (`kernel/Cargo.toml:157`) holds no `neo-test*` feature. **#153 (N2)** turns that into an xtask host test over
  the `product` and image-A feature closures.
- **The kernel side doesn't change.** No new syscall and no new right; the harness passes handles it already knows
  how to make.

## 4. The negative legs

| Leg | Setup | Must |
|---|---|---|
| **N1: no grant** | The same WM role, spawned first with **no handles** (`click_wm.rs:69`, `no_grant`) | It makes a focus and its activator (no capability needed), then activating it and claiming the pointer route are each `EPERM` (`caller_holds_input_system`, `kernel/src/arch/x86_64/syscall.rs:10511`). It logs `CLICKWM no-grant activate=-1 claim=-1 want=-1` and exits 0 only if both were refused; the kernel fails the scenario otherwise |
| **N1b: the content process can't route itself** | The probe, before the grant | `input::recv` on its own focus is `PermissionDenied` (check 6). std has no call that could activate it |
| **N2: not reachable from the product** | #153's host test | The `product` and image-A feature closures contain no `neo-test*` feature |
| **N3: a record forwards once** | The WM forwards the press's record, then the same tag again | The second forward is `EALREADY` (`forward_record` consumes once; `click_wm.rs:184`), and the probe received one press (check 9 requires exactly one) |

N1 runs in QEMU, so it proves the gate at run time on the same build.

## 5. The click, frames and checks (S3b's part of the S3 oracle)

- **The page** is S3a's plus `a.onclick=()=>{a.style.width="200px";console.log("click")}`.
- **The click.** xtask's HMP script waits for `CLICKWM route live cursor=0,0`, then sends `mouse_move 50 50`,
  `mouse_button 1`, `mouse_button 0`, one command each, 60 ms apart, to QEMU's real usb-mouse (`qemu-xhci` +
  `usb-mouse`, as `di1_forward`). The WM owns the cursor: it starts at the surface's origin and sums whatever motion
  arrives, so the click lands at (50, 50) whether QEMU sends one report per command or merges them.
- **The host plays the compositor.** Each kind-3 event becomes a `SendInputEvent` whose hit test is the viewport
  point at scale 1 with no scroll; script takes only `point_in_viewport` from it and hit-tests the element itself
  (`dom/window/window.rs:3407-3445`). The press carries `pressed_mouse_buttons = Primary` and the release none, as
  Servo's own tap does (`dom/document/document_event_handler.rs:1731-1745`). Script fires `click` on the release when
  the press and release hit the same element within 10 px (`:1258-1300`).
- **F2** is the first display list sent after the `click` log, drawn by WebRender on SWGL:
  - THINK §4's probes: (50, 50) blue, (150, 50) blue (`#a` is 200 wide), (250, 50) white, (50, 150) white;
  - then **every pixel** against the hand-derived frame (`click_logic.rs`, `f2_frame`: white, and `#a` blue over
    0..200 x 0..100), and its FNV-1a hash against the recorded value, `4f8beaffc285c765`. The value was computed
    from the rectangle by a separate script and pinned; an xtask host test (`s3b_click_tests.rs`) rebuilds the frame
    and checks the hash, and FNV-1a against its published vectors.
- **The probe's checks** (17): S1's two; the page's `ready`, the load, and the timer's change drawn (the pre-click
  state); N1b; the grant; the focus live; one press and one release at (50, 50); every event sent; `click` logged
  once; a list after it; F2 drawn; its probes; every pixel and the hash; the renderer's teardown (S3a's CP-111
  predicate, for F2's instance); the exit.
- **The WM's lines** xtask requires in order: N1's refusal, the activator received, `activate=0`, the route live,
  N3's replay refused, the click forwarded.

## 6. The pointer route's CP rows

| Class | S3b | Discriminator |
|---|---|---|
| **CP-37** non-IRQ-safe lock from preemptible and IF=0 contexts | **Reads, changes nothing.** `DELIVERY` is taken IF=0 on both the HID flush and the syscall side (`focus.rs` `flush`, `without_interrupts`; `deactivate` likewise). S3b adds callers of existing syscalls, not new lock sites | `di1_forward`, `hid_contention` and `input_queue_flood` stay the kernel's guards; S3b runs them unchanged in the same full tier |
| **CP-54** a bounded step whose result needs an uncapped lookup | **Reads.** A forward resolves the one target handle the caller names (no per-event lookup by id), and the route set is capped (`INPUT_ROUTE_CAP` = 32, `focus.rs:43`); S3b adds one route and one client | The activation can't fail on the cap in a fresh scenario; if it did, `activate` returns `EBUSY` and the WM prints it (a named failure, not a hang) |
| **CP-102** check against a route epoch, then an act that reads it again | **Reads.** A record minted under one route session can't be forwarded after a reclaim (`forward_record` checks the route under `DELIVERY`); S3b never reclaims mid-click | The WM claims once, before QMP's click (it prints "route live", which the HMP script waits for); a reclaim would show as `NotRoute` (`EPERM`) on the forward, printed, and the WM exits 9. `key_repeat_epoch` stays CP-102's kernel guard |
| CP-14 lost wakeup (the grant) | **Touches:** the WM parks in `sys_recv_grant` until the probe grants, and in `sys_recv` until the probe exits | Each is a rendezvous the kernel already guards (`fetch_broker`, the L5 browser's grant); a lost wake is a hang whose last WM line names the step. Every exit closes the peer, so a dead probe wakes the WM with `EPIPE` |
| **CP-53** the route's holder dies (with **CP-52**, a WM that dies between the press and the release) | **Reads; the probe now reports it.** The WM's exit drops its pointer-route focus. `InputFocus::drop` (`kernel/src/atrium/focus.rs:869-906`) clears `POINTER_ROUTE_ID`, so no more records are minted and the mouse falls back to ADR-074's kind-2 reports to the still-live client focus. The probe's focus stays active, because the probe holds it. `decode` ignores kind 2, so before this row the probe would have waited out its 60 s bound and failed check 9 without naming the cause. A WM that died after the press would leave script holding a mousedown with no mouseup: `one_click_at` refuses that | **Kernel half:** `di1_forward` drops the route and requires the kind-2 fallback to reach the client (`kernel/src/test_harness.rs:31195-31204`). **Probe half:** every loop pass polls the WM's channel with `channel::try_recv` (`SYS_TRY_RECV`, already in the A4 manifest for this use). The WM never sends and holds its end until the probe exits, so `WouldBlock` is the normal answer. A closed end (`EPIPE`, from `ipc/mod.rs`'s `try_recv` on `EndpointState::Closed`) prints `the WM's channel closed ... its pointer route is gone` with the events so far, ends the loop at once, and fails check 9 ("with the WM up throughout"). The WM's last line says where it stopped. A scenario that kills the WM on purpose is not in S3b: it would be a second Servo boot in the gate (its own build of about 16 minutes of shard time) or a two-WM sequence in this one, which isn't cheap. If wanted, it's a follow-up |
| CP-14, CP-58, CP-107, CP-111, CP-85 | As S3a: the frame after the click is the rendering loop's | S3a's rows; F2 is anchored on the `click` log, and check 16 is CP-111's predicate for F2's instance |

## 7. Gate tier and review kind (for the S3b PR)

- **Tier:** S3b changes the kernel harness and xtask (its scenario, QEMU devices and HMP script), so `gate-plan` puts
  it in `full-alone`. std doesn't change.
- **Review kind:** the kernel's input route is touched only as a caller. Two reviews, by the routing table, as the PM
  ruled:
  - a **security review** of the grant (who can reach the input system in this scenario, and that the content
    process never does), to a stand-in for Muse (a DeepSeek reviewer, or a Codex reviewer on Daybreak Blue), since
    it is Claude-authored code on an authority boundary and Muse is now the last option (PM, 2026-12-04);
  - a **contained-code review** of the probe, the WM role and the scenario, to Janus, GPT-6-Luna, high.

## 8. Open points (no decision needed yet)

- Whether QMP's `usb-mouse` reports arrive as one record per HMP `mouse_move`, or are coalesced: the stand-in WM
  sums whatever comes, so the click point holds either way. The record count is printed, not asserted.
- Whether the client must be the *keyboard* route too: `input::recv` needs its focus live, so the WM activates it.
  If pointer delivery to a non-active client is allowed, the activation is still harmless.
- **Follow-up (PM, 2026-12-05): a leg that kills the WM on purpose.** S3b reports a WM that dies mid-route (the
  CP-53 row in §6) but doesn't cause one. A leg that does needs either a second Servo scenario, with its own build
  in every gate, or a two-WM sequence in this one (a second channel, a WM variant that exits after `route live`,
  and kernel ordering). Neither is worth it now. Take it up when a later slice adds a WM-restart scenario anyway.

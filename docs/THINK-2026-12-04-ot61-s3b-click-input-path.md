<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-61 S3b, a click through the input path (design details)

**Seat:** D. **Date:** 2026-12-04. **Status:** design details, for the PM; the build waits until S3a (#151) lands.
**Parent:** `docs/THINK-2026-12-04-ot61-s3-render-loop.md` (on #151) §3 D1 (b) and D2, as the PM ruled: the probe
gets a scenario-only input-system grant, claims the pointer route and forwards records to its own focus, so the
client side receives kind-3 absolute events, the shape the browser app gets from the real WM at S4. This note fills
in the grant, the negative legs and the pointer route's CP rows, which the PM asked for while S3a waits.

## 1. The path, as the kernel has it (read from the code)

| Step | Call | Gate |
|---|---|---|
| Claim the pointer route | `SYS_INPUT_POINTER_CLAIM` (0x1B1), returns a RECEIVE-only route root | `caller_holds_input_system` (`kernel/src/arch/x86_64/syscall.rs:10268`), else `EPERM`; compiled only with `atrium-pointer-forward` (`:367`) |
| Make the client focus live | `input::create` (#28), `input::mint_activator`, then `SYS_INPUT_FOCUS_ACTIVATE` (0x1A7) on the activator | The same `caller_holds_input_system` (`sys_input_focus_activate_impl`, `:10022`); `atrium-compositor-g1` |
| A mouse report becomes a record | The usb-mouse driver stages reports; with a route claimed, `flush` mints kind-4 records for the route (`kernel/src/atrium/focus.rs:507`, `mint_records`) | Kernel only |
| The WM reads a record | `SYS_INPUT_FOCUS_RECV` on the route root (kind 4: buttons, relative motion, a sequence tag) | RECEIVE on the root |
| The WM forwards it | `SYS_INPUT_POINTER_FORWARD` (0x1B2): route, tag, target (an ACTIVATE handle), surface-local x, y | `caller_holds_input_system` (`:10324`); the route and the target are looked up by handle and right (`:10333`, `:10340`); `forward_record` consumes the tag exactly once (`focus.rs:681`) |
| The client reads it | `input::recv` on its focus: kind 3 (`INPUT_EVENT_POINTER_ABS`): buttons, phase, x, y | RECEIVE, only while the focus is the live route |

The host then sends Servo `SendInputEvent` with a `MouseButtonEvent` (`Down`, then `Up`) at (x, y), and
`hit_test_result.point_in_viewport` = (x, y): script hit-tests itself (`dom/window/window.rs:3407`).

## 2. What S3b adds to std

The probe is a std program whose A4 check allows syscalls only in std's sanctioned trampolines, so it can't use
libneo's raw wrappers (`userland/libneo/src/lib.rs:3128`, `:3197`, `:3205`). The overlay's
`std::os::neoplutarch::input` grows three calls, mirroring libneo's:

- `input::activate(activator) -> io::Result<()>`;
- `input::claim_pointer_route(reclaim: bool) -> io::Result<RawHandle>`;
- `input::forward(route, tag: u16, target: Option<RawHandle>, x: i32, y: i32) -> io::Result<()>`.

They are the same syscalls the WM makes, with the same gates. A process without the input system gets `EPERM` from
each, so adding them to std grants nothing.

## 3. The grant: scenario-only, and provably not in the product

- **Where it is made.** The kernel mints the input system once, for the session root at spawn
  (`process::root_input_system_cap`, `kernel/src/sched/process.rs:1526`, "no syscall twin"). S3b's harness block in
  `kernel/src/test_harness.rs`, under `#[cfg(feature = "neo-test-script-click-smoke")]`, passes a second minted
  handle to the probe as an `InheritedHandle`, as S1-S3a's blocks pass `root_browser_runtime_cap()`.
- **Why the product can't reach it.** `test_harness` is compiled only with `neo-test` (`kernel/src/main.rs:116-117`,
  `#[cfg(feature = "neo-test")] mod test_harness;`), and the `product` feature set (`kernel/Cargo.toml:157`) holds
  no `neo-test*` feature. The S3b PR gives both `file:line`s, as the PM asked.
- **Make it mechanical.** An xtask host test walks `product`'s feature closure in `kernel/Cargo.toml` (and image A's,
  as the ISO build names it) and fails if any `neo-test*` feature is reachable. That turns "no product or image-A
  feature set can reach it" from a reading into a check.
- **The kernel side doesn't change.** No new syscall and no new right. The grant is a handle the harness already
  knows how to pass.

## 4. The negative legs

Each is its own scenario on the same probe binary, selected by an argument the harness passes:

| Leg | Setup | Must |
|---|---|---|
| **N1: no grant** | The same probe, spawned **without** the input-system handle | `claim_pointer_route`, `activate` and `forward` each return `PermissionDenied` (`EPERM`); the probe prints all three and exits 0 only if all three refused; no record and no kind-3 event reach it |
| **N2: not reachable from the product** | The xtask host test of §3 | The `product` and image-A feature closures contain no `neo-test*` feature |
| **N3: a record forwards once** | With the grant: forward the click's down record, then forward the same tag again | The second forward fails (`forward_record` consumes once); the client gets one kind-3 event, not two |

N1 runs in QEMU, so it proves the gate at run time on the same build. N3 checks, through the real path, that a
stand-in WM can't double a click.

## 5. The click, frames and checks (S3b's part of the S3 oracle)

- **The page** is S3a's plus `a.onclick=()=>{a.style.width="200px";console.log("click")}`.
- **The click.** QMP moves the usb-mouse and clicks once the host prints that its route is live (T6, T7 in the S3
  THINK). The stand-in WM keeps the cursor from a known origin, sums the relative motion, and forwards each record
  at that point. The HMP script's moves sum to (50, 50).
- **F2** is the first display list after the `click` log:
  - probes: (50, 50) blue, (150, 50) blue (`#a` is 200 wide), (250, 50) white, (50, 150) white;
  - then its FNV-1a hash is recorded as the regression value.
- **Checks** add to S3a's:
  - the route is claimed and the focus activated;
  - a kind-4 record arrived for the click's down and its up;
  - each was forwarded, and the client received kind-3 down and up at (50, 50);
  - `click` was logged;
  - F2's probes match, then its hash.

## 6. The pointer route's CP rows

| Class | S3b | Discriminator |
|---|---|---|
| **CP-37** non-IRQ-safe lock from preemptible and IF=0 contexts | **Reads, changes nothing.** `DELIVERY` is taken IF=0 on both the HID flush and the syscall side (`focus.rs` `flush`, `without_interrupts`; `deactivate` likewise). S3b adds callers of existing syscalls, not new lock sites | `di1_forward`, `hid_contention` and `input_queue_flood` stay the kernel's guards; S3b runs them unchanged in the same full tier |
| **CP-54** a bounded step whose result needs an uncapped lookup | **Reads.** A forward resolves the one target handle the caller names (no per-event lookup by id), and the route set is capped (`INPUT_ROUTE_CAP` = 32, `focus.rs:43`); S3b adds one route and one client | The activation can't fail on the cap in a fresh scenario; if it did, `activate` returns `EBUSY` and the probe prints it (a named failure, not a hang) |
| **CP-102** check against a route epoch, then an act that reads it again | **Reads.** A record minted under one route session can't be forwarded after a reclaim (`forward_record` checks the route under `DELIVERY`); S3b never reclaims mid-click | The probe claims once, before QMP's click (it prints "route live", which the HMP script waits for); a reclaim would show as `NotRoute` (`EPERM`) on the forward, printed. `key_repeat_epoch` stays CP-102's kernel guard |
| CP-14, CP-58, CP-107, CP-111, CP-85 | As S3a: the frame after the click is the rendering loop's | S3a's rows; F2 is anchored on the `click` log |

## 7. Gate tier and review kind (the PM's ask, for the S3b PR)

- **Tier:** S3b changes the kernel harness, xtask (its scenario and QEMU devices: `qemu-xhci` + `usb-mouse`, as
  `di1_forward`) and the std overlay (`input`'s three calls). The harness and xtask put it in
  `full-alone`; the PR states it.
- **Review kind:** the kernel's input route is touched only as a caller, but std's new calls sit on the
  input-system gate. Two reviews, by the routing table:
  - a **security review** of the grant and the three std calls (who can reach the input system), to **Muse**, since
    it is Claude-authored code on an authority boundary;
  - a **contained-code review** of the probe and scenario, GPT-6-Luna, high.

  If the PM reads the std calls as core input-routing code, the second becomes GPT-6.1-Sol, high.

## 8. Open points (no decision needed yet)

- Whether QMP's `usb-mouse` reports arrive as one record per HMP `mouse_move`, or are coalesced: the stand-in WM
  sums whatever comes, so the click point holds either way. The record count is printed, not asserted.
- Whether the client must be the *keyboard* route too: `input::recv` needs its focus live, so the probe activates
  it. If pointer delivery to a non-active client is allowed, the activation is still harmless.

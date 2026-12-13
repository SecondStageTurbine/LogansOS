<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# PR draft: USB halted-endpoint recovery (B-23)

Branch `claude/usb-halt-recovery`. Design: `docs/THINK-2026-12-13-usb-halt-recovery.md` revision 3 (on
`claude/b23-usb-halt-recovery-think`), cleared for build by relay 986
(`Plans/RETURN-2026-12-13-usb-halt-recovery-r3-jarvis.md`). Not opened; no CI dispatched.

## What it does

Today a halted bulk or interrupt pipe stops for good: the drains print, repost or recycle, and the controller
stays halted (note §1). With the kernel feature `usb-halt-recovery`:

- a halting completion (§3.1: STALL, babble, transaction error, xHCI split error 36, EHCI data-buffer
  error) is recorded in the drain, and the pipe's buffers are held instead of reposted;
- a `usb-service` kernel thread (any controller, independent of `usb-hotplug`) runs the hard path on the
  pipe with no class lock held, under one two-clock deadline per attempt, a budget of 3 attempts per pipe
  and 6 per device in any 10 s, and 20/40/80 ms backoff;
- success reposts every held and in-ring buffer (TX frames are dropped and counted); a give-up latches
  CDC-ECM's link Down or withdraws a HID device (held keys and buttons released); a device found gone is
  left to the hotplug path.

Drivers covered: CDC-ECM (all three pipes), HID keyboard, HID mouse, on xHCI and EHCI.

## Commits

| Commit | Step |
|---|---|
| 37909b841 | 1. `halt_logic.rs` and host tests |
| 3e2ef68ed | 2. xHCI: identity-routed EP0 and command waits, the command owner, the two-clock `Bound`, slot generation |
| 8c2a1a6bc | 3-4. xHCI and EHCI hard paths, `usb/halt.rs`, `usb-service`, CDC-ECM |
| 496dde899 | 4. QEMU A; a stalled device clear accepted after the EP0 repair (change from r3, below) |
| 46ede5f77 | 5a. HID keyboard and mouse, `withdraw()` |
| 3a28fcae2 | 5b. QEMU B (EHCI raw probe) |
| 7563019d6 | recovery waits capped; H16 checks of the real waits |
| 89cd72694 | `usb-halt-recovery` pulls in `tick-sleep` (CP-81) |
| e2f5e3af7 | `ai-ops-tests` declares the feature (workspace clippy cfg check) |
| 33e73d880 | the module-wide `dead_code` allow in `halt_logic` removed (weakening guard) |

Branch `claude/usb-halt-recovery-r3`, on main `5e1e8f074`. The earlier `claude/usb-halt-recovery`, `-r1` and
`-r2` are superseded (rebases; force-push is refused from this seat).

## One change from note r3 (needs the reviewer's eye)

QEMU's `usb-net` does not implement `CLEAR_FEATURE(ENDPOINT_HALT)`: `usb_net_handle_control` falls to its
default branch and answers STALL (`hw/usb/dev-network.c`, v10.2.3 `2e7e8b7eae85` and v8.2.2, read raw).
Under r3's H10 rule (a stalled clear fails the attempt) no attempt could succeed there. The build follows
Linux's usbnet instead: `usbnet_deferred_kevent` (`drivers/net/usb/usbnet.c` at `09a36f3815fa`,
GPL-2.0-or-later, read for principle) treats `-EPIPE` from `usb_clear_halt` as done, clears its halt flag and
restarts the queue. Here a STALLed clear first repairs EP0 with H10's barrier (Reset Endpoint on DCI 1, its
pending events dropped, empty ring, Set TR Dequeue), then counts the clear as done; a failed repair is
still Dead. On EHCI the control path has already restarted the EP0 queue. Counted as `clear_stalled` on the
`usb-summary: halt` line. Risk: a real device that STALLs the request but is halted would leave the toggles
unsynchronised; its next halt is charged to the same budget, so it ends Dead.

## The off mode, and what changes with it off

Off (`usb-halt-recovery` not built): no thread, no recording; every drain reposts and recycles as before.
The QEMU A and B controls run this configuration.

Unconditional (these are the R2-1 migration obligations, needed whichever way the feature is set):

- EP0 control waits (`control_in`, `control_no_data`, `control_out`) remove only an event of their own
  slot and DCI 1; other events stay in `PENDING`. A single device's transfer consumes the same events as
  before.
- Commands go through `CMD_OWNER` and are matched by the command TRB's address before removal. Completions
  of commands whose waiter gave up are dropped by the next owner (counted). This replaces the 64-try
  "older completion" loop.
- Routed events carry their pipe's epoch (never moves with the feature off).
- The hotplug removal path bumps a per-slot generation and drops that slot's pending events.
- EHCI hubs each have their own lock; the hub list is held only to copy a handle out.
- The class drivers keep their device and pipes in `Option`s (always present with the feature off).

Product image A kernel `.text` (`cargo xtask size-budget`, fixed `NEO_BUILD_ID`):

| Build | `.text` | Against the 1,633,221 B ceiling |
|---|---|---|
| main `2d84bdbb1` | 1,612,101 B | 21,120 B under |
| this branch, feature off | 1,617,413 B (+5,312) | 15,808 B under |
| this branch, feature on in image A | 1,652,805 B (+40,704) | **19,584 B over** |

Turning the feature on in image A therefore needs a ceiling raise, a decision for the PM and J.c. The
Lenovo run image is built separately.

## Trap bank (note §5) and what shows each

| # | Discriminator in the build | Evidence |
|---|---|---|
| H1 | `halt::attempt` refuses unless preemption is enabled and, once the scheduler runs, IF=1; class locks released before; every line staged under a lock and printed after it | code; the HID service step runs the attempt outside its IF=0 device lock |
| H2 | v1 is hard path only: Reset (or confirmed Stop after a Reset in the series) before every device clear | host `xhci_halted_origin_full_sequence`, `origin_without_a_hard_reset_is_refused`; QEMU can't show toggles |
| H3 | state read, command, readback Stopped; Halted after a Stop takes Reset | host `h3_running_then_halted_takes_the_reset`, `h3_unconfirmed_stop_is_a_failed_stage` |
| H4 | new per-slot generation (bumped by hotplug removal); root port connected, enabled, U0; each hub on the route by GET_PORT_STATUS; checked before every stage; an unreadable hub is a failed stage, not Gone | host `h4_gone_at_admission_or_mid_sequence`, `unreadable_route_is_a_failed_stage_not_gone` |
| H5 | held lists plus ring tables reclaimed on success | QEMU A: notifications resume after each recovery; DHCP on the bulk pipes |
| H6 | per-pipe and per-device sliding windows, success doesn't reset | host `failed_attempt_returns_to_halted_and_keeps_counting`, `success_does_not_reset_the_window`, `device_budget_spans_pipes` |
| H7 | `Recovering` admits one attempt; the device is out of its driver while it runs | host `record_sets_halted...`; QEMU A ran a hot-added keyboard's enumeration in the same window, but the logs show it after the recovery, so it is not evidence of overlap |
| H8 | `tt_clear` per controller, pipe type and code | host `tt_rule_per_controller_kind_and_code`; hardware hub test still needed |
| H9 | only a recorded halt authorises an attempt | host `h9_no_attempt_without_a_record`; QEMU `usb_halt_ecm_norecord` |
| H10 | EP0 repair with the data pipe's barrier; failed repair is Dead | host `h10_ep0_stall_repairs_then_continues_or_dies`; QEMU A exercises the repair on every recovery (`clear_stalled=2`) |
| H11 | codes 36 (xHCI) and 2 (EHCI) halting; unknown codes counted | host `classification_table` |
| H12 | epoch stamped at routing, bumped at the drain after a confirmed stop; ring zeroed before reuse | QEMU A: injection with the ring partly full and again after it wrapped |
| H13 | `CMD_OWNER` across submit and wait; completion matched by TRB address | code; see H7 on the overlap evidence |
| H14 | one deadline into every wait and lock admission; each stage checks it | host `h14_a_deadline_that_passes_mid_stage` |
| H15 | identity-routed EP0 waits; unmatched events kept until their slot retires | QEMU A: a foreign slot's EP0 event survives this device's GET_STATUS and leaves only on `retire_slot` (the old type-only wait would have taken it first) |
| H16 | `recovery_wait` logic; the real waits stop at `WAIT_ITERATION_CAP` (xHCI event wait, command-owner admission) and `WAIT_CAP` (EHCI `CMD_LOCK`) | host `h16_frozen_clocks_end_at_the_cap`, `h16_stopped_tick_ends_on_the_tsc`; kernel checks in `usb_halt_ecm`, `usb_halt_ecm_norecord`, `usb_halt_msc` with a deadline that never comes |
| H17 | raw probe outside `msc_logic::command`; counters on `Transport::clear` and the Bulk-Only reset | QEMU B: `old_recover 0->0 bot_reset 0->0` in both runs |

## Concurrency pitfall bank (`docs/concurrency-pitfalls.md`)

| CP | Introduce / guard / N-A | How |
|---|---|---|
| CP-1 lock order | guard | Order: class lock (released before recovery) → device EP0 (the device is out of its driver) → `CMD_OWNER` → `CONTROLLER`. `CMD_OWNER` is unordered for lockdep: it is taken with at most a class lock (configure) held and nests only `CONTROLLER` and the IRQ-safe event state. EHCI: a hub's lock → `CMD_LOCK` (inside the queue reset). |
| CP-2 / CP-3 | guard | No recovery wait runs with IF=0 (H1); the HID IF=0 sections only record. |
| CP-18 single in flight | guard | One command in flight under `CMD_OWNER` (H13). |
| CP-37 / CP-56 | unchanged | The HID device locks keep their IF=0 discipline; the service takes them through the same `device()` accessors. `hid_contention` is in the regression run. |
| CP-58 periodic rescuer | guard | H9: the service tick alone recovers nothing (`usb_halt_ecm_norecord`). |
| CP-71 printing under a lock | guard | Every halt line is staged and printed after the class lock; `withdraw()` prints through the stage-only log. |
| CP-73 back-to-back IF=0 | N-A | The HID service step's sections are separated by IF=1 work and run once per tick, not in a tight loop. |
| CP-78 ring ordering | guard | The transfer ring is zeroed, its Link TRB re-armed and the producer reset only after the endpoint reads Stopped, before Set TR Dequeue. |
| CP-80 spin-counted waits | guard | Recovery waits end on the tick and the TSC; the iteration cap is only the frozen-clock backstop. |
| CP-81 nap compiled out | guard (new) | `usb-halt-recovery` pulls in `tick-sleep`, so the idle `usb-service` parks. |

## Prior art

As note §2 (each source read for principle only, licences from the files' own headers): Linux
`xhci-ring.c`, `xhci.h`, `message.c`, `ehci-q.c`, `usbnet.c`, `hid-core.c` at `09a36f3815fa`; FreeBSD
`xhci.c`, `usb_transfer.c` at `fc71b89d21ee`; QEMU `dev-network.c`, `dev-hid.c`, `core.c`, `dev-storage.c`,
`hcd-xhci.c`, `hcd-ehci.c` at `v10.2.3` `2e7e8b7eae85`. Added in the build, read raw with `curl`:
`usbnet.c`'s `usbnet_deferred_kevent` (the `-EPIPE` rule above); QEMU `dev-network.c` `v8.2.2` (local QEMU)
and `v10.2.3` (CI): `usb_net_handle_statusin` stalls an IN under 8 bytes, the same in both; QEMU
`dev-storage.c` `v10.2.3`: `usb_msd_handle_control` accepts the endpoint CLEAR_FEATURE. Nothing copied. No
upstream contribution.

## I-14 (connectivity drivers)

- (a) No governance lock on any recovery path, and no ISR change: the ISR still only routes events.
- (b) Recovery is preemptible (H1), bounded per attempt (510 ms target with a healthy clock, the iteration
  cap without) and per device (6 attempts per 10 s, then Dead).
- (c) No new DMA destination: the rings, the EHCI arena pages and the report spans were already fenced.
  `fence_refusals` is 0 in QEMU A.

## Tests run (local, not CI)

- Host: `cargo test -p ehci-logic-tests` 78 pass (`halt_tests.rs`).
- QEMU A (system QEMU 8.2.2; the local QEMU 10 build lacks slirp): `usb_halt_ecm`, `usb_halt_ecm_off`,
  `usb_halt_ecm_norecord` PASS.
- QEMU B (QEMU 10.2.3): `usb_halt_msc`, `usb_halt_msc_off` PASS.
- Regression at the code of `a32c832be` (identical outside `halt_logic.rs`'s attribute and the
  `ai-ops-tests` manifest): `usb_enumerate`, `usb_hid_mouse`, `usb_hotplug`, `usb_storage_read`,
  `usb_msc_write`, `usb_storage_unplug`, `usb_ehci_hs`, `usb_ehci_hid`, `usb_storm`, `usb_xhci_select`,
  `input_path_console`, `usb_persist_unplug_midwrite`, `usb_ethernet` PASS, and the five new scenarios PASS.
  `hid_contention` FAILs (`hid_contention_place_holder_failed`) and fails the same way on main `02ee028eb`
  locally, so it is this machine's QEMU setup, not the branch.
- Close-gate satisfied at `33e73d880` on main `5e1e8f074`; the test-weakening guard reports 9 flagged, all
  named (the neo-test seams' `#[allow(dead_code)]` and one `too_many_arguments`).
- Kernel clippy with `-D warnings`: default, product, product with the feature, usb-storage, mt7601u (only
  the old `rng` dead-code errors), usb-hotplug with usb-hid, usb-ehci sets, the scenario features.

## What isn't shown

- Device-side halt, toggles, valid-traffic stalls, TT behaviour and unplug during recovery (note §4): the
  hardware acceptance stays as proposed.
- The EHCI ECM and HID wiring at runtime: QEMU B runs the EHCI hard path on a storage pipe only.
- H7/H13 overlap: see the table.
- xHCI hub-route admission ran only for root-port devices in QEMU A (no hub on the path).

## Weakened anything?

No test, assert, timeout or guard was weakened. The command wait's 64-try loop that discarded other
completions is replaced by an identity match. Recovery waits have a lower iteration cap than other waits
(a tighter bound). Scenario timeouts for the five new scenarios are 420 s, as `usb_ethernet`'s.

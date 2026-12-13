<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: halted-endpoint recovery for USB interrupt and bulk pipes (B-23)

**Status:** design note, docs only (Seat K, 2026-12-13). Nothing here is built yet.
**Backlog:** B-23. **Found by:** Seat J; confirmed from source by a cross-family reviewer
(`Plans/RETURN-2026-12-13-print-sites-followup-atlas.md`, item 4).
**Read against:** `main` at `29661e733`.

## 1. The gap

When a USB data pipe halts (a STALL handshake, or babble, or repeated transaction errors), the host controller stops
that endpoint: xHCI puts its endpoint context in the Halted state; EHCI sets the Halted bit in the queue head's
overlay. Nothing more runs on that pipe until software restarts it. For a functional STALL the device has also halted
its own end, and only `CLEAR_FEATURE(ENDPOINT_HALT)` on EP0 clears it.

Today:
- **CDC-ECM** (`kernel/src/drivers/usb/cdc_ecm.rs`): `drain_rx` (`:654`) prints `cdc-ecm: bulk-in completion code=N
  (E5)` and reposts the buffer (`:680`); `drain_tx` (`:634`) prints the bulk-out line and returns the buffer to
  `tx_free`. The interrupt (notification) pipe is drained the same way.
- **HID keyboard and mouse** (`hid_keyboard.rs:284`, `:360`; `hid_mouse.rs:262`, `:315`): print
  `hid-…: interrupt completion code=N` and repost the report slot.
- A repost only enqueues a TRB and rings the doorbell (`xhci.rs:2038`), or appends a qTD (`ehci.rs:1110`). On a
  halted endpoint neither ever runs.
- The controller-neutral recovery exists, `host::Claimed::recover` (`host.rs:258-264`), sequenced and bounded by
  `msc_logic::clear_halt_by` (`msc_logic.rs:867-904`). It is compiled for `usb-storage` only, its only caller is
  `msc.rs:272`, and the xHCI steps under it compile for `mt7601u` or `usb-storage` (`xhci.rs:2197-2252`).

So a real halt on a HID or ECM pipe is **a silent stop, not a retry loop**: one error line, then nothing completes on
that pipe for the rest of the boot. A USB keyboard or mouse goes dead; an ECM adapter loses RX, TX or link
notifications. (The Lenovo 80E3's built-in keyboard and touchpad are PS/2 and are not affected; Monday's AX88179 is,
on xHCI or EHCI. The read-only answer to the PM, 2026-12-13, has the details and the photo signature:
`status=no-lease` with `tx_complete` below the number of discovers sent.)

## 2. Prior art (trap-mining pass)

Read for principle only. No code or specification text is copied; GPL and LGPL code is never copied into our tree.
Every source was fetched with `git` at the commit named, not through a summarizing fetch.

| Source | Licence | Commit, date | What it does (principle) |
|---|---|---|---|
| Linux `drivers/usb/host/xhci-ring.c` | GPL-2.0 | `09a36f3815fa`, 2026-12-12 | `xhci_halted_host_endpoint`: a STALL always halts the host endpoint (control endpoints included); babble halts; a transaction error halts too. `xhci_handle_halted_endpoint`: one Reset Endpoint per endpoint at a time (an `EP_HALTED` pending flag), a *soft* reset (Transfer State Preserve) for transaction errors up to `MAX_SOFT_RETRY`, a *hard* reset (toggle cleared) otherwise; **never reset a non-EP0 endpoint of a disconnected device** (it can hang the host): cancel its transfers instead. A Stop Endpoint can race a stall; the code handles the context-state error that follows. |
| Linux `drivers/usb/core/message.c` (`usb_clear_halt`) | GPL-2.0 | same | Send `CLEAR_FEATURE(ENDPOINT_HALT)`; only on success reset the host's toggle for that endpoint (`usb_reset_endpoint`). It does not verify the clear "took" (some devices lock up if checked). Clearing a non-halted endpoint is harmless. |
| Linux `drivers/net/usb/usbnet.c` | GPL-2.0 | same | The completion path only sets `EVENT_RX_HALT` / `EVENT_TX_HALT` and defers; the clear runs in a work item ("needs a thread context"), RX and TX separately. |
| Linux `drivers/hid/usbhid/hid-core.c` | GPL-2.0 | same | `hid_io_error`: exponential backoff (13, 26, 52, 104 ms…), and after about 1 s of continuous errors, give up on clearing and reset the device. The clear runs from a work item. |
| Linux `drivers/usb/host/ehci-q.c` | GPL-2.0 | same | The QH keeps the data toggle in hardware; only a clear-halt resets it. Low/full-speed halts behind a TT need a Clear-TT-Buffer, **except after a STALL**: some hubs' TTs malfunction if cleared after one. |
| FreeBSD `sys/dev/usb/controller/xhci.c` | BSD-2-Clause | `fc71b89d21ee`, 2026-12-13 | `xhci_configure_reset_endpoint`: read the endpoint context state first; Halted → Reset Endpoint; Stopped → nothing; otherwise Stop Endpoint; then Set TR Dequeue; all under the command lock. If Reset Endpoint fails, drop and re-add the endpoint, which also resets the toggle. |
| FreeBSD `sys/dev/usb/usb_transfer.c` | BSD-2-Clause | same | A generic clear-stall transfer per endpoint, serialized behind the endpoint's own queue (`usb_do_clear_stall_callback`). |
| QEMU `hw/usb/dev-network.c` | MIT | `v10.2.3` (`2e7e8b7`) | `usb_net_handle_statusin`: an IN transfer shorter than 8 bytes on the notification endpoint returns STALL. Any endpoint other than 1 (IN), 2 (IN) or 2 (OUT) stalls. |
| QEMU `hw/usb/core.c` | GPL-2.0-or-later | same | A non-success completion marks the device endpoint halted; **the next packet submitted clears it** (QEMU does not need `CLEAR_FEATURE`). |
| QEMU `hw/usb/hcd-xhci.c` | LGPL-2.1-or-later | same | On a STALL the endpoint context goes Halted (dequeue at the stalled TD); Reset Endpoint on a non-halted endpoint returns Context State Error. |
| QEMU `hw/usb/hcd-ehci.c` | GPL-2.0-or-later | same | STALL sets the qTD Halted bit and raises USBERRINT. |
| QEMU `hw/usb/dev-hid.c` | MIT | same | IN on the interrupt endpoint never stalls; only OUT tokens or a wrong endpoint do. |

No upstream contribution is planned, so no project's AI-contribution policy applies.

### Trap bank (each with its discriminator)

| # | Trap | Discriminator |
|---|---|---|
| H1 | Recovery run from the completion path, under the device lock (HID's is an `IrqSafeMutex`, IF=0) | A debug assertion at the recovery entry: IF=1, no `IrqSafeMutex` held, no governance lock held (I-14(a)); the scenario's serial shows the recovery line printed from the service step, not from a drain |
| H2 | Host toggle and device toggle out of step after the clear (host reset without device clear, or the reverse): the next packet is silently dropped | Hard reset and `CLEAR_FEATURE` always together for STALL and babble; a soft reset never sends `CLEAR_FEATURE`. Host test of the classification table. On hardware: the first frame after recovery arrives |
| H3 | Reset Endpoint sent to an endpoint that isn't Halted (a Stop raced the stall) | Read the endpoint context state first (FreeBSD's order); Context State Error is reported as its own line, then Stop + Set TR Dequeue |
| H4 | Resetting an endpoint of a device that has gone (unplug): can hang the controller | Recovery first checks the port still reports the device connected; if not, the pipe is marked gone and left to the hotplug removal path |
| H5 | Buffers posted before the halt never complete after Set TR Dequeue restarts the ring empty: their table entries leak and the RX pool shrinks each time | After recovery the driver reclaims every buffer still in its ring table for that pipe and reposts them; a counter of posted RX buffers is checked equal before and after in the scenario |
| H6 | A recovery loop: the endpoint halts again at once, forever | A per-endpoint budget (§3.4) and a give-up line; the host test drives repeated halts past the budget |
| H7 | Two recoveries of one endpoint at once (RX drain and the service step) | One `Recovering` state per pipe, set under the driver lock; a second request while set is dropped (Linux's `EP_HALTED` pending flag) |
| H8 | TT clear after a STALL on a full/low-speed device behind a high-speed hub (some hubs' TTs then malfunction) | Clear-TT-Buffer only for errors other than STALL, as the existing EHCI rule does (relay 656); xHCI likewise |
| H9 | A periodic rescuer hides a missing trigger (CP-58): the 250 ms service tick would "recover" an endpoint even if the halt was never recorded | The recovery runs only from a recorded halt; the scenario asserts the halt record line precedes the recovery line, and a control with recovery off shows the pipe stays dead |
| H10 | The recovery's control transfer itself stalls (EP0 protocol stall): the clear failed | `CLEAR_FEATURE` failure counts as a failed attempt against the budget; it is not retried inline |

## 3. Design

### 3.1 Where it runs

- **The completion path only records.** In `drain_rx`, `drain_tx`, the interrupt drain and the HID drains, a
  completion whose code means the endpoint halted (§3.3) sets the pipe's state to `Halted { code, at }`, does **not**
  repost, and prints one line: `usb: halt driver=<name> ep=<addr> code=<cc> - recovery queued`. Other error codes keep
  today's behaviour.
- **The recovery runs in process context with no driver lock held.** A `service()` step on each driver:
  1. under the driver lock, if a pipe is `Halted` and its backoff has passed, move it to `Recovering` and take the
     pieces the recovery needs out of the locked state (the pipe and the control handle: `Option::take`);
  2. release the lock;
  3. run the recovery (§3.2), bounded by a deadline;
  4. retake the lock, put the pieces back, reclaim and repost the buffers that were in that pipe's ring table (H5),
     and set the pipe `Running`, or `Dead` if the budget is spent.
- **Who calls `service()`.** The USB port service kernel thread (`usb-ports`, every 250 ms, `usb/mod.rs`), and for
  ECM also `boot_eth0`'s pump loop during DHCP, so a halt in the boot's own window is recovered within it. Neither
  holds a driver lock when it calls.
- This keeps every rule the pitfall bank sets for these locks: CP-37 and CP-56 (HID's `PRIMARY` and device lock are
  `IrqSafeMutex`, IF=0: nothing slow inside them); CP-63 (no spin lock, ECM's `SwitchMutex` included, held across a
  command or control-transfer wait); CP-64 (no long IF=0 section); CP-71 (the lines are printed outside the locks);
  CP-111 (no last-reference drop under a global lock). I-14(a): no governance lock is taken. I-14(c): the ring and the
  buffers are already fenced; Set TR Dequeue points at the same fenced ring, and the reposted buffers are the same
  fenced buffers.

### 3.2 The sequence

Reuse `host::Claimed::recover` and `msc_logic::clear_halt_by`, moved out from under `usb-storage` into the new feature
(§3.5), with one addition: the soft path.

**xHCI** (xHCI 1.2 §4.6.8 Reset Endpoint, §4.6.9 Stop Endpoint, §4.6.10 Set TR Dequeue Pointer, §4.8.3 endpoint
states; section numbers only, no text, to be checked against the spec copy at build time):
1. Read the endpoint context state. Halted: Reset Endpoint, hard (toggle cleared) for STALL and babble, soft
   (Transfer State Preserve) for a transaction error. Running (a Stop raced the stall, H3): Stop Endpoint. Stopped:
   nothing.
2. Set TR Dequeue to the ring's current enqueue position with its cycle state, so the ring restarts empty.
3. Hard path only: `CLEAR_FEATURE(ENDPOINT_HALT)` on EP0 for that endpoint (USB 2.0 §9.4.1; the clear resets the
   device's toggle, §9.4.5).
4. Full or low speed behind a high-speed hub, error other than STALL: Clear-TT-Buffer on the hub (H8).
5. Back in the driver: reclaim and repost (H5).

**EHCI** (EHCI 1.0 §4.10, queue heads and the halted overlay; USB 2.0 §11.17.5, Clear_TT_Buffer):
1. The queue head stopped itself when it halted. Restart it empty (`Pipe::requeue`, `ehci.rs:1147`), with the overlay
   toggle at DATA0 on the hard path.
2. Hard path: `CLEAR_FEATURE(ENDPOINT_HALT)` (`ehci.rs:1090`, ungated).
3. The TT rule as on xHCI (H8); the existing EHCI TT handling (relay 656) already follows it for control transfers.
4. Reclaim and repost.

### 3.3 Which completion codes start a recovery

| Code | xHCI | EHCI (mapped) | Path |
|---|---|---|---|
| Stall Error (6) | halts | Halted bit, CERR not exhausted | hard + `CLEAR_FEATURE` |
| Babble Detected (3) | halts | Babble | hard + `CLEAR_FEATURE` |
| USB Transaction Error (4) | halts | CERR exhausted (XactErr) | soft, no `CLEAR_FEATURE` (the device isn't halted) |
| Short Packet, Success | no | no | none (today's path) |
| anything else | no change from today | | none; printed as today |

The classification is a pure function (host-tested), in the shape of `msc_logic`.

### 3.4 Bounded retries and the give-up line

- **Budget per endpoint:** at most 3 recoveries within any 10 s window; transaction-error soft resets count against
  the same budget.
- **Backoff before each attempt:** 20 ms, 40 ms, 80 ms (the principle of Linux HID's 13/26/52 ms, in our 10 ms
  ticks).
- **Each attempt has a deadline:** 500 ms for the whole sequence (`msc_logic::Deadline`); a step that would start past
  it does not start (`clear_halt_by`'s existing rule).
- **Give up:** `usb: halt driver=<name> ep=<addr> code=<cc>: recovery gave up after 3 tries in 10 s - replug the
  device`, printed once. The pipe is `Dead`: ECM reports link down (the eth0 status says so), HID is dropped from the
  input route as if unplugged. A replug re-enumerates it through the normal hotplug path.
- **Device gone (H4):** no reset; `usb: halt driver=<name> ep=<addr>: device gone - not recovering`.
- **Success:** `usb: halt driver=<name> ep=<addr> recovered in <ms> ms (try k/3)`.
- **Counters:** halts, recoveries and give-ups per driver in the `usb-summary` block. Optionally `ep_errors` in
  `net-summary` (one field; the privacy test's field list grows by one name).

### 3.5 The off mode

A kernel feature `usb-halt-recovery`.
- **Off:** today's behaviour, bit for bit. The drains repost on error as now; `recover` stays compiled for
  `usb-storage` only; no `service()` work is done. The host test of the classification is unaffected.
- **Regression for the kill-switch:** the QEMU scenario's control is the same boot with the feature off; it must
  show the pipe staying dead (no completions after the halt). That is today's behaviour, so "off ≡ previous layer" is
  proven by the control itself.
- It goes into the product image only after the scenario and a cross-family review pass; the Lenovo run image can
  take it earlier as an `iso` flag if J.c. wants it for a bring-up run.

### 3.6 Invariants

No new invariant. I-14(a) and (c) are kept (§3.1). The budget makes the recovery's cost bounded (H6).

## 4. Testing

**Host tests (pure logic):** the classification table (§3.3); the budget, backoff and give-up (§3.4), driven past the
budget; the device-gone rule; one recovery at a time per pipe (H7); the off mode returning "no recovery" for every
code.

**QEMU scenario A: a real halt on a live interrupt pipe, xHCI.** QEMU 10.2.3's `usb-net` stalls an IN transfer shorter
than 8 bytes on its notification endpoint (`dev-network.c`, `usb_net_handle_statusin`), and QEMU's xHCI then puts
that endpoint context in Halted. A test-only feature makes the ECM driver post one 4-byte notification transfer
after the link is up.
- Pass: the halt record line, then the recovery line, then a normal notification completes on the same pipe, and
  DHCP still leases.
- Control (`usb-halt-recovery` off, must FAIL): no notification completes after the halt.

**Scenario B: the same on `usb-ehci`.** QEMU's EHCI sets the qTD Halted bit and raises USBERRINT on the STALL.

**What QEMU cannot prove, stated so nobody relies on it:**
- **Device-side halt.** QEMU clears the device's halt on the next packet, so `CLEAR_FEATURE` is sent but its effect
  isn't checked. QEMU does not model data toggles either, so H2 is checked only by the host test and the sequence.
- **Bulk pipes.** QEMU's `usb-net` bulk endpoints don't stall for valid transfers, and `dev-hid`'s interrupt IN never
  stalls. Bulk and HID share the sequence with scenario A's interrupt pipe and with `msc`'s existing bulk recovery.
  No scenario reaching `msc.rs:272` was found in `tools/xtask`, so scenario A is the generalized path's first QEMU
  proof.
- **Real silicon:** a halt can't be induced on demand on the AX88179. The acceptance evidence is the recovery line on
  a bare-metal run if a halt ever happens.

## 5. Build order and size

1. The pure logic and its host tests (classification, budget, `Recovering` state). No kernel change in behaviour.
2. Ungate `recover`, the xHCI helpers and EHCI's `clear_endpoint_halt` under `usb-halt-recovery`, and add the soft
   path.
3. ECM: record, `service()`, reclaim and repost; scenario A and its control; scenario B.
4. HID keyboard and mouse: the same, without a scenario of their own (QEMU can't stall them), reviewed against ECM's.
5. Cross-family review (contained code, GPT-6-Luna high), with the security-of-locks items of §3.1 as its checklist.

Size: not measured. The recovery code already exists for storage; the new parts are the classification, the
`service()` steps and the soft-reset flag. The product image's `.text` cost is measured at step 2 with
`cargo xtask size-budget` against today's headroom (21,120 B at `a89fafaf8`).

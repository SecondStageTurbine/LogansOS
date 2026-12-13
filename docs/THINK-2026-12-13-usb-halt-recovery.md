<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: halted-endpoint recovery for USB interrupt and bulk pipes (B-23)

**Status:** design note, docs only (Seat K, 2026-12-13), **revision 2**. Nothing here is built yet.
**Backlog:** B-23. **Found by:** Seat J; confirmed from source by a cross-family reviewer
(`Plans/RETURN-2026-12-13-print-sites-followup-atlas.md`, item 4).
**Review of revision 1:** relay 965, `Plans/RETURN-2026-12-13-usb-halt-recovery-note-jarvis.md` (revise before
build). §8 maps each of its findings to the section that answers it.
**Line references:** `main` at `4b4afe97a`, the commit relay 965 read. Files are under `kernel/src/drivers/usb/`
unless named otherwise.

## 1. The gap

A halted data pipe stops for good:

- The HID keyboard and mouse count and print the error and repost the same report slot (`hid_keyboard.rs:358`,
  `:362`; `hid_mouse.rs:313`, `:317`).
- CDC-ECM bulk RX prints and reposts (`cdc_ecm.rs:676-681`). Bulk TX returns the buffer to `tx_free` even on an
  error (`:647`); later sends still go to the halted pipe (`:806`). The notification pipe's errors are ignored by the
  success-only parser (`:696`) before an unconditional repost (`:737`), so on that pipe the stop can be completely
  silent.
- An xHCI submit writes a Normal TRB and rings the doorbell (`xhci.rs:2038`); an EHCI submit appends a qTD
  (`ehci.rs:1130`), and `Queue::push` never clears a halted overlay (`:717`).
- The neutral recovery `host::Claimed::recover` is compiled for `usb-storage` only (`host.rs:258`), called only by
  `msc.rs:272`; the xHCI helpers under it compile for `usb-storage` or `mt7601u` (`xhci.rs:2197`, `:2225`, `:2251`).

So: error completion, then recycle or repost, then the controller is still halted, then nothing more on that pipe.
Other endpoints keep working. (The Lenovo 80E3's own keyboard and touchpad are PS/2 and are not affected. A USB
network adapter is; Monday's checklist has a line for it.)

## 2. Prior art (trap-mining pass)

Read for principle only. Nothing is copied from these files or from any specification; GPL and LGPL code is never
copied into our tree. Each file was fetched with `git` at the commit named, and its licence is recorded **as its own
header states it**.

| Source | Commit, date (as git records it) | The file's licence header, verbatim in substance |
|---|---|---|
| Linux `drivers/usb/host/xhci-ring.c` | `09a36f3815fa`, 2026-12-12T18:30:45-08:00 (2026-12-13 02:30 UTC) | `SPDX-License-Identifier: GPL-2.0` |
| Linux `drivers/usb/host/xhci.h` | same | `SPDX-License-Identifier: GPL-2.0` |
| Linux `drivers/usb/core/message.c` | same | `SPDX-License-Identifier: GPL-2.0`, and the text "Released under the GPLv2 only." |
| Linux `drivers/usb/host/ehci-q.c` | same | `SPDX-License-Identifier: GPL-2.0+` |
| Linux `drivers/net/usb/usbnet.c` | same | `SPDX-License-Identifier: GPL-2.0-or-later` |
| Linux `drivers/hid/usbhid/hid-core.c` | same | `SPDX-License-Identifier: GPL-2.0-or-later` |
| FreeBSD `sys/dev/usb/controller/xhci.c` | `fc71b89d21ee`, 2026-12-13T01:00:22-05:00 | `SPDX-License-Identifier: BSD-2-Clause` |
| FreeBSD `sys/dev/usb/usb_transfer.c` | same | `SPDX-License-Identifier: BSD-2-Clause` |
| QEMU `hw/usb/dev-network.c` | `2e7e8b7eae85` (tag `v10.2.3`), 2026-05-25T20:13:18+03:00 | MIT permission notice ("Permission is hereby granted, free of charge…"); no SPDX line |
| QEMU `hw/usb/dev-hid.c` | same | MIT permission notice; no SPDX line |
| QEMU `hw/usb/core.c` | same | MIT permission notice; no SPDX line |
| QEMU `hw/usb/dev-storage.c` | same | "This code is licensed under the LGPL." (no version named) |
| QEMU `hw/usb/hcd-xhci.c` | same | GNU Lesser General Public License, version 2.1 or (at your option) any later version |
| QEMU `hw/usb/hcd-ehci.c` | same | GNU Lesser General Public License, version 2.1 or (at your option) any later version |

What each teaches (principle):
- **Linux `xhci-ring.c`:** a STALL always halts the host endpoint. Babble, USB transaction error and split
  transaction error (`COMP_SPLIT_TRANSACTION_ERROR`, code 36 in `xhci.h`) halt every non-isochronous endpoint. One
  Reset Endpoint per endpoint at a time. A soft (Transfer State Preserve) reset is only for a transaction error, at
  most a few times, never on a TT-routed slot, and it restarts the ring **without** cancelling the current TD: a
  resume, not a flush. Never reset a non-EP0 endpoint of a disconnected device; cancel instead. The TT buffer is
  cleared for a non-control functional STALL and other async errors, never for interrupt pipes, and not for a
  control protocol STALL.
- **Linux `message.c` (`usb_clear_halt`):** send `CLEAR_FEATURE(ENDPOINT_HALT)`; only on success reset the host's
  toggle for that endpoint. Clearing an endpoint that isn't halted is harmless.
- **Linux `usbnet.c`, `hid-core.c`:** the completion only flags the halt; the clear runs from a work item in
  process context. HID backs off (13, 26, 52, 104 ms…) and resets the device after about 1 s of errors.
- **Linux `ehci-q.c`:** the QH keeps the data toggle in hardware; only a clear-halt resets it. A TT buffer is
  cleared after an async split error, except after a STALL, because some hubs' TTs malfunction if cleared then.
- **FreeBSD `xhci.c`:** read the endpoint context state first. Halted: Reset Endpoint. Stopped: nothing. Otherwise:
  Stop Endpoint. Then Set TR Dequeue, all under the command lock. If Reset fails, drop and re-add the endpoint, which
  also resets the toggle.
- **FreeBSD `usb_transfer.c`:** one generic clear-stall transfer per endpoint, serialized behind the endpoint's queue.
- **QEMU (the emulator we test on):**
  - `usb-net` stalls a notification-endpoint IN shorter than 8 bytes;
  - `usb-msd` stalls a bulk-OUT command block that isn't 31 bytes, without entering its "needs reset" state;
  - `core.c` clears the device-side halt on the next packet;
  - `hcd-xhci.c` halts the endpoint on a STALL, keeping the dequeue at the stalled TD, and answers Reset Endpoint
    on a non-halted endpoint with Context State Error;
  - `hcd-ehci.c` sets the qTD Halted bit and USBERRINT.

No upstream contribution is planned, so no project's AI-contribution policy applies.

## 3. Design

### 3.1 One recovery for v1: the hard path, for every halting code

Revision 1 had a soft path (TSP reset) for transaction errors and reused the storage helpers. Relay 965 showed both
are wrong as written: the existing xHCI routine recreates the ring at index 0 and abandons in-flight work
(`xhci.rs:2134-2141`, `:2226-2234`), so a TSP reset followed by it would discard the very state TSP preserves.
EHCI's `requeue()` zeroes the overlay token, which forces DATA0 (`ehci.rs:774-783`), so a "soft" EHCI path without a
device clear would desynchronise the toggle.

**v1 builds the hard path only, and uses it for every halting code.** A transaction error then costs the in-flight
work, which v1 drops and never replays (§3.4), and the device clear resynchronises both toggles to DATA0. Clearing an
endpoint that isn't halted is harmless (Linux `usb_clear_halt`), so this is safe even when only the host halted.

**A soft resume is deferred to a later build, with its own note.** It needs:
- a TSP input on the Reset TRB (`xhci_ring_logic.rs:205` has none);
- a ring left exactly where it stopped, the current TD and its buffers kept;
- an EHCI equivalent that preserves the overlay toggle, the current buffer and the remaining count;
- eligibility rules: no TT-routed slots, per Linux.

That is a resume engine of its own, not a variant of a flush.

| Completion | xHCI code | EHCI (as `ehci_logic.rs:249-269` maps it) | v1 action |
|---|---|---|---|
| Stall Error | 6 | halted, STALL (6) | hard recovery |
| Babble Detected | 3 | babble (3) | hard recovery (a resynchronisation; it doesn't prove the device set its halt feature) |
| USB Transaction Error | 4 | XactErr after CERR runs out (4) | hard recovery |
| Split Transaction Error | 36 | (no EHCI equivalent) | hard recovery, plus the TT rule (§3.3) |
| Data Buffer Error | 2 | halted qTD, data-buffer error (2) | EHCI: hard recovery (its qTD halted). xHCI: not a halting code in Linux's classifier, so today's behaviour, counted as `unclassified` |
| Success, Short Packet | 1, 13 | — | none |
| any other code | — | — | today's behaviour, printed; no recovery (counted as `unclassified`) |

The table is a pure function with host tests.

### 3.2 Where it runs: record in the drain, recover in a USB service worker

**Record.** In each drain, a halting completion:
- sets the pipe to `Halted { code, at, epoch }`;
- keeps the failed buffer (the one the drain already took off the table, `cdc_ecm.rs:663`, `hid_keyboard.rs:294`,
  `hid_mouse.rs:268`) in the pipe's `held` list;
- does not repost;
- stages one log line, emitted after the drain's lock and masking closure end (CP-71).

While a pipe is `Halted` or `Recovering`, TX submits to it return `EAGAIN` (ECM drops the frame and counts it), RX
recycle and the HID pumps skip it (`cdc_ecm.rs:793`, `:825`; `hid_keyboard.rs:277`).

**Recover in a controller-neutral worker.** A kernel thread, `usb-service`, started when any USB controller (xHCI or
EHCI) is running and `usb-halt-recovery` is on. It doesn't depend on `usb-hotplug`. Relay 965 F4c: `usb-ports` is
xHCI- and hotplug-only (`mod.rs:374`, `:380`), so an EHCI-only machine would never recover. It wakes every 10 ms tick
while any pipe is `Halted`, and parks otherwise. The DHCP pump (`boot_eth0.rs:245`) also calls the ECM service step,
so a halt in the boot's own window is recovered within it. A periodic tick only schedules work that a halt record
already authorised (H9).

**The service step, per pipe** (take, recover, return):
1. Under the class lock: if `Halted` and the pipe's next eligible time has passed, set `Recovering`. Take out the
   pipe, the device's EP0 handle and the held buffers. Release the lock **and** leave the masking closure: the HID
   drains run inside interrupts-off sections (`hid_keyboard.rs:382`, `:441`; `hid_mouse.rs:331`, `:349`).
2. Entry assertion: IF=1, preemption-disable depth 0, no `IrqSafeMutex` and no governance lock held (H1).
3. Run the controller sequence (§3.3) under the device's EP0 lock and the controller's command owner (§3.5), with
   one absolute deadline (§3.6).
4. Retake the class lock and put the pieces back, then one of:
   - **every stage confirmed:** reclaim the held buffers and every buffer still in that pipe's ring table, repost
     RX and HID buffers, drop the in-flight TX frames (counted, never replayed), and set `Running`;
   - **any stage failed and budget remains:** set `Halted` again with the next eligible time from the backoff, and
     keep the buffers held (relay 965 F4b);
   - **budget spent, or a terminal condition:** set `Dead` (§3.4).

### 3.3 The controller sequences (hard path)

**xHCI.**
1. **Admission:** the device generation (captured when the halt was recorded) is unchanged, the slot is still
   enabled, and the route's ports report connected and link-active: the root port and **every hub port up to the
   leaf**, not only the root (H4). If any check fails: `Gone` (terminal, no reset).
2. **Quiesce:** read the endpoint context state.
   - Halted: Reset Endpoint (hard; `xhci_ring_logic.rs:205` as is).
   - Running: Stop Endpoint, then read the state again. If it is now Halted (a stall raced the stop), Reset
     Endpoint.
   - Stopped: nothing.
   - Disabled or Error: a failed stage.
   Every command's completion must be **success**, and the state is read back as Stopped before going on; an
   unconfirmed stop is a failed stage (relay 965 F2c, H3).
3. **Drain stale events:** with the endpoint confirmed Stopped, discard every completion already routed to this pipe
   (xHCI posts an endpoint's transfer events before the command completion that stopped it; xHCI 1.2 §4.6.9, to
   confirm against the spec copy at build time), and bump the pipe's
   epoch. A completion that arrives later carrying the old epoch is discarded (the stale-event trap).
4. **Empty ring:** zero the whole transfer-ring segment, the Link TRB re-armed, then reset the producer to index 0,
   cycle 1, and Set TR Dequeue to that index with DCS=1. Completion must be success. Zeroing first means no old
   payload TRB still carries cycle 1 when the first new submit rings the doorbell (`xhci.rs:2049`).
5. **Device clear:** `CLEAR_FEATURE(ENDPOINT_HALT)` on EP0, inside the deadline. If EP0 itself stalls, EP0 is now
   halted on the host side (`xhci.rs:2584-2592`): repair EP0 (Reset Endpoint on DCI 1, Set TR Dequeue for EP0) and
   count the attempt as failed. If the EP0 repair fails: `Dead` at once (H10).
6. **TT, async split pipes only** (bulk on a full- or low-speed device behind a high-speed hub): Clear_TT_Buffer on
   the parent hub for any halting code, functional STALL included. Never for interrupt pipes. (EP0 protocol stalls
   are outside this design: recovery never targets EP0 as a data pipe.) A failed TT clear is a failed stage.

**EHCI.**
1. **Admission:** as xHCI: generation, then the route's ports connected and enabled.
2. **Quiesce:** pause the async (bulk) or periodic (interrupt) schedule under `CMD_LOCK`, with **deadline admission**
   for the lock (§3.6), and confirm the pause; a pause that doesn't confirm kills the controller, as today, and is a
   failed stage that also ends recovery on that controller.
3. **Empty queue, DATA0:** zero every qTD token, tail=head, and write the overlay with token 0, so the toggle is
   DATA0 (`ehci.rs:774-783`). Resume and confirm. This is `Queue::reset`, but called through a new
   `Pipe::requeue_checked() -> Result`: `requeue()` returns no status today (`ehci.rs:1147`) and the neutral layer
   reports it as success unconditionally (`host.rs:291-293`), so the existing one stays as is for storage.
4. **Stale completions:** discard what the pipe's queue holds and bump the epoch, as on xHCI.
5. **Device clear:** as xHCI, with the deadline passed into the control wait (§3.6).
6. **TT, error-sensitive (relay 965 H8):** for an async (bulk) split pipe, Clear_TT_Buffer after any halting code
   **except STALL** (Linux's EHCI hub-compatibility rule). Never for periodic (interrupt) pipes. `recover_tt` today
   clears unconditionally on any async error (`ehci.rs:1148`, `:1398-1403`; control path `ehci_logic.rs:419-428`,
   `ehci.rs:957`). The recovery path calls a new `recover_tt_for(kind)` instead, and the control path keeps its
   current rule. A failed TT clear stays fail-closed (`ehci.rs:1416`) and is a failed stage.

The two controllers' TT rules differ on purpose, each following its own source: Linux xHCI clears after a functional
STALL; Linux EHCI does not. The difference is a test item (§4).

### 3.4 Budget, give-up and terminal effects

- **Budget per pipe:** 3 attempts in any sliding 10 s window. An attempt is charged when it starts. A success does
  not reset the window, so a pipe that recovers and halts again keeps counting.
- **Budget per device:** 6 attempts in any 10 s across all its pipes, so a device with four pipes can't take four
  budgets.
- **Backoff before each attempt:** 20, 40, 80 ms.
- **Deadline per attempt:** 500 ms (§3.6).
- **`Dead`** (budget spent, EP0 repair failed, or the controller killed):
  - one line: `usb: halt driver=<name> ep=<addr> code=<cc>: recovery gave up after <n> tries in 10 s - replug the
    device`;
  - **ECM:** link latched Down. A latched Dead dominates later link notifications and the assume-up fallback, which
    today only promotes Unknown (`cdc_ecm.rs:774`, `:845`).
  - **HID:** an explicit `withdraw()` on the class driver: clear the staged, held and repeat state (synthesising the
    releases for held keys, `hid_keyboard.rs:365`, `:434`) and take the device out of the input route. The class
    `detach` default is a no-op (`mod.rs:158`) and neither HID class overrides it, so this is a new method, not the
    default.
  - The pipe's DMA buffers are kept until the slot is torn down by the normal unplug path: a controller may still
    reference them (`hid_keyboard.rs:165`).
- **`Gone`** (admission found the device or its route gone): no reset and no clear. The pipe waits for the hotplug
  removal path, and one line says `device gone - not recovering`.
- **Success:** `usb: halt driver=<name> ep=<addr> recovered in <ms> ms (try <k>/3)`.
- **Counters** in the `usb-summary` block: halts, attempts, recoveries, give-ups, gone, unclassified, TX frames
  dropped.

### 3.5 Serialization: one owner for commands and EP0

Relay 965 found that the new callers break an assumption: hotplug enumeration is the only post-boot command issuer
(`xhci_hotplug.rs:14`). Two waiters can consume each other's command completions (`xhci.rs:1102-1109`), and EP0 waits
share events the same way (`:2581`).

- **xHCI commands:** a controller-wide command owner. Recovery and enumeration take it for the whole
  submit-and-wait, with deadline admission: a bounded try with yields between tries, never spinning across a wait.
  Completions are matched by the command TRB's address, as `wait_command` already does (`xhci.rs:1100`). The owner
  makes sure no other waiter consumes them.
- **EP0:** one lock per device across a control transfer, also taken by enumeration.
- **Per pipe:** the `Recovering` state, set under the class lock, admits one recovery (H7).

### 3.6 The CPU and wait bound (I-14(b)), stated precisely

**What I-14(b) needs here:** a defective USB device must not turn recovery into unbounded CPU or unbounded waiting,
and governance threads must keep running.

**What the existing helpers do not give** (relay 965 F4a and item 5, all on `main`):
- `host.rs:304-306` calls EHCI's clear without the deadline; EHCI's control wait is 1000 ms (`ehci.rs:76`, `:929`).
  So a clear started at 490 ms can wait until 1490 ms.
- `CMD_LOCK` is taken without deadline admission (`ehci.rs:767`).
- The hub list's spin lock is held across a hub control request (`ehci.rs:1370-1375`), so a second recovery can spin
  on it past its deadline.
- EHCI's waits busy-poll (`ehci.rs:113`).

**What v1 builds so that the bound holds:**
1. **One absolute deadline**, 500 ms from the attempt's start, passed into every wait. That covers xHCI command and
   EP0 waits (`xhci.rs:957`), EHCI schedule pause and resume, EHCI control waits, TT and hub controls, and lock
   admission. Each wait checks the deadline inside its loop, and each stage checks it before it starts and before
   its result is published.
2. **No spin lock held across a wait:** the hub list lock is held only to copy the hub reference out, then released
   before the control request. The class locks and `IrqSafeMutex`es are never held during recovery (§3.2).
3. **Polling yields:** every wait loop naps a tick (CP-81 `nap_ticks`) between polls instead of spinning.
4. **A backstop independent of the clock:** every wait loop also has an iteration cap, so a stopped timer can't make
   it unbounded.
5. **The entry assertion** (IF=1, preemption-disable depth 0) makes recovery preemptible, so the scheduler's preemption
   (`kernel/src/sched/scheduler.rs:1453`) keeps governance threads running throughout.
6. **Tolerance:** the deadline is checked in 10 ms ticks (`msc_logic.rs:795`), so an attempt can overrun by up to one
   tick plus the last uninterruptible MMIO access: 510 ms, stated, not 500.

**The resulting bound, per device:** at most 6 attempts × 510 ms = 3.06 s of preemptible, mostly napping recovery
per 10 s window, then `Dead`. The governance invariants are untouched: no governance lock is taken, and no new DMA
destination appears. The ring, the EHCI arena and the HID report spans are all already fenced (`host.rs:347`,
`xhci.rs:2027`, `ehci.rs:189`, `hid_keyboard.rs:500`, `hid_mouse.rs:406`).

### 3.7 The off mode

The kernel feature `usb-halt-recovery`.
- **Off:** no `usb-service` thread, no recording, and the drains keep today's repost and recycle. The existing gates
  become `usb-storage OR usb-halt-recovery` (and `mt7601u` where it already is). They are widened, not moved, so
  storage-only and MT7601U builds are unchanged.
- **What the off control proves:** the same injection with recovery off leaves that pipe stopped, which is today's
  behaviour. That proves the pipe doesn't recover. It does not prove every off build is machine-code identical.
  That claim, if made, needs its own check at build time: `.text`/`.rodata` comparison of the product kernel with
  the feature off against `main`, done the way `claude/arthur-pinned-ready-size` did it.

## 4. Testing

**Host tests (pure logic):**
- the classification table (§3.1), including codes 36 and 2 and `unclassified`;
- the budget per pipe and per device, the sliding window, success not resetting it, and the backoff schedule;
- the failed-attempt transition back to `Halted`;
- `Gone` and `Dead` as terminal states;
- the epoch rule;
- the TT decision per controller, pipe type and code;
- a deadline that passes mid-stage.

**QEMU A: a real STALL on a live interrupt pipe, xHCI.** `usb-net` on `qemu-xhci`. After the link is up, a test-only
feature posts one 4-byte notification transfer; QEMU stalls it and halts the endpoint context.
- Pass: the halt record line, then the recovery line naming the **same slot and endpoint**, then a normal 16-byte
  notification transfer completes on it, and DHCP leases.
- Off control: recovery off, injection on. No notification completes on that pipe within a bounded wait, while a
  normal transfer stays queued and DHCP still works on the bulk pipes.
- Suppressed-record control (H9): recovery on, the record step disabled by a test flag, the service still running.
  The pipe stays stopped, which proves the tick alone recovers nothing.
- Ring cases: inject with the ring partly full, and again after it has wrapped, to show the zeroing and the epoch.

**QEMU B: a real STALL on a live bulk pipe, EHCI.** Relay 965 F7a: `usb-net` is full-speed only and QEMU's
standalone EHCI ports are high-speed only, so `usb-net` can't run there, and our EHCI skips a full-speed root device
(`ehci.rs:1174-1182`).
- So B uses QEMU's **`usb-storage`**, which is high-speed and already runs on standalone `usb-ehci` in the
  `usb_ehci_hs` scenario. A test-only feature makes `msc` send one 30-byte bulk-OUT command block; QEMU stalls it
  without entering its "needs reset" state.
- The **generalized** path (the new `usb-service` worker, `requeue_checked`, the deadline-carrying clear) then has
  to recover it, after which a normal 31-byte command block and a read succeed.
- This exercises the EHCI hard path on a live bulk pipe of a real high-speed device. The ECM and HID class wiring on
  EHCI is covered by the host tests and by A's xHCI run, not by a second emulator run.
- Off control as in A.

**What the emulator cannot show, stated:**
- **Device-side halt:** QEMU clears it on the next packet, so the device clear can't be shown necessary.
- **Data toggles:** QEMU doesn't model DATA0/DATA1, so H2 is not tested.
- **Valid-traffic stalls on bulk or HID pipes:** none happen.
- **TT behaviour.**
- **Unplug during recovery.**

**Hardware acceptance (proposed; needs equipment the project doesn't have yet, so it is the acceptance bar, not the
merge bar):**
- A programmable USB test device, for example a single-board computer in USB gadget mode whose function halts an
  endpoint on command, with a one-shot functional halt on bulk IN, bulk OUT and interrupt IN.
- On both controllers, captured with a bus analyser or the gadget's own trace, show: STALL, host recovery, a
  successful device clear, the first packet after recovery accepted with the right toggle on both sides, traffic
  continuing, buffer counts conserved, and the off control staying stopped.
- Transaction errors from a controlled fault source.
- A high-speed hub with a full-speed child for the TT rules and for unplug during recovery.
- Until that runs, a recovery line on a bare-metal run is evidence that the sequence ran, not that the first packet
  was accepted.

## 5. Trap bank (each with its discriminator)

| # | Trap | Discriminator |
|---|---|---|
| H1 | Recovery inside a class lock or an interrupts-off closure (HID's drains are IF=0) | Entry assertion: IF=1, preemption-disable depth 0, no `IrqSafeMutex` or governance lock held. The halt line is emitted after the drain's closure ends |
| H2 | Host and device toggles out of step | v1 never resets one side alone: every recovery is hard plus device clear. The host test checks the sequence for every code. QEMU can't show toggles (§4), so the first-packet check is a hardware acceptance item |
| H3 | A Stop racing a new halt (Running, then Halted between read and command), or a stop that didn't take | State read, command, state read back as Stopped. A Halted readback after Stop takes Reset Endpoint. Host tests drive Running→Halted and Halted→Stopped races through a fake controller |
| H4 | Resetting an endpoint of a device that has gone, including a child behind a hub that is still connected | Device generation, then every port on the route connected and link-active, checked at command admission and before each stage. Hotplug removal bumps the generation (`xhci_hotplug.rs:219-248`). A physical unplug after the last check ends as a bounded failed stage |
| H5 | Buffers lost across the hard path, including the failed one the drain already took | The `held` list plus the ring table are reclaimed on success. A test counts posted RX buffers and the HID report slot before the halt and after recovery |
| H6 | A recovery loop | The per-pipe and per-device budgets, with success not resetting the window. A host test drives repeated halts past both |
| H7 | Two recoveries at once: one pipe, two pipes on one device, or recovery against enumeration | The per-pipe `Recovering` state, the per-device EP0 lock and the controller command owner (§3.5). QEMU A's ring cases run alongside a hotplug enumeration |
| H8 | The wrong TT rule | Per controller and pipe type (§3.3). Host tests of the decision, and the hardware hub test |
| H9 | The service tick recovering without a record | Only a recorded halt authorises an attempt. The suppressed-record control in QEMU A |
| H10 | The device clear stalls and leaves EP0 halted | The EP0 repair (§3.3 xHCI step 5). If it fails, `Dead` at once, with no further attempts through a halted EP0 |
| H11 | Split Transaction Error (36) or EHCI data-buffer error (2) left untreated | Both are in the classification table as halting (xHCI's code 2 is not, following Linux). Unknown codes are counted as `unclassified` and printed |
| H12 | A stale completion from the old ring consumes a new buffer at a reused index | Drain after a confirmed stop, the epoch bump, and zeroing the ring before reuse. The partly full and wrapped ring cases in QEMU A |
| H13 | Two command waiters consuming each other's completions | The controller command owner. QEMU A with enumeration running at the same time |
| H14 | A wait that overruns the attempt deadline (an EHCI control wait without `until`, a lock without admission, a hub spin lock held across a request) | §3.6 items 1-4. A host test with a fake clock that stalls a stage shows the attempt ends by 510 ms |

## 6. Build order

1. The pure logic and its host tests: classification, budget, states, epoch, TT decision, deadline.
2. Serialization: the xHCI command owner, the per-device EP0 lock, deadline admission and napping in every wait
   (§3.5, §3.6). No behaviour change with the feature off; the existing storage and MT7601U paths keep their results.
3. The strict sequences: xHCI admission, quiesce with readback, drain, zeroing, EP0 repair; EHCI
   `requeue_checked`, the deadline-carrying clear, `recover_tt_for`. All behind `usb-halt-recovery`, with gates
   widened, not moved.
4. The `usb-service` worker, and ECM's record, take-recover-return and drop policy. QEMU A and its controls.
5. HID: record, service, `withdraw()`. Then `msc` with the test-only short command block, for QEMU B.
6. Cross-family review: SMP and concurrency core, because of the command owner and the worker, so GPT-6.1-Sol at
   high effort, per the routing table. Also the `.text` measurement against the product image's headroom.

## 7. What revision 1 got wrong (kept here for the reviewer)

- The soft path as a variant of the flush (relay 965 F2a/F2b): removed; deferred to its own note.
- Reusing `clear_halt_by` and `requeue()` as they are (F2c): they discard results; v1 uses checked variants and
  leaves the old ones for storage.
- The H8 claim that the EHCI code already skips the TT clear after a STALL: it doesn't, and xHCI's rule is different.
- No EHCI-only worker (F4c), and no failed-attempt state (F4b).
- An unconditional bound that the reused helpers don't meet (item 5).
- An EHCI scenario that can't run (F7a), and a hardware plan that relied on a halt happening by chance (F7b).
- Licence records: QEMU `core.c` is MIT, not GPL; `hcd-ehci.c` is LGPL-2.1-or-later, not GPL; the Linux files carry
  three different SPDX forms. The Linux commit's date is recorded as git gives it (-08:00, which is 2026-12-13 UTC).

## 8. Relay 965 findings and where each is answered

| Finding | Answer |
|---|---|
| 1 PASS (the gap) | §1, now including the notification pipe's silent stop |
| 2 F2a xHCI soft path | §3.1: soft path removed from v1 |
| 2 F2b EHCI requeue | §3.1, §3.3 EHCI step 3: hard path only, DATA0 paired with the device clear |
| 2 F2c helper results | §3.3 (every stage confirmed), `requeue_checked`, storage untouched |
| 2 pre-halt buffers | §3.2 `held` list, submit and pump skips, the TX drop policy |
| 3 H2, H3, H4, H8, H10 | §5 H2, H3, H4, H8, H10, rewritten |
| 3 split error, stale events, command ownership | §5 H11, H12, H13; §3.1, §3.3, §3.5 |
| 4 F4a deadline | §3.6 items 1-6 |
| 4 F4b failed attempt | §3.2 step 4, §3.4 |
| 4 F4c worker | §3.2 `usb-service` |
| 4 Dead dominance, HID withdrawal | §3.4 |
| 5 the bound | §3.6, with the existing violations named |
| 6 off claim | §3.7 narrowed |
| 7 F7a EHCI test | §4 QEMU B on `usb-storage` |
| 7 F7b hardware | §4 hardware acceptance |
| 8 licences | §2, each from the file's own header |

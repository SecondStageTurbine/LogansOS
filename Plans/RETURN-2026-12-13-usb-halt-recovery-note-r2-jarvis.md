<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 975: USB halt recovery, revision 2

**Verdict: revise before build dispatch.** The hard-recovery design, retry policy,
EHCI test topology and licence corrections close most of relay 965. Three points
remain open: cross-device EP0 completion ownership, the clock-independent wait
backstop inside a nap, and isolation of the EHCI test from storage's existing
recovery. These are specific corrections, not a request to reinstate soft resume.

Reviewed the named range `0668622dd..88790b8ba` on
`claude/b23-usb-halt-recovery-think`, ending at
`88790b8baf2da4d6ba207353ca4b17b6ed2d2a2c` (also the fetched branch tip).
Compared with fetched main `5350dd4e6cf326f70ef60016bb4c2af08d088468`.
The USB files and scheduler/sleep files cited below are unchanged from the
note's reference main `4b4afe97a`. Note references mean
`docs/THINK-2026-12-13-usb-halt-recovery.md` at the reviewed commit; USB source
references are relative to `kernel/src/drivers/usb/` on main.
“Closed” below means the design answers the finding; no implementation or
runtime acceptance is claimed.

## 2. Controller sequence — relay-965 F2a/F2b/F2c closed in design

**F2a/F2b:** note §§3.1/3.3 (`:84`, `:149`) removes the invalid soft-reset/flush
combination. On xHCI, the main hard Reset TRB has TSP clear
(`xhci_ring_logic.rs:205`), whereas the existing requeue recreates producer state
and points to the ring base (`xhci.rs:2226`). Those are cancellation operations,
not preservation of a partially completed TD. EHCI resets every qTD token and
the overlay toggle (`ehci.rs:774`, `:779`). Pairing these host resets with a
successful device clear is the correct hard recovery for the classified halts.
Codes 3/4/6, plus xHCI 36 and EHCI 2, are deliberately covered (§3.1 table).

**Correct xHCI sequence for a Halted data endpoint:** admission including the
route/generation; hard Reset Endpoint; confirm completion and Stopped context;
finish the stale-event barrier; zero payload TRBs and re-arm the Link; producer
index 0/cycle 1; confirmed Set TR Dequeue to base/DCS=1; confirmed EP0
CLEAR_FEATURE(ENDPOINT_HALT); required TT clear; only then publish Running and
post new work. The hard reset resets host transfer state/toggle; the successful
USB clear resets the device's USB 2 data toggle to DATA0. Thus the next USB 2
data packet starts with both sides at DATA0. This is independent of TRB cycle
1, which is ring ownership, not the USB packet toggle. SuperSpeed uses its
sequence state rather than the USB 2 DATA0/DATA1 handshake.

**Correct EHCI sequence:** confirm the relevant schedule paused; cancel/zero
queued qTDs and reset the idle overlay to DATA0; clear stale software completions;
resume and confirm the empty schedule so EP0 can operate; confirm the device
clear; apply the EHCI TT rule; then permit new data qTDs. An empty schedule can
resume before the clear without resuming data traffic. EHCI has no xHCI Set TR
Dequeue command or DCS bit; its equivalent is the empty QH overlay pointing at
the next free qTD, with tail=head (`ehci.rs:777`, `:780`). Index 0/cycle 1 is
specifically xHCI, not a requirement to invent such state on EHCI. The zeroed
EHCI overlay supplies the host's DATA0 and the successful device clear supplies
the device's DATA0. A transaction error need not have set the device halt
feature; clearing an otherwise non-halted bulk/interrupt endpoint still
resynchronises its toggle. Soft resume remains a separate note/build.

**Non-Halted xHCI branch qualification:** Stop Endpoint plus Set TR Dequeue is
not itself a host-toggle reset. The normal classified halt must reach hard
Reset; an already-Stopped retry may rely on this attempt series' earlier
confirmed hard reset, with no intervening traffic. If the build admits any
other Running/Stopped origin, it must establish DATA0 separately or refuse it.
The pinned [Linux toggle-reset implementation](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/usb/host/xhci.c#L3319)
distinguishes an earlier hard toggle clear from an explicit endpoint
reconfiguration. This is an implementation invariant to make explicit in the
state tests, not evidence of a reachable additional failure under the proposed
exclusive hard-recovery state machine.

**F2c:** §§3.2/3.3 require every stage confirmed before Running, including
read-back, clear and TT result. This directly replaces the result-discarding
contract: `msc_logic.rs:894` ignores stop/reset status, `host.rs:291` reports
void EHCI requeue as success, and `ehci.rs:1147` discards reset/TT results.
New checked variants are necessary; the old storage helpers remain unchanged.
The Stop/Halted race must re-read state and perform Reset after the expected
Context State Error, rather than treating that error as a successful Stop.

**Pre-halt ownership closed:** §3.2 (`:118`, `:142`) includes the failed buffer
already removed from the table (`cdc_ecm.rs:663`, `hid_keyboard.rs:294`,
`hid_mouse.rs:268`), as well as still-posted buffers. Halted/Recovering blocks
submits and reposts at the existing entry points (`cdc_ecm.rs:793`, `:825`,
`hid_keyboard.rs:277`). In-flight TX is dropped and counted, never replayed;
RX/HID is reposted only after complete success. Failure retains ownership.

## 3. Trap bank — present; EP0 ownership remains open

Note §5 (`:331`) now has fourteen traps, each with a discriminator. Checked all
against the corresponding main path:

| Trap | Closed/open and evidence |
|---|---|
| H1, class lock/IF-off | Closed in §§3.2/3.6: take/recover/return outside the masking closure, IF=1 and preemption depth zero, logs after unlocking. Main keyboard enters IF-off at `hid_keyboard.rs:382` and `:441`; mouse at `hid_mouse.rs:331`. |
| H2, toggles | Closed for the hard path as qualified in item 2: `xhci_ring_logic.rs:205`, `ehci.rs:779`. Host sequence tests plus hardware first-packet acceptance replace an enum-only assertion. |
| H3, state race | Closed in §3.3: state/readback and Halted-after-Stop repair replace main's single pre-command sample (`xhci.rs:2204`). Failed quiescence cannot reach Running. |
| H4, unplug | Closed as a build requirement: route-wide checks at command admission and each stage, generation cancellation, bounded failure after a last-sample physical unplug. Main child removal is `xhci_hotplug.rs:219`, `:245`; it does not currently implement the proposed generation counter. Add that counter, rather than assuming the citation already supplies it. |
| H5, buffers | Closed in §3.2: failed slot plus ring table, held on failure, reclaimed after confirmed success (`cdc_ecm.rs:663`, `hid_keyboard.rs:294`). Include wrapped/partly full rings. |
| H6, loops | Closed numeric policy in §3.4: all attempts charged, per-pipe and per-device budgets, success does not replenish. Main's current recovery has no such policy (`host.rs:259`). Wait-bound qualification is item 5. |
| H7, concurrent recovery | Closed for one pipe and one device: Recovering under the class lock plus a per-device EP0 owner. Cross-device control events remain open below (`xhci.rs:969`, `:2581`). |
| H8, TT rule | Closed: controller-specific decision, detailed below; replaces main's unconditional async TT recovery (`ehci.rs:1148`, `:1397`). |
| H9, tick rescuer | Closed: only recorded halts authorise work; §4 adds the service-running/record-suppressed control. Main's tick merely schedules port work (`mod.rs:415`). |
| H10, clear stalls | Closed design: bounded EP0 Reset/Set Dequeue repair; repair failure is immediately Dead. Main returns from EP0 STALL without such repair (`xhci.rs:2584`, `:2591`). Apply the same cancellation/stale-event discipline to repaired EP0 before retry. |
| H11, split/buffer errors | Closed: xHCI 36 explicitly classified; EHCI halted data-buffer code 2 explicitly classified. Main preserves raw xHCI code (`xhci.rs:2096`) and emits EHCI 2 (`ehci_logic.rs:264`). xHCI 2 is deliberately unclassified, consistent with the pinned Linux halt classifier. |
| H12, stale events | Closed design requirement: stopped-event barrier, epoch invalidation and zeroed ring in §3.3. Main uses only a reused ring pointer/index (`xhci.rs:2095`) and does not zero payloads at requeue (`:2227`). See implementation note below. |
| H13, command waiters | Closed for command completions: one controller command owner spanning submit through matching completion replaces the destructive older-event loop (`xhci.rs:1102`). It does not by itself close cross-device EP0 consumption. |
| H14, deadline overrun | Existing inherited-wait problem explicitly addressed in §3.6, but clock-independent termination remains open in item 5 (`mod.rs:425`). |

**TT source check:** the pinned [Linux xHCI rule](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/usb/host/xhci-ring.c#L2246)
excludes interrupt pipes and skips EP0 protocol STALL, while calling TT clear
for a non-control functional STALL (`:2345`). The pinned
[EHCI rule](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/usb/host/ehci-q.c#L469)
skips STALL for hub compatibility. Note §3.3 now reflects that difference.
Neither rule clears an interrupt pipe's asynchronous TT buffer. Main's
`recover_tt` filters only TT presence/Async, not STALL (`ehci.rs:1398`);
the separate control-error rule is `ehci_logic.rs:419`, called at `ehci.rs:957`.
The new data-pipe helper must carry the error kind and return TT failure;
the existing blocked-translator behavior (`ehci.rs:1416`) remains fail-closed.

**H12 implementation note, not an additional fail:** a hardware Transfer Event
has no software recovery epoch; main routes raw TRBs (`xhci.rs:899`, `:909`).
Stamp software events at routing/ownership capture under the appropriate
barrier, preserve that stamp in any already-drained batches, and finish the
hardware event barrier before reusing indices. Attaching the current epoch
only when consuming an old raw event is ineffective. The §3.3 spec-ordering
assumption is explicitly marked for confirmation at build time; this review
did not independently read that specification. Preserve that check as a build
gate, including the Reset path, not just Stop. Zeroing prevents replay of old
TRBs; it does not label already-generated events.

**OPEN R2-1 — per-device EP0 locks do not own the controller-wide EP0 event
queue.** Note §3.5 (`:228-232`) owns commands across submit/wait, and owns
control transfers per device. Main puts unrouted EP0 Transfer Events into
shared PENDING (`xhci.rs:906-910`); `wait_event_until` removes the first event
of the requested type without matching slot or TRB address (`:969-974`).
`control_no_data` checks identity only after removal and consumes another
transfer's completion (`:2581-2603`).

Concrete interleaving: enumeration of device A completes its last command,
releases the command owner and starts an EP0 request under A's EP0 lock.
Recovery on device B owns B's lock and the command owner, then sends its clear.
A's waiter takes B's successful status event, fails its own pointer match and
discards it; B takes A's event. Both requests can time out, or either can
misattribute the other's STALL as its own failure. Per-device locks are
uncontended throughout. Holding the command owner for B's entire recovery
does not exclude A's already-running EP0 wait. The same issue applies to a
hub control request on a different device.

Correction: route EP0 events to their actual device/transfer owner before
consumption (slot/DCI/TRB identity, retaining unmatched events), or explicitly
make all EP0 submit/wait users share one controller control owner, including
enumeration, hub/TT controls and existing class control callers. Name its
lock order and deadline admission; preserve the per-device lock too. Test
two different devices, with a hub request and enumeration, not only two pipes
of one device. Main's old single-enumerator assumption is explicit at
`xhci_hotplug.rs:14`; this build introduces the concurrency and must close it.

## 4. Retry bounds and terminal effects — policy closed; wait bound open

Note §§3.2/3.4 (`:145`, `:199`) explicitly supplies all previously missing
transitions: failed stage with budget left returns to Halted/backoff, buffers
held; three attempts per pipe and six per device in sliding ten-second
windows; charge on entry; success does not reset the windows. A successful
attempt followed by a new halt therefore cannot evade the budgets. The
20/40/80 ms backoff and named give-up line remain. Main still has only the
storage recovery seam (`host.rs:259`), so these are new checked-state rules.

**F4b closed. F4c closed:** §3.2's controller-neutral usb-service worker starts
with EHCI alone and without usb-hotplug. That fixes the actual existing
dependency: `mod.rs:374` gates usb-ports on hotplug and `:380` requires xHCI.
The ordinary idle park needs a halt-record wake; the tick schedules already
authorised work and does not invent a recovery.

**Dead dominance/HID withdrawal closed:** §3.4 explicitly latches ECM Down
against notifications as well as assume-up. Both writers matter: notification
processing unconditionally swaps the link at `cdc_ecm.rs:720`, while fallback
promotes only Unknown at `:845`. HID gets a new explicit withdraw, clearing
staged/held/repeat state and synthesising releases; main's repeat/pump paths
are `hid_keyboard.rs:365`, `:434`, and default detach is a no-op (`mod.rs:158`).
Mouse withdrawal must release its held button state as well (`hid_mouse.rs:292`).

Keep DMA allocations while hardware can reference them. The note's phrase
“until ... normal unplug” must not imply that current hotplug frees a slot:
`xhci_hotplug.rs:19` expressly retains slots/rings/contexts without Disable
Slot. Retaining them longer is safe; freeing on a mere route withdrawal is not.
F4a's inherited deadline propagation is specified, but the complete termination
claim remains open below.

## 5. Fault containment — violations confirmed; one bound gap remains

All four violations named by note §3.6 (`:240`) exist on main:

| Violation | Checked enforcing/calling source |
|---|---|
| Wait lacks the caller's absolute deadline | `host.rs:304-306` drops `until`; EHCI waits on its independent 1000 ms bound (`ehci.rs:76`, `:929`). Starting clear at attempt time 490 ms can extend to about 1490 ms. It is bounded locally, but not by this attempt's deadline. |
| Command lock has no deadline admission | `ehci.rs:767` calls spin Mutex lock unconditionally, before schedule pause. |
| Spin guard crosses control request | `ehci.rs:1370-1375` holds HUBS across hub_request, which enters control and its wait (`:1346`, `:1355`, `:929`). |
| Busy polling | `ehci.rs:113-123` polls TSC/hardware without yielding; xHCI's event wait also spins (`xhci.rs:994`). |

The specified fixes belong in this build's checked path, **not an optional
later cleanup**: one absolute deadline through control, commands, schedule
pause/resume, route checks, TT/hub requests and owner admission; release spin
guards before waits; preemptible polling; independent finite backstops; entry
IF=1/preemption depth zero. Keep old storage results/off behavior through
separate variants, but cover every shared owner that can obstruct the new path.
The hub list must yield a stable owned handle, not a reference invalidated by
releasing its guard. Broader unrelated helper cleanup can be separate.

**OPEN R2-2 — the iteration cap does not bound nap_ticks.** Note §3.6 items
3/4 (`:255-257`) says every wait naps a tick using CP-81 and that an iteration
cap makes a stopped timer harmless. Main `mod.rs:425` calls tick_sleep or
wait_any, or yields in a loop until TICKS changes (`:434-437`). With tick-sleep,
`kernel/src/sched/tick_sleep.rs:58` derives wakeup from the same TICKS;
`:100` parks, and expiry is tick-driven (`:116`). Its full-table fallback also
waits on that same clock (`:67`). wait_any likewise parks against a tick
deadline (`kernel/src/sched/wait_any.rs:296`).

Concrete sequence: a stage has no completion, enters nap_ticks(1), and TICKS
stops advancing. The fallback never returns; a timed park never gets its
deadline wake. The outer wait's next iteration and backstop check never run.
Even with a healthy clock, a nap can return after scheduler delay, so 510 ms
is a tick-granularity target, not an unconditional wall-clock return guarantee.

Correction: make the recovery idle operation itself finitely bounded under a
frozen tick (for example bounded poll/yield batches with an independent clock
backstop), or provide an independently bounded wake source. Ordinary idle
service parking can remain CP-81-style. Test the real idle adapter with a
frozen clock in each feature configuration, including the full sleep table;
a fake stage whose clock merely advances past 500 ms does not test this.
State scheduling/MMIO tolerance honestly. Then six attempts at a 510 ms
nominal bound is 3.06 s per device per ten seconds before budget exhaustion
becomes Dead; it is not 3.06 s of exclusive CPU ownership. The arithmetic and
non-replenishing device budget are sound, but the complete bound is not yet.

**Governance/DMA part remains closed:** IF=1 and depth zero allow main's timer
preemption (`kernel/src/sched/scheduler.rs:1453`); no governance lock is added.
Neutral submits require FencedDmaAddr (`host.rs:347`), and rings/arenas/report
spans remain fenced (`xhci.rs:2027`, `ehci.rs:189`, `hid_keyboard.rs:500`,
`hid_mouse.rs:406`). Cancellation must retain, not free, possibly live DMA.

## 7. EHCI stimulus closed; feature-off oracle still open

**F7a topology/stimulus closed:** note §4 QEMU B (`:300`) correctly switches to
high-speed usb-storage on standalone usb-ehci. Main already creates exactly
that topology in `tools/xtask/src/main.rs:19029-19043`; it skips unsupported
full-speed root devices at `ehci.rs:1174`. At the pinned
[QEMU storage source](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/dev-storage.c#L407),
a CBW-mode bulk OUT whose size is not 31 goes directly to fail (`:419-421`),
which returns STALL (`:553-555`), without changing mode or setting needs_reset.
Thus 30 bytes supplies a real EHCI halt without requiring a BOT reset to make
the next valid CBW acceptable. This is source verification, not a QEMU run.

**OPEN R2-3 — “off control as in A” permits the unchanged storage rescuer.**
The note also promises unchanged storage helpers (§§3.3/3.7) and says to make
msc send the malformed CBW. Main's `msc_logic::command` sends the CBW and
calls reset_recovery on any non-full completion (`msc_logic.rs:397-399`);
reset_recovery performs BOT reset plus both halt clears (`:339-343`). Those
reach `msc.rs:413-417`, `:265-272`, then `host.rs:259`, independently of the
new feature. Merely disabling usb-halt-recovery does not disable storage's
existing halt recovery.

Concrete sequence: the short CBW stalls; with the new feature off, existing
msc observes Xfer::Stall, performs BOT reset and clears bulk OUT; the next
normal CBW/read succeeds. The proposed off control should remain stopped but
can recover, and an on run can pass via the old helper rather than usb-service.

Correction: specify a test-only raw-pipe probe/ownership handoff outside the
normal BOT command error handler, or suppress that handler only for this one
injected probe in **both** on and off runs. Leave normal storage production
recovery unchanged. Release the transport/class guard before the service
handoff (`msc.rs:438` describes its lock). Require the new halt-record,
attempt and checked-stage evidence on the same controller/pipe; queue a
normal CBW while observing the bounded off failure. Then restore normal BOT
operation for the successful read. Assert that no old storage recovery ran
during the discriminator. This resolves the test without modifying QEMU.

**F7b closed as an acceptance plan:** §4 (`:319`) explicitly makes programmable
gadget plus bus analyser/device trace an acceptance bar, not a merge bar.
Both controllers must show functional halt, successful clear, first accepted
packet with matching toggles, continuing traffic, conserved buffers and the
off control; controlled transaction errors and a real hub/FS child cover TT
and unplug. Exercise actual keyboard/mouse report and button/key release
semantics on the interrupt acceptance run. The plan candidly disclaims QEMU
proof of device halt necessity, toggles, valid-traffic HID/bulk halts, TT and
unplug. QEMU A plus pure logic tests also do not execute EHCI HID/ECM wiring;
the note's coverage wording should not be read as runtime evidence of that.

## 8. Licence records — closed, each header independently re-read

Note §2 (`:25`) now matches all fourteen individual headers. Pinned revisions:
Linux `09a36f3815fa2b8b490d085bd52abe1817fe9b25`, FreeBSD
`fc71b89d21ee2ef577faf1854315ed46e490c81a`, QEMU
`2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4`.

| Pinned source file | Header checked; §2 verdict |
|---|---|
| [Linux xhci-ring.c](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/usb/host/xhci-ring.c#L1) | GPL-2.0; closed |
| [Linux xhci.h](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/usb/host/xhci.h#L1) | GPL-2.0; closed |
| [Linux message.c](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/usb/core/message.c#L1) | GPL-2.0; additional GPLv2-only text at line 5; closed |
| [Linux ehci-q.c](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/usb/host/ehci-q.c#L1) | GPL-2.0+; closed |
| [Linux usbnet.c](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/net/usb/usbnet.c#L1) | GPL-2.0-or-later; closed |
| [Linux hid-core.c](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/hid/usbhid/hid-core.c#L1) | GPL-2.0-or-later; closed |
| [FreeBSD xhci.c](https://github.com/freebsd/freebsd-src/blob/fc71b89d21ee2ef577faf1854315ed46e490c81a/sys/dev/usb/controller/xhci.c#L1) | BSD-2-Clause; closed |
| [FreeBSD usb_transfer.c](https://github.com/freebsd/freebsd-src/blob/fc71b89d21ee2ef577faf1854315ed46e490c81a/sys/dev/usb/usb_transfer.c#L1) | BSD-2-Clause; closed |
| [QEMU dev-network.c](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/dev-network.c#L1) | MIT permission notice, no SPDX line; closed |
| [QEMU dev-hid.c](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/dev-hid.c#L1) | MIT permission notice, no SPDX line; closed |
| [QEMU core.c](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/core.c#L1) | MIT permission notice, no SPDX line; closed |
| [QEMU dev-storage.c](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/dev-storage.c#L1) | LGPL stated without a version; closed; do not invent one |
| [QEMU hcd-xhci.c](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/hcd-xhci.c#L1) | LGPL 2.1 or later; closed |
| [QEMU hcd-ehci.c](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/hcd-ehci.c#L1) | LGPL 2.1 or later; closed |

Commit metadata also agrees: Linux 2026-12-13 02:30:45 UTC (the table's
2026-12-12 -08:00), FreeBSD 2026-12-13 06:00:22 UTC, QEMU 2026-05-25
17:13:18 UTC. §2 expressly limits GPL/LGPL reading to principle and disclaims
copied code/specification text. The diff is only the note, with paraphrased
principles; no imported driver code was found. Main helper references are
`host.rs:251` and `msc.rs:259`; their reuse is not permission to copy upstream.

## Remaining relay-965 mapping and verification

§8's mapping is present and accounts for every prior finding. Item 1 remains
closed: current HID/ECM reposts cannot unhalt hardware (`hid_keyboard.rs:362`,
`hid_mouse.rs:317`, `cdc_ecm.rs:680`, `:737`; host recovery storage gate at
`host.rs:258`). Item 6 remains closed as a design contract: §3.7 preserves
off drains/storage/MT7601U, widens rather than moves gates, and correctly
narrows what the off control proves. Binary identity is a separate build
measurement, not something this docs review establishes. Item 2's buffer
qualification, all ten original traps and all four additions, F4a/b/c,
Dead/HID effects, item 5, F7a/b and item 8 are individually addressed above.

Ran fetch, the standing-dispatch/queue reads, the prior RETURN, the exact
revision diff and full revised note, numbered direct reads of the main paths,
and HTTPS reads of pinned upstream source, individual headers and commit
metadata. Semantic-search health was unavailable; used direct reads.
The web reader could not open the raw-source URLs; the HTTPS source/header
checks succeeded through the command-line reader. No external source checkout
was made. Checked RETURN whitespace and that the change contains only this
file and no machine-identifying paths or addresses.

No build, host test, QEMU run, hardware run, close-gate or disk reclaim was
performed. Emulator behavior above is independently inspected source behavior,
not a runtime result. The required corrections are R2-1, R2-2 and R2-3; resolve
them in the note/build contract before issuing the build dispatch. Hardware
acceptance remains outstanding as the note explicitly allows for merge.

Cleanup: no throwaway checkout/worktree or build output was created; removed nothing and left pre-existing untracked content untouched.

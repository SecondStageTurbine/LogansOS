<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 986: USB halt recovery, revision 3

**Verdict: ready for the build dispatch. R2-1, R2-2 and R2-3 are CLOSED in the design.**
No open design finding remains in this narrow re-check. This is not an implementation,
merge or runtime acceptance result.

Reviewed the single commit in `88790b8ba..f114bfc83` on
`claude/b23-usb-halt-recovery-think`, exactly
`f114bfc83e10a76b260dfaf976185cb972517efc`, also the fetched branch tip.
Compared against fetched main `db9996b040e738723cccf6c017010c551065367e`.
Read the standing dispatch, relay 986 queue line, relay 975 RETURN, revised note
and revision diff. Note sections below refer to
`docs/THINK-2026-12-13-usb-halt-recovery.md` at the reviewed commit.
USB source citations are relative to `kernel/src/drivers/usb/` on that main.
The USB and scheduler trees are unchanged from the note's reference `4b4afe97a`.
Main citations identify the existing behavior the build must replace, not an
assertion that the new design is already implemented.

## R2-1 — CLOSED: cross-device control completion ownership

Note §3.5 explicitly requires matching **slot, DCI 1 and status-stage TRB address
before removal**. Other events remain pending for their owners. An event without
a live waiter ages out only after its slot's generation changes; another waiter
cannot discard it. This directly answers main's shared `PENDING` insertion
(`xhci.rs:906`), type-only destructive removal (`xhci.rs:969`) and identity check
after consumption (`xhci.rs:2581`). The control-read and control-write variants
also use the old shared wait (`xhci.rs:1931`, `xhci.rs:2670`), so the requirement
correctly covers all variants, not just recovery's no-data clear.

The lock order is named: release the class lock before recovery; acquire the
device EP0 lock, then the controller command owner. The latter spans one command's
submit/wait and is never held with an EP0 transfer in flight. Admission is bounded
by the attempt deadline. Enumeration, hub/TT controls and existing class control
callers must all use the routed wait. Checked the corresponding main entry points:
enumeration `xhci.rs:1439`, hub setup `xhci.rs:1632`, hub polling
`xhci_hotplug.rs:222`, BOT reset `msc.rs:433`, ECM setup `cdc_ecm.rs:501`,
keyboard setup `hid_keyboard.rs:123`, mouse setup `hid_mouse.rs:130`, and neutral
dispatch `host.rs:183`. These are migration obligations for the build.

**EHCI claim confirmed against main.** Each `Device` owns an `ep0: Queue`
(`ehci.rs:839`), allocated by `Device::new` (`ehci.rs:856`). Control completion
polls the status qTD on that queue's own page (`ehci.rs:926`, `ehci.rs:929`), then
pops only `self.ep0` (`ehci.rs:940`). Sharing the async schedule does not create
a shared EP0 completion queue. Schedule locking and hub-list locking still need
the separate §3.6 treatment; main holds the hub list through its request at
`ehci.rs:1370`.

New §5 H15 supplies the required discriminator: two devices on one controller,
a hub request, enumeration and recovery clear concurrently, each receiving its
own status. Together with retained unmatched events, this closes the relay-975
cross-consumption schedule rather than merely serializing two pipes of one device.

## R2-2 — CLOSED: frozen-clock wait backstop

Note §3.6 items 1–4 require recovery's own wait adapter to poll, check both tick
and calibrated TSC deadlines from the attempt's start, yield without parking on
a tick, and stop at a fixed iteration cap even when both clocks stop. An
uncalibrated TSC leaves the cap in force. Every stage and lock admission shares
the absolute deadline; the idle worker park is outside an in-flight attempt.

This addresses the actual main dependency: `mod.rs:425` dispatches to tick sleep
or wait-multiplex, and even its fallback loops until ticks advance (`mod.rs:435`).
`kernel/src/sched/tick_sleep.rs:100` blocks the caller and `:116` describes its
tick wake; `kernel/src/sched/wait_any.rs:296` likewise registers a tick deadline.
A cap outside those calls could not fire. By contrast,
`kernel/src/sched/scheduler.rs:1411` yields through ready-queue rotation (`:1423`)
without registering a timer wait.

The note now states bounded **steps** under frozen clocks, a **510 ms target**
with a healthy clock, and six attempts × 510 ms = **3.06 s elapsed recovery per
device per 10 s**, not exclusive CPU. Read the numerical summary and H14 under
§3.6 item 4's explicit qualification: scheduler delay after a yield is not bounded
by either number, so neither is an unconditional wall-time guarantee. This is
an acceptable design claim, not a hard real-time promise.

New H16 tests the real adapter with both clocks frozen under `tick-sleep`,
`wait-multiplex`, and neither. The build must choose the fixed cap and exercise
that adapter, including lock admission, rather than test an unrelated model loop.

## R2-3 — CLOSED: isolate the EHCI recovery test

Note §4 QEMU B now uses a test-only raw 30-byte bulk-OUT probe outside
`msc_logic::command`. It takes the pipe under the transport lock, blocks normal
commands with a probe-in-progress state, releases the lock, and routes the halt
through the new record/service path. The off run queues a normal block on the
still-halted pipe for a bounded observation and ends without old-path recovery.
Before/after counters must show zero calls to both storage `reset_recovery` and
the old `recover` during the probe window in **both** runs. H17 repeats this
observable discriminator.

Main confirms why isolation matters: a non-full CBW completion calls reset at
`msc_logic.rs:397`; reset recovery performs BOT reset and both clears at
`msc_logic.rs:339`; `msc.rs:272` enters old neutral recovery, which is gated by
`usb-storage`, not the proposed feature (`host.rs:258`). The transport ownership
point exists at `msc.rs:438`. The revised probe cannot be credited merely because
a subsequent ordinary storage command recovered the device.

**The explicitly stated EHCI ECM/HID runtime gap is acceptable for build dispatch.**
QEMU B will exercise the EHCI host hard path through a storage pipe; it will not
prove those class integrations. §4 now plainly says that host tests/code review
cover the EHCI class wiring and that neither emulator run supplies its runtime
proof. Preserve that limitation in the build RETURN and retain the proposed
hardware acceptance. No EHCI ECM/HID runtime success is claimed here.

## Additional checklist — all CLOSED in design

| Item | Note requirement and main evidence |
|---|---|
| Non-Halted xHCI origin | §3.3 step 2 refuses it unless a hard Reset occurred in the same series with no subsequent traffic. Main's Stopped branch allows requeue without a Reset (`xhci.rs:2213`), and requeue only resets ring producer state (`xhci.rs:2226`); the new admission qualification is therefore necessary and explicit. |
| New generation counter | §5 H4 says explicitly that this build adds it. Main's child removal removes the addressed subtree and detaches classes (`xhci_hotplug.rs:245`); it does not supply this counter. |
| EP0 repair and event epoch | §3.3 step 5 plus H10/H12 require the same stopped-event barrier and identity routing for EP0 repair, with the epoch stamped at routing and retained in drained batches. Main routes raw TRBs (`xhci.rs:899`, `xhci.rs:909`) and returns an EP0 stall without repair (`xhci.rs:2587`). Stamping only at later consumption would not satisfy the note. Reset and Stop barrier-order confirmation remains a named build check. |
| Mouse withdrawal | §3.4 explicitly releases held buttons as well as withdrawing the input route. Main latches raw buttons at `hid_mouse.rs:294`; the build must clear that held state through the withdrawal behavior, not merely stop reposting. |

The prior-art/trap requirement is present: §2 retains pinned commits, dates,
individual licence records and principle-only attribution; §5 adds H15–H17 and
preserves the corrected H4/H10/H12 contracts. The new traps match the source
mechanisms checked above. Unchanged upstream claims and licence corrections were
checked in relay 975; this narrow re-check did not fetch upstream sources again.

## Validation and handoff

Ran fetch, exact-commit/diff inspection, direct numbered source reads, exact-symbol
searches and RETURN whitespace/scope checks. Semantic-search health was unavailable;
used direct reads. No build, host test, QEMU, hardware, close-gate or disk reclaim
was run. All proposed tests remain build obligations, not results from this review.

No open finding needs a corrective schedule. Carry H15/H16 into serialization and
wait work in §6 step 2; carry checked recovery and EP0 epoch/barrier work into step 3;
run QEMU A and its controls in step 4 and the isolated EHCI probe/counters in step 5;
retain step 6's cross-family review. The note is ready for that build.

Cleanup: no throwaway checkout/worktree or build output was created; removed nothing and left pre-existing untracked content untouched.

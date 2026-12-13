<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1015: USB halt-recovery build

**FAIL — do not merge this build as reviewed.** Full EP0 transfer identity,
end-to-end recovery wait bounds, and feature-off equivalence remain open.
The STALL compatibility policy is defensible as a bounded retry policy, but
EHCI does not preserve the distinction between STALL and other control errors,
or make every failed EP0 repair immediately terminal.

Reviewed exactly the ten commits `5e1e8f074..33e73d880` on
`claude/usb-halt-recovery-r3`, ending at
`33e73d880e4724a9a24f06d0f3198ef7ea27c371` (also the fetched branch tip).
Read the PR draft at `7260746deee3517f3d855dc8ff6c4486453b8169`, the cleared
note at `f114bfc83`, and relay 986. The RETURN branch starts at fetched
`origin/main` `ca2243962c069969c089e0ff53c85f550dda40b2`.
All code citations below are at `33e73d880`, relative to the repository root;
bare USB filenames refer to `kernel/src/drivers/usb/`.
`PR draft` means `Plans/PR-DRAFT-2026-12-13-usb-halt-recovery.md` at `7260746de`.
The draft is a separate document, not a file present in the reviewed code tree.

**1. FIRST: accepting a STALLed clear — policy PASS with qualifications;
EHCI implementation FAIL (F1).**

On xHCI the exception is specifically `"control stalled"`
(`kernel/src/drivers/usb/xhci_halt.rs:222`). It proceeds only after EP0 Reset
when needed, Stopped readback, pending-EP0 drain, ring reconstruction and Set TR
Dequeue (`xhci_halt.rs:238`). A failed repair returns
`Outcome::Dead(Stage::Ep0Repair)` (`kernel/src/drivers/usb/halt_logic.rs:601`);
`PipeRecovery::finish` keeps it terminal (`halt_logic.rs:347`). This part passes.

A real adapter may retain its device-side halt while the host restarts its
ring. The next IN or OUT transaction to that still-halted endpoint receives
STALL again on a conforming device; OUT payload is not accepted as an Ethernet
frame while that endpoint is halted. We can submit/transmit a USB transaction
while the device still believes the endpoint halted; we cannot truthfully
claim the device accepted it or that the clear succeeded. The distinction
matters: this is permission to try traffic again, not proof of synchronized
DATA0 or restored device state. `Outcome::Recovered`'s unconditional
"both toggles DATA0" comment at `halt_logic.rs:233` is too strong for this arm.

The next halt is recorded again (`halt_logic.rs:291`), and successful attempts
do not erase the window (`halt_logic.rs:329`). Three attempts per pipe and six
per device in ten seconds, then a further eligible halt gives up
(`halt_logic.rs:34`, `:307`), bound a rapid recurrence. This is a sliding-window
bound, not a lifetime promise that three widely separated stalls kill a pipe.
ECM latches Down on give-up (`kernel/src/drivers/usb/cdc_ecm.rs:1074`, `:1118`);
HID withdraws (`kernel/src/drivers/usb/hid_keyboard.rs:531`,
`kernel/src/drivers/usb/hid_mouse.rs:435`).

The upstream principle is accurately reported: Linux usbnet resumes its TX/RX
work on `-EPIPE`; Linux `usb_clear_halt` itself resets the host endpoint only
after a successful request. Those are different claims. I read the pinned
[usbnet implementation](https://github.com/torvalds/linux/blob/09a36f3815fa/drivers/net/usb/usbnet.c#L1199)
and [clear-halt implementation](https://github.com/torvalds/linux/blob/09a36f3815fa/drivers/usb/core/message.c#L1267).
QEMU's missing request and short-notification STALL are confirmed in
[dev-network.c](https://github.com/qemu/qemu/blob/v10.2.3/hw/usb/dev-network.c#L1064).
This supports bounded compatibility retry on real devices; it does not prove
that every device which rejects the request has no device-side halt.

**F1a:** EHCI loses the error identity. `qtd_completion` distinguishes codes
2/3/4/6 (`kernel/src/drivers/usb/ehci_logic.rs:249`), but `Device::control_until`
reduces all erroneous qTDs to one result (`kernel/src/drivers/usb/ehci.rs:1057`)
and reports `"control transfer halted"` after its queue reset (`ehci.rs:1077`).
Recovery converts that entire category to `Ep0Stalled` (`ehci.rs:1847`), which
is accepted (`halt_logic.rs:670`). Concrete behavior: the clear's SETUP or
status qTD suffers transaction-error exhaustion rather than a STALL handshake;
EP0 reset succeeds; the data pipe is nevertheless reported Recovered. The
exception must be restricted to an actual STALL, with other failures retained.

**F1b:** the failed-repair terminal rule does not cover EHCI. Concrete schedule:
the clear STALLs; another thread holds `CMD_LOCK` through the attempt deadline;
the required EP0 `reset_until` cannot acquire it (`ehci.rs:1072`, `:861`). Its
error propagates into `ClearResult::Failed` (`ehci.rs:1851`), then
`Outcome::Failed(DeviceClear)` (`halt_logic.rs:676`), and the guard returns to
Halted for another attempt (`halt_logic.rs:339`), rather than Dead immediately.
Traffic is still held, but the stated terminal contract is false. Preserve a
separate failed-repair result and make it terminal. The xHCI host H10 test
(`tools/ehci-logic-tests/src/halt_tests.rs:651`) cannot test this EHCI boundary.

**2. Control completion routing and command ownership — partial PASS;
full identity FAIL (F2).**

Slot and DCI are matched before removal (`kernel/src/drivers/usb/xhci.rs:1042`,
`:1066`). Different slots' events are retained. Enumeration, hub/TT and class
controls converge on the three wait sites: `control_in_bound` at `xhci.rs:2190`,
`control_no_data` at `:2892`, and `control_out` at `:2981`. No old type-only
control waiter remains. Per-device mutable ownership serializes EP0; recovery
takes the device out of its class before using it (`cdc_ecm.rs:1093`,
`hid_keyboard.rs:539`, `hid_mouse.rs:441`). EHCI still completes controls in
the device's own EP0 queue (`ehci.rs:1043`).

**F2:** the predicate does not include the status TRB address. That address is
checked only after `pending.remove` (`xhci.rs:1070`, `:2192`, `:2894`, `:2983`).
Concrete schedule: control A times out; its late error/status event remains
pending on slot S/DCI 1; control B starts later on the same device at a different
TRB address. B removes A's event. A stale error immediately fails B; stale
successes are discarded against B's eight-event tolerance. This violates the
cleared note's exact three-field contract and unmatched-event retention even
though cross-slot consumption has been fixed. Match transfer identity before
removal; explicitly account for the current TD's setup/data error and short
events so that fixing the status match does not hide legitimate mid-TD errors.

Production retirement is wired: `kernel/src/drivers/usb/mod.rs:185` calls
`retire_slot`, which increments that slot's generation and removes its transfer
events (`xhci.rs:1333`). EP0 repair deliberately drains its own stopped ring
(`xhci_halt.rs:252`); that owner-authorized barrier is distinct from another
waiter discarding an unmatched event. Generation admission is checked at
`xhci_halt.rs:153`. The foreign-slot test does not cover F2.

`CMD_OWNER` spans command submission and wait (`xhci.rs:1272`, `:1307`), and
command TRB address matching precedes removal. The visible nesting is device
ownership, then command owner, then `CONTROLLER`/event state; class locks are
released before hard recovery. Each command call returns and drops the owner
before this caller starts its control request (`xhci_halt.rs:176`, `:222`);
EP0 repair acquires it only after the stalled control wait returned. No reverse
nesting or owner held across this caller's live control transfer was found.
EHCI orders the hub's device lock before its queue-reset command lock
(`ehci.rs:1518`, `:1072`). The admission bounds are separately defective in item 3.
"One command in flight" should mean one active software waiter: timeout drops
the owner without cancelling the outstanding hardware command.

**3. Recovery waits — adapter PASS, end-to-end FAIL (F3).**

The pure loop checks both clocks and its cap, then yields
(`halt_logic.rs:425`). xHCI `Bound` carries both deadlines, caps recovery polls
and uses scheduler yield (`xhci.rs:983`, `:1006`, `:1018`); event waits and
command-owner admission use it (`:1059`, `:1230`). EHCI's new control wait and
command-lock admission have caps (`ehci.rs:173`, `:197`). None of these parks
on the tick. The idle worker's nap is outside an attempt (`halt.rs:552`), and
the feature pulls in `tick-sleep` (`kernel/Cargo.toml:2412`).
The two scheduler additions are feature-gated atomic/state reads
(`kernel/src/sched/scheduler.rs:97`, `:104`).

**F3a:** command-ring admission still calls the old tick-only
`ring::admit_until` (`xhci.rs:1283`). Its loop has no TSC check, cap or yield
(`kernel/src/drivers/usb/xhci_ring_logic.rs:392`). Hold `CONTROLLER` on another
CPU, freeze the tick below the end tick, and let TSC pass the attempt deadline:
recovery continues spinning inside the helper; the outer `bound.passed` is
never reached. Freezing both clocks also defeats the promised iteration cap.
The H16 seam holds `CMD_OWNER`, not `CONTROLLER` (`xhci.rs:1110`), so it misses
this boundary. Use the recovery bound for this lock admission too.

**F3b:** EHCI queue pause/resume still constructs plain `Mmio`
(`ehci.rs:864`, `:882`). Its `OpRegs::wait` calls old TSC-only `wait_ms`
(`ehci.rs:237`, `:113`); pause/resume reach it through `ehci_logic.rs:796` and
`:805`. A controller which never acknowledges schedule pause with frozen TSC
spins forever, even if ticks reach the deadline. With both clocks frozen there
is no iteration cap. `healthy` can also call `kill`, which reacquires
`CMD_LOCK` without deadline admission and uses the same adapter
(`ehci.rs:350`, `:333`). Carry the bound into these waits and terminal cleanup.

Further admissions need the same audit: xHCI hub-list admission uses raw
`WAIT_BUDGET`, not `bound.polls` (`xhci_halt.rs:52`), so a held hub list under
frozen clocks can exceed `WAIT_ITERATION_CAP`; EHCI `find_hub` uses a blocking
list lock (`ehci.rs:1464`), so a held list can bypass the deadline entirely.
These are concrete held-lock cases, not fixed by checking clocks after return.
The passing H14/H16 model tests and selected real-wait seams do not establish
one deadline and a fixed backstop through the whole attempt.

**4. Fault containment — IRQ and DMA PASS; complete I-14(b) bound FAIL via F3.**

The interrupt entry still drains a capped burst (`xhci.rs:878`, `:906`), touches
event/routing locks and atomics, and reaches no governance lock. Async endpoint
queues remain capped and count overflow (`xhci.rs:525`). Recovery starts with
the preemption/IF check (`kernel/src/drivers/usb/halt.rs:137`, `:474`), outside
the class lock, so ordinary waits leave governance schedulable. I found no new
governance-lock dependency. This is not a hard scheduler-latency guarantee.
The stuck-controller/held-lock cases in F3 invalidate the stronger assertion
that all recovery work/waiting is bounded; they do not, by themselves, prove
that a governance thread stops executing. Fix F3 before claiming the full
fault-containment result in PR draft:135.

New recovery operations reuse fenced rings and contexts rather than allocate
new DMA destinations: `xhci.rs:541`, `:1589`, `:1594`, `:2706` and
`ehci.rs:274`. Reposts go through ECM's whole/sub-span fences
(`cdc_ecm.rs:847`, `:852`), keyboard/mouse report fences
(`hid_keyboard.rs:676`, `hid_mouse.rs:557`), and the raw storage probe's fence
(`kernel/src/drivers/usb/msc.rs:1301`). Held buffers remain owned through failure
and withdrawal. No new unfenced DMA buffer was found. The reported zero fence
refusals is the seat's QEMU result, not a runtime measurement by this review.

**5. OFF MODE — FAIL (F4).**

The reported 5,312 bytes are the aggregate linked `.text` difference
1,617,413 minus 1,612,101 in PR draft:77, against `2d84bdbb1`, not a measured
per-symbol total or a direct size comparison to range base `5e1e8f074`.
No symbol/section delta is supplied, and I did not rebuild the product images;
an exact partition of those bytes among functions cannot be established from
the draft or source. It would be inaccurate to label all 5,312 bytes solely
the routed waiter and command owner.

The source establishes what remains compiled and active with the feature off:
the `Bound`/predicate wait machinery (`xhci.rs:960`, `:1042`), command owner
and stale-command cleanup (`:1214`, `:1271`), stamped endpoint routes and epoch
filtering (`:502`, `:2319`), slot generation/retirement (`:1319`, `mod.rs:185`),
EHCI per-hub locking (`ehci.rs:1459`), and class/MSC `Option` ownership plumbing
(`cdc_ecm.rs:641`, `hid_keyboard.rs:276`, `hid_mouse.rs:261`, `msc.rs:133`).
EHCI code contributes only in configurations enabling EHCI. The hard recovery
modules, recording and service-thread start are correctly gated (`mod.rs:48`,
`kernel/src/main.rs:944`).

This changes existing off-mode behavior. Concrete schedule: two devices have
EP0 controls pending and B's completion arrives first. The previous type-only
wait lets A remove B's event; the new off build leaves it for B. Concurrent
command submissions are now serialized. Every streamed completion also goes
through stamping/filtering and an additional output-vector allocation
(`xhci.rs:2328`), even when all epochs stay zero. Those may be useful fixes,
but they are not equality to the previous layer. The off/no-record scenarios
prove absence of automatic halt recovery, not whole-layer equivalence.

Under the stated rule these changes must be behind the feature, including the
ordinary off completion path, or be split into an independently reviewed new
baseline followed by recovery whose off mode equals that baseline. The note's
migration obligations do not authorize silently redefining the disabled mode.
Re-measure against the actual baseline and provide symbol deltas if exact byte
attribution is wanted. Separately, enabling this in product image A is reported
19,584 bytes over its ceiling (PR draft:79); no ceiling change is approved here.

**6. Topologies and controls — PASS for the stated recovery discriminators.**

QEMU A submits a real short notification IN through the fenced spare slot
(`cdc_ecm.rs:1214`), requires live notifications before injection
(`kernel/src/test_harness.rs:21018`), then resumed notifications after each of
two recoveries (`:21057`, `:21102`). More than 80 intervening notifications
force ring wrap (`:21081`); exact halt/attempt/recovered counts are checked
(`:21125`). The held lists and in-ring tables are reclaimed at
`cdc_ecm.rs:1035`. DHCP must subsequently bind (`test_harness.rs:21166`).
Off and no-record controls require a still-Halted endpoint and unchanged
notification count; no-record additionally requires zero halts/attempts/recoveries
(`test_harness.rs:21132`). This distinguishes recovery from periodic servicing.

QEMU B takes the claim and bulk-out pipe out under the transport lock, blocks
ordinary reads, then releases that lock (`msc.rs:1276`, `:748`). Its 30-byte
send goes directly to the pipe (`msc.rs:1301`, `:1334`), never through
`msc_logic::command`; the service records/recoveries use the new guard
(`msc.rs:1420`). Off queues a valid CBW and requires no completion
(`msc.rs:1352`). The harness compares old-recover/BOT-reset counters around
the entire probe in both modes (`test_harness.rs:21227`, `:21238`), checks code
6 and the probe outcome, then performs the post-recovery read (`:21243`).
The upstream storage model confirms the independent malformed-length STALL
and accepted endpoint clear in
[dev-storage.c](https://github.com/qemu/qemu/blob/v10.2.3/hw/usb/dev-storage.c#L357).
The topologies are separately configured at `tools/xtask/src/main.rs:18924`
and `:19105`. These are valid discriminators within their declared scope;
I did not rerun QEMU and do not promote the seat's PASS reports to my results.

**7. Stated runtime gaps — OPEN evidence, with differentiated merge impact.**

The draft accurately admits all three gaps (PR draft:94, :100, :159).
H7/H13 overlap should block acceptance of the new concurrent ownership paths
until a deterministic overlap discriminator runs, especially since these paths
currently affect feature-off users. Concrete missing schedule: hold enumeration
with a command or EP0 completion outstanding, start recovery on another slot,
and issue a hub control; prove the intended owners receive their completions
and unmatched events survive. Hot-adding a keyboard and later checking that
it bound (`test_harness.rs:21090`, `:21107`) does not force that schedule.
This is an evidence gap, not a claim that overlap itself necessarily fails.

EHCI ECM/HID runtime coverage was explicitly deferred in relay 986 and need
not independently block a scoped merge which retains that hardware acceptance
obligation. The class wiring uses neutral `Claimed`/`Pipe` and releases its
locks before the attempt; QEMU B covers the host hard path, not those classes.
Do not label them runtime-proven. The unrun hub-route admission case likewise
must remain open: root-only QEMU cannot exercise `xhci_halt.rs:114` or EHCI
parent-hub requests (`ehci.rs:1805`). With F3's actual hub-lock omissions it
must be included in the corrective validation before clearing this build;
its mere absence is not evidence that a connected hub is misclassified.

**8. Nine weakening flags — no test weakening found; the literal
"all test-seam allows" claim FAILS, without an independent merge blocker.**

Eight new direct `allow(dead_code)` sites are test-only seams, each gated by
`neo-test` (and recovery where appropriate): `cdc_ecm.rs:1212`, `:1230`,
`:1242`; `xhci.rs:1100`, `:1119`, `:1134`, `:2403`; `ehci.rs:1756`.
The ninth is `allow(clippy::too_many_arguments)` on production
`control_in_bound` (`xhci.rs:2128`), not a test seam. For example a product
enumeration/control read enters that function without `neo-test`. It is a
narrow lint allow for the existing EP0 programming tuple, not an assertion,
test, timeout or safety-check removal. Correct the description rather than
treat it as a waived runtime guard. I inspected the added attributes and the
diff; I did not rerun the weakening guard or close-gate. The two `cfg_attr`
dead-code annotations on generation helpers are additional production
configuration annotations, not test-seam evidence (`xhci.rs:1323`, `:1332`).

**9. Trap bank, pitfalls and prior art — presence PASS; blanket claims FAIL
where contradicted above. No GPL copying found.**

H1–H17 are all mapped in PR draft:84; the pitfall table is at :106; prior art
is at :121 and refers to the note's dated, pinned, individual licence table
(`docs/THINK-2026-12-13-usb-halt-recovery.md:33` at `f114bfc83`). Checked the
new budget/classification/sequence tests and ownership/arena wiring against
those rows. H14/H16 and CP-80 overstate the actual bound (F3); H15 omits the
same-slot/TRB distinction (F2); H10's terminal description is only established
for xHCI (F1b). The off-mode migration explanation is candid but does not
satisfy off equivalence (F4). Correct these rows with the fixes, rather than
claiming all traps closed because a model test passed.

I fetched the pinned upstream headers: the Linux per-file GPL identifiers,
FreeBSD BSD-2-Clause, QEMU network/HID/core MIT notices, storage's unversioned
LGPL wording, and host-controller LGPL-2.1-or-later match the note. The added
Linux usbnet principle and QEMU network/storage behaviors were read directly.
The added Rust is structured around this tree's guards, traits, rings, fences
and service interfaces; comparison found no copied GPL implementation text or
code. This confirms no GPL copying found in the reviewed diff, rather than
claiming an audit of an author's private process. Keep the principle-only
attribution; no upstream contribution is part of this change.

**Validation and required follow-up.** Ran fetch, exact-range and exact-draft
inspection, direct numbered reads, searches for all wait/retirement call sites,
upstream source/header checks, `git diff --check`, and
`cargo test -p ehci-logic-tests` at `33e73d880`: **78 passed, 0 failed**.
Semantic search was unavailable; used direct reads. No kernel/product build,
QEMU, hardware run, size-budget measurement, clippy, close-gate or disk reclaim
was run. Draft:142–155's QEMU/regression/size/gate results are Seat K's reports;
in particular its baseline-reproduced `hid_contention` failure is not an
independent environment diagnosis by this review.

Fix F1–F4, exercise the actual lower-level admissions and EHCI MMIO waits under
frozen clocks, add the missing same-slot identity discriminator and forced
overlap, and rerun the affected scenarios/controls. Retain the hardware and
EHCI class-runtime gaps explicitly. This RETURN changes documentation only.

Cleanup: removed the relay's throwaway worktree and its host-test build output; no output was created outside the worker folder, and pre-existing untracked content was left untouched.

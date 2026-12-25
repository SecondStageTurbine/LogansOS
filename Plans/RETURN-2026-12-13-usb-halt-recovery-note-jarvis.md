<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 965 — USB halt-recovery design note

**Verdict: revise before BUILD.** The gap is real on both controllers. The deferred
recovery architecture is appropriate, but the proposed soft path, inherited EHCI
helpers, TT rule, deadline, and EHCI test need corrections.

Reviewed `docs/THINK-2026-12-13-usb-halt-recovery.md` at exactly
`0668622dd49785dfb67a9a55cc87bbc366e35d73` on
`claude/b23-usb-halt-recovery-think`; the fetched branch tip matched. Compared with
main at `4b4afe97ab794aef464209ab29197162ec881bd4`. All kernel and tooling
`file:line` references below refer to that main commit. Note references name its
sections and, where useful, its lines at the reviewed commit. This is a design
review, not a claim that the proposed code exists or passed runtime tests.

| Dispatch item | Result | Note section | Main evidence / finding below |
|---|---|---|---|
| 1. Existing gap on both controllers | PASS | §1 | `hid_keyboard.rs:358`, `hid_mouse.rs:313`, `cdc_ecm.rs:634`, `host.rs:258`; item 1 |
| 2. Deferred service and controller sequences | FAIL; deferred architecture PASS | §§3.1–3.3 | `xhci.rs:2226`, `ehci.rs:763`, `msc_logic.rs:894`; item 2 |
| 3. Ten traps and discriminators | FAIL; all ten rows have discriminators | §2, H1–H10 | `ehci.rs:1147`, `ehci_logic.rs:419`, `xhci.rs:1102`; item 3 |
| 4. Retry/deadline/give-up/trigger bounds | FAIL; numerical policy and terminal effects PASS | §§3.1, 3.4 | `host.rs:304`, `ehci.rs:76`, `mod.rs:380`; item 4 |
| 5. Fault containment | FAIL for unconditional CPU/wait bound; governance and DMA-fence design PASS | §§3.1, 3.6 | `ehci.rs:767`, `ehci.rs:1370`, `xhci.rs:957`; item 5 |
| 6. Feature off | PASS as a design requirement | §3.5 | `host.rs:258`, `cdc_ecm.rs:680`, `hid_keyboard.rs:362`; item 6 |
| 7. Live-pipe test and hardware coverage | FAIL; xHCI stimulus and emulator limitations PASS | §4 | `cdc_ecm.rs:738`, `ehci.rs:1174`, `tools/xtask/src/main.rs:19021`; item 7 |
| 8. Prior art / licences / provenance | FAIL for inaccurate licence records | §2 | `host.rs:251`, `msc.rs:259`; pinned upstream headers in item 8 |

Unless prefixed otherwise, filenames in this table and below are under
`kernel/src/drivers/usb/`.

## 1. PASS — the existing gap

Checked the drains, submission seams, recovery gates, and storage caller:

- Keyboard errors are counted/printed at `hid_keyboard.rs:358` and the same report
  slot is reposted at `:362`; mouse does the equivalent at `hid_mouse.rs:313` and
  `:317`. Both program the controller-neutral `Pipe`.
- ECM bulk RX prints and reposts at `cdc_ecm.rs:676`–`:681`. Bulk TX returns the
  completed buffer to `tx_free` at `:647` even for an error; later submissions
  still use the halted pipe (`:806`). Notification errors are silently ignored
  by the success-only parser (`:696`) before unconditional repost at `:737`.
  Thus “one error line” is not literal for the notification pipe, but the stop is
  real and can be completely silent there.
- xHCI submission writes a Normal TRB and rings the doorbell (`xhci.rs:2038`);
  it does not reset a halted endpoint. EHCI submission appends a qTD
  (`ehci.rs:1130`); `Queue::push` never clears the QH's halted overlay (`:717`).
  EHCI maps halted tokens to error completions in `ehci_logic.rs:249`.
- `host::Claimed::recover` is storage-gated (`host.rs:258`), called by storage at
  `msc.rs:272`; the xHCI reset/requeue/device-clear methods are gated for storage
  or MT7601U (`xhci.rs:2197`, `:2225`, `:2251`). Having storage compiled in does
  not make HID/ECM call them.

The observed source sequence is error completion → recycle/repost → controller
still halted → no further pipe completions. Other endpoints need not stop.

## 2. FAIL — separate recovery from cancellation and preserve the soft path

**PASS, architecture:** §3.1 explicitly records the halt in the drain, takes the
pipe and claimed/control handle under the class lock, releases that lock, recovers,
then returns ownership. This is the right shape. HID drains currently execute
inside interrupts-off sections (`hid_keyboard.rs:382`, `:441`;
`hid_mouse.rs:331`, `:349`), so the service must leave the entire masking closure,
not merely drop the guard. H1's entry assertion is a useful discriminator.
ECM already drops its device guard before returning from the drain block
(`cdc_ecm.rs:836`–`:841`); DHCP calls service from `boot_eth0.rs:245`.

**F2a — xHCI soft recovery is contradicted by the common empty-ring step.**
§3.2 steps 1–2 and 5 apply TSP reset, Set TR Dequeue to enqueue, and reclaim/repost
to transaction errors too. The existing routine actually recreates producer state
at index zero/cycle one (`xhci.rs:2226`–`:2234`, `xhci_ring_logic.rs:275`),
not at the current enqueue position. Its own contract says it abandons in-flight
transfers (`xhci.rs:2134`–`:2141`). The Reset TRB currently has no TSP input
(`xhci_ring_logic.rs:205`).

Concrete failure: a multi-packet bulk transfer has transferred its prefix, then
halts with a transaction error while later buffers are queued. TSP preserves its
transfer state, but the proposed Set Dequeue skips it and H5 reposts the entire
buffer. That discards the preserved position and can duplicate a transmitted
prefix or lose received data. It is cancellation/replay, not a soft resume.

Required xHCI split:

- STALL/babble: validate live device and current endpoint state; hard Reset when
  Halted, or establish Stopped safely for another admissible state; establish a
  genuinely empty ring with matching dequeue/cycle; send the device clear on EP0;
  do the applicable TT work; repost only after successful recovery. The hard
  reset clears host toggle/sequence state; successful CLEAR_FEATURE resets the
  device side. Pairing them for babble is a resynchronization policy, not proof
  that babble set the device's halt feature.
- Transaction error: TSP Reset while Halted, preserve the current TD, dequeue,
  residual position, toggle/sequence, and owned buffers, then restart that work
  with a doorbell. No CLEAR_FEATURE and no wholesale H5 reclaim/repost. Specify
  eligibility for split transactions/controller limitations rather than assuming
  all transaction-error cases support this retry.

The pinned [Linux reset-completion path](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/usb/host/xhci-ring.c#L1622)
restarts the soft-reset ring without cancelling the current TD; its soft retry
selection also excludes a TT-routed case (`:2609`). This supports a distinct
resume path, not the note's common flush.

**F2b — EHCI needs a new preserve-state operation, not unchanged `requeue()`.**
§3.2 names `Pipe::requeue`, but `ehci.rs:763` pauses the schedule, clears every
qTD token, sets tail=head, and writes zero to the overlay token (`:774`–`:783`).
That always resets the overlay toggle. Bulk and interrupt QHs use the hardware
overlay toggle, not each qTD's toggle (`ehci_logic.rs:374`–`:390`).

Concrete failure: host and device next expect DATA1; a CRC/transaction error
halts the QH; unchanged `requeue()` forces host DATA0 while the soft branch sends
no device clear. The next transfer can be rejected as a duplicate. It also loses
the qTD's partially transferred state. EHCI has no xHCI Reset Endpoint/TSP command:
its equivalent soft recovery must quiesce the schedule, preserve overlay toggle,
current buffer/remaining count and queued work, repair error/retry state safely,
and resume. Hard recovery can discard queued qTDs and reset host DATA0, paired
with successful device clear. Both need explicit completion/ownership rules.

**F2c — inherited helpers do not establish successful quiescence.**
`msc_logic::clear_halt_by` discards Reset/Stop's result (`msc_logic.rs:894`),
then calls Set Dequeue and clear. EHCI `requeue()` returns no status
(`ehci.rs:1147`); the neutral layer reports its step successful unconditionally
(`host.rs:291`–`:293`), even when queue reset failed. §3.2's promise to reuse
these helpers needs an explicit success gate for the generalized path.

Concrete failure: Reset/Stop fails while time remains; the helper still changes
producer state and attempts Set Dequeue; its return can permit the service's
Running/repost transition without a confirmed safe stop. On EHCI a failed pause
kills the controller but is still reported as a successful dequeue step. Require
successful quiescence, dequeue, device clear and required TT clear before Running;
otherwise retain buffers and retry or retire. Preserve the old storage behavior
under feature off rather than silently changing its established contract.

**Pre-halt buffers:** H5 is necessary on the hard path. It must include the failed
buffer/slot already removed by the drain (`cdc_ecm.rs:663`,
`hid_keyboard.rs:294`, `hid_mouse.rs:268`), not just entries still in the table.
During take/recover/return, TX submission, RX recycle and input pumps must skip or
queue against the unavailable pipe; compare `cdc_ecm.rs:793`, `:825` and
`hid_keyboard.rs:277`. Hard-cancelled TX needs a stated drop/completion policy,
not automatic replay of potentially transmitted frames.

## 3. FAIL — ten discriminators exist, but several do not enforce their claim

These are design-level verdicts; no discriminator has been run for this feature.

| Trap in note §2 | Verdict and check against main |
|---|---|
| H1: recovery under HID's IF=0 lock | PASS design: take/recover/return plus IF=1/no-class-guard entry assertion addresses `hid_keyboard.rs:382` and `hid_mouse.rs:331`. Stage the halt log under the drain lock and emit it afterward, consistently with §3.1's CP-71 promise. |
| H2: toggle mismatch | FAIL as written: classification alone misses F2a/F2b. Discriminator must inspect preserved EHCI overlay state and xHCI retained TD/dequeue, then the first accepted packet, not just the chosen enum (`ehci.rs:779`, `xhci.rs:2227`). |
| H3: Reset/Stop/context-state race | FAIL: §2 says Context State Error → Stop + Set Dequeue, but a Stop racing a new halt can find Halted, where another Stop is not the repair. Re-read and branch on the actual state; never proceed after an unconfirmed stop (F2c; `xhci.rs:2204`, `msc_logic.rs:894`). Test Running → Halted between state read and command as well as Halted → Stopped. |
| H4: unplugged endpoint reset | FAIL for the “never” claim: one initial connection sample does not cover concurrent DHCP recovery and hotplug removal. Sample connected → thread yields → unplug/removal → resume and reset old slot is a concrete stale-work sequence. Main retains old slot storage (`xhci_hotplug.rs:19`), and detects child disconnects separately (`:219`–`:248`). Require route/device-generation cancellation, leaf/ancestor and link-active checks at command admission and before later stages; never reset a device already known gone. A root hub remaining connected does not establish its child is present. Physical unplug after the last hardware sample remains a hardware race requiring bounded failure handling. |
| H5: outstanding-buffer leak | PASS requirement and posted-count discriminator for hard cancellation (`cdc_ecm.rs:616`, `hid_keyboard.rs:260`), with the failed slot and stale-event qualification below. It must not run on the soft-preserve path. |
| H6: recovery loop | PASS policy: §3.4 caps all attempts, including soft resets; terminal-state enforcement and deadline issues are item 4 (`host.rs:259`). |
| H7: two recoveries of one pipe | PASS per-pipe exclusion intent: state is changed under the class lock before taking resources (`cdc_ecm.rs:605`, `hid_keyboard.rs:159`). Also serialize the shared claimed EP0 handle across different pipes; per-pipe state alone does not supply that exclusion. |
| H8: TT handling | FAIL: unchanged main does not implement the advertised STALL exception; details below (`ehci.rs:1147`, `ehci_logic.rs:428`). |
| H9: periodic rescuer | PASS trigger requirement: only a recorded halt authorizes work, with record-before-recover evidence and feature-off control; `mod.rs:415` is merely scheduling. Add a suppressed-record control with service still running to prove this specific dependency. |
| H10: recovery control transfer stalls | FAIL for recoverability: counting the failed attempt bounds retries but does not unhalt xHCI EP0. Clear stalls → EP0 Halted → subsequent clears cannot execute is the concrete sequence (`xhci.rs:2584`–`:2592`). Name a bounded EP0 host-state repair before another clear, or give up immediately; do not promise three functional attempts through a still-halted EP0. |

**H8 correction:** EHCI `requeue()` always calls `recover_tt` after successful
reset (`ehci.rs:1148`); `recover_tt` filters only TT presence and Async schedule
(`:1398`–`:1403`). Control completion reduces errors to a Boolean and clears TT
on any error (`ehci_logic.rs:419`–`:428`, `ehci.rs:957`). Neither receives the
STALL discriminator. Thus FS bulk STALL → reuse requeue → unwanted TT clear is
an actual sequence under the proposed reuse, despite H8 saying otherwise.

The [pinned EHCI prior art](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/usb/host/ehci-q.c#L469)
explains skipping a STALL clear for hub compatibility. An explicit EHCI
error-sensitive policy is appropriate; exclude periodic interrupt pipes, which
do not have that asynchronous TT buffer. Other failed/cancelled asynchronous
splits must clear the correct TT buffer before restarting, and failed TT clear
must remain fail-closed (`ehci.rs:1416`).

“xHCI likewise” is not an accurate account of its cited source: the pinned
[xHCI TT logic](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/usb/host/xhci-ring.c#L2246)
excludes interrupt pipes and skips a control protocol STALL, but does clear TT
for a non-control functional STALL (`:2345`). The note may select a justified
compatibility exception, but must explain it per controller, distinguish protocol
from functional stalls, and test TT failure/serialization. A blanket all-pipes,
all-controllers rule is insufficient.

**Documented halt traps absent from the bank:**

- **Split Transaction Error:** the pinned Linux halt classifier includes it
  (`xhci-ring.c:2292`); note §3.3's “anything else” leaves it untreated. Split
  error on a live FS/LS pipe → ordinary repost → endpoint remains Halted. Main
  preserves raw xHCI completion codes (`xhci.rs:2096`), so it will not be
  folded into code 4 automatically. Add an explicit classified/unsupported
  terminal path and discriminator. EHCI also produces code 2 for a halted
  data-buffer error (`ehci_logic.rs:264`); state its deliberate containment policy
  rather than implying that 3/4/6 exhaust all host halts.
- **Stale completion / cancellation ownership:** H5 counts buffers but does not
  distinguish old transfer events from newly posted work at a reused ring index
  (`xhci.rs:2056`, `:2096`). Old event queued → hard recovery/reuse index → old
  event consumes the new table entry → duplicate repost or wrong buffer freed.
  Specify event draining/invalidation or an epoch barrier while stopped. Also
  reconcile §3.2's current-enqueue design with the helper's fresh-base reset;
  unchanged `xhci.rs:2227` leaves old cycle-one payload TRBs present. First new
  submit rings the doorbell (`:2049`) before all old payloads are overwritten.
  Test a partially populated and wrapped ring, not only posted-count equality.
- **Shared command/control completion ownership:** main's hotplug design assumes
  one post-boot enumeration thread (`xhci_hotplug.rs:14`). The new DHCP/service
  callers invalidate that assumption. Two command waiters can consume each
  other's completion from `PENDING` and discard it as “older” (`xhci.rs:1102`–
  `:1109`); EP0 waits have the analogous shared-event issue (`:2581`). Per-pipe
  H7 does not cover this. Use a single command owner or completion routing by
  command identity, with deadline-aware admission; test two distinct pipes/devices
  recovering concurrently with enumeration.

## 4. FAIL — policy is good, inherited waits exceed it and EHCI lacks a worker

**PASS policy:** §3.4 names a sliding “any 10 s” maximum of three attempts,
20/40/80 ms backoff, a whole-attempt 500 ms deadline, one give-up line, permanent
Dead until replug, ECM link down, and HID route withdrawal. Count successful
recoveries followed by another halt against the same window too. Main's link
getter distinguishes Down (`cdc_ecm.rs:774`), and its assume-up fallback only
changes Unknown (`:845`); a latched Dead/Down state must dominate later service
and notifications. HID withdrawal must clear staged/held/repeat state as well as
stop pumping (`hid_keyboard.rs:365`, `:434`); merely ceasing USB completions can
leave a held key repeating. Main's class `detach` default is a no-op
(`mod.rs:158`), and neither HID class overrides it: “as if unplugged” must name
the actual route-withdrawal action rather than assume that default removes it.
These are implementation acceptance requirements.

**F4a, deadline:** `host.rs:304`–`:306` calls EHCI clear without passing `until`.
EHCI's control wait is 1000 ms (`ehci.rs:76`, `:929`), and a requeue can also
perform hub controls (`:1149`, `:1369`). Concrete input: all earlier stages
complete at attempt time 490 ms, then device EP0 NAKs the clear. The helper starts
the request before 500 ms, but it can wait another second; the between-step
deadline check cannot stop it. Propagate one absolute deadline through EHCI
schedule pause/resume, control, TT controls and lock admission, check it within
waits and before publication, and retain a clock-independent backstop. State the
10 ms tick-rounding tolerance (`msc_logic.rs:795`) honestly.

**F4b, failed-attempt transition:** §3.1 step 4 says Running unless budget spent;
it lacks “failed, budget remains → Halted/backoff”. Concrete sequence: attempt 1
fails device clear, budget=1/3, service sets Running and reposts; that is not a
successful recovery and can leave the pipe inert or cause immediate re-halts.
Specify the retry state, charging point and next eligible time explicitly;
repost only on success and never automatically reset the window on success.

**F4c, service availability:** `usb-ports` is `usb-hotplug`-gated and refuses to
start without running xHCI (`mod.rs:374`, `:380`). An EHCI-only HID halt therefore
has no named service caller; ECM has DHCP pumping only while that loop runs.
Concrete sequence: boot EHCI-only → bind keyboard → record STALL → no xHCI,
no usb-ports thread → recovery never runs. Name a controller-neutral process
worker/feature dependency that services EHCI and HID too, including after DHCP.

Using a periodic tick to schedule already-recorded work is acceptable. H9
expressly forbids inventing a recovery from elapsed time alone. Preserve that
rule and test service-running/record-suppressed separately from feature off.

## 5. FAIL for the complete bound; PASS governance and fenced-DMA design

§§3.1/3.6 take no governance lock and introduce no new DMA destination. Main's
neutral seam accepts `FencedDmaAddr` (`host.rs:347`); xHCI retains a fenced ring
(`xhci.rs:2027`), EHCI arena allocation is fenced (`ehci.rs:189`), and HID report
subspans are fenced (`hid_keyboard.rs:500`, `hid_mouse.rs:406`). Retaining these
allocations while a controller may reference them is essential; removing a HID
route must not free live controller-owned memory (`hid_keyboard.rs:165`).

The unconditional CPU/wait bound is not established by reusing the helpers:
F4a exceeds the attempt cap, and EHCI acquires `CMD_LOCK` without deadline
admission (`ehci.rs:767`) and its hub list spin lock across a control request
(`:1370`–`:1375`). Concrete interleaving: one request holds HUBS waiting on a
nonresponding hub; another recovery enters `HubRef::request` just before its
deadline and spins on HUBS without checking that deadline. It cannot return at
500 ms. The wait itself busy-polls (`ehci.rs:113`). Give those waits deadline
admission and bounded batches/yielding outside spin guards, and keep TT work out
of class-driver locks.

This is not a claim that IF=1 polling disables timer preemption: main does
preempt when its preemption-disable depth is zero
(`kernel/src/sched/scheduler.rs:1453`). Require IF=1 and zero disable depth at
the service entry, plus the per-attempt and admission bounds, so a defective USB
device cannot turn recovery into unbounded CPU work. The source review found no
new unfenced DMA or governance-lock operation proposed by this note.

## 6. PASS — feature-off contract, with a narrower proof claim

§3.5 explicitly preserves the existing error repost/recycle paths and introduces
no service work off. Checked those paths at `hid_keyboard.rs:362`,
`hid_mouse.rs:317`, `cdc_ecm.rs:647`, `:680`, `:737`, and the storage gate at
`host.rs:258`. Preserve gates as `usb-storage OR usb-halt-recovery`, not a move
that removes storage-only builds; similarly preserve MT7601U's xHCI helpers.

The same injection with recovery disabled is the correct negative control. It
proves the selected pipe does not recover, not literal binary equivalence of
every off build. That broader §3.5 claim still requires cfg/diff and normal-path
regression checks at BUILD; nothing in this docs-only review proves machine-code
identity. No proposed recovery instrumentation/state mutation may leak into the
off drains.

## 7. FAIL overall — xHCI stimulus works; EHCI topology and hardware plan do not

**PASS xHCI test design:** the pinned [QEMU network device](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/dev-network.c)
returns STALL before normal status handling when notification-IN length is below
eight. Its [xHCI implementation](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/hcd-xhci.c)
reports Stall Error and sets Halted, retaining the stalled TD position. A one-shot
four-byte post on the already-bound notification endpoint therefore exercises
the real host halt path; it is not a fabricated completion. Main's normal
notification repost is at `cdc_ecm.rs:738`–`:740`. Verify the same slot/endpoint
identity and normal posted length after recovery, post-halt completions and
working DHCP, with injection still enabled when recovery is off. Make the
negative observation bounded and ensure another normal transfer is queued.

**F7a, EHCI scenario B is not yet runnable as specified.** QEMU's network
descriptor supplies `.full` and no `.high`; standalone
[QEMU EHCI](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/hcd-ehci.c)
registers high-speed-only root ports. Main skips a root full-speed device
(`ehci.rs:1174`–`:1182`). Existing EHCI HID tests use devices offering high speed
(`tools/xtask/src/main.rs:19021`); they do not establish usb-net support there.
Concrete sequence: attach unmodified usb-net directly to standalone usb-ehci →
speed mismatch / no enabled EHCI data pipe → no four-byte transfer, hence no
recovery proof. QEMU's EHCI STALL handler does set Halted/USBERRINT, but reaching
it needs a supported topology. Name a reproducible high-speed test device or
explicit test-only QEMU descriptor/device extension preserving the short-post
STALL behavior. An unverified hub/companion arrangement is not evidence that
EHCI handled the transfer. Run the same on/off assertions with controller identity
proven and fix F4c's worker first.

**PASS honest limits, FAIL hardware acceptance plan:** §4 correctly disclaims
device-side halt/toggle proof and valid bulk/HID stall coverage. QEMU
[core](https://github.com/qemu/qemu/blob/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4/hw/usb/core.c#L431)
clears its endpoint halted flag on a new submission; a resumed emulator pipe
cannot establish that the device clear was necessary. Its normal packet path
does not model the USB DATA0/DATA1 handshake needed to validate H2. Source-only
classification tests cannot supply that missing bus evidence.

F7b's concrete acceptance failure: take a working adapter to silicon, observe no
halt during the run, and §4's “if a halt ever happens” yields no evidence at all
for device clear, data toggle, bulk, or either HID pipe. A recovery line alone
also does not prove the first packet was accepted. Add a programmable USB test
device/gadget with a controlled one-shot functional halt on bulk IN, bulk OUT,
keyboard interrupt IN and mouse interrupt IN. On both controllers, require
captured STALL → host recovery plus successful device clear → accepted first
packet and subsequent traffic, pool/ownership conservation, and an identical
feature-off control that remains stopped. Use a bus analyzer or device firmware
trace for both sides' toggle state; test transaction errors separately with a
controlled fault source and confirm preserved partial-transfer progress. Include
a real high-speed hub/FS child for TT and unplug-during-recovery checks. These
are proposed follow-up tests, not tests run by this reviewer.

## 8. FAIL — prior-art section exists, but several licence/date records are wrong

§2 records commits and expressly says GPL/LGPL material was read for principle
only and no code/specification text was copied. Its entries are paraphrased
principles; no copied specification passage was found. Reusing this tree's
`host.rs:251` / `msc.rs:259` helper does not license importing upstream code.
The reviewed commit is docs only. I did not independently verify the seat's claim
about how it fetched every source.

Audit sequence: resolve the recorded revision, read each file's licence header,
then compare the §2 table. At the pinned QEMU commit, `hw/usb/core.c` has an MIT
header, not GPL-2.0-or-later; `hw/usb/hcd-ehci.c` says LGPL 2.1 or later, not GPL
2.0 or later. These are concrete incorrect records, even under a principle-only
policy. Linux `usbnet.c` and `hid-core.c` identify GPL-2.0-or-later, and
`ehci-q.c` uses GPL-2.0+; preserve those qualifiers rather than recording all as
GPL-2.0. Correct H8's upstream behavior claim as described in item 3.

Checked identities and dates against the repositories:

- [Linux commit](https://github.com/torvalds/linux/commit/09a36f3815fa2b8b490d085bd52abe1817fe9b25):
  `09a36f3815fa2b8b490d085bd52abe1817fe9b25`, author and committer date
  2026-12-13 UTC, not §2's 2026-12-12. The xHCI ring and core message file
  headers are GPL-2.0.
- [FreeBSD commit](https://github.com/freebsd/freebsd-src/commit/fc71b89d21ee2ef577faf1854315ed46e490c81a):
  `fc71b89d21ee2ef577faf1854315ed46e490c81a`, 2026-12-13; the inspected xHCI
  file is BSD-2-Clause and its state-based reset sequence supports the note's
  broad account.
- [QEMU commit](https://github.com/qemu/qemu/commit/2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4):
  `2e7e8b7eae85ad523378eefefd03bfa7fbbe92f4`, 2026-05-25; resolved annotated
  `v10.2.3` to this commit. Add that date to §2. Network and HID files are MIT;
  core is MIT; xHCI and EHCI controller files are LGPL-2.1-or-later.

## What I ran and did not run

Ran the requested fetch and dispatch read, read relay 965's queue line, resolved
both reviewed commits, read the note and main's USB/controller/driver/helper
paths directly with numbered lines, and inspected the relevant pinned upstream
source/header and commit/tag metadata over HTTPS. Semantic search health was
unavailable; used direct reads. Reviewed the prior relay's halt-gap evidence as
context, then independently checked the code paths above.

No kernel code changed. No build, host test, QEMU scenario, silicon test,
close-gate, or disk reclaim was run; all scenario results above are proposed
acceptance criteria or source-derived behavior, not observed executions. Only
this RETURN is committed on the requested branch starting at fetched main.

Cleanup: no throwaway checkout/worktree or build output was created; removed nothing and left pre-existing untracked content untouched.

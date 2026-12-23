<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 954 — print-sites follow-up design

Reviewer: atlas. Date: 2026-12-13. **Overall: FAIL; revise before BUILD.**

Reviewed exactly `211118d4338ff3395c29d1888fabdf69b31fa8fc` on
`claude/print-sites-followup`, specifically
`docs/THINK-2026-12-13-print-sites-followup.md` ("note" below). Read relay
921's RETURN on main before the source review. Main references below are
pinned to fetched `6020c71e572f2a6b67477712c6397ddb2c563509`, the base of
this RETURN branch. The admission, HID, ECM, host seam and virtio-accel
files have no diff from the note's stated main base `2e4cf4b6f`.
This is review of a proposed design, not its superseded r1 implementation.

| Check | Verdict |
|---|---|
| 1. Admission drop order, capacity, ordering, exception and loss | FAIL; ordinary-exit drop order and counted capacity PASS |
| 2. Two-CPU ordering contract and consumers | PASS as a proposed contract; sequence allocation needs item 1's repair |
| 3. Completion throttle, visibility, totals and IRQ safety | FAIL; contradictory repeat boundary and incomplete virtio failure classification |
| 4. Recovery test and source finding | FAIL on the emulator claim; injection's limited proof and the HID/ECM recovery finding PASS |
| 5. Off modes, size gate and pitfall consultation | PASS as proposed gates, with no size/equality measurement claimed |

**1. FAIL — normal returns are covered, but fatal loss is unstated and the
existing sequence allocator is not a trace-decision allocator.**

Note A.2, lines 42–65, correctly puts `Traces` before `queues` in the same
scope. On ordinary scope exit the later guard drops first; its actual
unlock is `kernel/src/sync/switch_mutex.rs:302`. The
[Rust drop-scope rule](https://doc.rust-lang.org/reference/destructors.html#drop-scopes)
specifies reverse declaration order. Both `?` exits at
`kernel/src/ai/admission.rs:300` and `:312`, and the explicit successful
return at `:336`, therefore run the recorder destructor after releasing
the guard, provided it has not been moved/forgotten or explicitly dropped
earlier. Non-lexical borrow ending does not itself drop the guard. No event
borrows queue storage, so the proposed `Copy` records can outlive it.

Capacity PASS: retain the first eight; count the ninth as one omitted and
each later event likewise; replay eight detail lines followed by one count
and sequence-range line. Main really produces two events per failed wake
(`admission.rs:320`, `:338`), and one per matching cancellation
(`:375`). Thus four failed wakes then `choose_next(...)?` means eight
details, five means eight plus `2 more`; nine withdrawals mean eight plus
`1 more`; forty mean eight plus `32 more`. The loop must still process all
withdrawals. A.3's quiescent fixture and raw-bit accessor address relay
921's measurement objections: the real bit is at
`kernel/src/sync/switch_mutex.rs:123`; optional owner metadata at `:231`
is not a substitute. Count overflow separately from loss in the output
transport (`kernel/src/log/block_sink.rs:678`).

Two corrections are needed:

- **Fatal loss is not specified.** A.2:52–54 promises every exit replays,
  but nowhere in A or E states a panic/kill loss allowance. Concrete
  schedule: `complete` records eight events, releases `QUEUES`, and takes
  a fatal kernel fault before `Traces::drop`. Both build profiles use
  `panic = "abort"` (`Cargo.toml:187`, `:190`), and the panic handler
  never returns (`kernel/src/panic.rs:28`, `:82`); it does not unwind this
  stack. All eight details and any pending omission summary can disappear.
  Per invocation, the new buffering window contains at most eight detail
  lines plus one summary, but that summary may represent arbitrarily many
  omitted events; do not call this "at most eight events lost." A fatal
  stop may strand more than one invocation. Ordinary force-kill is
  different: the live caller keeps `admission_section` set across
  `complete` (`admission.rs:278`, `:287–288`), protected by
  `kernel/src/sched/scheduler.rs:1651–1652`; syscall survivors exit at the
  boundary (`:1722–1729`). Such a kill does not normally discard this
  recorder. State that distinction and the fatal-loss scope explicitly.
- **`NEXT_SEQ` already serves FIFO submission policy.** A.2:67–80 and
  A.3:127–128 need an explicit trace-only allocation rule. Main allocates
  `Request.submit_seq` before taking `QUEUES` at `admission.rs:127` and
  `:191`; FIFO uses it at `kernel/src/ai/admission_policy.rs:100`.
  Concrete schedule if the existing allocations are retained and A.2
  adds the specified event allocations: submit consumes 1, its trace
  consumes 2; next submit consumes 3, its trace consumes 4. A.3 sees
  `2,4` and fails its gap-free check without any lost trace. Reusing the
  request numbers instead also fails: A takes 1 before locking and pauses;
  B takes 2, locks and decides first; A decides later with 1. In addition,
  `complete` emits new decisions without new submissions. Name a separate
  trace counter, allocate exactly once per event under `QUEUES` at every
  producer, and carry that number across unlock. Preserve the existing
  FIFO counter's policy meaning. This also needs the currently
  post-unlock `submit` and fast `submit_and_park` traces covered
  (`admission.rs:145–155`, `:226–227`), not just the two buffered functions.

Implementation obligation, not a separate failure: **put replay before
the normal-context flush.** A.2:90–93 says keep `complete`'s flush after
the drop, but does not show its scope. Retaining the existing flush at
`admission.rs:335` verbatim would be wrong: a successful wake follows
`drop(queues)`, flushes an empty stage, then returns; only now does the
automatic `Traces::drop` stage the new line. Use an inner result-producing
scope containing recorder and guard, then `flush_pending()` outside it,
so both normal and `?` returns finish replay before flushing. Keep
`cancel_pid` stage-only and do not add a flush to the destructor. Main's
staged writer sets pending at `kernel/src/log/block_sink.rs:694`, and the
flush examines it at `:704`. A later reaper drain may save the line; it
does not establish the caller-side flush ordering.

The retained exception PASSes: among these admission trace sites,
`submit_and_park`'s `DEFERRED` is the only intentionally retained print
under `QUEUES` once the proposed moves are made. It is before the guard is
consumed at `admission.rs:235`, `:241`; the switch releases it on another
stack (`kernel/src/sched/scheduler.rs:2320–2329`). All other direct
admission trace calls are accounted for above. A.2:82–88 correctly admits
unbounded elapsed time: stage-only avoids sink I/O, but UART output still
waits synchronously at `kernel/src/drivers/console/serial.rs:190–194`,
and the mirror follows at `:205`. A stuck THRE can retain `QUEUES`
indefinitely. This is one bounded-count exception, not a time bound; the
completion sites separately retain their device locks as B.2 states.

**2. PASS — per-call wire order and sequence-defined global order are an
acceptable, explicit contract; no existing consumer needs wire order.**

Note A.2:67–80 and A.3:123–130 explicitly allow the A/B/C reversal raised
by relay 921. Main's serialization point is the decision and wake in
`kernel/src/ai/admission.rs:315–326`; moving its print past unlock can
reverse two CPUs' lines. A sequence allocated while that same lock is held
recovers decision order without a new printing lock. With item 1's counter
repair, pausing A after unlock, letting B admit/print C, then resuming A
is the right forced schedule. The implementation should assert that the
pause was reached and the inversion actually occurred, in addition to
uniqueness, increasing per-call sequences and cross-principal causality;
merely tolerating reordered lines is not an execution witness.

Searched tools and the repository's executable/script sources for
`accel-sched:`, `ADMITTED`, `WITHDRAWN`, and `DEFERRED`. No admission-line
parser or line-order consumer was found. The relevant harness occurrences
are commentary at `kernel/src/test_harness.rs:21941` and terminal result
fields at `:21947`, `:22143`, not parsing of decision lines. The actual
formats at `admission.rs:425`, `:434`, `:447` are human diagnostics.
Consumers can sort by `seq`; no current consumer requires UART order.
The proposed xtask sequence checker would be a new consumer and must use
the stated contract. Gap-free assertions apply to a no-overflow,
nonfatal fixture, not to arbitrary production traces with counted omission.

**3. FAIL — the repeat boundary contradicts the examples, and status zero
does not imply a successful accelerator completion.**

Note B.1/B.2 correctly identifies the separate counters and print sites:
`kernel/src/drivers/usb/hid_keyboard.rs:359–362`,
`kernel/src/drivers/usb/hid_mouse.rs:314–317`,
`kernel/src/drivers/usb/cdc_ecm.rs:644–649`, `:677–681`, and
`kernel/src/drivers/accel/virtio_accel.rs:779–790`. Gating only the print
preserves their accounting and repost/recycle behavior, including IRQ
counts at `virtio_accel.rs:781`. "Exact" here retains existing counter
width/overflow semantics; it must not substitute the saturating logging
budget for the completion total.

The intended USB first-code visibility PASSes: xHCI codes really occupy
eight bits (`kernel/src/drivers/usb/xhci_ring_logic.rs:67–69`); a per-site
bitmap covers them. Keyboard, mouse, ECM RX and ECM TX need independent
state. A new STALL remains visible after a transaction-error storm.
The single atomic update whose old repeat value is 8 can uniquely own
suppression; saturation prevents reopening after wrap. Implement the seen
bit claim with an atomic `fetch_or` returning the old bit, too. Fixed
atomic words and the stated `fetch_update` introduce no mutex or allocator
that an interrupt must wait for. This establishes the proposed throttle's
IRQ suitability, not bounded execution time of its CAS retries or printing.
The existing ISR entry is `virtio_accel.rs:391–393`, and it already holds
`DEVICES` and `device.inner` at `:842–844`. B.2:182–188 correctly retains
that slow-print limitation. The suppression format names the site and
`EP_ERRORS`, ECM's `ep_errors`, or `COMPLETIONS`; the two ECM pipes are
distinguished. Those are useful, checkable requirements.

Concrete failures to repair:

- **Eight repeats is not eight total occurrences.** B.2:151–158 allows
  one new-code line plus eight repeat lines, suppression on repeat nine.
  But B.2:160–164 suppresses the ninth total `code=4`, which is only
  repeat eight. For the keyboard/mouse injection `4×8, 6, 4×23`
  (B.3:225), the written algorithm prints new 4, seven repeats, new 6,
  one more 4 repeat, then suppression on the following 4. The expected
  transcript lacks that extra repeated-code line. Pick one rule and
  reconcile the transition, prose, suppression message, all scenario
  counts and E's answer. Under the stated eight-repeat rule, the
  all-4 stream suppresses at total occurrence ten. The simpler mixed
  stream `4×8,6` has nine detail lines and no suppression yet.
- **Classify virtio success using `ok`, not `status == STATUS_OK`.**
  B.2:174–177 uses the latter. Main's `ok` also requires descriptor id 0
  and the expected output length (`virtio_accel.rs:753–758`); otherwise
  dispatch is failed at `:771`. Concrete schedule: twelve valid successes
  exhaust the success budget; then a completion has status 0 and a wrong
  output length. It is a failure to the caller but a suppressed success
  to the note's throttle. Put every `!ok` completion in the failure
  throttle, including status-zero malformed completions, and test that
  case as well as a nonzero status after twelve successes.
- **Limit the first-code promise to the actual represented domain.**
  B.2:147–150 folds all values at least 256 into one bit, while
  B.2:177 calls the accelerator map per-status. Its status is a raw u32
  (`virtio_accel.rs:753`), with unknown values mapped to a real failure
  at `:1219`. Concrete schedule: status 256 first claims "other"; nine
  repetitions consume its repeat/suppression allowance; the first status
  257 is silent. Thus "first occurrence of each code always prints" is
  true for USB, not every accelerator wire status. Explicitly define
  bounded failure classes, including malformed status-zero and unknown
  status, and narrow the promise to those classes, or specify a different
  representation that actually meets the broader promise.

**4. FAIL on the unplug assertion; PASS on the limited recovery proof and
on the finding that HID/ECM halt recovery is absent from these paths.**

Note B.3:207–235 correctly separates rewriting a decoded completion from
changing the controller or device's state. With enough real completions
driving each injected list, followed by an explicit list-empty barrier and
fresh traffic, these tests can prove the throttle preserves the real
error branch, totals, buffer reuse, and subsequent input/RX/TX. They cannot
prove recovery of an actually halted endpoint. Main supports the proposed
traffic: `tools/xtask/src/main.rs:18846–18854` configures ECM/slirp,
`:18895–18898` both HID devices, and `:19351–19353`, `:19411–19413` the
HMP scripts. Injection lists do not generate completions themselves;
drive reports/frames during injection and distinguish the post-injection
keys, mouse events, DHCP exchange and TX. Item 3's corrected line counts
are prerequisites. The claimed missing local accelerator model is Seat J's
environment report, not something this review measured; main pins its
CI QEMU at `Dockerfile:48` and configures that test device at
`tools/xtask/src/main.rs:19053`.

The emulator wording is too strong. B.3:199–205 calls unplugging a source
of real error completions and broadly says the guest cannot request errors.
In the QEMU v10.2.3 source pinned by main, a concrete counter-schedule is:
post a keyboard IN transfer with no key queued (NAK/retry), then issue
`device_del`. `xhci_detach_slot` calls `xhci_ep_nuke_xfers(..., 0)`;
`xhci_ep_nuke_one_xfer` reports only for a nonzero report code. Cancellation
therefore need not yield an error completion to the class driver at all.
The guest's completion/error sites at `hid_keyboard.rs:289`, `:359` are
not exercised merely by observing unplug. See QEMU
[hcd-xhci.c, `xhci_ep_nuke_one_xfer` and `xhci_detach_slot`](https://github.com/qemu/qemu/blob/v10.2.3/hw/usb/hcd-xhci.c#L1118-L1128)
(detach at upstream lines 2257–2275). Say that unplug proves hotplug
handling and may cancel transfers without error events; do not promise an
injected completion or same-device recovery. Narrow "can't" to absence
of a supported HMP fault-injection knob for these normal data pipes:
unsupported requests can return STALL in
[QEMU's HID model](https://github.com/qemu/qemu/blob/v10.2.3/hw/usb/dev-hid.c#L620-L657)
and [network model](https://github.com/qemu/qemu/blob/v10.2.3/hw/usb/dev-network.c#L1167-L1200).
Those paths do not establish fault injection on the original live pipe.

The source finding itself stands, with the ECM TX distinction retained:

- Keyboard and mouse increment/print on error and repost the same report
  slot (`hid_keyboard.rs:359–362`, `hid_mouse.rs:314–317`).
- ECM RX reposts on error (`cdc_ecm.rs:677–681`); TX recycles into
  `tx_free`, so a later new TX must complete (`:647–649`). The shorthand
  "HID and ECM just repost" at B.3:218 should include this already-noted
  TX distinction, not imply a TX repost.
- `kernel/src/drivers/usb/host.rs:258–264` really gates the neutral
  `recover` routine on `usb-storage`. It sequences host endpoint restart
  and device halt clearing (`:251–257`). No HID/ECM caller exists; its
  storage caller is `kernel/src/drivers/usb/msc.rs:272`. The lower xHCI
  helper can also compile for `mt7601u` (`xhci.rs:2149`); do not generalize
  the storage-only claim to every helper. Plain repost only enqueues a
  TRB and rings a doorbell (`xhci.rs:2038–2050`), with no reset, dequeue
  repair or halt-clear operation.

Concrete real-stall sequence: a HID interrupt IN or ECM bulk pipe halts;
the driver consumes the error and reposts/recycles; no halt clear/restart
is issued, so the ordinary doorbell cannot establish recovery. This is a
serious existing availability gap, not a regression introduced by print
throttling. A USB keyboard can stop delivering all further input, leaving
the UI unusable if it is the only input device. A USB network adapter can
lose RX, TX or both, blocking DHCP and ongoing connections; network-based
recovery may then also be unavailable. A replug may re-enumerate the
device, but this design does not prove that fallback. Track real halt
recovery and a controller/device-state test as separate work; do not label
the decode-rewrite scenarios as proof that this gap is closed.

**5. PASS — explicit off behavior, a checkable size/text gate, and corrected
pitfall classifications are present.**

Note D:253–264 names both off modes: original admission behavior/no trace
sequence field and original inline completion prints. These correspond
to main's `kernel/src/ai/admission.rs:299`, `:320`, `:375`, `:425` and
the item 3 completion sites. The on build must cover the extra trace
producer changes from item 1 with the same feature, too. D's byte-identical
image-A `.text` comparison with fixed `NEO_BUILD_ID`, plus reported
on-minus-off size, is an objective proposed gate. Main embeds that input
at `kernel/build.rs:24–40`; its product features/options are selected at
`tools/xtask/src/main.rs:9649–9673`. Preserve all other inputs and save
both linked artifacts. Main's size reader at `:10009–10020` measures
section sizes, so equal sizes alone do not prove equal text bytes. No
numeric size result is available in this documentation commit. Report
static bitmap/counter storage and the eight-event stack cost as well as
text growth when built; there are five error throttles plus the separate
accelerator success budget.

Note C's table exists and now matches the consulted classes:
CP-71's stage-only protection matches `admission.rs:408–413` and
`kernel/src/log/block_sink.rs:647–650`; CP-111's N/A is appropriate for
owned Copy events, rather than last-reference teardown
(`docs/concurrency-pitfalls.md:156`). CP-115 is actually deferred for
completion prints and `DEFERRED`, rather than claimed enforced there
(`:159`). CP-2/3 retain the IF-off slow-work exposure (`:48–49`), with
line counts explicitly distinguished from time bounds. CP-9/11 identify
atomic/order obligations (`:55`, `:57`); their proposed trace-sequence
guard depends on fixing item 1. The discriminators are named and E maps
relay 921's items point by point. E is useful traceability, but does not
resolve the contradictory B.2/B.3 boundary or the newly checked fatal-loss
and virtio classification cases.

Ran: fetch; standing-dispatch/queue and relay-921 RETURN reads; exact note
and commit inspection; main-base source comparison; line-numbered source
reads; repository consumer, recovery-call and counter searches; primary
Rust drop-rule and pinned QEMU source inspection; documentation whitespace,
scope and privacy checks. Semantic search was unavailable; used direct
source reads. Did not build, run QEMU or host tests, measure size/text
hashes or hardware, run a close-gate, or reclaim disk. All scenarios here
are proposed contracts or source-derived schedules, not executions by
this review. Only this RETURN is changed.

Cleanup: no throwaway checkouts/worktrees or build outputs were created; nothing removed.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: the two print-site changes cut from serial phase A (r4)

**Seat:** J. **Date:** 2026-12-13. **Base:** `main` 29661e733 (the admission, USB, accelerator and log files are
unchanged since r1's base 2e4cf4b6f). **Status:** r2 cleared at `d6cfee614`; built on `claude/print-sites-build`.

**r4** pins the after-lock fixture's exact events and says what the host checks don't establish (relay 1022,
`Plans/RETURN-2026-12-23-print-sites-recheck-atlas.md`, items 9c and 12; section A.3).

**r3** changes only the tests, after the build's review (relay 1016,
`Plans/RETURN-2026-12-13-print-sites-build-atlas.md`: FAIL on item 9, controls that did not discriminate). The
product design is r2's. The map is in section G.

**r2** answers relay 954 (`Plans/RETURN-2026-12-13-print-sites-followup-atlas.md`: FAIL on items 1, 3 and 4). The map
is in section F.

**Background:**
- Relay 921 (`Plans/RETURN-2026-12-13-serial-phase-a-janus.md`) failed these two changes in phase A's first note:
  - item 4, admission traces after the queue lock;
  - item 5, the completion throttle.
- Phase A r2 cut them (`docs/THINK-2026-12-13-serial-phase-a.md` §6).
- Their r1 build is on `claude/serial-phase-a-full-b1` (5b295c806), and is superseded by this design wherever the
  two differ.

**This note answers items 4 and 5 point by point.** It also covers the PM's two additions:
- the ninth trace event, counted and said in one line;
- the site name on the suppression line.

**Why these matter at all.** The audit (`Plans/NOTE-2026-12-13-prints-under-locks.md` §4) found two kinds of hot
print:
- `QUEUES` held across a synchronous UART line, once per inference admission;
- per-completion lines printed under a device lock (and, for `virtio_accel`, from the ISR).

Phase B's ring would make each of those a copy. These two changes remove the hold, or bound the frequency, without
waiting for phase B.

## A. Admission traces after `QUEUES` drops (`print-after-lock`)

### A.1 What is printed under the lock today (`ai/admission.rs` on main)

| Site | Lines | Context |
|---|---|---|
| `complete`, `:298-344` | `ADMITTED` for the next principal; plus `WITHDRAWN … admitted principal gone` for each failed wake, looping | normal context |
| `cancel_pid`, `:355-381` | one `WITHDRAWN … process torn down` per withdrawn request | possibly IF=0 (the exception kill) |
| `submit_and_park` `Defer` arm, `:235` | `DEFERRED` | before the park consumes the guard |

`submit` (both arms, `:145-155`) and `submit_and_park`'s `Admit` arm (`:226-227`) already print after their drop.
They still need a trace sequence number taken under the lock (A.2, "Global order"). All of these go through `trace_line`, which is stage-only for the sink
(CP-71) but synchronous on the UART.

### A.2 The design

**Record under the lock, print after it, by scope.** `complete` and `cancel_pid` declare a `Traces` value **before**
taking the guard:

```rust
let mut traces = Traces::new();   // declared first, dropped last
let mut queues = QUEUES.lock();
...
```

`Traces` prints its events in its `Drop`.
- Rust drops locals in reverse declaration order, so **on every exit that returns, `queues` drops first and the
  events print after.** That covers a normal return, the `choose_next(...)?` early `None` at `:312` (relay 921's
  lost-replay case) and an early `return`. No returning path can skip the replay, and none can print under the
  lock. The guard is never moved, forgotten or dropped early inside the scope (the build keeps `complete`'s explicit
  `drop(queues)` out of it; see "Flush order" below).
- The `Drop` only formats and prints `Copy` values. No last reference to anything is dropped there, so CP-111 is
  N/A.

**Fixed capacity, counted overflow (the PM's ninth event).**
- `Traces` holds 8 events in a stack array.
- **The ninth event and every later one** is not stored; `omitted` counts it and `last_seq` records its sequence
  number.
- The first 8 are never overwritten.
- After the eight lines, `Drop` prints one line: `accel-sched: 1 more trace event omitted (seq 1042..1042)`, or
  `N more … (seq a..b)`.
- **Cancellation and admission are never affected:** only the printing is bounded. The loop still processes every
  withdrawal and every failed wake.
- **Omission is not transport loss.** The `omitted` count is this recorder's; a line the sink then drops is counted
  by the sink's own overflow (`log/block_sink.rs:678`). The two are reported separately.

**Loss on a fatal stop (relay 954 item 1).** The recorder adds a window in which events exist only on the stack:
from each record until `Drop` prints them.
- **A fatal stop in that window loses them.** Both profiles build with `panic = "abort"` (`Cargo.toml:187`, `:190`)
  and the panic handler never returns (`panic.rs:28`, `:82`), so nothing unwinds this stack and `Drop` never runs.
- **What is lost, per stranded invocation:** up to eight detail lines **and** the omission summary. The summary can
  stand for any number of omitted events, so the loss is **not** "at most eight events": it is every event that
  invocation recorded.
- **More than one invocation can be stranded:** each CPU inside its own window at the fatal stop loses its own.
- **What is not lost:** admission state. The decisions were made and published under `QUEUES` before the window;
  only their diagnostic lines go.
- **Today's code loses less there:** it prints each line before the next decision, so a fault loses at most the
  line being printed. This is the stated cost of moving the prints out of the lock.
- **An ordinary force-kill does not strand the recorder.** The caller keeps `admission_section` set across
  `complete` (`admission.rs:278`, `:287-288`), the scheduler defers the kill while it is set
  (`sched/scheduler.rs:1651-1652`), and a syscall survivor exits only at the boundary (`:1722-1729`). So `complete`
  returns, `Drop` prints, and then the kill takes effect.

**Global order (relay 921's A/B/C case).** Each event takes a sequence number from a **new, trace-only counter,
`TRACE_SEQ`**, **while `QUEUES` is held**, and every trace line prints it: `accel-sched: seq=1042 infer
principal=PID9 …`.
- **`NEXT_SEQ` (`admission.rs:110`) keeps its meaning:** it is the FIFO submission order
  (`Request.submit_seq`, taken before the lock at `:127` and `:191`, used by `admission_policy.rs:100`). Sharing it
  would put gaps in the trace sequence (submit takes 1, its trace 2, the next submit 3), and reusing the request's
  number would not be decision order (A takes 1 and pauses before locking; B takes 2 and decides first).
- **`TRACE_SEQ` is allocated exactly once per trace event, under `QUEUES`, at every producer:** `complete`'s
  `ADMITTED` and `WITHDRAWN` events, `cancel_pid`'s withdrawals, `DEFERRED`, and the two post-unlock producers
  (`submit`'s two arms and `submit_and_park`'s `Admit` arm), which take their number before their `drop(queues)` and
  carry it across the unlock to their existing print.
- The sequence is the order of the decisions, because they're all made under `QUEUES`.
- **The wire order of the lines can differ from it:**
  1. A records B's `ADMITTED` as seq 1042, drops the lock and pauses.
  2. B completes on another CPU, admits C (seq 1043) and prints first.
  3. A then prints 1042.
- **This is the stated contract:** per-call order is preserved on the wire, and global order is the seq field.
- **Who reads the order?** Nothing in the repository parses the order of `accel-sched:` lines:
  - `tools/xtask` has no matcher on them (checked: `grep -rn "accel-sched\|ADMITTED\|WITHDRAWN\|DEFERRED" tools/`
    finds none);
  - `test_harness.rs:21941` only mentions them in a comment.
  - They are human-read evidence, and the note says so. A reader orders them by `seq`.
- `DEFERRED` takes a seq too, so all admission traces share one order.

**`DEFERRED` stays under the lock (accepted, with its limit).**
- It is printed before the park, which consumes the guard (`admission.rs:241`, `sched/scheduler.rs:2320-2329`).
  Printing after the return would be after the wake.
- One line per deferral. Stage-only for the sink.
- **Its elapsed time is not bounded:** the synchronous UART write at `serial.rs:190-194`, and the mirror draw, run
  with `QUEUES` held. A UART that stops asserting THRE holds `QUEUES` until it does. That is stated, not fixed
  here. Phase B's ring makes it a bounded copy, and phase B's per-byte cap bounds even the synchronous path.

**Flush order (relay 954's obligation).** Today `complete` flushes right after `drop(queues)` (`admission.rs:335`).
Kept verbatim, that flush would run before `Drop` stages the lines, and so would flush nothing. Instead:

```rust
pub fn complete(device: Device, principal: ProcessId) -> Option<...> {
    let result = (|| {
        let mut traces = Traces::new();   // dropped after `queues`
        let mut queues = QUEUES.lock();
        ...                               // `?` and `return` stay inside
    })();                                 // both drop here: unlock, then replay
    crate::log::flush_pending();          // normal context; the lines are staged
    result
}
```

- Both normal and `?` exits finish the replay before the flush.
- **`cancel_pid` (possibly IF=0) stays stage-only:** no flush is added to it, and none to `Drop`. A later
  normal-context flush, or the reaper's drain, carries its lines.

### A.3 Tests

**A test-only raw-bit accessor (relay 921).** `SwitchMutex::locked_for_test()` returns the raw `lock` bit
(`sync/switch_mutex.rs:122-124`), `#[cfg(feature = "neo-test-admission-traces")]`. It doesn't use the optional
owner record. `trace_line` counts the lines printed while that bit is set.

**`admission_traces_after_lock`** runs at SMP=1, with a quiescent fixture:
- a private device id (`Accel(7)`);
- no user process yet;
- no other kernel thread using admission;
- so nobody else can hold `QUEUES`, and a set bit means this thread holds it.

**The legs:**

| Leg | Setup | Expect |
|---|---|---|
| exits | P1 admitted, P2 deferred; `complete(P1)` admits P2 | `ADMITTED` printed after unlock |
| failed wakes | four pending principals whose threads are gone, so each wake fails; with `CANCEL_ON` this exercises `:338` twice per principal | 8 events recorded, then `choose_next` returns `None` through `?`. All eight lines print, plus none omitted. A fifth principal makes it 10 events: 8 lines plus `2 more … (seq a..b)` |
| ninth event | exactly 9 withdrawals in one `cancel_pid` | 8 lines plus `1 more trace event omitted (seq x..x)` |
| many | 40 withdrawals | 8 lines plus `32 more …` |

**Pass:**
- the under-lock count is 0;
- every expected `seq` appears once;
- the transcript is in strictly increasing number order, events and omission lines alike (one CPU, so wire order
  is decision order). A replay printed out of order fails, though every number still appears once (r3);
- each omission line lies inside one leg's range, and inside the leg's withdrawal range where it names one; every
  event in a withdrawal range is a `WITHDRAWN` (r3);
- the omission lines are exactly `2`, `1` and `32`.

The host check has a rejecting test for each (r3, `admission_after_lock_rejects_reversed_replay`): the first
failed-wake pair printed as seq 6 then 5, an omission outside every leg, and an `ADMITTED` inside a withdrawal
range.

**Exact events (r4, relay 1022 item 9c).** The fixture's decisions are fixed, so the host check pins every
number's event kind and principal (`after_lock_expected_events` in xtask, written from `run_admission_traces`'s
own PIDs) and the legs' total length. The same test rejects the reviewer's two inputs: seq 5's failed-wake
admission of PID911 with another principal, or as a withdrawal. Both passed the r3 checker.

**What the host checks don't establish.** None of them shows that nothing prints while a lock is held. They read
transcripts and replay injection lists; they don't read the source. A bare `serial_println!` added right after
`QUEUES.lock()` in `complete` passes every host test (relay 1022 item 12). The guest fixture's raw-lock-bit count
covers only trace events, not a bare print. A source scan for this is backlog B-29, not part of this build.

**Control** (`-control`: print at record time, under the lock): it must FAIL with an under-lock count above 0.

**`admission_traces_seq`** runs at SMP=2. Two kernel threads loop 200 times through submit → complete chains on one
device, so A admits B, and B admits C, with a test hook that pauses A after its drop and before its `Drop` prints.

**Host-side check** (xtask parses the seqs):
- every seq appears exactly once;
- the set has no gaps over the run. This holds only because the fixture is nonfatal and never overflows a
  recorder (at most two events per call); it is not a property of arbitrary production traces, where omission is
  counted;
- for every "X admitted Y" line, Y's later events have larger seqs.
- The wire order is allowed to differ. **That is the contract this test pins.**
- **The inversion must actually happen** (relay 954 item 2): the hook counts the times it paused A after unlock
  while B printed a larger seq, and the kernel prints that count. The test requires it above 0, so a run that only
  tolerated reordering without producing any fails.

## B. The completion throttle (`print-throttle`)

### B.1 What prints per completion today

| Site | Line | Lock | Counter |
|---|---|---|---|
| `hid_keyboard.rs:360` | `hid-keyboard: interrupt completion code=N` | the device `Inner` | `EP_ERRORS` (`:359`) |
| `hid_mouse.rs:315` | `hid-mouse: interrupt completion code=N` | `Inner` | `EP_ERRORS` (`:314`) |
| `cdc_ecm.rs:645` | `cdc-ecm: bulk-out completion code=N (E5)` | `Inner` | `stats.ep_errors` (`:644`) |
| `cdc_ecm.rs:678` | `cdc-ecm: bulk-in completion code=N (E5)` | `Inner` | `stats.ep_errors` (`:677`) |
| `virtio_accel.rs:784` | `virtio-accel: completion … status=S …`, **success or failure** | `DEVICES` and `device.inner`, from the ISR | `COMPLETIONS` (`:779`) |

### B.2 The design: per-code visibility (relay 921's hidden STALL)

**Per site, a throttle with two parts:**
1. **A seen-class bitmap.** For the USB sites a class is the xHCI completion code itself: 256 bits, since the codes
   are 8-bit (`usb/xhci_ring_logic.rs:67-69`). The accelerator's classes are defined below.
   - **The first occurrence of each class always prints,** however many lines the site has printed.
   - The claim is one `fetch_or` of the class's bit: the caller that sees the old bit clear owns the "new" line.
2. **A repeat budget, counted in repeats only** (first occurrences don't use it):
   - repeats 1 to 8 (all classes together) print;
   - repeat 9 prints one suppression line instead;
   - later repeats are silent.
   - The counter saturates at its silent state (`fetch_update` with `saturating_add`), so a storm that runs past
     `u32::MAX` doesn't reopen the budget.
   - The suppression line is printed by exactly one caller: the single `fetch_update` that moves the counter from
     8 to 9.

**Relay 921's case under this design** (one `code=4` storm, then a STALL):
1. The first `code=4`: printed as new.
2. `code=4` occurrences 2 to 9 are repeats 1 to 8: printed.
3. Occurrence 10 is repeat 9: the suppression line. Occurrences 11 onward: silent.
4. A first STALL (`code=6`): **printed**, because it's new, whatever the repeat budget.
5. Later STALLs: silent repeats.

So a single-code storm prints nine detail lines, then the suppression line on its tenth occurrence.

**The suppression line names the site and what still prints** (the PM's addition):

```
hid-keyboard: completion errors: repeats throttled after 8; a new code still prints; EP_ERRORS keeps the total
```

- **The ECM site has two throttles:** `cdc-ecm: bulk-out …` and `cdc-ecm: bulk-in …`. The two pipes can't be
  confused.
- **`virtio_accel`:** success and failure are separated **by the driver's own `ok`** (`virtio_accel.rs:753-758`:
  descriptor id 0, `STATUS_OK`, and the expected output length), never by `status == STATUS_OK` alone.
  - **Success lines** (`ok`): 8, then `virtio-accel: completions: repeats throttled after 8; failures still print;
    COMPLETIONS keeps the total`. Success has no new-class rule: it is one class with a budget of 8.
  - **Failure lines** (every `!ok` completion): their own class bitmap and repeat budget, so successes never hide a
    failure. The status is a raw `u32` (`:753`), so the failure classes are a **bounded set**, not one per value:
    - one class per known failure status: `STATUS_UNSUPPORTED_OP`, `STATUS_UNSUPPORTED_DTYPE`,
      `STATUS_SHAPE_MISMATCH`, `STATUS_BAD_REQUEST`, `STATUS_INTERNAL` (the values `status_to_error` names,
      `:1215-1221`);
    - **`malformed`:** status `STATUS_OK` but a wrong descriptor id or output length (a failure to the caller,
      `:771`);
    - **`unknown`:** any other status value.
  - **The promise is narrowed to those classes.** The first known status, the first malformed completion and the
    first unknown status each print. A second, different unknown status (257 after 256) is a repeat of `unknown`,
    and may be silent; every failure line prints the raw status, and `COMPLETIONS` keeps the total.
- **Totals keep their existing semantics.** `EP_ERRORS`, `ep_errors` and `COMPLETIONS` are incremented exactly as
  today, with their current width and overflow behaviour. The throttle's saturating counter is the logging budget
  only.

**Only the print is gated.** The counter increment, the repost or recycle, and the completion handling run as
today, unconditionally.

**What is still printed under the lock: first occurrences and up to 8 repeats, from the ISR for `virtio_accel`.**
- **CP-115:** this is not copy-then-print. It reduces frequency, not hold time.
- Each printed line still costs about 21 ms at 38400 baud with the device lock held (relay 921's point).
- **Accepted and deferred to phase B,** whose ring makes each a copy. The bound is per site:
  - distinct codes + 8 + 1 lines in a boot;
  - for `virtio_accel`: 8 + 1 successes, plus failure classes (at most 7) + 8 + 1.
- **That is a count bound, not a time bound.** The throttle's atomics take no lock an interrupt waits for, but its
  `fetch_update` can retry, and each printed line still waits on the UART.
- **Discriminator:** the scenarios count lines per site against that bound.

### B.3 The device-recovery test: what QEMU can and can't inject

**What QEMU can do:**
- **Real traffic:**
  - HMP `sendkey` (a keyboard report);
  - HMP `mouse_move` (a mouse report);
  - slirp's DHCP replies to the guest's DHCP request (ECM RX);
  - the guest's own transmit (ECM TX).
  The existing `usb_hotplug`, `hid_contention` and `usb_ethernet` scenarios already drive these.
- **Unplug:** HMP `device_del` proves hotplug handling. It is **not** a source of error completions: per relay 954's
  reading of the QEMU v10.2.3 source main pins, detaching a slot cancels its transfers and reports an event only
  for a nonzero report code, so a pending keyboard IN transfer can be cancelled with no error event reaching the
  class driver. Nothing here relies on unplug for errors.

**What QEMU doesn't offer:** a supported HMP fault-injection knob for these devices' normal data pipes. Its HID
and network models can return STALL to requests they don't support, but that is a control-request path; it gives no
way to fail the live interrupt-IN or bulk pipes on request and carry on. The decode injection below is used for
that reason.

**So the test injects at the decode, in the guest.** `neo-test-inject-completion-codes` holds a per-site list of
codes. The completion handler rewrites the next code it decodes at that site to the next listed code, through a
one-line hook on `event.code`. It then runs the real branch that code selects. After the list is used up, codes
pass through untouched.
- **The list doesn't make completions; real traffic does.** Each leg drives reports or frames during injection
  until the kernel reports the list empty (a printed barrier), and only then sends the fresh traffic whose
  delivery is the recovery check. Events before the barrier and after it are counted separately.

**What this does and doesn't model:**
- **It does:** the driver's own error branch, its counter, the print and throttle, and the repost or recycle.
- **It doesn't:** device-side state. A real STALL halts the endpoint until `CLEAR_FEATURE(ENDPOINT_HALT)`.
  Rewriting a code leaves the endpoint running.
- **What this test can't settle, now confirmed from source:** the HID and ECM drivers do not recover a real halted
  endpoint.
  - `usb/host.rs:258-264` compiles the neutral `recover` (host endpoint restart, then halt clear, `:251-257`) for
    `usb-storage` only; its one caller is `msc.rs:272`. (The lower xHCI helper also builds for `mt7601u`,
    `xhci.rs:2149`; the storage-only claim is about `recover`.)
  - On error, the keyboard and mouse repost the same report slot, ECM RX reposts, and ECM TX recycles the buffer to
    `tx_free`. A plain repost only enqueues a TRB and rings the doorbell (`xhci.rs:2038-2050`).
  - So a real halt on one of these pipes is not recovered: a USB keyboard can stop delivering input, and a USB
    network adapter can lose RX or TX. This is an existing gap, not one the throttle adds. **The PM has placed it
    with Seat K as its own item.** The scenarios below do not test it, and their passing says nothing about it.

**The recovery legs** (each injection list mixes codes):

| Scenario | Injected | Then (real traffic) | Expect |
|---|---|---|---|
| `hid_keyboard_completion_errors` | `4×10, 6, 4×21` (32 errors) | after the barrier, HMP `sendkey` of 5 keys | `EP_ERRORS` +32; lines: `code=4` new, 8 repeats, the suppression line, `code=6` new, nothing more (11 lines); **then all 5 key events delivered** |
| `hid_mouse_completion_errors` | the same | after the barrier, 5 `mouse_move -100 -100`, each sent only after the kernel names the one before | the same 11 lines; **5 pointer events delivered, each observed on its own** (QEMU merges relative moves queued before a poll, so the moves are sent one at a time) |
| `cdc_completion_errors_rx` | `4×8, 6, 4×7` on bulk-in | after the barrier, the DHCP exchange | `ep_errors` +16; lines: `code=4` new, 7 repeats, `code=6` new, 1 repeat, the suppression line (11 lines); **a lease obtained afterwards (DORA completes)** |
| `cdc_completion_errors_tx` | `4×12, 6` on bulk-out (r3) | after the barrier, the guest sends its DHCP request again | `ep_errors` +13; lines: `code=4` new, 8 repeats, the suppression line, two silent, `code=6` new (11 lines); **a later TX completes**. Bulk-out recycles the buffer to `tx_free` (`cdc_ecm.rs:647-649`), not a repost, so recovery means a new transmit succeeds |

The deltas of every counter are taken from before injection to after recovery.

**The lists** live in one file, `kernel/src/test_completion_lists.rs`, which the kernel's decode hook and xtask's
host replay both include (r3).

**Controls:**
- `-control`: every line prints. It must fail the line-count check. Every list holds more repeats than the
  budget, so the control prints lines the throttle drops and no suppression line.
- A leg with the throttle on but the new-code rule off must fail on the `code=6` line. That proves the visibility
  rule is what makes it print. In every leg the new code comes at or after the budget's end with the rule off (TX
  by r3's longer list; RX because with the rule off the first `code=4` takes a repeat too), so it prints nothing.
- **Host replay (r3).** xtask replays each leg's list through the kernel's own throttle (`serial_logic.rs`), in
  the product build and both controls, and asserts the leg's line check accepts the first and rejects both
  controls, and that the new-class line is present only with the rule on (`completion_controls` tests). That is
  the proof for the accelerator legs too, which run only in CI.

**`virtio_accel`:** `virtio_accel_completion_lines`, in the existing `virtio_accel_*` device setup, injects at the
same decode point (the status word and output length), one leg each:

Each leg first spends the failure budget on another class (r3): status 1 (`STATUS_UNSUPPORTED_OP`) ten times
(new, 8 repeats, the failure suppression line). Only then the leg's own class, which therefore prints only by the
new-class rule. (In r2 each leg started with a fresh failure budget and injected one or two failures, so the
rule-off control printed the same lines.)

| Leg | Injected after 12 successes and 10 × status 1 | Expect |
|---|---|---|
| nonzero status | `STATUS_SHAPE_MISMATCH` | 8 success lines, the success suppression line, 9 status-1 lines, the failure suppression line, then the status-4 line |
| malformed | status `STATUS_OK` with a wrong output length | the same, with the last failure printed as `malformed`; the caller sees `Failed` |
| unknown | status 256, then status 257 | 256 prints as the first `unknown`; 257 shares the class, is a repeat past the budget, and prints nothing |

- `COMPLETIONS` +23 or +24 per leg, exactly; the first 12 dispatches `Complete`, every later one `Failed`.
- **Where it runs:** CI's QEMU (pinned at `Dockerfile:48`) has the test device (`tools/xtask/src/main.rs:19053`). My
  sandbox's QEMU doesn't, so I can't run it locally; that is my environment, not a project limit.

## C. Pitfall consultation (`docs/concurrency-pitfalls.md`)

| CP | Trap | This design | Discriminator |
|---|---|---|---|
| CP-71 | Waiting on `SINK` at IF=0 | **Guarded:** traces stay stage-only; no flush from `Drop` (`cancel_pid` at IF=0) | existing `admission_park_kill_sink_held` |
| CP-111 | Last-reference destruction doing blocking work | **N/A:** `Traces` holds `Copy` events, and its `Drop` destroys no shared object | review |
| CP-115 | Lock held for slow work, copy-then-print | **Guarded for admission** (`complete`, `cancel_pid` print after the drop). **Not for the throttled sites:** the first occurrences and up to 8 repeats still print under the device lock (and from the ISR for `virtio_accel`). That is accepted until phase B, with the per-site line bound as discriminator. **Not for `DEFERRED`**, stated | `admission_traces_after_lock`; the per-site line counts |
| CP-2 / CP-3 | IF-off spin awaiting service | **Retained** where printing still happens under a lock at IF=0 (`DEFERRED`; `virtio_accel`'s ISR lines). It is bounded in count, not in time, until phase B's cap | the line bounds |
| CP-9 / CP-11 | Ordering | **Guarded:** a trace-only `TRACE_SEQ` taken under `QUEUES` at every producer (relaxed `fetch_add` under the lock suffices for uniqueness; the lock gives the order); `NEXT_SEQ` keeps its FIFO meaning | `admission_traces_seq`, which also requires an observed inversion |

## D. Kill-switches and size

| Feature | Off |
|---|---|
| `print-after-lock` | today's code: a cfg split keeping `complete` and `cancel_pid` verbatim, and no seq field |
| `print-throttle` | today's code: each site's original inline print |

**The text gate is phase A's:** the off build's image A `.text` must be byte-identical to main's under a fixed
`NEO_BUILD_ID`, compared by hash of the saved ELFs (equal sizes alone don't prove equal bytes). The on-minus-off
size is reported. `print-after-lock` on also covers the new `TRACE_SEQ` producers in `submit` and
`submit_and_park`.

**Reported with the build:** text growth; static storage (five error throttles of a 256-bit map plus a counter, the
accelerator's success budget and its failure map); and the recorder's stack cost (8 `Copy` events plus its counts,
on `complete`'s and `cancel_pid`'s frames).

**Seq changes the line format.** With `print-after-lock` on, the trace lines gain `seq=N`. No consumer parses them,
as checked in A.2.

## E. Relay 921, items 4 and 5, point by point

| Relay 921 point | Answer |
|---|---|
| 4: `Copy` events, local order | A.2. Kept |
| 4: the ninth event: keep the first 8, count, say it in one line; 8/9/many tests | A.2, "Fixed capacity" (with seq range); A.3 legs "ninth event", "many", "failed wakes" |
| 4: two events per failed wake; multiple withdrawals | A.3 "failed wakes" (8 then 10 events) and "many" |
| 4: global order reversed across CPUs | A.2, "Global order": seq taken under `QUEUES`, per-call wire order; no consumer parses the order (checked); `admission_traces_seq` |
| 4: every exit replays, including `choose_next(...)?` | A.2: `Traces` declared before the guard and printed in `Drop`, so every exit prints after unlock; the "failed wakes" leg ends through `?` |
| 4: `DEFERRED` exception and its unbounded elapsed time | A.2, kept under the lock; elapsed time stated as unbounded on a stuck UART until phase B |
| 4: SMP=1 alone isn't quiescent; `SwitchMutex` has no `is_locked` | A.3: quiescent fixture (private device, before user processes, no other admission thread); a test-only raw-bit accessor |
| 5: counters already separate; gate only the print | B.2, last bullet |
| 5: exactly one suppression line; saturation | B.2: a single `fetch_update` winner; saturating counter |
| 5: a new code hidden by a lifetime budget | B.2: seen-code bitmap; first occurrence of each code always prints |
| 5: `virtio_accel` success vs failure | B.2: separate success and failure throttles |
| 5: device recovery, not same-site counters; ECM TX recycles rather than reposts | B.3: injection at decode, real traffic after; ECM TX recovery is a later TX completing; what QEMU can't inject, and that real STALL recovery is untested |
| 5: mixed-code and failed-accelerator cases | B.3: `4×8, 6, …` lists; `virtio_accel_completion_lines` |
| 5 (PM): site name on the suppression line | B.2: every suppression line starts with the site, and names the counter |
| 7 (for these two): CP-111 misapplied, CP-115 not enforced | C |

## F. Relay 954, item by item

| Item | Finding | Answer |
|---|---|---|
| 1 | fatal loss unstated; "at most eight events" is wrong because the summary stands for any number | A.2, "Loss on a fatal stop": every event a stranded invocation recorded is lost, possibly several invocations; admission state isn't; ordinary force-kill is deferred by `admission_section` and doesn't strand it |
| 1 | `NEXT_SEQ` is the FIFO counter; sharing or reusing it breaks the gap-free check or decision order | A.2, "Global order": a separate `TRACE_SEQ`, once per event, under `QUEUES`, at every producer including `submit`'s two arms and `submit_and_park`'s `Admit` arm |
| 1 (obligation) | the existing flush would run before `Drop` stages the lines | A.2, "Flush order": an inner scope holds the recorder and guard; `flush_pending()` runs after it; `cancel_pid` and `Drop` stay stage-only |
| 1 | omission counted apart from the sink's own overflow | A.2, "Fixed capacity" |
| 2 (obligation) | assert the pause was reached and the inversion occurred; gap-free only for a nonfatal, non-overflowing fixture | A.3, `admission_traces_seq` |
| 3 | eight repeats vs the ninth total occurrence contradicted the examples | B.2: the budget counts repeats only; a one-code storm prints 9 detail lines and suppresses on its 10th occurrence; every scenario count in B.3 recomputed |
| 3 | seen-bit claim | B.2: one `fetch_or`; the caller that saw the bit clear prints "new" |
| 3 | virtio success must be `ok`, not `status == STATUS_OK` | B.2: classified by `ok`; every `!ok` is a failure, including status-zero malformed completions; B.3 legs for both |
| 3 | "first occurrence of each code" is untrue for a raw `u32` status | B.2: bounded failure classes (five known statuses, `malformed`, `unknown`), and the promise narrowed to them; the 256-then-257 leg pins it |
| 3 | totals keep their existing width and overflow | B.2, last bullet |
| 4 | unplug doesn't yield error completions; "can't" too strong | B.3: unplug proves hotplug only; narrowed to "no supported fault-injection knob for the normal data pipes"; control-request STALLs noted |
| 4 | injection needs real completions, a barrier and fresh traffic | B.3: driven during injection, a printed list-empty barrier, then counted fresh traffic |
| 4 | HID/ECM halt recovery absent; ECM TX recycles | B.3: stated from source; with Seat K as its own item; the scenarios don't test it |
| 4 | the missing accelerator device is my environment | B.3: CI's pinned QEMU has it |
| 5 | report storage and stack cost; compare bytes, not sizes | D |

## G. Relay 1016 (the build's review), item 9

| Finding | Answer (r3) |
|---|---|
| TX every-line control printed the throttle's nine lines | B.3: TX injects `4×12, 6`, past the suppression; both controls fail its check |
| the accelerator rule-off controls printed the normal lines | B.3: each leg spends the failure budget on status 1 first; the leg's class prints only by the rule |
| the admission checker accepted a reversed replay | A.3: strictly increasing order, omissions inside legs and withdrawal ranges, `WITHDRAWN` inside those ranges; rejecting tests |
| the mouse leg checked one event, not five | B.3: five moves, each sent after the kernel reports the one before, each observed on its own |
| each control shown failing against its mutation | B.3, the host replay for all seven legs; the guest runs in the build's RETURN |


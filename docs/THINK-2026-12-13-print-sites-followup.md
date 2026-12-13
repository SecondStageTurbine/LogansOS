<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: the two print-site changes cut from serial phase A

**Seat:** J. **Date:** 2026-12-13. **Base:** `main` 2e4cf4b6f. **Status:** design, for review. No build until it is
reviewed.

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

`submit` already prints after its drop. All of these go through `trace_line`, which is stage-only for the sink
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
- Rust drops locals in reverse declaration order, so **on every exit, `queues` drops first and the events print
  after.** That covers a normal return, the `choose_next(...)?` early `None` at `:312` (relay 921's lost-replay
  case) and an early `return`. No exit path can skip the replay, and none can print under the lock.
- The `Drop` only formats and prints `Copy` values. No last reference to anything is dropped there, so CP-111 is
  N/A.

**Fixed capacity, counted overflow (the PM's ninth event).**
- `Traces` holds 8 events in a stack array.
- **The ninth event and every later one** is not stored; `omitted` counts it and `last_seq` records its sequence
  number.
- The first 8 are never overwritten.
- After the eight lines, `Drop` prints one line: `accel-sched: 1 more trace event omitted (seq 1042..1042)`, or
  `N more … (seq a..b)`.
- **Cancellation and admission are never affected:** only the printing is bounded.

**Global order (relay 921's A/B/C case).** Each event takes a sequence number from `NEXT_SEQ` (`admission.rs:110`)
**while `QUEUES` is held**, and every trace line prints it: `accel-sched: seq=1042 infer principal=PID9 …`.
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

**`cancel_pid` at IF=0.**
- `Drop` prints through the same stage-only `trace_line`.
- **No `log::flush_pending` from `Drop`:** `complete`'s caller-side flush after its drop is kept explicitly in
  `complete`, which runs in normal context.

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
- the printed seqs within each call are increasing.

**Control** (`-control`: print at record time, under the lock): it must FAIL with an under-lock count above 0.

**`admission_traces_seq`** runs at SMP=2. Two kernel threads loop 200 times through submit → complete chains on one
device, so A admits B, and B admits C, with a test hook that pauses A after its drop and before its `Drop` prints.

**Host-side check** (xtask parses the seqs):
- every seq appears exactly once;
- the set has no gaps over the run;
- for every "X admitted Y" line, Y's later events have larger seqs.
- The wire order is allowed to differ. **That is the contract this test pins.**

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
1. **A seen-code bitmap:** 256 bits (xHCI completion codes are 8-bit, `usb/host.rs`), plus one "other" bit for any
   value ≥ 256.
   - **The first occurrence of each code always prints,** however many lines the site has printed.
   - A site prints at most 257 first-occurrence lines in its lifetime.
2. **A repeat budget:**
   - repeats of already-seen codes print the first 8 (all codes together);
   - the ninth repeat prints one suppression line;
   - later repeats are silent.
   - The counter saturates at its silent state (`fetch_update` with `saturating_add`), so a storm that runs past
     `u32::MAX` doesn't reopen the budget.
   - The suppression line is printed by exactly one caller: the single `fetch_update` that moves the counter from
     8 to 9.

**Relay 921's case under this design:**
1. Eight `code=4` errors: the first prints as new, then seven repeats print.
2. The ninth `code=4` error: the suppression line.
3. A first STALL (`code=6`): **prints**, because it's new.
4. Later STALLs: silent repeats.

**The suppression line names the site and what still prints** (the PM's addition):

```
hid-keyboard: completion errors: repeats throttled after 8; a new code still prints; EP_ERRORS keeps the total
```

- **The ECM site has two throttles:** `cdc-ecm: bulk-out …` and `cdc-ecm: bulk-in …`. The two pipes can't be
  confused.
- **`virtio_accel`:** success and failure are separated.
  - **Success lines** (`status == STATUS_OK`): 8, then `virtio-accel: completions: repeats throttled after 8;
    failures still print; COMPLETIONS keeps the total`.
  - **Failure lines:** their own per-status bitmap and budget, so eight successes never hide the first failure.

**Only the print is gated.** The counter increment, the repost or recycle, and the completion handling run as
today, unconditionally.

**What is still printed under the lock: first occurrences and up to 8 repeats, from the ISR for `virtio_accel`.**
- **CP-115:** this is not copy-then-print. It reduces frequency, not hold time.
- Each printed line still costs about 21 ms at 38400 baud with the device lock held (relay 921's point).
- **Accepted and deferred to phase B,** whose ring makes each a copy. The bound is per site:
  - distinct codes + 8 + 1 lines in a boot;
  - for `virtio_accel`: 8 + 1 successes, plus failure codes + 8 + 1.
- **Discriminator:** the scenarios count lines per site against that bound.

### B.3 The device-recovery test: what QEMU can and can't inject

**What QEMU can do:**
- **Real traffic:**
  - HMP `sendkey` (a keyboard report);
  - HMP `mouse_move` (a mouse report);
  - slirp's DHCP replies to the guest's DHCP request (ECM RX);
  - the guest's own transmit (ECM TX).
  The existing `usb_hotplug`, `hid_contention` and `usb_ethernet` scenarios already drive these.
- **Real error completions only from unplugging:** HMP `device_del` of a USB device mid-transfer makes the xHCI end
  its outstanding transfers. But then the device is gone, so that tests unplug handling, not recovery of the same
  device.

**What QEMU can't do:** make a live `usb-kbd`, `usb-mouse` or `usb-net` return an error completion (transaction
error, STALL, babble) and carry on. Its device models don't fail transfers on request, and the guest can't ask
them to.

**So the test injects at the decode, in the guest.** `neo-test-inject-completion-codes` holds a per-site list of
codes. The completion handler rewrites the next code it decodes at that site to the next listed code, through a
one-line hook on `event.code`. It then runs the real branch that code selects. After the list is used up, codes
pass through untouched.

**What this does and doesn't model:**
- **It does:** the driver's own error branch, its counter, the print and throttle, and the repost or recycle.
- **It doesn't:** device-side state. A real STALL halts the endpoint until `CLEAR_FEATURE(ENDPOINT_HALT)`.
  Rewriting a code leaves the endpoint running.
- **An open question this test can't settle:** do the HID and ECM drivers recover a real halted endpoint?
  - `usb/host.rs:251-262`'s `recover` is compiled for `usb-storage` only.
  - The HID and ECM error branches just repost.
  - The PM should know that real STALL recovery on these devices is untested **and may not be implemented**.

**The recovery legs** (each injection list mixes codes):

| Scenario | Injected | Then (real traffic) | Expect |
|---|---|---|---|
| `hid_keyboard_completion_errors` | `4×8, 6, 4×23` (32 errors) | HMP `sendkey` of 5 keys | `EP_ERRORS` +32; lines: `code=4` new, 7 repeats, the suppression line, `code=6` new, nothing more; **then all 5 key events delivered** |
| `hid_mouse_completion_errors` | the same | 5 `mouse_move` | the same; **5 pointer events delivered** |
| `cdc_completion_errors_rx` | `4×8, 6, 4×7` on bulk-in | the DHCP exchange | `ep_errors` +16; the line counts; **a lease obtained afterwards (DORA completes)** |
| `cdc_completion_errors_tx` | `4×8, 6` on bulk-out | the guest sends its DHCP request again | `ep_errors` +9; **a later TX completes**. Bulk-out recycles the buffer to `tx_free` (`cdc_ecm.rs:647-649`), not a repost, so recovery means a new transmit succeeds |

The deltas of every counter are taken from before injection to after recovery.

**Controls:**
- `-control`: every line prints. It must fail the line-count check.
- A leg with the throttle on but the new-code rule off must fail on the `code=6` line. That proves the visibility
  rule is what makes it print.

**`virtio_accel`:**
- `virtio_accel_completion_lines` injects a failure status after 12 successes, in the existing `virtio_accel_*`
  device setup.
- **Expect:** 8 success lines, the success suppression line, then the failure line.
- **It runs in CI only:** this sandbox's QEMU lacks `vhost-user-test-device-pci`.

## C. Pitfall consultation (`docs/concurrency-pitfalls.md`)

| CP | Trap | This design | Discriminator |
|---|---|---|---|
| CP-71 | Waiting on `SINK` at IF=0 | **Guarded:** traces stay stage-only; no flush from `Drop` (`cancel_pid` at IF=0) | existing `admission_park_kill_sink_held` |
| CP-111 | Last-reference destruction doing blocking work | **N/A:** `Traces` holds `Copy` events, and its `Drop` destroys no shared object | review |
| CP-115 | Lock held for slow work, copy-then-print | **Guarded for admission** (`complete`, `cancel_pid` print after the drop). **Not for the throttled sites:** the first occurrences and up to 8 repeats still print under the device lock (and from the ISR for `virtio_accel`). That is accepted until phase B, with the per-site line bound as discriminator. **Not for `DEFERRED`**, stated | `admission_traces_after_lock`; the per-site line counts |
| CP-2 / CP-3 | IF-off spin awaiting service | **Retained** where printing still happens under a lock at IF=0 (`DEFERRED`; `virtio_accel`'s ISR lines). It is bounded in count, not in time, until phase B's cap | the line bounds |
| CP-9 / CP-11 | Ordering | **Guarded:** seq taken under `QUEUES` (relaxed `fetch_add` under the lock suffices for uniqueness; the lock gives the order) | `admission_traces_seq` |

## D. Kill-switches and size

| Feature | Off |
|---|---|
| `print-after-lock` | today's code: a cfg split keeping `complete` and `cancel_pid` verbatim, and no seq field |
| `print-throttle` | today's code: each site's original inline print |

**The text gate is phase A's:** the off build's image A `.text` must be byte-identical to main's under a fixed
`NEO_BUILD_ID`. The on-minus-off size is reported.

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

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: serial phase A — presence probe, print timing, and the hot call sites

**Seat:** J. **Date:** 2026-12-13. **Base:** `main` 899c75114. **Status:** design, for one review round, then the build.
**Context:** the PM split the serial lane after relay 912. Phase A is three small changes, wanted before the Lenovo
80E3 run. Phase B, the ring, stays in `docs/THINK-2026-12-13-serial-print-ring.md` and continues separately.
**Phase A adds no ring and no interrupt, and changes nothing about what is synchronous.** Every print still writes
the UART the way it does today, when there is one.

**Background:**
- `Plans/NOTE-2026-12-13-prints-under-locks.md` (the audit);
- relay 912, item 1 (`Plans/RETURN-2026-12-13-serial-print-ring-think-reread-chad.md`): the absent-UART report could
  disappear.

## 1. The UART presence probe (`serial-probe`)

**What it does, in `serial::init` (`drivers/console/serial.rs:71`), before the crate's `init` programs the port:**
1. Save the scratch register (COM1 + 7).
2. Write `0x5A` and read it back.
3. Write `0xA5` and read it back.
4. **Restore the saved value.**
5. Read LSR (COM1 + 5).

**Verdict:** **absent** if either readback differs, or if LSR reads `0xFF`; **present** otherwise.
- The verdict and the raw values (`scr_ok`, `lsr`) are kept in statics, set once.
- `0xFF` is Linux 8250's "likely no UART here" (`8250_port.c:2358`, pinned in the ring THINK's section 13).

**Absent means no writes, ever.** Every function that touches COM1 checks the verdict first:
- `serial::init`'s own crate `init`, which programs the port, is skipped when absent;
- `_print`, `print_except_progress`, `_print_isr`, `write_bytes`, `print_panicking`'s raw path, `print_stopped`
  and `try_read_byte` (which returns `None`);
- the test harness's trap-in-trap COM1 writer (`test_harness.rs:11490`).

Present means today's path, unchanged.

**The report must not disappear (relay 912, item 1).** One line, built from the stored verdict:

```
uart: com1 absent scr_ok=0 lsr=0xff
uart: com1 present scr_ok=1 lsr=0x60
```

It is emitted at three moments, each to the recipient that just became ready:

| When | To | Why |
|---|---|---|
| Right after the probe (`main.rs:618`) | UART only, if present (through `_print`, so the same line reaches the sink and the mirror if they're up, but they aren't yet) | the serial capture |
| Right after `progress::start` turns the mirror on (`fb/progress.rs`, after its own `fb-progress: on` line, `main.rs:744-746`) | **the mirror directly** (`progress::write_fmt`), and the UART too if present | the boot photo on a laptop with no serial port |
| Right after a block log sink installs (`log/block_sink.rs` `install`, the test harness's three install sites) | **the sink directly** (`log::write_fmt`) | the bare-metal sink readback |

**Rules:**
- A recipient that is never enabled gets no delivery promise.
- The replay reads only the stored verdict, never the hardware again.

**Test.** Scenario `serial_probe_absent`.

**Setup.**
- QEMU runs with `-serial none`, so no 16550 sits at 0x3F8.
- The transcript goes to QEMU's debug console instead: `-debugcon file:…`, port 0xE9, write-only, no wait. In
  this scenario's test build only, `_print` also copies every line to 0xE9.
- xtask reads that file as the scenario's transcript. That is the one harness change.
- The scenario's first check is its own premise: the probe must say `absent`. If QEMU still decodes 0x3F8, the
  scenario fails on that check rather than passing.

**Run:**
1. The kernel decides absent and boots normally.
2. The mirror starts after the probe (`fb-progress-console` on).
3. A sink is installed after the probe.

**Checks, made in the guest and reported on 0xE9:**
- the sink region, read back after `log::flush`, contains `uart: com1 absent`;
- the mirror received the line (the same "drawn" record `write_fmt_drawn` uses);
- a `neo-test` counter of COM1 writes after the probe is 0.

**The present-UART half** is every existing scenario: they all run with a UART. One check line in an existing smoke
scenario matches `uart: com1 present`.

**Before and after.**
- **Before (feature off):** the same build. The control asserts that no `uart: com1` line reached the sink, and
  that the COM1 write counter is above 0.
- **After:** the line is in the sink and the mirror, and the counter is 0.

**Open fact this settles.** On the Lenovo and the Zenbook, the boot photo will show which line it is. "Present"
says a UART answers there; it doesn't measure its cost. Section 2 does.

## 2. Print timing (`serial-timing`)

**What it measures.** In `_print` and `write_bytes`, the TSC is read around:
- the UART half: the `SERIAL` section;
- the mirror half: `progress::write_fmt`.

**Per half, kept in relaxed atomics:**
- `count`;
- `total_cycles`;
- `worst_cycles` (`fetch_max`).

The sink half is not timed. It is test-only, and its cost is the block write, a separate question.

**The summary line:**

```
serial-timing: uart n=1234 total_us=25700 worst_us=22 mirror n=1100 total_us=1800 worst_us=19 tsc_hz=2400000000
```

- It is converted with `lapic_timer::tsc_hz()`. When that is 0, the line prints cycles and `tsc_hz=0`, never a
  made-up time.
- **When it prints:**
  - at the boot summary: in `main.rs` just before `progress::stop()` (`main.rs:1113`), so it is the last line of
    the boot console and on the photo;
  - again at test exit, in `debug_exit`.
- The mirror half stops counting when the mirror stops, so the boot summary is its complete record. The UART half
  keeps counting for the exit line.

**Cost in product.** Per print: 4 `rdtsc` plus 6 relaxed atomic operations on two shared cache lines.
- That's tens of nanoseconds against a UART write measured in hundreds of microseconds on a real port.
- On a machine with no UART, the UART half is skipped (section 1), so it costs nothing there.
- The shared lines could add cross-CPU traffic under heavy printing. Per-CPU counters remove that, and the design
  uses them: one slot per CPU in `per_cpu`, summed at the summary.
- **So the feature goes in image A.** The question is a real machine's numbers, and image A is what runs on the
  laptops.

**Test.** An existing desktop scenario (`desktop_session_boot`) matches the summary line's shape: `n` > 0 for the
UART half, a numeric `worst_us`, `tsc_hz` present. QEMU's values mean nothing about hardware, and no threshold is
asserted.

## 3. The hot call sites (`print-after-lock`, `print-throttle`)

These are the audit's per-request and per-completion sites that print while holding a lock (note, section 4).

### 3.1 Admission traces: print after `QUEUES` drops (`print-after-lock`)

**`complete` and `cancel_pid`** (`ai/admission.rs:179`, `:236`) print `ADMITTED`/`WITHDRAWN` lines while holding
`QUEUES`, and `cancel_pid` can do it at IF=0.
- Each event is recorded under the lock into a fixed stack array: 8 entries of small `Copy` structs (device,
  principal, priority or reason).
- The array is printed after `drop(queues)`, through the same stage-only `trace_line`.
- If there are more than 8 events in one call, the rest are counted, and one line says so:
  `accel-sched: N more trace lines omitted`.
- **The order of the lines is unchanged:** the same events, in the same order, just later. They still come before
  the caller returns.
- `submit` already prints after its drop.

**Accepted exception: `submit_and_park`'s `DEFERRED` line** (`:116`). It is printed before the park, and the park
consumes the guard (`block_current_with_token_and_guard`) and releases `QUEUES` only on the context switch.
- Moving it after the park would put it after the wake. That changes the order the admission scenarios match
  (DEFERRED, then the other principal's events).
- So it stays under the lock, once per deferral, stage-only as today. Phase B's ring turns its cost into a copy.

**Before and after.**
- A `neo-test` counter counts `trace_line` calls made while `QUEUES.is_locked()`.
- A new SMP=1 scenario, `admission_trace_outside_lock`, drives `submit`, `complete` and `cancel_pid` through the
  kernel-side test API, with no `submit_and_park`.
- SMP=1 means nobody else can hold `QUEUES`, so the counter is exact.
- **Feature off (before):** the counter equals the number of `complete` and `cancel_pid` traces. The control
  asserts it is above 0.
- **On (after):** 0.
- Both runs match the same trace lines in the same order.

### 3.2 Per-completion error lines: throttle (`print-throttle`)

**The sites:**
- `hid_keyboard.rs:360` and `hid_mouse.rs:315` (under the device's `Inner`);
- `cdc_ecm.rs:645` and `:678` (bulk TX/RX, under `Inner`; this driver is in the product build via `boot-eth0`);
- `virtio_accel.rs:784` (each completion, from the ISR).

**The fix:** each site prints its first 8 error lines, then one line:

```
hid-keyboard: completion errors throttled after 8 (count continues in EP_ERRORS)
```

After that, nothing more. The existing counters (`EP_ERRORS`, `stats.ep_errors`, `COMPLETIONS`) keep the totals,
as `virtio_blk`'s `COMPLETION_TRACE_LIMIT` already does (`virtio_blk.rs:212`).
- The throttle is one small type, `log_throttle::Throttle { limit, emitted: AtomicU32 }`, with
  `fn should_print(&self) -> Verdict { Print, PrintSuppression, Silent }`.
- It is host-tested.
- For `virtio_accel`, which is not an error line, the same throttle bounds its per-completion success line.

**Before and after, per site.** One `neo-test` injection feature, `neo-test-inject-completion-errors`, turns the
next K = 32 completions at a named site into errors, through a one-line hook on the completion code.
- **Why it is safe:** each site's error branch already discards the report or frame and re-posts the transfer.
  That is the path a real error takes.
- **The scenarios:** `hid_completion_error_throttle` (QEMU `usb-kbd` and `usb-mouse`) and
  `cdc_completion_error_throttle` (QEMU `usb-net`) inject at their sites.
- **Off (before):** K error lines.
- **On (after):** 8 lines and one suppression line.
- **Both:** the error counter is K and the device keeps working; a later report or frame is delivered.
- **`virtio_accel`:** the existing `virtio_accel_*` scenarios count the completion lines. On, they are at most 8
  plus 1, and `COMPLETIONS` is unchanged.

### 3.3 Not in phase A

From the audit:
- `futex::dump_waiters` (test-only, not per request);
- `block::register_device`/`unregister_device` (probe and hot-plug);
- the S3 rows.

They stay as the audit left them.

## 4. Kill-switches and size

| Feature | Off | Image A |
|---|---|---|
| `serial-probe` | today's unconditional init and writes; no line | on |
| `serial-timing` | no counters, no line | on |
| `print-after-lock` | admission traces under the lock, as today | on |
| `print-throttle` | every error line, as today | on |

**Proof that off is today's code:** each is a `cfg` split, so off compiles today's code. The release check is the
product kernel built with all four off: its `.text` matches main's byte for byte (`cargo xtask size-budget` reads
`.text`; the build compares the two ELFs' `.text` hashes).

**Product size delta:**
- measured at build time as image A's `.text` with the four on, minus with them off;
- the build's RETURN reports it, and the PR states it;
- estimated at under 4 KiB (the probe, one formatter line, the throttle type, four call-site changes, the timing
  counters).

## 5. Pitfall consultation (`docs/concurrency-pitfalls.md`)

| CP | Trap | Phase A | Discriminator |
|---|---|---|---|
| CP-37 | One lock taken preemptibly and at IF=0 | **N/A:** no new lock. Timing uses per-CPU atomics; the probe runs once on the BSP before anything else | review |
| CP-71 | Waiting on `SINK` at IF=0 | **Guarded, unchanged.** The replay to the sink uses `log::write_fmt`, which never waits; the admission traces stay stage-only | existing `admission_park_kill_sink_held` |
| CP-109 | Fatal trap printing before panic | **N/A, unchanged:** absent only removes UART writes | existing `fb_gp_holding_serial` |
| CP-115 | ISR lock held for slow work | **Guards:** `virtio_accel`'s ISR stops printing after 8 completions | the `virtio_accel` line count |
| CP-111 | Work done under a global lock | **Guards:** admission traces move out of `QUEUES` (except `DEFERRED`, stated) | `admission_trace_outside_lock` |
| New | A write to an I/O port no device owns | **Guards:** absent means no writes | `serial_probe_absent`'s write counter |

## 6. What phase A deliberately leaves to phase B

- The 20 ms per line on a real UART is still paid, synchronously, as today.
- Phase A measures it (section 2) and removes the per-request and per-completion places where a lock was held
  across it (section 3).
- Phase B's ring is the fix for the cost itself.

## 7. As built (added with the build; sections 1-6 are the design under review)

These are the places the build differs from the text above. Each difference is the smaller or the more honest
choice.

**Timing counters are shared, not per-CPU** (section 2).
- **Why:** `per_cpu::current_cpu_id()` reads GS, and prints run before GS is set up (the first is in
  `serial::init`).
- **What:** the counters are three relaxed atomics per half, shared.
- **The cost:** cross-CPU traffic on one cache line per print, small next to a UART write.

**The throttle's before-and-after calls each site's own error function** (section 3.2), instead of injecting
device completions.
- **Why:** QEMU's USB devices can't be made to fail completions without a fault-injection layer in the xHCI path.
- **What changed at each site:** the error print moved into a small function (`note_completion_error` in
  `hid_keyboard`, `hid_mouse` and `cdc_ecm`; `completion_line` in `virtio_accel`). The call site calls it with
  the feature on, and keeps its old inline print with it off.
- **What the scenario does:** it calls those functions 32 times each.
- **So:** "the device keeps working after the errors" is **not** tested. The site's counting and printing are.

**The mirror check** (section 1) records that the report was written to the mirror while it was on. It does not
check each glyph was drawn: `write_fmt_drawn` exists only in `dma-isolation` builds.

**Every feature off is byte-identical to main.** Each change is a `cfg` split that keeps main's code with the
feature off (for admission, main's `complete` and `cancel_pid` verbatim).

| Kernel | Base | `.text` bytes | SHA-256 (first 16 hex) |
|---|---|---|---|
| Image A, main | main 899c75114 | 1,612,293 | `3fdd75ae60e53e79` |
| Image A, branch, all four features off | main 899c75114 | 1,612,293 | `3fdd75ae60e53e79` |
| Image A, branch, all four on (as shipped) | main 899c75114 | 1,617,861 | — |

- All three were built with the same `NEO_BUILD_ID`. The ID is embedded in `.rodata`, so builds with different
  IDs don't compare.
- **The size delta is +5,568 B,** under the 1,633,221 B ceiling in `tools/size-budget.toml`.

**The test kernels.**
- `print_throttle_sites` also carries `serial-probe` and `serial-timing`. QEMU's COM1 must read `present`, and the
  `serial-timing: at=exit` line is checked for its shape.
- That test build has no `lapic-timer`, so the line prints cycles and `tsc_hz=0`.

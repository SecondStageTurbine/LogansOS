<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: serial phase A — the UART presence probe and print timing (r3)

**Seat:** J. **Date:** 2026-12-13. **Base:** `main` 6d5b0c522. **Status:** design r2, for one review round, then
the build resumes against it.

**r2** answers relay 921 (`Plans/RETURN-2026-12-13-serial-phase-a-janus.md`, FAIL) item by item. Section 8 maps
each item to its answer.

**r2 cuts phase A to two changes:**
- the UART presence probe, with exactly-once delivery of its report;
- print timing.

**The two hot-site changes are moved out** of phase A (section 6): admission traces printed after the lock, and
the per-completion throttle. Relay 921's cases against them (items 4 and 5) need designs that can't be made tight
in one round:
- the cross-CPU reordering of admission traces;
- per-code visibility and a device-level recovery test for the throttle.

The probe is what the Lenovo run needs most; that machine has no serial port.

**Phase A adds no ring and no interrupt, and changes nothing about what is synchronous.** Phase B, the ring, stays
in `docs/THINK-2026-12-13-serial-print-ring.md`.

## 1. The UART presence probe (`serial-probe`)

**Where and when.** `serial::init` (`drivers/console/serial.rs:71`) runs first in `_kernel_start`
(`main.rs:618`), before the crate's `init` programs the port.
- It is a **first-owner boot probe:** no kernel code has used COM1 yet, and receive is not enabled.
- The scratch writes and the LSR read happen only here, once, on the BSP.

**The probe:**
1. Save the scratch register (COM1 + 7).
2. Write `0x5A` and read it back.
3. Write `0xA5` and read it back.
4. **Restore the saved value.**
5. Read LSR (COM1 + 5).

**Verdict:** absent if either readback differs, or LSR reads `0xFF`; present otherwise.

**Properties.**
- It is a fixed sequence of port operations, with no software wait or poll loop.
- On a 16550 the scratch register is isolated from baud, modem control, FIFO and transmit state (TL16C550C data
  sheet, section 7.7.13).
- Reading LSR **clears a pending overrun/error latch** (section 7.7.8). This is acceptable here, because no one has
  received through COM1 yet. A UART that firmware left with a latched receive error loses that latch; the probe
  doesn't promise to preserve it.
- The probe can't guarantee that broken hardware completes an I/O instruction. It adds no wait of its own on an
  absent port.

**The verdict and its raw values** (`scr_ok`, `lsr`) are stored in plain atomics, written once, read without a lock
or GS. That matters because the trap-in-trap raw writer runs before any GS correction
(`test_harness.rs:11487-11509`).

**When absent: no COM1 writes after the probe completes.** The probe's own three scratch writes are the only COM1
writes on such a machine. Relay 921 checked this inventory complete against main; each writer checks the verdict,
and only its UART work is skipped:

| Writer (main) | Absent |
|---|---|
| init / programming, `serial.rs:72-74` | skipped: no port object is created (`SERIAL` stays `None`) |
| `_print`, `serial.rs:177-205` | its UART half sees `None`; **the sink and the mirror halves still run** |
| `print_except_progress`, `:213-225` | UART half sees `None`; sink runs |
| `_print_isr`, `:244-258` | UART half sees `None` |
| `write_bytes`, `:264-278` | UART half sees `None`; sink runs |
| `print_panicking`, `:92-115` | locked path sees `None`; the raw fallback needs `READY`, which is set only when present |
| `print_stopped`, `:46-51` | returns before the raw handle |
| `try_read_byte`, `:284-291` | returns `None` |
| trap-in-trap raw writer, `test_harness.rs:11487-11499` | skips its bytes, still exits |

Panic (`panic.rs:42-49`) and the fatal traps (`idt.rs:818-830`) reach the UART only through these.

### 1.1 The report: exactly once per recipient

The line is `uart: com1 present|absent scr_ok=<0|1> lsr=<hex>`, built from the stored verdict, never from the
port again. There are three recipients, and **each gets its own single delivery through its own path.** None goes
through `_print`, so no recipient gets a second copy.

| Recipient | When | How | Delivered means | On bounded failure |
|---|---|---|---|---|
| **UART** | at the end of `serial::init`, only if present | the port just programmed, under `SERIAL` (UART only) | the bytes were written to the transmitter (the existing writer, its wait unchanged) | none possible beyond today's writer |
| **Mirror** | inside `progress::start`, right after its own `fb-progress: on` line, before `start` returns | under `CONSOLE` taken with `lock()`, drawing the line and checking every glyph cell was drawn (`undrawn == 0`, the check `write_fmt_drawn` uses) | every glyph drawn | not retried. Counted in `mirror_failed` and printed as `probe_mirror=failed` in every timing summary (section 2) |
| **Sink** | in `BlockDeviceLogSink::install`, after the `SINK` assignment's guard drops, only when install succeeded | `SINK.lock()`, then the sink's own `append` | the bytes are in the sink's staging (persisted by its next flush, as every line is) | a degraded sink drops them, the same as every line, and its degradation marker records it. The attempt is counted in `sink_failed` and printed as `probe_sink=failed` |

**Why the mirror and sink paths can take a lock instead of trying it.**
- **The mirror:** `progress::start` runs on the BSP before any AP starts (`main.rs:745`, APs at `:922`), and it is
  the only caller of `start`.
  - Interrupts are already on there (`main.rs:688`), so the delivery runs inside `without_interrupts`.
  - With no other CPU and no interrupt, nothing else can hold `CONSOLE` or the framebuffer lock, so `lock()`
    returns at once and every glyph's framebuffer try succeeds.
  - A debug assert checks that no AP is online.
- **The sink:** `install`'s callers (`test_harness.rs:2552`, `:23271`, `:44922`) run in normal context at IF=1, so
  waiting for `SINK` is the ordinary wait. CP-71 forbids that wait only at IF=0 or while holding a sink-dependent
  lock (section 4).
- **Install runs once:** a second install is refused (`SINK` already `Some`), and a refused install never
  delivers. So the sink gets at most one delivery.

**Order, per recipient.**
- **UART:** the report is the first line after the port is programmed.
- **Mirror:** the report is the line right after `fb-progress: on`.
- **Sink:** the report is the first line staged after the header rewrite, before any line from the install's
  caller.

**Counting.** Three test-visible delivery counters (`uart`, `mirror`, `sink`) and two failure counters
(`mirror_failed`, `sink_failed`). Every attempt adds one (`fetch_add`) to exactly one of them: a successful delivery
to its recipient's counter, a failed one to its failure counter. They are counts, not flags, so a second delivery
reads 2 and fails the exact check. The summary prints each recipient's status from them: `ok` when only successes
were counted, `failed` when any failure was, `none` when neither. A scenario asserts the **exact** values of all
five, plus the exact number of occurrences of the line in the transcript and in the sink.

### 1.2 Tests

**`serial_probe_absent`.** QEMU runs with `-serial none`. The transcript goes to QEMU's debug console: in this test
build only, `_print` also copies each line to port 0xE9, and xtask reads that file as the transcript.

The scenario's first assertion is its premise: the stored verdict must be absent. A present verdict fails the run,
so `-serial none` alone proves nothing.

**Assertions:**
- delivery counters `uart=0`, `mirror=1`, `sink=1`;
- the sink region, read back after `log::flush`, contains the line **exactly once**;
- COM1 writes **after the probe**: 0.
  - The counter is incremented at every writer in the table above (the actual write sites, not `_print` calls).
  - Its epoch is the end of `serial::init` in both builds.

**The control** (`-control`: no probe, today's init). It has the same capture, devices, mirror, sink and counters.
It must FAIL, with both:
- a positive COM1 write count;
- no report line in the sink.

So a dead counter can't pass both halves.

**`serial_probe_present`.** The same build on QEMU's normal COM1:
- the verdict is present;
- delivery counters `uart=1`, `mirror=1`, `sink=1`;
- the line appears **exactly once** in the serial transcript, and exactly once in the sink.

That is the duplicate case relay 921 gave: a present UART with the mirror on.

**The duplicate control** (`neo-test-serial-probe-duplicate-control`, on `serial_probe_present`): `progress::start`
delivers the report to the mirror twice. It must FAIL with `delivery_counts` (mirror reads 2), which shows the
counters are counts.

**`serial_probe_sink_failed`.** The present build, with the sink marked degraded just before its delivery:
- delivery counters `uart=1`, `mirror=1`, `sink=0`; failure counters `mirror_failed=0`, `sink_failed=1`;
- the line appears **zero** times in the sink;
- the exit summary says `probe_sink=failed`.

**Scope.**
- Only `serial_probe_absent` uses the debug console. Every other scenario keeps its COM1 capture.
- The debugcon copy is in `_print` only. This scenario doesn't validate COM1 byte fidelity or ISR-only
  diagnostics.
- The existing timeout rejection, debug-success exit, BEGIN and single-PASS checks stay in force for it
  (`tools/xtask/src/main.rs` `require_observed_pass` and `require_observed_terminal_pass`).

## 2. Print timing (`serial-timing`)

**What is timed:**
- **the UART half of `_print` and of `write_bytes`:** the `SERIAL` section, lock wait included, counted only when a
  port exists. Both TSC reads are inside the IF-off closure: the first at its start, **before** `SERIAL.lock()`
  and the port check (so the lock wait is included), the second right after the write. A sample is recorded only
  when the port existed;
- **the mirror half of `_print`:** `progress::write_fmt`, counted only when the mirror was on. It counts attempts:
  a draw that drops glyphs, or skips because the console was busy, is counted and timed like a drawn one.

**The counters.** Per half: `count`, `total_cycles`, `worst_cycles`. They are **shared relaxed atomics**, not
per-CPU.
- **Why not per-CPU:** a per-CPU slot needs `gs:[24]` (`per_cpu.rs:155-170`). The BSP's GS is set only at trap
  init (`main.rs:640`), after the first prints (the probe report among them). Shared atomics need no slot, no GS
  and no lock, so an early print, a nested interrupt print or a trap print can update them safely.
- **The costs:**
  - One shared cache line per half takes cross-CPU traffic.
  - `fetch_max` is a compare-and-swap loop that can retry under contention.
  - No time bound is claimed. The update is lock-free and allocation-free.

**TSC endpoints.**
- **The UART half:** both reads are inside `without_interrupts` on the same CPU, so no migration and no interrupt
  between them.
- **The mirror half** runs at IF=1 and can be preempted or migrated between its two reads. It measures elapsed
  time including any preemption. That is the time the caller (and its locks) waited, which is the quantity of
  interest.
- This assumes an invariant TSC, synchronised across CPUs. The summary prints `tsc_invariant=` from CPUID
  0x80000007 EDX bit 8, so a reader can discount the mirror figure where it's 0. **The bit says the rate is
  constant; it does not prove the CPUs' counters agree.** A mirror print that migrates between its two reads
  measures the difference of two CPUs' counters, which is only elapsed time if firmware synchronised them. No
  check is made; a reader takes the mirror half's figures as approximate on any machine.

**Arithmetic.** Cycles are `u64`; overflow needs more than 2^64 cycles, about 190 years at 3 GHz. Microseconds are
`cycles * 1_000_000 / hz` in `u128`. With `tsc_hz == 0` (no calibrated rate, `lapic_timer.rs:103-104`) the line
prints cycles and `tsc_hz=0`, never a time.

**The boot summary** (image A, just before `progress::stop()`, `main.rs:1113`):
1. **Snapshot:** read the six timing counters once, plus the delivery and failure counters. The summary's own
   output is not part of this snapshot. Prints by other CPUs after the snapshot are not in it: the line is "as of
   the snapshot", and says `at=boot`. **The reads are separate relaxed loads, not one transaction:** a print on
   another CPU during the snapshot can leave its count in and its total out, or its total in and its worst out.
   The figures are each exact as of its own load, and only approximately consistent with each other.
2. **UART:** write the line through the UART half only, if present.
3. **Mirror,** acknowledged and bounded:
   - try `CONSOLE` up to `SUMMARY_MIRROR_TRIES` (2,000,000 spins, about a millisecond, the panic takeover's bound);
   - draw the line;
   - check `undrawn == 0`.

   This is the `write_fmt_drawn` mechanism, now built with `serial-timing` as well as `dma-isolation`. The tries
   bound only the wait for `CONSOLE`. Once it is taken, `write_fmt_drawn` first replays any newlines other writers
   lost (`LOST_NEWLINES`), then draws the line, so the work under the lock is that replay plus one line, and the
   replay count is not bounded by the tries.
4. **On failure** (another CPU kept `CONSOLE`, or glyphs were dropped, or the mirror already stopped), add one to
   `summary_mirror_failed`, which every later summary prints:
   - when a UART is present, a second UART line says `serial-timing: mirror=not-drawn summary_mirror_failed=<n>`;
   - the same line goes to the log sink (`log::write_fmt`), if one is installed;
   - with neither, nothing carries it now, and the photo simply lacks the line; the exit summary still counts it. That limit is stated, not fixed:
     another drawer can stop the mirror earlier (`fb/mod.rs:286-293`).
5. **Then** `progress::stop()`.

**The exit summary** (`debug_exit`, `test_harness.rs:45466`): snapshot and print through `_print` **before**
`log::flush`, so it reaches the sink before the flush.

**The line's fields**, in order: `at=`, `uart n= total_us|total_cycles= worst_us|worst_cycles=`, `mirror n=
total… worst…`, `tsc_hz=`, `tsc_invariant=`, `probe_mirror=`, `probe_sink=`, `summary_mirror_failed=`.

**Test.** `serial_probe_present`, `serial_probe_absent` and `serial_probe_sink_failed` build with `serial-timing`. Both have `serial-timing` on
for every print from the first one, including the probe report and the prints before trap init. That is the
early-GS case relay 921 gave, so these boots fault if timing used GS.

Each scenario calls the boot summary twice: once with the mirror on (it must be drawn), then after
`progress::stop()` (it must not be, so `summary_mirror_failed` must read 1). xtask parses the exit line field by
field: every field above is required and appears once, numbers must parse, `tsc_invariant` is 0 or 1, the two
statuses are `ok`, `failed` or `none`, each worst is at most its total, and a zero count has a zero total.

| Scenario | `uart n=` | `mirror n=` | `probe_mirror` / `probe_sink` | `summary_mirror_failed` | Other checks |
|---|---|---|---|---|---|
| `serial_probe_present` | above 0 | above 0 | `ok` / `ok` | 1 | exactly one `mirror=not-drawn` UART line |
| `serial_probe_absent` | exactly 0, total 0 (no port) | above 0 | `ok` / `ok` | 1 | the line reaches the debugcon transcript |
| `serial_probe_sink_failed` | above 0 | above 0 | `ok` / `failed` | 1 | exactly one `mirror=not-drawn` UART line |

QEMU's values say nothing about hardware, and no time threshold is asserted.

## 3. Off modes and the text gate

| Feature | Off | Image A |
|---|---|---|
| `serial-probe` | today's unconditional init and writers; no report | on |
| `serial-timing` | no counters, no summary | on |

**The gate.**
1. Build image A's kernel twice from the same tree, with identical toolchain, profile, flags and a fixed
   `NEO_BUILD_ID`:
   - once with the product feature list as it ships;
   - once with exactly these features removed and every other feature kept.
2. Save both ELFs.
3. Build main's image A kernel at the pinned base with the same `NEO_BUILD_ID`.

**Pass condition:** the off build's `.text` bytes hash equal to main's. Any mismatch fails the gate and is
investigated. The build's RETURN gives the three hashes and the on-minus-off size.

**What the off build must not contain:** the test debugcon copy, the COM1 write counter and the delivery counters
are `neo-test` features, absent from the product.

## 4. Pitfall consultation (`docs/concurrency-pitfalls.md`)

| CP | Trap | Phase A | Discriminator |
|---|---|---|---|
| CP-44 | Per-CPU state read through GS before GS is valid | **Guarded:** the timing counters are shared atomics, and the probe verdict is a plain atomic. Nothing on the print path reads GS | both `serial_probe_*` scenarios print through the timed path before trap init (the probe report is the first print) |
| CP-2 / CP-3 | IF-off spin awaiting a resource | **Unchanged, retained:** the UART half stays a synchronous write at IF=0 under `SERIAL` (phase B's subject). Phase A adds two TSC reads and three atomic updates inside that section, with no wait | the existing suite; the timing counters measure this cost on a real machine |
| CP-37 | One lock taken preemptibly and at IF=0 | **N/A:** no new lock. The mirror delivery takes `CONSOLE` with `lock()` only in `progress::start`, inside `without_interrupts`, before APs start. Every other `CONSOLE` user only tries it, so no one waits for the delivery and it waits for no one | debug assert in `start`: no AP online |
| CP-71 | Waiting on `SINK` at IF=0 | **Guarded:** the sink delivery waits for `SINK` only in `install`, whose callers run at IF=1 with no sink-dependent lock. Its `append` may do the sink's synchronous block write when staging fills, as every line may; it never runs at IF=0. Every other phase A path uses the sink's existing try-only `write_fmt` | `serial_probe_*` install the sink in normal context; existing `admission_park_kill_sink_held` |
| CP-109 | Fatal trap printing before panic | **N/A, unchanged:** absent only removes UART writes, and the panic path is the same | existing `fb_gp_holding_serial` |
| New | A write to an I/O port no device owns | **Guarded:** no COM1 writes after the probe on an absent UART. The probe's own three scratch writes remain | `serial_probe_absent`'s post-probe COM1 write counter = 0 |

## 5. What phase A doesn't do

- The synchronous UART cost (about 0.26 ms per wire character at 38400 baud, derived, not measured) is unchanged.
  Phase A only **measures** it (section 2). Phase B's ring is the fix.
- **The admission traces still print under `QUEUES`.** This is moved out, not dropped (section 6).
- **The per-completion lines still print every time.** Moved out too (section 6).

## 6. Moved out of phase A, and why

**Admission traces after `QUEUES` drops.** Relay 921 item 4's cross-CPU case reorders traces:
1. A admits B and pauses before printing.
2. B completes on another CPU and admits C, printing C's line first.

Fixing it needs either a consumer change (per-call order only) or an ordering mechanism. There are other
obligations too: every exit path must replay; the ninth and later events must be counted and said in one line
(the PM's addition, kept); and a test-only raw-bit accessor for `QUEUES`. Its own note will cover these.

**The completion throttle.** Relay 921 item 5 shows a site-wide lifetime budget hides a new error class: eight
errors of one code, then a first STALL is silent. Fixing it needs:
- per-code first-occurrence visibility, with saturation at silent;
- success separated from failure in `virtio_accel`'s line;
- a suppression line naming the site (the PM's addition, kept);
- a device-level recovery test (fresh keyboard and mouse reports; a new ECM TX and a verified RX after injection).

Its own note will cover these.

**Both are already built** on `claude/serial-phase-a-full-b1` (5b295c806), from r1. They're kept there for the
follow-up, not merged.

## 7. Prior art

The presence policy (skip the port when init finds no device) and "LSR all-ones is no UART" are from the pinned
sources in the ring THINK's section 13:
- Asterinas `ostd/src/arch/x86/serial.rs` @ 44ea402b8c98, MPL-2.0;
- Linux `8250_port.c` @ 09a36f3815fa, GPL-2.0+, read only.

Nothing is copied.

## 8. Relay 921, item by item

| Item | Verdict | Answered in |
|---|---|---|
| 1: writer inventory complete; LSR read side effect; "no writes" wording; gate only UART work; trap gate without GS or lock; **duplicate UART delivery**; **mirror and sink delivery best-effort**; one install hook after the guard; exact counts; order per recipient | FAIL | §1 (first-owner probe, overrun latch stated; "no COM1 writes after the probe"; per-writer table, sink and mirror kept; atomics), §1.1 (three single deliveries, none through `_print`; exclusive acknowledged mirror at boot; sink in `install` after the guard, success only; failure recording; order), §1.2 (exact counts; the present+mirror case is `serial_probe_present`) |
| 2: scenario premise and control | PASS | §1.2 keeps it, adding the epoch, actual-write counting at every writer, the counters kept in the control, and the scope limits |
| 3: early GS; TSC endpoints; summary lost to a busy mirror; snapshot boundary; cost claim; exit order | FAIL | §2 (shared atomics, no GS; UART half on one CPU; mirror half elapsed time with `tsc_invariant=`; snapshot "as of"; acknowledged bounded mirror write before stop, with a stated failure; no time bound claimed; exit summary before `log::flush`) |
| 4: admission trace ordering, exits, ninth event, DEFERRED limit, raw-bit accessor | FAIL | §6: moved out of phase A, with the obligations named for its own note |
| 5: throttle hides a new code; virtio success/failure; device recovery test | FAIL | §6: moved out of phase A, likewise |
| 6: off modes and the text gate | PASS | §3 (procedure: same tree, every other feature kept, fixed `NEO_BUILD_ID`, saved ELFs, pinned main; test hooks absent from the product) |
| 7: CP-111 and CP-115 misapplied; CP-44 and CP-2/3 missing; the "no writes" claim; exclusions qualified | FAIL | §4 (CP-44 and CP-2/3 rows; CP-111 and CP-115 leave with the moved-out changes; the probe's writes acknowledged), §5 (what remains, stated) |

## 9. As built (added with the r2 build, updated with the relay 944 fixes; sections 1-8 are the design)

**Commits on `claude/serial-phase-a`:** the note r2, the build against it, this section, then one commit with the
relay 944 fixes to the build and to sections 1, 2 and 9 together (section 10).

**Differences from the text above:**
- The mirror delivery's debug assert uses `smp::no_ap_ready()`: no AP has passed its readiness barrier.
  `online_cpu_count()` counts the CPUs Limine reports, not the ones online.
- The control (`neo-test-serial-probe-absent-control`) skips the mirror and sink deliveries as well as the probe.
  So it has no report anywhere and fails with `com1_writes_after_probe=124 sink_lines=0`.
- The scenarios call the boot summary (`timing::boot_summary_for_test`) twice: with the mirror on (it must be
  drawn) and after `progress::stop()` (it must not be).

**Results (local QEMU):**

| Run | Verdict | Deliveries (uart/mirror/sink) | Sink lines | Post-probe COM1 writes | Summary mirror | Notes |
|---|---|---|---|---|---|---|
| `serial_probe_present` | PASS | 1/1/1 | 1 | — | drawn, then not-drawn after stop | one `uart: com1 present scr_ok=1 lsr=0x60`; exit `uart n=125 … probe_mirror=ok probe_sink=ok summary_mirror_failed=1` |
| `serial_probe_absent` | PASS | 0/1/1 | 1 | 0 | drawn, then not-drawn after stop | exit `uart n=0 total_cycles=0 worst_cycles=0 … summary_mirror_failed=1` |
| `serial_probe_sink_failed` | PASS | 1/1/0, `sink_failed=1` | 0 | — | drawn, then not-drawn after stop | exit `… probe_sink=failed summary_mirror_failed=1` |
| `serial_probe_absent` control | FAIL `com1_written_after_probe` | 0/0/0 | 0 | 124 | — | — |
| `serial_probe_present` duplicate control | FAIL `delivery_counts` | 1/2/1 | — | — | — | the mirror delivery counted twice |

**Image A kernel `.text`.** All three were built with one fixed `NEO_BUILD_ID`; main is 899c75114, whose code is
unchanged up to 6d5b0c522.

| Kernel | `.text` bytes | SHA-256 (first 16 hex) |
|---|---|---|
| main | 1,612,293 | `3fdd75ae60e53e79` |
| branch, both features off | 1,612,293 | `3fdd75ae60e53e79` (identical) |
| branch, both on (as shipped) | 1,617,925 | `d9faa4068ce51a10` |

The delta is **+5,632 B** (r2's build was +5,824 B), under the 1,633,221 B ceiling. Re-measured on the relay 944
build: the features-off kernel is still byte-identical to main.

## 10. Relay 944, item by item

| Item | Case given | Fix | Test |
|---|---|---|---|
| 2: counts were success flags | a second delivery still read 1 | every delivery `fetch_add`s (§1.1 Counting) | the duplicate control: a second mirror delivery FAILs `delivery_counts` |
| 2: a failed sink delivery left no record | degraded sink, `sink` read 0 and nothing said why | `sink_failed` counted; `probe_sink=failed` in every summary (§1.1) | `serial_probe_sink_failed`: counters 1/1/0 with `sink_failed=1`, 0 sink lines, exit `probe_sink=failed` |
| 3A: UART timing endpoints outside the IF-off section | an interrupt between the read and the lock inflated the UART half | both reads inside the `without_interrupts` closure (the first before taking `SERIAL`), in `_print` and `write_bytes` (§2) | `serial_probe_absent` exit line: `uart n=0 total=0` (no port, no count) |
| 3B: a not-drawn summary was not counted | the failure lived only in a UART line | `summary_mirror_failed` counted, printed by every later summary, and also written to the sink (§2 step 4) | all three scenarios run a summary after `progress::stop()` and require `summary_mirror_failed=1` in the exit line, and (with a UART) exactly one `mirror=not-drawn` line |
| 3C: the xtask oracle checked substrings | `serial-timing: at=exit uart n=bogus mirror n=bogus` passed | the exit line is parsed field by field (§2 Test) | xtask unit test `serial_probe_transcripts_are_parsed_and_counted_exactly`: the bogus line, a missing field, a non-number, a bad status, a worst above its total, `summary_mirror_failed=0`, two probe lines, no not-drawn line, a UART count on absent, a probe line on absent, and `probe_sink=ok` on sink-failed all fail |
| 3B (relay 962): the not-drawn notice's line was counted only on a present UART, by prefix | `summary_mirror_failed=10`, or two notices, passed; with no UART, deleting the sink write kept every scenario green | xtask counts every notice and requires exactly one, equal to `…summary_mirror_failed=1` (none on the absent debugcon transcript); the kernel reads the sink back and requires the notice exactly once (0 for the failed sink) | xtask unit test (count 10, two notices); `sink_not_drawn_count` in all three scenarios; the sink write deleted fails `serial_probe_absent` |
| note: snapshot loads | not one transaction | stated (§2 step 1) | — |
| note: `LOST_NEWLINES` replay | the tries don't bound the work under the lock | stated (§2 step 3) | — |
| note: TSC sync | the invariant bit doesn't prove cross-CPU sync | stated (§2 TSC endpoints) | — |

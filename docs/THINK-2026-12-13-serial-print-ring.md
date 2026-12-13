<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: a bounded ring for kernel serial output (fix 1 of the prints-under-locks note)

**Seat:** J. **Date:** 2026-12-13. **Base:** `main` 1c31b9c31. **Prior-art survey:** section 12. **Status:** design only, for review. No build until it
is reviewed.
**Background:** `Plans/NOTE-2026-12-13-prints-under-locks.md` (the audit; section 3 is the cost, section 5 the fix
order).
**Class:** core. The print path is used by panic, by every interrupt handler that logs, and by every scenario's
serial evidence. So this gets `full-alone` gating, the concurrency pitfall bank (section 10), and a cross-family
review of the SMP seams.

## 1. The problem, and what is known versus derived

**Today.** `serial::_print` (`drivers/console/serial.rs:177`) does three things for each line:
- it takes `SERIAL` inside `without_interrupts` and writes the whole formatted line to COM1 (`:191`);
- it offers the line to the block log sink, which only ever tries its lock (`log/block_sink.rs:547`);
- it draws the line on the framebuffer progress console, when that is on (`fb/progress.rs:204`).

`write_bytes` (`:264`, SYS_WRITE's user output) does the same for the UART and the sink, and runs at IF=0
because it is reached from a syscall.

**Why the UART part is slow.**
- The `uart_16550` 0.3.2 crate's `init` programs divisor 3, which is 38400 baud 8N1 (`src/port.rs:79`).
- Its `send_raw` spins on LSR bit 5 before **every** byte (`src/port.rs:103-128`).
- The FIFO is enabled (FCR `0xC7`). In FIFO mode bit 5 means "transmit FIFO empty", so each byte waits a full
  character time and the FIFO never holds more than one byte.

**The figure.** The 21 ms per 80-byte line is **derived**: 80 bytes × 10 bits ÷ 38400 bit/s = 20.8 ms. It comes
from the code and the baud rate. **It has not been measured on any machine.**

**What would confirm it.** On a machine with a real 16550 at 0x3F8, read the TSC before and after the
`SERIAL` section of one print of a known length, and log the cycles with the TSC rate. Expected: about
`len × 260 µs`. A second measurement belongs on the Zenbook, where the same stamps should read close to zero
(section 3). Seat O's ~20 ms per line can't be split between the UART and the framebuffer as reported, so the
same instrumentation should stamp the two halves separately. That is step 0 of the build plan (section 11).

**What the cost does.**
- Interrupts on the printing CPU are off for the whole line.
- Every other CPU that prints spins on `SERIAL` with interrupts off.
- Every lock the caller holds stays held for the line.

**Why no gate has seen it.** QEMU's 16550 sets THRE immediately, so on the gate the cost is zero.

## 2. The design in one paragraph

A fixed byte ring (16 KiB, static) sits between the printers and the UART.
- **A print** formats its line into the ring under a short IRQ-safe lock: microseconds, not one character
  time per byte. It then pushes into the UART FIFO only what fits **without waiting**, and returns.
- **The rest drains later:** from the UART's transmit-empty interrupt (THRE, IRQ4), with the timer tick as the
  backstop. Each refill writes up to 16 bytes.
- **On a full ring,** a print drops its line and counts it. The count appears in the output as one marker line
  once there is room again.
- **Five kinds of print stay synchronous:** panic, the stopped world, the test exit, power-off and reset, and
  `serial_println_isr!`. Each drains the ring first, so ordering holds.
- **Kill-switch:** the feature is off by default. With it off, the code is today's, untouched.

## 3. Machines with a real UART and machines with none

**What we know.**
- `serial::init` (`:71`) programs COM1 on every machine, with no presence check.
- `send_raw` would spin forever if LSR bit 5 never read 1. So **on every machine that has booted and shown
  later output, bit 5 reads 1.** The Zenbook S14 and the Lenovo 80E3 both boot to the framebuffer console.
  Their runbooks list no COM port (`docs/runbook-baremetal-zenbook-s14.md:23`,
  `docs/runbook-baremetal-lenovo-80e3.md:24`), so on both the wait ends at once or after a bounded time.
  The M710q runbook also lists no serial port (`docs/runbook-baremetal-m710q-gen9-eu.md:31`).
- An I/O read that no device claims conventionally returns all ones, `0xFF` (see section 12 for the source).
  Bit 5 is set in `0xFF`, which would make the wait free.

**What we don't know.**
- We have never read LSR on those machines. So we don't know whether bit 5 is set because nothing decodes
  0x3F8 (the `0xFF` case), or because an embedded controller or Super I/O there emulates a UART that drains
  at some rate.
- We therefore don't know whether **we already skip the wait there.** It is likely, but nothing has shown it.
- Seat O's ~20 ms per line could include UART time if a hidden UART exists. Nothing we have can tell.

**What the design does about it.**
- **Probe at init.** Use the standard scratch-register test: write `0x5A`, then `0xA5`, to base+7 and read each
  back. Also check that LSR doesn't read `0xFF` with the line idle. Log one line:
  `uart: com1 present|absent (scr=.. lsr=..)`.
- **If absent,** skip the UART entirely from then on: no `outb` to a port nobody owns. The ring isn't used for
  the UART at all, since nothing drains it.
- **The log line is the measurement** that settles the unknown on the laptops: a photo of the boot screen
  answers it.
- **Kill-switch on:** today's unconditional init and per-byte wait.

## 4. Who drains the ring

| Drainer | When it runs | Throughput | Notes |
|---|---|---|---|
| **The print itself** (push-what-fits) | every print, after its copy | up to 16 bytes, only if THRE is set; never waits | QEMU always has THRE set, so with no pacing knob the gate drains everything inline, as today |
| **THRE interrupt** (IER bit 1, ISA IRQ 4 through the I/O APIC, `route_isa_irq` as for the i8042 at `drivers/ps2/i8042.rs:708`) | the FIFO went empty | the full line rate (16 bytes per interrupt, 3840 B/s) | primary on a real UART. The 16550 raises THRE only on the transition to empty, which is why the print's own push matters: it starts the chain |
| **Timer tick** (one `try_lock` per tick on one CPU, skipped if busy) | about 100 Hz | 16 bytes per tick, so about 1.6 KB/s, under the line rate | backstop for a lost or never-routed THRE interrupt (no MADT, or routing refused); keeps the ring moving, more slowly |
| **Synchronous drain** (`drain_all`) | panic, test exit, power, reset, stopped world | the line rate, waiting per byte as today | see section 6 |

**The idle path isn't a drainer.** An idle CPU halts and wakes on the tick or THRE anyway. Draining from idle
would add a third concurrent consumer for no extra throughput.

**There is one drain lock** (`DRAIN`, IRQ-safe, try-only for the THRE and tick drainers). It serializes
reading the ring and writing the UART. A THRE interrupt that finds it busy leaves; the holder will refill.

## 5. Ordering

1. **Between CPUs.** One ring, one write cursor, advanced under the producer lock (`RING`, an
   `IrqSafeMutex`). The order in the ring is the order the lock was taken. That is the same total order
   today's `SERIAL` lock gives; only the waiting moves.
2. **Within a line.** The whole formatted line is reserved and written under one hold of `RING`, so lines from
   different CPUs never interleave inside a line.
   - Today a line written with several `serial_print!` calls can interleave with another CPU between the
     calls. The ring keeps that unchanged.
   - Lines longer than the ring are cut at the ring size and the cut is counted.
3. **Interrupt context against normal context on the same CPU.** `RING` is IRQ-safe: interrupts are off while
   it is held. So an ISR's print can't preempt a holder on its own CPU (no CP-37 self-deadlock). It waits at
   most one copy on another CPU.
4. **Re-entrancy.** A `Display` impl that prints while formatting under `RING` would deadlock. Today's
   `SERIAL` has the same hazard. A per-CPU "inside the ring" flag makes the nested print drop and count
   instead.
5. **Panic against everything else.** The panic CPU drains what the ring already holds, then prints its own
   lines directly (section 6). Lines other CPUs add after the panic began are dropped. That matches today: the
   other CPUs halt at their next draw (`progress::halt_if_panicked_elsewhere`).
6. **Kernel against user output.** `write_bytes` goes through the same ring, so SYS_WRITE output and kernel
   lines keep one order, as they do today under `SERIAL`.
7. **Ring against the sink and the mirror.** They keep receiving the line at the moment of the print, as today
   (section 8). Their order matches the UART's because all three are fed by the same call in the same order.

## 6. What stays synchronous

| Path | Today | With the ring |
|---|---|---|
| Panic (`print_panicking`, `serial.rs:92`) | screen first, then `SERIAL` if free, else a raw handle | **First:** a bounded drain of the ring: try `DRAIN`; if a dead CPU holds it, read the ring without the lock, best effort, and mark the cut. **Then:** today's code unchanged. `PANICKING` is set first, so every later print takes the direct path |
| Fatal exception dumps (CP-109), NMI `dump` (`idt.rs:711`) | go through the panic path | unchanged (they panic first) |
| Stopped world (`print_stopped`, `:46`) | lock-free raw writes after K4 | K3 (before the stop) does `drain_all`; after K4, unchanged |
| Test exit (`test_harness.rs:45466` `debug_exit`) | `log::flush` then the exit port | `drain_all`, then `log::flush`, then the exit port. Every PASS and FAIL line reaches the host before QEMU quits |
| Power-off and reset (`acpi/power.rs`) | IF=0 prints, then the register writes | `drain_all` before the first register write. The reboot scenarios' matched lines leave before the reset |
| `halt_forever` on an error path | halts | `drain_all` (bounded) first when interrupts are off, because nothing else will drain |
| `serial_println_isr!` (watchdog dumps and TICKDIAG; `neo-test`, `power-control`) | UART only, synchronous | **stays synchronous.** These run when the machine may be wedged with every CPU at IF=0, where no drainer runs. It drains the ring first, so its line comes after what was already queued |
| Early boot, before the drainers exist | synchronous | synchronous: the ring turns on only after the tick and (where routed) IRQ4 are armed. A flag flips the mode once |

**Every synchronous wait is capped per byte** (the Linux 8250 rule): at most about 2 character times
(0.5 ms), then the byte is written anyway and a `stuck` counter goes up. A UART whose LSR never shows
"empty" then costs bounded time instead of hanging the panic or the exit. Today's `send_raw` has no cap.

**Bounding the synchronous drain on a real UART.** `drain_all` empties at most the 16 KiB ring: 4.3 s at 38400
baud. That's acceptable at exit, panic and power-off. Raising the baud rate is a separate decision, not this
one: the PL's capture tools must match, and no machine with a real UART is in use today.

## 7. Overflow

- **A producer never waits** (except in kill-switch mode). When the line doesn't fit:
  - it drops the whole line, never part of one;
  - it adds one to `DROPPED_LINES` and the length to `DROPPED_BYTES`;
  - it sets a flag.
- **The next print that fits** first writes a marker line: `[serial] dropped lines=N bytes=M`. So a drop is
  visible in the transcript, at the place it happened.
- **The counters are cumulative**, and readable by a scenario.
- **Ring size.** 16 KiB holds about 200 lines of 80 bytes. At the line rate that's a 4.3 s burst before any
  drop. It is a constant; the review may want 32 KiB.
- **Scenario matching.** A scenario that matches a line which was dropped will fail by timeout, and the drop
  marker in the log names why. With no pacing knob QEMU never drops, because every print drains inline.

## 8. The log sink and the framebuffer mirror

**Phase 1 (this design): the UART only.** The sink and the mirror keep being fed exactly as today.
- The sink never waits for its lock already. Its one synchronous cost is the block write when the 4 KiB
  staging fills, and that is test-only (the sink is installed only by `test_harness`).
- The mirror's cost is the separate fix 2 in the note.

**Phase 2 (a later THINK, named here so the ring is shaped for it):** the ring becomes the single log record,
with one read cursor per consumer: the UART, the mirror's drawer, the sink.
- A deferred mirror draws from its own cursor on a boot-console thread.
- A consumer that falls more than a ring behind loses lines and gets its own drop marker.
- That is the Linux shape (section 12).
- Phase 1 keeps it possible by giving the ring a consumer cursor type from the start. It won't share the ring
  until then.

## 9. Kill-switch, the pacing knob, and the scenario that would have caught this

**Kill-switch.**
- **The feature.** `serial-ring` is default off. With it off, `serial.rs` compiles to today's code. A host test
  asserts the off build's `_print`, `write_bytes` and `_print_isr` bodies are the pre-change ones (a
  `cfg`-split, not a mode flag).
- **The mode.** With the feature on, a boot-time mode `sync` makes every print call `drain_all` after its copy.
  That is today's behaviour: the copy only adds a memcpy.
- **The model test.** A host model of the ring with a fake UART checks:
  - sync mode emits exactly the input byte stream;
  - deferred mode, drained to empty, emits the same stream;
  - under forced overflow, it emits the same stream with whole lines removed and one marker in their place.

**The pacing knob** (`neo-test-uart-pace`, test-only).
- The UART back end models a 16-byte FIFO with a TSC deadline. Each byte costs `10 / 38400` s, computed from
  the measured TSC rate (`lapic_timer` `TSC_HZ`). LSR bit 5 reads set only once the deadline has passed.
- In kill-switch builds the knob makes today's code take real-hardware time. That is the control.
- QEMU then behaves like the OptiPlex-class UART the code was written for.

**The scenario** (`serial_print_tick_gap`, SMP=2, both knob builds).
1. CPU 1 takes a test spin lock and prints one 80-byte line while holding it, 20 times.
2. CPU 0 records, for each round, how long it waited for that lock.
3. CPU 1's timer ISR stamps each tick's TSC in a per-CPU array.
4. It ends with a summary line, and with a burst from both CPUs to check that every line arrived whole and in
   per-CPU order.

**Pass:**
- the largest gap between CPU 1's ticks is at most 2 periods;
- the largest lock wait is under 1 ms;
- every burst line is present, whole and ordered, or a drop marker accounts for it.

**Control:** the same scenario with `serial-ring` off and the knob on must fail on the tick gap. Expected:
about 21 ms, more than 2 periods at about 100 Hz.

## 10. Concurrency pitfall consultation (`docs/concurrency-pitfalls.md`)

| CP | Trap | This design | Discriminator |
|---|---|---|---|
| CP-2 / CP-3 | IF-off spin awaiting a resource this CPU must service; IRQ-safe lock held across a cross-CPU wait | **Guards.** Today's `_print` is close to this shape (IF=0 for 20 ms, other CPUs spinning with IF=0). The ring holds `RING` only for a copy and never waits on the UART under it | `serial_print_tick_gap` |
| CP-37 | One lock taken both preemptibly and at IF=0 ⇒ same-CPU deadlock | **Guards.** `RING` and `DRAIN` are IRQ-safe (always IF=0 while held). The sink keeps its never-wait rule | review: no plain `Mutex` on the path |
| CP-71 | A log flush waiting on `SINK` from an IF=0 path | **N/A, unchanged.** The sink isn't touched in phase 1; stage-only sections keep working | existing `admission_park_kill_sink_held` |
| CP-72 | Edge-triggered ISR that returns with the condition still asserted | **Introduces, guarded.** THRE is a level condition read through IIR. The ISR reads IIR until "no interrupt pending" before EOI, and refills before returning | a QEMU scenario with IRQ4 routed: a 1 MB burst arrives whole |
| CP-75 | Level-triggered line EOI'd while the device asserts | **Guarded** the same way (ISA IRQ 4 is edge on the I/O APIC unless the MADT overrides; both cases handled by reading IIR to idle) | same |
| CP-76 | I/O APIC index/data pair written by two contexts | **Guarded** by reusing `route_isa_irq`, which already serializes | existing |
| CP-105 | Stopping CPUs: a lock a parked CPU holds | **Guards.** K3 drains, the stopped world never takes `RING`/`DRAIN`, and `print_stopped` stays lock-free | `ot90_stop_wedged` (existing) runs with the feature on |
| CP-109 | A fatal trap that prints before it panics | **N/A, unchanged.** The panic path takes `DRAIN` only by try, then reads without it | `fb_gp_holding_serial` and a new `fb_gp_holding_ring` (fault while holding `RING`) |
| CP-115 | Lock taken from an ISR, then held for slow work | **Guards.** The THRE ISR and the tick only `try_lock` `DRAIN` and write at most 16 bytes under it, never waiting on LSR | review; the tick-gap scenario covers the tick |
| CP-9 / CP-11 | Ordering of cursors | **Guarded by the lock.** No lock-free cursor in phase 1 (both cursors move under `RING` or `DRAIN`, and the drain reads the write cursor under `RING` for a snapshot). A lock-free MPSC ring like Linux's is deliberately not taken: the hold time was the problem, not the lock | host model test, plus a 4-CPU burst scenario |
| New | Re-entrant print while formatting under `RING` | **Introduces, guarded** by the per-CPU in-ring flag (drop and count) | host test with a `Display` that prints |
| New | A real-UART-only path the gate never runs | **Introduces, guarded** by the pacing knob, which makes QEMU run the deferred path | the knob builds in the gate |

## 11. Build plan (after review)

0. **Instrumentation first, no behaviour change.**
   - TSC stamps around the UART half and the mirror half of `_print`, under `neo-test`.
   - The UART presence probe line.
   - These settle section 1's and section 3's unknowns on whatever machine runs next.
1. **The ring itself:**
   - the ring, `RING`, push-what-fits, the tick drainer, `drain_all`, the overflow marker;
   - the synchronous paths in section 6;
   - the kill-switch and the host model test;
   - the knob and `serial_print_tick_gap` with its control.
2. **The THRE interrupt** through the I/O APIC, with the CP-72/75 burst scenario.
3. **Phase 2:** the mirror as a ring consumer. A separate THINK.

Each step is `full-alone` (the print path is core). It gets a cross-family review of the SMP seams (`RING` and
`DRAIN` under the panic, stop and ISR paths).

## 12. Prior art

I read these on 2026-12-13, for the principle only; no code is copied. Source: the raw files from each project's
public mirror. GitHub commit logs weren't reachable from here, so the per-repository last-commit dates are a
release or news date where I couldn't see a commit. Rows marked *unconfirmed* are not verified.

| Project | Normal output | Panic | Overflow | License | Alive? (date seen) | What we take |
|---|---|---|---|---|---|---|
| **Linux printk** (`kernel/printk/printk.c`, `printk_ringbuffer.c`, `nbcon.c`) | A lockless record ring (5.10). Consoles print from it, either through `console_unlock` with a hand-off to a spinning waiter, or through per-console printer threads (`pr/<name>`, nbcon, 6.12) | `console_flush_on_panic` ignores the console lock and flushes atomically (`nbcon_atomic_flush_pending`) | The ring overwrites the oldest records. Each console counts the gap and prints `** N printk messages dropped **` (printk.c:2996) | GPL-2.0-only: **read only, never copy** | mainline at 7.4-rc6 (Makefile, 2026-12-13) | the per-consumer cursor and the visible drop count (sections 7, 8); panic flushes ignoring the normal lock (section 6) |
| **Linux 8250 console** (`drivers/tty/serial/8250/8250_port.c`) | Polls LSR per character, with a **bounded** wait (`wait_for_lsr`: about 2 frame times, or 10 ms, then writes anyway). Bails out of startup when LSR reads `0xFF`: "there's likely no UART here" (:2358) | through nbcon atomic | — | GPL-2.0: read only | same tree | **cap the per-byte wait** in `drain_all` and the sync paths, so a stuck UART costs bounded time (added to section 6); treat `LSR == 0xFF` as absent (section 3) |
| **FreeBSD** (`kern_cons.c`, `subr_prf.c`, `subr_msgbuf.c`, `uart_dev_ns8250.c`) | Console output is **synchronous**: `cnputc` per console. `ns8250_putc` polls THRE with a cap of about 1 s. Kernel messages also go to `msgbuf`, a circular byte buffer. tty output is interrupt-driven | synchronous; console redirection bypassed when panicked | msgbuf overwrites silently (a wrap flag, no count) | BSD-2-Clause / BSD-3-Clause | 15.0-RELEASE, 2025-12-02 (per-file commit date unconfirmed) | the split: interrupt-driven TX for normal output, polled for the console of last resort |
| **Hermit** (hermit-os/kernel, `src/console`) | `_print` locks the console. In nonblocking mode it `try_lock`s and, on failure, writes into a 512-byte deferred buffer that the next printer flushes. UART through `uart_16550`, polled TX | force-takes the lock (unchecked guard) | dropped when the deferred buffer is busy or full; **no count** | MIT OR Apache-2.0 | crate 0.14.0; last commit date unconfirmed | "the next printer drains", our push-what-fits; and the lesson to count what we drop |
| **Asterinas** (OSTD `arch/x86/serial.rs`) | `uart_16550` 0.10 behind a spin lock with local IRQs off; `send` spins until there is room. COM1 only if the command line enables the early console; if `init` reports no device, the port is left unset | unconfirmed | none (synchronous) | MPL-2.0 (same as ours) | 0.19.0, 2026-10-13 | **skip the UART when init finds no device** (section 3) |
| **Redox** (`src/arch/x86_shared/debug.rs`, `src/log.rs`) | Locks the port and spins on `OUTPUT_EMPTY` with no cap. A separate 1 MiB in-memory log for user space. Loopback test at init | unconfirmed | the log discards the oldest silently | MIT | monthly reports through 2026-09 | the presence test at init |
| **Theseus** (`kernel/serial_port_basic`) | spins on THRE with no cap; interrupt-driven *receive* only | none found | early buffer prints a truncation notice | MIT | last commit unconfirmed | nothing beyond the above |
| **`uart_16550` crate** (rust-osdev) | Newer releases (0.10.0, CHANGELOG 2026-12-07) add `check_present()` (scratch register) and a loopback test, and `init` returns `DeviceNotPresent`. We are on **0.3.2**, which has neither | — | — | MIT OR Apache-2.0 (compatible) | 0.10.0, 2026-12-07 | either bump to 0.10 (its API changed, so a separate small change with its own review) or do the same scratch test ourselves; open question 5 |

**What none of them do, and we must:** keep the gate's serial evidence exact. Linux comes closest: records are
whole and drops are counted. That is why section 7 drops whole lines and writes a marker.

## 13. Open questions for the review

1. Ring size: 16 KiB or 32 KiB.
2. Whether `write_bytes` (user output) should have its own drop counter. A chatty app could otherwise crowd out
   kernel lines.
3. Whether to raise the baud rate. Out of scope here, but it is the other lever: 115200 is a third of the cost
   and is the usual capture default.
4. Whether the presence probe should also gate the framebuffer-mirror decision on the laptops. Probably not:
   they are separate facts.
5. Whether to do the presence probe and the capped wait ourselves, or to move to `uart_16550` 0.10, which has
   `check_present` (section 12). The bump touches every caller of the crate, so it would be its own change.

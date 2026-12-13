<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: a bounded ring for kernel serial output (fix 1 of the prints-under-locks note), r2

**Seat:** J. **Date:** 2026-12-13. **Base:** `main` 938220d9a.
**Status:** design only, revision 2. No build until it is reviewed again.

**r2** answers relay 902 (`Plans/RETURN-2026-12-13-serial-print-ring-think-chad.md`, FAIL), item by item. The
map from each item to the section that answers it is in section 15.

**Background:** `Plans/NOTE-2026-12-13-prints-under-locks.md`.
**Prior-art survey:** section 13.

**Class:** core.
- **Why core:** the print path is used by panic, by every interrupt handler that logs, and by every scenario's
  serial evidence.
- **Gating:** each build step is `full-alone`.
- **Review:** the concurrency pitfall bank (section 12) applies, and the SMP seams need a cross-family review.

## 1. The problem, and what is known versus derived

**Today.** `serial::_print` (`drivers/console/serial.rs:177`) does three things for each print call:
- it writes the formatted call to COM1, with `SERIAL` held and interrupts off for the whole call (`:191`);
- it offers the call to the block log sink, which only tries its lock (`log/block_sink.rs:547`);
- it draws the call on the framebuffer mirror, when that is on (`fb/progress.rs:204`).

`write_bytes` (`:264`, SYS_WRITE's user output) does the same for the UART and the sink. It runs at IF=0 because
it is reached from a syscall.

**Why the UART part is slow.** In `uart_16550` 0.3.2:
- `init` programs divisor 3: 38400 baud, 8N1, FIFO enabled (`src/port.rs:70-95`);
- `send_raw` polls LSR bit 5 before every byte it puts on the wire (`:103-130`);
- in FIFO mode, bit 5 means "transmit FIFO empty", so after the first byte each byte waits about one character
  time;
- `send` expands BS and DEL into three wire characters each (`:103-112`).

**The figure is an approximate cost, not a bound and not a measurement.**
- One wire character is 10 bits at 38400 bit/s: **260.4 µs**. 80 wire characters is **20.8 ms**.
- The real duration of one call differs:
  - an empty transmitter starts with headroom (the first byte doesn't wait);
  - BS and DEL cost three characters each;
  - another CPU may additionally wait behind earlier printers.
- Nothing here has been measured on any machine.

**What would confirm it.** On a machine with a real 16550 at 0x3F8:
- read the TSC before and after the `SERIAL` section of one call with a known wire length;
- log the cycles with the TSC rate;
- expect about `(wire_len − 1) × 260 µs`.

Step 0 of the build (section 14) adds these stamps, separately for the UART half and the mirror half. That would
also split Seat O's ~20 ms per line into its two parts.

**What the cost does.**
- **On this CPU:** interrupts are off for the whole call.
- **On other CPUs:** any of them printing spin on `SERIAL` with interrupts off.
- **For the caller:** every lock it holds stays held for the whole call.

**QEMU.** Its 16550 sets THRE immediately, so this wait is near zero there. "Zero" is shorthand: each `outb` is
still a VM exit, and the host back end can apply back-pressure.

## 2. The design in one paragraph

1. **Formatting happens first, with no lock held.** A print call formats into a bounded stack buffer (a
   *record*).
2. **Commit is a short copy.** The record is copied into a 16 KiB ring under a short IRQ-safe lock (`RING`),
   with a bounded wait. Admission is by class: kernel, user, or marker.
3. **Push what fits.** The printer then tries (never waits for) the drain lock (`DRAIN`). If it gets it, it
   pushes queued bytes to the UART while THRE is set, within a byte budget.
4. **Draining.** The rest leaves through a tick drainer on the BSP. Step 2 adds the THRE interrupt.
5. **Overflow.** A record that doesn't fit is dropped whole and counted. One marker per drop episode appears in
   the transcript, emitted by the consumer even if no other print ever comes.
6. **Oversized calls.** A call too big for one record is written synchronously, without loss.
7. **The terminal fence.** Every terminal path (test exit, power, reset, halt, panic, NMI) goes through one
   function, `serial::finish(kind)`:
   - it claims the transcript and freezes admission;
   - it drains what was committed, with bounds;
   - it waits for the transmitter to be empty (TEMT);
   - it never reopens.
8. **Kill-switch.** The `serial-ring` feature is default off; off is today's code.

## 3. Machines with a real UART and machines with none

**What we know.**
- `serial::init` (`:71`) programs COM1 on every machine, with no presence check.
- `send_raw`'s wait has no cap. A boot that reaches later output therefore proves that **those earlier polls
  completed**, nothing more.
- The Zenbook S14 and the Lenovo 80E3 boot to the framebuffer console. Their runbooks list no COM port
  (`docs/runbook-baremetal-zenbook-s14.md:23`, `docs/runbook-baremetal-lenovo-80e3.md:24`), and neither does
  the M710q's (`docs/runbook-baremetal-m710q-gen9-eu.md:31`).

**What we don't know.**
- None of this proves what COM1's LSR returns on those machines.
- If nothing decodes the port, the read is all ones. Linux's 8250 driver treats `LSR == 0xFF` as "likely no UART
  here" (section 13), and that value has bit 5 set, so the wait is free.
- A hidden UART, emulated by an embedded controller or a Super I/O, could still impose the per-byte wait.
- So **we don't know that the wait is skipped there.**
- Seat O's ~20 ms per line could include UART time.

**The presence probe** (at `init`, before the first print).
1. Save the scratch register (base+7).
2. Write `0x5A` and read it back, then `0xA5` and read it back.
3. **Restore the saved value.**
4. Read LSR.
5. Classify:
   - **absent:** either readback fails, or LSR reads `0xFF`;
   - **present:** otherwise.

**When the UART is absent:**
- the kernel never writes COM1 again;
- the ring isn't used for the UART;
- the sink and the mirror keep getting every line.

**The result is a normal print** (`uart: com1 present|absent scr_ok=.. lsr=..`), so it reaches the sink and the
mirror even when the UART is absent. On the laptops the boot screen shows it.

**Limits of the probe.**
- A photo of "present" says a UART answers. It doesn't measure that UART's latency: the step 0 stamps do.
- The probe doesn't decide the mirror. The mirror stays on or off as today, independent of UART presence.

**Kill-switch on:** today's unconditional init and uncapped wait.

## 4. Records, the ring, and who owns which bytes

**A record** is the bytes of one print call. That is the existing atomic unit: one `serial_print!`, one
`serial_println!` or one `write_bytes` call. A call may hold zero, one or several newlines.
- **What the ring promises:** a record reaches the UART contiguous, with no other record's bytes inside it.
- **What it doesn't promise:** logical lines built from several `serial_print!` calls can interleave with other
  CPUs between the calls, as they can today.

**Formatting.**
- `_print` formats once, into a 512-byte stack buffer, **before any lock**.
- If the format fails, nothing is published.
- `Display` code runs exactly once, with no lock held.
- A print that `Display` makes while formatting simply makes its own record, which commits first. No lock is
  held, so there's no deadlock and no recursion flag is needed.

**Oversized calls** (the formatted call overflows the 512-byte buffer).
1. The writer switches to the synchronous path. It takes `DRAIN` with a bounded wait (section 6).
2. It drains the backlog that was committed before.
3. It writes the buffered prefix.
4. It streams the rest of the same formatting pass straight to the UART. That is still one `Display` execution.
5. It releases `DRAIN`.
- **Cost:** this is today's cost, and only for oversized calls. They are counted (`oversized_records`).
- **Lock rule:** producers never wait for `DRAIN`, so none waits behind this.
- **User output:** `write_bytes` buffers over 512 bytes are cut into 512-byte records. A user write over 512
  bytes can therefore interleave with another CPU at those boundaries. Today it can't.
- **Bound:** if `DRAIN` can't be taken within its bound, the call is dropped and counted (`contended_records`).

**Ring layout.**
- 16 KiB of bytes.
- Two monotonic `u64` cursors: `head` (end of committed bytes) and `tail` (end of consumed bytes). The index is
  `cursor % SIZE`.
- Each record is stored with a 4-byte header: length (u16), class (u8: kernel, user, marker), flags (u8).

**Ownership** (the shared-memory contract).
- **Producers (one at a time, under `RING`)** own the free space: from `head` up to `tail + SIZE`.
- A producer:
  1. reads `tail` (Acquire);
  2. checks space, including reserves (section 9);
  3. copies header and bytes;
  4. then stores `head` (Release).
- Nothing is visible to the consumer before that store.
- **The consumer (one at a time, under `DRAIN`)** owns the committed bytes from `tail` to `head`.
- The consumer:
  1. reads `head` (Acquire);
  2. sends whole records;
  3. stores `tail` (Release) after each record it has fully handed to the UART.
- A record is partly transmitted only inside one `DRAIN` hold. The consumer keeps a private "offset into current
  record". If `DRAIN` is released mid-record (budget), that offset is kept with the lock state, and the next
  consumer resumes the same record. Nothing else can be sent to the UART in between, because only the `DRAIN`
  holder writes the UART.
- **Cursor writers:** `head` is written only under `RING`, and `tail` only under `DRAIN`. Neither side ever
  writes the other's bytes.

**The two locks.**
- Both are IRQ-safe: IF is off while either is held.
- **One lock order:** `DRAIN` may be taken first and `RING` second (the marker claim, section 9). A producer
  **releases `RING` before it tries `DRAIN`.** Nothing takes `DRAIN` while holding `RING`.

**Producer acquisition of `RING`.**
- It spins with `try_lock` for at most `RING_SPIN` (16 µs by TSC; an iteration count before the TSC rate is
  known).
- A holder only copies at most 516 bytes, so that bound is generous.
- On exhaustion the record is dropped and counted (`contended_records`).
- This is a stated bounded wait, not "never waits".

## 5. Who drains, and when the ring turns on

| Drainer | Runs | Work per run | Notes |
|---|---|---|---|
| **The printer** (push-what-fits) | after its commit, if `try_lock(DRAIN)` succeeds | while THRE is set: write up to 16 bytes, re-check THRE; stop at `PUSH_BUDGET` bytes | `PUSH_BUDGET` = max(512, this record's size). On QEMU, THRE is always set, so each print sends at least its own size plus backlog: the ring can't grow from prints alone. Relay 902's 256-records-in-an-IF-off-section case then stays empty. On a real UART the loop stops after one 16-byte FIFO load |
| **Tick drainer** (BSP only, CPU 0) | each timer tick on CPU 0: `try_lock(DRAIN)`, skipped if busy | one FIFO load (16 bytes) if THRE is set | the backstop; about 1.6 KB/s at about 100 Hz, below the 3.84 KB/s line rate. Before step 2, sustained logging above 1.6 KB/s on a real UART **will** overflow; it is counted and tested (section 11) |
| **THRE interrupt** (step 2 only) | IRQ 4, routed at boot on the BSP | section 6 | full line rate |
| **`finish`** | terminal paths | section 8 | bounded |

**When ring mode turns on** (`MODE: Sync → Ring`), all of the following must hold:
- the BSP's timer tick has been **seen to advance** (the CP-69 "tick trusted to exist" check: two increments of
  `TICKS` observed);
- the presence probe found a UART;
- the build has `serial-ring`.

Until then, and forever if a timer never arms, every print takes the **sync path** (section 10). A machine whose
CPU 0 stops taking ticks later loses the backstop. Section 12 lists that, with the abandonment bound the
terminal paths use.

**Lost-kick race.** Two failures could strand bytes:
- a printer commits and fails `try_lock(DRAIN)` because a consumer holds it;
- the consumer has already read `head` and is about to release.

The defence:
- a failed printer sets `KICK` (an atomic flag);
- a consumer, after releasing `DRAIN`, re-checks `KICK` and `head`, and retries `try_lock` once if bytes are
  waiting.

At worst a record waits one tick.

## 6. The THRE interrupt (step 2), and the receive side

**Init order.** On the BSP, before any AP starts:
1. the crate's `init`;
2. the probe;
3. `route_isa_irq(madt, 4, VECTOR)`.

`route_isa_irq` is boot-time and BSP-only (`arch/x86_64/ioapic.rs:135-161`), with no lock for the
`IOREGSEL`/`IOWIN` pair. IRQ 4 is routed under that same invariant and never later. If routing is refused (no
MADT), the system stays tick-only.

**IER.**
- The crate's `init` writes `IER = 0x01` (receive data available) (`src/port.rs:94`). In ring mode the design
  writes `IER = 0x00` at routing time: no receive interrupt.
- `serial-stdin` reads by polling (`try_read_byte`, `serial.rs:284`), so it needs no RX interrupt either.
- **Builds with `serial-stdin` never enable THRE interrupts.** They are tick-only, so no RX cause can ever be
  pending in the ISR.
- `IER.THRE` (bit 1) is set only by a `DRAIN` holder that leaves bytes queued after its push. It is cleared by
  the consumer that empties the ring:
  1. clear `IER.THRE`;
  2. re-read `head` (Acquire);
  3. if bytes arrived, set it again and push.

  So the empty-ring and new-commit race always ends with either bytes pushed or `IER.THRE` set.
- Line-status (bit 2) and modem-status (bit 3) are never enabled.

**The ISR** (bounded).
1. `try_lock(DRAIN)`. If it is busy, EOI and leave; the holder will refill.
2. Read IIR **once**. Only THRE can be the cause, because RX, line status and modem status are not enabled. If
   IIR shows another cause, count it, mask by writing `IER = 0`, and leave the rest to the tick.
3. Write at most one 16-byte FIFO load. Writing THR clears the THRE cause.
4. If the ring is now empty, clear `IER.THRE` (with the re-check above).
5. Release `DRAIN`, then EOI.

**The bound.** At most 16 bytes and two register reads per interrupt, never a loop. That keeps CP-115's hold
bound even with a fast UART and sustained producers.

**Lost interrupts.** IRQ 4 is edge-triggered unless the MADT overrides it. A THRE edge lost to a masked window is
recovered by the tick (CP-72 is accepted with that backstop, and counted as `thre_backstop_drains`).

## 7. Ordering

1. **Between CPUs.** `RING` linearises commits; the single serialised consumer sends records in commit order.
   This is the same total order `SERIAL` gives today, at record granularity.
2. **Within a record.** Contiguous (section 4).
3. **Interrupt context on the same CPU.** Formatting holds no lock. `RING` and `DRAIN` are IRQ-safe, so a
   maskable interrupt can't preempt their holder on that CPU. That does **not** cover NMI, faults, or a stopped
   remote owner: those use the terminal paths (section 8), which never wait unboundedly for either lock.
4. **Kernel and user output** share the ring, and so share one order, as today.
5. **UART against the sink and the mirror.** **The orders can differ across CPUs, as they can on `main` today.**
   - A CPU can commit A to the ring, then pause before feeding the sink and mirror.
   - Meanwhile CPU B commits B and feeds the sink first.
   - The UART then shows A, B while the sink and mirror show B, A.

   Phase 1 keeps today's behaviour and states it; phase 2 (section 10) makes them consumers of the same ring.
6. **Panic and NMI.** One terminal owner; nothing else writes (section 8).

## 8. Ending a transcript: `serial::finish(kind)`

Every scenario's evidence is its serial transcript, so every terminal path closes the transcript the same way.

**The kinds:**
- `Exit`: every test exit-port write;
- `Power`: power-off, at K3;
- `Reset`: the reset chain;
- `Halt`: an error `halt_forever`;
- `Panic`;
- `Nmi`/`Fatal`: fatal-trap diagnostics that don't go through panic;
- `Emergency`: a trap inside a trap hook, or a known-held lock.

**`finish(kind)`, in order:**

1. **Claim.** CAS `TERMINAL` from `None` to `(this_cpu, kind)`.
   - **If this CPU already owns it:** continue (idempotent; a `Halt` after an `Exit`, for example).
   - **If another CPU owns it:** this CPU doesn't write. Exit, power and reset callers halt here (the owner is
     ending the run). A panic that loses the claim halts too; the first terminal owns the transcript.
2. **Freeze.** From this store on, `_print` and `write_bytes` on **other** CPUs check `TERMINAL` and, if it is
   set, drop and count (`after_close_records`). They never touch the UART, so they can't reopen the transcript
   or corrupt the owner's lines.
   - **Mid-copy producers:** the check is made under `RING`, after taking it. A producer that copies past the
     freeze would otherwise slip a record in.
   - **The fence.** `finish` then takes `RING` once, with a bounded wait (`FINISH_RING_WAIT`, 1 ms). That
     guarantees no copy is in flight.
   - **Then it captures `H = head`.** If `RING` doesn't come free in time (a wedged or stopped holder), `H` is
     read anyway. A record possibly mid-copy beyond it is abandoned, and the marker says so (`inflight=1`).
3. **The owner's own later prints.**
   - These are prints on the owning CPU after the claim: the PASS/FAIL frame, power-path lines, panic lines.
   - They go **synchronously** through the terminal writer: capped per-byte waits, no `RING`, no `DRAIN`, no
     `SERIAL`. They come after the drained backlog.
   - So the final evidence line, made after `finish`, can't be dropped by overflow.
4. **Drain to `H`.** Take `DRAIN` with a bounded wait (`FINISH_DRAIN_WAIT`, 10 ms).
   - **If held by this CPU** (a fault inside a drain): treat as not available.
   - **If acquired:** send records from `tail` to `H`, **stopping at `H`**. Later commits can't exist after the
     freeze, so the work is bounded by `H − tail` ≤ 16 KiB.
   - **If not acquired:** abandon the backlog. Write a marker directly: `[serial] closed: backlog abandoned
     bytes=N` (N = `H − tail`, read with Acquire). **Never read ring bytes without owning `DRAIN`:** a busy lock
     doesn't prove its owner dead.
5. **Per-byte cap.** Every wait in `finish` and the terminal writer is capped at `BYTE_CAP` = 2 character
   times (0.52 ms; Linux's `wait_for_lsr` rule).
   - Then the byte is written anyway, and `stuck_bytes` counts it. That is best effort, not proof the byte
     arrived.
   - **Total-time bound:**
     - a healthy UART: about 4.27 s for a full 16 KiB backlog;
     - a stuck UART: about 8.5 s;
     - plus the final records and the marker.
6. **The closing line.** One line: `[serial] closed kind=<k> dropped_kernel=r/b dropped_user=r/b
   after_close=n stuck=n` (cumulative). Existing matchers ignore it; a scenario may read it.
7. **TEMT.** Before returning, wait for LSR bit 6 (transmitter empty: FIFO and shift register), bounded by
   `17 × BYTE_CAP`.
   - THRE alone would let the exit or reset cut the last FIFO load.
   - Lines the owner prints after `finish` returns get their own TEMT wait before the irreversible action:
     `finish` is called again, which is idempotent and only waits for TEMT.

**Where it is called.** Each terminal call site and its timing:

| Call site | When `finish` runs |
|---|---|
| `write_debug_exit_port` (`test_harness.rs:45440`), the choke point under all four exit-port writes: `debug_exit` (`:45466`), the two direct exits in `pass_q7c_*` (`:13758`, `:13773`), the trap-in-trap exit (`:11500`) | inside the function, before the `out`: `finish(Exit)` |
| The trap-in-trap path (`:11487-11501`) | `finish(Emergency)` **before** its raw writes; `Emergency` takes the bounded-wait branch, since this CPU may hold `RING`. Its raw `SerialPort::new(0x3F8)` writes then become terminal-writer calls |
| Power, K3 (`acpi/shutdown.rs`, where `log::flush` runs today) | `finish(Power)`. Main prints after K3 and before the stop (`:233-300`), and those owner lines go synchronously. Other CPUs' later prints are dropped and counted, never queued, so K4 stopping them loses nothing that was promised. After K4, `print_stopped` stays lock-free and never touches the ring. A wedged owner of `RING`/`DRAIN` before K3 is handled by step 2/4's bounded abandonment |
| Reset chain (`acpi/power.rs`) | `finish(Reset)` before the first reset register write. The deliberate triple-fault step's `serial_println_isr!` (`:401-403`) becomes a terminal-writer line after it |
| `halt_forever` on error paths (`arch/x86_64/mod.rs:123`) | its first instruction is `cli` whatever the caller's IF, so callers on error paths call `finish(Halt)` **before** it. `halt_forever` itself isn't changed (it is also the idle loop and the NMI tail) |
| Panic (`panic.rs:30`) | `finish(Panic)` first, in **all** builds with `serial-ring`, not only `fb-progress-console` (today `enter_panic` is gated, `panic.rs:34-49`) |
| NMI and fatal traps (`idt.rs:1421-1429` → `dump`, `:711`, which uses `serial_println!` and halts without panicking) | `dump` calls `finish(Nmi)`, then prints through the terminal writer. With an NMI arriving while this CPU holds `RING` or `DRAIN`, the bounded waits in steps 2 and 4 time out and abandon: no deadlock, and the NMI diagnostic itself is written |

**Limits, stated.**
- **No fence can run:** an unexpected triple fault, an external hardware watchdog reset, or the host timeout
  killing QEMU without the guest's help (`tools/xtask/src/main.rs:23209-23218`). The queued tail can be lost.
  Timeout evidence and crash tails stay best effort.
- **The software watchdog's own explanation** (`wake_trace` dumps) is written synchronously by the critical path
  (section 9), so it doesn't depend on a later drain.
- **A thread killed after its commit:** its record is in the ring, owned by the consumer, and survives.
- **A thread killed before commit:** it has no delivery guarantee. No reservation is ever left open, because a
  commit is one `RING` hold at IF=0 and kills are delivered only at syscall return or by an IPI to ring 3.
- **No borrowed buffer outlives the call:** the record is copied.
- **Nothing manufactures a PASS.** An exit code or a drop count is never evidence. Scenarios still match their
  exact tokens, for example both the PASS and INFO proof lines at `tools/xtask/src/main.rs:23870-23881`.

## 9. Overflow, admission classes and the drop marker

| Class | Producers | May use |
|---|---|---|
| **user** | `write_bytes` | up to 12 KiB of occupancy |
| **kernel** | `_print` | up to 16 KiB − 256 B |
| **marker** | the consumer, or the first producer after a drop | the last 256 B |

**Critical output never competes:** the terminal writer (section 8) and the critical path below bypass
admission.

**Drop episodes.**
- The first drop after a clean state starts an episode.
- Per-class counters (records and bytes) count from then on, alongside cumulative totals:
  - `kernel` and `user`;
  - `contended` (`RING` spin exhausted);
  - `after_close`;
  - `oversized`, which counts calls written synchronously, not drops.
- **One marker per episode:** `[serial] dropped kernel=r/b user=r/b contended=r (episode); total
  kernel=r/b user=r/b`.
- **Where the marker lands:** after every record accepted before the episode, and before the next accepted
  record.
- **How it lands there.** Whoever comes first takes `RING`, sees `EPISODE_OPEN`, commits the marker from the
  marker reserve, and closes the episode:
  - **a producer:** it then commits its own record;
  - **the consumer** (flood-then-silence): when it finds the ring drained to `head` with `EPISODE_OPEN` set, it
    takes `RING` (lock order `DRAIN` → `RING`).
- **Never mid-record:** the consumer sends only whole records after any partial one.
- **What a marker says:** it identifies loss and its size, not its cause or which records were lost.

**The critical path** (`print_critical`). Two callers use it, both in `neo-test`:
- the wake-trace watchdog dumps (`sched/wake_trace.rs`);
- `serial_println_isr!` (`neo-test` and `power-control`).

What it does:
1. `try_lock(DRAIN)` for at most 1 ms.
2. **If acquired:** drain the backlog to the current `head` (a snapshot), with a separate emergency budget of
   4 KiB. Then write its own record. **Ownership is held across both,** so no consumer or direct writer
   interleaves.
3. **If the backlog is over the budget:** abandon the excess with a marker, then write.
4. **If `DRAIN` isn't acquired:** write the record directly through the terminal writer and count
   `critical_unordered` (its bytes may interleave with the holder's FIFO load). The diagnostic wins over order,
   because it may be the last thing the machine says.

**The cost is stated:** a watchdog dump at 38400 baud freezes that CPU's interrupt service for up to about 1 s
(4 KiB). It is test-only.

**Ordinary errors stay ordinary records.** Making every error synchronous would bring back the hot-path cost.

## 10. The sink, the mirror, the kill-switch and sync mode

**Phase 1 leaves the sink and the mirror as they are.** They are fed from `_print` exactly as today. Their order
relative to the UART can differ across CPUs, as today (section 7, item 5).

**Phase 2** is a later THINK:
- the ring becomes the record store, with one cursor per consumer;
- the mirror's drawer moves to a thread;
- each consumer gets its own drop count (Linux's shape).

**Kill-switch.**
- **Off** (the default): `serial-ring` off compiles `serial.rs` exactly as today. A host test checks that the
  cfg split leaves the legacy bodies byte-identical: `_print`, `write_bytes`, `_print_isr`,
  `print_except_progress`, `print_stopped`, `print_panicking`, `try_read_byte`.
- That checks the split, not behaviour. Behaviour is covered by the model and the scenarios below.

**Sync mode.**
- **What it is:** the runtime mode before ring mode turns on (section 5), and selectable at boot for comparison.
- **What it does:** it calls the **legacy writer**, the same function as the off build (`SERIAL` lock, per-byte
  poll, `send`'s BS/DEL expansion), and never puts content in the ring. Only `finish` is added at terminal paths.
- **The equality claim, now narrower and true:** for the same sequence of calls, sync mode emits the same wire
  bytes as the off build, because it is the same writer.
  - Oversized calls, concurrent enqueues and ring capacity don't arise: sync mode never enqueues.
  - The one difference is `finish`'s closing line and TEMT wait at terminal paths. The comparison strips the
    closing line.
- **Switching from sync to ring:** the switch is one store, done before APs start (section 5), so no call
  straddles it.

**The host model test** (`serial_ring_model`). The ring, admission, the consumer, `finish` and a fake UART are
modelled in host Rust. It compares against **the legacy wire stream**: the input with `send`'s BS/DEL expansion.
Cases:
- NUL bytes;
- invalid UTF-8 in user bytes (the UART gets raw bytes; the sink, as today, only valid UTF-8);
- wrap of the cursor and of a record across the ring end;
- several calls per line;
- simultaneous producers, as an interleaving model;
- a synchronous insertion (critical, oversized) between queued records;
- terminal finish with a backlog;
- the four overflow cases in section 11.

**What the model doesn't prove:** that the kernel uses the same rules. The scenarios check the kernel.

## 11. The pacing knob, the tick-gap scenario, and the suite

**The pacing knob** (`neo-test-uart-pace`, `neo-test` only).
- It is a model of LSR, inside the UART back end.
- A 16-byte FIFO occupancy is modelled with TSC deadlines: one wire character = `10/38400` s at the verified TSC
  rate.
- LSR bit 5 reads set only when the modelled FIFO is empty; bit 6 also needs the modelled shift register empty.
- Real bytes are still written to QEMU at once, so the host transcript is unchanged.
- **The clock rule:** the knob **refuses** to run without a verified nonzero TSC rate. Main allows
  `lapic_timer::tsc_hz() == 0` (`lapic_timer.rs:61-66,101-105`). When the rate is zero, the scenario FAILs with
  `reason=no_verified_tsc_rate`. It is never skipped or treated as a pass.
- **Scope:** this knob paces **polling and the tick backstop** only. It doesn't raise interrupts.

**The THRE interrupt test** (step 2, separate).
- `neo-test-uart-pace-irq` extends the model with IIR and IER.
- When the modelled FIFO empties with `IER.THRE` set, the tick handler sends a self-IPI to IRQ 4's vector.
- The ISR then reads the modelled IIR.
- A test with THRE interrupts and the tick backstop disabled then fails if THRE handling is broken, instead of
  being hidden by the tick.

**`serial_print_tick_gap`** (SMP = 2; no sink installed; no `fb-progress-console`; no ISR prints).
- **Setup:** CPU 1 is the printer and CPU 0 the sampler, each pinned.
- **Each of 20 rounds:**
  1. CPU 1 takes the test lock and sets `HELD`.
  2. CPU 0 waits for `HELD`, stamps the TSC, and spins for the lock.
  3. CPU 1 stamps its tick count and TSC, prints one 80-byte call, and stamps again.
  4. CPU 1 releases the lock.
  5. CPU 0 records its wait.
  6. CPU 1's timer ISR records each tick's TSC.
- **Output:** a summary line only, after the timed rounds.
- **Pass:**
  - the largest gap between CPU 1's ticks inside the print intervals is at most 2 measured tick periods;
  - the largest lock wait is under 1 ms.
- **Control** (feature off, knob on): it must FAIL with `reason=tick_gap_periods` and the measured value. Any
  other FAIL reason fails the control check.
- **Environment:** GitHub-hosted QEMU/TCG. A descheduled VM can violate wall-time thresholds. Because the
  thresholds use the guest's TSC and its own tick period, a host stall shows up as a large gap in both builds.
  The report says so, and a control that passes is re-run once before anyone concludes anything.

**Extra legs** (each its own scenario or leg).
- `masked_irq`: no IRQ 4 route; tick-only drain; everything arrives.
- `flood_then_silence`: a user flood, then no more prints; the marker appears anyway.
- `marker_fit`: a drop at exactly the boundary where the next record fits but not with a marker. The marker
  reserve makes both fit.
- `oversized`: a 17 KiB call, written synchronously and whole.
- `critical_under_user_flood`: kernel lines and a final FAIL frame survive a chatty user process.
- `full_ring`: the 256-records-in-one-IF-off-section case, both with the knob (counted drops, one marker) and
  without (no drops).
- `smp4_order`: four CPUs, numbered records; per-CPU order holds and no record is split.
- `finish_backlog`: a knob that suppresses inline pushes, so the scenario exits with a full backlog. Every
  record arrives before the exit port, then the closing line.

**The suite.**
- Run the whole scenario suite twice: with `serial-ring` on, and with the backlog-at-exit knob on. Diff the
  matched tokens against main's run.
- Audit, by name, every raw serial user:
  - the four exit-port writes and the trap-in-trap COM1 writer (section 8);
  - `print_stopped`, `print_panicking`, `_print_isr`, `print_except_progress`, `write_bytes`;
  - `try_read_byte`: its RX register access moves under `DRAIN` with a bounded try; it returns `None` if busy;
  - the reboot and power scenarios, the negative controls, and the multi-boot cut points
    (`neo-test-login-cut`).

## 12. Concurrency pitfall consultation (`docs/concurrency-pitfalls.md`)

| CP | Trap | This design | Discriminator |
|---|---|---|---|
| CP-2 / CP-3 | IF-off spin awaiting service; IRQ-safe lock across a wait | **Guards.** `RING` holds are a ≤516-byte copy with a bounded wait; `DRAIN` holds are bounded by the push budget, 16 bytes in the ISR or tick, and `finish`'s caps | `serial_print_tick_gap` |
| CP-37 | One lock taken preemptibly and at IF=0 | **Guards.** `RING` and `DRAIN` are IRQ-safe; the sink keeps its never-wait rule | review: no plain `Mutex` on the path |
| CP-69 | Trusting the tick to exist | **Guards.** Ring mode turns on only after CPU 0's tick is seen to advance; otherwise sync forever | `masked_irq` plus a boot with the timer forced off (stays sync) |
| CP-71 | Log flush waiting on `SINK` at IF=0 | **N/A, unchanged** in phase 1 | existing `admission_park_kill_sink_held` |
| CP-72 / CP-75 | ISR leaving an edge condition asserted; EOI while level asserted | **Guarded.** RX, line-status and modem-status interrupts are never enabled (`IER = 0` at routing; `serial-stdin` builds are tick-only). The ISR reads IIR once and writes at most 16 bytes. A leftover THRE edge is recovered by the tick and counted | `neo-test-uart-pace-irq` with the tick backstop off; and with RX bytes injected on the QEMU serial input (no hang, no RX cause seen) |
| CP-76 | I/O APIC index/data pair from two contexts | **Guarded by init order.** IRQ 4 is routed boot-time on the BSP before APs start, the invariant `route_isa_irq` documents. The r1 claim that it "serializes" was wrong | review of the init order; a debug assert that `route_isa_irq` runs before AP start |
| CP-105 | Stopping CPUs; locks a parked CPU holds | **Guarded.** `finish(Power)` at K3 freezes admission; other CPUs' later prints are dropped and counted, not queued; after K4 nothing takes `RING`/`DRAIN`; a wedged holder before K3 is abandoned within bounds | existing `ot90_stop_wedged` with the feature on; a new leg holding `RING` on a CPU through K3 |
| CP-109 | Fatal trap printing before it panics | **Guarded.** Panic, NMI and fatal `dump` call `finish` first. Its waits for `RING`/`DRAIN` are bounded, and the diagnostic goes through the terminal writer. The r1 claim that NMI panics first was false; `dump` is now covered explicitly | `fb_gp_holding_serial` plus new `nmi_holding_ring` and `panic_holding_drain` legs |
| CP-115 | ISR lock held for slow work | **Guarded.** The ISR and tick `try_lock` `DRAIN` and write at most 16 bytes; no IIR loop | review plus `serial_print_tick_gap` |
| CP-9 / CP-11 | Cursor ordering | **Guarded by the section 4 contract:** `head` written only under `RING`, Release after the copy; `tail` written only under `DRAIN`, Release after the record is handed off; each read Acquire by the other side | host model with interleavings; `smp4_order` |
| New: lock order | `DRAIN` → `RING` only; producers release `RING` before trying `DRAIN` | **Introduced, guarded** | review; a lockdep entry for the pair |
| New: partial publication | A prefix of a record becomes visible, or a record is split | **Guarded.** `head` moves only after the whole record is copied; oversized calls never enter the ring; the consumer resumes a partial record before any other | `oversized`, `smp4_order`, model |
| New: emergency ownership | Two terminal writers, or a remote direct writer during panic | **Guarded.** One `TERMINAL` CAS; later prints from other CPUs drop under `RING` | `panic_holding_drain`; a two-CPU panic leg |
| New: empty-ring / IER race | A commit lands as the consumer clears `IER.THRE` | **Guarded.** Clear, re-read `head`, re-set; the `KICK` re-check after release | `neo-test-uart-pace-irq` stress leg |
| New: real-UART-only path | The gate never runs the deferred path | **Guarded** by the knobs | the knob builds in the gate |

## 13. Prior art

**How these were read.** Each source was read on 2026-12-13, for the principle only; no code is copied.
- **My r1 read** used unpinned raw default-branch files, so it can't identify the exact code.
- **The pins below** are relay 902's own primary-source read of the same day, so a reader can open exactly what
  justifies each claim.
- **Dates** are repository-tip committer dates of those snapshots.

| Source (pinned) | Commit date | License | What it does | What we take |
|---|---|---|---|---|
| Linux `kernel/printk/printk.c` @ `09a36f3815fa2b8b490d085bd52abe1817fe9b25` (`printk_ringbuffer.c`, `nbcon.c` same commit) | 2026-12-13 | GPL-2.0-only: **read only** | A record ring with per-console sequence cursors. Counted gaps: `** N printk messages dropped **`. Legacy direct output with hand-off, and threaded nbcon consoles. `console_flush_on_panic` chooses among console mechanisms; unsafe takeover is a separate policy | the record and cursor model, the counted and visible drop (sections 4, 9), a defined panic flush. **Not** permission to read a byte ring without ownership (section 8, step 4) |
| Linux `drivers/tty/serial/8250/8250_port.c`, same commit | 2026-12-13 | GPL-2.0+ (file header): **read only** | `wait_for_lsr` caps each wait (two frame times, or a fallback). Startup bails out if LSR reads `0xFF`. Polling and FIFO console paths coexist | the per-byte cap (`BYTE_CAP`), `LSR == 0xFF` as absent (section 3) |
| FreeBSD `sys/kern/kern_cons.c` @ `fc71b89d21ee2ef577faf1854315ed46e490c81a` (`subr_prf.c`, `subr_msgbuf.c`, `dev/uart/uart_dev_ns8250.c` same commit) | 2026-12-13 | BSD-3-Clause (console, printf); BSD-2-Clause (msgbuf, ns8250) | **Kernel console output is synchronous** (`cnputc`/`cnputs`). `ns8250_putc` caps polling at about 1 s outside a Hyper-V exception. msgbuf is separate storage, not a UART offload queue. **Interrupt-driven TX exists only for tty output** | the capped poll. **Not** evidence that kernel `printf` is deferred; the deferral here is our own choice |
| Hermit `src/console/mod.rs` @ `2d4d271db7eb1785efae6ee656f0c947ebf29916` | 2026-12-09 | MIT OR Apache-2.0 | Optional nonblocking mode: on lock contention, a 512-byte deferred buffer that the next successful printer flushes. Panic takes an unchecked guard. Loss is not counted | push-what-fits by the next printer. **Its gap**, no progress after the last failed printer, is why section 9's consumer emits the marker itself and section 5 has a tick drainer |
| Asterinas `ostd/src/arch/x86/serial.rs` @ `44ea402b8c98b9845f7ff6250aed00d5ab7a3565` | 2026-12-13 | MPL-2.0 | Early console only when the command line enables it; an IRQ-disabled spin lock; the port is left unset when init fails; `console/uart_ns16650a.rs:69-70` sends synchronously | **presence policy** only (section 3). Not a deferred-console precedent |
| Redox `src/devices/uart_16550.rs` @ `85743b656f69ced98f0236d08f284ef12f2620ab` (via `arch/x86_shared/debug.rs`) | 2026-11-30 | MIT | Loopback probe, then polled transmit. `src/log.rs:9-10,30-35` keeps a separate 1 MiB log that drops its oldest entries | the probe. The log is not deferred UART output |
| Theseus `kernel/serial_port_basic/src/x86_64.rs` @ `1fbfe567075a65ed749b6680db1aeb538819c70c` | 2024-09-22 | MIT | The basic early driver spins on THRE and enables receive interrupts. Its library points to a separate, more capable driver | only that this basic driver is synchronous; nothing about Theseus's console in general |
| `uart_16550` `src/lib.rs` @ `139778358e1264406d7a06a9feb50afb76fb2163` | 2026-12-08 | MIT OR Apache-2.0 | 0.10.0 (CHANGELOG, 2026-12-07) has scratch-register presence checking and a loopback test. **`check_present` is already listed in 0.8.1**, so it is "available in 0.10", not new in it. A low-level driver doesn't itself defer kernel logging | open question 5 |

**Summary.**
- Linux supplies the record, cursor and drop model.
- Hermit is a limited contention buffer.
- FreeBSD, Asterinas, Redox and Theseus keep console output synchronous.

Three things stay distinct: deferred logging, hardware FIFO use, and interrupt-driven tty output.

**Our requirement**, which isn't a claim about other projects: the serial transcript is this repository's test
evidence. So drops must be whole-record and visible, and every terminal path must close the transcript
(section 8).

## 14. Build plan (after review)

0. **Instrumentation and the probe, no behaviour change.**
   - TSC stamps around the UART half and the mirror half (`neo-test`).
   - The presence probe, with scratch restore, and its line.
   - The per-byte cap on the legacy writer, behind the feature.
1. **Phase 1, polling and tick.**
   - The ring, records, admission and markers.
   - `finish` at every site in section 8; sync mode.
   - The host model; `neo-test-uart-pace`; the tick-gap scenario and its control.
   - The section 11 legs.
   - The suite twice.
2. **The THRE interrupt.** Boot-time routing, IER discipline, the bounded ISR, `neo-test-uart-pace-irq` and its
   legs.
3. **Phase 2:** the sink and mirror as ring consumers. A separate THINK.

Each step is `full-alone`, with a cross-family review of `RING`, `DRAIN` and `TERMINAL` under panic, NMI, stop and
the ISR.

## 15. Open questions (relay 902's answers in brackets; adopted unless noted)

1. **Ring size.** [16 KiB, configurable for tests; burst, occupancy and drop evidence before raising it.]
   Adopted. The marker reserve and class limits are section 9.
2. **User and kernel drop counts.** [Separate, records and bytes, plus recursive, oversized and contended.]
   Adopted (section 9). The recursion class no longer exists, because formatting holds no lock (section 4).
   Reserved capacity protects kernel lines.
3. **Baud.** [Keep 38400 here.] Adopted.
4. **Mirror against UART presence.** [Independent.] Adopted (section 3).
5. **Crate bump.** [Keep separate; prefer a small reviewed presence and bounded-poll back end now.] Adopted:
   step 0 does the probe and the cap ourselves, with the legacy byte transformation kept.

## 16. Relay 902, item by item

| Item | Verdict | Answered in |
|---|---|---|
| 1 (pass, with corrections): approximate cost, not a bound; restore scratch; keep the probe result visible through mirror and sink; a presence photo is not latency; QEMU "zero" is shorthand | PASS | §1 (approximate cost, BS/DEL, headroom, other CPUs; QEMU shorthand), §3 (scratch restored, result as a normal print to sink and mirror, photo ≠ latency) |
| 2: producer bounds and IRQ drain: formatting under `RING`; `DRAIN` wait behind an emergency flush; RX cause loops the ISR; IER transitions; unbounded IIR loop; tick CPU, readiness, fallback; lock order; byte ownership | FAIL | §4 (format before any lock, bounded `RING` spin then drop; lock order; ownership contract), §5 (printers only try `DRAIN`; tick on CPU 0; readiness = tick seen plus UART present; sync forever otherwise; `KICK`), §6 (`IER = 0` at routing, RX never enabled, `serial-stdin` tick-only, one IIR read, ≤16 bytes, IER clear-recheck) |
| 3: whole records and ordering: call versus line; ring-size+1 cut glued; formatter error rollback; double `Display`; UART/sink order differs; panic says both drop and direct; recursion flag scope; ISR ordering across backlog | FAIL | §4 (a record is one call; oversized calls written synchronously, whole; one `Display` pass; format error publishes nothing; no recursion flag needed), §7.5 (orders can differ, as on main), §8 (one `TERMINAL` owner; others drop under `RING`), §9 (critical path holds `DRAIN` across backlog and its record) |
| 4: terminal paths: NMI doesn't panic first; panic with `RING` held; unsynchronised ring read; non-fb builds; post-K3 enqueue; TEMT; unbounded drain under refill; `halt_forever`'s `cli`; reset-chain flush; triple fault and external reset; killed printer | FAIL | §8 throughout (claim, freeze under `RING`, capture `H`, drain to `H` only, abandon rather than read unowned; NMI `dump` covered; all builds; K3 = `finish(Power)`; TEMT; `BYTE_CAP` and total bound; callers flush before `halt_forever`; reset-chain line kept; limits stated; killed-thread rules) |
| 5: overflow: flood-then-silence hides the marker; marker fit; one marker per episode; reserve for kernel; critical bypass; tests | FAIL | §9 (consumer emits the marker; 256 B marker reserve; episode deltas plus totals; class limits; critical path and terminal writer bypass admission), §11 (the four legs) |
| 6: sync-mode equivalence false; legacy encoding; model cases; audit the other bodies | FAIL | §10 (sync mode = the legacy writer, never enqueues; narrower true claim; the model compares to the legacy wire stream, with the case list; cfg-split check covers all seven bodies; RX moves under `DRAIN`) |
| 7: control needs TSC; knob hides a broken THRE; pin and handshake; measurement hygiene; specific FAIL; environment; extra legs | FAIL | §11 (refuse without TSC; knob labelled polling-only plus a separate IRQ knob; pinned printer and sampler with `HELD` handshake; no sink, mirror or ISR prints; `reason=tick_gap_periods`; host-stall limit; masked-IRQ, flood, full-ring, 4-CPU legs) |
| 8: every exit is a fence; direct exits at `:13758`/`:13773`; trap-in-trap `:11487-11501`; "QEMU never drops" false; exact matcher tokens; audit; suite with backlog; host-kill limit | FAIL | §8 (fence inside `write_debug_exit_port`, the choke point of all four; `Emergency` before the raw writer; limits; no manufactured PASS), §5 (`PUSH_BUDGET` = max(512, record) so QEMU can't accumulate; tick-only overflow on a real UART stated), §11 (`full_ring` leg; suite twice; raw-user audit) |
| 9: false guards (CP-72/75, CP-105, CP-109, CP-115); `route_isa_irq` is BSP-only; cursor contract; new rows | FAIL | §12 (each row corrected; CP-76 by init order; new rows for lock order, partial publication, emergency ownership, empty-ring/IER, plus CP-69) |
| 10: no pins; 8250 licence; FreeBSD tty versus console; uart_16550 "available in"; overbroad sentence | FAIL | §13 (pinned commits and dates from relay 902's read; GPL-2.0+; FreeBSD row split; "available in 0.10, listed since 0.8.1"; the "none keep evidence exact" sentence replaced by our own requirement) |
| 11: open questions | PASS | §15 (each answer adopted) |

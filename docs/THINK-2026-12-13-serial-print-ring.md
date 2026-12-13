<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: a bounded ring for kernel serial output (phase B of the serial work), r3

**Seat:** J. **Date:** 2026-12-13. **Base:** `main` 48af30ffd.
**Status:** design only, revision 3. No build until it is reviewed again.

**r3** answers relay 912 (`Plans/RETURN-2026-12-13-serial-print-ring-think-reread-chad.md`, OPEN on items 1-5 and
7-9), item by item. The map is in section 16.

**r3 is simpler than r2. Four changes remove most of the seams relay 912 found:**
1. **One lock owns the UART.** `UART` replaces both `SERIAL` and r2's `DRAIN`. Every UART register access, legacy
   or ring, happens under it, so "who may write the UART" is always "who holds `UART`". Activation and terminal
   takeover both become questions about that one lock.
2. **A full ring applies back-pressure instead of dropping.** A record that doesn't fit makes its producer take
   `UART` and drain until it fits. While the UART makes progress, nothing is lost. Loss is left only for a UART
   owner that is wedged, and it is visible.
3. **A record is at most 512 bytes and is formatted before any lock.** A longer kernel call is cut, with an
   explicit counted marker. No `Display` code ever runs under a lock.
4. **The ring stores wire bytes.** BS/DEL expansion happens at commit, so every byte budget is a wire budget.

**Background:**
- `Plans/NOTE-2026-12-13-prints-under-locks.md`;
- phase A, `docs/THINK-2026-12-13-serial-phase-a.md`: the presence probe and print timing. Phase B assumes phase A
  is on `main`, and uses its probe and its timing counters.

**Prior-art survey:** section 13, unchanged from r2 (relay 912 closed item 10).

**Class:** core.
- **Gating:** each build step is `full-alone`.
- **Review:** the pitfall bank (section 12) applies, and the SMP seams need a cross-family review.

## 1. The problem, and what is known versus derived

**Today.** `serial::_print` (`drivers/console/serial.rs:177`) writes each print call to COM1 with `SERIAL` held and
interrupts off for the whole call (`:191`). It then offers the call to the block log sink, which only tries its
lock, and to the framebuffer mirror. `write_bytes` (`:264`) does the same for SYS_WRITE's user output, at IF=0.

**The cost.** `uart_16550` 0.3.2 programs 38400 baud with the FIFO on, and polls LSR bit 5 (FIFO empty) before
every wire byte. BS and DEL each become three wire bytes.
- One wire character is 10 bits: **260.4 µs**. 80 wire characters is **20.8 ms**.
- This is **an approximate cost, derived from the code and the baud rate, not measured and not a bound.**
  - an empty transmitter has headroom, so the first byte doesn't wait;
  - other CPUs wait behind earlier printers on top of this.
- QEMU doesn't pace its UART, so the cost there is near zero. "Zero" is shorthand: each `outb` is still a VM exit.

**What will confirm it.** Phase A's `serial-timing` counters time the UART half and the mirror half of every print.
- Image A prints them as the last boot-console line, so a run on a machine with a real UART gives the real figure.
- The Lenovo and the Zenbook have no UART; there phase A's probe says `absent` and the UART half doesn't run.
- So the measurement needs a machine with a real 16550. Until one is run, the 20.8 ms stays a derived figure.

## 2. The design in one paragraph

1. A print call formats once into a 512-byte stack buffer, with no lock held. A longer call is cut and marked.
2. The bytes are expanded for the wire (BS/DEL), then copied into a 16 KiB ring as one record, under a short
   IRQ-safe `RING` lock.
3. If the record doesn't fit, the producer takes `UART` (bounded) and drains until it fits.
4. The producer then *tries* `UART` and pushes what the FIFO takes.
5. The THRE interrupt and a tick drainer move the rest, each holding `UART` for at most one 16-byte FIFO load.
6. Mode `Sync` (today's legacy writer) switches to `Ring` under `UART`, so no legacy write straddles the switch.
7. A terminal path (exit, power, reset, halt, panic, NMI) runs a phased protocol: claim, freeze, take `UART`,
   drain, emit, seal. Every UART writer checks the terminal state while holding `UART`, so a claim revokes UART
   access for everyone else at their next acquisition. A wedged holder that never releases makes the takeover
   forced, and the transcript says it is unreliable.

## 3. The presence probe

**Phase A's probe stays as built:** scratch register saved and restored, LSR all-ones means absent, and no COM1
writes after the probe when absent.

**When the UART is absent,** phase B is inert:
- mode stays `Sync`;
- the ring is never used;
- `UART` is never taken for a UART write (there is none);
- the sink and the mirror are fed as today.

The rest of this note assumes a present UART.

## 4. Records, the ring, and who owns which bytes

**A record is one print call:** one `serial_print!`, one `serial_println!`, or one `write_bytes` call.
- The UART receives each record contiguous, with no other record's bytes inside it.
- Logical lines built from several calls can interleave between calls, as today.

**Kernel records (`_print`).**
- **Formatting:** the call formats once into a 512-byte stack buffer, **with no lock held.** A counting writer
  keeps the total formatted length past 512 in the same single pass.
- **A format error:** nothing is published, and the error is counted (`format_errors`).
- **A call longer than 512 bytes:**
  - its first `512 − 24` bytes are kept, and the record ends with ` [serial cut N]\n`, N being the bytes
    dropped;
  - this is counted (`cut_records`, `cut_bytes`).
  - **This changes the atomic unit for oversized kernel calls, explicitly.** r2's promise to send them whole is
    withdrawn. r2's design ran arbitrary `Display` code under a lock with interrupts off.
  - The cut keeps every lock hold bounded by a fixed copy.
- **A nested print** from inside `Display` makes its own record while no lock is held, and commits first. There is
  no recursion state.
- **Stack:** 512 bytes on whatever stack the printer runs on, including interrupt stacks.

**User records (`write_bytes`).** The byte slice is borrowed and its length is known.
- **Up to 4,096 bytes:** it is one record, copied whole from the slice during commit (no formatting, no second
  pass).
- **Over 4,096 bytes:** it is sent whole by a synchronous path:
  1. take `UART` (bounded wait);
  2. drain the backlog;
  3. write the slice while it is still valid;
  4. release.

  That is today's cost, only for such writes, counted as `user_sync_records`.
- So a user write is never split and never interleaved.

**Wire bytes.** The ring holds what goes on the wire. BS (0x08) and DEL (0x7F) are expanded to `08 20 08` during the
copy, as `uart_16550`'s `send` does, so the drainer writes ring bytes raw (`send_raw`).
- A record's ring length is its wire length.
- Every budget below counts wire bytes.
- The expanded copy is bounded:
  - a 512-byte kernel record expands to at most 1,536 wire bytes;
  - a 4,096-byte user record to at most 12,288 wire bytes.
  - Records that would expand past 4,096 wire bytes go by the synchronous path.

**The ring.**
- 16 KiB.
- Monotonic `u64` cursors `head` (committed end) and `tail` (consumed end).
- Each record has a 4-byte header: wire length `u16`, class `u8` (kernel, user, marker), flags `u8`.

**Ownership** (unchanged from r2, which relay 912 checked):
- **`head`** is written only by a producer under `RING`. The producer:
  1. reads `tail` (Acquire);
  2. checks space;
  3. copies;
  4. then stores `head` (Release).
- **`tail`** is written only by a consumer under `UART`. The consumer:
  1. reads `head` (Acquire);
  2. sends whole records;
  3. stores `tail` (Release) after each record is fully handed to the UART.
- A record is never partly visible.
- **A partly-sent record:**
  - Its send offset is kept with `UART`'s state, and the next `UART` holder resumes that record first.
  - Only a `UART` holder writes the UART, so nothing else can be sent between.

**The locks.** Both are IRQ-safe.
- **`RING`** is held for one copy of at most 4,096 wire bytes plus the header.
- **`UART`** is held, per acquisition, for at most one FIFO load (16 wire bytes, never waiting) in the drainers.
  In the bounded loops of section 5 it is held longer, under a per-byte cap.
- **One order:** `UART` may be held while taking `RING` (the marker claim and the terminal fence), never the
  reverse. A producer releases `RING` before it takes or tries `UART`.

**Producer acquisition of `RING`.**
- It is a bounded spin of 16 µs by TSC, or an iteration count before the TSC rate is known. A holder only copies,
  so the bound is generous.
- **On exhaustion:** the record is dropped and counted (`contended`).
- **Wedging:** this can only happen if a `RING` holder is wedged mid-copy (a fault inside the copy, which ends in
  panic).

## 5. Activation, draining and back-pressure

**Mode** is `Sync` or `Ring`, read and written **only while holding `UART`** (an atomic so it can be read early).

**`Sync` is today's writer.** `_print` in `Sync` takes `UART` and writes the call through `send` with the per-byte
poll. That is the legacy body, the same wire bytes, the same cost.

**Activation (relay 912 item 2).**
- **The trigger:** the BSP's tick handler, on the second tick it observes (the CP-69 "tick trusted to exist"
  check).
- **The order:**
  1. it tries `UART`;
  2. if it gets it, it stores `Ring`;
  3. it releases.
- **If `UART` is busy,** it tries again on the next tick.
- **There is no fixed point in the boot order:** the switch happens whenever the first two ticks have been seen,
  before or after the APs start.
- **The switch quiesces legacy writers by construction:**
  - every `Sync` write completed while holding `UART`, so all of them precede the switch;
  - a writer that read `Sync` before acquiring `UART` re-reads the mode after acquiring it, and if it is `Ring`
    by then, it releases and takes the ring path.
  - So no legacy write straddles the switch, and every record committed to the ring comes after every legacy
    write.
- **Never armed:** when the timer never arms, the mode stays `Sync` for good.

**Drainers in `Ring` mode.** Each holds `UART` for at most one load:

| Drainer | When | Work per hold |
|---|---|---|
| **The printer** (push-what-fits) | right after its commit: `try_lock(UART)` | while THRE is set and under `PUSH_BUDGET` = max(512, its record's wire length): one FIFO load (≤16 wire bytes), then check THRE again. Never waits for THRE. On QEMU, where THRE is always set, it sends at least its own record plus backlog, so an uncontended printer leaves nothing |
| **Tick** (CPU 0 only) | each tick: `try_lock(UART)` | one FIFO load if THRE is set |
| **THRE interrupt** (step 2) | the FIFO went empty | one FIFO load, then the empty-ring IER recheck **sharing the same 16-byte budget**: a recheck that finds new bytes after the budget is spent sets `IER.THRE` and leaves them for the next interrupt |

**Lost kick.** A printer that fails `try_lock(UART)` sets `KICK`. A `UART` holder, after releasing, re-checks `KICK`
and `head` and tries once more. At worst a record waits one tick.

**Back-pressure.** A record that doesn't fit within its class limit (section 9):
1. The producer releases `RING`.
2. It takes `UART` with a bounded wait (`BP_WAIT`, 5 ms).
3. It sends whole records until the free space covers its record, waiting for THRE per FIFO load under the
   per-byte cap (section 8).
4. It releases `UART`.
5. It retries the commit.

**What this means.**
- **Healthy UART:** a flood degrades to today's synchronous cost instead of losing records. Under back-pressure
  the producer pays the wire time, as today.
- **Real loss** only happens when `UART` can't be acquired within `BP_WAIT`. That needs a holder that doesn't
  release:
  - a stuck UART, which every holder writes under a per-byte cap, so it does release;
  - or a CPU wedged while holding `UART`.
- **Then:** the record is dropped and counted (`wedged`), and the drop marker says so (section 9).

**Relay 912 item 8's contention case.** A holds `DRAIN` and is paused; B at IF=0 fills the ring with 31 records and
drops the 32nd.
- Under r3, A's holds are IF-off and bounded (one load, or capped loops), so "paused" means "slow UART".
- B's 32nd record waits for `UART` (bounded) and drains; it isn't dropped.
- The matcher's PASS/INFO line can't be lost this way.

**Back-pressure: how long it holds `UART`, and whether it can deadlock.** These are the PM's questions for relay
949, answered here.

**Length.**
- Back-pressure holds `UART` until the ring has room for its record: at most its own record's wire length (≤ 4,096)
  beyond the class limit, sent at the line rate under the per-byte cap.
- On a healthy UART that is up to about 1.07 s for a 4 KiB user record, about 0.4 s for a 1,536-byte kernel
  record.
- It is a long lock-held stretch, by design. **It is today's synchronous cost, paid only under overload**, and only
  by the producer that overflowed. Any locks that producer holds are held as today.
- **What r3 doesn't do:** make an overloaded print path cheap. It only removes the cost when the ring has room.
- Phase A's timing counters measure it: back-pressure writes are counted in the UART half.

**An interrupt handler.**
- `UART` is IRQ-safe, so an ISR can never interrupt a `UART` holder on its own CPU.
- An ISR that overflows takes `UART` with a bounded wait (`BP_WAIT`, 5 ms) against another CPU's holder. That
  holder releases within one bounded hold, so the ISR doesn't deadlock.
- It can be delayed up to `BP_WAIT` plus its own drain, and that is ISR latency. To cap it, **an ISR never
  back-pressures:**
  - in interrupt context, a record that doesn't fit is dropped and counted (`isr_full`), and the marker reports it;
  - interrupt context is detected by the existing per-CPU IRQ-nesting depth, or, before GS exists, by IF=0 at entry
    of a print with no lock held.

**Under a lock the drainer needs.** The drainer needs only `UART`, and `RING` for the marker claim (in the order
`UART` → `RING`). A producer:
- releases `RING` before back-pressure;
- never holds `UART` while formatting.

The only other locks a drainer could need are none: it touches only the UART registers and the ring. So
back-pressure can't deadlock on a lock the drainer needs. A producer holding an unrelated lock (for example
`QUEUES`) delays that lock's other users by the back-pressure time, as today.

## 6. The THRE interrupt (step 2), and the receive side

r2's section 6 stands, with `UART` in place of `DRAIN`, and with the budget clarification relay 912 asked for:

**Init order.**
- IRQ 4 is routed at boot on the BSP before APs start, under `route_isa_irq`'s documented BSP-only invariant
  (`arch/x86_64/ioapic.rs:135-161`), with `IER = 0` written at routing.
- Routing is **separate from activation:** `IER.THRE` is never set while the mode is `Sync`.

**IER.**
- RX, line-status and modem-status interrupts are never enabled.
- `serial-stdin` builds stay tick-only.
- `IER.THRE` is set by a `UART` holder that leaves bytes queued. It is cleared by the holder that empties the ring:
  1. clear;
  2. re-read `head`;
  3. if bytes arrived, set it again and push **within the remaining budget of the same hold**.

**The ISR:**
1. `try_lock(UART)`; if busy, EOI and leave.
2. One IIR read; any cause other than THRE is counted, and `IER = 0` is written.
3. One load of at most 16 wire bytes, including any recheck push.
4. Release, then EOI.

**Lost THRE edges** are recovered by the tick, and counted.

## 7. Ordering

1. **Between CPUs:** `RING` orders commits, and a single serialized consumer sends records in commit order. All
   legacy (`Sync`) writes precede all ring records (section 5).
2. **Within a record:** contiguous, never split (section 4). Kernel calls are cut at 512 formatted bytes, marked.
3. **The same CPU's interrupts:** formatting holds no lock, and `RING` and `UART` are IRQ-safe. NMI, faults and
   stopped CPUs are the terminal protocol's subject (section 8).
4. **Kernel and user output** share one order.
5. **UART against the sink and the mirror:** they can differ across CPUs, as on `main` today. Phase 1 doesn't
   change the sink and mirror feeds.
6. **After a terminal claim:** only the terminal owner writes the UART (section 8).

## 8. Ending a transcript: the terminal protocol

Every scenario's evidence is its serial transcript. So every terminal path closes the transcript by one protocol,
and after a claim no other writer can reach the UART.

### 8.1 State

`TERMINAL` is one atomic: `(owner_cpu, kind, phase)`.
- **Kinds:** `Exit`, `Power`, `Reset`, `Halt`, `Panic`, `Nmi`, `Emergency`.
- **Phases:**
  1. `Claimed`;
  2. `Draining`;
  3. `Emitting`;
  4. `Sealed`.

**The owner CPU id** is read without GS: from the local APIC ID via `cpuid`, as `progress::panic_takeover` already
does. That works on the panic and NMI paths.

### 8.2 Every UART writer checks it, while holding `UART`

**Who checks:**
- the push-what-fits printer;
- the tick and THRE drainers;
- back-pressure;
- the user synchronous path;
- `Sync`-mode legacy writes;
- the critical path.

**The check:** each of these, **after acquiring `UART` and before touching the UART registers**, reads `TERMINAL`.
If it is claimed and this CPU is not the owner, the writer releases `UART` without writing and counts
`after_claim` (records or loads not sent).

**The effect: a claim revokes UART access at the next acquisition.** A writer that already holds `UART` at the
claim finishes its current bounded hold:
- at most one FIFO load in the drainers;
- or a capped loop in back-pressure, the user path or `Sync` mode.

Then it releases.

**Producers** also check `TERMINAL` under `RING`. After a claim they drop and count (`after_claim`) instead of
committing.

### 8.3 `finish(kind)`: claim, freeze, take over, drain

**1. Claim.** CAS `TERMINAL` from empty to `(me, kind, Claimed)`.
- **Already owned by another CPU:** this CPU writes nothing. Exit, power and reset halt here; a panic on a second
  CPU halts too. The first claim owns the transcript.
- **Already owned by this CPU:**
  - **an earlier phase is `Draining`:** the earlier `finish` was interrupted by a fault or NMI on this CPU. This is
    the nested emergency transition (section 8.5).
  - **an earlier phase is `Emitting` or `Sealed`:** it's an idempotent re-entry, for instance a `Halt` after an
    `Exit`. It goes straight to step 5. A `Panic` or `Nmi` replaces the recorded kind, and the closing line names
    both.

**2. Freeze the ring.** Take `RING` with a bounded wait (`FINISH_RING_WAIT`, 1 ms). That guarantees no copy is in
flight, and new producers see the claim under `RING` and drop. Then capture `H = head`.
- **If `RING` can't be had** (a holder wedged mid-copy): capture `H` anyway, and set `inflight=1` for the closing
  line.
- **Relay 912 case A** (paused mid-copy past the old `H`): that producer later publishes past `H`. Then:
  - its inline push takes `UART`, sees the claim and doesn't write;
  - its record is never sent and is counted in `after_claim` at the seal.

**3. Take over `UART`.** Wait for `UART`, bounded by `TAKEOVER_WAIT`. That is the longest bounded hold any writer
may have:
- the user synchronous path's 12,288 wire bytes at the per-byte cap, about 6.4 s;
- or `Sync` mode's longest call.

So it is long, but bounded.
- **Acquired:** this CPU now owns the UART exclusively. Every later writer sees the claim and backs off (8.2).
- **Not acquired** (a holder that is wedged, or stopped without releasing): this is a **forced takeover**.
  - The owner writes lock-free from here on, through the capped writer.
  - It sets `forced=1`, which the closing line reports.
  - **The transcript is classified unreliable:** a live, unacknowledged writer may still write. Nothing promises
    there is no interleaving after a forced takeover. The host treats `forced=1` as incomplete evidence
    (section 11).

**4. Drain to `H`.** Phase `Draining`. Send records from `tail` to `H` only; later commits don't exist, or are
`after_claim`.
- The per-wire-byte cap is `BYTE_CAP` = 2 character times (0.52 ms); after that the byte is written anyway and
  counted as `stuck`.
- **Bound:** at most 16 KiB of wire bytes, because the ring stores wire bytes:
  - about 4.27 s on a healthy UART;
  - about 8.5 s on a stuck one.
- **With a forced takeover:** reading ring bytes needs ownership of the consumer side, which `UART` is. When
  forced, the owner doesn't read the ring. It abandons the backlog with a marker,
  `[serial] backlog abandoned bytes=N (forced takeover)`.

**5. Emit.** Phase `Emitting`. The owner's own lines from here are written directly through the capped writer,
under its `UART` ownership:
- the panic message;
- the power path's K4 lines;
- the PASS/FAIL frame when it comes after the claim.

They never queue.

### 8.4 `seal()`: immediately before each irreversible action

**The irreversible actions:**
- the exit-port write;
- the S5 write;
- each reset attempt;
- the final `hlt`.

**Before each one, the owner calls `seal()`:**
1. Write the **closing line**, cumulative up to this moment: `[serial] closed kind=<k>[+<k2>] drops=<n>
   wedged=<n> after_claim=<n> cut=<n> stuck=<n> forced=<0|1> inflight=<0|1> unreliable=<0|1>`.
2. Wait for TEMT (LSR bit 6: FIFO and shift register empty), bounded by `17 × BYTE_CAP`.
3. Set phase `Sealed`.

**A second irreversible action** (a reset chain's next step, after a first attempt did nothing) gets its own seal
and its own closing line. Each closing line is authoritative up to its own moment.

### 8.5 A nested fault or NMI during `Draining`

**The situation:** this CPU owns the claim and holds `UART`, and faults or takes an NMI mid-drain.
- The nested handler runs `finish(Panic/Nmi)`, sees the same owner in phase `Draining`, and doesn't reacquire
  `UART` (it already holds it). It abandons the rest of the backlog with
  `[serial] drain interrupted (<kind>) abandoned bytes=N`.
- It emits its own lines directly, then seals, then halts.
- **The interrupted drain never resumes.** Panic and NMI don't return.
- This is `panic_holding_drain`'s subject (section 11).

### 8.6 Where it is called

The call sites are r2's, which relay 912 checked:
- `write_debug_exit_port`, the choke point under all four exit-port writes, calls `finish(Exit)` then `seal()`;
- the trap-in-trap path calls `finish(Emergency)` before its raw lines, which become terminal-writer lines;
- `finish(Power)` at K3, then `seal()` before S5;
- `finish(Reset)`, then `seal()` before each reset step;
- error-path callers of `halt_forever` call `finish(Halt)` and `seal()` **before** it, because it begins with `cli`;
- panic, in every `serial-ring` build;
- NMI and fatal `dump`.

**Evidence printed before the claim** (the PASS frames printed before `debug_exit`, `test_harness.rs:45433-45437`)
is an ordinary record. Back-pressure means it isn't dropped while the UART progresses. The drain to `H` sends it
before the closing line.

### 8.8 Every panic context, and where its message could be lost

**A precondition: `UART` and `RING` record their owner.** Each lock records its holder's identity when acquired, so
the panic path can tell "I hold it" from "someone else holds it" without GS.
- **The identity:** the local APIC ID from the x2APIC ID MSR, or the xAPIC ID register once the APIC is mapped.
- **Before the APIC is up,** only the BSP runs, and the owner is recorded as `BSP`.
- **The cost:** one MSR or MMIO read per acquisition, much smaller than the UART access the lock guards.

**Seat O's case** (named by the PM). It happens without `fb-progress-console`, where `main` has no panic print mode
at all (`panic.rs:34-49` gates `enter_panic` on that feature):
1. A CPU is inside its own print, holding `SERIAL`.
2. It faults, and the panic handler's first `serial_println!` spins on `SERIAL` forever (`serial.rs:191`).

Under r3 the panic path never takes `UART` with an unbounded wait. Its first action is `finish(Panic)`, in every
`serial-ring` build, with or without the mirror.

| # | Context | What r3 does | Lost? | Discriminator |
|---|---|---|---|---|
| P1 | **This CPU holds `UART`** mid ordinary write: the push, a drainer load, back-pressure, the user synchronous path, a `Sync`-mode write. That is Seat O's case | claim; the takeover sees the owner is itself and treats `UART` as acquired, never waiting; the partly sent record is abandoned with `[serial] record abandoned at byte N (panic)`; the panic lines are written directly | the rest of the interrupted record only, marked | `panic_holding_uart` (new): a kernel fault injected while this CPU holds `UART`, built **without** `fb-progress-console`. The control is today's `main` behaviour, which must hang (timeout) |
| P2 | This CPU holds `UART` as terminal owner, in phase `Draining` | §8.5: abandon the backlog with a marker, emit, seal | the undrained backlog, counted | `panic_holding_drain` |
| P3 | This CPU is terminal owner in `Emitting` (a panic while printing the K4 lines, say) | the same owner holds `UART`, so the kinds join (`Power+Panic`) and it writes directly | nothing beyond the interrupted line | a `power_panic_emitting` leg |
| P4 | **Another live CPU** holds `UART` for a bounded hold | the takeover waits for it (≤ `TAKEOVER_WAIT`), then owns `UART` | nothing; the holder's record completes first | `claim_revokes` |
| P5 | Another CPU holds `UART` and is **wedged** (it faulted or was parked without releasing) | the takeover is forced after `TAKEOVER_WAIT`: the panic lines go out lock-free, and the closing line says `forced=1 unreliable=1` | the backlog is abandoned and marked; a live wedged writer could interleave, and that is stated as unreliable | `forced_takeover` |
| P6 | This CPU holds `RING` (a fault inside the commit copy) | the freeze sees itself as the `RING` owner, doesn't wait, sets `inflight=1`, and captures `H` | the record being copied | a `panic_holding_ring` leg |
| P7 | Another CPU holds `RING` | the freeze waits ≤1 ms; on timeout, `inflight=1` | that CPU's in-flight record | `fb_gp_holding_serial`'s ring variant |
| P8 | A **second** panic on another CPU after the first claimed | it loses the CAS and halts without writing (as today: the first panic owns the screen too) | the second panic's message, by design; only the first panic is reported | the existing `fb_panic_other_cpu` legs |
| P9 | A panic before serial init, or with **no UART** (phase A: absent) | no UART path; the panic reaches the mirror (`fb-progress-console`) and the sink as today | the UART copy, which has no UART to go to | phase A's `serial_probe_absent` plus a panic leg |
| P10 | A panic in `Sync` mode, before activation | the same `UART` and the same rules as P1 and P4 | as P1/P4 | P1's scenario is run both before and after activation |
| P11 | **NMI** on a CPU holding `UART` or `RING` | `dump` calls `finish(Nmi)`: the same as P1 or P6 | as P1/P6 | an `nmi_holding_uart` leg |
| P12 | Double fault, triple fault, a host kill or an external reset | no fence runs (§8.7) | possibly everything not yet on the wire; the host reports incomplete evidence | the completeness check and fault injection (§11) |
| P13 | A panic while the UART is stuck (THRE never sets) | every panic byte goes through the per-byte cap | nothing is lost in software, but the bytes may never leave the UART; `stuck=N` | a `pace` knob mode that never sets THRE |

### 8.7 Limits, stated

- **An uncooperative end runs no fence:** a host timeout kill, an unexpected triple fault, or an external reset.
  The host can see a drained prefix, a partial record, no PASS/FAIL and no closing line.
- **The host must report that as incomplete evidence.** Section 11 makes the closing line required, so silence or
  a drop count is never upgraded to a pass.

## 9. Admission classes and the drop marker

**Classes, as occupancy limits:**

| Class | Limit |
|---|---|
| user | 12 KiB |
| kernel | 16 KiB − the marker reserve |

The **marker reserve** is one maximum marker record: a 4-byte header plus 124 bytes, the longest encoded marker
(its counters printed at their maximum digit counts). Total 128 bytes.

**When a class limit is reached,** the producer applies back-pressure (section 5); it doesn't drop. A user producer
over 12 KiB drains even when the ring has kernel room, so a chatty app pays its own wire time and kernel lines keep
their room.

**Drops happen only on:**
- `wedged`: `UART` not acquired within `BP_WAIT`;
- `contended`: the `RING` spin exhausted;
- `after_claim`.

These are counted per class, in records and bytes, in atomics. The counts **never live in the ring.**

**The marker** (relay 912 item 5's reserve exhaustion).
- **At most one marker is ever in the ring.** `MARKER_QUEUED` is set when a marker is committed and cleared by the
  consumer when it finishes sending it.
- The pending drop deltas accumulate in atomics while a marker is queued, or while none can be committed.
- **Who commits a marker,** under `RING`, and only when `MARKER_QUEUED` is clear and some delta is pending:
  - **a producer:** it commits the marker first, from the reserve, then attempts its own record;
  - **the consumer,** after draining to empty with a delta pending (flood then silence): it takes `RING`, in the
    order `UART` then `RING`.
- **The marker carries every delta since the previous marker** (`[serial] dropped wedged=r/b contended=r/b
  after_claim=r/b since last`), and those deltas are subtracted.
- **A drop while a marker is queued** goes into the next marker.
- So the reserve never holds more than one marker, and the next marker always fits once the queued one is sent.
- **Placement:** a marker sits after every record accepted before its first counted drop, and before the next
  accepted record. The consumer never splits a record.
- **The closing line at seal** carries the cumulative totals, so drops after the last marker are still reported.

## 10. The sink, the mirror, the kill-switch and sync mode

**The sink and the mirror:** phase 1 leaves their feeds as today.

**Phase 2**, a later THINK, makes the ring the record store with one cursor per consumer.

**Kill-switch.** `serial-ring` off compiles `serial.rs` as today. The host test checks that the cfg split leaves
the legacy bodies byte-identical.

**Sync mode.**
- **It is** the legacy writer under `UART` (renamed from `SERIAL`, the same lock), with the same per-byte poll and
  the same `send` expansion.
- **The claim:** for the same sequence of calls it emits the same wire bytes as the off build.
- **The differences at terminal paths:**
  - the closing line, stripped for the comparison;
  - the TEMT wait;
  - the claim check, which is a no-op until a claim.

**The host model test (`serial_ring_model`).** It models, against the legacy wire stream:
- the ring, both classes and back-pressure;
- the marker rules;
- the consumer;
- the terminal phases;
- a fake UART.

**Cases, r2's plus:**
- a 513-byte and a 4,000-byte formatted call (cut, marked);
- a formatter that errors after 600 bytes (nothing published);
- a nested print from inside `Display`;
- a 1,024-byte and a 5,000-byte user write (whole: one record, then the synchronous path);
- BS/DEL-heavy records (wire-length accounting);
- repeated failed admissions while a marker is queued (one marker in the ring; deltas carried);
- a producer paused mid-copy across a claim (`after_claim`, never sent);
- a writer holding `UART` at the claim (finishes its bounded hold, then backs off);
- a forced takeover (`forced=1`, `unreliable=1`);
- a nested panic during `Draining`.

## 11. Tests: the pacing knobs, the tick-gap scenario, completeness

**`neo-test-uart-pace`** is as in r2.
- A modelled 16-byte FIFO with TSC deadlines.
- It refuses to run without a verified TSC rate: the scenario fails with `reason=no_verified_tsc_rate`.
- It paces polling and the tick only.

**`neo-test-uart-pace-irq`** is as in r2: modelled IIR/IER, with a self-IPI to the IRQ 4 vector.

**`serial_print_tick_gap`** (relay 912 item 7). It runs at SMP = 2, with no sink, no mirror and no ISR prints in
the timed interval. The printer is CPU 1 and the sampler is CPU 0, both pinned.

**Each round, a handshake:**
1. CPU 1 takes the test lock, sets `HELD`, and **waits (bounded, 100 ms) for `ATTEMPTING`**.
2. CPU 0 sees `HELD`, stamps the TSC, sets `ATTEMPTING`, and spins for the lock.
3. CPU 1 sees `ATTEMPTING`, and only then prints one 80-wire-byte call. It stamps the TSC before and after.
4. CPU 1 releases. CPU 0 acquires and records its wait.

A round where CPU 1 never saw `ATTEMPTING` is **unwitnessed**, and is discarded. **Fewer than 18 witnessed rounds
out of 20 fails with `reason=witness_missing`.**

**Tick bracketing.** CPU 1's timer ISR writes each tick's TSC into a per-CPU ring of the last 64. For each witnessed
round:
- `gap = first_tick_after_print_end − last_tick_before_print_start`;
- and the tick-count delta across the print.
- A round with no tick before or no tick after within 64 entries fails with `reason=tick_witness_missing`.
  Missing data is never a pass.

**Pass:**
- every witnessed round's gap ≤ 2 measured tick periods;
- the largest lock wait < 1 ms.

**Control** (feature off, `neo-test-uart-pace` on): it must fail with `reason=tick_gap_periods` and the measured
value. A control that fails for any other reason, `witness_missing` included, fails the control check.

**Environment.** QEMU/TCG on hosted runners. A host stall inflates gaps in both builds, so a control that passes is
re-run once before any conclusion. Stated as a limit.

**Extra legs:**
- `masked_irq`;
- `flood_then_silence`;
- `marker_reserve` (repeated failed admissions while a marker is queued, with `wedged` forced by a test hook that
  holds `UART`);
- `oversized` (cut and marked; and a 5,000-byte user write whole);
- `critical_under_user_flood` (a user flood plus kernel PASS/INFO: nothing kernel is dropped);
- `contention_evidence` (relay 912 item 8's case: one CPU holding `UART` in capped loads, another emitting 40
  512-byte records then the PASS frame; all arrive);
- `smp4_order`;
- `finish_backlog`;
- `claim_revokes` (a writer holding `UART` at the claim; nothing of its later loads reaches the wire after the
  closing line);
- `panic_holding_drain` (8.5);
- `forced_takeover` (a test hook wedges a `UART` holder; the closing line has `forced=1 unreliable=1`).

**Completeness** (relay 912 item 8). For every scenario run with `serial-ring` on, xtask requires all of:
- exactly one final closing line;
- `drops=0 wedged=0 after_claim=0 cut=0 forced=0 inflight=0 unreliable=0`, unless the scenario declares the
  loss it tests;
- the existing checks: debug-success exit, BEGIN, exactly one PASS, and every scenario-specific token.

A missing or nonzero closing line **fails the scenario as incomplete evidence**, even when every token matched. A
matcher pass is not completeness; the closing line is.

**Fault injection,** each of which must fail, never pass:
- a test hook that kills the transcript before the closing line;
- one that truncates the final frame;
- one that ends by triple fault.

**The suite** runs twice: with `serial-ring` on, and with a backlog-at-exit knob. The raw-user audit,
reboot/power, negative controls and multi-boot cut points are as in r2. The expected-reset and multi-boot
matchers are audited one by one, rather than assumed to inherit the ordinary rule.

## 12. Concurrency pitfall consultation (`docs/concurrency-pitfalls.md`)

| CP | Trap | r3 | Discriminator |
|---|---|---|---|
| CP-2 / CP-3 | IF-off spin awaiting service | **Guarded.** `RING` holds are a bounded copy (≤4,100 bytes). `UART` holds are one FIFO load in the drainers, or capped loops in back-pressure, the user path, `Sync` and terminal. No `Display` runs under any lock (records are formatted before; oversized calls are cut) | `serial_print_tick_gap`; `oversized` |
| CP-37 | One lock, preemptible and at IF=0 | **Guarded:** `RING` and `UART` are IRQ-safe | review |
| CP-69 | Trusting the tick | **Guarded:** `Ring` turns on only after the BSP's tick handler has seen two ticks, and takes `UART` to switch | `masked_irq`; a boot with the timer forced off stays `Sync` |
| CP-72 / CP-75 | ISR leaving a condition asserted | **Guarded:** no RX or status interrupts; one IIR read; ≤16 wire bytes, the recheck sharing that budget | `neo-test-uart-pace-irq` with the tick backstop off |
| CP-76 | I/O APIC index/data pair from two contexts | **Guarded by init order** (BSP, before APs), separate from activation | review; debug assert |
| CP-105 | Stopping CPUs; locks a parked CPU holds | **Guarded:** K3's claim revokes UART access at every writer's next acquisition. After K4, nothing takes `RING` or `UART`. A holder parked while holding `UART` makes the takeover forced and the transcript `unreliable=1`, not silently interleaved | `ot90_stop_wedged` with the feature on; `forced_takeover` |
| CP-109 | Fatal trap printing before panic | **Guarded:** panic, NMI and fatal `dump` call `finish` first; a nested fault during `Draining` abandons and never resumes | `fb_gp_holding_serial`; `panic_holding_drain` |
| CP-115 | ISR lock held for slow work | **Guarded:** the ISR and the tick hold `UART` for one load and never wait for THRE | review; `serial_print_tick_gap` |
| CP-9 / CP-11 | Cursor ordering | **Guarded:** `head` only under `RING` (Release after the copy); `tail` only under `UART` (Release after a whole record); each read Acquire | model; `smp4_order` |
| Lock order | `UART` → `RING` only | **Guarded:** producers release `RING` before touching `UART` | lockdep entry |
| Partial publication | A prefix visible, or a record split | **Guarded:** `head` moves only after a whole record; cut records end in an explicit marker; a resumed partial record goes first | `oversized`; `smp4_order`; model |
| Emergency ownership | Two writers after a claim | **Guarded for every writer that acquires `UART`** (8.2). Not guaranteed against a wedged holder that never releases: that case is the forced takeover, visibly `unreliable=1` | `claim_revokes`; `forced_takeover` |
| Empty-ring / IER | A commit as `IER.THRE` clears | **Guarded:** clear, recheck, set within the same budget; `KICK` | `neo-test-uart-pace-irq` stress |
| Real-UART-only path | The gate never runs the deferred path | **Guarded by the knobs, with a witnessed handshake and bracketed ticks** (section 11) | the knob builds |

## 13. Prior art (unchanged from r2)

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

**0. Phase A** is the presence probe and the print timing, `docs/THINK-2026-12-13-serial-phase-a.md`, on its own
branch. It lands first.

**1. Phase 1 (polling and tick):**
- the `SERIAL` → `UART` rename; mode and activation;
- records: format-before-lock, the cut, wire expansion;
- the ring, back-pressure, classes and the marker;
- the terminal protocol, at every section 8.6 site;
- sync mode;
- the host model;
- `neo-test-uart-pace`, the tick-gap scenario with its handshake and its control;
- the section 11 legs, the completeness check and fault injection;
- the suite twice.

**2. The THRE interrupt,** with `neo-test-uart-pace-irq`.

**3. Phase 2:** the sink and the mirror as ring consumers. A separate THINK.

Each step is `full-alone`, with a cross-family review of `RING`, `UART` and `TERMINAL` under panic, NMI, stop and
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


## 16. Relay 912, item by item

| Item | Verdict | Answered in |
|---|---|---|
| 1: the absent-UART report can disappear | OPEN | §3. Phase A's probe and its exactly-once delivery to the UART, mirror and sink (phase A note §1.1, built and tested), so phase B doesn't report presence at all |
| 2: activation contradicts boot order; recheck push shares the ISR budget | OPEN | §5 (mode switched under `UART` from the BSP tick handler after two ticks, whenever that is; every `Sync` write precedes it because both take `UART`; a writer re-reads the mode after acquiring; routing at boot kept separate). §6 (the recheck push uses the same 16-byte budget) |
| 3: oversized `Display` runs under a lock; whole-call regression for `write_bytes`; the busy-drain fallback interleaves | OPEN | §4 (format before any lock into 512 bytes, single pass with a counting writer; longer kernel calls cut with ` [serial cut N]` and counted, an explicit change to the atomic unit; format error publishes nothing; nested prints commit first with no lock held; user slices whole: one record up to 4,096 bytes, else the synchronous path while the slice is valid). §9 and §8 (no interleaving fallback remains: critical output goes through the terminal protocol, and a wedged holder is a forced, visibly unreliable takeover) |
| 4: the claim doesn't revoke in-flight UART ownership; phases; the closing line is premature; wire-byte budget | OPEN | §8 (every writer checks `TERMINAL` after acquiring `UART`, so a claim revokes access at the next acquisition; the takeover waits out the longest bounded hold or becomes forced with `unreliable=1`; phases Claimed/Draining/Emitting/Sealed; the nested panic during `Draining` abandons and never resumes; a supersedes rule; `seal()` with a cumulative closing line and TEMT before **each** irreversible action). §4 (the ring stores wire bytes, so 16 KiB is the wire budget) |
| 5: the marker reserve is exhausted by repeated markers | OPEN | §9 (at most one marker in the ring; deltas kept in atomics until a marker can be committed, carried whole; the reserve is one maximum marker including its header; a consumer-side marker after flood-then-silence; the closing line has the totals) and §11 `marker_reserve` |
| 7: the timing witness is not a handshake; an IF-off print can have no tick inside | OPEN | §11 (per-round `HELD`/`ATTEMPTING` handshake with unwitnessed rounds discarded and `witness_missing` failing; bracketing ticks from a per-CPU tick-TSC ring with `tick_witness_missing` failing; the control must fail on `tick_gap_periods` only) |
| 8: SMP contention can drop the PASS record; PASS printed before the fence; no completeness check | OPEN | §5 (back-pressure: a full ring makes the producer drain, so nothing is dropped while the UART progresses), §8.6 (pre-claim PASS frames drained to `H`), §11 (`contention_evidence`; the closing line required with zero loss for completeness; fault injection of truncated and missing ends must fail; expected-reset and multi-boot matchers audited one by one) |
| (PM, relay 949) back-pressure length and deadlock; every panic context, including Seat O's no-mirror panic holding the serial lock | — | §5 "Back-pressure: how long it holds `UART`, and whether it can deadlock" (an ISR never back-pressures). §8.8 (lock owner recorded without GS; contexts P1 to P13, Seat O's being P1 with `panic_holding_uart` built without the mirror) |
| 9: CP-2/3, CP-105, emergency ownership and real-UART rows overclaim | OPEN | §12 (rows restated against the r3 protocols; emergency ownership is guaranteed for every writer that acquires `UART`, and a wedged holder is explicitly a forced, unreliable transcript, not claimed as prevented) |
| 6, 10, 11 | CLOSED | unchanged: §10 (sync mode), §13 (prior art), §15 (open questions) |

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: serial phase B0, a panic path that never waits for the serial lock, in every build

**Seat:** J. **Date:** 2026-12-13. **Base:** `main` (line numbers below are main's) plus phase A
(`claude/serial-phase-a`, `docs/THINK-2026-12-13-serial-phase-a.md`), which B0 is built on. **Status:** design, for
one cross-family read. **r1.1** (same day, before the read): §2.4 narrowed to the probe's verdict only; the sink's
panic functions; the test names as built.

**Class:** core (panic path, cross-CPU). **Gating:** `full-alone`. **Review:** cross-family.

**Replaces** for phase B, by the PM's decision: the ring (`docs/THINK-2026-12-13-serial-print-ring.md`, parked as
is). B0 takes from it only panic context P1.

## 1. The defect, and who needs it fixed

In a build **without** `fb-progress-console`, a CPU that panics while holding `SERIAL` never prints its panic:
1. it is inside `_print`, holding `SERIAL` with IF=0 (`serial.rs:190-194`), or inside `write_bytes` (`:265-270`);
2. it faults; the panic handler's first `serial_println!` (`panic.rs:46`) calls `_print`, which waits on `SERIAL`
   (`:191`) forever. Nothing after it runs: not the message, not audio's panic flush.

The audio lane's deferred-log rechecks (`Plans/RETURN-2026-12-13-audio-deferred-log-recheck-chad.md` item 2 and
`-recheck2-chad.md`) left exactly this: `audio-hda` may be built without the console (`Cargo.toml:450`), so its
guarantee was narrowed to console builds. B0 closes it for every build.

**Console builds already have the fix** (Janus F4, R1-3):
- `on_panic` calls `progress::panic_takeover()` first (`panic.rs:36`); it CASes `PANIC_CPU` from `NO_PANIC` to this
  CPU's APIC id (`progress.rs:145-150`), and a loser halts;
- `serial::enter_panic()` (`panic.rs:42`) sets `PANICKING`, after which `_print` goes to `print_panicking`
  (`serial.rs:92`): try `SERIAL` once; if it is held and `READY` is set, write COM1 through a second, lock-free
  `SerialPort` handle;
- other CPUs halt at their next screen draw (`progress::halt_if_panicked_elsewhere`, `fb/mod.rs:290`);
- `fb_panic_holding_serial` proves it, and its control (`panic_serial_waits`) hangs.

## 2. The design

**B0 builds the same path for builds without the console. Console builds are not changed at all.**

Every B0 item is under one `cfg`, `serial_b0`, which `kernel/build.rs` sets when neither `fb-progress-console`
nor the kill-switch `serial-panic-blocking` is on (Cargo features can't say "unless"). It is written `B0` below.

1. **The claim.** `serial::panic_claim() -> bool`: CAS a `PANIC_CPU: AtomicU32` from `NO_PANIC` to this CPU's
   APIC id, read with CPUID (the same derivation as `progress_logic::panic_cpu_id`, which B0 compiles for non-console
   builds too). `on_panic` calls it first, where console builds call `panic_takeover()`. A loser halts at once.
2. **`enter_panic`, `PANICKING`, `READY` and `print_panicking`** are built under `any(console, B0)` instead of
   `console`. The mirror call inside `print_panicking` stays console-only.
   - So are the log sink's two panic functions, `write_fmt_panicking` (stage with a bounded try of each lock) and
     `panic_flush` (one bounded write-out), and `on_panic` calls `panic_flush` in B0 builds as console builds do.
     With no UART, the sink is where a B0 panic message goes.
3. **Other CPUs stop printing.** In a B0 build, `_print` and `write_bytes` check `PANICKING` first; a CPU that is
   not `PANIC_CPU` halts there. That is the non-console form of the console's halt-at-next-draw.
4. **The forced write is marked.** The first time `print_panicking` fails its try and writes lock-free, it writes
   `[serial] panic: SERIAL held, unlocked writes (forced=1)` first. Once per boot (a `swap` on a flag).
5. **No wait anywhere.** The take is one `try_lock`, with no spin and no timeout. There is no hold that needs a bound.
6. **The kill-switch** `serial-panic-blocking` turns B0 off: the non-console build is main's, blocking print and
   all. The scenario's control is this feature.

### 2.1 The claim against the existing takeover (attack 1)

- **They are never in one build.** `panic_claim` is built only without the console; `panic_takeover` only with it.
  `on_panic` has exactly one first-panic claim in every build, so there is no order between them to get wrong, and
  no window where a second panic passes one claim and not the other.
- **Console builds are byte-identical to main** (section 4), so the reviewed F4/R1-3 order there is untouched.
- **Both use the same id derivation**, so the identity a test reads (`PANIC_CPU`) means the same in both builds.

### 2.2 A second CPU panicking at the same instant

- Both CAS `PANIC_CPU`; exactly one wins. The loser returns from `panic_claim` false and calls `halt_forever`
  before any print, so it writes nothing to the UART.
- **What the transcript shows:** the first panic's message only. The second panic's message is lost by design, as
  in console builds today (P8 in the ring THINK).
- **A recursive panic on the winning CPU** (a fault inside the panic path) also loses the CAS (it is no longer
  `NO_PANIC`) and halts. The first message is cut where the recursion happened.
- **A CPU that was mid-print when the claim landed** finishes the call it is in, and halts at its next `_print` or
  `write_bytes`. If it held `SERIAL`, the panicking CPU's try fails and its lines go out lock-free, so **bytes can
  interleave for at most the rest of each other CPU's in-flight call.** That is the stated cost, and the marker line
  says the transcript's lock was not held.

### 2.3 An NMI or a double fault inside the forced write

- **NMI on the panicking CPU** (IF=0 doesn't mask it): `nmi` → `dump` → `serial_println!` → `_print` →
  `PANICKING` → this CPU is `PANIC_CPU` → `print_panicking`. Its try fails if the panic print holds `SERIAL`, so the
  trap line goes out lock-free, possibly in the middle of a panic line. Then `nmi` halts (`idt.rs:1421-1430`), so
  the rest of the panic message is lost. Nothing waits. Same as console builds today.
- **NMI on another CPU after the claim:** its `_print` sees `PANICKING`, it isn't `PANIC_CPU`, and it halts without
  writing.
- **Double fault inside the forced write:** the write is port I/O on the panic stack and can't fault itself; a #DF
  there means the panic stack ran out. The #DF runs on its IST stack (`idt.rs:297-298`).
  - In product builds `fatal_kernel_trap` panics first (`FATAL_TRAP_PANICS_FIRST`, `idt.rs:782`). That is a
    recursive panic: it loses the claim and halts. Nothing waits.
  - In `neo-test` builds it prints with `serial_println!`, which goes through `print_panicking` as above, then
    halts.
  - **A triple fault resets the machine.** No software path runs (ring THINK P12).
- **Not in B0: an NMI or fatal trap on a CPU holding `SERIAL` with no panic in progress** (ring THINK P11). Its
  `dump` waits on `SERIAL` as on main. In product builds a fatal trap panics before printing, so it reaches B0's
  path. The NMI case stays as today, named here, and isn't the audio lane's need.

### 2.4 The forced path never touches an absent UART

The lock-free write needs `READY`; the locked write needs `SERIAL` to be `Some`.
- **Before `serial::init` runs** (the probe hasn't run): `READY` is false and `SERIAL` is `None`. The forced path
  writes nothing; the try finds `None` and writes nothing. A panic that early has no UART copy, as on main.
- **The probe ran and said absent** (phase A): `init` returns before programming the port, so `SERIAL` stays
  `None` and `READY` stays false. Neither path writes COM1. Phase A's `serial_probe_absent` counts COM1 writes after
  the probe; B0 adds a panic leg to it.
- **The probe ran and said present:** `READY` is set after the port is programmed. That is the only state in which
  the forced path writes.
- **So B0 needs the probe's verdict in every B0 build,** and only that: `presence::probe()` and
  `uart_present()` are compiled under `any(feature = "serial-probe", B0)` (`serial_verdict`, also from
  `build.rs`). Phase A's report line and its deliveries stay behind `serial-probe`, so a B0 build's transcript and
  sink gain no line on a machine with a UART. Phase A's timing counters stay behind `serial-timing`.
- **The other lock-free COM1 writers follow the same verdict** in B0 builds: the stopped-world print
  (`print_stopped`) and the test harness's trap-in-trap writer check `uart_present()` under `serial_verdict`.

## 3. Pitfall consultation (`docs/concurrency-pitfalls.md`)

| CP | Trap | B0 | Discriminator |
|---|---|---|---|
| CP-2 | IF-off spin awaiting a resource this CPU must service | **Guarded:** today's panic print spins at IF=0 on a lock this CPU holds. B0 never waits: one try, then the lock-free write | `panic_holding_serial`; its control hangs |
| CP-37 | A spin lock taken from preemptible and IF=0 contexts deadlocks on one CPU | **Guarded for the panic path:** the panic print is the IF=0 re-entry, and it no longer takes `SERIAL` with a wait | the same |
| CP-51 | A best-effort `try_lock` path silently drops what it carries | **Guarded:** a failed try doesn't drop the line, it writes it lock-free, and the marker says so | the marker line is required in the scenario |
| CP-3 | (the IF-off long-hold family) | **Retained, stated:** the panic lines are written with IF=0 at UART speed; no bound on that time is claimed | none (stated) |
| CP-44 | GS read before the kernel GS is in place | **Guarded:** the claim and the other-CPU check read the APIC id with CPUID, never `gs:`; a panic before GS setup or in an entry path is safe | `panic_holding_serial` runs a leg before trap init |
| CP-10 | Hand-rolled lock-free ordering | **Review item:** the claim is one `AcqRel` CAS; `READY` is stored `Release` after the port is programmed and loaded `Acquire` before a lock-free write; the marker flag is a `swap` | review |
| (new) | A lock-free writer racing a live lock holder on one device | **Accepted and bounded in extent:** two writers can interleave bytes in the 16550's FIFO. The other writer halts at its next print, so the overlap is at most its in-flight call. The UART's registers have no multi-step protocol for transmit (one `outb` to THR after an LSR read), so interleaving garbles text, it doesn't wedge the device | the wedged-AP leg checks the panic text arrives whole when the holder isn't writing |

The last row is added to the bank with the build, as a stated limit.

## 4. Off mode and size

- **Console builds: byte-identical to main.** Nothing B0 adds is built with `fb-progress-console`. Image A is a
  console build, so its kernel `.text` must hash equal to main's (plus phase A) under a fixed `NEO_BUILD_ID`,
  compared by the saved ELFs' hashes, not sizes. **Size delta for image A: 0.**
- **Non-console builds with `serial-panic-blocking`:** byte-identical to main's non-console build (B0 off, the probe
  off). That is the kill-switch equality, checked the same way on one non-console configuration (the audio one).
- **Non-console builds with B0 on:** the claim, the other-CPU check, `print_panicking`, the marker and the probe.
  Expected well under 2 KB of text; the build reports the measured delta on the audio configuration.

## 5. Tests

| Scenario | Build | What it does | Pass | Control |
|---|---|---|---|---|
| `panic_holding_serial` | without the console | this CPU takes `SERIAL`, forgets the guard, panics (the `fb_panic_holding_serial` hook, built for B0) | the transcript has the marker, then the panic message, then the harness verdict | `serial-panic-blocking`: must time out |
| `audio_hda_panic_holding_serial` | the same, with `audio-hda` and QEMU's HDA device | the same, after the driver reports `Running` | the same | the same |
| `panic_holding_serial_early` | without the console | the same, right after `serial::init`, before trap init sets GS | the same | — |
| `panic_serial_other_cpu_halts` | without the console, `NEO_SMP=2` | CPU 1 prints in a loop; CPU 0 panics | CPU 1's print count stops; at most one CPU-1 line after the banner (its in-flight call) | — |
| `panic_serial_wedged_other` | without the console, `NEO_SMP=2` | an AP takes `SERIAL` and never releases it; then the BSP panics | marker, then the BSP's panic message whole; the AP writes nothing after the claim | `serial-panic-blocking`: must time out |
| `panic_serial_second_cpu` | without the console, `NEO_SMP=2` | both CPUs panic on a shared start flag | exactly one panic message; `PANIC_CPU` names its CPU | — |
| `panic_serial_absent` | without the console, `-serial none` (transcript on QEMU's debug console) | a panic after the probe said absent | the premise (verdict absent); no forced write; zero COM1 writes after the probe, panic included | — |
| `fb_panic_holding_serial` | console (unchanged) | as today | as today | as today |

## 6. What B0 doesn't do

- The ring, back-pressure, the exit/power/seal protocol and `Sync` mode stay in the parked ring THINK.
- The IF-off whole-line UART write in ordinary prints is unchanged; phase A's timing measures it.
- P11 (an NMI on a CPU holding `SERIAL` with no panic in progress) is unchanged.
- No time bound is claimed for any print.

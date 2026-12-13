<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: serial phase B0, a panic path that never waits for the serial lock, in non-console builds (r2)

**Seat:** J. **Date:** 2026-12-13. **Base:** `main` plus phase A (`claude/serial-phase-a`,
`docs/THINK-2026-12-13-serial-phase-a.md`), which B0 is built on; line numbers are phase A's tip unless marked
`main`. **Status:** design, revision 2. **Class:** core (panic path, cross-CPU). **Gating:** `full-alone`.
**Review:** cross-family.

**r2** answers relay 970 (`Plans/RETURN-2026-12-13-serial-phase-b0-note-atlas.md`, which read r1 at `60fa1948c`).
The map is in section 8. **The one structural change: the claim word is the routing state.** r1 claimed with one
store and routed on a second (`PANICKING`); an NMI between them deadlocked. In r2 every UART entry point reads the
claim word itself, so there is no second publication and no window.

**Replaces** for phase B, by the PM's decision: the ring (`docs/THINK-2026-12-13-serial-print-ring.md`, parked).
B0 takes from it only panic context P1.

## 1. The defect, and who needs it fixed

In a build **without** `fb-progress-console`, a CPU that panics while holding `SERIAL` never prints its panic:
1. it is inside `_print`, holding `SERIAL` with IF=0 (main `serial.rs:190-194`), or another `SERIAL` holder;
2. it faults; the panic handler's first `serial_println!` (main `panic.rs:46`) waits on `SERIAL` forever.

The audio lane's deferred-log rechecks (`Plans/RETURN-2026-12-13-audio-deferred-log-recheck-chad.md` item 2,
`-recheck2-chad.md`) left exactly this: `audio-hda` may be built without the console, so its guarantee was
narrowed to console builds. B0 closes the serial half. **It makes no claim about audio's own deferred records:**
main has no audio flush in `panic.rs:46-57`, and B0 adds none.

**Console builds already have their fix** (Janus F4, R1-3): `panic_takeover` (main `progress.rs:137`) claims,
`enter_panic` routes `_print` to `print_panicking` (one try of `SERIAL`, else a lock-free write if `READY`), and
other CPUs halt at their next screen draw. **B0 does not touch console builds.**

## 2. The design

**Gate.** Every B0 item is under one `cfg`, `serial_b0`, set by `kernel/build.rs` when neither
`fb-progress-console` nor the kill-switch `serial-panic-blocking` is on (Cargo features can't say "unless"). A
second `cfg`, `serial_verdict`, is set when `serial_b0` or phase A's `serial-probe` is on (section 2.4). A
`neo-test-serial-b0*` feature with `fb-progress-console` is a `compile_error!`, so no B0 scenario can silently
build the console path.

### 2.1 The claim, which is also the routing state

- `PANIC_CPU: AtomicU32`, `NO_PANIC` until the first panic. `on_panic`'s first B0 action is
  `panic_claim()`: one `compare_exchange(NO_PANIC, cpu_apic_id(), AcqRel, Acquire)`.
- **`cpu_apic_id()`** is CPUID only (`progress_logic::panic_cpu_id`: leaf 0xB's x2APIC id when valid, else leaf
  1's initial APIC id). No GS, no per-CPU slot, no LAPIC mapping. `progress_logic` is built under
  `any(console, serial_b0)`.
- **A loser halts** before any print: a second CPU's panic, or a recursive panic on the winner.
- **`gate()`**, called at the top of every UART entry point (section 2.2), reads `PANIC_CPU` once (`Acquire`):
  - `NO_PANIC`: the entry point runs as on main;
  - this CPU's id: the **owner** path (section 2.3);
  - another id: **halt** (`arch::halt_forever`: interrupts off, `hlt` loop).
- **Why one word removes the window** (relay 970 item 3, and the CP-10 state argument): the only transition is
  the CAS from `NO_PANIC` to an id, and it is both the claim and the routing. Any print that reads the word after
  the CAS takes the panic routing; any that read `NO_PANIC` started before it (section 2.5). An NMI on the owner
  right after the CAS reads its own id and takes the owner path; an NMI on another CPU reads a foreign id and
  halts. There is no second store for either to miss.
- `PANICKING` and `enter_panic` stay console-only. B0 doesn't build them.
- The kill-switch build has **no** claim, as main's non-console build has none.

### 2.2 Every COM1 writer, and its gate

**The search,** over `kernel/src` at phase A's tip:
`grep -rn --include=*.rs -E "SerialPort::new\(|SERIAL\.(lock|try_lock)\(|0x3[fF]8|uart_16550::|COM1 \+" kernel/src`,
then each hit's enclosing function. Numeric hits in `ai/ops` and test vectors are float constants and are dropped.

| Writer | What it does | Built in B0 | B0 gate |
|---|---|---|---|
| `serial::init` + `presence::deliver_to_uart` | programs COM1, reports the probe (BSP, before APs) | yes | none needed: runs before `SERIAL` is published; a panic inside it sees `READY` false |
| `presence::probe` | scratch-register writes, LSR read | yes (`serial_verdict`) | none: before init; its I/O is the probe |
| `_print` | the ordinary print | yes | `gate()`; owner → `print_panicking` |
| `_print_isr` (`serial_println_isr!`, e.g. `wake_trace.rs:249`) | UART only, no sink | yes | `gate()`; owner → `print_panicking_uart` (UART only, as today) |
| `write_bytes` (user `SYS_WRITE`) | raw bytes | yes | `gate()`; owner → dropped (no user output after a panic) |
| `write_uart_only` (phase A timing summary) | UART only | with `serial-timing` | `gate()`; owner → `print_panicking_uart` |
| `print_stopped` (`power-stop-cpus`, K4) | lock-free UART | with `power-stop-cpus` | `gate()` first, so a claim overrides the stopped world: owner → `print_panicking_uart`; a non-owner halts |
| `try_read_byte` (`serial-stdin`) | takes `SERIAL` to read | with `serial-stdin` | `gate()`; owner → `None` (no receive after a panic) |
| `print_panicking` / `print_panicking_uart` | the owner's path | yes | they are the gate's target |
| `print_except_progress` | dma-isolation's print | **no** (`all(dma-isolation, console)`) | — |
| test only: `panic_holding_lock_for_test`, `hold_forever_for_test`, `gp_holding_lock_for_test` | take `SERIAL` and keep it | scenario features | none: they are the fixtures |
| test only: the trap-in-trap writer (`test_harness.rs:11540`) | lock-free, once, then exits | `neo-test` | none: it never takes `SERIAL`, writes only under `uart_present()` (`serial_verdict`) and ends the run |

**What a non-owner CPU can still emit after the claim** (relay 970 item 2, narrowed):
- **at most one outstanding call per CPU:** the call it had already admitted (read `NO_PANIC`) before the CAS.
  That includes a call still **waiting** for `SERIAL`, and its log-sink tail (main `serial.rs:202`, `:277`);
- every later entry, through any writer above, reads the claim and halts;
- **no promise that the outstanding call finishes:** a holder that is itself broken may never release, and a
  waiter on a lock the owner keeps (the owner never takes `SERIAL` with a wait, but a CPU that panicked holding it
  never releases it) spins forever. Neither stops the owner, which never waits for `SERIAL`.

### 2.3 The owner's path

- **`print_panicking(args)`**: with IF=0, one `SERIAL.try_lock()`. If it gets the lock and the port is `Some`,
  write through it. If not and `READY` is set, write through a second, lock-free `SerialPort` handle; the first
  such write is preceded, once per boot, by `[serial] panic: SERIAL held, unlocked writes (forced=1)` (a `swap` on
  a flag). Then stage the line in the sink with `log::write_fmt_panicking`.
- **`print_panicking_uart(args)`**: the same UART part, no sink (for `_print_isr` and the UART-only writers).
- **The sink's panic functions** (`log::write_fmt_panicking`, `log::panic_flush`, and in `block_sink` their
  `try_lock_bounded` and `PANIC_LOCK_SPINS`) are built under `any(console, serial_b0)`, and `on_panic` calls
  `panic_flush` in B0 builds as console builds do. **Their policy is main's console policy, unchanged:** staging
  retries each sink lock for at most `PANIC_LOCK_SPINS` (1,000,000) spins and drops the line, counted, if it fails;
  `panic_flush` makes one bounded attempt to write the staging out. Neither is one try, and neither is wait-free.
  With no UART, the sink is where a B0 panic message goes.

**What "never waits" means, narrowed** (relay 970 item 5): **the panic path never waits for `SERIAL`.** It still
polls the UART: `uart_16550` 0.3.2 sends each byte by retrying until LSR says the transmitter is empty
(`src/port.rs:117-122`, `:150`). A UART that never asserts THRE makes the owner's first byte spin forever, whether
locked or forced. That is unbounded and is assumed away (working hardware), as it is for every print today.
`READY` says the port was programmed, not that it will make progress.

### 2.4 The forced path never touches an absent UART

- The lock-free write needs `READY`; the locked write needs `SERIAL` to be `Some`.
- **Before `serial::init`:** `READY` false, `SERIAL` `None`: neither path writes COM1.
- **The probe said absent:** `init` returns before programming or publishing (phase A `serial.rs:82`), so both
  stay unset: neither path writes COM1.
- **Present:** `READY` is stored (`Release`) after the port is programmed and published; the forced path loads it
  (`Acquire`).
- **B0 needs the probe's verdict, and only that:** `presence::probe()` and `uart_present()` are built under
  `serial_verdict`, with every caller that needs them (`init`, `print_stopped`, the trap-in-trap writer). Phase A's
  report line and deliveries stay behind `serial-probe`, so B0 adds no line to a transcript or a sink.
  - The kill-switch removes B0's implicit verdict; it doesn't override an explicitly selected `serial-probe`.
  - **The guarantee is no COM1 write after the probe**, not zero probe I/O: the probe itself writes the scratch
    register.

### 2.5 NMI and double fault

All of this assumes trap init has run (IDT and TSS installed). **Before `arch::init_traps`, B0 promises nothing
about exception delivery**: a fault there has no IDT and the CPU shuts down.

- **NMI on the owner, at any point after the CAS** (including before its first print): `nmi` → `dump` →
  `serial_println!` → `_print` → `gate()` reads this CPU's id → `print_panicking`. Its try fails if the owner's
  interrupted print held `SERIAL`, so the trap line goes out lock-free, possibly inside a panic line. Then `nmi`
  halts (`idt.rs:1421-1430`): the rest of the panic message is lost. Nothing waits for `SERIAL`.
- **NMI on another CPU after the CAS,** even one that holds `SERIAL`: its `dump`'s `_print` reads a foreign id and
  halts before taking the lock.
- **NMI before any claim on a CPU holding `SERIAL`** (ring P11): `dump` waits on `SERIAL`, as on main. **Excluded
  from B0**, stated; no claim exists yet, so this is not the window above.
- **Double fault** (on its IST stack, main `idt.rs:297-298`). A #DF has several causes (a fault while delivering
  another, a stack overflow among them).
  - Product builds panic first (`FATAL_TRAP_PANICS_FIRST`, main `idt.rs:782`, `:818`): on the owner that is a
    recursive panic, which loses the claim and halts; on another CPU it loses too and halts. Nothing prints.
  - `neo-test` builds print a trap line through `_print`: the owner takes the owner path, another CPU halts at the
    gate.
- **A failed #DF delivery** is a triple fault: the processor enters shutdown. What happens next (reset, or a
  hypervisor's report) is the platform's response; no B0 code runs (Intel SDM vol. 3, the #DF entry).

## 3. Pitfall consultation (`docs/concurrency-pitfalls.md`)

| CP | Trap | B0 | Discriminator |
|---|---|---|---|
| CP-2 | IF-off spin awaiting a resource this CPU must service | **Guarded:** the panic print never waits for `SERIAL` | `panic_holding_serial`; its control times out |
| CP-37 | (analogy) same-CPU self-deadlock on a spin lock | **Guarded by analogy only:** main's `SERIAL` holders already mask interrupts, so this is panic/NMI re-entry, not CP-37's preempted IF=1 holder; the fix is the same (never wait on re-entry) | the same, plus `panic_serial_nmi_window` |
| CP-109 | A fatal trap that prints before it panics | **Changed for non-console builds:** B0 gives them the panic path CP-109's fix assumed. Product fatal traps still panic before printing; the `neo-test` trap print and P11 stay as CP-109 states them | `panic_holding_serial`, `panic_serial_nmi_window` |
| CP-51 | A best-effort `try_lock` that silently drops | **Guarded:** a failed try writes lock-free, and the marker says so | the marker is required where the lock was held |
| CP-3 | IF-off long hold | **Retained, stated:** panic lines go out with IF=0 at UART speed; no time bound | none (stated) |
| CP-44 | GS read before the kernel GS | **Guarded:** the claim and the gate read CPUID only | `panic_holding_serial_early` (after SSE, before trap init) |
| CP-10 | Hand-rolled lock-free ordering | **State argument, section 2.1:** one word is both claim and route; the CAS is `AcqRel`, the gate's load `Acquire`; `READY` is `Release`/`Acquire`; the marker flag a `swap` | `panic_serial_nmi_window` and its control |
| (new) | A lock-free panic writer racing a live holder on one UART | **Accepted, narrowed:** bytes can interleave with each other CPU's one outstanding call (section 2.2); after it, that CPU halts at its next entry. A UART's transmit is one `outb` after an LSR read, and neither writer touches DLAB, divisor or FIFO control after init, so text can garble but no software ownership cycle forms. Assumes working hardware (section 2.3) | `panic_serial_other_cpu_halts` (live writer, halt witness per entry point); `panic_serial_wedged_other` (silent holder, intact text) |

The new row is added to the bank with the build.

## 4. Off mode and size

- **Console builds: byte-identical to main plus phase A.** Nothing B0 adds is built with the console. Image A is a
  console build: its kernel `.text` is compared by hash of the saved ELF, fixed `NEO_BUILD_ID`, same toolchain,
  profile and feature list, against the pinned main-plus-phase-A baseline. Sizes alone aren't evidence.
- **Non-console with `serial-panic-blocking`:** byte-identical to the same baseline's non-console build (the
  audio configuration), compared the same way.
- **Non-console with B0:** the claim, the gate at each writer, the owner path, the marker, the sink panic
  functions and the probe's verdict. **"Under 2 KB" is an estimate;** the build reports the measured delta.

## 5. Tests

All B0 scenarios are built without the console (the `compile_error!` above). Each verdict ends with a terminal
`NEO_TEST/1` line and the debug-exit; xtask keeps the existing BEGIN and single-terminal checks and adds exact
counts.

| Scenario | Setup | Pass (kernel verdict + xtask) | Control |
|---|---|---|---|
| `panic_holding_serial` | this CPU takes `SERIAL`, forgets it, panics | marker once, before the banner; the panic message whole; one banner; one PASS | `serial-panic-blocking`: times out |
| `audio_hda_panic_holding_serial` | the same with `audio-hda`, after the driver reports `Running` | the same (serial progress only; no audio-flush claim) | the same |
| `panic_holding_serial_early` | the same, after SSE and before `arch::init_traps` (no GS); its verdict uses only CPUID, the UART and the debug exit | the same | — |
| `panic_serial_before_init` | a panic before `serial::init`; transcript on QEMU's debug console | zero COM1 writes (counted in both owner branches); one banner on debugcon | — |
| `panic_serial_absent` | `-serial none`; the probe says absent; a sink installed; then a panic | the premise; no forced write; zero COM1 writes after the probe; the panic message read back from the sink after `panic_flush` | — |
| `panic_serial_other_cpu_halts` | CPU 1 loops over `_print`, `_print_isr` and `write_bytes`; CPU 0 panics | CPU 1 reaches the gate's halt (a test witness records which entry point); its print count stops; at most one CPU-1 line after the banner; text may be corrupt during the overlap, so only counts are checked | — |
| `panic_serial_wedged_other` | CPU 1 takes `SERIAL` and spins; CPU 0 panics; its verdict then sends CPU 1 an NMI | marker; the panic message whole; CPU 1's NMI reaches the gate's halt (witness) within a bounded wait | `serial-panic-blocking`: times out |
| `panic_serial_nmi_window` | CPU 0 panics holding `SERIAL`; a test hook sends **itself** an NMI right after the CAS, before any panic print | the NMI's trap line on the transcript after the marker, and a PASS from the NMI path | `-control`: routing on a separate later flag (r1's design) must time out |
| `panic_serial_second_cpu` | both CPUs released by one flag to panic | exactly one banner and one message; **the loser's witness** (it lost the CAS and halted) seen by the winner before it exits, within a bounded wait, else FAIL `no_loser_witness` | — |
| `fb_panic_holding_serial` (console) | unchanged | unchanged | unchanged |

## 6. What B0 doesn't do

- The ring, back-pressure, the exit/power/seal protocol and `Sync` mode stay parked.
- Ordinary prints keep their IF-off whole-line UART write; phase A measures it.
- P11 (an NMI or fatal `neo-test` trap on a `SERIAL` holder with no panic claimed) is unchanged.
- No time bound for any print, and no liveness on a UART that never drains.
- No audio deferred-record flush on panic.

## 7. Prior art

As phase A and the ring note (section 13 there); B0 copies main's own console path (F4/R1-3) to a second
configuration and adds no outside code.

## 8. Relay 970, item by item

| Item | Verdict | Answer |
|---|---|---|
| 1: claims exclusive, CPUID identity; "every build" excludes the kill-switch | PASS | §2.1: the kill-switch build has no claim, stated |
| 2: `_print_isr`, `write_uart_only`, stopped world and receive bypass the check; bound is one outstanding call per CPU, incl. a waiter and the log tail | FAIL | §2.2: the writer search and table, a `gate()` at every writer; the bound narrowed to one outstanding call per CPU with no completion promise |
| 3: NMI between claim and `enter_panic`; #DF and triple-fault wording; IDT assumption | FAIL | §2.1: the claim word is the route (no second store); §2.5: #DF causes, shutdown, platform response, before-trap-init exclusion; `panic_serial_nmi_window` with a control |
| 4: absent/uninitialised UART | PASS | §2.4 keeps it; verdict helpers and callers listed; "no write after the probe", not zero probe I/O |
| 5: "no wait anywhere" overclaims; non-console log routing missing | FAIL | §2.3: "never waits for `SERIAL`", UART polling unbounded on working hardware; the sink panic functions gated and their bounded-retry policy stated |
| 6: off mode, measurements | PASS | §4: one pinned main-plus-phase-A baseline, ELF hashes; the estimate labelled |
| 7: tests don't discriminate (wrong build, absent leg, second-CPU false pass, wedged AP, early leg) | FAIL | §5: the `compile_error!`; a non-console absent leg with sink readback; a before-init leg; the loser witness; an active-writer leg with halt witnesses per entry point; the wedged leg's NMI halt witness; the early hook after SSE with a GS-free verdict |
| 8: CP-37 analogy, CP-109 missing, new row overclaims, CP-10 needs the state argument | FAIL | §3 |

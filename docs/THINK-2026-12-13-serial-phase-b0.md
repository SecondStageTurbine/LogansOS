<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: serial phase B0, a panic path that never waits for the serial lock, in non-console builds (r3)

**Seat:** J. **Date:** 2026-12-13. **Base:** `main` plus phase A (`claude/serial-phase-a`,
`docs/THINK-2026-12-13-serial-phase-a.md`, PR #250), which B0 is built on; line numbers are phase A's tip unless
marked `main`. **Status:** design, revision 4, built on `claude/serial-phase-b0`; this copy is the one in the build's tree. **Class:** core (panic path, cross-CPU). **Gating:** `full-alone`.
**Review:** cross-family.

**r2** answers relay 970 (`Plans/RETURN-2026-12-13-serial-phase-b0-note-atlas.md`, which read r1 at `60fa1948c`).
The map is in section 8.

**r4** answers relay 982 (`Plans/RETURN-2026-12-13-serial-phase-b0-note-r3-atlas.md`), whose one open item was
the sink-tail description: §2.2 part 2 now describes the real tail (a waiting inner lock, inline I/O, a serial
diagnostic that is gated like any print), bounds pending tails per suspended call frame across threads and
interrupt contexts, says what the owner tolerates, and lists the writers outside the promise. No design change.

**r3** answered relay 976 (`Plans/RETURN-2026-12-13-serial-phase-b0-note-r2-atlas.md`), whose one open finding was
the admission bound: a gate at the top of a writer runs before its interrupt mask, so an interrupt-context print can
be admitted inside an already-admitted outer print, and both write after the claim. **r3 moves every gate inside
its writer's IF-off section, immediately before the lock acquisition (or, for the lock-free writers, the first
byte).** Section 2.2 states the bound that gives, and proves it; section 5 adds the deterministic nested leg. The map
is in section 9.

**r2's structural change:** the claim word is the routing state.** r1 claimed with one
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
- **`gate()`**, called in every UART entry point **inside its IF-off section, immediately before the lock
  acquisition or the first byte** (section 2.2), reads `PANIC_CPU` once (`Acquire`):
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

**Where the gate sits** (r3, relay 976 item 2). Each writer's UART work is already one `without_interrupts`
section (main `serial.rs:190`, `:250`, `:265`, `:285`; phase A's timed variant and `write_uart_only`; the
stopped-world print). The gate is the **first statement inside that section**, before `SERIAL.lock()` (or, for
`print_stopped`, before the lock-free handle's first byte). Call the stretch from the gate's load to the end of
the section a **UART section**. In the owner case the section is abandoned and the owner's path runs instead; in
the halt case the CPU halts inside it.

**The bound, stated in two parts** (relay 976 asked that UART operations and sink tails be bounded separately):

1. **COM1 writes by a non-owner CPU after the claim: at most one UART section per CPU,** the one whose gate load
   read `NO_PANIC` before the CAS. Proof:
   - a UART section runs with IF=0, so no maskable interrupt (timer, IPI, device) can start a second UART section
     on that CPU until it ends; a thread switch can't happen inside it either;
   - an **NMI** inside it runs `dump`, whose `_print` reaches its own gate. If the claim is already visible, that
     gate halts the CPU (zero further writes, and the interrupted section never resumes). If not, the NMI's section
     either is the CPU's one residual section (the interrupted one never resumes, because `nmi` halts) or waits on
     a `SERIAL` this CPU holds, which is the excluded P11 deadlock (no further writes);
   - when the section ends, every later UART section on that CPU begins with a gate load after the claim, and
     halts. A section that is **waiting** for `SERIAL` at the claim counts as its one section;
   - **nothing promises the section finishes:** a broken holder may never release, and a waiter on a lock a
     panicked CPU never releases spins forever. Neither stops the owner, which never waits for `SERIAL`.
2. **IF-on sink tails: what they really do, and their bound** (r4, relay 982 item 3).
   - **What a tail is.** After its UART section, `_print` and `write_bytes` call `log::write_fmt` with interrupts on
     (main `serial.rs:202`, `:277`). Only the outer `SINK` acquire there is a try (`block_sink.rs:547`). The
     `SinkWriter` then calls `append` (`:762`), which takes **`self.inner.lock()` with a wait** (`:212`), can flush
     staging inline (`:223`, `:238`) and so do block-device I/O (`:280`), and on a write failure marks the sink
     degraded, setting `IN_FLUSH` (`:347`), and **prints a diagnostic with `serial_println!`** (`:348`; the other
     sink diagnostic is `:176`). So a tail is not try-only, not bounded in time, and not sink-only: it can re-enter
     the UART.
   - **The diagnostic re-entry is gated like any print.** It goes through `_print`, whose gate is the first
     statement of its UART section (part 1). After the claim, a non-owner's diagnostic halts at that gate, holding
     whatever sink locks its tail held and leaving `IN_FLUSH` set. A diagnostic whose gate read `NO_PANIC` before
     the claim **is** that CPU's one residual UART section, so part 1's bound is unchanged: a tail can't add a
     second COM1 section on a CPU. The build has no other sink path to COM1 (`block_sink.rs` and `log/mod.rs`
     print only through `serial_println!`).
   - **How many tails can be pending at the claim: one per suspended call frame, across threads and interrupt
     contexts,** with no CPU-wide bound. A thread whose UART section ended can be descheduled before or inside its
     tail (main documents the preemptible sink context, `block_sink.rs:525-533`), and so can a second and a third
     thread on the same CPU; interrupt and NMI frames add theirs. B0 promises no limit on that number and no
     completion for any of them.
   - **What the owner tolerates.** Any of those tails, or a halted CPU, may keep `SINK` or the sink's inner lock for
     good and leave `IN_FLUSH` set. The owner never waits on them unbounded: its staging tries each sink lock for at
     most `PANIC_LOCK_SPINS` (1,000,000) spins (`block_sink.rs:563`, `:567`) and drops the line, counted, on
     failure (`:589`-`:590` for `SINK`, `:596`-`:597` for inner); a set `IN_FLUSH` drops it, counted (`:585`-`:586`);
     `panic_flush` gives up on a held lock (`:635`, `:641`), best effort and uncounted. That bounds each attempted
     lock, not the panic as a whole.
   - **The panic output survives them:** the owner's UART copy goes out before its sink staging (main `serial.rs:94`,
     `:115`) and never touches the sink, so a held sink lock costs the owner at most the bounded tries and the
     sink copy of that line.

**Writers outside the promise, with no gate and no local masking** (relay 982): **startup** `serial::init` and the
**presence probe** (`presence::probe`) and **report delivery** (`presence::deliver_to_uart`) run on the BSP before
`SERIAL` is published and before any AP or panic claim can exist, so they need no gate; the **test-only raw escape**
below ends the run. B0 promises nothing about them beyond section 2.4's absent-port rule.

**The test-only trap-in-trap failure writer** (`test_harness.rs:11540`) is a terminal, lock-free escape: it runs
once per boot, writes one failure line only under `uart_present()`, and exits QEMU. It is **not** one of B0's
gated writers and B0 makes no admission promise for it; it exists only in `neo-test` builds, and it ends the run,
so it can't add an unbounded tail.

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
  **It must tolerate a sink a halted CPU still holds** (section 2.2 part 2): a lock held for good costs each
  staging attempt its bounded tries and the line (counted); a set `IN_FLUSH` drops the line (counted);
  `panic_flush`'s lock failures end it, best effort and uncounted. Normal sink policy is unchanged.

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
| (new) | A lock-free panic writer racing a live holder on one UART | **Accepted, narrowed:** bytes can interleave with each other CPU's **one residual UART section** (section 2.2, part 1: the gate sits inside the IF-off section, so no interrupt can admit a second); after it, that CPU halts at its next section. A sink tail's diagnostic re-entry is a COM1 writer too and passes the same gate, so it is either that one section or a halt (part 2); pending tails are per suspended call frame, unbounded, and the owner only tries their locks, bounded. A UART's transmit is one `outb` after an LSR read, and neither writer touches DLAB, divisor or FIFO control after init, so text can garble but no software ownership cycle forms. Assumes working hardware (section 2.3) | `panic_serial_nested_admission` (the interrupt-before-mask schedule: exactly one residual section, then a halt; its control, the gate at function entry, writes two); `panic_serial_other_cpu_halts*` (a live writer per entry point); `panic_serial_wedged_other` (silent holder, intact text) |

The new row is added to the bank with the build.

## 4. Off mode and size

- **Console builds: byte-identical to main plus phase A.** Nothing B0 adds is built with the console. Image A is a
  console build: its kernel `.text` is compared by hash of the saved ELF, fixed `NEO_BUILD_ID`, same toolchain,
  profile and feature list, against the pinned main-plus-phase-A baseline. Sizes alone aren't evidence.
- **Non-console with `serial-panic-blocking`:** byte-identical to the same baseline's non-console build (the
  audio configuration), compared the same way.
- **Non-console with B0:** the claim, the gate at each writer, the owner path, the marker, the sink panic
  functions and the probe's verdict. **Measured on the build (relay 994):** +4,352 B of kernel `.text` on the
  `audio-hda` configuration, against the earlier "under 2 KB" estimate, which left out the sink's panic
  functions (about 1.3 KB, main's console code now built here) and the dev profile's generic `u32`
  compare-exchange (about 1.2 KB). The per-function breakdown is in the PM's record. Net `.text` deltas
  include the optimizer's inlining choices (relay 994 saw `_print` grow while unrelated callers shrank in
  another configuration), so they are not a sum of the added source routines.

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
| `panic_serial_other_cpu_halts`, `…_isr`, `…_bytes` | one boot per entry point (relay 976: one CPU reaches one terminal halt per boot): CPU 1 loops on `_print`, `_print_isr` or `write_bytes`; it signals, then CPU 0 panics | CPU 1 halts at that entry point's gate (the per-entry witness); memory counters: its UART sections completed after the claim ≤ 1; at most one CPU-1 line after the banner; text may be corrupt, so only counts are checked | — |
| `panic_serial_nested_admission` | relay 976's schedule, forced: CPU 1 enters `_print` (IF=1, before its UART section); a test hook there calls the interrupt-context print `_print_isr` at that instruction boundary, as a timer interrupt would; inside that call's UART section, after its gate read `NO_PANIC`, the hook signals CPU 0 and holds until the claim is visible; CPU 0 panics | CPU 1's post-claim UART sections = **1** (the nested one); CPU 1 then halts at the **outer `_print`'s** gate (witness `Print`); the outer call writes nothing | `-control`: the gate at function entry (r2): the outer `_print` was admitted before the nested call, so it writes too; must FAIL `post_claim_sections=2` |
| `panic_serial_wedged_other` | CPU 1 takes `SERIAL` and spins; CPU 0 panics; its verdict then sends CPU 1 an NMI | marker; the panic message whole; CPU 1's NMI reaches the gate's halt (witness) within a bounded wait | `serial-panic-blocking`: times out |
| `panic_serial_nmi_window` | CPU 0 panics holding `SERIAL`; a test hook sends **itself** an NMI right after the CAS and **holds there until it is delivered** (the NMI's verdict exits the run; a bounded hold that ends without it fails `nmi_not_delivered`), before any panic print | the NMI's trap line on the transcript after the marker, and a PASS from the NMI path | `-control`: routing on a separate later flag (r1's design), stored only after the hook: the NMI's `dump` waits on `SERIAL` and the run must time out |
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

## 9. Relay 976, item by item

| Item | Verdict | Answer |
|---|---|---|
| 1: exclusive claim, CPU identity | PASS | unchanged |
| 2: writer omissions | CLOSED | unchanged; the test-only trap-in-trap writer is named in §2.2 as a terminal test escape with no admission promise |
| 2: one outstanding call per CPU is false (an interrupt admitted before the outer call's mask) | OPEN | §2.1/§2.2: the gate moves inside each writer's IF-off section, before the lock or first byte; the bound is now one residual UART section per non-owner CPU, proved for maskable interrupts, thread switches and NMI; sink tails bounded separately, per nesting level, writing no COM1, and the panic output survives them |
| 3, 4, 5, 6 | CLOSED / PASS | unchanged |
| 7: per-entry coverage needs separate boots; nested schedule not forced; NMI hold | OPEN | §5: three `other_cpu_halts` boots, one per entry point, with post-claim section counters; `panic_serial_nested_admission` forces the schedule, with a function-entry-gate control that must write twice; the NMI hook holds until delivery |
| 8: the new row's bound | OPEN | §3: the row states the section bound and names the nested leg |

## 10. Relay 982, item by item

| Item | Verdict | Answer |
|---|---|---|
| 1, 2, 4, 5 | CLOSED / PASS | unchanged |
| 3: sink tails misdescribed (blocking inner lock, inline I/O, serial diagnostic at `:348`; per thread frame, not per nesting level) | OPEN | §2.2 part 2 rewritten: the real tail; its diagnostic re-entry passes the same gate, so part 1's one-section bound stands; pending tails per suspended call frame, no CPU-wide bound, no completion; the owner's bounded tries and counted drops, `IN_FLUSH`, a halted CPU keeping sink locks; §3's row updated; the ungated startup and test writers listed |

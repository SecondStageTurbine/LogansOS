<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: kernel prints made under a lock, with interrupts off, or in an interrupt handler

**Seat:** J. **Asked by:** the PM, 2026-12-13, after Seat O's audio finding. **Base:** `main` effa18bf5.
**Scope:** every print in `kernel/src` (serial, the block log sink, the framebuffer progress console). This is an
audit only: nothing here changes code. Seat O is fixing the audio driver; the audio stream code is on Seat O's
branches, not on `main`, so it isn't in this table.

## 1. Short answer

- **The cost isn't mainly in the call sites. It's in `serial::_print` itself.** Every kernel print writes the
  UART with interrupts off and the `SERIAL` lock held for the whole line, and it waits for the transmitter to
  empty before each byte (section 3). On a machine with a real 16550 that's about 0.26 ms per byte at the
  38400 baud we configure, so about 21 ms for an 80-byte line. Whatever lock the caller holds is held that
  long too. QEMU doesn't pace its UART, so no gate run has ever shown this cost.
- **The framebuffer progress console adds its own per-line cost** on the caller's thread. Seat O measured
  about 20 ms per line; I did not measure it. It runs only from framebuffer start until the compositor takes
  the screen (`main.rs:1113`, `fb/mod.rs:293`). So it hits boot, and builds that never start the desktop.
- **Fix the two shared paths first, then the few hot call sites.** After that, nearly everything else is a
  probe-time, one-shot or error line that can stay as it is (section 5).
- **Lines checked:**
  - 1,168 print sites outside `test_harness*.rs` and the host-only `*_logic.rs`;
  - the scanner flagged 399 of them, and I read each flagged group by hand;
  - 14 interrupt entries, plus the timer handler, traced by hand.
- **Section 7 answers the separate runbook question.**

## 2. Method (re-runnable)

1. **Find the print paths and what each one locks.**
   - `serial::_print` (`drivers/console/serial.rs:177`) runs every `serial_println!`. It writes the UART
     under `SERIAL` inside `without_interrupts` (`:191`). It then calls `log::write_fmt`, which takes
     `SINK.try_lock()` and never waits (`log/block_sink.rs:547`). Then it calls `progress::write_fmt`, which
     takes `CONSOLE.try_lock()` for the line and `FB.try_lock()` for each glyph cell (`fb/progress.rs:204`,
     `:270`).
   - `serial::write_bytes` (`:264`) is SYS_WRITE's user output: the same UART lock, plus the sink. It doesn't
     go to the progress console.
   - `serial_println_isr!` (`:244`) writes the UART only. It is compiled only under `neo-test` or
     `power-control`.
   - Local wrappers: `say!` in `net/rtl8125.rs:88` and `i2c_hid/touchpad.rs:250`.
2. **Find the interrupt entries by hand.** These are the `*_body` functions in `arch/x86_64/idt.rs:1182-1290`,
   `timer_rust_handler` (`arch/x86_64/timer.rs:345`), `cpu_stop::stop_ipi`, and the exception handlers. For
   each one, read what it calls, two or three levels down (section 4.1).
3. **Note that every syscall body runs with IF=0.** `SFMASK` clears IF on SYSCALL entry (`syscall.rs:717`),
   so a print in a syscall body is an interrupts-off print unless that syscall turned interrupts back on.
4. **Run the scanner.** It's at the end of this note (`pul.py`); run it from the repo root with
   `python3 pul.py kernel/src > hits.tsv`. For each print it tags:
   - `LOCK[...]`: a guard bound by `let g = X.lock();` or `if let Some(g) = X.try_lock()`, still in scope and
     not `drop`ped;
   - `self:Mutex<T>`: a print inside a method of a type that some static or field holds inside a lock;
   - `IRQOFF`: inside `without_interrupts(|| { ... })` or after `interrupts::disable()`;
   - `ISR-REACH`: inside a function an interrupt entry reaches by name.

   It is a brace-depth heuristic, and each tag has known false-positive cases:
   - `self:` fires for every type with the same name (`Inner`);
   - `ISR-REACH` matches by function name only, so `new`, `poll` and `drop` over-match;
   - guards taken by a caller one level up are missed (Seat O's audio case is that shape; the `self:` tag is
     the partial cover for it).

   So the tags are a reading list, not a verdict.
5. **Read each flagged site.** For each one, record:
   - the lock;
   - who else takes that lock, and on what deadline;
   - hot path, or probe/error/one-shot;
   - the build it's in (product, a feature, or `neo-test`);
   - a severity.

   False positives I removed by reading:
   - `let x = *L.lock();`, `L.lock().clone()` and `mem::take(&mut *L.lock())` copy the value out and drop the
     guard at once. Examples: `xhci_hotplug.rs:116`, `xhci_silicon.rs` `CHOICE`/`HANDOFF`, mt7601u
     `READBACK_MAC`.
   - `process.rs:5104` and `:5854` hold only a temporary.

## 3. The two shared paths (the root of the cost)

**The UART write (`serial.rs:191`, `:219`, `:251`, `:266`).**
- What it does:
  - `uart_16550` 0.3.2's `SerialPort::init` sets divisor 3, which is 38400 baud 8N1 (`src/port.rs:79`).
  - `send_raw` polls LSR bit 5 before every byte (`src/port.rs:103-128`). With the FIFO enabled, bit 5 means
    the transmit FIFO is empty, so the FIFO never batches and each byte waits a full character time.
  - The whole formatted line is written inside `without_interrupts` with `SERIAL` held.
- What that costs:
  - On this CPU: about 0.26 ms per byte with interrupts off. Timer ticks, reschedule IPIs and device
    interrupts all wait.
  - On the other CPUs: any of them printing spin on `SERIAL`, also with interrupts off.
  - Any lock the caller holds is held for the whole line.
- Where it applies:
  - **Real UART (the OptiPlex):** the full cost above.
  - **QEMU:** none, so the gate can't see it.
  - **Zenbook:** I expect none, because a read of an unclaimed port returns 0xFF, which has bit 5 set.
    That's an inference; I haven't checked it on the machine.

**The framebuffer progress console (`fb/progress.rs:204`).**
- What it does:
  - The caller draws its own line, glyph by glyph, holding `CONSOLE` for the line.
  - `FB` is only ever tried, and is held per cell, so neither lock can deadlock.
- What it costs:
  - The caller's own locks are held for the whole draw. Seat O's figure is about 20 ms per line.
- When it applies:
  - `fb-progress-console` builds (the Zenbook images), until the compositor takes the screen.
  - The desktop session itself doesn't pay it, because the mirror is stopped by then.

**The block log sink (`log/block_sink.rs`).**
- What it does:
  - It never waits for its lock: contended lines are dropped and counted (CP-37).
  - A print that fills the 4 KiB staging buffer runs a block write and a device flush synchronously in the
    printer (`append` → `flush_locked`, `:210-245`), with the printer's locks held.
- Who installs it: only `test_harness` (scenarios and bare-metal evidence images).
- What already handles the interrupts-off callers: the stage-only sections (CP-71) used by
  `ai/admission.rs:408` and `process.rs:5854`.

## 4. The table

**Severity:**

| Level | Meaning |
|---|---|
| S1 | Hot path in a product build, with a real deadline on the same lock or CPU |
| S2 | Per-request, or a repeatable error path with no throttle, or a widely shared lock held at IF=0 |
| S3 | Probe-time, one-shot, fatal, or test-only and harmless |
| — | Leave as is, by design |

"UART+fb" in the cost column means the section 3 cost lands under that lock.

### 4.1 Interrupt handlers

| Where | Context and lock held | Who else needs it, deadline | When it prints | Build | Sev |
|---|---|---|---|---|---|
| `drivers/accel/virtio_accel.rs:784` `poll_used` (from `handle_interrupt` → `poll_all_completions(true)`, `:393`, `:841`) | ISR, IF=0; `DEVICES` + `device.inner` | submitters on any CPU (`submit` takes `inner`); every other interrupt on this CPU | **every completion, no throttle** | `virtio-accel` (QEMU device) | S2 |
| `drivers/block/virtio_blk.rs:1089`, `:1100` `finish_completion` (from `handle_interrupt` → `poll_all_completions`, `:1711`) | ISR, IF=0; `VIRTIO_DEVICES` | every block submitter | first 32 completions, then one suppression line (`COMPLETION_TRACE_LIMIT`, `:212`) | `virtio-blk-irq` | S3 |
| `virtio_blk.rs:1065` | same | same | **every completion** | `neo-test-arthur-memory-io-trace` | S3 (trace feature) |
| `sched/futex.rs:461`, `:475` `dump_waiters` (timer ISR → `wake_trace::on_tick_watchdog` → `dump`) | ISR, IF=0; **`FUTEX_QUEUE` held for the whole dump**, one line per parked waiter | every futex wait/wake on every CPU | only when the silence/frozen-queue watchdog fires | `neo-test` + `browser-runtime` | S2 (test: the diagnostic can stretch the hang it reports) |
| `sched/scheduler.rs:1490-1517` TICKDIAG (timer ISR) | ISR, `serial_println_isr!` (UART only) | — | each tick while diagnosing | `neo-test-tick-diag` | S3 |
| Exception, NMI and double-fault `dump` (`idt.rs:711`) | fatal paths, then halt | — | once | all | — |

Every other interrupt entry was traced and prints nothing on its normal path:
- `tlb_shootdown::handle_ipi`;
- `ahci`, `nvme` and `xhci` (`drain_events`);
- `i8042` (`try_drain_port`);
- `touchpad` (wake only);
- `hda` (atomics only, per I-14(a));
- the timer's `futex`, `wait_any` and `tick_sleep` expiry, and `present_backend::on_present_vblank`.

### 4.2 Interrupts off (not an interrupt handler)

| Where | Lock held | Who else needs it, deadline | When it prints | Build | Sev |
|---|---|---|---|---|---|
| `drivers/console/serial.rs:264` `write_bytes` (SYS_WRITE user output) | IF=0 (syscall) + `SERIAL`, the whole user buffer, UART-paced | every CPU that prints; this CPU's ticks and IPIs | **every userland log line** (the WM's `DESKTOP ...` lines, apps) | all | **S1 on a real UART** (none on QEMU or the Zenbook) |
| `serial.rs:191` `_print`, the UART half | IF=0 + `SERIAL`, per line | same | every kernel print | all | **S1 on a real UART** (the root; section 3) |
| `ai/admission.rs:408` `trace_line` (`trace_admitted`, `_deferred`, `_withdrawn`: `:146`, `:155`, `:227`, `:235`, `:320`, `:338`, `:375`) | `without_interrupts`, inside **`QUEUES`** (the sink is already stage-only) | every inference submit, admit and withdraw on any CPU | **per inference request** (admit, defer, withdraw) | product (`inference-preemptible`) | S2 |
| `sched/process.rs:5854` `exit_group_current` | `without_interrupts`, stage-only sink | — | once per multi-thread process exit | `browser-runtime` | S3 |
| Syscall-body prints in `arch/x86_64/syscall.rs` (e.g. `:1697` `sys_exit`, `:6200` `net_dial` denied, `:3691` `model_open`) | IF=0 (syscall) | this CPU's ticks | per exit, or error lines | all | S3 |
| Syscall-body prints in `syscall.rs` marked `#[cfg(feature = "neo-test")]` (e.g. `:5334` `constrained_sample` per step, `:5546`, `:5778`, `:7187`) | IF=0 (syscall) | this CPU's ticks | per generation step in tests | `neo-test` | S3 |
| `acpi/power.rs:210-515` shutdown and reset chain | IF=0 by design (the last path) | — | once | `power-*` | — |

### 4.3 Under a lock (interrupts on)

| Where | Lock | Who else needs it, deadline | When it prints | Build | Sev |
|---|---|---|---|---|---|
| `drivers/usb/hid_keyboard.rs:360`, `hid_mouse.rs:315` `drain` | the device's `Inner` (`self:`) | the input pump delivering keys and pointer motion | **every failed interrupt completion, no throttle** (a stuck endpoint repeats at the polling interval) | `usb-hid` (desktop) | S2 |
| `drivers/usb/cdc_ecm.rs:645`, `:678` `drain_tx`/`drain_rx` | `Inner` (`self:`) | TX/RX of the boot NIC | **every failed bulk completion, no throttle** | product (`boot-eth0`) | S2 |
| `cdc_ecm.rs:715`, `:723`, `:849` link lines | `Inner` | same | latched once, or on a link change | product | S3 |
| `drivers/block/mod.rs:813`, `:904` `register_device`/`unregister_device` | `REGISTRY` | every block lookup by index | at probe, and on USB storage hot-plug | all | S3 (S2 if hot-plug gets busy) |
| `drivers/usb/mod.rs:278-295` `offer_device` | `CLASS_DRIVERS` | other enumerations | per enumerated device | `usb-host` | S3 |
| `drivers/usb/xhci.rs:2409`, `:2487` `configure_endpoints` (+ `log::flush` at `:2434`, `:2492`) | the claimed device (`self:`) | that device's transfers (none yet) | enumeration; error | `usb-host` | S3 |
| `drivers/usb/msc.rs:709`, `:737`, `:801` | `transport` | that disk's I/O | refused or failed I/O | `usb-storage` | S3 |
| `drivers/usb/ehci.rs:252` `kill` | `CMD_LOCK` | that controller's commands (already dead) | once per controller death | `usb-ehci` | S3 |
| `drivers/usb/mt7601u/mod.rs` `associate` and `run_configured_association` (`:5164-5222` under `arc.lock()`, plus about 135 lines in `Mt7601uDev` methods) | the device lock | RX/TX service for the WLAN device | bring-up and association, about 50 lines in a row | `mt7601u` | S3 (bring-up only, but about 1 s of UART with the lock held on the OptiPlex) |
| `drivers/net/rtl8125.rs:600`, `:612` `service_pass` | `inner` | TX path | storm verdict, or a one-shot wedge latch | `rtl8125` | S3 |
| `rtl8125.rs:111-120`, `net/iwl/mod.rs:200-207`, `i2c_hid/touchpad.rs:1512-1516`, `:1641` evidence replays | `BOOT_LINES` / `LINES` | only that driver's `say!` | once, at the end of boot (`rtl8125` also calls `log::flush` under it, `:120`) | `fb-progress-console` | S3 |
| `drivers/iommu/mod.rs:539`, `:544`, `:595`, `:602`, `:771`, `:920` | `STATE` | other probes' fence requests; `disable` at shutdown | probe-time (`:572`, `:634`, `rtl8125.rs:405`, `hda.rs:359`), error, shutdown | `dma-isolation` | S3 |
| `drivers/block/nvme.rs:843`, `:870` `service_async_events` | admin state (`self:`) | admin commands | per async event (rare) | all | S3 |
| `nvme.rs:394` `test_namespace_attachment` | `device.inner` | — | test | `neo-test` | S3 |
| `drivers/audio/hda.rs:505`, `:568`, `:596`, `:615`, `:1007` | `CTRL` (`self:` / `stop`) | on `main`, rung 1A, there are no streams | verb error, quarantine, snapshot, stop | `audio-hda` | S3 on `main` (Seat O owns the stream path) |
| `drivers/accel/accel_intel.rs` (about 40 lines in `IntelGpuInner` methods, including `:1633` blur-capture per blur completion) | `IntelGpuInner` | GPU submitters | bring-up; per blur dispatch in the blur tests | `accel-intel` (not in the product build) | S3 |
| `fs/neofs/inode.rs:579`, `:585` | the root directory's `entries` | every file create on that mount | once (latches `commit_failed`) | `boot-neofs` | S3 |
| `net/ipv6.rs:211` | `INTERFACES` | every IPv6 send/receive | per router advertisement | all (`net`) | S3 |
| `net/dhcpv4.rs:146` | the DHCP client | the lease path | per DHCP exchange | product | S3 |
| `drivers/fb/mod.rs:117` `log_identity` | `MODE` | mode queries | once at boot | all | S3 |
| `drivers/block/install_claim.rs:176`, `:267`, `:273` | the claimed writer, `REGISTRY` | the installer only | install only | installer | S3 |
| `log/block_sink.rs` (its own degradation line) | `SINK`/`inner` | — | guarded by `IN_FLUSH` | — | — |

## 5. Recommended order of fixes, and the smallest safe pattern for each

1. **The UART path (rows S1, and the cost under every other row).**
   - **Pattern:** a **bounded deferred queue.** `_print` and `write_bytes` copy the bytes into a fixed byte
     ring (for example 16 KiB) under a short IRQ-safe section. That section is one `memcpy`, microseconds,
     not one UART character per byte.
   - **The drain** feeds the 16-byte FIFO whenever it is empty, either from the UART's transmit-empty
     interrupt (IER bit 1) or from the timer tick. That's 16 bytes per check instead of one.
   - **Overflow** drops the bytes and counts them, and the count is printed once there is room. That's the
     posture the sink already takes (CP-37).
   - **Keep the direct write** on the panic path, the stopped-world path (`print_stopped`) and before the ring
     exists.
   - **Guard to ship with it:**
     - a `neo-test` knob that makes the UART cost about 0.26 ms per byte (busy-wait per byte), so QEMU can
       show the cost;
     - a scenario that measures the largest tick gap on a CPU while another thread prints a long line under
       a lock. It fails before the fix and passes after.
   - **Kill-switch:** the ring off, which is today's direct write.
2. **The framebuffer progress mirror.**
   - **Pattern:** the same bounded deferred queue. The printer copies the line into a ring, and the glyphs
     are drawn by a boot-console thread (or the idle loop) that holds no one else's lock.
   - **Overflow** is already handled: `LOST_NEWLINES` keeps a lost line from gluing two lines together.
   - **Keep the synchronous draw** for `write_fmt_drawn` (the no-IOMMU notice needs to know it was drawn)
     and for the panic path.
   - This one only matters before the desktop starts and on non-desktop images.
3. **`ai/admission.rs` `trace_line` (S2).**
   - **Pattern:** print after the lock drops. Format the line into a small fixed buffer under `QUEUES`, and
     emit it after `QUEUES` is released.
   - The callers already call `log::flush_pending` at that point, so the hook exists. Keep stage-only for the
     sink.
4. **Per-completion error lines on the input and NIC paths (`hid_keyboard`, `hid_mouse`, `cdc_ecm` TX/RX, S2).**
   - **Pattern:** throttle. Print the first N, then one suppression line; the existing counters keep the
     total. That is `virtio_blk`'s `COMPLETION_TRACE_LIMIT` pattern, which is already reviewed.
5. **`virtio_accel` per-completion line in the ISR (S2, QEMU device).**
   - **Pattern:** throttle, as `virtio_blk` does; or print from the waiting submitter after the wake.
6. **`futex::dump_waiters` (S2, `neo-test`).**
   - **Pattern:** print after the lock drops. Copy the slots into a fixed array under `FUTEX_QUEUE`, drop the
     guard, then print.
   - This keeps the watchdog from stretching the very hang it reports.
7. **`block::register_device` / `unregister_device`.**
   - **Pattern:** print after `drop(registry)`. Capture the index and identity first.
   - It's cheap, and it matters once USB storage hot-plug is common.
8. **Everything else (S3 and —): leave as is.**
   - **Reason:** probe-time, enumeration, one-shot latched, fatal or shutdown, or test-only lines, where the
     lock is already held across slow device I/O of the same length (mt7601u association, xHCI configure)
     or no one else wants it yet.
   - Once fix 1 lands, their remaining cost is the framebuffer mirror before the desktop starts. Re-run the
     scanner after fixes 1 and 2 to confirm nothing new appeared.

## 6. What I did not check

- **No timing measured on hardware.** The 0.26 ms per byte figure is derived from the divisor and the driver
  code, not measured; the 20 ms per line for the framebuffer is Seat O's figure.
- **Print sites in `test_harness*.rs` (about 1,000).** They are test-only.
- **Caller-held locks more than one level up.** The scanner sees only guards in the same function, or the
  `self:` method case. A print in a free function called while the caller holds a lock (Seat O's shape) is
  found only where I traced it by hand (sections 4.1 and 4.2).

## 7. The runbook's NVMe section (separate question)

**What `docs/runbook-baremetal-arthur-optiplex.md` says.** Its "Disk layout" section says:
- the OptiPlex's internal NVMe (`nvme0n1`) carries a burned NeoPlutarch boot ISO;
- a SATA disk (`sda`) carries a `NEOFSv1` model volume, "verified against the physical volume 2026-08-11";
- the NVMe has a log sink at 256 MiB with a sealed `NEO_LOG_v1` header.

**History in this repository.**
- The file was added by **`4a3f3ea10`, "LogansOS: first public release" (2026-10-31)**. That is the root
  commit of this repository, a single import.
- **No commit has touched it since.** `git log -- docs/runbook-baremetal-arthur-optiplex.md` on a full
  (unshallowed) clone lists only that commit.
- Every date and decision inside it is earlier: "Created: 2026-07-19", the 2026-08-11 verification, the
  2026-10-21 write-guard note. So the section was written before this repository existed and arrived whole
  with the import. Its history, including who wrote each sentence, is in the earlier private repository and
  can't be read from here.

**What the imported record claims.** Other imported `Plans/` files describe these runs as done:
- `Plans/DISPATCH-2026-07-19-ot28-fast-generation-kv-persist-cerebro.md` says "CONCLUSIVE bare-metal run
  (OptiPlex 7080): real 485 MB Qwen2.5-0.5B loaded from real NVMe ... NVMe sink evidence channel proven";
- `Plans/QUEUE-2026-08-07-single-lane-priority-order.md` marks "OptiPlex disk prep + OT-73 offline
  verification ... COMPLETE 2026-08-11";
- `Plans/SESSION-2026-07-26-baremetal-arthur-wifi-slice4.md` plans a reburn of the "ISO → `nvme0n1`".

All of those are seat- or PM-written summaries. **No primary artifact from an OptiPlex run is in the
repository:** no captured serial log, no sink dump, no `neofs-inspect` output file. The only `.serial.log`
under `Plans/` is `EVIDENCE-2026-11-01-pr13-user-copy-fault-control.serial.log`, a QEMU control.

**My reading.** The section is **from the earlier private repository**, carried over unchanged. It isn't a
plan: it is written as a done state, with readback commands, measured sizes and a dated verification. But
that record is written by the seats, and nothing in this repository proves a write to the PL's disks. If the PL
says our OS has never been written to any of the PL's disks, then the record describes runs that did not happen as
written. The likely explanations, each a hypothesis:
- (a) a seat reported a planned or partial step as done, and later documents copied the claim;
- (b) the runs were on hardware that isn't the PL's;
- (c) "burned to the internal NVMe" meant a USB stick, and the drive names were wrong.

**A test that settles it without touching any disk:** the record's own readback, run read-only from a live
USB on that machine.
- Command: `sudo dd if=/dev/nvme0n1 bs=1M skip=256 count=1 status=none | head -c 16 | xxd`.
- A real run leaves `NEO_LOG_v1` there; zeros or other data mean no sink was ever written.
- Only the PL can run it, and only if the PL wants to. The answer doesn't change anything in this repository by
  itself.

I have not edited the runbook. The section should get a provenance note once the PL decides what is true.

## Appendix: the scanner (`pul.py`)

```python
#!/usr/bin/env python3
# Prints under locks: flag every print in kernel/src made while a lock guard
# is live, inside an interrupts-off region, or in a function reachable from an
# interrupt entry. A heuristic over brace depth: every hit is then read by hand.
import os, re, sys
from collections import defaultdict

ROOT = sys.argv[1] if len(sys.argv) > 1 else "kernel/src"
SKIP = re.compile(r"(test_harness[^/]*\.rs|_logic\.rs)$")
PRINT = re.compile(r"\b(serial_println_isr|serial_println|serial_print|say)!\s*\(|serial::_print\w*\(|serial::write_bytes\(|progress::write_fmt\w*\(|log::write_fmt\(|log::flush\(")
GUARD = re.compile(r"\blet\s+(?:mut\s+)?([A-Za-z_]\w*)\s*(?::[^=]*)?=\s*([^;=]*?\.(?:lock|lock_as_caller|read|write|upgradeable_read)\(\)\)?)\s*;")
IFLET = re.compile(r"\b(?:if|while)\s+let\s+Some\(\s*(?:mut\s+)?([A-Za-z_]\w*)\s*\)\s*=\s*([^{]*?\.(?:try_lock|lock|read|write)\(\)[^{]*)\{")
LOCKCALL = re.compile(r"([A-Za-z_][\w:.\[\]()]*?)\.(?:lock|try_lock|read|write)\(\)\.(?:as_mut|as_ref|get_mut|iter)")
NOIRQ = re.compile(r"without_interrupts\s*\(|\bwith_\w*lock\w*\s*\(|\bwith_locked\w*\s*\(")
DISABLE = re.compile(r"interrupts::disable\(\)|\bcli\b")
ENABLE = re.compile(r"interrupts::enable\(\)|\bsti\b")
FN = re.compile(r"\bfn\s+([A-Za-z_]\w*)")
ISR = re.compile(r'extern\s+"(?:x86-interrupt|C)"\s+fn\s+([A-Za-z_]\w*(?:_body|_handler|_ipi|nmi|machine_check|double_fault|page_fault|general_protection_fault)\w*)')
DROP = re.compile(r"\bdrop\(\s*([A-Za-z_]\w*)\s*\)")

def strip(line):
    out, i, n, q = [], 0, len(line), None
    while i < n:
        c = line[i]
        if q:
            if c == "\\": i += 2; continue
            if c == q: q = None
            i += 1; continue
        if line.startswith("//", i): break
        if c == '"': q = '"'; out.append('""'); i += 1; continue
        if c == "'" and i + 2 < n and (line[i+2] == "'" or line[i+1] == "\\"):
            j = line.find("'", i + 2); i = (j + 1) if j > 0 else n; out.append("' '"); continue
        out.append(c); i += 1
    return "".join(out)

files = []
for d, _, fs in os.walk(ROOT):
    for f in fs:
        p = os.path.join(d, f)
        if f.endswith(".rs") and not SKIP.search(p):
            files.append(p)

bodies, isr_entries, hits = defaultdict(list), set(), []
LOCKED_TY = re.compile(r"(?:Mutex|IrqSafeMutex|SwitchMutex|TicketMutex|RwLock)<\s*(?:Option<\s*|Vec<\s*|alloc::vec::Vec<\s*|Box<\s*|Arc<\s*)*([A-Z]\w*)")
locked_types = set()
for p in files:
    for t in LOCKED_TY.findall(open(p, encoding="utf-8").read()):
        if t not in ("Option", "Vec", "Box", "Arc", "String", "VecDeque", "BTreeMap"): locked_types.add(t)
IMPL = re.compile(r"^\s*impl(?:<[^>]*>)?\s+(?:[\w:]+\s+for\s+)?([A-Z]\w*)")
for p in sorted(files):
    lines = open(p, encoding="utf-8").read().split("\n")
    depth, fns, guards, noirq, irqoff = 0, [], [], [], False
    impl_ty, impl_depth = None, -1
    pending_fn = None
    for no, raw in enumerate(lines, 1):
        s = strip(raw)
        m = ISR.search(raw)
        if m: isr_entries.add(m.group(1))
        m = IMPL.search(s)
        if m and "{" in s: impl_ty, impl_depth = m.group(1), depth + 1
        m = FN.search(s)
        if m: pending_fn = m.group(1)
        cur = fns[-1][0] if fns else "?"
        for g in GUARD.finditer(s):
            if g.group(1) != "_" and not g.group(2).lstrip().startswith(("*", "core::mem::take", "mem::take")):
                guards.append([g.group(1), g.group(2).strip(), depth])
        for g in IFLET.finditer(s):
            guards.append([g.group(1), g.group(2).strip(), depth + 1])
        if NOIRQ.search(s) and "{" in s:
            noirq.append(depth + 1)
        if DISABLE.search(s): irqoff = True
        for g in DROP.finditer(s):
            guards = [x for x in guards if x[0] != g.group(1)]
        if PRINT.search(s) and not FN.search(s) and "macro_rules" not in s:
            inline = [c.group(1) for c in LOCKCALL.finditer(s)]
            held = [f"{x[0]}={x[1]}" for x in guards] + [f"inline:{c}" for c in inline]
            if impl_ty in locked_types and depth >= impl_depth and fns:
                held.append(f"self:Mutex<{impl_ty}>")
            hits.append((p, no, cur, held, bool(noirq) or irqoff, raw.strip()[:110]))
        if fns: bodies[cur].append(s)
        for c in s:
            if c == "{":
                depth += 1
                if pending_fn: fns.append((pending_fn, depth)); pending_fn = None
            elif c == "}":
                depth -= 1
                guards = [x for x in guards if x[2] <= depth]
                if impl_ty and depth < impl_depth: impl_ty, impl_depth = None, -1
                noirq = [x for x in noirq if x <= depth]
                while fns and fns[-1][1] > depth: fns.pop()
        if ";" in s and pending_fn and "{" not in s: pending_fn = None
        if ENABLE.search(s): irqoff = False

# Functions reachable from an interrupt entry (by name, 4 hops).
CALL = re.compile(r"\b([a-z_][a-z0-9_]*)\s*\(")
reach, frontier = set(isr_entries), set(isr_entries)
for _ in range(4):
    nxt = set()
    for f in frontier:
        for s in bodies.get(f, []):
            for c in CALL.findall(s):
                if c in bodies and c not in reach: nxt.add(c)
    reach |= nxt; frontier = nxt

for p, no, fn, held, irq, text in hits:
    tags = []
    if held: tags.append("LOCK[" + "; ".join(held) + "]")
    if irq: tags.append("IRQOFF")
    if fn in reach: tags.append("ISR-REACH")
    if tags:
        print(f"{p}:{no}\t{fn}\t{' '.join(tags)}\t{text}")
print(f"# prints scanned: {len(hits)}; flagged: {sum(1 for h in hits if h[3] or h[4] or h[2] in reach)}; isr entries: {len(isr_entries)}", file=sys.stderr)
```

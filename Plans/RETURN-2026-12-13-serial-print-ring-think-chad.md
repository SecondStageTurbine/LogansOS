<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 902 — serial print ring THINK

Reviewer: chad. Date: 2026-12-13. **Overall: FAIL; revise the design before BUILD.**

Read `docs/THINK-2026-12-13-serial-print-ring.md` at the requested
`6e21204a4b06e99cc3075e08cb0027cf93a4712d`, also the fetched tip of
`origin/claude/serial-print-ring-think`. Background and kernel references below are from fetched main,
`e483571fc057d9f0fad89b30b54df8918305c5f5`. This is a design review, with no implementation changes.

**1. PASS — derived cost and machines without exposed serial ports.**
`docs/THINK-2026-12-13-serial-print-ring.md:14-42,59-84`;
`Plans/NOTE-2026-12-13-prints-under-locks.md:75-90`.
Checked main's `kernel/src/drivers/console/serial.rs:190-196,264-271`,
`kernel/Cargo.toml:33`, `Cargo.lock:2629-2632`, and the resolved 0.3.2 dependency's
`src/port.rs:70-95,103-130,149-154`: divisor 3, 8N1, FIFO enabled, bit-5 polling per emitted byte,
whole-call serial lock with IF off. Arithmetic: 260.4167 microseconds per wire character and
20.8333 ms per 80 wire characters. That is a useful approximate cost, not a measurement or an exact
call-duration bound: an initially empty transmitter has pipeline headroom, and `send` expands BS/DEL
into three characters. Other CPUs can additionally wait for earlier printers.

Checked the three no-port runbook entries at
`docs/runbook-baremetal-zenbook-s14.md:23`, `docs/runbook-baremetal-lenovo-80e3.md:24`, and
`docs/runbook-baremetal-m710q-gen9-eu.md:31`. None proves what COM1's LSR returns. All-ones would
avoid the polling delay; a hidden UART could still impose it. Successful boot proves earlier polls
completed, not a bound on future polls. The THINK appropriately leaves the hardware result unknown
and proposes scratch/LSR probing plus separate UART/mirror timestamps. Restore the scratch register;
keep the probe result visible through the mirror/sink when UART is absent. A presence photo alone
does not measure the latency of a UART classified present. QEMU normally avoids baud pacing, but
PIO/host-backend work still costs time and host backpressure can occur; “zero” is shorthand.

**2. FAIL — producer bounds and interrupt drain protocol.**
`docs/THINK-2026-12-13-serial-print-ring.md:46-50,90-99,103-116,216-222`.
The backstop is a good choice: with IRQ4 absent/masked, a working tick on the selected CPU and
successful bounded acquisitions can drain 16 bytes per tick, about 1600 B/s. Thus a missing THRE
interrupt alone need not stall output forever. It is not an unconditional progress guarantee if that
CPU stops receiving ticks or a lock owner wedges. Specify the tick CPU, readiness test, and fallback
when a timer never arms; retain synchronous mode until a drainer is actually available.

Concrete failures:

- CPU A formats a slow `Display` while holding `RING`; CPU B prints at IF=0 and spins behind it.
  `IrqSafeMutex::lock` disables interrupts and then spins
  (`kernel/src/sync/irqsafe_mutex.rs:45-48`, `kernel/src/sync/switch_mutex.rs:180-189`). Formatting
  is arbitrary code, not one bounded copy. The stated “producer never waits” and “at most one copy”
  contracts do not follow. Stage/format once into a bounded record before acquisition, define the
  maximum record and contention policy, and explicitly choose try/drop or a documented bounded wait.
  The normal printer must also try `DRAIN`, rather than wait behind a multi-second emergency flush.
- Route IRQ4 after the current crate initialization, enable THRE while retaining the existing RX-enable
  bit (`uart_16550` 0.3.2 `src/port.rs:94`), then receive enough input to assert RDA, or a receive
  timeout. An ISR that just refills TX and reads IIR until idle never clears that RX cause: it can loop
  forever before EOI. Disable unused RX interrupts or service every enabled cause, including serial
  stdin. Specify IER transitions when the ring empties and bounded handling of a continuously ready
  device; an IIR-until-idle loop must not turn the advertised 16-byte ISR budget into unlimited work.

IRQ-safe locking does prevent ordinary same-CPU maskable-IRQ preemption of a holder. It does not
cover NMI, recursive formatting, faults, or a stopped remote owner; see items 3–4. Define one lock
order, e.g. release producer `RING` before trying `DRAIN`, with drain-side `DRAIN` then short `RING`.
Document how reclaim and publication share synchronization; snapshotting a write cursor alone does
not describe ownership of ring bytes while a producer wraps.

**3. FAIL — whole records and cross-context ordering are not yet specified consistently.**
`docs/THINK-2026-12-13-serial-print-ring.md:103-123,129,135,148-153,222-223`.
One producer lock can linearize committed records across CPUs; a single serialized consumer can
preserve that order. Checked the current macros at `kernel/src/drivers/console/serial.rs:295-320`:
the existing atomic unit is a print call, not every newline-delimited logical line. Partial calls and
`write_bytes` buffers may contain zero, one, or several newlines. Define the contract in those terms,
or specify assembly of logical lines explicitly.

Concrete failures:

- Print a ring-size-plus-one record with its newline last. Section 5 cuts it at the ring size,
  section 7 promises never to output a partial line. The next CPU's line can be glued onto the cut.
  Reserve/commit the entire bounded record or drop it in full; never publish a prefix on failure.
  Specify rollback for a formatter error and avoid a size-counting pass followed by a second,
  potentially different execution of `Display`.
- CPU A commits line A, releases `RING`, and pauses before the sink. CPU B commits B and feeds the
  sink/mirror, then A resumes. UART order is A,B and sink/mirror order is B,A. Main already permits
  this (`kernel/src/drivers/console/serial.rs:190-205`); section 5.7 must not claim identical orders.
  Retaining that behavior in phase 1 is acceptable if stated accurately.
- Set `PANICKING` on CPU A; CPU B then enters `_print`. The text both says later prints are dropped
  and says every later print takes the direct path. Main's `serial.rs:178-181,92-115` sends the latter
  to UART as well; the mirror's other-CPU check only suppresses the mirror
  (`kernel/src/drivers/fb/progress.rs:208-210`). Choose an explicit panic owner, freeze normal
  publication, and prevent remote direct writes from corrupting the panic transcript.

The per-CPU flag is useful for deliberate counted recursion loss, not a proof that no lines are lost.
Set/check/clear it while CPU identity is stable and IF is off; cover early boot and exceptional GS
state, use lock-independent counters, and clear it on every returning path. If an ISR arrives after
the flag is set but before IF is disabled, it can be dropped as apparent recursion despite the promise
that its diagnostic stays synchronous. Define the flag's scope and exceptional bypass precisely.
For synchronous ISR ordering, hold drain ownership across both the backlog and the ISR's own record;
releasing it between those operations permits another consumer/direct writer to interleave.

**4. FAIL — terminal paths need a bounded transition, not just an empty-ring loop.**
`docs/THINK-2026-12-13-serial-print-ring.md:129-144`.
The list correctly calls out panic, stopped world, test exit, power/reset, IF-off halt, ISR diagnostics,
and early boot. Keeping a capped emergency write is appropriate: a dead UART must not hang panic or
power-off. “Write anyway and count” is explicitly best effort, not proof the byte reached the host.

Concrete failures and required contracts:

- NMI interrupts a CPU holding `RING`. Main's `kernel/src/arch/x86_64/idt.rs:1421-1429` calls
  `dump`, which uses ordinary `serial_println!` (`:711-713`), then halts; it does **not** panic first.
  The THINK's NMI claim is false. Without a flag it deadlocks; with the proposed recursion flag it
  drops the last diagnostic and can still hang trying to drain in `halt_forever`. Give NMI/fault
  diagnostics an explicit emergency path that never waits for either ring lock.
- Panic occurs during formatting with `RING` held and `DRAIN` free. Trying only `DRAIN` succeeds;
  the ordinary consumer snapshot then waits on the same CPU's `RING`. The fallback described only
  for busy `DRAIN` misses this. Also, a busy lock does not prove its owner dead: reading mutable ring
  storage without synchronization can race a live writer, beyond merely interleaving UART bytes.
  Specify a safe committed-record snapshot or abandon the backlog with a marker and emit panic
  directly. Apply this to non-framebuffer builds too: main's panic mode and `enter_panic` are
  currently gated by `fb-progress-console` (`kernel/src/panic.rs:34-49`).
- K3 drains, another CPU queues its last line, K4 stops it, then raw stopped-world output begins.
  The queued suffix can be lost or overtaken. Main itself prints after K3 and before the stop
  (`kernel/src/acpi/shutdown.rs:233,259,272-278,294-300`). Freeze admission/switch modes at a defined
  boundary and account for this suffix; never depend on locks held by parked CPUs. A wedged owner
  before K3 must also have a bounded abandonment path.
- An exit/reset drains the software ring into the FIFO, observes the ring empty, and immediately
  exits/resets. FIFO/shift-register bytes are still in flight. Define a final bounded TEMT (bit 6)
  wait, not just THRE (bit 5), before the irreversible action. Include the last synchronous record.
- Another CPU refills the ring as `drain_all` consumes it. Unless admission is frozen or the drain
  stops at a captured committed cursor, it can process indefinitely more than 16 KiB. Bound lock
  acquisition, byte count, and total duration. Healthy 16 KiB wire time is about 4.27 s; a stuck UART
  at the rounded 0.5 ms cap costs about 8.2 s, plus final output. A watchdog ISR doing this also
  freezes that CPU's ordinary interrupt service for seconds; give it a separate emergency budget.

`halt_forever` always executes CLI on entry (`kernel/src/arch/x86_64/mod.rs:119-128`), even when its
caller had IF on; flush before that transition rather than testing only entry IF. The deliberate
reset-chain triple fault already prints through the synchronous ISR macro
(`kernel/src/acpi/power.rs:401-403`); preserve that flush. An unexpected triple fault or an external
watchdog reset cannot run a flush at all: document possible tail loss, and make the software watchdog's
own explanation critical/synchronous. Killing a printing thread after commit must not remove its
global record or strand a reservation; no borrowed formatter/user buffer may survive the call. A
thread killed before commit has no delivery guarantee. The design needs these explicit limits.

**5. FAIL — overflow can hide both the explanation and the drop notice.**
`docs/THINK-2026-12-13-serial-print-ring.md:110,148-158`.
Whole-record dropping plus cumulative counters is a good default. Concrete sequence: a noisy app
fills the ring, a kernel error explaining the flood is dropped, and all producers stop. The background
drainer empties the ring, but no “next print” arrives to emit the marker. The transcript contains
neither the explanation nor any notice of its loss. A second boundary case leaves room for the next
line but not that line plus the marker; the stated fit rule does not define what happens.

Have the consumer emit a pending counted marker even without another producer, reserve marker space,
and define one marker per drop episode with exact deltas while retaining cumulative totals. Place it
after previously accepted records and before the next accepted record, without splitting a partially
transmitted record. A marker identifies loss, not its cause or the missing sequence numbers. Reserve
capacity or admission priority for kernel evidence; use an explicit synchronous emergency path for
panic-critical/watchdog/final PASS/FAIL output. Panic-critical lines should bypass overflow admission,
with bounded backlog handling as in item 4. Do not make every error synchronous and recreate the hot
path cost. Add flood-then-silence, marker-fit, oversized-record, and critical-under-user-flood cases.

**6. FAIL — the off feature is a sound kill-switch; sync-mode equivalence is false as written.**
`docs/THINK-2026-12-13-serial-print-ring.md:177-186`.
Checked the proposed default-off cfg split: preserving the old bodies is a good rollback contract,
and a host model comparing both modes after a final drain is appropriate. Concrete counterexample:
one 17 KiB print in feature-on `sync` mode first copies into the 16 KiB ring; section 5 truncates it or
section 7 drops it, then `drain_all` cannot restore the missing bytes. Today's synchronous writer emits
all of them. Concurrent enqueues can overflow before the sync caller obtains drain ownership too.

Define how sync mode serializes/adapts oversized records without loss, or stop calling it equal to
today's behavior. Compare against the actual legacy UART stream, including BS/DEL expansion
(`uart_16550` 0.3.2 `src/port.rs:103-112`), not necessarily the unmodified input bytes. Cover NUL,
invalid UTF-8 user bytes, wrap, multiple calls, simultaneous CPUs, synchronous insertion, and terminal
flushes. Audit `print_except_progress`, stopped/raw writes, and RX register ownership as well as the
three named bodies. A source-body comparison checks the cfg split; it does not prove the model and
the kernel use the same enqueue/drain/encoding rules. No such tests exist in this design-only review.

**7. FAIL — good discriminator idea, incomplete hermetic control.**
`docs/THINK-2026-12-13-serial-print-ring.md:188-207`.
The paced legacy build would expose the approximate 21 ms IF-off hold hidden by ordinary QEMU, if
the clock and execution witnesses are established. Concrete counterexample: boot a valid periodic
timer fallback with no accepted TSC rate; main permits `lapic_timer::tsc_hz() == 0`
(`kernel/src/arch/x86_64/lapic_timer.rs:61-66,101-105`). A deadline computed from zero cycles gives
no pacing and the supposed control need not fail. Refuse the scenario without a verified nonzero
rate, or use a separately validated test clock; never silently skip the control.

Another concrete sequence: synthetic LSR stays not-ready for the modeled FIFO deadline, but the real
QEMU UART has already raised/acknowledged its immediate THRE. When the synthetic deadline expires,
it creates no hardware interrupt. The tick backstop may hide a broken THRE implementation. Model
FIFO occupancy, IIR/IER and the relevant interrupt transition consistently, or label this knob as a
polling/backstop test and add a separate paced IRQ test. Both backends must use the same pacing
definition, preserve actual host output, and gate it strictly on `neo-test`.

Pin the printer and sampler, handshake CPU 0's acquisition attempt into each measured lock hold,
and record ticks before and after the print interval. Otherwise CPU 0 may run only between prints
and report a small wait without witnessing contention. Measure without ISR printing, sink flushes,
or framebuffer drawing in the timed interval. Require the control to fail specifically on a measured
gap over two actual tick periods, not merely any FAIL. TSC-based deadlines remove reliance on host
serial baud, but a descheduled VM can still violate wall-time thresholds; specify the run environment
and report that limitation. Add masked-IRQ, no-more-prints, full-ring, and 4-CPU ordering legs.

**8. FAIL — serial evidence is an exit-ordering dependency across the suite.**
`docs/THINK-2026-12-13-serial-print-ring.md:90,132-135,157-158,194-207,240-241`.
The planned `drain_all` in `debug_exit` recognizes the main dependency and `full-alone` is appropriate.
It does not cover all exits. Concrete sequence: `pass_q7c_missing_shootdown_from_reader` enqueues its
long PASS line, flushes the disk sink, then writes the exit port directly
(`kernel/src/test_harness.rs:13763-13775`), bypassing `debug_exit`. QEMU exits with the UART suffix
still queued. The same bypass exists at `:13753-13760`; the recursive trap emergency writer at
`:11487-11501` also needs an explicit bounded policy. Put the terminal fence at all actual exit
boundaries, with an emergency variant for recursion/held locks. Drain after any final phase/log
message, and prevent late normal publications from reopening a supposedly finished transcript.

The “QEMU never drops” premise is arithmetically false for the specified single 16-byte push. In an
outer IF-off section, print 256 records of 80 bytes with IRQ/tick service deferred. Each accepted
record leaves a net 64 bytes queued; after 255, occupancy is 16320 and record 256 cannot fit. This
happens even with THRE always ready and no pacing knob. Choose and budget the inline-drain policy
explicitly; test the phase before IRQ4 is implemented as well as the final configuration.

Existing matchers still need their exact tokens, not merely a generic drop allowance; e.g.
`tools/xtask/src/main.rs:23870-23881` requires both PASS and INFO proof lines. Output can also arrive
after a different CPU's externally visible action unless that action fences the serial sequence.
Audit reboot/power scenarios, negative controls, multi-boot cut points, and all raw serial users; run
the existing suite with the feature on and with forced backlog at exit. The host timeout kills QEMU
without guest cooperation (`tools/xtask/src/main.rs:23209-23218`), so timeout evidence and crash tails
remain best effort; never manufacture PASS from an exit code or a drop count. The plan must state
this limit rather than promise all final lines survive every termination.

**9. FAIL — pitfall consultation is present, but some claimed guards are false.**
`docs/THINK-2026-12-13-serial-print-ring.md:211-224`.
Checked the named entries in `docs/concurrency-pitfalls.md:48-57,83,117-122,150-159`.
The two new rows are present: recursive formatting and the untested real-UART timing path. Their
proposed flag/knob discriminators are useful, subject to items 3 and 7. Concrete failures of the
claimed table guards are the RX-caused IIR loop (CP-72/75, item 2), post-K3 enqueue (CP-105, item 4),
and NMI-before-panic (CP-109 context, item 4). An unrestricted IIR refill loop also defeats the
CP-115 16-byte hold bound under a fast UART and sustained producers.

There is an additional factual error at `:218`: main's `route_isa_irq` is documented **boot-time,
BSP only**, relying on that single-threaded context; it does not generally serialize concurrent
index/data users (`kernel/src/arch/x86_64/ioapic.rs:135-161`). Route the new line under that same
invariant. If IRQ4 is armed later while another CPU routes a GSI, their selector/data operations can
interleave and write the wrong register. State the initialization order or provide serialization.
The cursor row also needs a precise shared-memory ownership contract, not “RING or DRAIN” as an
interchangeable synchronization argument. Add explicit lock-order, partial-publication, emergency
ownership and empty-ring/IER races to the table, with discriminators for the sequences above.

**10. FAIL — useful survey, insufficient provenance and overbroad lessons.**
`docs/THINK-2026-12-13-serial-print-ring.md:245-261`.
The table supplies licenses, a read date and honest unconfirmed cells, but **no commit IDs or pinned
source links**. Release/news dates cannot identify the code read. Concrete reproducibility failure:
read an unpinned default-branch file, let upstream change its console implementation, then repeat the
lookup from this table; neither reviewer can establish which implementation justified the claim.
Unconfirmed panic cells are notes, not invented failures. The FreeBSD row correctly says its console
is synchronous, but its “what we take” must distinguish ordinary tty TX from kernel console printing;
it is not evidence that normal kernel `printf` is deferred.

I independently read the following pinned primary sources on 2026-12-13. Dates are repository-tip
committer dates returned with these snapshots, not invented per-file change dates. These pins do not
retroactively establish which commits the author read.

| Source snapshot | Commit date | License checked | Finding |
|---|---|---|---|
| [Linux printk](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/kernel/printk/printk.c), `09a36f3815fa2b8b490d085bd52abe1817fe9b25` | 2026-12-13 | GPL-2.0-only | Record ring, consumer sequences, counted gaps, legacy direct output/handoff and threaded nbcon output. `console_flush_on_panic` selects available console mechanisms; unsafe takeover is a separate policy. This is not permission to race an ordinary Rust byte ring. |
| [Linux 8250](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/drivers/tty/serial/8250/8250_port.c), same commit | 2026-12-13 | Header is **GPL-2.0+** | `wait_for_lsr` uses two frame times or a fallback; LSR all-ones rejects startup. Polling and FIFO console paths coexist. Record the actual license expression, rather than ambiguous GPL-2.0. |
| [FreeBSD console](https://github.com/freebsd/freebsd-src/blob/fc71b89d21ee2ef577faf1854315ed46e490c81a/sys/kern/kern_cons.c), `fc71b89d21ee2ef577faf1854315ed46e490c81a` | 2026-12-13 | BSD-3-Clause console/printf; BSD-2-Clause msgbuf/ns8250 | `cnputc`/`cnputs` are synchronous in the ordinary console case; `subr_prf.c:425-430` has redirection conditions. `uart_dev_ns8250.c:501-511` caps polling at about one second outside the Hyper-V exception. Msgbuf is separate storage, not a UART offload queue. |
| [Hermit console](https://github.com/hermit-os/kernel/blob/2d4d271db7eb1785efae6ee656f0c947ebf29916/src/console/mod.rs), `2d4d271db7eb1785efae6ee656f0c947ebf29916` | 2026-12-09 | MIT OR Apache-2.0 | Conditional nonblocking mode, 512-byte deferred buffer, next successful printer flushes; panic uses unchecked guard. Ordinary lock acquisition and deferred-buffer loss are correctly distinguished. This does not guarantee progress after the last failed printer. |
| [Asterinas serial](https://github.com/asterinas/asterinas/blob/44ea402b8c98b9845f7ff6250aed00d5ab7a3565/ostd/src/arch/x86/serial.rs), `44ea402b8c98b9845f7ff6250aed00d5ab7a3565` | 2026-12-13 | MPL-2.0 | Command-line early console, IRQ-disabled spinlock, unset on init failure; its `console/uart_ns16650a.rs:69-70` sends synchronously. Presence policy is supported, deferred-console precedent is not. |
| [Redox UART](https://github.com/redox-os/kernel/blob/85743b656f69ced98f0236d08f284ef12f2620ab/src/devices/uart_16550.rs), `85743b656f69ced98f0236d08f284ef12f2620ab` | 2026-11-30 | MIT | Followed `arch/x86_shared/debug.rs` to the driver: loopback probe and polled transmit. `src/log.rs:9-10,30-35` supplies a separate 1 MiB oldest-dropping log. It is not deferred UART output. |
| [Theseus basic UART](https://github.com/theseus-os/Theseus/blob/1fbfe567075a65ed749b6680db1aeb538819c70c/kernel/serial_port_basic/src/x86_64.rs), `1fbfe567075a65ed749b6680db1aeb538819c70c` | 2024-09-22 | MIT | Basic early driver spins on THRE, enables receive IRQs. This supports the specifically named basic-driver claim; do not generalize it to all Theseus console facilities. Its library explicitly points to a more capable separate driver. |
| [uart_16550](https://github.com/rust-osdev/uart_16550/blob/139778358e1264406d7a06a9feb50afb76fb2163/src/lib.rs), `139778358e1264406d7a06a9feb50afb76fb2163` | 2026-12-08 | MIT OR Apache-2.0 | 0.10.0 has scratch presence checking and loopback; `CHANGELOG.md:5,124-128` dates 0.10.0 to December 7 but already lists `check_present` in 0.8.1. Say “available in 0.10”, not first added in 0.10. A low-level driver does not itself defer kernel logging. |

The direction of the survey is sound: Linux supplies the record/cursor/drop model, Hermit a limited
contention buffer; several others deliberately retain synchronous console output. Keep the distinction
between deferred logging, hardware FIFO use and interrupt-driven tty output. The absolute “none keep
evidence exact” sentence is unsupported; describe this repository's requirement instead. No upstream
implementation code was copied.

**11. PASS — review decisions on the open questions.**
`docs/THINK-2026-12-13-serial-print-ring.md:265-273`.
Checked all five written questions, including the extra mirror question beyond the four in the relay:

- Start with **16 KiB**, configurable for testing; require burst/occupancy/drop evidence before raising
  it. 32 KiB merely doubles burst tolerance and emergency backlog time, not sustainable throughput.
  Bound records and reserve critical/marker capacity before choosing a larger ring.
- **Separate user and kernel drop counters**, with bytes and records for each; also distinguish
  recursive, oversized and contended loss. Counters alone do not protect kernel output: reserve
  capacity/admission priority and test a chatty app competing with critical kernel lines.
- **Keep 38400 for this change.** Decide 115200 separately with matching capture configuration and
  hardware checks. It cuts wire time to a third but cannot fix lock ordering or preserve crash tails.
- **Keep mirror availability independent of UART presence.** A successful UART scratch test says
  nothing about whether a person can capture serial; absent serial must not disable the screen.
- **Keep the crate bump separate.** Prefer a small, reviewed presence/bounded-poll backend now if it
  keeps scope manageable, with scratch restoration and the actual legacy byte transformation. Review
  0.10 migration independently: constructor/config/error/FIFO APIs differ. A version bump alone does
  not implement terminal fencing, ring admission or the required emergency policy.

Ran: fetch and exact-commit source reads; source searches and line-numbered inspection of main's UART,
locks, panic/NMI, shutdown/power, test exits and representative host matchers; primary-source HTTP/API
reads for upstream pins, license declarations and driver behavior; arithmetic and a small occupancy
calculation for the specified one-refill policy. RAG health connection failed; used direct reads.
Did not run a build, QEMU, hardware measurements, gate, or implementation/model tests. The THINK's
proposed scenarios are proposals, not results reproduced by this review. No disk reclaim performed.

Cleanup: no throwaway checkouts/worktrees or build outputs were created; nothing removed.

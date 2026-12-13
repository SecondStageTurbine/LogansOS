<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 921 — serial phase A design

Reviewer: janus. Date: 2026-12-13. **Overall: FAIL; revise the design before BUILD.**

Reviewed exactly `25a3b7145d7287d694b08b2637d2111a5567664b` on
`claude/serial-phase-a`: one documentation commit, parent/main
`899c75114e9474fee5bc1eec3bc8c9d719cfc8e4`. All main source references below
mean that pinned parent. Note references mean
`docs/THINK-2026-12-13-serial-phase-a.md` at the reviewed commit. This RETURN
starts from fetched `origin/main` `127c4a0ec48d781f07c04a1c4c8f310d8149d3ef`;
the named console, sink, admission and completion source files have no diff
between the pinned parent and that fetched main.

| Check | Verdict |
|---|---|
| 1. Probe, writer coverage, report delivery; relay 912 item 1 | FAIL / still OPEN |
| 2. Absent scenario and isolated control | PASS as a proposed test contract |
| 3. Timing counters and summary | FAIL |
| 4. Admission traces after unlocking | FAIL |
| 5. Completion throttle and recovery test | FAIL |
| 6. Off modes and text comparison | PASS as a proposed release gate |
| 7. Pitfall consultation and exclusions | FAIL |

**1. FAIL — complete writer inventory, but duplicate and best-effort report delivery.**

Note section 1, lines 17–53. Checked the fixed scratch save, two different
patterns, both readbacks, unconditional restoration before the LSR read, and
the all-ones LSR rejection. This has a fixed number of port operations and no
poll loop, unlike transmitting through the current UART backend. On the
supported scratch-register-compatible 16550, the scratch test does not change
baud, modem control, FIFO state or transmit data. Main currently creates and
initializes the port at `kernel/src/drivers/console/serial.rs:71-76`, before
the rest of boot at `kernel/src/main.rs:618`.

Qualification to the requested nondisturbance claim: LSR is not wholly free of
read side effects. A pending overrun on a real UART is cleared by this read;
restoring SCR cannot restore that error latch. The
[TI TL16C550C data sheet, sections 7.7.8 and 7.7.13](https://www.ti.com/lit/ds/symlink/tl16c550c.pdf)
documents both the LSR error clearing and scratch isolation. State that this
is a first-owner boot probe before kernel RX starts, rather than promising to
preserve a previously active UART's receive-error state. It cannot guarantee
that arbitrary broken hardware completes an I/O instruction, but introduces
no software wait on an absent port.

Searched main's entire `kernel/src`, including assembly, for COM1, hexadecimal
and decimal port-range literals, `SerialPort` construction, port constructors,
port-output helpers and inline `out` instructions. Traced panic and fatal/trap
callers. No additional dedicated COM1 writer was found beyond this inventory:

| Access | Main enforcing/current access site |
|---|---|
| initialization/register programming | `kernel/src/drivers/console/serial.rs:72-74` |
| ordinary formatted output | `kernel/src/drivers/console/serial.rs:177-205` |
| output excluding mirror | `kernel/src/drivers/console/serial.rs:213-225` |
| ISR output | `kernel/src/drivers/console/serial.rs:244-258` |
| user/raw bytes | `kernel/src/drivers/console/serial.rs:264-278` |
| panic locked and raw fallback | `kernel/src/drivers/console/serial.rs:92-115` |
| stopped-world raw handle | `kernel/src/drivers/console/serial.rs:46-51` |
| optional RX read | `kernel/src/drivers/console/serial.rs:284-291` |
| recursive trap raw output | `kernel/src/test_harness.rs:11487-11499` |

`kernel/src/panic.rs:42-49` uses the serial wrapper; fatal traps use panic first
or that wrapper at `kernel/src/arch/x86_64/idt.rs:818-830`. Thus the proposed
gates cover those paths too. Generic firmware-addressed ACPI I/O helpers are
not another dedicated console writer. The stored verdict used by the raw
trap gate must itself require neither GS nor a lock: that raw path precedes
the GS correction at `kernel/src/test_harness.rs:11503-11509`.
Gate only UART work: skipping all of `_print` when absent would incorrectly
skip its sink and mirror at `kernel/src/drivers/console/serial.rs:202-205`.
Also replace "no writes, ever" with "no COM1 writes after probe completion":
the probe itself necessarily makes three SCR writes even on an absent port.

Concrete delivery failure: with a present UART and enabled mirror, section 1's
first table row sends the stored line to UART after init, and its second row
explicitly sends it to UART again after mirror start. UART receives two
copies. Use a UART-only first delivery, mirror-only second delivery, and
sink-only third delivery. Choose one successful-install hook, after the
`SINK` guard drops (`kernel/src/log/block_sink.rs:186-188`), rather than replay
both inside install and at its callers. The three callers really are
`kernel/src/test_harness.rs:2552`, `:23271`, and `:44922`; a refused install
must not count as recipient readiness.

Concrete loss case: another CPU holds `CONSOLE` when the direct mirror replay
runs. `kernel/src/drivers/fb/progress.rs:212-216` drops that entire write.
Likewise `kernel/src/log/block_sink.rs:547-549` can drop the sink replay on
contention. Ordinary direct `write_fmt` is not a delivery acknowledgement;
the mirror can also lose individual glyphs (`progress.rs:248-249`). Specify
successful-delivery tracking or a readiness-time exclusive delivery path,
including what happens on bounded failure, and assert exact counts rather
than only substring presence. State order per recipient, including relative
to `fb-progress: on` and sink installation diagnostics.

**Relay 912 item 1 remains OPEN.** Storing the verdict and replaying at readiness
does close its original deterministic early-boot black hole: inactive mirror
and absent sink discard at `progress.rs:205-206` and `block_sink.rs:551-552`.
It does not yet satisfy this relay's exactly-once delivery requirement.

**2. PASS — the scenario tests its premise and isolates the feature.**

Note section 1, lines 55–81. Checked that `-serial none` is not accepted as
proof by itself: the first assertion must observe the stored absent verdict,
and a present verdict fails the scenario. Only then does it require zero
post-probe COM1 writes, successful mirror drawing, and sink contents after
flush/readback. The feature-off control retains the same debug-console
capture, device setup, mirror, sink and instrumentation; only `serial-probe`
changes. It requires both no report in the sink and a positive write count,
so a dead counter cannot satisfy both legs.

Implementation clarifications, not additional failures: define the measurement
epoch in both builds (feature off has no probe; use the corresponding end of
serial initialization). Count actual writes across all item 1 paths, not
just `_print` calls, and keep that test instrumentation enabled in the control.
The proposed mirror assertion must check actual drawing, as
`kernel/src/drivers/fb/progress.rs:182-196` does; ACTIVE alone is insufficient.
Exactly-once delivery is separately failed in item 1.

Moving this scenario's transcript to the write-only debug console does not
weaken another scenario if the stated scenario-only scope is kept. In
particular, leave all existing present-UART captures on COM1. This transport
does not validate COM1 byte fidelity or an ISR-only diagnostic, because the
new copy is specified only in `_print` (`serial.rs:177` versus `:244`). Do not
generalize it to those tests. Preserve timeout rejection, debug-success exit,
BEGIN and exactly one terminal PASS checks at
`tools/xtask/src/main.rs:23209-23231`, `:23464-23474`, and `:27426-27464` when
selecting the debug-console file. These are source-checked requirements,
not scenarios run by this review.

**3. FAIL — per-CPU selection is unsafe before GS initialization; summary delivery is unproved.**

Note section 2, lines 88–123. Relaxed atomic count/add/max fields are suitable
for nested IRQ/trap updates once the slot is safely selected: there is no
counter mutex for an interrupted owner to hold. Summing the fixed 64 slots
is bounded (`kernel/src/arch/x86_64/per_cpu.rs:15,148`). The zero-rate fallback
is correct; `kernel/src/arch/x86_64/lapic_timer.rs:103-104` returns a stored
rate or zero. No recursive summary is inherently needed: snapshot scalar
values, release any bookkeeping state, then print once from the two named
callers. The note should explicitly exclude its own output from that snapshot.

Concrete startup case: the proposed probe report calls `_print` immediately
after `kernel/src/main.rs:618`. The proposed per-CPU measurement then needs a
slot, but `current_per_cpu()` reads `gs:[24]`
(`kernel/src/arch/x86_64/per_cpu.rs:155-170`). The BSP only establishes GS
inside trap initialization called later at `main.rs:640`, through
`kernel/src/arch/x86_64/mod.rs:433`,
`kernel/src/arch/x86_64/syscall.rs:656`, and
`kernel/src/arch/x86_64/per_cpu.rs:228`. A zero/unrelated boot GS faults or
selects the wrong slot. Specify a GS-independent early BSP slot/readiness rule
and the trap/NMI rules; absence of a new lock does not establish this safety.
Also capture both TSC endpoints on one CPU or state how migration is excluded;
the mirror runs outside `_print`'s IRQ-off UART section (`serial.rs:190-205`).

Concrete summary loss: on an absent-UART SMP boot CPU 1 is drawing a normal
mirror line when CPU 0 prints the summary immediately before
`kernel/src/main.rs:1113`. The mirror's `try_lock` loses the summary at
`progress.rs:212`, then CPU 0 stops it. Neither UART nor the promised photo
contains the summary. Even with no contention, the snapshot preceding its
own timed mirror write is not the mirror's "complete record"; other CPUs may
still print between snapshot and stop. Define a final snapshot boundary and
an acknowledged bounded mirror write before stopping it. Placing the call
near `stop` alone guarantees neither. Other drawers can also stop the mirror
earlier through `kernel/src/drivers/fb/mod.rs:286-293`.

The fixed operation count is a useful overhead model, not a measured
tens-of-nanoseconds bound: `fetch_max` can involve CAS retries and nested
updates. Specify slot alignment, safe update placement, overflow/conversion
arithmetic and TSC ordering. Do not add timing locks or allocate from the print
path. At exit, snapshot/print before the final flush and exit at
`kernel/src/test_harness.rs:45466-45474`; a summary emitted after that flush
could remain staged in the sink. The desktop matcher only checks shape and
cannot detect the early-GS or mirror-loss cases above.

**4. FAIL — local ordering and overflow are specified; global order is not retained.**

Note section 3.1, lines 132–157. Checked the copied event fields can be owned
`Copy` values, without deferred formatting borrowing `queues`. A stack buffer
preserves discovery order within one invocation. **At the ninth event** it
must retain the first eight, increment the omitted count to one, and later
emit eight events plus `1 more trace lines omitted`; further events increase
that count. This is counted omission, not silently overwriting an entry or
stopping cancellation. Add explicit 8/9/many cases, including the two events
per failed wake in `kernel/src/ai/admission.rs:320,338` and multiple withdrawals
at `:361-375`.

Concrete ordering change: CPU A's `complete` admits and wakes B under QUEUES
(`admission.rs:315-326`), records B's ADMITTED event, drops the guard and is
paused before replay. B runs on another CPU, finishes its work and calls
`complete`, admits C, then prints C's ADMITTED event. A resumes and prints
B's earlier event. Main prints B's event at `:320` while holding QUEUES,
before B can acquire it to admit C. The proposed design reverses that pair.
Either state that only per-call order is preserved and update consumers, or
define an ordering mechanism that does not restore slow printing under QUEUES.

Every exit needs the replay tail. In particular, after unsuccessful wakes
the existing `choose_next(...)?` at `admission.rs:312` can leave via `None`.
Recording eight events for four gone principals, then retaining that `?`,
would discard the whole buffered trace instead of replaying it. This is a
specific implementation obligation, not a claim that unbuilt code does so.

The DEFERRED exception is semantically correct: main emits at
`admission.rs:235`, then passes the guard into the park at `:241`; the switch
primitive consumes/releases it at
`kernel/src/sched/scheduler.rs:2320-2329`. Printing after return means after
wake, too late for the stated DEFERRED-before-admission evidence. Its event
count is bounded to one fixed-format line per deferral and the existing
stage-only wrapper remains essential (`admission.rs:408-413`). **Its elapsed
time is not bounded by that count**: stage-only bounds sink work, while the
synchronous SERIAL lock/write at `serial.rs:190-194` and mirror draw still
run. A present UART that stops asserting THRE can retain QUEUES indefinitely.
State this retained limitation rather than claim a wall-clock bound in phase A.

The proposed before/after discriminator would detect an exercised print left
under the guard: its counter increments inside `trace_line`, independently of
UART presence, and the off control must be positive. It needs a quiescent
single-CPU fixture; SMP=1 alone does not rule out a preempted lock holder from
another thread. Also QUEUES is a `SwitchMutex` (`admission.rs:108`), which has
no `is_locked()` method on main: its raw bit and existing public diagnostic
are at `kernel/src/sync/switch_mutex.rs:122-124,231-232`. Specify a test-only
raw-bit accessor rather than silently substituting optional owner metadata.
Exercise both functions' exits, failed wakes and overflow. The proposed
single-CPU test cannot expose the cross-CPU ordering case.

**5. FAIL — a site-wide lifetime budget hides a new error class.**

Note section 3.2, lines 161–189. Checked that the accounting increments are
already separate from printing: keyboard `EP_ERRORS` at
`kernel/src/drivers/usb/hid_keyboard.rs:359`, mouse at
`kernel/src/drivers/usb/hid_mouse.rs:314`, ECM at
`kernel/src/drivers/usb/cdc_ecm.rs:644,677`, and accelerator `COMPLETIONS` at
`kernel/src/drivers/accel/virtio_accel.rs:779`. The throttle can preserve these
exact totals if it gates only the print, never the increment or completion
handling. At error 9 it should emit exactly one suppression line; concurrent
claims need one atomic winner. Define saturation at the silent state so an
`AtomicU32` wrapping after a long-lived storm cannot reopen the budget.

Concrete hidden error: eight keyboard errors with one completion code consume
the budget; error 9 announces suppression; error 10 is the first STALL
(`kernel/src/drivers/usb/host.rs:47`, code 6). The same print site at
`hid_keyboard.rs:360` is now silent. `EP_ERRORS=10` cannot reveal that new code.
The same problem exists independently at each ECM site. Give each bounded
error class/code its first-occurrence visibility, or an explicit bounded
class-change report plus per-class counts; a single lifetime site budget
does not meet the checklist. A throttle at `virtio_accel.rs:784` must also
recognize that this existing line contains failed status as well as success
(`:755-771`); eight successes must not hide the first failed completion.

The proposed recovery assertion is good: inject 32 errors, check counter
**deltas** and exact output counts, then deliver a fresh successful report or
frame after injection ends. Keyboard and mouse repost at
`hid_keyboard.rs:362` and `hid_mouse.rs:317`; ECM RX reposts at
`cdc_ecm.rs:680-681`. ECM TX instead recycles the buffer into `tx_free`
(`:647-649`), so the note's claim that every branch reposts the transfer is
inaccurate. Require a subsequent new TX and a separately verified subsequent
RX, plus independent keyboard and mouse input. The same-site counter test
alone is not device recovery. The stated post-injection delivery requirement
can prove this when implemented; no such run exists in this docs-only commit.
Add a mixed-code injection case and a failed-accelerator-completion case to
test the actual visibility failure above.

**6. PASS — four off modes and an objectively checkable text gate are named.**

Note section 4, lines 202–217. Each feature has an explicit old-behavior off
mode. This is consistent with main's unconditional initialization and writers
(`serial.rs:71,177,264`), in-lock admission traces (`admission.rs:320,375`),
and unthrottled completion prints (item 5). A comparison of extracted linked
`.text` bytes/hashes is a definite pass/fail criterion; the design does not
merely compare section sizes. No equality or size delta was measured here.

The implementation must supply the comparison, not treat `cfg` as its proof.
Main's `size-budget` only obtains the size (`tools/xtask/src/main.rs:10009-10020`),
and its product builder uses a fixed feature list at `:9649-9673`. Preserve all
other image features when disabling these four; add a concrete way to build
that variant and save both ELFs before the next build replaces one. Pin the
baseline to `899c75114`, use identical toolchain/profile/flags, and hold
`NEO_BUILD_ID` and other build inputs fixed (`kernel/build.rs:24-40` and
`tools/xtask/src/main.rs:13029-13039`). Source-location constants and linked
addresses can change despite dead-code exclusion; a hash mismatch is a failed
gate to investigate. These are reproduction details for the named check,
not evidence that a docs-only proposal has passed it. Feature-off product
text must also exclude the test debug-console and write-counter hooks.

**7. FAIL — the consultation exists, but two class claims do not match the bank.**

Note sections 5–6, lines 219–235, and section 3.3, lines 191–198. The table is
present and supplies concrete discriminators for CP-71, CP-109, admission
traces, and absent-port writes. CP-71's SINK try-lock and admission stage-only facts match
`kernel/src/log/block_sink.rs:547-549` and `admission.rs:408-413`. CP-109's
panic-first fact matches `kernel/src/arch/x86_64/idt.rs:818-826`.
The replay row should say it never waits for SINK, rather than that ordinary
`log::write_fmt` never waits at all: a full staging buffer performs synchronous
device I/O in `kernel/src/log/block_sink.rs:237-238`. Keep the install replay
outside the install guard and in an appropriate context.

But CP-111 is specifically **last-reference destruction** doing blocking work,
not all work under a global lock (`docs/concurrency-pitfalls.md:156`). The
proposed `Copy` event buffer introduces no such destruction: mark that class
N/A with that reason, and name the actual printing/IF-off latency class.
CP-115's guard is copy-under-lock then print-after-drop, not "print the first
eight while locked" (`docs/concurrency-pitfalls.md:159`). Concrete exposure:
an early 80-wire-byte `virtio_accel` completion line still spends roughly
21 ms transmitting at 38400 baud while `DEVICES` and `device.inner` are held
(`virtio_accel.rs:842-844,784`). Throttling reduces frequency; it does not
enforce that CP-115 guard. Mark the remaining first-eight-plus-suppression
cost explicitly accepted/deferred, with a discriminator for that claim.

The timing update newly touches early/per-CPU GS selection, so CP-44 needs a
row and an early-print/trap discriminator (`docs/concurrency-pitfalls.md:90`;
item 3's probe-report case). Include the retained IF-off synchronous work
and CP-2/3 implications (`docs/concurrency-pitfalls.md:48-49`), rather than
"no new lock" as a substitute for reasoning about existing locks. The
absent-port row must acknowledge the probe's own SCR writes and the post-probe
counter epoch; its current literal "no writes" claim is false on every probe.

Exclusions are otherwise adequately identified with reasons: futex waiter
dumps are test-only/non-request work, block registration is probe/hot-plug,
the audit's S3 rows are one-shot/fatal/test-only cases; synchronous wire cost
and its ring remedy are explicitly left to phase B. Section 6's statement
that phase A removes the per-request/per-completion locked printing needs
qualification: DEFERRED and the first eight errors plus suppression remain.
The referenced phase-B prior-art table is at
`520986c4d:docs/THINK-2026-12-13-serial-print-ring.md:527-555`; it carries pins,
dates and licences. The Linux all-ones-LSR reference is attributed there.
No phase-B ring, interrupt or terminal-handoff design is being approved here.

Ran: fetch; standing dispatch and relay-921 queue read; commit/parent/diff
inspection; line-numbered reads of the pinned note, relay-912 RETURN, audit,
serial, mirror, sink, boot/GS, admission/park/lock, completion, panic/trap,
exit/matcher and size-build paths; whole-kernel COM1/PIO searches; primary
UART data-sheet read; documentation whitespace and privacy checks. Semantic
search health was unavailable; used direct source reads. Did not build, run
QEMU, run host tests, measure hardware/size/text hashes, run a close-gate, or
perform disk reclaim. All scenario results in the note are proposed tests,
not results obtained by this review. Only this RETURN is changed.

Cleanup: no throwaway checkouts/worktrees or build outputs were created; nothing removed.

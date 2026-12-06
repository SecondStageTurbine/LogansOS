<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 650: keys typed at Arthur are lost mid-line (diagnosis)

**Seat:** Dexter (DeepSeek), diagnosis. **Base:** `origin/main` @ `5635a6b0dd1060e84348e841c51d27f63ca1b8e6`.
**Branch:** `deepseek/lost-keys-dexter`. **Date:** 2026-12-06. **Docs-only: no code changed.**

**RAG:** health check `http://127.0.0.1:8404/health` failed (`RAG_DOWN` / connection refused). I read the
files directly; nothing below depends on the RAG.

**One line:** the guest's own buffers cannot lose the *tail* of a line — every input queue in the guest
evicts the **oldest** event (head loss), and the i8042 ring is 256 bytes against a ~40–60-byte line.
The only tail-dropping site on this path is the **controller's 16-byte PS/2 output queue**, and it can
only overflow when the guest stops reading port `0x60` for >8 key events. The guest-side reason that
happens is the i8042 ISR's **non-blocking `PORT_OWNER` skip**: `try_drain_port` returns 0 with
`STATUS_OBF` still set, and the IRQ1 body still EOIs — the exact edge-triggered "keyboard goes silent"
state CP-72 says must never happen. Recovery is left to `poll_port`, which by construction only runs
inside a pump, and a per-keystroke `OP_COMMIT_DAMAGE` round trip is a pump-free window.

I am **not** certain of the trigger; I am confident of the *class* (controller-side, not a guest queue).
§5 is the test that decides it, and its outcome table names what each result proves.

---

## 1. The trace, i8042 interrupt to Arthur's read

The login kernel is `neo-test-arthur-permission` (`kernel/Cargo.toml:1245`), which is
`neo-test-login` (`:1190`) → `desktop` (`:260`) → `desktop-session` (`:187`) → `ps2-keyboard` +
`atrium-input-routing`. The data disk is `virtio-blk-pci, cache=writeback`
(`tools/xtask/src/vm_image.rs:314-335`), not AHCI, so the disk path is not the one holding interrupts.

1. **Hardware/HMP → controller.** The harness turns each script byte into one HMP `sendkey`
   (`tools/xtask/src/main.rs:19716-19760`), one command every ~60 ms, and `write_hmp_command` drains the
   monitor for up to 100 ms (`:19761-19773`, `drain_monitor` `:22959-22973`). Effective cadence is
   ~150–160 ms per key. A key is a make + a break, so **two scancodes** per key (~300–320 ms of QEMU
   queue capacity per second of typing).
2. **Controller → ISR.** IRQ1 is routed from the MADT to one destination — the BSP
   (`kernel/src/arch/x86_64/ioapic.rs:137-170`, `lapic_id_of(0)` at `:150`). The vector body is
   `i8042_interrupt_body` (`kernel/src/arch/x86_64/idt.rs:1233-1239`): `handle_interrupt()` then
   **unconditional** `end_of_interrupt()`.
3. **ISR drain.** `handle_interrupt` (`kernel/src/drivers/ps2/i8042.rs:263-270`) takes the port by
   compare-exchange, and `try_drain_port` (`:249-259`) **returns 0 without reading** if a pump already
   holds `PORT_OWNER`. `drain_port` (`:220-247`) reads `status`/`data` until OBF is clear, keeps
   keyboard bytes, discards AUX/error bytes, and pushes into a lock-free ring. If the ring is full it
   **drops the incoming (newest) byte** (`:237-241`). `DRAIN_MAX = 256` bounds a stuck controller.
4. **The 16-byte controller queue is the real upstream bound.** The module comment states it:
   IRQ1 is edge-triggered, "a pass must leave it EMPTY: a byte left behind raises no new edge … seen
   under QEMU, whose PS/2 queue holds 16 bytes" (`i8042.rs:50-56`). QEMU's device→guest PS/2 queue is
   the FIFO that drops when the guest does not read `0x60`; **it is upstream of everything in the
   guest.**
5. **Pump.** `pump_routed_events` (`i8042.rs:504-562`) early-returns unless `READY`, takes `STATE`,
   calls `poll_port()` (`:492-497`, the polled fallback: drain if OBF is set), `apply_boot_cut`, then
   decodes the ring through the set-1 `Decoder` (`i8042_logic.rs`), the SAK filter
   (`sak_logic.rs:96-127`) and key-repeat, into the driver's `Stage` (`focus.rs:148-151`,
   `INPUT_STAGE_CAPACITY = 64`, `focus.rs:187`), then `flush_staged` (`focus.rs:483-537`).
6. **The pump runs in only two syscalls.** `SYS_INPUT_FOCUS_RECV`
   (`kernel/src/arch/x86_64/syscall.rs:10327-10334`) and `SYS_WAIT_ANY` when any item is
   `WAIT_KIND_INPUT`/`WAIT_KIND_SAK` (`:7194-7223`). Nothing else pumps the i8042.
7. **Delivery.** `flush` moves the stage into the active `InputFocus`'s `InputQueue`
   (`INPUT_QUEUE_CAPACITY = 64`, `focus.rs:37`), or discards the whole stage if the activation epoch
   moved (`focus.rs:516-519`). `InputQueue::enqueue` (`input_queue_logic.rs:124-205`) coalesces motion,
   and on overflow **evicts the oldest key** (`:188-202`). `try_recv` (`focus.rs:275-308`) pops one
   event; under `sak-lock-route` it drops the popped event if the route moved after the pop
   (`:296-300`).
8. **Arthur's read.** `poll_ascii` takes **one event per call** (`userland/neo-arthur/src/showcase_surface.rs:250-291`),
   maps only presses to ASCII, and on no event calls `park()` — `SYS_WAIT_ANY` on its focus
   (`:231-247`). For each printable byte Arthur then writes the byte and calls `commit_next()` →
   `commit_serial` → `sys_send` + `recv_reply` (`:640-667`), i.e. **it blocks in `SYS_RECV` until the
   WM has answered**.
9. **The WM answers only after the frame is presented.** `Request::CommitDamage` runs `commit(...)`
   (compose + present + fence) and only then `send_reply`
   (`userland/neo-init/src/desktop_session.rs:2586-2629`). The reply is a `SYS_TRY_SEND`; if Arthur is
   not yet parked it is stored as *owed* (`:1686-1709`) and retried by the loop (`:1748-1771`,
   `:2488-2556`).
10. **Arthur's line is assembled from those reads.** Its keystroke log line is emitted **after** the
    per-key commit is composited (`userland/neo-arthur/src/main.rs:1520-1526`, `:1871-1875`), so a
    missing tail in that log can mean either "the byte never reached Arthur" or "Arthur read it and
    never got the commit reply".

## 2. Every buffer and every drop site on the path

| # | Buffer / site | Size | Drop policy | Drops which end? |
|---|---|---|---|---|
| 1 | QEMU PS/2 device→guest FIFO (`i8042.rs:50-56`) | 16 bytes = 8 key events | device drops when the guest has not read `0x60` | **newest (tail)** |
| 2 | i8042 `RING` (`i8042.rs:58-63`, `:237-241`) | 256 bytes | full ⇒ `DROPPED++`, skip the incoming byte | **newest (tail)** |
| 3 | `PORT_OWNER` skip (`i8042.rs:249-259` + `idt.rs:1237-1238`) | 1 byte left in OBF | ISR returns without draining, EOI still sent ⇒ no new edge | leaves that byte (and everything behind it) stalled |
| 4 | Driver `Stage` (`focus.rs:187`) | 64 events | `InputQueue` policy + epoch discard | **oldest key (head)**; epoch discard = whole batch |
| 5 | Per-focus `InputQueue` (`focus.rs:37`) | 64 events | keys evict the **oldest key**; motion dropped first | **oldest key (head)** |
| 6 | `try_recv` post-pop re-check (`focus.rs:296-300`) | 1 event | returns `None` after the pop if the route moved | one event |
| 7 | `flush` epoch check (`focus.rs:516-519`) | whole stage | discard if the activation epoch moved | whole staged batch |
| 8 | `boot_cut` (`i8042.rs:124-146`) | pre-first-route bytes | skipped once, by design | head/boot keys |
| 9 | SAK filter (`sak_logic.rs:96-127`) | 1 event | `Chord`/`Swallow` deliver nothing (by design) | chords only |
| 10 | Harness mapping (`main.rs:19716-19760`, `:19780-19840`) | — | unmapped byte is silently `continue`d | (all ASCII is mapped) |

**The shape of the answer:** sites 1 and 2 drop the **newest** (tail). Sites 4 and 5 drop the
**oldest** (head). Site 1 is 16 bytes; site 2 is 256 bytes. A single 20–30-character line is
40–60 scancodes, so **site 2 cannot fill** (needs 128 keys) and **sites 4/5 would lose the head, not
the tail**. That leaves **site 1** (and site 3 as its trigger) as the only mechanism that reproduces
"the head arrived, the tail did not".

Corroboration from the symptom itself: the 30 s idle lock fires after the loss (`lock.rs:53-62`;
`due()` at `:234-241`). The idle timer is reset only when a **decoded** event sets
`SAK_PENDING`'s `ACTIVITY_BIT` (`focus.rs:778-781` → `pointer::take_sak` → `lock::note_sak`,
`lock.rs:179-190`). A key that is sitting undecoded in the ring, or that never left QEMU, sets
nothing. So the idle lock firing is evidence that **the lost keys were never decoded at all** — it
rules *for* a pre-decode drop and *against* sites 4–7 (those would have marked activity and kept the
session awake).

## 3. Hypothesis H1 (rank 1, primary)

**The keys are lost in the controller's 16-byte output queue, upstream of the guest ring, because the
guest leaves IRQ1's edge consumed with `STATUS_OBF` still set, and the only recovery (`poll_port`)
does not run during Arthur's per-key commit round trip.**

Mechanism, step by step:

1. `PORT_OWNER` is a plain cross-CPU `AtomicBool` (`i8042.rs:66`) guarding `drain_port`.
2. A pump (a `SYS_INPUT_FOCUS_RECV`/`SYS_WAIT_ANY` on either process) takes it and reads `status`; it
   sees OBF clear at the top of `drain_port`'s loop and is about to break and release
   (`i8042.rs:220-246`).
3. A key arrives (or more than one), QEMU raises IRQ1. On the BSP, `i8042_interrupt_body` runs
   (`idt.rs:1233-1239`). `try_drain_port` loses the compare-exchange and **returns 0 without touching
   the port** (`i8042.rs:249-259`). The body then **still sends the LAPIC EOI** (`idt.rs:1238`).
4. The line is edge-triggered. OBF is still set; the edge is gone. QEMU will not raise another edge for
   a byte that is already in its output buffer, and its internal 16-byte queue now absorbs subsequent
   keys.
5. The only guest code that can recover without an edge is `poll_port()` (`i8042.rs:492-497`), called
   only at the top of `pump_routed_events`. During a per-keystroke commit Arthur is blocked in
   `recv_reply` (`showcase_surface.rs:661-664`) and the WM is inside `commit`/present before it replies
   (`desktop_session.rs:2586-2629`); neither is in a pumping syscall.
6. The harness keeps typing into HMP regardless. QEMU's PS/2 queue holds 16 bytes = **8 key events**;
   at ~150–160 ms/key it overflows after ~1.2–1.3 s of no reads and discards the **newest** scancodes.
   The head of the line was already read and decoded; the tail is gone.
7. Nothing decoded means no `ACTIVITY_BIT`; 30 s later `lock::due()` fires the idle lock
   (`lock.rs:234-241`), and the scenario never sees the next prompt → the 900 s step timeout.

Why this is TCG-specific and why it can be common: the pump holds `PORT_OWNER` across `inb`s, and
under multi-threaded TCG a vCPU thread can be descheduled by the host at any instruction. The guest
cannot preempt an IF=0 syscall, but the **host** can; the "tiny" release window is therefore a host
scheduling window, not a few guest instructions. This is the same family as the recorded QEMU
16-byte-queue trap (`docs/RESEARCH-2026-11-02-i8042-atkbd-traps-FINDINGS.md`, row 5) and CP-72
(`docs/concurrency-pitfalls.md`), except that CP-72's guard ("drain until empty") is defeated by the
`PORT_OWNER` skip: the pass that skips **does** leave a byte behind, and it does EOI.

The 6/9 rate fits a host-scheduling-dependent preemption window, not a deterministic logic error.

**Corollary / test gap:** the login scenario never asserts the i8042 status. `ps2_keyboard` does
(`docs/RESEARCH-2026-10-22-i8042-FINDINGS.md` §7: `irqs>0`, `polled=0`, `irq_bytes == bytes`), but
`login_arthur_permission` does not, so a keyboard that has silently fallen back to polling (or whose
ISR has consumed an edge) is invisible to the gate.

## 4. Named falsification test

**The test I can name, that would prove H1 wrong, is a counter comparison the driver already
supports.** `Counters::now()` (`i8042.rs:629-657`) exposes `keys, irqs, irq_bytes, polled, bytes,
dropped, discarded, capped, boot_skipped`, and `note_progress` already prints it at the 1st, 2nd, 4th,
8th … key event (`:605-620`). The login script needs one extra line per step (or one on the step
timeout) and a known input count: the harness knows exactly how many keys it sent, and each key is
make+break (2 bytes; `ps2_scan` has no multi-byte keys in these lines).

Add, in the test build only:

- a counter `ISR_SKIPPED` incremented in `try_drain_port`'s failed-compare-exchange branch
  (`i8042.rs:249-259`) — i.e. "the ISR was refused the port";
- print the `Counters` line (plus `isr_skipped`) **when each script step's prompt is reached and when
  the step times out** (not only at powers of two), and echo the number of HMP keys sent for the step.

Then run the 9 attempts and read the failing step:

| Observation | Verdict on H1 |
|---|---|
| `isr_skipped > 0`, and `bytes` is short by exactly the lost keys, with `dropped = 0`, `capped = 0` | **H1 confirmed**: the bytes never reached the guest ring; the controller queue dropped them and the ISR skip is the consumed edge. |
| `bytes` short, `dropped = 0`, `capped = 0`, but `isr_skipped = 0` and `irqs = 0`/`polled > 0` | H1's *skip* premise is wrong, but the class is the same (controller queue / no reader): the IRQ is dead and the polled fallback is starved. Fix the IRQ route/pump, not `PORT_OWNER`. |
| `dropped > 0` | **H1 falsified**: the bytes reached the ring and the ring filled; that is a >128-key no-pump stall, not a 20–30-key line. Go to H2. |
| `bytes` complete, `keys` short | **H1 falsified**: the guest decoder dropped them (typematic / SAK / set-1 decode). Not this hypothesis. |
| `keys` complete but Arthur's log short | **H1 falsified**: the drop is after decode (queue/`try_recv`/epoch). Go to H3. |

**The second, independent half** (which separates "controller overflow" from "Arthur's read loop is
simply behind"): gate the harness on Arthur's own per-key acknowledgement — type the next key only after
`DESKTOP arthur keystroke ascii=<prev>` appears on the serial line (`main.rs:1871-1875`), instead of the
fixed ~60 ms/100 ms cadence. Under H1 the loss disappears *and* the step time grows; if the loss persists
with one key per ack, the controller/ISR is not the problem and H3 is next.

**The third, cheap test** (targets the pump-free window directly): slow only the *commit* round trip —
e.g. make the WM present-only reply async in a test build, or add a bounded `poll_port()` drain at the
top of the WM's commit handler and at the top of Arthur's `recv_reply` path. If the failure rate falls,
the gap is the cause (H1's second half). Neither test changes production code.

If none of these can be run, the hypothesis is not falsifiable and must be reported as such — but the
counter test above is cheap and already 90 % built.

## 5. Ranked alternatives

**H2 (rank 2) — the ring, not the controller.** If the counters show `dropped > 0` on the failing run,
the 256-byte `RING` filled and dropped the newest bytes. For that to happen, **no pump ran for >128
keys** (`~256` scancodes ≈ 21 s of continuous typing at the harness cadence, or a backlog across
lines). That needs a ~20 s desktop stall, which would also explain the idle lock; the per-key commit is
not that long. So H2 is a *long-stall* hypothesis, not a per-line one. Its named check is the same
`dropped` counter, plus `FLUSH_CONTENDED`/`STAGE_DROPPED` (`focus.rs:136-137`, `debug_stage_stats`
`:824-831`): if those are zero and `dropped` is zero, H2 is dead.

**H3 (rank 3) — after decode: the stage/queue/epoch/`try_recv`.** These are the sites that can drop a
*batch* on a focus handoff (`focus.rs:516-519`, `:296-300`), or evict the newest keys only via the
`STAGE`/`InputQueue` overflow (which evicts the **oldest**, so it would drop the head — it does not
match "the head arrived"). They also **cannot** produce the observed idle lock, because the decoded
event sets `ACTIVITY_BIT`. Their counters exist (`STAGE_STALE` `focus.rs:474-478`, `HANDOFF_DROPPED`
`:144`, `debug_queue_stats` `:339-353`), so the counter test above separates them.

**H4 (not viable) — the harness.** Every byte of `read /neofs/notes.txt`, `write /neofs/todo.txt`,
`\n` etc. maps (`main.rs:19780-19840`), `\x80` is consumed as a 1 s pause (`:19716-19722`), and
`hmp_special_for_byte` does not shadow printable bytes (`:19600-19670`; the source has a pinning test
for that). So the harness is not silently dropping characters.

## 6. Why the per-key commit is the vulnerable window (and not itself a loss site)

The desktop answers each keystroke with a full `OP_COMMIT_DAMAGE` round trip: Arthur sends, then
blocks (`showcase_surface.rs:661-664`); the WM composes/presents and only then replies
(`desktop_session.rs:2586-2629`). That is a legitimate protocol; it is not a drop site. It matters
because it is precisely a stretch with **no** `SYS_INPUT_FOCUS_RECV`/`SYS_WAIT_ANY` on either side.
The design compensates with the polled fallback — but the fallback is *inside* the pump, so it cannot
cover a pump-free window; the only reader left is the ISR, and `PORT_OWNER` can refuse it while still
EOI-ing. That is the hole H1 names.

The owed-reply machinery from #138/#189 is a second, independent way to widen that window (an owed
reply is retried only from the session loop, `desktop_session.rs:1686-1771`, `:2488-2556`), and is
worth keeping in the counter test: log `arthur_reply::owed()` alongside the i8042 counters. If the
failing step shows `owed=1` for the whole stall, the reply retry path is the stall, and H1's trigger
becomes the owed reply rather than a host preemption.

## 7. What I could not verify

- **No QEMU on this worker** (`qemu-system-x86_64` absent), so I could not run
  `login_arthur_permission` or reproduce the 6/9. The trace is static.
- **No Seat L serial log** was on `origin/main`; the `i8042: keys=…irqs=…polled=…bytes=…dropped=…`
  lines from the failing runs are exactly what §4 asks for and would settle this in one read.
- **RAG down** (noted above).
- I did **not** audit the login kernel's `irq1=` line or the `desktop`/`sak-lock-route` init order
  against a running boot; the `ps2_keyboard` evidence proves IRQ1 works on q35 in the *test* kernel,
  not that the login composition routes it. That is why §4's `irqs`/`polled` branch is first-class.

## 8. If H1 is confirmed — fix directions (not built here)

1. **Make the ISR unable to consume an edge without draining.** Either spin on `PORT_OWNER` for a
   bounded time in `handle_interrupt` (the ISR may wait; the *pump* is the one that must not), or on a
   failed compare-exchange set a `NEEDS_DRAIN` flag that `try_drain_port` re-checks **after** releasing
   the owner (the pump's release path then drains), or self-IPI so the edge is re-raised. The invariant
   to assert: `handle_interrupt` never returns with `STATUS_OBF` set unless it also re-armed the line.
2. **Independent pump cadence.** A `poll_port()` from the timer tick or a tiny kthread would make the
   keyboard independent of desktop progress — but it must respect I-14(a) (no governance lock) and
   must not read the port concurrently with the ISR (the same `PORT_OWNER` discipline, with the skip
   fixed).
3. **Add the i8042 status/counters to the login scenario's oracle** (`irqs > 0`, `polled = 0`,
   `irq_bytes == bytes`, `dropped = 0`, `capped = 0` on the passing step), so a silent fallback or a
   consumed edge is a gate failure, not a 900 s timeout. This is the cheapest durable fix and is
   independent of which hypothesis is right.
4. Only if the counter test points there: make Arthur's per-keystroke commit asynchronous/coalesced
   (present on a small cadence, reply immediately), and/or make `recv_reply` pump input while it waits.

**Second candidate to keep if H1's `isr_skipped` is zero:** the IRQ route is dead in the login
composition and the polled fallback is starved; the same counter test's `irqs`/`polled` field says so
immediately. **Third:** the `try_recv`/epoch post-decode drops (H3); the idle-lock evidence argues
against them.

---

### Evidence anchors

- `kernel/src/drivers/ps2/i8042.rs:50-56, 58-63, 220-247, 249-259, 263-270, 492-497, 504-562, 605-620, 629-657`
- `kernel/src/arch/x86_64/idt.rs:1233-1239`; `kernel/src/arch/x86_64/ioapic.rs:137-170`
- `kernel/src/arch/x86_64/syscall.rs:717` (SFMASK clears IF on entry), `:7194-7223`, `:10327-10334`
- `kernel/src/atrium/focus.rs:37, 187, 275-308, 483-537, 516-519, 778-781`
- `kernel/src/atrium/input_queue_logic.rs:124-205` (overflow evicts the oldest key at `:188-202`)
- `userland/neo-arthur/src/showcase_surface.rs:231-247, 250-291, 640-667`
- `userland/neo-arthur/src/main.rs:1520-1526, 1871-1875`
- `userland/neo-init/src/desktop_session.rs:1686-1771, 2488-2556, 2586-2629`
- `userland/neo-init/src/desktop_session/lock.rs:53-62, 179-190, 234-241`
- `tools/xtask/src/main.rs:19716-19773, 19780-19840, 22959-22973`
- `tools/xtask/src/vm_image.rs:314-335` (virtio-blk, writeback)
- `docs/RESEARCH-2026-11-02-i8042-atkbd-traps-FINDINGS.md` row 5 (the 16-byte QEMU queue trap)
- `docs/concurrency-pitfalls.md` CP-72 (edge-triggered ISR must not leave the condition asserted)

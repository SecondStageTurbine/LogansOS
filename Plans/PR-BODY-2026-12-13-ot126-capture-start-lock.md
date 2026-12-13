<!-- SPDX-License-Identifier: CC-BY-4.0 -->
## OT-126: audio driver log lines off the driver lock and off the screen (capture START lock)

On #231's head. Follow-up 2 from #231's "Found on the way": capture START held the controller lock long enough to starve the playback service. Default off: everything is behind `audio-hda`.

### Relay 925 (Chad: items 2, 3, 9, 10 open): what changed
- **Item 2: a panic inside the logger, narrowed.** The queue side is a leaf. But with `audio-hda` built **without**
  `fb-progress-console`, the logger's print holds the kernel's serial lock. A panic on that CPU then spins in the
  panic handler's first print, before audio's flush runs. That is the kernel's panic serial path, the same for
  every print in such a build, not new here. So the guarantee is narrowed: the panic-path claims hold where the
  kernel has its panic serial mode (`fb-progress-console`), which every audio bring-up image has (`audio-bringup`
  pulls it in; so do the ten `audio_hda_bringup*` test kernels, and bare-metal test bundles add it).
  **Kernels without it, where the narrowed guarantee does not hold** (relay 948):
  - plain `audio-hda` and the playback and capture roots;
  - the QEMU test kernels `audio_hda_codec_identity`, `_log_order`, `_log_panic`, `_no_iommu`, `_no_vtd`,
    `_amd_iommu`, `_admit_fail`, `_dma_fault` and its control, `_storm`, `_playback`, `_recovery`,
    `_playback_arena`, `_revoke`, `_capture`, `_capture_empty`, `_capture_privacy`, `_capture_stopfail` and
    `_capture_scrub_revoke`/`_kill`.
  None of those cells holds the serial lock when it panics, so their passes don't speak to that case either
  (`audio_hda_log_order` panics holding the queue lock, not the serial lock).
  A nonblocking panic serial path for builds without it is a kernel-wide change, reported to the PM
  separately.
- **Item 3: the storm witness proves its order.**
  - The service thread acknowledges its exit (test only) just before `sched::exit`.
  - The cell arms a gate under which the log thread holds the quarantine's line until that acknowledgement
    (bounded), then prints it.
  - Only the log thread's flush (`flush_logger`) can set the witness, and it sets it after the print. A STOP's
    flush can't.
  - The cell requires the exit acknowledgement, then the witness, and a print that preceded the exit doesn't count.
- **Item 9: every mismatch is counted.** `report_mismatch` counts each one itself, so a mismatch reported before a
  later read in the batch fails is counted (Chad's pin-control case). This also counts capture's read-back
  mismatches in a batch that later fails; a capture batch that succeeded was already counted (relay 948
  corrected an earlier claim here that they were never counted).
  - Host test `a_mismatch_before_a_failed_read_is_still_reported`: pin control answers 0, a later read fails, the
    batch returns `Err`, and the callback has counted one mismatch, pin-control@0x17 got 0 want 0x40.
  - A source check: exactly one `READBACK_MISMATCHES.fetch_add` in the driver, and it is in `report_mismatch`.
- **Item 10: docs.** These notes now say 320 bytes, the CP-71 row describes the never-exiting logger, and the example
  line carries `readback_mismatches`. The witness claims here and in CP-123 match item 3. The runbook's "silent with
  `readback_mismatches=0`" inference now holds, since every mismatch is counted.

### Relay 911 (Chad: FAIL on items 1, 2, 3, 6, 9, 10): what changed
- **Item 1: nothing prints under the driver lock after the probe.** Queueing turns on in `start_service`, before
  any thread that logs under the driver lock is spawned, and is never turned off. The `hda-log` thread never exits.
  This removes the shutdown path that printed directly (counterexample B). The only direct prints left are the boot
  probe's: it builds the controller in a local and publishes it to the driver lock at its end, so it prints with no
  driver lock held.
- **Item 2: the panic flush is a leaf.** Each line is copied out under a `try_lock`, the guard is dropped, then the
  line is printed (counterexample A). It still never waits for the queue lock.
- **Item 3: no line is lost at shutdown.** With the logger never stopping, a line queued after a quarantine (even
  one formatted while the controller was being stopped) is printed within a tick, so the reviewer's sequence can't
  occur.
  - `audio_hda_storm` arms a gate: the log thread holds the quarantine's line until the service thread
    acknowledges its exit, then prints it. Only after the print is the witness set, and only the log thread's
    flush sets it (relay 925 item 3).
  - The panic handler flushes audio's lines **before** the bounded log-sink flush, so they reach the sink.
  - The panic cell's hold waits out a flush already in progress (a store-then-load handshake), so an ordinary flush
    can't take its marker.
- **Item 6: every quarantine reason has a code.**
  - `quarantine()` takes a code. Literal reasons go through `reason!("...")`, which does not build if the reason is
    missing from `abi::QUARANTINE_REASONS`.
  - Stage failures go through `stage_reason(stage)`. The table now holds every `Stage` label, so a runtime verb
    timeout reads `verb-timeout(23)`, not `unknown(255)`.
  - Host tests: every `.quarantine(` call passes `reason!` or `stage_reason`; every `Stage` (an exhaustive match)
    has a code that maps back to its label; codes are unique.
  - The controller word is read under the driver lock, so it can't pair a running state with a reason.
- **Item 9: a read-back mismatch shows on screen.** New selectors: `QUERY_READBACK_MISMATCHES` (9) and
  `QUERY_LAST_READBACK` (10), a word of kind, node, got and want (worked example host-tested as a literal:
  `0x0000_0317_0000_0040`). Each leg's verdict line ends
  `readback_mismatches=N last=pin-control@nid0x17:got=0x0,want=0x40`. It stays a warning: a mismatch doesn't fail
  the leg, as before. Lines are now kept up to 320 bytes (the register snapshot is about 260).
- **Item 10: the docs no longer claim what isn't so.** The Lenovo runbook's read-back row, its "silent" advice, its
  example line and its list of what the screen no longer shows are corrected. The pitfall table and these notes
  match the code.

### What was measured (QEMU, SMP 4, TSC cycles; one tick about 21 M)
- A capture START held the driver lock **16–51 M**. Programming the stream took 0.3–0.4 M and the route's verbs 0.5–1.0 M; **one `serial_println!` took 17–19 M (99%)**.
- A service pass that handled a capture lap loss held it **72–82 M**: two log lines and the stop.
- The cost of a line is the **framebuffer progress console**: `audio-bringup` pulls in `fb-progress-console`, and every printed line is also drawn there, under the framebuffer lock. That is the lock `indicator::show()` needs at every capture START.
- Moving the printing, each measured with the churn control (below):
  - on the service thread: the next pass ran late;
  - on the syscall's way out: neo-init, which feeds playback and restarts capture on one thread, underran (code 38);
  - on a log thread that also draws to the screen: `show()` took 280–570 M, and the control failed every run.

### The change
- `drivers/audio/deferred_log.rs` and `hda_log!`. All driver prints use it.
  - **Nothing allocates under the driver lock (PM condition).** A line is formatted into a 320-byte stack buffer
    (longer text is cut and ends in `~`) and copied into one of 64 fixed slots in a static ring.
  - **The queue lock is a lockdep leaf:** `lock_order::AUDIO_LOG` = 30, above `AUDIO_DRIVER` = 29. A line may be
    queued under the driver lock; the driver lock is never taken under the queue lock, and nothing else is either.
    Nothing is printed under it: a flush copies one line out, drops the lock, then prints.
  - Once the `hda-log` kernel thread runs, lines are queued. That thread prints them each tick to the serial port
    and the log sink, **not the screen** (`print_except_progress`). Before it runs (the probe, or a controller that
    never starts), lines print at once, as before, screen included. Its start prints one line, on screen too:
    `audio-hda: further driver lines go to serial and the log sink only (not the screen); ...`.
  - **Terminal flushes (PM condition):**
    - **panic:** `panic_flush` from the panic handler. It never waits for the queue lock; if the lock is held, it
      says so in a line.
    - **quarantine and controller stop:** the `hda-log` thread, which never exits, prints the line within a tick.
      The quarantine itself runs under the driver lock, where printing is what must not happen.
    - **stream STOP:** `hda::control` flushes after the driver lock is released.
    - **test harness:** before `debug_exit`, as before.
  - **Drops (PM condition):** past 64 lines between flushes, lines are counted, not kept. The count is printed with
    the next flush and kept since boot (`QUERY_LOG_DROPPED`). Every fact a verdict needs is also a report counter
    (below), so a drop loses detail, never a verdict.
- **The driver's evidence on neo-init's verdict line (PM condition, option (a)).** Four new `audio_query`
  selectors:
  - per stream: `QUERY_RESTARTS` (5: STARTs after the first) and `QUERY_LAPS_LOST` (6);
  - for the controller, answered for any live stream handle: `QUERY_CONTROLLER` (7) and `QUERY_LOG_DROPPED` (8).
    `QUERY_CONTROLLER` is a word: bits 0-7 the controller state, bits 8-15 the quarantine reason code.
    `abi_logic::QUARANTINE_REASONS` is the code table; a host test fails if a `quarantine("...")` call site in the
    driver has no code. Worked example (host-tested as a literal): quarantined for `stream-stop-timeout` =
    `0x0705`.
  - neo-init prints one line per leg (`play1..3`, `capture-tone`, `capture-quiet`), on screen and serial, after the
    leg's STOP and before its close:
    `audio-bringup: leg play1 verdict=ok driver: playback[laps_lost=0 restarts=0 overruns=0 underruns=0] controller=running quarantine=none(0) log_dropped=0 readback_mismatches=0`.
    A capture leg with a tone carries both streams, then the controller once.
  - A play leg's open and close moved out of the repeat (`play_inner`), so the evidence is read on every path. The
    error paths used to close the stream without STOP; they now STOP, read, then close.
- The capture START logs "running" after the driver lock is dropped.
- Neo-test diagnostics, kept:
  - the service loop's timing printed with any lost lap (capture or playback);
  - the longest START hold and its parts;
  - the longest `show()`.
- Docs: CP-123 in `docs/concurrency-pitfalls.md`: a serial print under a driver lock, with this case's numbers, the
  discriminators, and how to find other drivers that do it (not fixed here). The Zenbook and Lenovo runbooks say
  driver lines stop reaching the screen when the service starts, and how to read the verdict lines instead.

### Controls
- New: `audio_hda_bringup_capture_churn`. Four capture lap losses are injected while the tone leg's playback runs: four rapid capture restarts. It passes only if:
  - playback loses no lap and never restarts;
  - every capture counter agrees and the ledger balances;
  - a START holds the driver lock under half a tick (the tick is measured by the harness across four timer ticks).
- Before the fix (the START print under the lock): 2 of 3 runs failed. After: 5 of 5 pass, with START holds about 1.5 M and `show()` 5.5–26 M. All 29 `audio_hda_*` cells pass.
- The hold bound is against the tick the harness measures on the run (not a constant), with a margin. On this head's
  run: longest START hold **2.80 M** cycles, tick **20.89 M**, bound (half a tick) **10.44 M**, so the hold is 3.7x
  under the bound. The parts were: program 0.33 M, status 0.05 M, verbs 0.51 M, RUN 0.41 M; `show()`, outside the
  lock, 28.4 M. The capture-tone leg's verdict line read
  `capture[laps_lost=4 restarts=4 overruns=4 underruns=0] playback[laps_lost=0 restarts=0 overruns=0 underruns=0]`.

- New: `audio_hda_log_order`. It queues a line under the driver lock (the right order), then takes the driver lock
  with the queue lock held. It passes only on lockdep's panic, "lock-order inversion: acquiring level 29 while
  holding level 30".
- New: `audio_hda_log_panic`. It holds every flush but the panic handler's, queues a marker line, then panics. It
  passes only if the panic handler's flush printed the marker.

### Concurrency pitfall bank (`docs/concurrency-pitfalls.md`)
| CP | This change | Discriminator |
|---|---|---|
| CP-3 (an IRQ-safe lock held across a wait) | **Guards it.** The driver lock (`IrqSafeMutex`) no longer encloses a print, which waited on the serial lock and the framebuffer. The new queue lock encloses only a push or a take. | The churn control's hold bound; the START-parts and service-loop timings. |
| CP-37 (a plain spin lock from both IF=0 and preemptible contexts) | **Avoided.** The queue lock is an `IrqSafeMutex`: it is taken under the driver lock (IF=0) and by the log thread (IF=1). | By construction (the type). |
| CP-71 (a log flush at IF=0 or under another lock) | **Guarded.** Every flush runs with no driver lock held: on the log thread (IF=1), after a stream's STOP has released the driver lock, in the harness's `debug_exit`, and in the panic handler (which never waits for the queue lock). The only direct prints are the boot probe's, before queueing starts, and it holds no driver lock; the log thread never exits. | `audio_hda_log_panic`; `audio_hda_log_order`; the churn control. |
| CP-116 (a service thread spawned from the boot probe) | **Guarded.** `hda-log` is spawned from `start_service`, after the scheduler, with the service thread. | The existing cells (the probe path is unchanged). |
| CP-123 (new: a serial print under a driver lock) | **Guarded.** This change is the case it records. | The churn control's hold bound; `audio_hda_log_order` (lockdep refuses the driver lock under the queue lock). |
| Lock order | The queue lock (`AUDIO_LOG`, 30) is a leaf above the driver lock (`AUDIO_DRIVER`, 29). Nothing is taken or printed under it, and nothing allocates under it or under the driver lock in this path: the line is formatted on the stack before the queue lock is taken. | `audio_hda_log_order`. |

### Decision (PM, 2026-12-13: option (a), with conditions)
- Once the service runs, audio driver lines no longer reach the screen in builds with the progress console. They
  go to serial and the NVMe log sink.
- The Zenbook and the Lenovo have neither, so **after the probe, driver detail isn't visible on those machines.**
  What is visible:
  - the probe's lines (controller, snoop, codec, widgets, routes, the first jack read);
  - the line saying where driver lines go from then on;
  - neo-init's per-leg verdict lines with the driver's counters.
- Lost from those two screens: the per-START readback lines, jack and route-switch changes, the indicator on/off
  lines and `capture running`. A read-back that answers with the wrong value is a warning, not a failure: it shows on the verdict line as
  `readback_mismatches=N last=...`; one that gets no answer quarantines the controller, and the
  verdict line names the reason.

### Scenarios that match driver log text (PM condition)
None:
- `tools/xtask` matches no `audio-hda:` or `audio-bringup:` text;
- the harness reads the driver's counters and report, never its lines;
- `audio_hda_capture_console` writes its own console and progress lines to test the strip, and doesn't read the
  driver's.

### Weakening
None of the checks is loosened. One host assertion changed because the ABI grew:
`queries_and_actions_reject_unknown_values` checked that selector 5 is refused. 5 is now `QUERY_RESTARTS`, so it
checks 9 (the first unknown), and adds that a stream queue refuses 7 (`QUERY_CONTROLLER`, which only the driver
answers). Everything else is new cells, host tests and diagnostics.

Relay 911 moves the "first unknown selector" checks again, because selectors 9 and 10 are now defined. The host
test checks 11 and that a stream queue refuses 7 to 10. neo-init's playback fixture step 32 checks 11 for EINVAL and
that 9 and 10 answer 0 on a clean stream (it used to check 9 for EINVAL). Two existing host source tests follow the
new call form (`quarantine(stage_reason(...))`, `quarantine(reason!(...))`) and still check the same order.

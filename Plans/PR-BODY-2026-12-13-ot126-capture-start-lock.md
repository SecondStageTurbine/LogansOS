<!-- SPDX-License-Identifier: CC-BY-4.0 -->
## OT-126: audio driver log lines off the driver lock and off the screen (capture START lock)

On #231's head. Follow-up 2 from #231's "Found on the way": capture START held the controller lock long enough to starve the playback service. Default off: everything is behind `audio-hda`.

### What was measured (QEMU, SMP 4, TSC cycles; one tick about 21 M)
- A capture START held the driver lock **16–51 M**. Programming the stream took 0.3–0.4 M and the route's verbs 0.5–1.0 M; **one `serial_println!` took 17–19 M (99%)**.
- A service pass that handled a capture lap loss held it **72–82 M**: two log lines and the stop.
- The cost of a line is the **framebuffer progress console**: `audio-bringup` pulls in `fb-progress-console`, and every printed line is also drawn there, under the framebuffer lock. That is the lock `indicator::show()` needs at every capture START.
- Moving the printing, each measured with the churn control (below):
  - on the service thread: the next pass ran late;
  - on the syscall's way out: neo-init, which feeds playback and restarts capture on one thread, underran (code 38);
  - on a log thread that also draws to the screen: `show()` took 280–570 M, and the control failed every run.

### The change
- `drivers/audio/deferred_log.rs` and `hda_log!`. All 45 driver prints use it.
  - Once the `hda-log` kernel thread runs, a line is formatted and queued (bounded at 64; drops are counted and printed).
  - That thread prints the queue each tick to the serial port and the log sink, **not the screen** (`print_except_progress`).
  - Before the thread runs (probe, or a controller that never starts), lines print at once, as before.
- The capture START logs "running" after the driver lock is dropped.
- The test harness flushes the queue before `debug_exit`, so a cell's serial log is complete.
- Neo-test diagnostics, kept:
  - the service loop's timing printed with any lost lap (capture or playback);
  - the longest START hold and its parts;
  - the longest `show()`.

### Controls
- New: `audio_hda_bringup_capture_churn`. Four capture lap losses are injected while the tone leg's playback runs: four rapid capture restarts. It passes only if:
  - playback loses no lap and never restarts;
  - every capture counter agrees and the ledger balances;
  - a START holds the driver lock under half a tick (the tick is measured by the harness across four timer ticks).
- Before the fix (the START print under the lock): 2 of 3 runs failed. After: 5 of 5 pass, with START holds about 1.5 M and `show()` 5.5–26 M. All 29 `audio_hda_*` cells pass.

### Concurrency pitfall bank (`docs/concurrency-pitfalls.md`)
| CP | This change | Discriminator |
|---|---|---|
| CP-3 (an IRQ-safe lock held across a wait) | **Guards it.** The driver lock (`IrqSafeMutex`) no longer encloses a print, which waited on the serial lock and the framebuffer. The new queue lock encloses only a push or a take. | The churn control's hold bound; the START-parts and service-loop timings. |
| CP-37 (a plain spin lock from both IF=0 and preemptible contexts) | **Avoided.** The queue lock is an `IrqSafeMutex`: it is taken under the driver lock (IF=0) and by the log thread (IF=1). | By construction (the type). |
| CP-71 (a log flush at IF=0 or under another lock) | **Guarded by design.** `flush` runs on the log thread (IF=1, no driver lock) and in the harness's `debug_exit`. Lines logged before the thread starts or after it exits print directly, as every driver print did before. That is not new exposure, but not removed either. | None new. |
| CP-116 (a service thread spawned from the boot probe) | **Guarded.** `hda-log` is spawned from `start_service`, after the scheduler, with the service thread. | The existing cells (the probe path is unchanged). |
| Lock order | The queue lock is a leaf: nothing is taken under it and nothing is printed under it. The line is formatted (allocated) before it is taken. Allocation under the driver lock was already done (`report()` clones). | — |

### Decision taken (PM to confirm)
Audio driver lines no longer reach the screen in builds with the progress console; they go to serial and the NVMe log sink. neo-init's "audio-bringup: …" verdict lines still reach the screen. On a serial-less target (the Zenbook), driver detail is in the sink.

### Weakening
None: no test, budget or guard is loosened. A new control and new diagnostics only.

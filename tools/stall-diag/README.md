<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# stall-diag: is a tick stall the guest's or the host's?

A login boot test sometimes runs seconds of TSC with one timer tick
(`hid-keyboard: report slots exhausted`, a `pump gap max mcycles=` in the
thousands with `ticks=1`). These tools classify the next one in one run.
See `docs/NOTE-2026-12-07-tick-stall.md` for what has been seen so far.

1. Start the samplers, then the run with QEMU's PIC trace:

   ```
   tools/stall-diag/hostwatch.sh /tmp/hostwatch.log &          # 10 Hz: steal time, VM pauses
   tools/stall-diag/sample_vcpu.sh <match> /tmp/sched.log &    # <match>: a string in QEMU's command line
   NEO_QEMU_EXTRA_ARGS="-msg timestamp=on -name diag,debug-threads=on \
     -trace pic_set_irq -trace pic_interrupt -D /tmp/trace-{n}.log" \
     cargo xtask neo-test login_arthur_permission
   ```

2. Classify each gap of over 1 s between IRQ0 acknowledgements:

   ```
   tools/stall-diag/analyze.py /tmp/trace-0.log /tmp/sched.log
   ```

   Each line gives the IRQ0 raises in the gap, and the vCPU thread's user
   and system time and the host's `compact_stall` over it.
   - Raises continue, vCPU **utime** about the gap: the guest ran with
     interrupts off (a kernel IF=0 section).
   - Raises continue, vCPU **stime** about the gap, often with
     `compact_stall` rising: the vCPU thread was stuck in the host kernel
     (memory compaction, reclaim); the guest didn't run.
   - Raises continue and the vCPU barely ran at all: the host didn't
     schedule it.
   - No raises: QEMU's own timers stalled.

Notes:
- `/proc/<tid>/schedstat` run time counts host kernel time too, so it
  can't tell the first two apart; use utime and stime.
- The vCPU thread's name has a space ("CPU 0/TCG"), so `/proc/<tid>/stat`
  is split after its closing parenthesis (`sample_vcpu.sh` does).
- `/proc/vmstat` lists `pgmajfault` before `compact_stall` before
  `thp_fault_alloc`; the sampler's `V` lines keep that order.

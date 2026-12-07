<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Note of record: the login boot test's tick stalls (2026-12-07)

**What was seen.** Twice in the session, `login_arthur_permission` went seconds of TSC with one timer tick:
- a local run of FB step 1's final head: one attempt failed on `hid-keyboard: report slots exhausted`, with
  keys sent 566 = decoded 566 and evicted 0, and pump gaps of up to 34,736 M cycles over `ticks=1`;
- traced run 6: 103 gaps over 1 s across its two boots, up to 8.5 s.

Both times this host was also running heavy compiler jobs in another worktree: xtask builds plus kernel clippy,
or a repeatedly failing xtask build plus my own kernel build and clippy. No key was lost either time.

**What run 6's trace showed.** QEMU raised IRQ0 at its normal rate through every gap, and the vCPU thread's
schedstat run time covered the whole gap. That rules out QEMU's timers stalling, and the host not scheduling the
vCPU. It does **not** tell a guest IF=0 section from a vCPU thread stuck in the host kernel: schedstat run time
counts host kernel time too. That was first read as "the guest's, case A" and was corrected the same day.

**What was ruled out, or not reproduced:**
- the present blit: the largest present in the stalled boot was 36 M cycles;
- the i8042, the focus layer, QEMU's input queue (earlier, in #194's diagnosis);
- CPU load alone: six busy loops on 4 CPUs plus a second QEMU (run 4);
- disk load alone: 512 MiB fsync writes looping, I/O pressure "full" about 20% (run 5);
- succeeding kernel rebuilds looping (runs 9–11);
- the failing-build loop alone (run 12), and with my size builds and other QEMU runs (run 13);
- a kernel-clippy loop (runs 14, 15).

None of those eight traced runs had a gap over 1 s.

**The tools, kept** (`tools/stall-diag/`, with a README). They classify the next occurrence in one run, on this
box or from a CI log with the trace enabled: the host watcher, the per-thread sampler with utime/stime and the
compaction counters, and the per-gap analyzer. Two fixes to my own tooling, both found during this work:
- `/proc/<tid>/stat` must be split after the comm's closing parenthesis: the vCPU thread is "CPU 0/TCG", and the
  space shifted every field;
- `/proc/vmstat` order is `pgmajfault`, `compact_stall`, `thp_fault_alloc`: the first analyzer read them shifted.

A guest-side tick-gap witness (`timer: long gaps ...`, branch `claude/tick-gap-witness`) records where a long
delivery gap's tick landed. It is supporting evidence only (Atlas 719): where a gap ends doesn't prove interrupts
were on for all of it. The exact IF=0 window recorder was designed twice and parked (Atlas 726, 737;
`THINK-2026-12-07-irq-off-measure.md`).

**Separately.** Syscalls that run for seconds with interrupts off are worth fixing on real hardware whatever this
stall turns out to be. They are inventoried in `SURVEY-2026-12-07-if-off-syscalls.md`, and get their own THINK.

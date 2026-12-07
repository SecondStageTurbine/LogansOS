<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Which syscall runs longest with interrupts off (boot tests only) — revision 2

**Status: parked (PM, 2026-12-07, after Atlas 737). Don't restart this from revision 2.** Two design rounds (Atlas
726, 737) found that an exact recorder of IF=0 windows, even narrowed to syscalls, needs SMP-sensitive machinery of
its own: nested `with_interrupts_enabled` entered with IF already 1; the TLB-shootdown sender wait and quiesce-resume
flipping IF inside a syscall with no hook (`mm/tlb_shootdown.rs:49,281,285`); windows switched while open; a resumed
syscall's identity after a migration; an open over an open losing the long window; and a snapshot protocol that isn't
sound as written. That's more than the question deserves, and we'd then have to trust the recorder. Two things
replace it: the delivery-gap witness's samples, labelled as samples, not proof; and the survey
(`SURVEY-2026-12-07-if-off-syscalls.md`), which names the suspects. Meanwhile the host side is not yet ruled out: a
vCPU thread stuck in host kernel time (direct compaction under rustc's memory churn) also shows as "ran". The
sampler of utime and stime per thread, with compaction counters, decides that first. The fix for long IF=0 syscall
bodies goes in its own THINK, justified on real hardware whatever this stall turns out to be.

**Why.** Under build load, a login boot test goes up to 8.5 s without taking a timer tick. The host-side trace of
run 6 (2026-12-07) settles which side does it: QEMU raised IRQ0 at its normal rate through every gap, and the vCPU
thread ran for the whole gap. So the guest kernel ran for seconds with interrupts off (IF=0), or (CP-73) kept them
off nearly all the time. The survey `SURVEY-2026-12-07-if-off-syscalls.md` lists syscalls whose bodies run IF=0 by
default for work that grows with their input.

**Revision 2 (after Atlas 726).** Revision 1 tried to hook every IF transition in the kernel. Atlas showed that the
hook set was incomplete (context-switch continuations, first dispatch, #BP with IF=0, the asm-only #PF path, direct
crate calls such as `rtc.rs:190`), that exception entry would split real regions, that a first-statement hook can read
user GS, and that its recovery bounds don't hold on APs. This revision answers a narrower question, and says what it
can't see:

> **Which syscall ran longest with IF=0 before it first turned interrupts on, returned, or blocked?**

## 1. What is measured

Per CPU, one **syscall window** at a time:
- **Opens** at `syscall_dispatch`'s first statement (`syscall.rs:1102`), after the entry stub's SWAPGS, so GS is the
  kernel's. It records the TSC, the syscall number, and the CPU's switch epoch (below).
- **Re-opens** when a `with_interrupts_enabled` body restores IF=0 (`mod.rs`, the restore guard's drop), with the
  same number, recorded by the dispatcher at entry.
- **Closes**, recording its length against its number, at the first of:
  - `with_interrupts_enabled` entry, before its `enable_interrupts` (the opt-in every IF-on syscall body uses, per the
    survey);
  - `enable_interrupts_and_halt`, before the `sti; hlt` pair (the pair stays adjacent);
  - `syscall_dispatch`'s return (`syscall.rs:1608`).
- **Is set aside as "blocked"**, not counted as IF=0 time, if the CPU's switch epoch changed since it opened. The
  epoch is a per-CPU counter the scheduler's context switch increments (one statement where the switch already runs
  IF=0). A window that spanned a switch is time when another thread ran, and its IF state then is unknown (Atlas 726
  §2: a user thread's first dispatch enables IF with no hook). These windows are counted, never maximised.

Per CPU and per syscall number, the measurement keeps the longest closed, unblocked window. Per CPU, it keeps the
number of windows, of blocked windows, and of **anomalies**: a close with no open window, or an open over an open
window (Atlas 726 §5: an inconsistency is counted and printed, never silent). An open window at the final snapshot is
reported with its elapsed time so far, as a lower bound (Atlas 726 §5).

## 2. Sampling at interrupt entry (supporting)

At the timer and IPI entries the interrupted RIP and CS are already in the frame. The timer body (BSP only) keeps,
for the longest delivery gap (TSC since the last tick; the tick's worth calibrated over ticks 100–200):
- where it was delivered (`idle`, `user` or `kernel`);
- the interrupted RIP, minus a kernel symbol's address, so `nm` resolves it on a KASLR boot;
- the syscall number of the window open on that CPU when it landed, if any.

This is labelled **delivery gap**: supporting evidence only. It doesn't classify anything by itself (Atlas 719 §4).

## 3. What it can't see (stated, not bounded)

- **IF=0 outside syscalls:** interrupt and exception handlers, kernel threads, idle's own checks, AP and BSP startup.
- **IF=0 inside a syscall after its first opt-in,** except through `with_interrupts_enabled`'s restore. A body that
  re-disables directly (`without_interrupts` inside an IF-on body, `mm/inference_stack.rs:377/380`'s direct crate
  calls) is unseen; one that enables directly makes its window over-long. The output names the syscall, and the
  known direct sites are listed with it: `acpi/power.rs:210,338,445,447,461,464`, `mm/inference_stack.rs:377,380`,
  `arch/x86_64/rtc.rs:190`.
- **The asm entry and return tails** (`syscall.rs:879–928` and `929–968`; the XSAVE variant `1012–1029` and
  `1030–1071`, with `fpu.rs:42–61` and `fpu.rs:66`). These are straight-line work plus an XSAVE/XRSTOR of a fixed
  area, with no lock, loop or scheduler call. That is a work bound, not a time bound. If the windows found are short
  while gaps are long, these tails are the next place to look, with test-only asm timestamps.
- **The compatibility SYSCALL sink** (`syscall.rs:749,759`): terminal, never dispatched.
- **Many short IF=0 regions** (CP-73's `sti; cli` shadow starvation): short windows don't exonerate the kernel.
  Large windows identify a syscall; small ones mean "look further", not "the host".

## 4. Safety and cost

- Every update runs with IF=0: the dispatcher's entry and exit already run IF=0, and the opt-in hooks run before
  `sti` and after `cli`. A CPU updates only its own record, so it is pinned by IF=0, with no lock. NMI halts the
  CPU (`idt.rs:1421`) and never writes.
- Timestamps: `_rdtsc` between `compiler_fence(SeqCst)`s. A window is seconds long, so a few hundred cycles of
  ordering slack doesn't matter, and the note says so instead of claiming exactness.
- **Snapshot (CP-13, Atlas 726 §4):** each CPU's record has a sequence counter. The writer makes it odd, writes the
  fields (all atomics), then makes it even, with Release ordering, all inside one IF=0 stretch, so it's never left odd
  across an enable or a switch. The reader copies the fields between two Acquire loads of an equal even counter, up
  to 8 tries, then prints `unavailable` rather than a zero. The final print runs in the harness, outside any update.
- **Product absence:** under `neo-test` only. The record module, the epoch statement, the hooks and the timer stub's
  extra RIP argument are all `cfg`'d. The stub uses feature-specific asm fragments and handler signatures, so the
  product stub is byte-for-byte main's. `without_interrupts`'s original implementation is untouched. Proof: the
  feature-off kernel ELF's `.text` hash at the build's head equals main's, for both FPU variants.

## 5. The output

At the end of each login boot test, beside the key witness:
- per CPU: `irqoff-syscall: cpu=C windows=W blocked=B anomalies=A open_kcycles=O` (or `unavailable`);
- then the five longest, across CPUs: `irqoff-syscall: top nr=NR kcycles=N cpu=C`;
- `timer: delivery gap max_kcycles=M ticks_worth=T at=idle|user|kernel rip_off=0x... in_syscall=NR|none`.

**Reading it:** a top window of seconds names the syscall, and the survey row says what it does IF=0. Windows of
milliseconds while delivery gaps are seconds point at section 3's list.

## 6. Reproducing the stall

On a 4-CPU host, run the traced scenario while a **failing** build loops in another worktree. Run 6 reproduced it;
succeeding kernel rebuilds (runs 9, 10), six busy loops (run 4) and 512 MiB fsync writes (run 5) did not.

```
# terminal 1: an xtask build that fails at the kernel, over and over
cd <another worktree>; touch kernel/src/lib.rs   # the kernel has no lib.rs; this makes the build fail
while :; do cargo xtask neo-test --build-only login_lock_session >/dev/null 2>&1; done

# terminal 2
NEO_QEMU_EXTRA_ARGS="-msg timestamp=on -name diag,debug-threads=on -trace pic_set_irq -trace pic_interrupt -D trace-{n}.log" \
  cargo xtask neo-test login_arthur_permission
```

Remove the empty `kernel/src/lib.rs` afterwards. Run 6 had 103 gaps over 1 s across its two boots. Whether the
failing loop reproduces it reliably is being checked now (run 6's was one occurrence).

## 7. What this note doesn't decide

The fix: whether long syscalls opt into IF-on one by one, or the default changes. That's SMP-core work, and gets
its own THINK and a cross-family review before any code.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Measuring how long the kernel runs with interrupts off (boot tests only)

**Why.** Under build load, a login boot test goes up to 8.5 s without taking a timer tick. The host-side trace of
run 6 (2026-12-07) settles which side does it: QEMU raised IRQ0 at its normal rate through every gap, and the vCPU
thread ran for the whole gap. So the guest kernel ran for seconds with interrupts off (IF=0). The tick-gap witness
(where a gap's ending tick landed) can't name the code (Atlas 719 item 4). This note measures the thing itself: the
longest interval each CPU ran with IF=0, and where that interval began.

## 1. What is measured

Per CPU, an IF=0 **region** is the time from a transition 1→0 to the next transition 0→1. The measurement keeps,
per CPU:
- `start`: the TSC when the open region began (0: no region open);
- `site`: what began it (below);
- the longest closed region: its length in TSC cycles and its `site`.

Only 1→0 and 0→1 transitions count. A guard entered with IF already 0, and its restore to IF=0, change nothing, so
nesting needs no counter: the outermost transition opens the region and the matching re-enable closes it. A context
switch inside a region doesn't end it: IF stays 0 across the switch, and the region is the CPU's, not the thread's.

## 2. Where it begins (1→0)

| Site | How it's recorded | `site` value |
|---|---|---|
| `syscall` entry (SYSCALL masks IF through FMASK) | first statement of `syscall_dispatch` | `syscall:<nr>` |
| interrupt entry (the gate clears IF) | first statement of each Rust interrupt body: the timer, the other IRQs, the exception handlers | `irq:<vector>` |
| `arch::disable_interrupts`, `arch::without_interrupts` with IF=1 | inside the two helpers, `#[track_caller]` | `guard:<file>:<line>` |
| a raw `cli` (two today: `cpu_stop`'s final halt and one in `arch/x86_64/mod.rs`) | not hooked: the first never re-enables, and the second is listed in the review for a decision | — |

For syscall entry and interrupt entry the start is a few instructions late (the asm stub before the Rust body). That
under-counts by tens of cycles, which is far below what is being looked for (seconds).

## 3. Where it ends (0→1)

| Site | How it's recorded |
|---|---|
| return to user from a syscall (SYSRET restores the user's IF=1) | the last statement of `syscall_dispatch` |
| return from an interrupt body to a context with IF=1 (every context it interrupted had IF=1, or it wasn't delivered) | the last statement of each Rust interrupt body that returns |
| `arch::enable_interrupts`, `with_interrupts_enabled`, `enable_interrupts_and_halt` | inside the helpers |
| `without_interrupts` restoring IF=1 | inside the helper (it is reimplemented over `disable`/`enable` so the restore is visible) |

**What can still be missed, and how it is bounded.** A re-enable the kernel makes some other way (an `sti` or a
`popf` that isn't through these helpers, or code calling the `x86_64` crate's `interrupts::enable` directly) leaves the
region open. Two catches bound the error:
- **A delivered interrupt proves IF was 1.** Interrupt entry first closes any open region at that moment, then opens
  its own. A missed re-enable therefore over-counts by at most the time to the next delivered interrupt: about one tick
  (10 ms) when the timer is running.
- **Syscall entry comes from ring 3, where IF is always 1.** A region still open at syscall entry is closed there and
  counted in `unclosed`. A nonzero `unclosed` means an exit path isn't hooked; the line prints it, so a gap in the hooks
  is visible, not silent.

A raw grep for `x86_64::instructions::interrupts::enable` and `sti` outside `arch/` goes in the build's RETURN, with
each site hooked or explained.

## 4. What it costs

Under `neo-test` only: at each hooked transition, one `rdtsc` and two or three relaxed per-CPU atomic stores, and at a
close a compare against the CPU's maximum. Nothing allocates, no lock is taken, and nothing is logged from these
paths (CP-71). A product build compiles none of it: the hooks are `#[cfg(feature = "neo-test")]` statements, and the
timer stub's extra RIP load from the witness is gated the same way (Atlas 719 item 2).

## 5. The output

At the end of each login boot test, beside the key witness, one line per CPU that saw a region:

`irqoff: cpu=C longest_kcycles=N site=syscall:NR|irq:VEC|guard:FILE:LINE unclosed=U`

The line is read from a snapshot that is coherent per CPU (CP-13, Atlas 719 item 3): each CPU's maximum and site are
written under a per-CPU sequence counter (odd while writing), and the reader retries until it sees the same even value
before and after.

**How it is read against the tick gaps.** The tick period comes from the calibrated baseline (the TSC over ticks
100–200, over 100), not a measured minimum (Atlas 719 item 4).
- A longest IF=0 region of seconds names the code: its `site` is the syscall number, the vector or the guard's line.
- A longest region of microseconds, alongside a tick gap of seconds, rules the kernel out.

The witness's gap line stays, relabelled `timer: delivery gaps ... ending in idle/user/kernel context`, as supporting
evidence only.

## 6. Reproducing the stall

On a 4-CPU host, run the traced scenario while a failing build loops in another worktree:

```
# terminal 1: a build that fails at the kernel, over and over (what run 6 had)
cd <another worktree>; touch kernel/src/lib.rs   # the kernel has no lib.rs; this makes the build fail
while :; do cargo xtask neo-test --build-only login_lock_session >/dev/null 2>&1; done

# terminal 2
NEO_QEMU_EXTRA_ARGS="-msg timestamp=on -name diag,debug-threads=on -trace pic_set_irq -trace pic_interrupt -D trace-{n}.log" \
  cargo xtask neo-test login_arthur_permission
```

(Remove the empty `kernel/src/lib.rs` afterwards.) Run 6 had 103 gaps over 1 s across its two boots. Six busy loops
alone (run 4) and 512 MiB fsync writes alone (run 5) gave none.

## 7. What this note doesn't decide

Why a syscall would run for seconds with IF=0, and what to change, is the next question: which syscalls run with
IF=0 and how long each can take. That gets its own list and a THINK before any fix, since it is SMP-core work.

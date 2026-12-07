<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 719 — tick-gap witness review (Atlas)

**Verdict: FAIL.** The interrupted-RIP plumbing is correct for the installed entry paths, and the added ISR work takes no software lock and allocates nothing. However, the reported landing cannot establish the interrupt history claimed, the harness can print an inconsistent maximum, and the minimum-delta denominator can classify ordinary ticks as long gaps. The product stub also changes unconditionally.

Dispatch: relay 719 in `Plans/RELAY-QUEUE.md`, referring to `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`. Ran the requested fetch/show command and read that file; its body contains relays 579–581, so the relay-719 queue entry and the explicit user assignment supply this review's scope and destination.

Reviewed exactly `7c3411cd6499bce0817aacb29e4709457716ac49..7884016aeff2814cf40910e5779b8b248e1d4c49` on `origin/claude/tick-gap-witness`: one commit, two kernel files. All kernel source line references below are at `7884016ae`, not at the newer main used for this docs-only RETURN branch. Read against `docs/concurrency-pitfalls.md` and I-14 (`CLAUDE.md:861`, `docs/complexity-governance.md:85`).

1. **PASS for the argument/stack/EOI change on supported entry paths; no general concurrent-AP timer guarantee.**

   `kernel/src/arch/x86_64/timer.rs:63` loads CS into RDI from `[rbp+136]` and RIP into RSI from `[rbp+128]`. Both FXSAVE and XSAVE stubs use this macro (`timer.rs:161`, `timer.rs:295`). The CPU's IST frame starts with RIP, CS, RFLAGS, old RSP, SS. Both paths copy those five words unchanged (`timer.rs:105`, `timer.rs:239`). Fifteen GP pushes plus the extra RBP anchor put the frame's RIP exactly 128 bytes above that anchor; CS is eight bytes later. Ring 0 uses the interrupted kernel RSP; ring 3 swaps GS and uses the per-CPU kernel stack top, retaining the interrupted *user* RIP in the copy (`timer.rs:88`, `timer.rs:225`). RSI's original value was already saved and is popped on exit (`timer.rs:122`, `timer.rs:182`, `timer.rs:253`, `timer.rs:317`).

   IST is selected unconditionally for vector 32 (`kernel/src/arch/x86_64/idt.rs:313`), including same-CPL ring-0 delivery: the stack switch occurs even without a privilege change. The per-CPU TSS supplies the same timer IST layout on BSP and APs (`kernel/src/arch/x86_64/gdt.rs:96`, `kernel/src/arch/x86_64/mod.rs:445`). There is no configured non-IST entry to assess. The new MOV changes neither RSP nor flags. FXSAVE still aligns to 16; XSAVE still aligns to 64 and subtracts a 64-byte-sized area (`timer.rs:152`, `timer.rs:285`). Both reach CALL with RSP divisible by 16 and enter the Rust callee at RSP mod 16 = 8. DF/AC normalization and MXCSR/FPU preservation are unchanged.

   EOI still precedes expiry scans, force-kill handling, and `sched::on_tick()` (`timer.rs:384`, `timer.rs:388`, `timer.rs:417`, `timer.rs:420`). The witness runs before EOI (`timer.rs:356`), so the logical order is preserved but EOI is delayed by its execution time. LAPIC deadline rearm still precedes LAPIC EOI (`kernel/src/arch/x86_64/lapic_timer.rs:137`).

   AP qualification: only the BSP starts a tick source (`kernel/src/sched/scheduler.rs:376`); AP bootstrap installs its scheduler and enables interrupts without starting a timer (`scheduler.rs:485`). Thus APs are not currently concurrent writers here, even with `lapic-timer`. An isolated, properly initialized AP entry has the same frame arithmetic. A blanket claim of concurrent BSP/AP timer safety would be false: the inherited `static mut TIMER_SCRATCH` is shared (`timer.rs:53`, `timer.rs:79`, `timer.rs:216`). This commit does not introduce that limitation, and does not make the timer ready for per-AP ticks.

2. **FAIL for strict product absence/bit identity; the residual difference is explicit.**

   With `neo-test` off, the module and all its atomics disappear (`timer.rs:434`), its call disappears (`timer.rs:355`), and the harness addition is in the test-only login path (`kernel/src/test_harness.rs:5235`, `test_harness.rs:5259`). However, the second argument and load are unconditional (`timer.rs:63`, `timer.rs:346`). The product executes one extra `mov rsi,[rbp+128]` per tick; `let _ = interrupted_rip` (`timer.rs:358`) does not remove global assembly. It is a read of the existing valid frame, not a new unsafe frame address, but it is witness plumbing in the product.

   Concrete discriminator: assemble each pinned revision's two exact expanded stubs. FXSAVE `.text` grows 218 → 225 bytes; XSAVE grows 226 → 233 bytes. In each object the only text difference, after removing the inserted instruction, is exactly the seven bytes `48 8b b5 80 00 00 00` for that MOV. This establishes a product-stub difference without claiming full linked-kernel equality elsewhere. Gate the RIP argument plumbing too if the requirement is zero product residue.

3. **PASS for no added lock/allocation and scalar atomicity on today's BSP-only writer; FAIL for a coherent harness snapshot (CP-13).**

   `gap_witness::note` (`timer.rs:465`) performs RDTSC, 64-bit atomic operations, integer arithmetic, and the lock-free idle check. `current_is_idle` reads the local CPU/thread ID and the initialized per-CPU idle ID (`kernel/src/sched/scheduler.rs:123`); it takes no scheduler or governance lock. There is no allocator, formatting, logging, wait, or callback into scheduling in this added path. Relaxed is appropriate for independent telemetry counters; aligned `AtomicU64` accesses do not tear individually on x86-64. The current single BSP writer completes this short note before any context switch or interrupt re-enable, so a writer is not interrupted by another writer on that CPU.

   The group of atomics is not a snapshot. `print` loads MIN and MAX first (`timer.rs:489`), then separately loads counts, category, and RIP (`timer.rs:493`, `timer.rs:503`). Neither it nor the login caller disables interrupts around these loads (`test_harness.rs:5244`, `test_harness.rs:5259`). `serial_println!` evaluates its arguments before calling `_print`; the UART's `without_interrupts` begins inside `_print`, too late (`kernel/src/drivers/console/serial.rs:308`, `serial.rs:190`).

   Concrete single-CPU interleaving: MIN=1,000,000, previous maximum=50,000,000 at idle RIP 0x1000. `print` reads that maximum. A timer interrupts and records a new maximum of 100,000,000 at kernel RIP 0x2000, completing all stores. The resumed printer emits:

   ```text
   timer: long gaps=2 idle=1 user=0 kernel=1 max_mcycles=50 max_ticks_worth=50 max_at=kernel max_rip=0x2000
   ```

   Size belongs to one event and location to another. An interruption between count loads can similarly make LONG differ from the sum of LANDED. This is reproducible without weak-memory behavior or an AP. Acquire/Release alone would not make several loads an atomic snapshot. On the current BSP writer, copy the entire record to locals under local interrupt exclusion, then print after restoring IF. Cross-CPU readers need an appropriate publication/snapshot protocol as well.

   If AP ticks are ever enabled, LAST_TSC and MIN must also become per-CPU: an atomic global timestamp measures spacing between *different CPUs'* deliveries, not one CPU's missing ticks (`timer.rs:438`, `timer.rs:468`). Concurrent `fetch_max` winners can also interleave their separate category/RIP stores (`timer.rs:480`). Stronger ordering alone does not fix either algorithm. These are conditional future-topology limitations, not evidence that AP timers run today.

4. **FAIL — the classification does not prove IF was enabled throughout a gap, and the baseline is not a tick period.**

   The claim at `timer.rs:423` and `test_harness.rs:5257` is stronger than the observation. For a maskable timer IRQ, delivery establishes an interruptible boundary at the endpoint; it cannot establish the preceding interval's IF history. In particular:

   - **Ring-3 false host attribution:** after a previous tick, enter a long syscall and retain its entry IF=0 for seconds, then return directly to user IF=1 via IRETQ. A pending timer can land in ring 3 and increment `user`, even though the delay was a kernel IF=0 section. SFMASK clears IF (`kernel/src/arch/x86_64/syscall.rs:717`), and the return tail explicitly uses CLI, SWAPGS, IRETQ with the user's saved flags (`syscall.rs:957`, `syscall.rs:1060`). Ring 3's inability to clear IF does not describe time spent in its preceding syscall.
   - **Idle false host attribution:** let a device IRQ wake idle, spend seconds at IF=0 in that IRQ handler, and IRET to the idle halt continuation. The pending timer then lands in idle, after the guest itself caused the interruption gap. Moreover, the implementation tests *thread identity*, not RIP against a halt continuation (`timer.rs:477`, `scheduler.rs:123`). Idle runs queue/switch code as well as `sti; hlt`, and explicitly masks interrupts (`scheduler.rs:2040`, `scheduler.rs:2064`). Even recognizing the exact post-HLT RIP would not rule out the intervening IRQ example.
   - **NMI/SMI:** a long NMI handler or firmware SMI can delay maskable timer delivery and then resume idle or user code. Such a landing does not distinguish these from host descheduling or emulator timer delay. IF alone does not describe all reasons interrupts cannot be delivered.
   - **Kernel is only a candidate:** host descheduling, a missing/emulator-delayed tick, an NMI/SMI, or an interrupt-controller masking/priority problem can end while a long syscall is running with IF=1. The resulting kernel RIP does not establish any IF=0 section. It can be the re-enable/return boundary rather than the operation responsible for the delay.
   - **AP never ticking:** BSP tick gaps cannot diagnose an AP holding IF=0, being starved of preemption, or simply receiving no timer at all (`scheduler.rs:485`). Zero gaps is not evidence of AP liveness. Keep per-CPU tick-presence evidence separate.

   The sound label is “delivery gap ending in idle-thread/user/kernel context”; host-versus-guest cause remains unproven. A useful next hypothesis may follow from the RIP, but the log must not exonerate the kernel from this endpoint alone.

   Separately, `MIN_TICK.fetch_min` at `timer.rs:473` measures the shortest *delivery spacing*, not the programmed period. Concrete input timestamps: 1,000,000; 2,000,000; 2,000,001; 3,000,001. The one-cycle close-spaced pair sets MIN=1. The next ordinary 1,000,000-cycle interval is reported as 1,000,000 ticks' worth and “long” (`timer.rs:461`). A delayed periodic IRQ serviced just before the next timer edge can produce close-spaced deliveries; a one-cycle example makes the arithmetic explicit, but any spacing below 1/50 of the normal period suffices. This can permanently poison the baseline. Also, the first usable interval defines MIN and cannot itself be reported as long; later calibration does not reconsider past gaps. Prefer a known/calibrated tick period, or explicitly bounded calibration with close-spaced-delivery rejection, and label its limits.

5. **PASS for no new verdict assertion/unbounded ISR dependency; FAIL for the literal no-slowdown/noninterference guarantee.**

   The harness still decides success from the existing exit code (`test_harness.rs:5260`); no new assertion or scenario fail condition consumes these counters. Positive gaps and the guards exclude a zero divisor (`timer.rs:469`, `timer.rs:461`), and landing produces only 0, 1, or 2, so the indexing is bounded. The added ISR code neither logs nor waits for a task/lock/device.

   It nevertheless adds RDTSC, an atomic swap, an atomic minimum, and a variable-divisor test on essentially every tick, plus more RMWs/stores on a long gap (`timer.rs:467`). This work occurs with IF=0 before EOI. In TSC-deadline mode rearm is `rdtsc() + period` at EOI (`lapic_timer.rs:142`), so added pre-EOI work also shifts the next deadline later. A scenario sensitive to timer/preemption timing can change behavior; zero overhead or guaranteed absence of such failures is not established. No performance measurement is supplied by this commit or claimed by this review. This is bounded diagnostic overhead on today's writer topology, not a proof of zero timing effect.

   The final line is printed only after `_ipc_smoke` returns (`test_harness.rs:5244`, `test_harness.rs:5259`). A timeout/panic/hang before then yields no witness line; `gaps=0` also leaves the default `max_at=idle max_rip=0`, which is not an observed event.

Concurrency-bank / I-14 consultation:

| Trap / invariant | Assessment and discriminator |
| --- | --- |
| CP-1/2/3, I-14(a): ISR locking / IF-off dependency | Guarded for the addition: direct call-graph inspection of `note` and `current_is_idle`; no software lock, allocation, logging, or cross-CPU wait. |
| CP-7: EOI sequencing | Leaves existing order intact; source comparison shows EOI before expiry/retirement/preemption. Added work delays EOI. |
| CP-11: ordering / publication | Relaxed independent scalar counters are appropriate today; no coherent multi-field publication is supplied. AP multi-writer extension is unsupported. |
| CP-13: multi-word read | Introduces an inconsistent snapshot; the single-CPU injected-interrupt trace above discriminates it. |
| CP-38/39/40/41/46: entry state / alignment | Leaves existing guards intact. Exact-stub assembly comparison and frame/alignment arithmetic discriminate the changed argument load; this review does not claim a new hardware entry test. |
| CP-15/21/64/69/73: preemption, missing ticks, IF-off sections / shadow | Endpoint classification leaves these causes ambiguous; syscall-return, idle-IRQ, and never-ticking-AP inputs above show the limit. Minimum-spacing probe exposes false “long” reports. |
| I-14(b)/(c) | No new interrupt source, DMA, or memory-isolation path. Added diagnostic work has no new unbounded service dependency; zero timing impact is not proven. DMA is N/A. |

Validation: assembled both exact expanded stub variants from both pinned revisions with Clang, extracted `.text` with objcopy, and compared bytes as reported in item 2. Checked the copied-frame offsets and SysV alignment arithmetically for ring 0/ring 3, all 64 destination-stack residues, and FXSAVE/64-byte-sized XSAVE areas. Compiled the extracted witness module with `rustc --edition=2024 -O` in a temporary host fixture: replaced only its TSC source with deterministic input and inserted a simulated complete timer update after `print` loads MAX; scheduler/serial dependencies were fixture adapters. Both assertions reproduced the inconsistent maximum and poisoned minimum described above. These are focused assembly/host discriminators, not QEMU, hardware, full-kernel build, or latency results.

RAG: `http://127.0.0.1:8404/health` refused the connection (curl exit 7); used direct pinned Git-blob reads. RETURN only: no implementation edits, close-gate run, or disk reclaim. The existing unrelated untracked cache directory was left untouched.

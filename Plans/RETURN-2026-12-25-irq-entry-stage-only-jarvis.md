<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1057 — IRQ entry stage-only review

**Verdict: not clear to land.** The IRQ-depth carry is coherent, but B-38 adds an unchecked GS read on fatal paths (F1), and its thread-id lookup misses an outgoing gate holder during a canary panic before the actual switch (F2). Both require fixes and regression coverage.

Reviewed `claude/irq-entry-stage-only` at exactly `b1c5a0698da3e41d40f48e2a37159e1212442161`, including scenario `d2bb51909` and code commits `9b8b8b740`, `5b3f9e4dd`, `598f32952`, `3db80dc69`. The fetched branch tip was that commit. Compared with fetched `origin/main` `a2097bb60219a5a0289aad8d22f2a79f8311baa9`, including the already-landed #268 canary. Also read the current PR #271 body and #265's switch publication at `9c6a09179`.

All source references below are repository-relative and refer to the reviewed commit, except the expressly identified #265 references.

Semantic search was unavailable; used direct source reads.

## Findings

### F1 — FAIL: the new gate query is unsafe with unknown/user GS

`kernel/src/drivers/block/virtio_blk.rs:715` checks that there are slots, then unconditionally obtains `current_thread_mark()` at line 722. That helper calls `per_cpu::current_thread_id()` at line 752. The latter uses `current_per_cpu()` (`kernel/src/arch/x86_64/per_cpu.rs:287`), which reads `gs:[24]` at line 187. Disabling interrupts does not establish kernel GS.

The new callers include ordinary sink printing (`kernel/src/log/block_sink.rs:577`) and the panic drain (`kernel/src/log/block_sink.rs:708`). B-37's careful base validation at `kernel/src/arch/x86_64/per_cpu.rs:235` does not protect either subsequent call: an unknown base makes `in_interrupt()` return false, not force staging or suppress the drain.

Concrete sequence:

1. A sink is installed, at least one virtio-blk device has claimed a table slot, `IN_FLUSH` is false, the sink locks are free, and the stage-only mask is zero.
2. An NMI interrupts a quiet ring-3 thread with its ordinary user GS base active. The exception shim does not swap GS (`kernel/src/arch/x86_64/idt.rs:84`); `nmi` calls `dump` at line 1464, which uses `serial_println!` at line 746.
3. The sink's B-37 check safely rejects the user base, then B-38's lookup executes `gs:[24]` anyway. With the ordinary zero user GS base this reads the unmapped low page and faults while reporting the NMI.

The same defect reaches the new panic-drain check after a machine check on user GS: `kernel/src/arch/x86_64/idt.rs:1201` enters the fatal path, the panic handler stages its diagnostic, then `kernel/src/panic.rs:72` calls the drain and reaches the unchecked lookup. This affects an AHCI/NVMe sink too if any virtio-blk slot exists; the sink need not itself be virtio-blk. No installed product sink means this is dormant in the stated product images, not safe in the supported sink configurations.

Required: make the gate query/callers refuse unsafe GS and avoid starting block I/O when the holder cannot be established. Cover an installed sink plus a claimed slot on the NMI and fatal panic paths. Do not merely return “no gate held” for an unknown identity.

### F2 — FAIL: next-thread publication makes the panic gate check miss the actual holder

The marker records the real submitter at `kernel/src/drivers/block/virtio_blk.rs:910`, and remains live across its completion park. However, the scheduler publishes the incoming thread id before checking the outgoing canary: `kernel/src/sched/scheduler.rs:2961` then line 2963, with the same ordering at lines 936/938, 2830/2832, 2897/2899 and 3042/3044. The actual stack switch has not happened.

Concrete sequence:

1. Thread A owns disk 0's `io_gate` and its table word contains A+1. The sink is on disk 0 and its locks are free. A's canary is damaged.
2. A's request needs to park for completion (`kernel/src/drivers/block/virtio_blk.rs:1014`). The scheduler selects B and publishes B's id at line 2961.
3. `at_switch(&prev, &s.current)` detects A's damaged canary and panics without returning (`kernel/src/sched/stack_canary.rs:43`, line 110). It moves to the emergency timer stack, but A's gate guard and marker have not been dropped.
4. The panic handler stages its lines and calls `panic_flush`. Its new gate check compares B+1 against the A+1 marker, finds no match, and drains (`kernel/src/log/block_sink.rs:708`, line 711).
5. The drain submits to disk 0 and yields forever at A's still-held gate (`kernel/src/drivers/block/virtio_blk.rs:899`). B never actually ran and cannot release it. With a different sink disk, the check similarly fails to enforce the prohibition on taking a second block gate.

This is a false negative for the executing holder, even with valid GS and fewer than 32 devices. `ParkHold` protects against kill/reap; it does not repair this identity window or unwind a fatal canary panic. The canary's pre-wrapper position is correct for detecting overflow, but B-38 must account for that position.

Required: preserve a trustworthy executing-holder answer across scheduler publication, or conservatively suppress the panic drain during this transition. Add a damaged-canary-under-gate regression. Merely carrying `irq_depth` cannot fix this thread-context park at depth 0.

## Checklist

### 1. Entry census — PASS for maskable depth accounting; fatal-path qualification F1

`kernel/src/arch/x86_64/per_cpu.rs:45` replaces exactly the old four-byte padding word with `UnsafeCell<u32>`; the offset assertion at line 195 enforces 28 and no later field moves. Initialization is zero at line 120.

`swapgs_irq_entry` swaps to kernel GS before the body and inserts one raise/lower around its single body call (`kernel/src/arch/x86_64/idt.rs:565`, lines 611/615). Its instances at lines 648–661 cover TLB shootdown, reschedule, AHCI, NVMe, virtio-blk, virtio-accel, xHCI, spurious, optional i8042, I2C-HID, HDA and the XMM test. Timer is separate: one pair in each mutually exclusive FXSAVE/XSAVE copy (`kernel/src/arch/x86_64/timer.rs:190`, line 327). No timer use of the device macro, hence no double raise.

The syscall-exit IRQ-window test explicitly uses `count=0` (`kernel/src/arch/x86_64/idt.rs:515`): its control intentionally reaches the body on user GS, so a GS write would destroy the discriminator. This is a test-only exception, not a missed product vector.

NMI and #MC use exception shims and do not change the maskable count (`kernel/src/arch/x86_64/idt.rs:291`, line 299). They halt/fatal-panic rather than resume ordinary work. That is right for a maskable-only counter, but their logging must remain GS-safe: F1 is open. The stop IPI uses the exception shim at line 304, acknowledges then parks without printing (`kernel/src/arch/x86_64/cpu_stop.rs:131`, line 170); its test holdout returns also do no logging or switching. Leaving it uncounted is correct for these paths.

### 2. Switch carry, exits, first run and idle — PASS

`carry_irq_depth!` takes the outgoing value, leaves zero, calls the switch, and restores the saved value on return (`kernel/src/sched/scheduler.rs:1289`). All raw switch calls, both FPU configurations and both release variants, are inside it (lines 1302, 1333, 1377). The exchange and restore use the running CPU's GS slot (`kernel/src/arch/x86_64/per_cpu.rs:257`, line 274). All callers switch with interrupts disabled.

Checked interleaving: A is interrupted at depth 0, enters the timer at 1 and switches out; its wrapper saves 1 on A's continuation and leaves the CPU at 0. B resumes its own wrapper and restores its own saved 0, or starts fresh on the zero slot. If A later resumes on another CPU, that CPU's outgoing wrapper also left zero; A restores 1 there, and A's timer epilogue decrements it to 0. The value is a saved local/callee-saved state, not a cached per-CPU pointer; the assembly preserves that continuation (`kernel/src/arch/x86_64/context.rs:39`, line 59, line 81 and XSAVE counterparts).

Timer and reschedule retire/forced-kill exits (`kernel/src/arch/x86_64/timer.rs:447`, line 451; `kernel/src/arch/x86_64/idt.rs:1233`, line 1239) end through scheduler exit and its release1 wrapper (`kernel/src/sched/scheduler.rs:2659`). They take away depth 1 and never restore it because their dying continuation never runs again. A discarded count on a dead stack is correct; no per-CPU depth remains stranded.

A fresh thread enters its trampoline, not another thread's restore (`kernel/src/sched/thread.rs:382`; `kernel/src/arch/x86_64/context.rs:277`), on the zero left by the outgoing wrapper. The adopted boot thread starts from zero initialization. Idle is a normal fresh thread at install (`kernel/src/sched/scheduler.rs:581`), thereafter uses the same wrapper (line 2716), and follows the same timer carry/epilogue rule if preempted while halted. No stale-count or wrap path found in the current balanced entries. Interrupt gates keep IF off; switching does not accumulate the suspended handlers' counts on the next thread.

### 3. Canary ordering — PASS for the count; B-38 composition FAIL F2

All five canary callers precede wrapper entry (`kernel/src/sched/scheduler.rs:938`, lines 2832, 2899, 2963, 3044). `in_timer()` is the first body action, after the stub raised depth, so it runs at 1 for a normal timer entry (`kernel/src/arch/x86_64/timer.rs:384`). A fatal canary report occurs before the take and retains the executing depth; the canary code is unchanged from main. The gate-holder identity used by the panic drain is a separate problem: F2.

### 4. IRQ staging and later drains — PASS with bounded-loss and retry qualifications

`on_stage_only_cpu()` checks `in_interrupt()` first and retains the old zero-mask early-boot short circuit (`kernel/src/log/block_sink.rs:751`). The new reader checks BSP GS readiness, IF and the actual base's bounds/alignment before accessing the slot (`kernel/src/arch/x86_64/per_cpu.rs:235`); the BSP publishes readiness after writing GS (line 418). Existing handler bodies run at IF=0. A future body that deliberately enables IF would need reconsideration: the reader intentionally returns false at IF=1.

`write_fmt` routes to staging before the normal writer (`kernel/src/log/block_sink.rs:531`). Staging try-locks both locks, appends without disk I/O and sets `FLUSH_PENDING` (line 769). Already accepted bytes live in the sink's shared buffer, not on the interrupt/thread stack, so return, migration or thread exit does not discard them.

This is not lossless logging: recursion is dropped and counted at line 527, contention at lines 770/777, and bytes beyond the 4 KiB capacity at line 673. A full buffer can truncate a line; serial already received its copy. Those are explicit existing bounded-drop semantics, not an unqualified “nothing is lost” guarantee.

Later drains are a normal print filling the buffer (`kernel/src/log/block_sink.rs:228`), `flush_pending` (line 791), explicit `flush` (line 828), and the panic drain subject to its guards. Existing retry callers include admission after dropping its queues (`kernel/src/ai/admission.rs:291`, line 305) and the reaper (`kernel/src/sched/scheduler.rs:3820`). There is no new periodic flusher and no drain automatically attached to IRQ return. With no later caller, a partial buffer may remain staged indefinitely; the contract is “next flush,” not an eventual-durability deadline.

### 5. Wide block-gate rule — FAIL F1/F2; ordinary tracked-holder path PASS

For a stable executing identity and a tracked device, the table protocol is sound (`kernel/src/drivers/block/virtio_blk.rs:691`). The claim precedes device publication (line 400, line 423). After acquisition the holder stores its id+1 with Release (line 735), then clears it with Release before the gate guard releases (line 742, line 910). Another submitter cannot overwrite the marker until it acquires the gate. The holder's own later Acquire scan cannot observe an older pre-store zero; migration does not change its thread id. The used-slot bound likewise precedes the published device. No competing-writer false negative found in that stable-identity interval.

The short acquire-before-mark and clear-before-unlock intervals contain no ordinary holder print. A timer interrupt there stages by its IRQ count. Fatal/NMI paths are precisely where F1/F2 require protection; “only compare with my id” alone is insufficient.

Ids come from one monotonic `AtomicU64` allocation (`kernel/src/sched/thread.rs:252`), not recycled slab addresses. Normal thread destruction therefore cannot create an ABA match, and the gate's `ParkHold` (virtio line 897) prevents killing its parked owner before the marker/gate drop. Arithmetic is deliberately wrapping at line 755: eventual 64-bit id wrap is not fail-closed and loses uniqueness; no practical reuse occurs before that. The pre-scheduler sentinel id wraps to zero and can conservatively match an empty slot, so it must not be interpreted as a proven ordinary holder identity.

**Capacity limitation:** slot 33 and later get `None`, are still registered, and never publish a marker (`kernel/src/drivers/block/virtio_blk.rs:699`, line 910; `kernel/src/drivers/block/mod.rs:809`). There is no enforced 32-device registry cap. A print under an untracked disk's gate can therefore flush to a tracked sink and recreate the second-gate inversion, or self-wait if the sink is on that untracked disk. This is expressly disclosed in CP-130 at `docs/concurrency-pitfalls.md:5183`; the ordinary-path pass is limited to the first 32 devices, not a universal rule for arbitrary device counts.

`GuardedDevice` forwards submit/flush to the underlying device (`kernel/src/drivers/block/mod.rs:599`, line 628); `PartitionDevice` adjusts LBA and forwards submit/flush (`kernel/src/drivers/block/partition.rs:152`, line 171). Neither wrapper bypasses the physical virtio device's marker, and no device-identity equality is needed for the wide scan. AHCI/NVMe have no gate at this level (`kernel/src/sync/mod.rs:37`).

The ordinary gate-holder branch stages and sets pending (`kernel/src/log/block_sink.rs:577`). `flush_pending` returns under a gate before clearing that flag, and also leaves it set on contention (line 791); it clears only while owning both sink locks at line 812, so another stager cannot race that clear. The normal panic-holder branch skips the drain at line 708 without clearing staged bytes or pending. Nothing ties accepted lines to the holder's lifetime. Retry opportunities and bounded losses are as in item 4. A fatal holder does not retry after halting; serial is its remaining record. Explicit `log::flush()` has no gate/depth check (line 828), but no current caller invokes it from a block submit; that documented exclusion must remain explicit.

### 6. Kill switches — PASS source inspection; binary measure attributed

`irq-depth-off` removes stub increments/decrements, the print reader and wrapper carry. `sink-gate-stage-off` removes the table, per-device marker and all three sink checks (`kernel/Cargo.toml:252`, line 266; corresponding cfgs in the referenced source). The padding replacement preserves layout. Test-only instruments are absent in the product build. Both-off compiles.

The PR body reports image-A `.text` of 1,639,925 bytes both on main `b0256d88c` and with both switches, and equality of all 1,945 functions after normalizing relocation offsets, crate-hash symbol components and one folded symbol name. That is the seat's measure, not an independently reproduced comparison here, and not a claim of raw ELF byte identity. Source inspection found no additional enabled product behavior with both switches off. I did not rebuild/link/disassemble that product pair.

### 7. Governance isolation and pitfall consult — PASS presence/isolation; FAIL completeness F1/F2

Read the PR body's I-14 statement and its pitfall table. The new counter/table operations acquire no governance locks, introduce no DMA and no interrupt source; the new sink branches use only sink try-locks. The carry does not change release-on-new-stack ordering. Those isolation claims hold for the ordinary paths.

The required concurrency prior-art/pitfall section is present: full CP-129 and CP-130 entries (`docs/concurrency-pitfalls.md:5104`, line 5145), with the triggering shapes, guards, controls, exclusions, date and source attribution. The PR consults CP-44, CP-2, CP-37, CP-114 and scheduler handoff pitfalls. However, its CP-44 safety discussion covers only the IRQ-depth reader, missing the gate query's GS read (F1), and its CP-130 panic-holder claim misses publication before the canary panic (F2). Update those claims with the fixes. No newly copied third-party code was identified; the Linux reference is explicitly principle-only.

### 8. Scenarios, controls and assertions — PASS intended discriminators; coverage gaps noted

| Scenario | Checked mechanism and expected control failure |
| --- | --- |
| `irq_sink_flush` | Independent test depth brackets the actual virtio interrupt body (`kernel/src/test_harness.rs:24000`), so the witness is not disabled with `irq-depth-off`. A nearly-full sink, held completion and device-vector IPI drive the completion print; the watcher observes flush/switch counters (`kernel/src/test_harness.rs:24140`). Pass requires staging, no flush/switch in IRQ and a later flush (line 24109). Off restores a flush from the completion print, whose submit can yield for the parked owner's gate; `flush_in_interrupt` is tested first. |
| `sink_gate_flush` | Rearms completion traces and fills to 80 free bytes before a same-disk read (`kernel/src/test_harness.rs:24538`). With `sink-gate-stage-off`, an inline completion's print fills the buffer, enters the sink and waits on its own held gate. The independent CPU-1 watcher reports `read_wedged_at_own_gate` after 300 ticks (line 24487). |
| `sink_gate_flush_two` | Uses disk 1 for the read and disk 0 for the sink (`kernel/src/test_harness.rs:24535`; disk provisioning `tools/xtask/src/main.rs:21120`). Off tries a second level-5 gate and lockdep rejects equality (`kernel/src/sync/switch_mutex.rs:80`). This is a lock-order failure rather than the same-disk watcher timeout. |
| `irq_depth_carry` | The boot-CPU yielder comes back via timer preemption of the spinner/scenario thread, reads its depth IF-off and tests the stage predicate (`kernel/src/test_harness.rs:24319`). It requires 50 observed resumes and zero per-CPU probes (line 24418). Carry-off leaves the outgoing timer's 1 on the CPU, so thread context observes nonzero and later entries can accumulate it: `thread_resumed_with_depth` is a real discriminator. |

The PR body reports all four passing with four CPUs and each control failing for the reasons above; these are the seat's guest results. I checked the source and separately compiled each scenario and control, not their runtime outcome.

Coverage limits: the IRQ witness is per CPU, so after a forbidden switch it does not distinguish all subsequent threads; it correctly catches the initiating flush/switch. Its IPI delay is a scheduling assumption, not a waiter-attachment handshake; pass still requires observing the actual IRQ-side staged event. The gate tests' post-flush free-space check (`kernel/src/test_harness.rs:24557`) is not a byte-for-byte on-disk preservation assertion and permits `None`; the carry test checks the routing predicate rather than emitting a real log line. None exercises F1 or F2. Add the targeted fatal-path legs before closing them.

The test syscall assertion is sound: a normal syscall entry has kernel GS and is thread context at depth 0 (`kernel/src/arch/x86_64/syscall.rs:1148`). An interrupted syscall must finish its interrupt epilogue before resuming user code and issuing another syscall. The switch assertion checks only `depth > 8` after taking the value (`kernel/src/arch/x86_64/per_cpu.rs:222`); it deliberately accepts designed timer/reschedule switches at 1 and detects large imbalance/underflow values. It is a diagnostic bound for today's IF-off bodies, not a proof of balance or a general architectural nesting limit; it need not catch a bad final decrement until a later check.

## PR #265: meaning, not textual overlap

No intrinsic conflict between `held::publish` and this carry. #265 publishes a pointer to the incoming thread's held-spin counter; releases discharge the counter remembered by the original acquisition. #271 carries the outgoing thread's interrupt nesting in its suspended continuation. They track different facts and neither can replace the other.

At #265 `9c6a09179`, `kernel/src/sched/scheduler.rs:950` checks the canary before `held::publish` at line 951; `kernel/src/sync/held_kernel.rs:188` only publishes the incoming pointer. Preserve that order and keep this PR's take/restore around the raw switch later. #265's GS-unknown lock machinery does not automatically fix #271's new direct `current_thread_id()` calls or the early current-id publication in F2. Its stage-route changes must also retain the new IRQ-stage condition when combined. I did not build or run a combined #265/#271 tree.

## Verification and disposition

Ran `git fetch origin`, the standing dispatch and relay-line reads, exact-commit/main diffs, direct source/caller inspection, PR-body reads, and `git diff --check` (clean). Ran `cargo -Zjson-target-spec check --offline --bin kernel` from `kernel/` for default, both kill switches together, and each of the four scenario features separately with and without its corresponding control: all ten passed. These were default development checks, not optimized product links or clippy.

Two initial check invocations were corrected: the first omitted the toolchain-required JSON-target option; the second enabled mutually exclusive scenarios together and hit their duplicate `SCENARIO` constants. Neither is a PR defect. The successful checks above used one scenario per build.

Did not run QEMU, the scenarios/negative controls, close-gate, product image builds, the function comparator, or the seat's smoke suite. No runtime reproduction of F1/F2 is claimed; both findings follow the concrete source paths above. No implementation or reviewed-branch changes made.

**What remains:** fix F1's unknown-GS gate lookup and F2's outgoing-holder identity during canary panic, add focused fatal-path regressions, and recheck the affected sink/control and canary legs. Retain the explicit 32-device and next-flush limits; an unconditional wide rule would additionally require refusing or covering devices beyond the table. Not clear to land at the reviewed commit.

Cleanup: removed the relay-only `.relay1057` worktree and its Cargo check output, then pruned worktrees; no build output was created outside the worker folder, and pre-existing files were left alone.

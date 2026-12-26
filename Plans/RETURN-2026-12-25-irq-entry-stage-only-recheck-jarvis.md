<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1061 — PR #271, Seat J, narrow F1/F2 re-check

**Verdict: not clear to land.** The unchecked identity lookup and the canary-panic drain are repaired, but the requested caller-path check still finds an unchecked GS read before the new query, and a non-panic NMI print can observe the incoming identity before the switch.

Reviewed `claude/irq-entry-stage-only` at exactly `9abd14ebfc4eaf35ffaebc3ae4141b084b15f83e`, range `b1c5a0698..9abd14ebf`, including fix `bb90145aba0c0f1b46c7bd41a3e5d9860b038d14`. The fetched branch tip matched. The merge's first-parent diff changes only `Plans/` documents. RETURN branch starts from fetched `origin/main` `a07040fe0d593746fc844892f30cb855cdf803a0`; only this RETURN is changed. Source references below refer to the reviewed tip.

Semantic search was unavailable; used direct source reads.

## 1. F1 — identity lookup CLOSED; caller-path GS safety remains OPEN

The fix itself is sound: `kernel/src/drivers/block/virtio_blk.rs:743` disables interrupts while obtaining the validated slot and loading its thread id. `kernel/src/arch/x86_64/per_cpu.rs:215` checks boot readiness, reads `IA32_GS_BASE`, and validates bounds and element alignment before indexing the static array. It performs no `gs:` memory access. `in_interrupt()` shares it at line 268. The remaining `current_thread_mark()` GS access is on the submitter path (virtio lines 786 and 804), or the explicitly enabled unchecked control, rather than the normal gate query.

For a claimed slot, unknown GS yields `Unknown` (virtio line 750). `write_fmt` stages on anything except `NotHeld` (`kernel/src/log/block_sink.rs:577`), and `flush_pending` returns before clearing pending (lines 833 and 842). `panic_flush` rejects unknown GS independently of the slot count (line 721). With zero slots, `gate_state` explicitly returns `NotHeld` at virtio line 736; its unknown-GS guarantee is therefore qualified by the claimed-slot premise, whereas the panic check is unconditional.

The MSR read is a privileged read executed at CPL0, including when the saved interrupted CS was ring 3. It neither dereferences user GS nor needs `swapgs`, FSGSBASE, allocation, a lock, or a scheduling operation. On the supported x86-64 platform, this architectural MSR is already used to install GS. Reading it in an NMI/fatal handler introduces no new lock wait; that does not promise recovery from arbitrary hardware corruption during #MC. The cost exceeds a single GS-relative load and can be substantially higher under virtualization; I did not measure cycles. An IF-off, non-interrupt print with a sink and claimed slot can read it twice: once in `in_interrupt`, once in `gate_state`. IF-on prints skip the first read; a counted IRQ stages before the gate query. Boot readiness false skips RDMSR entirely. The IF-off lifetime requirement is met by `gate_state` and by the relevant fatal/interrupt calls.

**Remaining unchecked path:** `write_fmt` calls `on_stage_only_cpu()` at block-sink line 531, before reaching `gate_state`. After the safe interrupt query returns false for user GS, lines 791–792 test the global `STAGE_ONLY_CPUS` mask. Any nonzero mask calls `cpu_bit()` at line 775, which calls `per_cpu::current_cpu_id()` and executes `mov ..., gs:[24]` (`kernel/src/arch/x86_64/per_cpu.rs:194`). The mask being nonzero does not establish kernel GS on this CPU. This path predates the fix, but prevents the requested whole-caller-path F1 closure.

Concrete interleaving:

1. CPU A enters a product stage-only section, for example the user-fault retirement path at `kernel/src/sched/process.rs:5741`. Its bit remains set until line 5822. Select a moment when the UART is free.
2. CPU B is running ring 3 with GS base zero. An NMI arrives before A clears its bit. No shutdown or panic has been claimed; the sink is open, `IN_FLUSH` is false, and sink locks are free.
3. The exception shim does not swap GS (`kernel/src/arch/x86_64/idt.rs:85`). `nmi` calls `dump` at line 1464, which prints normally at line 746; serial forwards to `log::write_fmt` (`kernel/src/drivers/console/serial.rs:735`).
4. `in_interrupt()` safely rejects B's GS, but the nonzero global mask takes `cpu_bit()` before the new gate query. `gs:[24]` addresses the unmapped low page at `0x18` and faults during the diagnostic.

Required for closure: make this earlier stage-only routing safe for unknown GS as well, with a regression covering a nonzero mask on another CPU. No runtime reproduction of this interleaving was run here.

`sink_gate_gs_unknown` (`kernel/src/test_harness.rs:24469`) installs a sink/claimed slot, substitutes GS=0 under IF-off, calls ordinary printing and `panic_flush`, restores GS, then requires one staged line, one skipped drain and reduced free staging space (lines 24499–24506). That is a useful discriminator for the repaired lookup. It neither establishes a nonzero stage-only mask nor exercises `flush_pending` or an actual NMI/#MC entry. The reported control fault at `cr2=0x18` is consistent with the enabled `current_thread_mark()` path; the passing and control guest outcomes are the seat's, not independently reproduced here. This test cannot close the nonzero-mask branch above.

## 2. F2 — canary-panic drain CLOSED; ordinary-print window claim OPEN

`panic_flush` now skips the drain if GS is unknown or any used holder word is nonzero (`kernel/src/log/block_sink.rs:721`). `any_io_gate_held()` scans words with Acquire without reading a thread identity (`kernel/src/drivers/block/virtio_blk.rs:770`). An outgoing holder's published marker therefore suffices even after the scheduler publishes the incoming id. In the original A-holds-gate / publish-B / damaged-A-canary sequence, the marker remains A+1, the scan returns true, and line 728 returns without entering `flush_locked`. This closes relay 1057's specific canary-panic drain failure for tracked devices. The existing 32-slot exclusion still applies.

I checked the five publication sites and their routes toward the switch: `kernel/src/sched/scheduler.rs:936`, `:2833`, `:2900`, `:2964`, `:3045`, their canary calls, process/stack preparation, queue/token bookkeeping and switch wrappers. The visible synchronous scheduler sequences contain no ordinary print; canary failure panics. That limited scan agrees with the seat. It does **not** establish that no non-panic print can execute while the published id is ahead of the running thread: IF=0 excludes maskable interrupts, not NMI.

Concrete remaining interleaving:

1. A owns the sink disk's tracked gate, marker A+1. Its stack canary is intact, IRQ depth is zero, the stage-only mask is zero, the sink locks are free and staging is almost full. A is about to park for completion in normal kernel thread context.
2. The scheduler publishes B at line 2964, but has not switched stacks. An NMI arrives immediately after the store and before `at_switch` at line 2966. GS is valid kernel GS; no panic/shutdown is active and the UART is free.
3. `nmi` performs its ordinary `dump` (`kernel/src/arch/x86_64/idt.rs:1464`). NMI does not raise the maskable IRQ count. Consequently `in_interrupt()` observes zero and ordinary `write_fmt` reaches its identity query.
4. `gate_state` reads B's published id at virtio line 745, compares against A+1 and returns `NotHeld`. The diagnostic fills the buffer, invoking `flush_locked` (`kernel/src/log/block_sink.rs:244`). It enters block I/O against the gate A still owns.
5. The submit cannot finish while A is suspended in that NMI. In this precise placement it can stop even before the gate acquire: `ParkHold::enter` (`kernel/src/drivers/block/virtio_blk.rs:950`) takes the current scheduler lock (`kernel/src/sched/scheduler.rs:2222`, `:2241`), which the interrupted park still owns. If it reached the gate acquire, that gate is still A's as well (virtio lines 952–957). The handler cannot reach its intended halt. Neither the new panic-only check nor unknown-GS staging applies.

Thus **yes, a non-panic print can run with the published id ahead of the executing thread**. This is a fatal diagnostic path, but it is ordinary printing, not `panic_flush`. The claim in `docs/concurrency-pitfalls.md:5179` needs this qualification and protection before the broad window claim passes. No runtime reproduction of this interleaving was run here.

`sink_gate_canary_panic` installs the sink, arms a real holder, damages its canary after marker publication (`kernel/src/test_harness.rs:24525`; virtio line 963), and holds completion so the holder parks (test-harness lines 24548–24560). The verdict requires the named context-switch canary panic and exactly one skipped drain (lines 24599–24619). The reported by-id control timeout is consistent with the old check draining to A's gate after B is published. These guest outcomes are the seat's; I checked their source and discriminator, not their runtime result. This scenario does not inject an NMI into an intact-canary publication window.

The direct `write_debug_exit_port` is appropriate for this verdict. The actual panic handler calls `panic_flush` before `panic_failed` (`kernel/src/panic.rs:72`–75), which invokes the verdict (`kernel/src/test_harness.rs:7576`). Therefore direct exit cannot bypass the tested drain or rescue the by-id control if that drain hangs. It does bypass `debug_exit`'s later unconditional `log::flush()` (line 48560), scenario phase update and optional timing summary. It demonstrates completion of the guarded panic path, not post-panic explicit-flush safety or disk durability. That limitation is disclosed in the source at line 24617; it does not invalidate the canary-panic discriminator.

## 3. Explicit flush after a stopped holder — PASS as a recorded limit

Agreed, for this scoped change. `kernel/src/log/block_sink.rs:858` still performs an explicit flush without the gate/unknown-GS checks and takes blocking sink locks at lines 868–870. It must not be interpreted as safe while a permanently stopped holder retains the device gate. Product code has explicit flush callers, but I found no such call on the stopped-canary-holder fatal tail: that tail uses `panic_flush` then halts, whereas the test harness's generic `debug_exit` explicitly flushes. The scenario-specific direct exit keeps that unrelated operation outside the verdict.

`docs/concurrency-pitfalls.md:5200` explicitly records both flush-inside-submit and flush-after-stopped-holder exclusions. Accepting that limit does not dispose of the ordinary NMI print above: that is an existing caller using normal logging and can trigger an implicit drain without any explicit `log::flush()`.

## 4. Control fencing and kill switches — PASS by source; text equality attributed

Both control features are refused without `neo-test` by the single `compile_error!` condition at `kernel/src/arch/x86_64/per_cpu.rs:33`–37. They do not implicitly enable `neo-test` (`kernel/Cargo.toml:267`–268). I checked the condition; I did not run negative builds.

With both `irq-depth-off` and `sink-gate-stage-off`, the new readiness static/helper/publication are cfg-elided (per-CPU lines 207, 214 and 440), as are the table/query and sink guards. New scenario instrumentation remains feature-gated. The reviewed merge adds no source changes beyond its first parent. I found no additional enabled product behavior from this fix with both switches off. Equality with main across 1,945 normalized kernel functions remains **the seat's measure**, not my own rebuild/disassembly comparison or a claim of raw ELF equality.

## Pitfall consult and verification

The required dated concurrency pitfall material is present: CP-129 and CP-130, with controls, exclusions and source attribution (`docs/concurrency-pitfalls.md:5104`, `:5145`, `:5203`). The changes are original B-38 work; the existing Linux mention is principle-only, not copied code. The revised unsafe-GS lookup and panic-drain explanations match those mechanisms. CP-130's assertion that no ordinary print runs in the publication window is incomplete because it omits asynchronous NMI printing, as above.

Ran the prescribed fetch/dispatch and queue reads, exact-commit source/diff inspection, first-parent merge-path check, relevant symbol/caller searches, and `git diff --check` on the reviewed changed code/pitfall files. Checked this RETURN for whitespace and machine-specific information before committing. Did not run QEMU, compile/link a kernel, measure RDMSR latency, re-run scenarios/controls, or reproduce the binary kill-switch comparison. No build or test runtime claims here are independent guest observations.

**What remains before landing:** protect the pre-query stage-only CPU-mask lookup on unknown GS, and protect ordinary NMI diagnostics in the publication-to-switch identity window; add targeted coverage and correct the window claim. The original lookup and canary-panic fixes can stand, but the requested full caller-path and non-panic-print checks remain open. **Not clear to land.**

Cleanup: no throwaway checkout/worktree or build output was created; nothing removed, and no cargo clean was needed.

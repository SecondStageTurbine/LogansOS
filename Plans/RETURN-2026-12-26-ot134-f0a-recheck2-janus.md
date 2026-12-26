<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1071 — OT-134 F0a narrow re-check

**Not yet clear to land: item 1 has one remaining test-exit lock wait with `serial-timing`.** The requested sink-flush and phase cuts are correct; items 2–7 close within the PM's F0a scope. F0b's inherited exclusions are not reopened here.

Reviewed PR #273, Seat Q, `claude/ot134-f0-fatal-report`, exactly `b4d081180..78ff94666`, including `9500cb6a4` and `78ff94666`. Fetched seat head was `78ff94666e2683b554a760e82ab6044612211743`. All implementation file:line references below mean that head. RETURN branch starts at fetched `origin/main` `f2cd1fd09014a9cf613e0da80907a22bc81a98a9`. Read the standing dispatch, queue 1071, relay-1069 RETURN and the current [PR body](https://github.com/SecondStageTurbine/LogansOS/pull/273).

Semantic search was unavailable; used direct source reads.

## 1. Terminal CPU flush cuts — CLOSED; remaining waiting path — OPEN

Verified `terminal_cpu_never_flushes` uses the terminal recorder, atomics and CPUID, without GS or locks (`kernel/src/log/block_sink.rs:770`, `:1013`). The cuts are:

- `flush`: `block_sink.rs:1114`, before `SINK.lock` at `:1123` and inner lock at `:1125`.
- `flush_pending`: `:1065`, before its first try-lock at `:1068`; pending work remains available to another CPU.
- `panic_flush`: `:840`, before its first bounded lock attempt at `:846`.
- `flush_locked`: `:290`, before device work; this helper already receives the locked inner state from its caller, so “before any lock” means before any further acquisition/device work, not before the caller's acquisition. Its public flush callers have their own earlier cut.
- Degradation marker: `:422`, before geometry, allocation at `:433`, and writing.
- `kernel/src/scenario/mod.rs:15`: returns before drawing at `:18` or flushing at `:19`.

The terminal NMI's tail still *calls* explicit `flush` and `flush_pending` (`kernel/src/test_harness.rs:16243`), and `debug_exit` still calls phase and explicit flush (`:50249`, `:50253`), but these return without waiting or device I/O. The product NMI prints then halts (`kernel/src/arch/x86_64/idt.rs:1536`, `:1547`); it does not resume the interrupted writer. The previously disclosed product panic bar remains a separate waiting path (`kernel/src/panic.rs:82`, `:87`), outside this F0a correction by PM ruling.

**Remaining concrete input:** build `fatal_report_nmi` (or `fatal_report_nmi_sink`) with extra feature `serial-timing`, without any negative-control feature. Its thread keeps SERIAL locked (`test_harness.rs:16137`) and sends itself an NMI (`:16162`). The handler marks terminal but deliberately does not set the fatal flag. Its non-waiting report prints PASS and calls `debug_exit` (`:16262`, `:16268`). Before either guarded phase/flush call, `debug_exit` calls `serial::timing::summary("exit")` at `:50247`. That unconditionally formats through ordinary `_print` (`kernel/src/drivers/console/serial.rs:1130`, `:1131`; both formatting branches at `:1105` and `:1120` call it). No panic is claimed and the fatal flag is false, so `_print` falls through its fatal check at `:729` and reaches the timed branch's **`SERIAL.lock()` at `:779`**, waiting on the interrupted CPU's own held lock. PASS precedes the hang; the debug-exit port is never written.

This is a source-established path, not a locally run reproduction. `serial-timing` is an ordinary feature (`kernel/Cargo.toml:246`), not an old-behaviour control. **Required correction:** skip the exit summary on a terminal CPU, or route that summary through a terminal-safe print, preserving the kill switch. Verify the held-SERIAL NMI with timing enabled reaches the exit port; seeing PASS alone is insufficient. This is the report's own test tail, not F0b's ownership/stack-bound work.

## 2. New discriminators and the held-SINK coverage gap — CLOSED

`kernel/Cargo.toml:925` and `:929` select the distinct NMI sink and held-FB scenarios. Sink setup installs a real block sink and stages four lines before recording the flush count (`test_harness.rs:16097`, `:16105`, `:16109`). The NMI tail calls phase, explicit flush and deferred flush, then compares counts (`:16236`, `:16243`, `:16247`). With `fatal-report-terminal-flushes`, the terminal predicate returns false; phase/explicit flush can drain and the mismatch emits `reason=nmi_tail_flushed` at `:16249`. The control does not manufacture a count: it increments at actual admission to `flush_locked`'s device work (`block_sink.rs:297`).

Held-FB selects the FB lock instead of SERIAL (`test_harness.rs:16136`, `:16139`). Without the cut, phase reaches `fb::dimensions` under the held lock (`kernel/src/scenario/phase_indicator.rs:19`); with it, phase returns. The runner requires an NMI line before PASS for both new names (`tools/xtask/src/main.rs:24781`). Seat Q reports the sink control fails with before=0/after=1 and the FB control times out at the indicator. Those are the seat's runtime results; source supports their stated discrimination.

The held-SINK NMI tail is **not exercised**. That is acceptable for this narrow fix: the unconditional terminal return at `block_sink.rs:1114` precedes both waiting sink locks regardless of their state, and the sink control witnesses that the cut prevents draining. This is source coverage of that branch, not a claim of a held-SINK runtime witness. It does not cover item 1's independent timing-summary call.

## 3. Inherited UART limits and F0b assignment — CLOSED

CP-125 explicitly documents both cases at `docs/concurrency-pitfalls.md:5130`: framebuffer builds have no serial-B0 gate; a claim can arrive after the gate's load. Source agrees (`kernel/build.rs:50`; `serial.rs:608`, `:166`, `:572`). The PR body's What, relay-1069 answers and CP-125 table now expressly deny exclusion and assign both to F0b. The earlier gate-fix explanation is qualified by build and load ordering. No universal exclusion is being certified. The PM has ruled these out of this PR's F0a obligations.

## 4. NMI prefix and corrected ordering — CLOSED

`idt.rs:1504` marks unknown GS, `:1508` invokes shutdown parking, and `:1519` marks terminal before printing. The new comment at `:1512` and PR body state this order and why it remains: shutdown NMI recipients that missed STOP IPI must not consume terminal slots and suppress the stopping CPU's flush.

The product prefix prints nothing and starts no block I/O: `kernel/src/sync/held_kernel.rs:212` is an atomic increment; `kernel/src/arch/x86_64/cpu_stop.rs:151` checks atomics and identifies the CPU through LAPIC state (`kernel/src/arch/x86_64/apic.rs:252`), then returns or atomically records parking and halts (`cpu_stop.rs:170`). Test-only deliberate wedged/heap-held hooks at `:155` and `:160` remain separate controls; this is not a claim that those hooks never acquire a lock.

## 5. Eight-slot overflow and what is lost — CLOSED, consequence stated

The table has eight slots (`block_sink.rs:978`), counts every entry without deduplication (`:1006`), and treats **more than eight** entries as terminal on every CPU (`:1018`). Exactly eight fills the table; the ninth activates the global fallback. The new flush predicate inherits that fallback, so all CPUs cease starting log flushes, not just the recorded eight.

This is reachable in product fault handling: the supported CPU ceiling is 64 (`kernel/src/arch/x86_64/per_cpu.rs:15`); eight distinct unexpected terminal NMIs fill the table and a ninth overflows it while surviving CPUs can remain. Fatal helpers also consume entries (`idt.rs:851`, `:1200`), although their machine-fatal flag already suppresses flushes. Normal shutdown's parked NMI recipients do not enter the recorder. Thus no ordinary healthy/shutdown path found fills it, but it is not test-only or structurally unreachable.

On overflow, surviving CPUs lose future durable log draining, including explicit/deferred/panic drains and degradation markers. Staging is finite, so further bytes can be dropped (`block_sink.rs:711`, `:714`); previously persisted logs remain. UART/screen output is not disabled by this predicate. This is conservative loss of logging after repeated terminal faults, not a promise that the machine remains serviceable or that already-admitted peer I/O is cancelled.

## 6. `9500cb6a4` and `pipe_stdio` — CLOSED by source, CI diagnosis unproven

The dispatch/seat report gives four failures of four at `b4d081180` and a passing main run. I did not reproduce those CI runs or inspect the missing full failure transcript. They do not by themselves prove the proposed interleaving.

The source supports the narrow non-regression claim: the reaper's kernel message at `kernel/src/sched/process.rs:2973` still uses ordinary serial logging. This PR adds a fatal-flag check in test `_print` (`serial.rs:729`); no fatal trap/canary setter runs on the normal pipe scenario path, so it remains false. The same IF-off UART section, SERIAL acquisition and synchronous formatting remain (`:747`, `:755`, `:758`). No UART queue, flush timing policy or serialization change is introduced on this path. The terminal route has only the NMI caller; this scenario sends no NMI. Added loads can affect instruction timing; source cannot promise identical wall-clock scheduling or explain the four failures.

`9500cb6a4` changes only the user test. `say` is one `sys_write` (`userland/neo-init/src/pipe_stdio_test.rs:26`); the kill line now builds the same labels, booleans, signed decimal and newline before calling it once (`:230`–`:242`). The decimal helper preserves zero, negative and minimum-i64 formatting (`:90`, compared with `:108`). The boolean assertion is unchanged (`:243`), as is the runner's required line (`tools/xtask/src/main.rs:25713`). Console syscall delivery remains `kernel/src/arch/x86_64/syscall.rs:7541`–`:7553`. Sending the line together removes the gaps between its former eleven syscalls; it does not weaken the checked outcome.

## 7. Kill switch — CLOSED by source

`fatal-report-flushes` remains at `kernel/Cargo.toml:889`. It compiles out the fatal flag/checks and all new terminal flush cuts, restores phase drawing/flush (`scenario/mod.rs:14`), selects NMI `dump` (`idt.rs:1527`), maps fatal prints back to ordinary serial prints (`serial.rs:1246`), and restores the waiting final console takeover (`kernel/src/drivers/fb/progress.rs:180`). Independent #271 protections remain unless their own controls are selected. Restoring previous behaviour means pre-F0a with merged #271, not undoing #271. Seat Q reports `.text`, `.rodata` and `.got` equality against `bad991cba` plus the feature declaration; I did not perform an object comparison. The timing-summary hole above also exists with the switch; it does not invalidate restoration.

## Prior art, validation and disposition

Required pitfall and prior-art sections are present: the PR has its concurrency table, governance-lock isolation and no-borrowed-code statement; CP-125 records the inherited races and CP-130 records the terminal-flush rule and coverage gap (`docs/concurrency-pitfalls.md:5316`). The new predicates add no governance lock or borrowed implementation. Their sink/indicator claims match source; the broad claim that the report's own calls never wait still needs item 1's timing-summary correction.

Ran fetch, revision/history/diff/source checks, the semantic-search health probe, a public PR API read, and whitespace checks. No build, QEMU, host suite, clippy, ELF comparison or close-gate run was performed. The PR's 38 scenario passes, ten intended control failures and binary comparisons are Seat Q's results, not mine. Only this RETURN is changed.

**Must change before F0a clearance:** make the terminal NMI's `debug_exit` timing summary non-waiting and verify actual exit with `serial-timing` enabled. No additional F0b work is demanded by this re-check.

Cleanup: no throwaway checkout/worktree, temporary file or build output was created; nothing required removal.

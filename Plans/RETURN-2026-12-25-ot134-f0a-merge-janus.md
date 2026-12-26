<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1069 — OT-134 F0a after #271

**FAIL the requested checklist: items 1, 3 and 4 remain open.** The NMI
line itself now stages correctly without setting the machine-fatal flag,
but the NMI test tail can explicitly flush on that CPU. The panic gate
preserves the serial-B0 already-claimed case, not the stronger universal
exclusion asked here. The terminal mark is not the NMI's first statement.
Items 2, 5, 6 and 7 pass with the precise qualifications below; item 8's
coverage accounting is supplied. This does not clear F0b or any dependent rung.

Reviewed PR #273, Seat Q, `claude/ot134-f0-fatal-report`, the requested
range `3b81f3f8e..b4d081180`, including merge `5f2d197b8`, and read the
resulting code at **`b4d081180a5f0efd5c7e63e4c8e9901b8edd3312`**. The
fetched seat branch and the PR API both named that head. All source
references below mean that commit. The RETURN branch
`codex/ot134-f0a-merge-janus` starts at fetched `origin/main`,
`a2aefdd8eddf7d26f0c320c534ac751123b2a582`, and changes only this file.
Read the standing dispatch, queue line 1069, relay-1065 RETURN, merge and
post-merge diffs, and the current [PR body](https://github.com/SecondStageTurbine/LogansOS/pull/273).

Semantic search was unavailable; used direct source reads.

## 1. Terminal NMI: no block I/O on every path to halt — FAIL

**The product reporting path passes.** `kernel/src/arch/x86_64/idt.rs:1513`
marks the CPU, `:1530` calls `print_terminal`, and `:1541` halts. There is
no NMI fatal-flag setter. The preceding unknown-GS mark is an atomic
increment (`kernel/src/sync/held_kernel.rs:212`); the ordinary shutdown
hook either returns or quietly parks (`kernel/src/arch/x86_64/cpu_stop.rs:151`,
`:170`). Neither ordinary product path starts block I/O.

For the line, `kernel/src/drivers/console/serial.rs:613` calls ordinary
`log::write_fmt`; `kernel/src/log/block_sink.rs:556` selects the staged
route. `on_stage_only_cpu` checks the terminal table at `:899` before the
thread-identity gate query can be used. The table records a CPUID-derived
APIC identity (`:953`); overflow conservatively stages all CPUs (`:966`).
`write_fmt_staged` only tries the two locks (`:978`, `:989`), copies or
drops through `StageOnly` (`:696`), and publishes pending work (`:995`).
No resumed interrupted operation follows the halt.

**Counterexample to the all-paths/test-kernels claim:** enable
`neo-test-fatal-report-nmi` and `neo-test-bare-metal-mode`, with a valid
preprovisioned sink disk. The latter installs the sink before the scenario
(`kernel/src/test_harness.rs:2747`, `:2791`). The NMI scenario holds
SERIAL, arms the test and sends itself an NMI (`:16118`, `:16125`, `:16145`).
The line stages, then `idt.rs:1535` calls `fatal_report_printed`. Its
`test_harness.rs:16219` calls `scenario::phase(Pass)`. Since the NMI no
longer sets the flag, `kernel/src/scenario/mod.rs:13` does not return;
`:17` calls `log::flush`. `block_sink.rs:1049` also sees false, takes
waiting sink locks at `:1058` and `:1060`, and calls `flush_locked` at
`:1061`. That function has a fatal-flag check (`:283`), **no terminal-CPU
check**, and starts payload I/O at `:312`. The staged NMI bytes supply
work even if the sink had been empty. `debug_exit` repeats the explicit
flush at `test_harness.rs:50211` if reached.

Thus the terminal mark protects ordinary logging, not explicit flushes.
The default NMI scenario's lack of a sink can conceal this regression
from removing the fatal flag. A held SINK or FB also turns this tail into
a waiting path (`scenario/phase_indicator.rs:19` → `drivers/fb/mod.rs:338`).
These are source counterexamples, not locally executed reproductions.

## 2. NMI line stages; a peer can drain; no SERIAL/block-gate wait in print_terminal — PASS

Checked the **line call**, distinct from item 1's later test exit.
`kernel/src/drivers/console/serial.rs:607` gates serial-B0 builds, calls
the screen/UART half at `:612`, then ordinary logging at `:613`.
`print_unlocked` uses the console's try route (`:563`;
`kernel/src/drivers/fb/progress.rs:267`, `kernel/src/drivers/fb/mod.rs:245`).
Serial B0 uses `SERIAL.try_lock()` then a raw UART handle (`serial.rs:241`,
`:249`); the framebuffer build uses the corresponding try/fallback
(`:576`, `:586`). The waiting branch at `:574` is only the explicit
`neo-test-fb-panic-holding-serial-control` (`:640`). UART transmitter
polling remains; this is a lock-wait property, not a UART-time bound.
`serial-panic-blocking` is a separate explicit control that selects the
ordinary `_print` fallback (`:616`, `kernel/build.rs:54`).

The marked CPU reaches `write_fmt_staged` before `virtio_blk::gate_state`
(`block_sink.rs:556` versus `:602`), so this line never acquires a block
gate. Contention, recursion, a full buffer or a degraded sink may drop
bytes; staging does not promise a complete durable line (`:552`, `:978`,
`:989`, `:699`, `:702`).

A concrete permitted drain: CPU B stages while CPU A has valid kernel GS,
holds no block gate and the sink remains live; B halts. A calls
`flush_pending`, sees `FLUSH_PENDING`, gets both try-locks, passes the
identity gate check and flushes (`block_sink.rs:1003`, `:1017`, `:1027`).
No global fatal flag was set by B. The unknown-GS lock-accounting mark
does not poison A's `kernel_gs_slot`: that helper checks the actual GS
base against the per-CPU array (`kernel/src/arch/x86_64/per_cpu.rs:226`).
Drain availability is conditional: B might have interrupted a sink-lock
or device-gate holder and retained that lock forever. F0a promises no
peer progress in that case. Bytes actually admitted to staging can be
drained by another CPU; retention of the entire frame is not established.

## 3. Panic owner exclusion with no window for both to print — FAIL as stated

**The relay-1065 serial-B0 sequence still passes:** A has already won
`panic_claim` (`kernel/src/drivers/console/serial.rs:127`), then B takes
an NMI. `print_terminal` calls `gate` at `:609`; the acquire load at
`:166` sees A and B halts at `:178`, before any byte or lock attempt.
This preserves the specific `panic_serial_wedged_other` ordering.

Two limitations prevent the stronger requested pass:

- **Framebuffer build, claim already held:** `kernel/build.rs:54` makes
  `serial_b0` false with `fb-progress-console`. A owns the screen panic
  claim (`kernel/src/drivers/fb/progress.rs:146`) and is printing. B takes
  an NMI. The gate at `serial.rs:609` is compiled out. The screen half
  returns on another owner (`progress.rs:264`), but does not halt B;
  `serial.rs:572` then still writes UART through its try/raw fallback.
  If A holds SERIAL, B uses the raw handle at `:589` while A is writing.
  Both can print even with A's claim established before B's entry.
- **Serial-B0 claim after the gate load:** B reads `NO_PANIC` at
  `serial.rs:166` and returns from `gate`. A then wins the claim at
  `:129`. B continues through `:612` with no second ownership check.
  If B takes SERIAL at `:241`, A's owner write fails its try-lock and
  writes raw (`:249`); their UART output can overlap. Disabling local
  interrupts in the UART helper does not stop A's remote claim.

These are inherited admission limits, not newly introduced by `b4d081180`:
the previous `print_fatal` also had a serial-B0-only entry check. They
must nevertheless be reported against this relay's stronger requirement.
The PR's CP-125 disclosure of interleaving does not prove exclusion.

## 4. Three terminal marks first, then flag without intervening output/lock — FAIL literally

| Entry | Checked ordering |
|---|---|
| Shared fatal helper | PASS: first statement is `enter_terminal_trap` at `kernel/src/arch/x86_64/idt.rs:851`; next statement is the fatal setter at `:857`. Unknown-GS marking, test hook and panic follow at `:861`, `:864`, `:875`. |
| Inference-guard double-fault leg | PASS for the selected `if let Some(hit)` branch: first statement `:1200`, next fatal setter `:1204`, then panic/print at `:1206`/`:1214`. Earlier handler GS marking and guard classification precede selection of this leg. |
| Terminal NMI | FAIL the first-statement requirement: `enter_unknown_gs` at `:1504` and, with `power-stop-cpus`, `park_from_nmi` at `:1508` precede the mark at `:1513`. There is intentionally no NMI fatal setter. |

Concrete input: any normal NMI executes the atomic unknown-GS mark first.
With `power-stop-cpus` and an active shutdown on another CPU, the same
handler can enter `cpu_stop.rs:165` and park forever before the terminal
mark runs. This establishes an ordering discrepancy, **not** product
block I/O in that prefix. The reporting product path still marks before
printing. The shutdown test hook can additionally acquire SERIAL before
that mark (`cpu_stop.rs:155` → `:203`); it is a deliberate wedged control.

Where the flag remains, there is no intervening output or lock acquisition:
the terminal recorder uses atomics and CPUID (`block_sink.rs:953`), and
the fatal setter is a release store (`:731`). The merge preserves this
substantive before-output ordering; its PR statement that all three
terminal marks are literally first is too broad for the NMI.

## 5. Remaining machine-fatal entries shut the sink before printing — PASS in relay-1065's scope

The exhaustive setter search finds the shared fatal helper (`idt.rs:857`),
inference-guard double fault (`:1204`), and canary reporter
(`kernel/src/sched/stack_canary.rs:164`). All set before panic or print;
the canary's preceding metadata extraction (`:156`) does neither. Other
machine-fatal trap routes converge on the helper, including ordinary
double fault (`idt.rs:1227`) and machine check (`:1243`).

The flag is machine-wide, not per CPU: release store at
`kernel/src/log/block_sink.rs:731`, acquire load at `:744`. Checked the
cuts before device work: `flush_locked` at `:283`, degradation marker at
`:413` (before geometry, DMA allocation and write), `panic_flush` at
`:768` (before sink tries), and explicit `flush` at `:1049` (before
waiting locks). Ordinary writes that fill staging and deferred drains
converge on `flush_locked`; the marker continuations also hit its own
cut. Every CPU entering those cuts after observing true is prevented
from writing. The fatal reporter cannot return to its interrupted writer.

As in relay 1065, **this is not a global in-flight-I/O fence**: a peer
already past `flush_locked`'s check can still perform payload/header/device
flush work (`:312`, `:316`, `:319`), and a marker already past its check
can still write (`:441`). No stronger guarantee was cleared here.

## 6. Canary early-return drain witness and product isolation — PASS by source

`kernel/src/log/block_sink.rs:773` compiles the added witness only with
one of the two scenario features, and with neither `sink-gate-stage-off`
nor `sink-gate-panic-by-id`. Both scenario features imply `neo-test`
(`kernel/Cargo.toml:1279`, `:1286`). The predicate at `block_sink.rs:781`
is exactly the existing B-38 drain prohibition at `:816`: no nameable
kernel GS **or** any recorded virtio-blk gate held. It does not manufacture
B-38's witness solely because F0a skipped more broadly. With valid kernel
GS and all holder words zero, the early return still counts F0a's skip
but gives no B-38 witness. The test control by published identity does
not get the new witness either.

`kernel_gs_slot` validates the base without `gs:` (`per_cpu.rs:226`),
`any_io_gate_held` scans atomics (`virtio_blk.rs:770`), and the witness
increments an atomic (`test_harness.rs:25398`). This preserves the
canary/publication-window case without a new lock or I/O attempt.
The entire added block is absent from product compilation, so it adds
no product executable statements. This is about the **witness hunk**;
the NMI change is intentionally product code. I did not independently
compare product objects; byte equality is unmeasured here, not a failure
inferred from uncertainty.

## 7. fatal-report-flushes restores previous behaviour — PASS by source

`kernel/Cargo.toml:889` retains the switch. With it, the fatal setters,
flag and all four cuts above are absent. NMI uses old `dump` at
`idt.rs:1525` → `:749` instead of `print_terminal`; both new special
serial entry points are compiled out (`serial.rs:606`, `:624`). The
factored `print_panicking` still performs screen/UART followed by panic
staging (`:554`), while the old waiting final takeover is selected at
`kernel/src/drivers/fb/progress.rs:180`. Scenario phase drawing/flush is
restored (`kernel/src/scenario/mod.rs:12`).

#271's independent protections remain enabled unless its own switches are
selected; restoring pre-F0a behaviour means retaining merged #271, not
undoing that PR. Serial B0's own NMI-window negative control independently
keeps `dump` (`idt.rs:1523`). Seat Q reports kill-switch `.text`, `.rodata`
and `.got` equality against `main` `bad991cba` and only line-location words
differing in `.data`. That is the seat's measurement, not mine.

## 8. What the listed scenarios do not cover — PASS: gaps identified

| Listed evidence | What it establishes; changed-NMI omissions |
|---|---|
| `fatal_report_nmi` | Holds SERIAL and sends a self-NMI (`test_harness.rs:16119`, `:16145`); the host requires one UART NMI trap line before PASS (`tools/xtask/src/main.rs:24759`). Its setup only installs a disk sink under `neo-test-fatal-report-no-flush` (`test_harness.rs:16075`), which the NMI feature does not imply (`kernel/Cargo.toml:909`). The ordinary scenario therefore does not witness the explicit-flush tail with an installed sink, nor an NMI while holding SINK, FB or a block gate. |
| `sink_gate_nmi_stage` | Installs a sink, leaves roughly 40 bytes free, sends CPU 1 an NMI, observes staging/no flush, and asks CPU 0 to drain (`test_harness.rs:25337`, `:25352`, `:25358`, `:25379`, `:25382`). Its stage witness precedes the inner lock/copy (`block_sink.rs:985`); it checks free capacity after draining (`test_harness.rs:25383`), not disk readback of the complete frame. StageOnly drops the suffix when full. It has no `fatal_report_printed` tail, no controlled scheduler-publication landing point, no deliberately held SERIAL/SINK/device gate and no competing panic claim. |
| `panic_serial_nmi_window`, `panic_serial_wedged_other`, remaining serial-panic family | The window leg targets the **owner** just after its claim (`test_harness.rs:25769`; `panic.rs:55`); the wedged-peer leg exercises an already-established serial claim. Neither forces a claim between `print_terminal`'s gate load and first UART write, nor exercises framebuffer-build non-owner NMI routing. |
| `sink_gate_gs_unknown`, `sink_gate_gs_mask`, `sink_gate_canary_panic`, same/two-disk gate tests | Cover their GS, mask, stopped-canary-holder and ordinary print cases (registered at `tools/xtask/src/main.rs:8132`, `:8141`, `:8159`, `:8169`, `:8178`). They do not inject a real NMI at each swapgs or outgoing/incoming-thread publication boundary, prove peer progress when the NMI retains a lock, or exercise terminal-table overflow. |
| `fatal_report_holding_fb`, `fatal_report_holding_sink`, other #UD and product-order tests | Exercise machine-fatal entries that **still set the flag** (`test_harness.rs:16121`, `:16123`). They do not protect the newly flag-free NMI's phase/exit tail. |

The NMI test explicitly does not measure its IST report by the filled
thread-stack scan (`test_harness.rs:16208`). None of these scenarios
establishes a static stack bound, a complete durable second-fatal record,
or an instantaneous machine-wide I/O fence. F0b remains separately gated.

## Prior-art/pitfall requirement and execution provenance

**Required section present.** The PR body contains concurrency-pitfall,
governance-isolation and no-borrowed-code prior-art sections. The merged
CP-130 entry is dated 2026-12-25 (`docs/concurrency-pitfalls.md:168`), with
the rule, GS-safe gate lookup, terminal recorder, witnesses, controls and
explicit-flush exclusion at `:5252`, `:5287`, `:5311`, `:5329`. No external
implementation is incorporated by these three changed files. Its narrow
ordinary-print staging claim agrees with source; the PR's wider test-tail
and first-statement claims require the corrections in items 1 and 4.
CP-125's stated interleaving limit also matters to item 3. No missing
prior-art section is asserted as a separate failure.

Ran Git fetch/revision/history/diff/source checks, a semantic-search health
probe, a read of the public PR API, and `git diff --check` on the reviewed
source range and this RETURN. No kernel/host build, QEMU scenario, host
test suite, clippy, ELF/object equality comparison or close gate was run.
The PR body reports post-merge passes for five fatal scenarios, the serial
family and seven #271 scenarios, their controls and further regressions;
these are **Seat Q's results**, not reproduced runtime evidence. Failures
above are explicit source paths/interleavings; a green reported scenario
does not exercise an input it never sets up. Only this RETURN is changed.

Cleanup: no throwaway checkout/worktree, temporary file or build output was created; nothing required removal.

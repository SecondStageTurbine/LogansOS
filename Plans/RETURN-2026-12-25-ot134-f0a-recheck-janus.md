<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1065 — OT-134 F0a re-check

**Clear to land as F0a.** The relay-1059 blockers that remain are expressly
outside the PM's F0a contract. No open finding within that contract was found.
F0a clears no dependent rung and establishes no stack bound.

Reviewed `claude/ot134-f0-fatal-report`, PR #273, exactly
`b80539a9f3d725e30294c578864bab2980736230..3b81f3f8ea5a7da21a96908b9092ff67177e63ae`:
the fixes `0b27e07c3`, main merge `927b791d0`, panic-gate fix `373f762e1`,
and main merge/resolution `3b81f3f8e`. The fetched branch head matched the
named head. RETURN branch starts at fetched `origin/main`
`67aef29bf9cb440428e7c1d5eae63745aa2140a7`.

Read the standing dispatch, queue line 1065, relay-1059 RETURN and PM ruling
first. The controlling design is
`Plans/NOTE-2026-12-25-ot134-interrupt-stack.md` at `10dce2249`, section 20:
`:1174` defines F0a; `:1186` lists its exceptions; `:1204` defines F0b;
`:1223` and `:1229` keep dependent rungs behind F0b. Also read the current
[PR body](https://github.com/SecondStageTurbine/LogansOS/pull/273) through
the GitHub API. All implementation references below are repository-relative
and mean **`3b81f3f8e`**, including unchanged callees. Design-note references
mean **`10dce2249`**.

Semantic search was unavailable; used direct source reads.

## 1. Fatal entries and the ordinary-panic exception — CLOSED

Checked the fatal routes rather than treating every terminal test or
process kill as a fatal report:

| Entry | Enforcing source and result |
|---|---|
| Kernel #DE, #DB, #OF, #BR, #UD, #NM, #NP, #SS, #GP, #MF, #AC, #XF | Entries at `kernel/src/arch/x86_64/idt.rs:880`, `:885`, `:918`, `:923`, `:928`, `:933`, `:955`, `:960`, `:965`, `:1108`, `:1113`, `:1118` reach the shared helper, directly or through `fatal`/`fatal_err`. Its fatal store is at `:818`, before its print or panic. The CPL-0 containment selector at `:725` does not enter the process-kill machinery. |
| #TS, unrecoverable kernel #PF, ordinary #DF, #MC | `idt.rs:942`, `:1096`, `:1185`, `:1201` reach that same setter. Registered returning user-copy fixups and ring-3 process containment are separate routes. |
| Inference-guard #DF | `idt.rs:1162` now sets the flag before either panic (`:1164`) or fatal print (`:1172`) and its test verdict. Earlier guard classification reads an atomic region and does scalar work (`kernel/src/mm/inference_stack.rs:159`); it is not a diagnostic or a lock acquisition. |
| Terminal reporting NMI | `idt.rs:1477` sets the flag before the fatal print at `:1478` and test hook at `:1481`. The shutdown park at `:1462` intentionally emits no report; explicit old-behaviour controls are discussed in item 7. |
| Canary at switch, timer, or early fallback | `kernel/src/sched/stack_canary.rs:43`, `:63`, `:119` converge on `report`; `:164` marks before the panic at `:166`. Earlier extraction reconstructs valid static metadata without printing, taking a lock, allocating or scheduling. An already-held scheduler lock belongs to the interrupted operation. |
| Shared-helper test interception | `idt.rs:825` is now after both the fatal store and unknown-GS mark. `kernel/src/test_harness.rs:15937` can print and exit, but now does so in fatal mode. |

No remaining unmarked **F0a fatal-report entry** was found. This does not
assert that the setter is literally the first hardware-entry instruction:
GS marking, classification and existing expected-fault test hooks precede
some reports. Expected-fault interception (`idt.rs:1075`, `:1143`) and the
returning breakpoint (`:906`) are not reclassified as fatal reports by F0a.

**Agreed: the ordinary panic exception is stated, not hidden.**
`kernel/src/panic.rs:28` does not set the fatal flag and still calls
`log::panic_flush` at `:72`; `kernel/src/log/block_sink.rs:725` skips that
attempt only when marked. Its lock acquisitions are bounded tries at
`:733` and `:739`. The PR body's item-1 answer and How section explicitly
preserve ordinary panic flushing, as does note `:1197`. This is one flush
attempt with bounded lock acquisition, not a bound on device completion.
Later interrupt-context halts must call the setter themselves.

## 2. Panic gate added by `373f762e1` — CLOSED

`kernel/src/drivers/console/serial.rs:599` calls `gate(Entry::Print)` at
`:604` before `print_panicking`. The gate at `:165` loads `PANIC_CPU`,
compares a CPUID-derived identity and either returns or halts at `:178`.
It acquires no lock and does not wait for the owner to finish.

Checked the relevant sequence: CPU A wins `panic_claim` (`:127`) and emits
its report through the owner route. CPU B holds `SERIAL` and receives an
NMI. B marks fatal, reaches `print_fatal`, sees A's claim and halts before
its first UART byte. A's attempt at `SERIAL.try_lock()` fails and its raw
handle still writes (`:238`, `:249`). B retains its old lock, but A does
not await its release. The gate therefore restores the existing owner
policy without losing A's report. B's report is deliberately lost, the
stated second-reporter limitation, not a lock wait.

With no claim, or when called on the owner, the gate permits output.
Test `_print`'s fatal branch now calls this same function (`:703`), so it
cannot bypass the policy. `panic_serial_wedged_other` still requires the
remote gate-halt witness (`kernel/src/test_harness.rs:24911`).

## 3. Degradation marker and block-I/O cuts — CLOSED for F0a

`kernel/src/log/block_sink.rs:399` now checks the flag before geometry,
DMA allocation (`:410`) or marker write (`:427`). This covers the marker
continuations from `append` (`:252`), `flush_pending` (`:827`) and `flush`
(`:865`). The other runtime cuts remain: `flush_locked` at `:269` drops
staging and returns; `panic_flush` at `:726` returns before its tries;
`flush` at `:846` returns before either waiting sink lock. Panic output
uses `write_fmt_panicking` (`:628`) and `StageOnly` (`:654`), which never
flush, even when staging fills.

The reporting CPU stores true at `:689` before entering these readers
(`:702`), and its terminal report never resumes an interrupted pre-store
writer. Thus its report starts no block I/O. This is not an instantaneous
global I/O fence: a peer that read false before the store can still write
a payload, header, marker or device flush afterwards. That relay-1059
counterexample remains real and is now expressly outside F0a (PR What and
item-2 answer; note `:1191`). A peer entering the marker helper after
observing true returns without allocating or writing.

## 4. Report tail and test exit — CLOSED, with the stated bar exception

The takeover's final `CONSOLE.lock()` has been replaced by at most
`LOCK_WAIT_SPINS` tries (`kernel/src/drivers/fb/progress.rs:95`, `:171`).
Its earlier lock polling is also finite (`:154`). If a peer acquires
CONSOLE after the force-unlock check and then stops, the reporter exhausts
the final tries and continues; it no longer waits indefinitely there.
Ordinary mirror output uses `CONSOLE.try_lock()` (`:267`) and
`FB.try_lock()` (`kernel/src/drivers/fb/mod.rs:245`). UART fallback and
bounded sink staging likewise require no lock holder to make progress.

`kernel/src/scenario/mod.rs:13` now returns before phase drawing and its
flush. This covers both `fatal_report_printed`'s pre-verdict phase call
(`kernel/src/test_harness.rs:16117`) and the phase calls in `debug_exit`
(`:49205`). The latter's separate `log::flush` (`:49210`) hits the cut
above. Test kernels therefore draw no phase indicator after their local
fatal setter and do not wait on FB or SINK in this tail. The remaining
product bar is explicitly excluded, as item 6 describes.

## 5. Shared-helper merge resolution — CLOSED

Inspected the combined merge diff and resulting body:
`kernel/src/arch/x86_64/idt.rs:818` stores the fatal flag, then `:822`
calls `enter_unknown_gs`, then the test hook/printing/panic can run.
The setter is only a global release store
(`kernel/src/log/block_sink.rs:688`); `enter_unknown_gs` is only a global
atomic increment (`kernel/src/sync/held_kernel.rs:212`). Neither reads GS,
prints, acquires a lock, allocates or schedules.

The kept order is sound. Reversing these two operations would also be
sound for the reporting CPU's F0a property, provided both still precede
the hook and output: neither operation needs the other's state. There is
no intervening GS-dependent lock acquisition. The implemented order also
preserves the stated fatal-setter-first contract. A peer observing the
first publication before the second is not evidence of an unsafe local
GS read by this reporting CPU; F0a makes no peer-quiescence guarantee.

## 6. Two expressly retained limits — CLOSED as accurate disclosures

Both appear in the PR body's What and relay-1059 answers and in note 20.1:

- **Second CPU's fatal report is lost** (note `:1193`). A claims the panic;
  B faults and enters `panic!`; B loses the screen takeover or serial
  claim and halts before printing (`kernel/src/panic.rs:36`, `:50`).
  A terminal NMI's explicit fatal print on B now halts at the gate too.
  Print-first tests without a panic claim can instead interleave reports;
  they do not establish a retained second-fatal record.
- **Product panic bar can wait on FB** (note `:1195`). A finishes the
  takeover's last FB unlock check; B, already admitted to a draw before
  the panic claim, takes FB afterwards and then stops permanently while
  holding it. A reaches `fb::dimensions` (`kernel/src/panic.rs:82` →
  `kernel/src/drivers/fb/mod.rs:338`) or a later bar draw (`panic.rs:87`)
  and waits. The bounded CONSOLE try does not remove this separate FB
  acquisition. This is the disclosed exception to the headline claim,
  not a proof that the entire product panic tail is non-waiting.

Neither is silently certified by this F0a clearance.

## 7. Evidence, scenarios and preserved NMI control — CLOSED

The runner invokes `check_fatal_report_transcript` for every
`fatal_report_*` scenario (`tools/xtask/src/main.rs:25036`). It slices the
transcript strictly before PASS (`:24637`) and requires:

| Scenarios | Evidence before PASS |
|---|---|
| `fatal_report_holding_serial`, `fatal_report_holding_fb` | Exactly two INVALID_OPCODE trap lines (`:24644`). |
| `fatal_report_nmi` | Exactly one NMI trap line (`:24650`). |
| `fatal_report_no_flush`, `fatal_report_holding_sink` | Exactly one panic banner and one fatal INVALID_OPCODE message (`:24655`). |

Read the host test at `:34207`: valid transcripts pass; missing/late trap
lines, a missing verdict, duplicated panic output and missing panic text
are rejected. The host check now supplies evidence beyond the guest's
assertion that its print calls returned. Skipping disk flush does not
introduce an asynchronous serial queue or let PASS overtake those calls.

The added scenarios are registered and not ignored (`:9578`, `:9587`);
their feature dependencies are at `kernel/Cargo.toml:879` and `:884`.
The NMI case holds SERIAL, arms the witness, sends itself an NMI and
requires the handler to reach the verdict (`kernel/src/test_harness.rs:16018`,
`:16023`, `:16043`; `idt.rs:1481`). With `fatal-report-flushes`, `dump`
uses the old waiting print and times out on the interrupted SERIAL holder.
The FB case holds FB instead, takes #UD, prints both trap lines and reaches
the verdict. Its same-feature control reaches phase drawing with FB held
and times out before PASS (`test_harness.rs:16020`, `:16117`). These are
the intended discriminators, not changed timeouts or ignored failures.

The old NMI print under `neo-test-serial-b0-nmi-window-control`
(`idt.rs:1467`) is **not a weakening**. That explicit negative control
must retain ordinary `dump`: its late panic-routing flag leaves it
waiting on its own SERIAL holder (`serial.rs:170`;
`kernel/src/panic.rs:57`). Letting F0a's new fatal print bypass the old
route would conceal that control's intended failure. The normal NMI
route remains marked/non-waiting. The NMI scenario deliberately does not
claim the filled thread stack measures its IST stack
(`test_harness.rs:16107`); F0a's stack-account scope is unchanged.

**Execution provenance:** this review ran Git revision/diff/source checks,
read the PR and head's GitHub check-run results, and checked this RETURN
with `git diff --check`. No kernel or host build, QEMU, clippy, host test
suite, ELF equality comparison or close gate was run locally. Seat Q's
body reports five scenario passes, their expected control failures, the
serial-panic regressions, and the kill-switch section equality measured
at `0b27e07c3`; those are the seat's results, not mine. GitHub's results
for exactly `3b81f3f8e` show all eight QEMU shards successful, plus
successful build checks, host/format/lint and product boot checks. These
are CI results, not independently reproduced runs. The two weakening
check entries report one success and one cancellation; the batch report
is skipped. I did not infer local runtime or section-equality evidence
from those statuses.

## 8. Governance isolation and prior-art consult — CLOSED

The PR now contains an explicit Governance lock isolation (I-14a) section:
the added path acquires no `INFLIGHT`, `RECENCY`, `ARENA`, reservation-table
or `TABLE` lock. Source agrees: the new flag is atomic
(`block_sink.rs:688`), the added panic gate is atomic/CPUID
(`serial.rs:165`), the changed takeover acquisition is a bounded try
(`progress.rs:171`), and fatal phase handling returns (`scenario/mod.rs:13`).
Output uses the existing UART/console/sink helpers discussed above; the
added path does not call admission, reservation or governance services.
Locks already held by the interrupted code are not newly acquired by
the report. No claim of continued subsystem service follows this halt.

The required concurrency-pitfall table and no-borrowed-code prior-art
statement are present in the PR. Checked its narrowed claims against
`docs/concurrency-pitfalls.md:209` (CP-2), `:261` (CP-3), `:1410` (CP-37),
`:1980` (CP-44), `:3437` (CP-71), `:5107` (CP-125). The table now scopes
the no-I/O/no-wait claims to the reporting CPU, retains peer and bar
exceptions, and admits serial interleaving in unclaimed test reports.
The flag itself needs no GS; the main-merge GS protection is separately
preserved. No external implementation is incorporated, so there is no
new borrowed-code licence/date survey to supply for this change.

## Separate F0b work and disposition

Still belongs to **F0b**, not a remaining F0a blocker (note `:1204`):

- A dedicated reporter without `core::fmt`, using fixed strings and a
  bounded hexadecimal emitter.
- Its own claim and halt, avoiding the ordinary panic handler, flush,
  phase indicator and waiting screen-bar draws.
- A per-CPU non-waiting record of a second fatal report.
- A closed, checker-enforced account for every fatal entry in both code
  generations, including hardware frames, alignment and assembly/cookies;
  unresolved targets, cycles and totals above 20,480 bytes must fail.
- Retained F0a held-lock/no-write witnesses plus peer and second-fault
  witnesses. Measurements and graph exclusions are not that bound.

**Clear to land as F0a; no open finding within the PM's stated F0a scope.
P0b and the later dependent rungs remain gated on F0b.**

Cleanup: no throwaway checkout/worktree, temporary file or build output was created; nothing required removal.

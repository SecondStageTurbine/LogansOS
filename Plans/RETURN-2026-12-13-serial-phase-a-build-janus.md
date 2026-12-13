<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 944 — serial phase A build

Reviewer: janus. Source reviewer: **GPT-6-Astra, high**, distinct from relay
921's GPT-6.1-Sol. Date: 2026-12-13. **Overall: FAIL; revise items 2 and 3.**

Reviewed the NET diff from `48af30ffd25c20b2f5216c10fabaa09380f24ca0` to
`d0f15146ea086d436fb6f7c63c0e2d99f1d73633` on `claude/serial-phase-a`,
including the note, implementation, scenarios and build configuration together.
All source references below refer to that exact tip. “Note” means
`docs/THINK-2026-12-13-serial-phase-a.md`. This docs-only RETURN starts from
fetched `origin/main` `2e4cf4b6f72b87adb44be81daef2edb747ea6fbe`.

| Check | Verdict |
|---|---|
| 1. Probe, absent gating, every writer | PASS, with stated limits |
| 2. Recipient delivery, exact-count evidence and failure recording | FAIL; relay 912 item 1 remains OPEN under the strengthened contract |
| 3. Timing endpoints, counters and summaries | FAIL |
| 4. Feature-off text and feature-on delta | PASS on source and seat-reported binary evidence; not independently rebuilt |
| 5. Cut features and later obligations | PASS |
| 6. Pitfalls, containment statement and section 9 deviations | PASS with qualifications below |

**1. PASS — the first-owner probe and absent gates are sound within the stated hardware contract.**

`kernel/src/drivers/console/serial.rs:175-187` saves SCR, writes and reads
both patterns, restores the saved byte before reading LSR, then publishes
the verdict. `kernel/src/drivers/console/serial_logic.rs:10-11` requires
both scratch comparisons and LSR different from all ones. There is no poll
loop. Initialization is the first operation in `kernel/src/main.rs:618`.

The note explicitly limits this to boot before kernel RX and acknowledges
that an LSR read clears a pending overrun/error latch (`note:29-49`). Thus
it preserves SCR and UART configuration/transmit state, but does not preserve
firmware's pending receive-error indication. TI's TL16C550C data sheet,
revision I (March 2021), sections 7.7.8 and 7.7.13, confirms the LSR clearing
and scratch isolation. Broken hardware need not complete an I/O instruction;
the guarantee is no added software wait, not recovery from a wedged bus.
The source safety comment at `serial.rs:172-174` incorrectly says LSR reads
have no side effect: correct it to match the note.

The absent return at `serial.rs:86-89` leaves `SERIAL=None` and `READY=false`.
Checked all dedicated COM1 writers, including the newly added summary writer:

| Writer | Enforcing gate / instrumentation |
|---|---|
| Init/programming | `serial.rs:86-106`, return before creating/programming the port |
| Ordinary formatted output | `serial.rs:404-431`, requires `Some(port)` |
| Print excluding mirror | `serial.rs:464-469`, requires `Some(port)` |
| ISR output | `serial.rs:492-503`, requires `Some(port)` or the gated stopped writer |
| Raw user bytes | `serial.rs:514-543`, requires `Some(port)` |
| Panic locked and raw fallback | `serial.rs:310-326`, `Some(port)` or `READY` |
| Stopped-world output | `serial.rs:48-57`, presence check before raw handle |
| Timing-summary UART output | `serial.rs:571-577`, requires `Some(port)` |
| Nested-trap raw output | `kernel/src/test_harness.rs:11504-11529`, atomic-only presence check and counting |
| Optional RX | `serial.rs:557-564`, requires `Some(port)`; no new writer |

Source searches for COM1 literals and `SerialPort` construction found no
additional dedicated console writer. Panic/fatal callers retain their existing
routes through these writers. The absent gate skips only UART work; ordinary
sink and mirror work remains at `serial.rs:438-450`. The raw trap gate needs
neither GS nor a lock.

Every post-init writer is instrumented, but `COM1_WRITES` is a count of
completed writer invocations, not physical port writes or bytes. For example,
`write_bytes(&[])` still increments it (`serial.rs:530-535`). The epoch is
explicitly the end of init in both variants (`serial.rs:103-106`); it excludes
probe/programming. This is a zero-write witness for the current absent path,
not an exact bus-transaction counter or an assertion about later unexecuted
panic paths. The source review supplies coverage of those paths.

**2. FAIL — the direct delivery paths are repaired, but exact counts and failed-sink status are incomplete.**

The implemented paths fix the old general-print duplication:

- UART: direct write on the newly initialized port before publication,
  `serial.rs:91-100` and `:222-227`. Single BSP ownership makes the absence
  of the note's proposed `SERIAL` guard harmless.
- Mirror: one hook immediately after `fb-progress: on` inside
  `kernel/src/drivers/fb/progress.rs:55-67`. The exclusive draw disables
  interrupts, locks `CONSOLE`, and checks `undrawn == 0` at `:212-227`;
  each failed glyph is counted at `:285-286`. Boot order puts this before
  AP startup (`main.rs:746`, `:922`).
- Sink: one hook only after successful header validation/rewrite and the
  assignment guard's drop, `kernel/src/log/block_sink.rs:165-193`.
  The direct waiting writer takes the sink in normal IF=1 context and checks
  degradation (`:569-580`). Refused installs do not deliver.

None of these report deliveries calls `_print`; none retries a failed delivery.
Mirror failure has a separate recorded state (`serial.rs:238-265`).

**Failure A: the advertised counters are success flags.** UART, mirror and
sink each use `store(1)`, not an increment (`serial.rs:227`, `:239`, `:252`).
Concrete discriminator case: a duplicate `deliver_to_mirror()` call at the
current boot hook draws two copies, but `mirror` remains 1. Both scenarios'
exact-value assertions at `test_harness.rs:32686-32688` still pass, while the
independent UART/sink occurrence checks cannot see that extra mirror copy.
Use actual delivery counts so the promised duplicate discriminator works.
This is a test-oracle gap; the current one-shot call graph itself has no
second mirror hook.

**Failure B: failed sink delivery is not recorded as promised.** A printer
can fill and degrade the sink after publication but before the hook acquires
it. `write_fmt_waiting` then returns false, and `deliver_to_sink` leaves the
flag at zero (`serial.rs:247-253`). Never attempted and attempted-but-failed
are indistinguishable. The general degradation marker does not implement
the probe-specific `sink=failed` promised at `note:83`. Record the delivery
outcome separately, retaining the no-retry policy.

The scenarios check the stored verdict, expected 0/1/1 or 1/1/1 flag values,
one sink prefix after flush/readback, absent-path zero write count and an
acknowledged boot summary (`test_harness.rs:32642-32696`). Present UART
transcript occurrence counting is independent and exact
(`tools/xtask/src/main.rs:23513-23540`). The absent capture is scoped to
that scenario (`xtask:19269-19276`); other scenarios retain serial capture
and the existing terminal-pass checks (`xtask:23561-23573`).

The control skips the probe and all three report deliveries. Its positive
writer count fails `com1_written_after_probe` before the unknown verdict
check (`test_harness.rs:32680-32684`), as intended. Seat-reported evidence
is 124 completed writer invocations and zero sink report lines (`note:304`).
The control does not independently exercise mirror/sink delivery failures;
its purpose is the absent-UART gate.

**Relay 912 item 1 remains OPEN under the requested exact-count and failure-
accounting contract.** Its original early-recipient black hole and duplicate
general-print routes are fixed. The remaining reasons are Failure A and B,
not a claim that the old deterministic duplicate still occurs.

The sink's preexisting separate check/assignment is not a concurrent-install
exclusion mechanism (`block_sink.rs:166`, `:187`). Current boot/scenario
callers are serialized; no new reachable concurrent-install failure is asserted.

**3. FAIL — shared atomics fix early GS, but UART timing still straddles preemptible execution.**

The shared `AtomicU64` fields and relaxed add/max updates at
`serial.rs:590-629` require no GS, allocation or counter mutex. Nested
interrupt/trap updates cannot strand a counter lock. `fetch_max` may retry;
the note correctly makes no time-bound claim (`note:150-159`).

**Failure A: UART endpoints are outside the IF-off section.** `_print`
takes `t0` before `without_interrupts`, then takes the ending timestamp in
`record` after the closure returns (`serial.rs:418-430`, `:615-616`).
`write_bytes` does the same (`:528-542`). Concrete schedule: read `t0`, take
a timer interrupt and deschedule, resume later, transmit, record. The UART
total includes the unrelated scheduling interval; another such window exists
after IF restoration. Migration between endpoints is possible. This directly
contradicts `note:162` and the pitfall row at `note:230`. Put both UART
endpoints inside the same interrupt-disabled closure.

Mirror timing surrounds the mirror attempt and measures elapsed time,
including preemption (`serial.rs:447-450`, `progress.rs:234-237`). It counts
attempts when ACTIVE was observed, including dropped draws; the helper's
“only draws that happened” comment is too strong. The note states the
synchronized/invariant-TSC assumption; the printed invariant bit alone does
not establish synchronization across CPUs.

The boot summary loads its scalar values before either recipient and uses
the same formatted snapshot for both (`serial.rs:656-677`, `:697-710`).
These independent relaxed loads are not a transactionally consistent snapshot
across all six fields. The output excludes its own contribution. The mirror
checks every glyph through `write_fmt_drawn`, with at most 2,000,000 console
acquisition attempts (`serial.rs:690`, `progress.rs:186-204`). That bound is
on acquisition: after acquiring, the existing helper also replays accumulated
`LOST_NEWLINES` (`progress.rs:195-199`). Whole-summary work is not bounded
solely by that attempt count. The UART retains its existing synchronous wait.

Exit summary occurs before `log::flush` (`test_harness.rs:45571-45581`).
Neither summary recursively requests a summary: boot uses the UART-only
writer, and exit's `_print` merely updates counters.

**Failure B: promised summary failure accounting is absent.** The note
requires `summary_mirror_failed` (`note:183-186`), but the code only sends a
UART warning and returns false (`serial.rs:711-714`). Concrete case: absent
UART and a stopped or busy mirror. Nothing carries the warning, and the
product caller discards the return (`main.rs:1114`); no counter records the
failure. Add the promised observable accounting.

**Failure C: timing fields are not parsed by the host oracle.** The following
present transcript passes `check_serial_probe_transcript` despite invalid
counts and missing totals/rate fields:

```text
uart: com1 present scr_ok=1 lsr=0x60
serial-timing: at=exit uart n=bogus mirror n=bogus
```

`tools/xtask/src/main.rs:23527-23544` checks substrings and the literal zero
form, not numbers. This does not meet `note:199`'s parsing requirement.
Parse and validate the required fields and their scenario-specific counts.

**4. PASS on source and seat-reported evidence — independent ELF verification not performed.**

Both features are in the product list (`tools/xtask/src/main.rs:9628-9629`).
The off branches retain the original writers (`serial.rs:404-413`,
`:515-524`); other runtime additions are feature-gated. Test capture and
write-counter hooks are outside the product feature closure; the host
product-feature test passed.

The seat reports these `.text` results at `note:306-315`; hashes below are
the published first 16 hex digits, not full hashes obtained by this review:

| Build | Bytes | Reported SHA-256 prefix |
|---|---:|---|
| Main | 1,612,293 | `3fdd75ae60e53e79` |
| Both features off | 1,612,293 | `3fdd75ae60e53e79` |
| Both features on | 1,618,117 | `c3f8705d6331dd00` |

The reported delta is **5,824 bytes**, below the 1,633,221-byte ceiling.
Although the report names main `899c75114`, comparison through the requested
base `48af30ffd` shows only `Plans/` changes, so its code/build baseline is
equivalent. The comparison procedure fixes `NEO_BUILD_ID` and all other
features (`note:211-220`). Binary equality here remains attributed to the
seat; this review did not rebuild those ELFs.

Documentation correction: section 9's revision/build commit names at
`note:288` are stale. The reviewed history has `7301e935b` (r2 note),
`df39af38b` (r2 implementation) and `d0f15146e` (results).

**5. PASS — the net result contains only the two retained features.**

Checked the complete net file list and diff, not intermediate additions.
No admission queue or completion-driver changes remain. Section 6
(`note:243-260`) carries the deferred obligations: cross-CPU trace order,
every-exit replay, ninth-and-later event accounting, raw queue-lock accessor,
per-code first visibility and saturation, accelerator success/failure
separation, named suppression, and device-level input/network recovery tests.
These are follow-up work, not delivered Phase A behavior.

**6. PASS — required consultation and containment limits are present; deviations are sound for current callers.**

The pitfall table at `note:225-234` covers CP-44, CP-2/3, CP-37, CP-71,
CP-109 and unowned I/O. The first-owner, latch-clearing and hardware-completion
limits are explicit at `note:29-56`; this does not promise general fault
recovery before trap initialization. The retained UART wait is acknowledged.
The CP-2/3 placement claim is inaccurate for the built timing code, already
failed under item 3. Pinned prior-art sources and licenses remain at
`note:265-272`; the note itself is dated.

`no_ap_ready()` checks the readiness count (`kernel/src/arch/x86_64/smp.rs:49-55`).
It is sound here because mirror start precedes AP bring-up
(`main.rs:746`, `:922`). The assertion alone is not proof that an AP has
never run or printed: AP output at `smp.rs:358` precedes its readiness signal
from `kernel/src/sched/scheduler.rs:493`. Preserve the boot-order argument.
Skipping every report delivery in the no-probe control is also sound: it
models feature-off reporting without fabricating an unknown-verdict line.
Its narrower coverage is stated under item 2.

**Validation and limits.** Ran at the exact reviewed tip:

```text
cargo test -p serial-logic-tests -p fb-progress-logic-tests -p xtask --locked
serial-logic-tests:      2 passed
fb-progress-logic-tests: 10 passed
xtask:                  285 passed, 0 failed, 1 ignored
doc tests:              0 tests, successful
git diff --check 48af30ffd d0f15146e: clean
```

Total: **297 passed, 1 ignored**. The ignored test is the real-QEMU reset/S5
test. No kernel/ISO build, QEMU scenario, hardware run or close-gate run was
performed here. The three scenario results and text hashes in section 9 are
the seat's evidence, not this review's measurements. The host tests do not
exercise the timestamp placement, failed deliveries or duplicate mirror case.
Semantic search was unavailable; used direct source reads and exact searches.

Cleanup: after the review was pushed, ran `cargo clean` in the clean detached `.relay944-review` worktree (748 generated files, 230.8 MiB), removed that worktree, and pruned its registration; no build output was created outside the worker folder, and no uncommitted or unpushed work was removed.

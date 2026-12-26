<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1072 — PR #277, OT-134 F0b — janus

**Not clear to land.** The closed reporter, marks, publication and non-claiming NMI satisfy the source checks below. The new durable-copy reader can permanently consume a record without logging it, and the re-specified `sink_gate_nmi_stage` can pass without that copy. Items 7 and 11 need changes.

Reviewed Seat Q's `claude/ot134-f0b-fatal-reporter`, exactly `88f0c0b39...00e034b76ebc56e7eeebc401c113db4a973c2936`; the fetched seat tip matched. Read the standing dispatch and queue line 1072, the [PR body and review notes 1–5](https://github.com/SecondStageTurbine/LogansOS/pull/277), and section 22 of `Plans/NOTE-2026-12-25-ot134-interrupt-stack.md` at `2ab4a48f6`, including the three PM rulings and 22.12. Implementation references below are at the reviewed head; `NOTE` references are at that design commit. Scope: `kernel/fatal/`, `kernel/src/`, `kernel/Cargo.toml`, workspace `Cargo.toml`; inspected runner checks and governance/pitfall text where the checklist requires them. This RETURN starts at fetched `origin/main`, `3fb307e9187e1b1c25563da4b0a0bfb1a0c128fe`.

Semantic search was unavailable; used direct source reads.

## 1. Closed crate and profile — PASS

`kernel/fatal/src/entry.rs:82` and `:131` perform the entry marks, record capture and direct transfer to the reporter. `kernel/fatal/src/report.rs:388` covers no-slot, minimal, nested, claiming and non-claiming paths. `Env` contains references to atomic words/table, not callbacks (`report.rs:23`); record strings are static data, bounded to 48 bytes when emitted (`record.rs:11`, `report.rs:78`). The emitter uses fixed labels, hexadecimal digits and direct calls (`report.rs:46`, `:66`, `:106`). No reachable formatter, function-pointer call, trait-object call, allocation, GS access or lock acquisition was found in these paths, including the test observers and exit code in `test_tail.rs:250`, `:329`. `Debug` derives do not put formatting on the entry call graph.

UART work is at most 200,000 polls per byte, then a counted drop (`uart.rs:15`, `:69`). Walks and their delay are bounded (`report.rs:230`, `:254`); publication never waits (`slots.rs:135`). The terminal leaf is `cli; hlt` inside a loop back through `cli` (`lib.rs:70`), checked in emitted code by the fatal gate. Deliberate negative-control features are excluded from the positive invariant.

`Cargo.toml:291` sets package `opt-level=3`, debug assertions off, overflow checks off and one codegen unit. Test profiles inherit dev; the product builder uses dev with product overrides, preserving this package override. Release already has optimization, assertions/checks off by default and one unit (`Cargo.toml:196`). Dropping the dev override causes the explicit build refusal at `kernel/fatal/src/lib.rs:19`; I also forced debug assertions on through Cargo configuration and observed that compile error. Without optimization/check removal, bounds, arithmetic and atomic-order validation can retain panic edges. The host guard at `tools/xtask/src/main.rs:35350` checks all four profile settings. I ran it successfully.

The dev and product fatal gates each passed all 18 entries. This certifies the PM's path convention: the live route into a root plus the closed graph below it. It does not certify every returned classifier/test/containment call made before the root; see review note 1, NOTE:1961 and item 15.

## 2. Terminal and unknown-GS marks — PASS

The terminal table/count and write side now live at `kernel/fatal/src/marks.rs:25`, `:28`, `:31`, `:37`; the held-state word/bump at `:13`, `:20`; the machine-fatal word/setter at `:47`, `:51`. The old APIs remain wrappers (`kernel/src/log/block_sink.rs:757`, `:1058`; `kernel/src/sync/held_kernel.rs:223`). The latter imports the same word under `STATE` and asserts the bit increment matches (`held_kernel.rs:30`, `:37`).

Compared against main: the unknown-GS increment remains `fetch_add(2, AcqRel)`; readiness remains `fetch_or(1, Release)` and readers still require the same acquire observations (`held_kernel.rs:81`, `:184`, `:215`). The terminal reservation is still `fetch_add(1, AcqRel)`, APIC-id-plus-one publication is release, and readers use acquire (`marks.rs:38`, `:40`; `block_sink.rs:1071`). The mask on the crate's index changes no in-range index. Eight entries fill the table; **the ninth** makes every CPU terminal, without deduplication, exactly as main. No overflow policy was repaired or relaxed here, including the existing wrapping counters/id encoding.

Entry ordering remains terminal → machine-fatal → unknown-GS in the shared helper (`entry.rs:68`, `idt.rs:869`). Existing earlier unknown-GS bumps on #PF/#DF/#MC remain (`idt.rs:1153`, `:1256`, `:1353`), including the old extra bumps where paths meet the shared helper. NMI remains unknown-GS → shutdown park → terminal mark (`idt.rs:1617`, `:1621`, `:1650`). Canary still makes the machine-fatal mark only (`stack_canary.rs:169`). Under the kill switch, the old statics and atomic bodies are compiled in their old modules.

## 3. CPU lookup and early window — PASS

Identity is CPUID leaf 0xB's EDX when the leaf exists and EBX's low 16 bits are nonzero, else leaf 1's initial APIC id (`kernel/fatal/src/cpu.rs:17`, `:28`). No LAPIC register, MSR or GS is read. The host comparison with the panic identity passed. Lookup performs at most 64 acquire loads, using a masked index and returning the first match (`cpu.rs:44`). `kernel/src/fatal.rs:18` asserts the CPU ceilings agree; `:51` passes the actual registered table exposed at `apic.rs:63`.

No match takes the shared early set by one `early_owner` compare-exchange, identity-plus-one; same-CPU re-entry keeps it, another identity increments `UNRECORDED` and gets no slot (`slots.rs:62`). No-slot halts before output/claim (`report.rs:391`); walks include slot 64 and print the count (`report.rs:208`, `:272`).

Concrete early sequence checked: traps install at `kernel/src/main.rs:749`; #UD immediately afterward reaches the reporter while `LAPIC_IDS` is invalid and APIC base unset. The CPUID search misses, BSP takes early slot 64, UART is already initialized (`main.rs:711`, `serial.rs:327`), screen base is zero, and the owner reports without touching APIC initialization. BSP registration happens later (`main.rs:922`, `apic.rs:120`). `fatal_early` is placed in precisely that window (`main.rs:753`, `test_harness.rs:16614`). In a product NMI before APIC init, the shutdown helper returns on `STOPPING=false` before its LAPIC-based shutdown-only lookup (`cpu_stop.rs:151`).

## 4. Slot publication and nesting — PASS

`kernel/fatal/src/slots.rs:27` defines EMPTY/WRITING/READY. `:143` reserves EMPTY→WRITING with AcqRel/acquire CAS, `:154` writes payload words relaxed, and `:160` publishes READY with release. Failed reservation touches only the nested word/counter (`:165`); it never overwrites payload or spins. Depth is incremented at `:79`; `report.rs:402` halts the third entry before any payload/output work, and `:414` sends the second entry directly to publication without restarting the emitter.

Checked each stage, assuming the nested terminal handler never returns:

| Interruption | Retained state/evidence |
|---|---|
| Before reserve | Nested entry wins EMPTY, publishes its own complete record; original record is lost, depth becomes 2. |
| After reserve, at any payload store, or just before READY | WRITING remains forever; nested kind/vector/low 40 link-RIP bits are atomic evidence. Last walk prints incomplete, never the partial payload. |
| After READY | Original payload is immutable; nested entry records its compact nested word. |
| During the nested publication/metadata path | Third entry takes the minimal halt; completed evidence remains, unfinished publication can remain incomplete. |

The first walk reads payload only after `slots::state`'s acquire READY load (`slots.rs:87`, `report.rs:234`). Durable reads do likewise (`slots.rs:188`). The harness's other live reader is after an acquire READY wait (`test_harness.rs:26795`). `slots::read` itself requires that precondition (`slots.rs:206`); all current non-unit-test callers satisfy it. Stage hooks at `slots.rs:140`, `:156`, `:162` exercise the three main boundaries; host tests also preserve an existing READY payload and refuse a WRITING slot.

## 5. Claim, walks, print-once and exit authority — PASS

`kernel/fatal/src/lib.rs:59` shares the panic claim via CAS: Won/Held/Lost. The kernel supplies serial B0's or progress console's existing word (`kernel/src/fatal.rs:33`); the deliberately blocking serial family has its separately documented reporter-only word. A held claim on this CPU allows takeover of an interrupted ordinary panic. A remote loser publishes and halts without emitting (`report.rs:436`).

`report.rs:195` keeps a 65-slot-capable printed bitmap on the owner's stack. `:230` prints each READY slot at most once across two walks; the second can also name WRITING as incomplete, without payload access. Delay is fixed at two million spins. A late READY or nested-word publication after the relevant observation is not guaranteed on wire.

Owner verdict/exit follows both walks (`report.rs:440`). Remote losers call only the empty/default loser hook (`test_tail.rs:260`); `loser-exits` is the explicit breaking control. The nested owner checks claim identity and exits with `0x20 | state | nested_bit`, never the armed primary success code (`test_tail.rs:250`). READY without nested metadata gives code `0x22`, QEMU status 69; `slot-store-off` leaves EMPTY, code `0x20`, status 65. The dedicated runner requires status 69, exactly one first line and no PASS/FAIL frame (`tools/xtask/src/main.rs:25879`). Nested remote/minimal/no-slot paths have no verdict authority. The revised unclaimed NMI has the separate armed local-verdict exception below.

## 6. Terminal NMI, rechecked under ruling C — PASS

This is a fresh check, not the earlier claiming-NMI clearance. `kernel/src/arch/x86_64/idt.rs:1650` passes NMI/vector 2, terminal mark only, and `claims=false` except for the named control. It retains the prior unknown-GS/shutdown prefix. `entry.rs:99` selects `report_local`.

At depth zero, `report.rs:423` reads the claim once. NO_OWNER creates the unlocked output, emits, publishes its slot, then halts (`:426`–`:430`), with **no claim CAS and no machine-fatal flag**. Other CPUs remain eligible to print/flush; this does not promise that locks held by the stopped CPU will become available. This CPU already owning the claim takes the owner path; a remote owner makes it publish/halt without output. A nested reporter entry follows the depth rules first.

An unclaimed NMI can interleave with a live writer; the initial claim observation does not revoke output if a claim is acquired afterward. No atomic whole-report serialization is promised. In test kernels only, `local_verdict` ends an explicitly armed matching NMI scenario and checks the post-report free claim plus READY slot (`test_tail.rs:314`, `:421`). Otherwise it returns to the local halt, allowing another CPU to finish its scenario. There is no call from this handler into the ordinary log. Durable delivery is the distinct failed item 7.

## 7. Durable copy — FAIL: reservation is mistaken for successful logging

**Publication/read safety and at-most-once selection pass.** `kernel/fatal/src/slots.rs:188` acquire-loads READY before `LOGGED` CAS 0→1 and payload read; READY never reverts in a normal build. Two drains cannot both take the same slot. `kernel/src/log/block_sink.rs:1123` excludes machine-fatal/terminal callers before selection; an NMI that makes a CPU terminal never returns to resume an interrupted drain. I found no default-build path that reads WRITING, selects a slot twice, or resumes this reader on a terminal CPU. The returned record and 224-byte formatting buffer are on the draining CPU's stack (`:1126`).

**But the claimed durable copy can be absent forever.** `slots.rs:190` sets LOGGED, and `:193` increments TAKEN, **before** `block_sink.rs:1130` calls `write_fmt`. That function returns no acceptance status and can drop the line at `block_sink.rs:564` (IN_FLUSH), `:597` (SINK contention), `:603` (no sink), or the staged route's contention/full-buffer branches (`:1087`, `:1100`, `:714`). No code clears the logged word or retries after those returns. The reader is called before `flush_pending`'s IN_FLUSH check (`:1152`, `:1153`).

**Concrete interleaving, no broken hardware or control feature:** CPU 1 takes an unclaimed terminal NMI and publishes READY. CPU 2 is in an ordinary sink flush, holding the sink and having set IN_FLUSH (`block_sink.rs:322`). CPU 0 calls `flush_pending`; it passes the terminal/fatal checks, CASes CPU 1's LOGGED word to 1 and increments TAKEN. Its `write_fmt` sees IN_FLUSH and drops the entire line. CPU 2 completes normally and clears IN_FLUSH. Every later drain skips CPU 1's slot, even though no byte of its durable line was accepted. Transient SINK contention produces the same loss without device work. A drain before sink installation can also consume it into `None`.

Thus the implementation guarantees one **attempt**, not one logged copy as NOTE:1402 and PR review note 4 claim. Ordinary device failure can remain an ordinary sink limitation; prematurely consuming a healthy pending record on transient pre-enqueue rejection is separate. Keep exclusive reservation, but commit the logged/taken state only after accepting the complete line, and retain/retry the slot on pre-acceptance rejection without permitting concurrent duplicate delivery. Merely moving the CAS after an uncoordinated write would introduce duplicates.

## 8. Framebuffer publication and clipping — PASS

`kernel/src/drivers/fb/mod.rs:233` publishes the font and microphone keep-out rectangle with geometry. `kernel/fatal/src/screen.rs:103` validates nonzero base, 32 bpp, one-glyph minimum, width arithmetic and pitch; `:109` stores geometry, `:137` releases nonzero base last. `Band::load` acquires base first and returns immediately/counts a skip for zero (`:192`); only the nonzero branch reads geometry/font/rectangle. The one-time mapping/geometry lifetime is explicit (`fb/mod.rs:215`, `screen.rs:15`).

Glyph stores pass `may_store`: band height, actual height, width, pitch capacity and keep-out exclusion (`screen.rs:168`, `:256`). Pixel addressing stays inside that validated live framebuffer; no framebuffer or console lock is taken. Host mode/clipping tests passed. This is not a mode-change/unmapping protocol. The publication witness has the narrow limitation described in item 15.

## 9. Canary record — PASS

`kernel/src/sched/stack_canary.rs:47` and `:72` capture both halves of the actual u128 canary value, floor, thread id, index, site and static name. The existing six-register transfer switches RSP to the timer stack before calling `report` (`:128`); no argument is fetched from the abandoned stack afterward. The software record at `:162` stores low/high independently, packs site/index plus stack size into detail, and never sets the CPU-frame flag. It calls `stop`, not `frame_into`.

`kernel/fatal/src/record.rs:39` labels both value halves; `report.rs:169` derives word address/top with wrapping arithmetic and prints site/index. Name reads are from captured static data. No pretend hardware frame or saved register block is read from the overflowed stack. The pre-trap-init fallback when no timer-stack top exists is unchanged (`stack_canary.rs:119`); the later interrupted-stack guarantee is not supplied by F0b.

## 10. Ordinary panic walks — PASS, with the stated limits

`kernel/src/panic.rs:79` inserts the same two walks after the banner/message/location and before panic flush, test exit or product bar. The compile conditions require a claim-bearing panic family and exclude the kill switch and `panic-walks-off`. `kernel/fatal/src/report.rs:281` uses the unlocked outputs and the same acquire/printed-bit protocol; it emits no footer for an empty/unrecorded-zero walk.

A remote fatal is printed only if READY is observed and the panic reaches the walks. A fatal on the panic's own CPU at reporter depth zero takes the Held owner path; the ordinary panic tail never resumes. A late slot can remain memory-only. The original panic's formatter, takeover work, device flush and framebuffer bar can still fault or wait; F0b does not close/bound ordinary panic. In particular, a panic can stop before reaching its walks, as well as in the tail after them. `fatal_during_panic` covers the remote case (`test_harness.rs:16724`, `:16762`), not every such failure point.

## 11. Six re-specified scenarios — FAIL for one; five source checks PASS

The distinction is the property that remains under F0b, not preservation of a formatter/console route deliberately removed. All six retain their old assertions when `fatal-report-via-panic` selects F0a; I checked the source/runner branches. Runtime kill-switch passes in the PR body are the seat's results.

| Scenario | Assessment of new assertion and old form |
|---|---|
| `fb_gp_holding_serial` | **PASS** for report completion and drawing despite held SERIAL. Setup still holds SERIAL and runs the peer drawer; arm expects exception/vector 13 plus post-output BAND_PIXELS (`test_harness.rs:26863`, `:26907`; `test_tail.rs:403`). This is a store-count witness, not a screenshot/text-integrity oracle. Old `fatal_gp_seen`, held-lock, cell/pixel and peer-settle assertions remain in `test_harness.rs:26923`, selected through the F0a panic path (`idt.rs:915`). Permanent exclusion of competing drawing is no longer the accepted band property. |
| `sink_gate_canary_panic` | **PASS** for naming the stopped holder/site/index and no sink-device flush during reporting. The gate-taking hook damages that holder's canary before its park (`test_harness.rs:26246`); new arm observes name/site/word and device counter after output (`:26279`, `test_tail.rs:348`, `:387`). Old named-panic/drain-skipped assertion remains at `test_harness.rs:26335` through `stack_canary.rs:172`. Old drain controls need the corresponding F0a flush-switch composition when testing an actual panic drain; the machine-fatal flag otherwise cuts it earlier. |
| `sink_gate_nmi_stage` | **FAIL** for the new durable-copy assertion. READY/no-flush checks are real (`test_harness.rs:26158`, `:26171`), but after the drain the test checks only LOGGED and an almost-empty staging buffer (`:26178`, `:26183`). Those do not prove acceptance, persistence or exactly one occurrence of the NMI line. See concrete counterexample below. Old staged/no-flush/drain form remains at `:26196`, called under the kill switch at `:26190`. |
| `panic_serial_nmi_window` | **PASS** for same-owner NMI progress past held SERIAL. Arm occurs just after panic claim (`test_harness.rs:26626`); the reporter completes NMI output through Held. Runner requires the scenario line followed by exactly one NMI record and no forced marker/banner (`tools/xtask/src/main.rs:25548`). Old forced-route check remains at `test_harness.rs:26651` and runner `:25587`. The independent window control still calls the old waiting print (`idt.rs:1660`, `:1684`), so it retains its discrimination. |
| `panic_serial_wedged_other` | **PASS**, stronger publication evidence for the remaining loser property. Guest waits for acquire READY, checks kind NMI and zero serial-gate halts (`test_harness.rs:26795`); runner rejects an NMI first line on wire (`tools/xtask/src/main.rs:25577`). Old gate-halt witness is retained at `test_harness.rs:26783`. This does not dynamically certify the final HLT instruction, but source does. |
| `irq_window_nmi_unknown_gs` | **PASS**. Guest code still sets the target's non-kernel GS, sends the real NMI and checks per-CPU readiness/count refusal (`test_harness.rs:50276`). Only the runner's NMI-line spelling changes (`tools/xtask/src/main.rs:28828`); the old needle remains under the kill switch. |

**Concrete false pass in `sink_gate_nmi_stage`:** keep publication and LOGGED CAS, but suppress the `write_fmt` at `block_sink.rs:1130` (or have that call encounter transient contention). LOGGED becomes true without a line. The following explicit `flush()` drains the pre-existing near-full staging contents, yielding the required free-space value. `nmi_record_not_logged` does not fire and no persisted-record count is checked. The old form at least observed a staging hook before draining; the new substitute cannot distinguish reservation from acceptance. Likewise, replaying the line twice after one selection would escape this test's checks. `fatal-slot-log-off` only proves that removing selection is noticed.

Required: observe the actual accepted/persisted NMI record, its identity/frame fields and exact count after repeated and competing drains. A control that claims LOGGED but drops the delivery must fail. This should also cover transient refusal followed by recovery from item 7.

## 12. Terminal flush rule and `fatal_terminal_flush` — PASS

`kernel/src/log/block_sink.rs:792` retains the same predicate/control switch. It cuts `flush` before waiting locks (`:1208`), `flush_pending` before sink try-locks (`:1159`), panic flush (`:873`) and device admission inside `flush_locked` (`:290`); the new slot reader has its own earlier cut (`:1123`).

`test_harness.rs:16645` installs a real sink, proves an ordinary flush advances the device counter, disables interrupts, marks this CPU terminal, stages a fresh line, calls both explicit and pending flush, and requires no counter change. The assertion is post-call and non-vacuous; `fatal-report-terminal-flushes` makes the same predicate false, exposing the flush and `terminal_cpu_flushed`. It is a default-build scenario (`kernel/Cargo.toml:973`, runner `tools/xtask/src/main.rs:9895`), not a control-only caller.

This restores a live discriminator for the common rule. The default reporter's NMI tail never calls a flush, so the old `fatal_report_nmi_sink`/terminal-flush control pairing can pass without that rule; this is correctly disclosed. The old pairing is reachable again under the kill switch. The new test does not independently discriminate every individual early-return location or prove non-waiting behavior with a held sink lock.

## 13. Kill switch and F0a source equality — PASS by source

`kernel/Cargo.toml:907` makes `fatal-report-flushes` imply `fatal-report-via-panic`; `:912` declares the latter. Kernel reporter module/init, framebuffer/UART publication, new slot drain, and ordinary-panic walks are compiled out (`main.rs:101`, `:717`; `fb/mod.rs:222`; `serial.rs:326`; `block_sink.rs:1112`; `panic.rs:74`). Old marks/statics are restored in their own modules. The dependency may be compiled by Cargo but has no live reporter route to link under this switch.

Against exact F0a baseline `2b9ba422a`, an automated source-body comparison found the old `fatal_kernel_trap` body equal to new `fatal_kernel_trap_via_panic`, old canary `report` equal to `report_via_panic`, and the terminal suffix of old NMI equal to `nmi_via_print`. The helpers are `inline(always)` under the switch (`idt.rs:890`, `:1673`, `stack_canary.rs:177`). The unchanged NMI prefix and old double-fault leg remain. Source supports restoring F0a behavior and the seat's description of retained bodies.

I did **not** reproduce the two-ELF function/constant-pool comparison or byte/section measurements. Source cannot establish the reported exchange of two emitted functions and movement of one constant. The PR explicitly says the image is not byte-identical, which is compatible with these source facts. Small documentation correction: `docs/concurrency-pitfalls.md:5440` still says product text equals baseline; qualify it as source/function-body restoration with the measured layout differences, matching the PR/NOTE:1976. It must not be cited as byte equality.

## 14. Governance and prior-art/pitfall requirement — PASS for lock isolation

`docs/complexity-governance.md:90` records I-19; NOTE:1863 states no governance lock. Source agrees: all calls below the two fatal roots are record/atomic/output/test-tail/halts, with no governance module, lock acquisition or wait. The new ordinary drain does take ordinary sink locks/routes, but no fatal handler calls it. `panic.rs:79` adds only the unlocked walks to an ordinary panic. No new fatal-to-governance lock order was introduced.

The required bank entry and concurrency matrix are present (CP-131 at `docs/concurrency-pitfalls.md:5404`, PR concurrency table). The design's prior-art survey is present at NOTE:1865 with projects, revisions, read/commit dates, per-project licences, liveness qualifications, adopted principles and no-copy/no-vendor statements. I checked those sections against the implementation's owner, bounded-poll and non-waiting publication claims; I did not repeat the upstream survey. Its durable-copy claim requires item 7's correction; the text-equality sentence requires item 13's qualification. No upstream code or licence-bearing implementation was added by this diff.

## 15. What the scenarios/controls do not cover — PASS as limited evidence

The listed scenarios provide discriminators, not an exhaustive concurrency proof. In particular:

- The default NMI durability test does not distinguish a LOGGED reservation from delivery, retry after transient sink rejection, duplicate actual writes, a drain before sink installation, or multiple records/competing drains. These are the actionable holes in items 7/11, not merely accepted output loss.
- No scenario demonstrates arbitrary terminal-NMI overlap with an ordinary writer or a newly acquired claim; two simultaneous unclaimed NMIs can overdraw/interleave. A halted CPU can retain locks needed by survivors. The ruling preserves other CPUs' eligibility, not serviceability of every interrupted subsystem.
- Stage tests sample before reserve, mid-copy and after READY, not every instruction or real #MC/NMI delivery at each boundary. They do not prove behavior after resident-memory/text failure, failed #DF delivery, or unbounded repeated hardware entry. Late payload/nested metadata after an owner's observation can remain off wire.
- The 64-CPU registered table and eight-entry terminal table are different limits. The ninth terminal mark globally suppresses further flushes, including the durable reader. No listed scenario drives that overflow, multiple unregistered CPUs contending for the early set, or high/AMD CPUID hardware identities. The host identity test is a derivation comparison, not hardware validation.
- The screen tests count stores/skips and check clipping logic; they do not establish readable pixels on arbitrary hardware, protection against competing drawing, changed mappings, or every pitch/geometry supplied by broken firmware. `PUBLISHING` is cleared **after** base release (`screen.rs:137`, `:138`): a remote fatal in that tiny interval can set the test witness at `:200` despite fully published geometry. The mid-publication scenario stops before base publication and does not exercise this benign witness window; the release/acquire geometry protocol itself remains correct.
- Bound rows on interrupted stacks state a requirement below fault RSP, not available space. The gate's path convention omits returned sibling calls and is not a bound for all pre-root test hooks, containment, trace work or an ordinary panic. `fatal_peer_in_sink` holds the outer sink lock (`test_harness.rs:16562`), not an actual peer completing device I/O. It proves reporter independence from that lock, not peer progress/cancellation.
- Only selected trap kinds are raised by scenarios (#UD/#GP, inference #DF, NMI, canary). Other vectors and real machine check, absent/broken devices and failed stack delivery are not runtime-covered. Bounded UART polls can drop bytes; screen stores can be overdrawn. Band counters do not prove complete displayed text; the re-specified #GP scenario has no dedicated full-record UART transcript oracle.
- F0a source restoration is not byte equality; not every feature/control combination or test-tail kernel was locally built. The PR's 61 scenario results/23 intended control failures, old-form runs and full-suite status remain the seat's report. No real-hardware results were supplied or reproduced here.

## Validation and disposition

Ran fetch, exact-revision/diff/source checks, PR API read, semantic-search health probe, source-body comparisons, and `git diff --check` for the assigned changes. Ran `cargo test -p neo-fatal -p fb-progress-logic-tests` (13 + 11 passed), `cargo test -p xtask fatal -- --nocapture` (10 passed) and `cargo test -p xtask serial_b0 -- --nocapture` (1 passed). Forced the package's debug assertions on through Cargo configuration: build refused at the intended compile error.

Ran `cargo xtask stack-depth --bound-fatal`: dev and product each 18 entries, zero failures. In these local builds the root chains were 1,344 bytes (`trap`) and 1,008 (`stop`); largest own-stack composed row was 6,750/20,480 bytes (dev canary), versus the seat's different reported generation figures. These are emitted-code bounds for the builds I ran, not runtime stack measurements.

Also built `neo-test-fatal-report-holding-serial` with stack-size emission and ran `cargo xtask stack-depth --bound-fatal --elf target/stack-depth/test/x86_64-neoplutarch/debug/kernel`: 18 entries, zero failures, including the test-tail observers/verdict graph. No QEMU executable was available, so no guest scenario/control or runtime stack measurement was run. No clippy, full host suite, full integration suite, close-gate run, or baseline/kill-switch ELF comparison was performed. Findings 7/11 are source-established interleavings/false-pass inputs, not claimed QEMU reproductions.

**Must change before landing:** preserve a READY record across transient pre-delivery rejection while retaining exclusive, at-most-once complete enqueue; replace the durable-copy test's logged-bit/free-space proxy with actual record identity/count and rejection/recovery evidence. Keep all six old-form assertions under the kill switch. Correct CP-131's stale text-equality wording. No implementation files are changed by this RETURN.

Cleanup: removed this relay's `.relay1072-review` worktree, its host/dev/product/test build outputs and three review logs; pruned worktrees. No build output was created outside the worker folder; unrelated worktrees were left alone.

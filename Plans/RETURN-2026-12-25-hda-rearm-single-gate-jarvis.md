<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-126 single-gate HDA re-arm review — relay 1041

**Verdict: OPEN, narrowly.** The redesigned single gate restores the base's decisions on common supplied inputs, both old witnesses pass, all reported bounded-model counts reproduce, and six fresh product builds confirm the corrected three-function claim. Ordinary, non-wrapping deferred-enable liveness closes. However, the unconditional counter claim fails at the sentinel and at wrap, and the requested assertion that every counted entry has completed before an enable is false with out-of-order handlers. The latter does **not** defeat eventual re-arm before wrap. The quarantine-count label also overstates what that particular metric measures. I cannot give the requested unconditional PR clearance as written; these findings do not call for restoring a second gate or expanding this change into B-28.

Reviewed exactly 42269a2ed on claude/ot126-hda-rearm-race, range d76c8fec1..42269a2ed: product/models 11796bb1c, note a76a90d10, comment 42269a2ed. Compared against PR #231 head 4834bae87 and read the single-gate plan fresh. RETURN branch starts from origin/main at 84bc00ef9 and changes only this file. References below are at 42269a2ed unless stated otherwise. HDA means kernel/src/drivers/audio/hda.rs; LOGIC means kernel/src/drivers/audio/hda_logic.rs; MODEL means tools/audio-hda-logic-tests/src/rearm_model.rs; NOTE means Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md.

**1. Base decisions and witnesses — CLOSED at the note's conditional scope.**

The diff against 4834bae87 restores the Controller layout and leaves the decision-making statements textually unchanged: IRQS snapshot and wrapping delta (HDA:1329), drain/playback/capture/progress (HDA:1333), Running check (HDA:1353), real gate (HDA:1357), PENDING/shadow clears and REARMS (HDA:1360), quarantine (HDA:1376), and playback status consume (HDA:2219). The original INTCTL write becomes a pending target at HDA:1374 and a call at HDA:1379. Capture, ABI logic and StormGate files have no diff against the base. The handler's status tail is unchanged too; its added read-back and completion publication precede it.

Thus identical handler microsteps, status/progress inputs and service passes produce identical verdicts, consumes and clears. This is **not** equality on an identical wall-clock device-event trace. An example in the concurrent scope: after one fruitless Rearm, H2 masks but delays its completion publication. S2 is another fruitless Rearm; the base enables, while the fix waits. A third event can enter the base before S3 but remain blocked on the fix. Base S3 sees its third nonzero fruitless delta and quarantines; fixed S3 sees zero and resets fruitlessness, then can enable when H2 publishes, admitting the third entry for S4. LOGIC:1249 makes those different verdicts possible. That falls outside the supplied-identical-input premise explicitly stated at NOTE:573 and NOTE:578; it is not an additional two-gate divergence.

Permanent A/B gate tests are MODEL:753, MODEL:757 and MODEL:764. The real-atomic/StormGate/Queue delivery replay at MODEL:847 and MODEL:862 gives base 1, two-gate 2, single-gate 1. All passed. The gate-only A/B tests themselves compare entry and mask sequences; the matched single-gate test provides the broader equality check.

**2. Deferred-enable liveness — CLOSED before the counter boundary; OPEN without that bound.**

I checked every handler exit and publication:

- IRQS increments once, at entry (HDA:1264). The only early return is MMIO == 0; it first publishes UNMASKED with Release (HDA:1266). A pause before that publication delays credit but does not lose it.
- With nonzero MMIO, summary contents cannot skip the unconditional mask, read-back and Release MASKS increment (HDA:1276, HDA:1283, HDA:1293). Empty/spurious summaries still mask. The status-tail branches occur after credit.
- The test-only hold is bounded and falls through to the same mask (HDA:1280; HDA:2650). There is no skipped-mask control in this reviewed tree. NOTE:491 correctly leaves integration of the other branch's deliberately unmasked test control outstanding.
- A stop racing a handler either leaves it with the old mapped base, so it still masks/counts, or gives it zero, so it counts UNMASKED. Quarantine leaves MMIO mapped and the normal mask path applies (HDA:1256, HDA:1527). Neither introduces an uncredited normal return.
- Completion requires handlers and MMIO reads eventually to finish and the service to be scheduled. A hung CPU/read-back is outside that liveness premise. The service retries every tick even without another interrupt (HDA:1460, HDA:1484); it exits on stop/quarantine (HDA:1502).

For finitely many entries before wrap, eventual completion makes MASKS + UNMASKED equal the total entries. A pending target is then satisfied. A later entry that temporarily substitutes for an earlier completion also changes IRQS, so a subsequent pass either updates the target or quarantines. Coalescing several Rearm decisions into one later enable is intentional (MODEL:695).

**Concrete open boundary A: sentinel collision, before wrap.** Let M = u64::MAX. Start Running and enabled with IRQS = MASKS = seen_irqs = M-1, UNMASKED = 0, and a reset gate. The next handler increments IRQS to M, masks, reads back and publishes MASKS = M. The service sees delta 1, decides Rearm, and stores REARM_WANT = M (HDA:1374). But M is REARM_NONE (HDA:147), so deferred_enable returns immediately (HDA:1394). Every later pass has delta 0/Idle; no target is installed and no enable is written. Running remains true and INTCTL remains masked.

**Concrete open boundary B: wrapped comparison.** Start with both totals and seen_irqs at M-1 and a reset gate. Two handlers enter before either masks, wrapping IRQS to 0. Only H1 masks/read-backs/publishes, leaving MASKS = M; H2 pauses before masking. The service's wrapping delta is 2, so it decides Rearm with want = 0. The ordinary comparison accepts done = M >= 0 (HDA:1397), writes the enable and clears the target. H2 now masks and wraps MASKS to 0. Subsequent entry deltas are zero, with no pending target: again Running stays masked.

I reproduced both with the **verbatim deferred_enable body**, a recording register stub, and the actual StormGate for the sentinel sequence. These require an operationally remote number of entries; they are counter-boundary defects, not evidence of a near-term device failure. Nevertheless NOTE:496's assertion that u64 counters cannot wrap is not a proof or an explicit lifetime bound. Either handle the boundary, including the sentinel collision, or explicitly bound the claim before it.

**3. Stop, quarantine, recovery — CLOSED for the deferred write.**

The only service_pass caller holds CTRL (HDA:1484). Stop acquires the same lock before stop_engines and setting Stopped (HDA:1515, HDA:1537). Runtime quarantine executes through the held Controller and sets Quarantined at HDA:777. The service cannot interleave its state check and write with another holder's stop: either it writes first and stop subsequently masks, or stop wins and service does not run. Quarantine inside this very pass is caught by the state checks at HDA:1353/HDA:1394. This proves no *new deferred-enable instruction* after those state transitions, under the existing MMIO/teardown ordering assumptions.

Stop/quarantine do not themselves clear REARM_WANT, but leave it inert. Successful bring_up clears it at HDA:1242 before the sole Running transition at HDA:1243. Current init is once at boot (HDA:931); there is no implemented restart of the terminated service thread. Ring recovery (HDA:624, HDA:648) remains within the same controller/state and does not clear the target; it need not invalidate an outstanding re-arm. Failure quarantines. A stream restart likewise does not create a new controller. The eventual write uses current ctrl.intctl, preserving bits removed by playback/capture stop (HDA:1408; kernel/src/drivers/audio/hda/capture.rs:310). No claim is made that a general hot-restart protocol was added.

**4. Mask race — CLOSED for eventual re-arm before wrap; OPEN for the stated per-entry ordering assertion.**

Each published MASKS credit follows its own completed read-back (HDA:1283, HDA:1293), and deferred_enable acquires that counter (HDA:1397). That proves completion for the credited masks, not for a particular prefix of IRQS entries.

Concrete non-wrapping witness: H1 increments IRQS to 1 and pauses before masking. The service snapshots 1 at HDA:1329. Before its deferred check, H2 enters, increments IRQS to 2, masks, reads back and publishes MASKS = 1. The service stores want = 1, accepts done = 1 and enables at HDA:1408 **while H1, the entry this decision counted, has never masked**. My verbatim-function probe also accepts this state. Both entries can have started while INTCTL was enabled; at most two handlers overlap.

H1 can subsequently mask behind that enable. This is temporary: the next pass sees H2's additional entry and records want = 2, waiting for both completions, or quarantines intentionally. NOTE:499 already acknowledges this exact distinction. The comment at HDA:1383 and the checklist's stronger formulation should therefore say eventual re-arm after the final outstanding mask, with the finite/no-wrap and scheduling premises. An actual completed-prefix guarantee would require more than an aggregate count. Today's BSP-directed MSI (kernel/src/drivers/pci.rs:799) and interrupt-disabling CTRL lock (kernel/src/sync/irqsafe_mutex.rs:45) serialize the product handler/service; the witness concerns the concurrent scope intentionally modeled and tested here.

**5. Static ownership — CLOSED.**

CTRL is one Option<Controller> (HDA:617); init selects the first supported function and calls bring_up once (HDA:933, HDA:967). A single static target and UNMASKED total are appropriate. Runtime target mutation is serialized by CTRL; bring-up initialization occurs before service operation. Relaxed target accesses are sufficient under that ownership. No Controller field or offset changes. A future multi-controller implementation would need per-controller accounting; this implementation does not claim it.

**6. Models — bounded results CLOSED; quarantine-pass metric wording OPEN.**

I reproduced the matched totals exactly:

| Policy | Paths | Unequal deliveries | Unequal verdicts | Unequal final quarantine | Unjustified enables | Uncovered enables |
|---|---:|---:|---:|---:|---:|---:|
| Single gate | 1,651,976,645,102,784,000 | 0 | 0 | 0 | 0 | 0 |
| Two gates | 1,651,976,645,102,784,000 | 234,178,452,859,619,940 | 1,635,370,153,838,307,600 | 304,140,020,967,006,000 | 1,215,870,747,563,008,320 | 1,313,486,015,304,960 |

Three handlers, both BCIS initial cases, optional FIFOE and four interleaved passes are present (MODEL:422, MODEL:614, MODEL:665); eventual cleanup adds four passes (MODEL:622). The gate is reconstructed using the actual StormGate (MODEL:37). Entry snapshots, consume, verdict/clear/target and completion checks correspond to the product operations (MODEL:485), with no drain/answer/playback progress. Handlers' common summary/leaf/W1C/OR steps are at MODEL:571. Admission ignores INTCTL, intentionally supplying identical steps rather than modeling two independently generated interrupt streams.

**Metric discriminator:** unequal_quarantine compares only the terminal booleans (MODEL:636), not first-quarantine pass numbers. Replaying A through this exact Matched::service yields first quarantine on base pass 3 and two-gate pass 4, but unequal_quarantine = false at the end. I ran that replay. NOTE:533's description of this metric is inaccurate. The single gate's zero *unequal verdicts* does establish equal quarantine passes within this model, because verdicts are compared at each shared step (MODEL:549). This reporting defect does not invalidate that stronger zero result.

Enable coverage is many-to-one: base_since_fix is a boolean, so one delayed write covers several prior decisions (MODEL:554, MODEL:695). It is not equality of enable counts. The matched model also collapses the shadow swap plus hardware read and the decision/clear/deferred check into larger steps. It has immediate device operations, no UNMASKED path, no counter boundary, no stop/restart, no scheduler fairness or general weak-memory model, and no proof of timing equality.

Mask results also reproduce exactly:

| Form | Paths | Running and left masked |
|---|---:|---:|
| Fixed | 102,585,655,833,641 | 0 |
| Off | 402,532,696,807,630 | 136,718,836,395,908 |
| No read-back | 16,925,361,252,207 | 2,967,774,297,357 |
| No early-return credit | 37,953,928,927,996 | 28,695,235,969,535 |

Normal entry/mask/read-back/publication steps match the handler's order (MODEL:209); per-producer posted-write queues and an empty-queue read-back enforce completion (MODEL:214, MODEL:254). The model explores three ordinary entries **plus** one stray, and four interleaved passes followed by six cleanup passes (MODEL:247, MODEL:287). The stray atomically increments both entry and UNMASKED, abstracting away the real gap and lifecycle prerequisite for seeing zero MMIO. It is useful completion accounting, not a full bring-up/stop model. There is quarantine but no stop/recovery protocol, status tail, stream startup writer, counter wrap, or physical interconnect model. enabled_after_quarantine = 0 in all forms measures issuing an enable after quarantine, not when a previously posted write lands. Entry admission and EOI/topology are abstractions. These limitations explain why the bounded results do not establish items 2/4's stronger assertions.

**7. Product text — CLOSED, independently built.**

Built base, off and fixed release kernels for both feature sets, with the pinned toolchain, fixed NEO_BUILD_ID=relay1041, and from kernel/:

    cargo rustc -Zjson-target-spec --release --locked --features <features> -- -Zlocation-detail=none

Compared demangled disassembly by function, retaining non-address immediates and structure/stack/register displacements. Normalized only relocated absolute/RIP-relative addresses and their symbolic address annotations, branch target addresses/offsets, symbol hashes and trailing int3 padding. No whole-image byte-equality claim.

| Configuration | Functions compared | Off differs | Fixed differs |
|---|---:|---:|---:|
| default + audio-hda | 1,138 | 0 | 3 |
| default + audio-bringup-capture | 1,178 | 0 | 3 |

In both fixed builds the only changed functions are audio_hda_interrupt_body, kernel::drivers::audio::hda::service_thread, and _kernel_start. In _kernel_start the sole added instruction is the REARM_WANT store, movq $0xffffffffffffffff, immediately before the Running state store, movb $0x4 (HDA:1242). No Controller method or capture::discover differs. APIC/PCI retargeting remains test-gated; off mode removes UNMASKED/read-back/deferral. This closes the earlier eight/nine-function finding.

**8. Capture scenario evidence — CLOSED as evidence of a pre-existing assertion path; the lost head panic remains unattributed.**

The 60 alternated four-CPU runs per revision are the dispatch/Seat O's evidence, not my runs: head 60 pass; base 59 pass and one capture.rs:600 panic. The earlier head result is 18 pass and one panic with no retained log (NOTE:636). I did not rerun QEMU and cannot assign that lost panic a cause.

The changed service function can still reach that assertion through service_pass -> capture::pass -> step -> stage_period (HDA:1349; kernel/src/drivers/audio/hda/capture.rs:431, :523, :600). The new deferred-enable body itself neither calls capture nor changes its queue/buffer. Its position is after capture in the pass. Nevertheless changed interrupt/read-back timing can affect later passes, so absence of a panic instruction in deferred_enable is not proof that it cannot expose an existing timing-sensitive failure.

There is a concrete independent base path: the lose control arms debug_lose_period (kernel/src/test_harness.rs:5194); stage_period pushes a period, then debug_lose subtracts 480 staged frames without removing the 1,920 corresponding bytes (capture.rs:599, :603; kernel/src/drivers/audio/abi_logic.rs:693). With no reader between five completed periods, the real CaptureQueue and ByteRing replay yields:

| Period | Queue staged frames after injection | Staging bytes | Bytes pushed |
|---|---:|---:|---:|
| 1 | 0 | 1,920 | 1,920 |
| 2 | 480 | 3,840 | 1,920 |
| 3 | 960 | 5,760 | 1,920 |
| 4 | 1,440 | 7,680 | 1,920 |
| 5 | 1,920 | 7,680 | 0 |

period_done admits the fifth period from the ledger (abi_logic.rs:738), while ByteRing::push clamps to free space (abi_logic.rs:543), violating the assertion's expected 1,920 bytes. I ran this replay using the unchanged real queue/ring code. It demonstrates reachability without any re-arm change, not attribution of either recorded panic. The base failure and this mechanism justify tracking that capture-control issue separately; the 60/60 result does not prove impossibility on head.

**9. B-28 — CLOSED as retained backlog and reproduced base counts.**

The base side loses the optional FIFO error on 55,357,784,807,870,947 paths and delivers it **at least twice** on 1,393,551,703,206,737,200 paths, reproduced for both policy comparisons. MODEL:639 tests zero and MODEL:640 tests >= 2; NOTE:542's “twice” is shorthand for duplicates, not an exactly-two tally. “Same for every policy” refers to the common base side; two-gate deliveries demonstrably differ. Single-gate deliveries equal that base side on the modeled common schedules.

The real-atomic lost/duplicate replays still produce 0/2 (MODEL:907, MODEL:924). Both ignored exactly-once tests fail when explicitly run (MODEL:735, MODEL:945). B-28 remains recorded in origin/main's docs/BACKLOG.md:33. These are reachable known failures, not zero violations or a claim that this change implements exactly-once status ownership.

**Prior-art/pitfall check — consultation PRESENT; OPEN for stale design wording.**

NOTE:93 supplies the required CP consultation and provenance for unlanded rows. Direct INTCTL access, boot/service separation, serialized enabling writers, current stream-bit preservation, and the bounded lock-free/print-free handler agree with the code. The off-cell contract at NOTE:106 is correct. The historical CP-75 and CP-122 rows (NOTE:101, NOTE:104), and teardown paragraph (NOTE:110), still describe changing the gate's count or consuming a MASKS delta. The redesigned gate demonstrably reads IRQS at HDA:1329; on the out-of-order witness in item 4 it is the extra entry, not a newly consumed mask delta, that creates the later Rearm. The latest section explicitly supersedes the old design, but the consultation table should be updated to that design too. This is a documentation correction, not a renewed two-gate product defect.

**Validation/provenance.** Original host suite: 143 passed, 2 ignored; exact mask/matched tallies above reproduced. Ran both ignored tests explicitly: both fail as documented (the expensive model test in release). Ran independent verbatim deferred-enable boundary/order probes, a Matched::service quarantine-pass replay, and the real capture queue/ring replay. Six release product builds and four normalized comparisons passed with the results above. git diff --check d76c8fec1 42269a2ed passed. No tracked product/model source was modified for probes. Semantic search was unavailable; used direct reads and exact-symbol searches. No QEMU, silicon, separate scenario-feature build or close-gate run; reported scenario results remain Seat O's.

Cleanup: removed relay-created .relay-1041 and .relay-1041-base worktrees after cargo clean in each, including their temporary probes, logs, disassembly and saved binaries; removed the relay's temporary extracted-source file and pruned worktree metadata. No pre-existing files or output were removed.

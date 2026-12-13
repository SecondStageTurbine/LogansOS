<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 852: T0c THINK r4 reread

Reviewed `docs/THINK-2026-12-07-ot128-t0c-hardware-facts.md` on `backup/ot128-t0c-think` at exactly `70c7d0b08`, one commit after `7fa87eb3e`. References to THINK below mean that file at that commit; supporting kernel references also use that commit. Read the standing dispatch, relay 852, both earlier RETURNs, the r3-to-r4 diff, and the AP bring-up pitfall classes.

| Dispatch item | Verdict |
|---|---|
| 1. Admission linearization, initializing/late APs, discriminator | **OPEN in part.** The feature-publication race is closed. Late-AP registry cleanup and the unconditional init-hang claim remain open. |
| 2. Durable owner question and 14-row table | **OPEN in part.** The named question/count sequences are closed. Complete-boot reset rows omit the simultaneous fact-change transaction. |
| 3. Keys and tests agree with the table | **OPEN in part.** Storage and row coverage agree; cut recovery and the lifecycle cases below need explicit test coverage. |
| 4. Earlier closures | **CLOSED**, with the original source survey still owed by the build dispatch. The new table-composition issue is identified separately below. |

## 1. Admission and AP lifecycle

**CLOSED: linearization and recorded features.** THINK §2.3 (`:87`–`:98`) uses one monotonic word. If an AP's successful CAS precedes `fetch_or(CLOSED)` in that word's modification order, the returned word contains its bit. If the freeze precedes the CAS, a CAS using the old open value fails; the loop must inspect CLOSED on every retry and halt, never retry by setting a bit in a closed word. Thus no successful admission can occur after the freeze. The feature-slot store precedes the releasing CAS; the acquiring freeze observes it, including through intervening AcqRel admission RMWs. Every counted AP has published its record. A rejected late AP may write its own feature slot, but that slot is not included. The BSP is counted separately. The later Release/Acquire frozen flag (`:112`) publishes the resulting tuple to v2 readers.

**CLOSED for instruction compatibility:** an admitted AP delayed after its CAS is already in the intersection. When it eventually runs, it cannot invalidate the load check in §2.5 (`:149`–`:160`). Dropping the stored-feature guard is justified by this execution-set constraint. B is admission, not readiness: keep the existing ready masks for scheduling/shootdowns. In the supporting kernel, `kernel/src/sched/scheduler.rs:488` installs the scheduler, signals ready, enables interrupts, records live features, then marks shootdown-ready; the new admission bit must not replace those readiness conditions. CP-27 (`docs/concurrency-pitfalls.md:1060`) and CP-29 (`:1113`) explain why these are separate promises.

**OPEN 1a: late halt does not specify cleanup of state the BSP already published.** THINK `:89`–`:94` specifies `APS_LATE` plus `halt_forever`, before the AP's per-CPU init. This avoids a half-created scheduler and leaves its shootdown-ready bit false. However, `kernel/src/arch/x86_64/smp.rs:200` registers the AP's LAPIC ID before launch. The existing rejected-AP cleanup is performed by the BSP inside the bring-up loop (`:261`–`:265`), not by `halt_forever`. The freeze is after that loop returns, and the late path increments a different counter.

Concrete sequence: BSP registers AP 3; AP 3 is held before admission; bring-up times out and returns; freeze excludes AP 3; AP 3 resumes, increments APS_LATE, and halts before installing its IDT. Its registry entry remains. Later `cpu_stop::stop_others` targets every registered CPU (`kernel/src/arch/x86_64/cpu_stop.rs:83`), waits for its acknowledgment, and escalates to an NMI (`:107`) on a CPU without the kernel IDT. This is precisely CP-108's third trap (`docs/concurrency-pitfalls.md:4789`). Specify who unregisters excluded launched APs and when, including an AP that never resumes. Merely calling the same halt function does not inherit the rejected-AP cleanup.

**OPEN 1b: “hangs in init ... costs speed and never correctness” is too strong.** THINK `:99`–`:101` establishes feature safety, not arbitrary init-failure recovery. Concrete sequence: AP wins admission, enters per-CPU slab/scheduler allocation, wedges while holding the global allocator lock, and never signals ready; BSP times out, freezes, then another CPU allocates and waits on that lock. CP-29 explicitly records this limitation, as does `smp.rs:224`. The new admission protocol does not cause that existing failure, but cannot claim to recover it. Narrow the claim to feature safety and distinguish a delayed AP from a wedged initializer holding shared resources; preserve the ready-mask and serialized-init guards. This need not expand T0c into general recovery from a wedged CPU.

**CLOSED as the specified late-admission discriminator:** THINK §5 (`:418`–`:423`) holds an AP before CAS, releases it after freeze, checks APS_LATE/readiness/exclusion, completes a fork-join job without it, and requires the open-admission control to fail. That catches the original relay-838 race and an unclaimed work-slot wait. It does not catch 1a (registry membership) or validate the post-CAS initialization case. Add registry exclusion and a delay after successful admission: the AP is included in B/features but not used as a ready/shootdown target prematurely. These are specified tests, not results I ran.

## 2. Owner state: all 14 rows

THINK §2.5 (`:166`–`:200`) now represents the question durably in CoreRun and evaluates boot classification once. The state/count/admitted-count fields fit Raw32. Walk of the reachable states:

| Row | Check |
|---|---|
| 1 | Normal + complete stays Normal; explicitly delegates other fact changes to §3.4. “Nothing” should mean no core question, not suppression of a hardware notice. |
| 2 | Normal + refined raises the maximum, records frozen features, clears speed; it does not require owner permission to restore available cores. |
| 3 | First degraded boot starts Counting(b,1), without changing the normal facts or choice. |
| 4 | Counting(b,0) or Counting(b,1) advances once per matching boot; n+1<3 excludes the threshold case. |
| 5 | Counting(b,2) becomes durably Asked(b) on the third matching boot. |
| 6 | A different degraded B starts a new run at 1. |
| 7 | Complete/refined resets Counting; correct for CoreRun, but the complete arm omits row 1's other-fact writes (below). |
| 8 | Asked + matching degraded boot stays Asked with no write; an unanswered question survives boot 4 and every subsequent matching boot. |
| 9 | Different degraded B withdraws the old question and starts the new count at 1. |
| 10 | Complete/refined withdraws Asked; same missing complete-boot fact writes as row 7. |
| 11 | Only owner acceptance in Asked with B=b lowers the same-A maximum; maximum, features, zero speed and Normal are written together. |
| 12 | Mismatching acceptance in Asked writes nothing. Under frozen B and boot-first classification this is a defensive, unreachable ordinary path. |
| 13 | Decline becomes Counting(b,0); the next three matching degraded boots produce 1, 2, Asked. No immediate re-question and no lowering of facts. |
| 14 | A change resets the run and the baseline, with the ordinary hardware-change transaction; this takes precedence over classification against the old A. |

The previously named no-answer, changed-count, decline, complete/refined reset, and changed-A cases are therefore closed **for CoreRun itself**. No specified transition silently accepts a lower same-A normal count. The text now correctly asks about repeated observations rather than asserting a dead core (`:162`, `:212`).

**OPEN 2a: rows 7 and 10 omit a simultaneous complete-boot identity change.** Unlike row 1, their Written column (`:193`, `:196`) writes only CoreRun for a complete boot. Concrete sequence: stored A=max=16 with features F; a degraded boot leaves Counting(14,1) (or three leave Asked(14)); next boot has A=B=16 but frozen features F' different from F. Row 7 (or 10) resets CoreRun and writes nothing else. Following that write set retains F and its measured speed and creates no pending feature-change notice, contrary to §§2.5 and 3.4. Following §3.4 instead requires additional writes not in the table. Carry row 1's ordinary complete-boot fact/notice/speed changes into both rows, in the same record. This is a specification inconsistency, not an observed implementation failure. The core-question reset and ordinary identity comparison must compose.

**Note, not a demonstrated ownerless commit:** after row 9 or 10, a delayed answer arrives in Counting or Normal, not Asked, so row 12 cannot handle it. The table has no answer rows for those states. State explicitly that answers without a current matching question are ignored, including duplicate acceptance/decline. The existing rows authorize no write in those cases; I do not infer an unsafe write from the omission.

## 3. Storage and tests

**CLOSED:** §4's CoreRun key (`:357`) represents all three states, including a persisted Asked and decline's zero count, and names the same two update points and one-record transition rule as §2.5. §5 (`:384`–`:392`) calls for every row and explicitly includes all four cases missing in relay 838, plus acceptance followed by recovery. The model-choice setting remains outside these transitions.

**OPEN:** row-only tests must include the simultaneous feature-change inputs of 2a and the AP lifecycle assertions of item 1. Otherwise the tests can agree with the table while preserving its omissions.

**OPEN: the advertised cut test is only an encoding test.** §5 (`:393`–`:394`) checks one encode of the before/after records. It does not apply a torn write or recover through the two-copy selector. The storage mechanism supports the intended guarantee: `userland/settings-core/src/lib.rs:388` checks the checksum, `:449` selects the newer valid copy, and `:472` plans the write to the other copy. Existing `userland/settings-core/src/tests.rs:330` already supplies a torn-write model. Reuse that model with T0c's multi-key transitions. Concrete test: start with Asked(14), max=16 and nonzero speed; accept (row 11); interrupt replacement of the inactive record at each prefix/mixed-old-new boundary, recover both copies, and require either the whole old Asked/max/features/speed tuple or the whole new Normal/14/features/0 tuple. Repeat for threshold, decline and resets. Encoding intact records alone would also pass if a future caller overwrote the active copy, which a cut would destroy. This is a missing discriminator, not a claim that settings-core currently tears valid records.

## 4. Earlier closures and prior art

The relay-830/838 closures remain: §2.7 (`:237`–`:267`) retains the independent 56-byte layout and seven refusal classes; §2.6 (`:217`–`:235`) excludes RAM from identity and checks current fit; §§3.4–3.5 (`:311`–`:339`) retain explicit acknowledgment, durable pending notices and net-change merging; §4 (`:359`–`:370`) retains the WM/client write boundary. The new table must invoke those existing notice rules as described in 2a; their own definitions have not regressed. The earlier publication pass remains supported by §2.3's frozen flag, and the decision restatements remain in §7 (`:442`).

Consulted CP-26/27/29 and CP-108 for publication, readiness, init-lock and rejected-CPU cleanup hazards. The THINK's prior-art section is present (§6, `:427`–`:440`); the Microsoft/systemd source survey, with licence/date details for code read, remains explicitly owed by the build dispatch, exactly as relay 830 left it. I have not promoted that outstanding survey to a pass or claimed fresh external-source verification.

Validation: fetched origin, inspected the exact document/diff and supporting source, manually walked the table and the interleavings above, and checked the RETURN diff. Semantic search was unavailable; used direct file reads. This is a design review: no build, QEMU, host KAT, power-cut experiment or close-gate was run, and no seat-reported test result is claimed as mine. Only this RETURN is changed.

Removed: none; no throwaway checkout/worktree or build output was created for this relay.

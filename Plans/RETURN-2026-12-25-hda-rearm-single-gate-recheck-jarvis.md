<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-126 single-gate re-arm recheck — relay 1050

**Verdict: product findings CLOSED at the stated conditional scope; wording item OPEN, docs/comments only.** The counter repair, eventual re-arm and corrected quarantine metric close the substantive relay-1041 findings. I cannot say every checklist item closes: several live comments still contradict the corrected design. No additional product defect is demonstrated by those wording issues.

Reviewed exactly `1193d0ab1` on `claude/ot126-hda-rearm-race`, range `42269a2ed..1193d0ab1`, against base `4834bae87`. Product/model changes are `2d6f60616`; `a6bd00e9f` and `1193d0ab1` change only the note. RETURN starts from `origin/main` at `f9cab1982`, with only this file changed. References below are at the reviewed head. HDA = `kernel/src/drivers/audio/hda.rs`; LOGIC = `kernel/src/drivers/audio/hda_logic.rs`; MODEL = `tools/audio-hda-logic-tests/src/rearm_model.rs`; NOTE = `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md`.

**1. Counter boundaries and ownership — CLOSED under the explicit distance bound.**

HDA:148 uses a separate AtomicBool, HDA:1243 clears it before Running, and HDA:1376 stores the target before arming. HDA:1402 checks armed/Running, loads want, acquires both completion totals, calls the product predicate, disarms, then writes current `ctrl.intctl`. LOGIC:1186 computes `(done.wrapping_sub(want) as i64) >= 0`: equality and forward distances below 2^63 are due; backward distances below 2^63 are not. Exactly half a ring is outside the contract.

Permanent boundary A (MODEL:379) accepts armed want=done=u64::MAX and rejects the unarmed case, while asserting the old sentinel fails. Boundary B (MODEL:391) rejects want=0/done=u64::MAX, accepts done=0 and 1, and asserts the old unsigned comparison wrongly accepts the incomplete state. MODEL:403 samples both directions through distance 2^63-1 at seven positions, including wrap. This is useful boundary coverage, not exhaustive enumeration of all u64 values. Both models call the actual predicate (MODEL:198 and MODEL:704), rather than copying it.

There is no concurrently executing product `deferred_enable` between the target and flag stores: its sole call is HDA:1383 in the same service pass, whose caller holds CTRL at HDA:1493. Another lock holder cannot observe the pair half-updated. The interrupt handler touches neither field. Relaxed accesses suffice under that ownership; this pair is not a standalone lock-free publication protocol. Bring-up's clear is outside CTRL, but occurs once before service starts (HDA:932, HDA:1420; `kernel/src/main.rs:899` and :960), before publishing the controller at HDA:1245. Thus no bring-up/service race exists in this lifecycle. This does not establish safety for a future concurrent hot-restart API.

The numeric prerequisite remains explicit. The stronger explanation that the saved target and completion total differ by at most currently in-flight handlers is false; see wording item 4. That does not invalidate the predicate under the requested less-than-2^63 premise.

**2. Ordering witness and eventual claim — CLOSED at the stated scope.**

MODEL:440 is the requested permanent replay through the mask model's own operations: H1 enters; service snapshots 1; H2 enters and completes its mask; want=1/done=1 enables while H1 remains before its mask (MODEL:489). H1's mask then lands. The next pass observes H2's entry, installs want=2 and waits (MODEL:495); after H1's read-back/publication, the following pass re-arms (MODEL:502). The new `deferred_enable` comment at HDA:1386 and NOTE:509 explicitly describe aggregate completion and eventual recovery, not a completed prefix.

For every reachable state of the fixed mask model, every completing continuation followed by scheduled cleanup leaves the controller either deliberately quarantined or re-armed after the last mask. This is an eventual property, not a claim that every intermediate state is enabled. A pending target becomes due when its entries finish. If a later completion substitutes for an earlier one and the target is cleared prematurely for that earlier entry, that later entry also advances IRQS beyond the snapshot. A subsequent nonzero delta must Rearm or Quarantine; if Rearm happens before the final completion, its target remains pending. Repeating this argument over the finite entry set leaves a final pending or completed enable after the final mask. The mask model includes posted per-producer writes and requires read-back before completion publication (MODEL:209); it drains writes and supplies six later passes at MODEL:278. Its finite terminal test is MODEL:334. Scheduling, finishing handlers/read-backs, eventual posted-write delivery and the numeric bound are premises, not properties proved for arbitrary hardware execution or infinitely many new arrivals.

The enabled window with H1 still unmasked adds no status loss/duplication relative to the base **on the same supplied handler/service/status/progress steps**. The base also enables without waiting for H1. The fix changes neither the gate inputs, status consumption, Rearm shadow clear, nor handler acknowledgement/shadow tail (HDA:1300, :1330, :1358, :1361). The matched model checks delivery equality on those shared steps. Its existing B-28 loss and duplication remain reachable on both sides; the window is not an exactly-once guarantee. Independent real-time device-event traces can produce different interrupt arrivals during deferral, so neither model proves identical outcomes on identical wall-clock stimuli. That limitation was already explicit in relay 1041 and NOTE:592; it is not a reopened single-gate defect.

**3. First-quarantine metric — CLOSED.**

Each side now retains `quarantined_at`, set with `get_or_insert(pass)` at MODEL:698; the shared pass increments at MODEL:728, including cleanup passes. MODEL:800 compares the two Options, distinguishing different first passes and one side never quarantining. This fixes the old terminal-boolean metric. The single-gate assertion is MODEL:871. Results are recorded below.

**4. Wording and pitfall consultation — OPEN, limited to the following corrections.**

The required consultation section is present at NOTE:93. I checked its cited trap descriptions, including CP-123 at `ea24e440d` and CP-124 at `0b6a8b20e`. Updated CP-75/122/124 correctly describe the unchanged entry gate, current stream-bit mask and aggregate completion. Direct INTCTL access, boot/service separation and bounded lock-free handler agree with the product. The first-quarantine and “at least twice” wording at NOTE:547 and :556 is corrected. Remaining concrete contradictions:

- **HDA:1365 still says enable waits until “every entry this decision counted has masked.”** The permanent MODEL:440 replay disproves that exact text: Running, want=1, IRQS=2, MASKS=1, H1 before its mask, H2 completed; enable is written. Replace it with the aggregate-count/eventual wording already used at HDA:1388. NOTE:115 similarly says enable waits until “the entry's mask is counted”; use aggregate wording there too. This is the original per-entry claim surviving at other locations, not a new algorithm failure.
- **HDA:596 still describes `seen_irqs` as MASKS in fix mode.** Concrete state: one handler has entered but not masked, IRQS=1/MASKS=0; HDA:1330 sets seen_irqs=1 in both modes. The field comment should say IRQS in both modes.
- **LOGIC:1185 and NOTE:505 claim want/done differ by at most currently in-flight entries.** Concrete concurrent schedule: service snapshots want=1, then H1 and H2 both finish before the deferred check; done=2 and no handlers remain in flight. The distance is 1, not at most 0. The saved target may lag later completed entries; retain the explicit less-than-2^63 assumption without deriving it from current in-flight count alone.
- **NOTE:524 says bring-up clears REARM_WANT.** With stale want=7/armed=true, HDA:1243 leaves want=7 and clears armed=false. The stale target is correctly inert, but the note must name REARM_ARMED.

These require documentation/comment changes only. I have not changed the reviewed branch.

**5. Product kernel text — CLOSED, independently rebuilt.**

Built base `4834bae87`, off mode and fixed `1193d0ab1` for both default + `audio-hda` and default + `audio-bringup-capture`, using the pinned toolchain and `NEO_BUILD_ID=relay1050`. From each kernel directory: `cargo rustc -Zjson-target-spec --release --locked --features <features> -- -Zlocation-detail=none`; off adds `audio-hda-rearm-on-entry`.

Compared demangled disassembly by function, retaining non-address immediates and stack/structure/register displacements. Normalized relocated absolute/RIP-relative addresses, branch/call target addresses and annotations, symbol hashes and trailing int3 padding; no whole-image byte-equality claim.

| Configuration | Functions compared | Off differs | Fix differs |
|---|---:|---:|---:|
| default + audio-hda | 1,138 | 0 | 3 |
| default + audio-bringup-capture | 1,178 | 0 | 3 |

Both fixed builds differ only in `audio_hda_interrupt_body`, `kernel::drivers::audio::hda::service_thread` and `_kernel_start`. The latter adds precisely `movb $0x0` to REARM_ARMED immediately before `movb $0x4` to the state (source HDA:1243). The service emits the target store followed by the byte armed=true store (HDA:1376), then the guarded distance check and byte disarm. No Controller layout change or extra differing function. This independently confirms NOTE:690, rather than relying on Seat O's figures.

**Validation and limits.** Ran `cargo test -p audio-hda-logic-tests --release -- --nocapture`: 147 passed, 2 ignored. Both boundaries, the distance samples, the ordering replay and all non-ignored model tests passed. Did not rerun the two ignored B-28 failures in this relay; their known-failing status remains explicit.

Reproduced the fixed mask model's 102,585,655,833,641 terminal paths, zero stuck Running outcomes and zero enable instructions after quarantine. Its off/no-read-back/no-early-return-credit controls still give respectively 136,718,836,395,908 / 2,967,774,297,357 / 28,695,235,969,535 stuck outcomes. Reproduced 1,651,976,645,102,784,000 matched paths per policy: the single gate has zero unequal deliveries, verdicts, first-quarantine passes, unjustified enables and uncovered enables. Two-gate first-quarantine inequality is 318,748,517,585,859,480. Base loss/duplicate tallies remain 55,357,784,807,870,947 / 1,393,551,703,206,737,200 (duplicates mean at least two), matching the note. These are bounded model results with the abstractions stated in item 2, not physical execution counts.

`git diff --check 42269a2ed 1193d0ab1` passed. Semantic search was unavailable; used direct reads and exact-symbol searches. No QEMU, silicon, scenario-feature builds or close-gate run; NOTE:682's scenario results are Seat O's, not mine.

Cleanup: after pushing this RETURN, remove the two clean throwaway worktrees `.relay1050` and `.relay1050-base`, their build outputs (cargo clean in each), prune worktree registrations, and remove this relay's local comparison scripts, disassemblies and logs; no pre-existing files or outputs are removed.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1007 — HD Audio re-arm race note — Chad

**Verdict: FAIL; the note is not ready for the build.** Checks 1–4 and 6 pass as design checks; check 5 fails: the required pitfall-bank consultation and per-entry discriminators are missing. Correct the consequence wording described in check 1 as well.

Reviewed `claude/ot126-hda-rearm-race` at exactly `b926c610b59fb2407e807542d0a29a7c8fd397ca`, after checking out that branch. Its tip matched the requested commit. The range from audio-stack head `4834bae87` contains `387241073` (the note) and `b926c610b` (the off-mode section), changing only `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md`. All source line references below are to that reviewed commit, not the RETURN branch's base. This RETURN starts from fetched `origin/main` and changes only this file.

## 1. Race and consequence — PASS on the race; correct the impact wording

Note §“The defect,” `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:8`, matches the entry-before-mask ordering in `kernel/src/drivers/audio/hda.rs:1245` and the service's entry-count consumption at `kernel/src/drivers/audio/hda.rs:1288`.

Take a running MSI controller, no other interrupt entries, and an unquarantined gate below its fruitless limit:

| Step | Handler, CPU A | Service, CPU B |
|---|---|---|
| 1 | Increment `IRQS`; pause before the mask. | |
| 2 | | Load the new `IRQS`; save it in `seen_irqs`; delta is 1. |
| 3 | | Drain/poll; `StormGate::observe` returns `Rearm`; write enabled INTCTL. |
| 4 | Write INTCTL=0, increment `MASKS`, acknowledge, publish `PENDING`, return. | |
| 5 | | Subsequent passes see delta 0 and return `Idle`, leaving INTCTL=0. |

The enabling write is `kernel/src/drivers/audio/hda.rs:1322`; zero delta returns Idle even if progress is true at `kernel/src/drivers/audio/hda_logic.rs:1249`. `PENDING` does not trigger a re-arm. A posted mask landing after the service's enable is another realization of the same bad order.

The demonstrated consequence is persistent loss of controller interrupt delivery, until another enable such as playback START (`kernel/src/drivers/audio/hda.rs:1933`). This trace alone does **not** establish a stalled stream, lost audio period, or interrupt storm. Playback continues polling position (`kernel/src/drivers/audio/hda.rs:2180`), capture does likewise (`kernel/src/drivers/audio/hda/capture.rs:501`), and the service always sleeps a tick between passes (`kernel/src/drivers/audio/hda.rs:1377`). The handler has no service wake operation. Verb callers already poll for responses (`kernel/src/drivers/audio/hda_logic.rs:515`). Thus the note's “interrupt-driven latency is lost” claim at `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:34` is unsupported by this code: that interrupt-driven service latency does not exist here. Observable effects are the masked interrupt path and frozen IRQ diagnostics/storm sampling; no specific audible symptom is proven.

## 2. Fix, reset, stop and close — PASS for the proposed ordering change

Note §“The smallest fix,” `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:39`: require **mask write → completed INTCTL read-back → Release publication of MASKS → Acquire observation → service enable**. The atomic order alone is not a device-write flush. Before publication, the service cannot consume this handler's mask credit; a following pass consumes it. After publication, this handler's mask has already reached the device and cannot subsequently overwrite that enable. Retaining a separate entry counter also preserves diagnostics for an entry finding MMIO=0.

I checked these lifecycle cases against the existing guards, which the proposal leaves intact:

- **Stream reset/START:** `with_slot` holds CTRL (`kernel/src/drivers/audio/hda.rs:2231`); stream programming clears RUN, handshakes SRST, programs registers, and leaves RUN clear (`kernel/src/drivers/audio/hda_logic.rs:1115`). It does not reset the global IRQ counters or INTCTL. Service re-arm also holds CTRL (`kernel/src/drivers/audio/hda.rs:1401`). If a pending handler masks after `hw_start` enables INTCTL, its later MASKS publication remains credit for the next service pass; the original consumed-entry hole does not recur.
- **Controller stop/quarantine:** stop holds CTRL (`kernel/src/drivers/audio/hda.rs:1432`), masks INTCTL and disables MSI (`kernel/src/drivers/audio/hda.rs:714`), then publishes Stopped or Quarantined before releasing CTRL. Service checks Running under the same lock both before the pass and before the gate (`kernel/src/drivers/audio/hda.rs:1405`, `kernel/src/drivers/audio/hda.rs:1312`). A late count cannot re-enable a stopped controller. A handler which previously loaded nonzero MMIO may still touch mapped registers; it never dereferences released DMA spans. A later entry finding MMIO=0 returns before the proposed read-back (`kernel/src/drivers/audio/hda.rs:1246`).
- **Stream STOP/close:** STOP clears RUN and leaf interrupt enables, removes the stream's bit from `ctrl.intctl` (`kernel/src/drivers/audio/hda_logic.rs:1157`, `kernel/src/drivers/audio/hda.rs:2004`). Last-handle release kills authority without hardware access (`kernel/src/drivers/audio/stream.rs:92`); service tears down a dead playback stream before the gate (`kernel/src/drivers/audio/hda.rs:2127`). Capture has the same bit removal and teardown order (`kernel/src/drivers/audio/hda/capture.rs:310`, `kernel/src/drivers/audio/hda/capture.rs:439`). A pending interrupt can cause a controller re-arm using the updated mask, but cannot restore the closed stream's bit or RUN. Controller CIE remaining enabled after a stream closes is intentional.

This is a proof about mask/re-arm ordering. MASKS publication still precedes leaf acknowledgements (`kernel/src/drivers/audio/hda.rs:1256`); it does not certify that the entire handler has finished. The old path already allowed service/acknowledgement overlap. Do not extend this pass into a claim that all status-transfer or stream-generation races have been eliminated.

## 3. Handler locks and I-14 — PASS

Note §“What doesn't change” and alternatives, `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:48` and `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:62`: the proposed product operations add one MMIO read and atomic ordering, no lock. The complete handler at `kernel/src/drivers/audio/hda.rs:1244` takes neither CTRL nor a governance lock. CTRL remains service/syscall-only at audio level 29, above governance levels through 28 (`kernel/src/sync/mod.rs:50`, `kernel/src/sync/mod.rs:69`). This preserves I-14(a)'s isolation. The bounded test-only spin is not a product lock; its scheduling requirements are below.

## 4. Feature off and deterministic control — PASS as a design contract

Note §“The off mode,” `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:85`, explicitly restores the IRQS delta, absent read-back and Relaxed MASKS increment, matching `kernel/src/drivers/audio/hda.rs:1288` and `kernel/src/drivers/audio/hda.rs:1255`. It requires normalized disassembly equivalence for both named non-test images and a separate failing `audio_hda_rearm_race_off` cell. This is stronger than merely turning off the driver. These features/cells are proposed, not implemented at this docs-only commit.

**The control can be deterministic.** Use the seam at `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:65` to hold the handler after entry publication and before masking; let a service pass on another CPU finish; then release the handler and observe completed masking plus subsequent passes. With the fix off, that pass must consume the entry and issue its enable before the handler masks. With the fix on, it must not consume an unpublished mask; the next pass must re-arm.

Implementation requirements: use a distinct-CPU rendezvous; make the service's completion handshake independent of its MASKS delta (IRQS may still be sampled diagnostically); ensure the verb sender releases CTRL so the service can enter; bound the IF=0 wait with a source that advances there, not a timer interrupt on that CPU; and reject seam timeout as a setup failure. Exclude other IRQ producers and STARTs until the observation completes. A same-CPU service behind the held handler cannot complete this rendezvous. Also wire default feature selection so an explicit off build can still contain `audio-hda`; an unconditional Cargo dependency from `audio-hda` to the fix feature would defeat that requirement.

## 5. Pitfall-bank consultation — FAIL

There is no consultation section anywhere in the 124-line note. The only CP citations are CP-124 at `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:4` and `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:122`, without its discriminator. CP-122 and CP-123 are not named at all. Listing existing cells under §“Its test” (`Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:78`) does not map them to bank entries or explain which property each guards.

The branch's bank includes CP-72's lost interrupt/recheck rule (`docs/concurrency-pitfalls.md:3482`), CP-75's mask/service/unmask discipline (`docs/concurrency-pitfalls.md:3593`), CP-76's writer-phase ordering (`docs/concurrency-pitfalls.md:3622`; explain the distinction from HDA's direct registers), CP-116's pre-service self-mask (`docs/concurrency-pitfalls.md:4943`), and CP-122's revoke/publication boundary (`docs/concurrency-pitfalls.md:5008`). It contains no CP-123 or CP-124 entry at this pinned revision; the note cannot substantiate “recorded in CP-124” from its own branch. Supply a precise reviewed source revision for those entries or carry the missing entries forward before relying on them.

Concrete omitted cases are the check-1 schedule (entry → service enable → handler mask → permanent Idle) and last-handle close while an IRQ is pending (kill → service teardown/removal of the stream bit → consume pending mask credit without restoring that bit). Add a row for each applicable bank entry, including CP-122–CP-124, naming its failure mechanism, existing guard and discriminator. Include the race-on/off pair for ordering, the existing storm discriminator for bounded fruitless re-arms, and the playback/revoke/recovery discriminators for authority and teardown. Do not invent the absent entries' contents from their numbers. This is a missing-documentation failure, not an assertion that a new interleaving has been reproduced in hardware.

## 6. Would the test fail without the fix? — PASS at plan level

Note §“Its test,” `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:64`, and the explicit off control at `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:95` require the forced schedule and the `audio_hda_left_masked` outcome. Under the completed handshake in check 4, the unfixed driver consumes the sole entry, then ends masked; additional delta-zero service passes cannot satisfy the enabled-INTCTL assertion. It must fail on the first such observation, before sending the next verb. The fixed driver retains a mask credit until after the handler's flush and can satisfy it. Compare the service's consumed count to its sampled MASKS value, rather than demanding equality with an independently advancing global at an arbitrary instant. This is a proposed discriminator, not an executed QEMU result.

## Verification and limits

Ran fetch, exact-commit/range inspection, direct source and bank reads, source searches, and an in-memory Python enumeration of handler/service orderings with separate posted-write issue and arrival steps plus a following service pass. Results: IRQS source, 4/56 schedules left masked; MASKS published without a flush before mask arrival, 1/56 left masked; MASKS published after completed mask/read-back, 0/84 left masked. This small model covers one handler and one overlapping pass in Running state, not device emulation, lifecycle execution, or proof of all ISR races.

Semantic search was unavailable; used direct reads. No kernel build, QEMU, close-gate, hardware test, disassembly comparison, latency benchmark, or repository test suite was run. No runtime results from another report are claimed as my own. The branch under review was not changed.

Cleanup: removed nothing; created no throwaway checkout, worktree, build output, or on-disk model, and left pre-existing untracked content untouched.

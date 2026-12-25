<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 1039 — OT-126 codec-identity build review

Reviewed `claude/ot126-codec-identity-deterministic` at `2171bb971`, range
`adb737f14..2171bb971` (code `47778f0f5`; docs `3a626d0df` and `2171bb971`), against
`Plans/NOTE-2026-12-13-ot126-codec-identity-redesign.md`. The named tip remains the reviewed
tip. The build is **not clear for its PR** because item 1 has the post-check wait mismatch below.

1. **FAIL — built as designed, with one post-check mismatch.** The helper pauses the service and
   waits with the bounded 400,000-yield wait (`kernel/src/test_harness.rs:32451-32455`), then
   `debug_isolated_mask_check` does at most 1,000 `try_lock` attempts, yielding between attempts
   (`kernel/src/drivers/audio/hda.rs:2591-2609`). Failed attempts restore IF per
   `kernel/src/sync/irqsafe_mutex.rs:56-77`. Under the lock it checks CPU 0 and MSI address plus
   enable (`hda.rs:2613-2622`), writes and reads back the enable, directly calls the handler,
   reads INTCTL and counters, and restores INTCTL (`hda.rs:2623-2638`). It does not print under
   the lock; the caller prints only after the helper has dropped it (`test_harness.rs:32457-32479`).
   The mismatch is `test_harness.rs:32496-32498`: the note requires one service pass after resume,
   but `service_passes() > passes_before + 1` requires two. A resume followed by exactly one
   service pass with `rearms() > rearms_before` satisfies the note but does not satisfy this
   predicate, so it can time out and fail `audio_hda_no_service_pass_after_check`.

2. **PASS — interrupt-off bound and timer effect.** The critical section contains fixed checks,
   MMIO/config accesses and the direct handler call; no wait, allocation or print occurs while
   held (`hda.rs:2582-2589`, `2613-2638`). Each lock attempt is bounded and failed attempts
   yield with IF restored. The note explicitly says several timer tick counts may be lost and
   deadlines can run late by about the interval (`Plans/NOTE-2026-12-13-ot126-codec-identity-redesign.md`,
   “The interrupt-off interval: its bound and its effects”).

3. **PASS — per-build verdict and counter isolation.** Before the check the normal build requires
   `irqs`, `masks`, and `rearms` all above zero; control requires only `irqs > 0`
   (`test_harness.rs:32437-32449`). The direct-call delta verdict is normal `IRQS +1`, `MASKS +1`,
   `INTCTL == 0`, and control `IRQS +1`, `MASKS +0`, `INTCTL == enabled`
   (`test_harness.rs:32480-32495`). The deltas are sampled under `CTRL` with interrupts off and
   the service paused; MSI routing is checked to CPU 0 (`hda.rs:2613-2638`). Thus the direct
   verdict cannot be supplied by another live handler path. The pre-check evidence counters
   establish earlier real activity on this controller; no other HDA scenario runs concurrently
   in this cell.

4. **PASS — removals are test-only; current guards remain.** The removed window protocol,
   `intctl_enable!`, witness ring, `debug_read_vendor_slot`, after-stop reread, per-verb masked
   loop, `window_model.rs`, and source test are listed in the note's “Built” section. The handler
   still performs the real INTCTL mask and increments `MASKS` in the same normal-only block
   (`hda.rs:1254-1262`); no product property was removed. Removed tests/assertions: the source
   test `the_window_protocol_is_test_only_and_its_waits_are_bounded` (its checks of test-only
   cfgs, one shared retry budget, timeout handling, handler call ordering, writer wait bound, and
   after-stop reread); and the five `window_model.rs` tests covering the old false “raced” pass,
   compromised readbacks, writer timeout, total retry budget, and necessity of both protocol
   halves. The model's associated assertions were removed with those tests.

5. **PASS — pause seam is test-only.** `DEBUG_PAUSE`, `DEBUG_PAUSED`, and both public pause
   functions are gated by `#[cfg(feature = "neo-test")]` (`hda.rs:2550-2567`).

6. **PASS — shared scenarios run the check without masking their DMA verdicts.** The helper is
   compiled for codec identity, `no_iommu`, `no_vtd`, and `amd_iommu`
   (`test_harness.rs:32392-32398`); the three arena-only scenario checks for their expected mode,
   zero domain root, and required notice before calling the helper (`test_harness.rs:32594-32606`).
   Those DMA checks remain separate from the IRQ verdict.

7. **PASS — `isr_unmasked` is caught.** The control handler skips both the INTCTL mask write and
   `MASKS` increment (`hda.rs:1254-1262`). With INTCTL first enabled and read back, its direct
   call increments `IRQS` but leaves `MASKS` unchanged and INTCTL enabled; the control verdict
   requires exactly those values (`test_harness.rs:32480-32495`). The named reason is that the
   injected handler fault is caught by the isolated check, not by a real interrupt/verb
   attribution claim.

8. **PASS — product text report.** The branch note reports 0 differing functions against
   `4834bae87` in both `default+audio-hda` and `default+audio-bringup-capture`
   (`Plans/NOTE-2026-12-13-ot126-codec-identity-redesign.md`, “Built”). This is the seat's
   reported result; I did not run the comparison.

9. **PASS — CP-124 rewrite.** `docs/concurrency-pitfalls.md:5036-5088` explains the classification
   trap, gives the isolated guard, explains why no writer or handler can interleave, states the
   loss of response attribution, and gives the normal/control discriminators. It records the
   retired protocol and the independent re-arm race. The prior-art/source note remains at
   `docs/concurrency-pitfalls.md:5087-5088`.

**Ran:** fetched origin and inspected the named commits, design note, implementation, test
deletions, and CP-124 entry. **Did not run:** QEMU, a build, or tests. The QEMU outcomes and
kernel-text comparison above are the seat's documented results.

Cleanup: no throwaway checkout or build output was created; nothing was removed.

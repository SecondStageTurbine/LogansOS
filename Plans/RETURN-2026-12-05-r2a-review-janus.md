<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 557 — Audio R2A review (Janus)

**Verdict: FAIL / return for fixes.** The existing 81 host tests pass, but the new readbacks can undo quarantine, START failure can leave EAPD on, and the bring-up program can report success after incomplete playback. The CX20751/2 fixture also contradicts the dispatch's known speaker-to-DAC edge. No implementation changes are included in this return.

Reviewed only `84da0ea74db6bcff8103243c9111f4ddf4be64ad..eba97888e864bd018dba7fc0cd357fc51f718507` on `claude/ot126-audio-r2a`: five commits, 14 files, 1,475 insertions / 63 deletions. All source references below name the **reviewed head**, not this RETURN branch's source tree. RETURN branch: `codex/r2a-review-janus`, based on `origin/main` at `f1aa9347c9a70e5c831c2990e439de8d4f959c57`.

Worker folder: `/home/logans/workers/janus`. A detached inspection worktree at `/tmp/janus-r2a-review-557` holds the reviewed head; temporary probes and downloaded prior art are outside the RETURN branch. RAG health at `http://127.0.0.1:8404/health` returned connection refused; used direct reads and exact-symbol searches. Read the dispatch, design §7 row 3, and PR #157's R2A plan/build/restack comments. The older design's IOMMU refusal is superseded by the recorded PL decisions; this review does not reopen that disposition.

## Findings

### F1 — P1: readback errors can resurrect a quarantined controller or write RUN after quarantine

Locations: `kernel/src/drivers/audio/hda.rs:1471`, `:1506`, `:1687`, `:1697`; callers at `:1075` and `:1100`.

`check()` calls `self.verb()` for every expectation and counts failures. A failed transport recovery inside `verb()` quarantines the controller, stops its engines and clears bus mastering. Neither new caller propagates this transition:

- At START, the last state guard is **before** `check()`. A readback that quarantines is followed by an unconditional SD_CTL.RUN write and `hw_start()` returning true. `restore()` later fails the queue, but does not undo that register write.
- At discovery, `self.check(&checks)` is ignored and `discover_route()` returns `Ok(Playback)`. `bring_up()` only checks quarantine in the **Err** arm, then unconditionally publishes `State::Running` at line 1100. Thus a readback transport failure can turn a quarantined, bus-master-disabled controller back into a controller advertised as running.

**Concrete input:** a supported codec completes all route SETs; its first GetPowerState readback times out, and recovery/resynchronization fails (or the controller already used its one recovery). The START variant occurs after EAPD/unmute succeed. A temporary harness compiled the exact `hw_start()` body with successful SET operations and a `check()` stub modeling that documented quarantine effect. It returned `true` and recorded one post-quarantine RUN write. This proves the caller's control-flow defect, not physical DMA after bus mastering was cleared.

**Required correction:** propagate fatal readback/transport failure through discovery and START; revalidate controller state after the readbacks and before RUN/publication. Add behavioral cases for both transitions. Distinguish ordinary value mismatches, which the plan treats as diagnostics, from transport failure that has already quarantined the controller.

### F2 — P1: START failure and quarantine do not turn the new external amplifier off

Locations: `kernel/src/drivers/audio/hda.rs:1673`, `:1683`, `:2051`; `:680`, `:653`; normal STOP at `:1732`.

START sets EAPD before unmuting. If unmute then fails, `hw_start()` returns false without muting/clearing EAPD. The caller quarantines; quarantine only stops controller engines/MSI and bus mastering. It sends no EAPD-off command and does not reset the codec. Stopping DMA does not clear a codec's external amplifier enable. The service exits after quarantine, so normal `hw_stop()` cleanup does not follow. The same gap exists when quarantine happens during otherwise running playback. This contradicts the R2A plan §5's explicit EAPD-off-at-quarantine claim.

**Concrete input:** speaker pin `0x17` advertises EAPD; `SetEAPD(0x02)` succeeds; the following unmute fails. The exact START-body probe emitted `[0x01770c02]`, returned false, and emitted no `0x01770c00`. The existing `DEBUG_FAIL_UNMUTE` injection is also a deterministic way to take this branch with an otherwise responsive codec, when paired with an EAPD-capable fixture.

**Required correction:** include bounded amplifier cleanup in failed START and controller shutdown/quarantine, keeping enough old/new route information to clean both sides of a partial switch. Where a dead command transport prevents confirmation, use an appropriate bounded hardware fallback or explicitly report that EAPD-off was not proven; do not claim an unconditional guarantee from stopping DMA. Test failure after EAPD-on, not just EAPD word generation.

### F3 — P2: the bring-up step counts an incomplete repeat as successfully played

Location: `userland/neo-init/src/main.rs:11932` through `:11948`; success message at `:11983`.

After queuing the entire program, the completion loop breaks when the state is anything other than RUNNING, even if completed frames are still short. It then ignores STOP's result and returns `Ok(restarts)` after a successful close. `run_inner()` counts the repeat and can ultimately print `played=3 root=closed`.

**Concrete input:** 96,000 frames have been accepted, 94,080 have completed, and the service loses a lap, dropping the last 1,920 ring frames and reporting XRUN. This is possible under R1B's `Queue::lap_lost()` policy. With those syscall replies, the exact `play_once()` body in the temporary harness returned `Ok(0)`. FAILED or a query error before completion similarly must not count as success. The test kernel's aggregate period threshold can catch some cases; the non-test Lenovo image has no such verdict guard.

**Required correction:** require a successful completed-frame query reaching the whole program before counting a repeat. A premature stop must return failure or enter a bounded recovery policy that accounts for dropped frames. Check STOP's result as well. Keep root cleanup unconditional.

### F4 — P2: the shape-only fixture changes a known route and its test blesses the wrong DAC

Locations: `tools/audio-hda-logic-tests/src/codec_tests.rs:293`, `:307`, `:327`; `kernel/src/drivers/audio/hda.rs:1430`.

The dispatch and design §1.4 require the research shape's speaker `0x17` from DAC `0x11`. The fixture instead gives speaker `0x17` the connection list `[0x10, 0x11]`; the search selects its first usable DAC, and the assertion explicitly requires `0x10`. Labeling unknown capabilities/config bytes shape-only is correct, but does not justify changing this already known edge. The generic driver should continue following the real graph; this is a fixture/proof defect, not a request to hard-code node numbers in the driver.

**Concrete input:** the unmodified `cx20751()` fixture produces speaker/DAC `(0x17, 0x10)` and headphone pin `0x16`. Removing the speaker or setting its config to `CONNECTIVITY_NONE` still returns a headphone route; `cx20751_2_shape()` reports a difference, and discovery only logs it before continuing. Thus the dispatch's required refusal on this negative also is not implemented.

**Contract conflict to resolve:** dispatch checklist 2 calls shared/separate DAC cases negative graphs requiring refusal; plan §§4/11 and the actual tests intentionally support both. The plan also intentionally logs profile differences and continues. Those are different acceptance policies. The HDMI-only and excessive-depth negatives do refuse, but the whole checklist cannot honestly pass as written. Correct the known fixture edge and reconcile the negative-policy requirement before sign-off.

### F5 — P2: a failed jack switch still commits the new route as if the move succeeded

Locations: `kernel/src/drivers/audio/hda.rs:1540`, `:1582`, `:1592`; polling at `:1806` and `:1819`.

`switch_route()` sends a sequence touching old amps/EAPD, old pin/converter, and the new route. It records `sent`, but unconditionally replaces `play.out`, `play.route` and `play.amps`, then issues readbacks even when sending stopped partway through. There is no switch failure result or explicit cleanup of both routes. On transport failure, `verb()` will quarantine, which eventually fails the stream through `restore()`, but this does not make the old route's EAPD go off (F2) or justify recording a successful new route. Value mismatches are only logged, so ignored pin-disable or converter-detach SETs can also leave both outputs connected while the new output is unmuted.

**Concrete input:** a running speaker route has EAPD enabled; a debounced insertion requests headphones; old-route mute succeeds, but the old speaker's EAPD-off verb fails. `send_all()` aborts before the old pin is disabled, yet software replaces the speaker route with the headphone route. An eventual STOP now names the headphone pin; it cannot clean the old enabled speaker from the recorded active route. A shared-DAC variant with an acknowledged-but-ignored old pin-disable can unmute the shared DAC into both pins.

**Required correction:** make switching a fallible transition, preserve old/new cleanup state until successful completion, and define the failure outcome before publishing the new route. Test partial failure and ignored readbacks with shared and separate DACs. The CTRL mutex serializes syscall/service changes; no unsynchronized mutable access was found. The defect is the partial hardware transition and its failure policy. The switch readbacks cover only the new route, so an acknowledged-but-ignored old pin-disable is not checked before shared-DAC unmute.

### F6 — P3: no-0-dB amp fallback differs from the approved plan

Location: `kernel/src/drivers/audio/codec_logic.rs:172`; corresponding test at `tools/audio-hda-logic-tests/src/codec_tests.rs:436`.

Plan §5 says an amp whose 0-dB point lies outside its range stays at its **lowest** step. `attenuated_step()` instead subtracts attenuation from the offset and clamps to the **highest** step when the result remains above the range.

**Concrete input:** caps `(3 << 16) | (16 << 8) | 64` (1-dB steps, maximum step 16, 0-dB offset 64), requested attenuation 80 quarter-dB units. Actual result is 16; plan result is 0. This example is still quieter than −20 dB; the finding is a policy/test mismatch, not a claim of amplification. The separate 0.25-dB case `(127 << 8) | 100` correctly returns step 20 for −20 dB. Use the conservative fallback promised in the plan, or explicitly amend that promise and its tests.

## Dispatch checklist

| # | Result | Evidence and concrete failing case where applicable |
|---|---|---|
| 1. Snoop scope, mask, readback/refusal, config writes | **PASS** | `hda.rs:935` gates on AMD/ATI vendor IDs; supported controllers additionally constrain admission. `hda.rs:809` preserves neighboring byte `0x43`; `hda_logic.rs:1292` preserves bits 7:3 and sets 2:0 to `010`. Readback low-bit mismatch becomes `Refusal::SnoopNotSet` (`hda.rs:950`, `admit_logic.rs:80`). The only new explicit PCI config mutation is this snoop call. The inherited PCI helper implements its logical 16-bit write with a dword read/modify/write (`pci.rs:1285`); no new TCSEL access is added. |
| 2. Required graph selection and negatives | **FAIL** | F4. The fixture requires speaker DAC `0x10`, not `0x11`. No-speaker is accepted as HP-only; shared/separate DAC acceptance conflicts with the dispatch's refusal wording. HDMI-only (`codec_tests.rs:380`) and cycle/depth tests pass. |
| 3. Gain / neo-test-only unity / amp arithmetic | **FAIL** | Hardware attenuation is 80 quarter-dB units; zero override is under `neo-test` (`hda.rs:97`). 0.25-dB arithmetic passes the focused probe. F6's offset-64/max-16 input returns highest step rather than the plan's lowest-step no-0-dB fallback. Fixed-gain amps naturally cannot promise a literal −20-dB analog setting. |
| 4. EAPD lifecycle and failure ordering | **FAIL** | Normal START enables EAPD before unmute; normal STOP mutes before EAPD-off (`hda.rs:1671`, `:1732`). F2/F5 show failure cleanup is missing. Physical absence of pops has not been proved by host tests. |
| 5. Bounded/debounced polling and legal switch | **FAIL** | `JACK_TICKS=10` (`hda.rs:103`), one read per poll (`:1819`), bounded verb transport, two equal samples (`codec_logic.rs:764`), all under CTRL. The normal timing/debounce policy passes; F1/F5 fail the required state/failure guarantees. |
| 6. Generic verbs only / no TCSEL write | **PASS** | Actual new verb constants/call sites are standard Get/Set operations (`codec_logic.rs:31`, `:608`, `:668`; `hda.rs:1416`, `:1500`). Source guards pass (`tests.rs:1399`, `:1422`). No private Conexant verb or new TCSEL write found. The broad generic-range source guard alone would not establish this; the actual table was read. |
| 7. Decision A and bounded program lifecycle | **FAIL as literally dispatched** | Feature dependency and product compile error hold (`kernel/Cargo.toml:435`, `kernel/src/main.rs:36`). XRUN restarts are bounded to five per repeat and loops have finite limits (`userland/neo-init/src/main.rs:11870`). However `_start` runs a step in neo-init then calls the existing `run_selected_scenario()` (`:174`); this is not the specified fixed bring-up process exiting immediately after its program. The author's [21:55 report](https://github.com/SecondStageTurbine/LogansOS/pull/157#issuecomment-7446147930) explicitly asks the PM to accept that interpretation; no such acceptance was found in the fetched comments. With user features `audio-bringup` plus a normal desktop scenario, neo-init continues into that scenario. The successful path does close/probe the root before doing so (`:11967`), so this is not evidence of a root leak after a successful close. Kernel/user feature pairing also remains a manual runbook requirement, not an enforced image constraint. F3 separately invalidates the program-success claim. |
| 8. Decisions B/C in fixture, comments and PR draft | **FAIL / incomplete artifact** | B is explicit in `codec_tests.rs:281`, including first-boot inventory and raw-dump hash gate, and in the [21:55 report](https://github.com/SecondStageTurbine/LogansOS/pull/157#issuecomment-7446147930). C's source comment has the exact FreeBSD commit SHA (`hda_logic.rs:1283`), and its bytes were verified. It has no **file SHA-256**; that hash is only in the [plan survey](https://github.com/SecondStageTurbine/LogansOS/pull/157#issuecomment-7445406363). If “commit and SHA” means only the commit SHA, this part passes. No R2A PR-body draft is present among the 14 changed files or the fetched comments; PR #157's live body still describes R1A. Concrete missing text: the R2A draft carrying the B/C dispositions and the source file hash if required by C. |
| 9. Audio-off kill switch | **PASS, source inspection** | Entire audio module remains behind `audio-hda` (`drivers/mod.rs:16`); new user code is under `audio-bringup`, new harness code under its test feature. No newly unconditional runtime code was found. The author's reports claim default/usb-host/product allocated-section equality; this review did not independently rebuild those images. |
| 10. Prior-art table, licences/dates, no GPL port | **PASS, with scope limits below** | Survey is present in plan §12. Re-fetched all six pinned files, matched all five published FreeBSD/Linux file hashes, read notices and relevant behavior. Commit dates match. No copied GPL implementation found in this Rust diff; this is a source review, not a proof of authorship. |

The literal A/negative-graph/hash wording issues are called out separately from executable defects. Even if the PM accepts all three interpretations, F1–F5 still require correction before approval.

## Validation and prior-art verification

- `cargo test -p audio-hda-logic-tests` at the exact reviewed head: **81 passed, 0 failed**; doc-tests: 0. Only this focused host crate was run, not a close gate.
- `git diff --check 84da0ea74 eba97888e`: clean.
- Temporary Rust probe `/tmp/janus-r2a-probes.rs`: includes the actual pure logic files and extracts the exact `hw_start()` / `play_once()` function bodies. Hardware and syscall boundaries are stubbed with the concrete replies described above. It is a control-flow reproduction, not an execution of the kernel driver against hardware. Output:

```text
R2A shape selected speaker DAC=0x10, headphone DAC=0x10
0.25dB amp offset100/max127: -20dB step=20
no-zero amp offset64/max16, 1dB: step=16 (plan asks lowest=0)
exact hw_start, quarantine inside check: returned=true, quarantined=true, post-quarantine RUN writes=1
exact hw_start, failed unmute: returned=false, emitted words=[01770c02] (no EAPD-off)
exact play_once, 96000 queued / 94080 completed then XRUN: Ok(0)
```

Pinned raw sources were downloaded to `/tmp`, not vendored. Browser retrieval failed; direct raw downloads succeeded. The plan's repository snapshot dates hold: Linux `007722b8211f7b34fdf21b1e6a9c32497633ea29`, 2026-12-03; FreeBSD `de89d4ab0773cc0b68ed191c2184621e2db060f6`, 2026-12-04; OpenBSD `aac78ac89d5fa22c5ee8a4bfd6ab7c9bfa852a0a`, 2026-12-03. Linux/FreeBSD dates were checked through commit metadata; OpenBSD through its commit patch after the metadata API rate-limited. Those are repository snapshot dates, not claims that each file changed that week (the azalia file header names its April revision).

| Source | Notice / verification |
|---|---|
| [FreeBSD hdac.c](https://raw.githubusercontent.com/freebsd/freebsd-src/de89d4ab0773cc0b68ed191c2184621e2db060f6/sys/dev/sound/pci/hda/hdac.c) | BSD-2-Clause. SHA-256 `7f6069563b2c3bf21c45632f8700d285c4a80a65baebacfc8085c60fe7dc394a`. Lines 231–232 specify ATI/AMD `0x42, 0xf8, 0x02`; snoop code reads/writes one config byte. |
| [FreeBSD hdaa.c](https://raw.githubusercontent.com/freebsd/freebsd-src/de89d4ab0773cc0b68ed191c2184621e2db060f6/sys/dev/sound/pci/hda/hdaa.c), [hdaa_patches.c](https://raw.githubusercontent.com/freebsd/freebsd-src/de89d4ab0773cc0b68ed191c2184621e2db060f6/sys/dev/sound/pci/hda/hdaa_patches.c) | BSD-2-Clause. SHA-256 `c2158b6d5824abfc73347839187b7031247cefc4250dcb89c5098a481d30983c` and `5f7dd5fa4f6bc5f8e319a3c599691b82765043553195b88ba87e579d18e3ecbd`, matching the survey. |
| [Linux conexant.c](https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/sound/hda/codecs/conexant.c), [intel.c](https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/sound/hda/controllers/intel.c) | Actual SPDX is GPL-2.0-or-later (the survey shortens this to GPL-2.0). Behavior reference only. SHA-256 `7d62558dbc571a6debdf54a8d624e1f0bc3df35390ab106de0ecb894e4d8fbdf` and `83df7918a890ffff817bbbf7f90e67e90a4a2d7634e5806c7da0ebb858a59cea`, matching the survey. |
| [OpenBSD azalia.c](https://raw.githubusercontent.com/openbsd/src/aac78ac89d5fa22c5ee8a4bfd6ab7c9bfa852a0a/sys/dev/pci/azalia.c) | BSD-style redistribution notice; survey's ISC/BSD label is broad. Download SHA-256 `6bfae21cbb60c2f7e2f72fe467803dc5be266b287b9769c8c82bb3b344d193ef`. Cross-check only. |

No QEMU/CI dispatch, close-gate run, bare-metal playback, disk reclaim, source fix, PR creation, or merge was performed. The author's QEMU and binary-equality claims remain author evidence; this return independently establishes the host results and the defects above. The first real Lenovo inventory and listening/STOP/jack run remain acceptance gates.

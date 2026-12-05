<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 548 — #157 audio R1A containment and security read (Depak)

**MODEL:** DeepSeek. **This is the security read for PR #157; Depak (DeepSeek), a different model
family from the Claude author, standing in for Muse.**

- **Reviewed head:** `a0b070deb7ae5ba52e6b37d36be1eebbd53c0320` on `claude/ot126-audio-r1a`, rebased onto
  `2d1a6120` per the dispatch.
- **Dispatch:** `Plans/DISPATCH-2026-12-05-relays-547-548-pr157-audio-r1a.md`, Section 548.
- **RETURN base:** fetched `origin/main` at `edc0c5752`, on the requested branch
  `codex/pr157-r1a-security-depak`. All source line numbers below are the reviewed head's.
- **Method:** read the driver, its pure logic tier, admission, IOMMU/DMAR, IDT, the eight QEMU cells,
  xtask wiring and the CI feature matrix at the head. Ran
  `cargo test -p audio-hda-logic-tests`: **38 passed, 0 failed**. **No QEMU run:** `qemu-system-x86_64`
  is not installed in this relay environment, the dispatch is docs-only, and I am not representing the
  PR's own scenario passes as my own. The two structural checks below are read from the cell code and
  host tests, not from a fresh QEMU execution.
- **RAG:** `http://127.0.0.1:8404/health` refused. Used direct reads and exact-symbol search; the RAG is
  a convenience, not a blocker.
- **Overall: PASS on all seven items; no containment or security blocker found for R1A.** Five notes
  for R1B follow item 7; they are follow-ups, not fails.

| # | Item | Verdict |
|---|---|---|
| 1 | Every controller-DMA buffer is arena-fenced; no raw address reaches a DMA base register | **PASS** (test-only raw seam excepted; note 1) |
| 2 | Misbehaving controller: bounded rings, bounded loops, no cross-CPU starvation | **PASS** (c1-only residual under no-IOMMU/not-driven is the noticed policy) |
| 3 | Device-read pointers/counts/responses bounds-checked before indexing | **PASS** |
| 4 | `iommu-not-driven`/`no-iommu` notice raised; no isolation claimed | **PASS** |
| 5 | Unreadable tables: no DMA enabled at any point, including probe | **PASS** (no cell exercises this state; note 3) |
| 6 | `storm` and `dma_fault` cells exercise the paths and fail if the guard is missing | **PASS** — static read + host tests; explicit `-control` is a manual run (note 3) |
| 7 | Anything to answer before R1B playback 0x1D0-0x1D4 | **Five notes, not fails** |

## 1. PASS — every production DMA base comes from the fenced arena

The CORB, the RIRB and the BDL are all `DmaBuffer::alloc_in_arena(RING_PAGE)` allocations
(`kernel/src/drivers/audio/hda.rs:755-765`). Each is turned into a `FencedDmaAddr` by `fence_span`
(`hda.rs:425-427`), whose only constructor is `dma_arena::fence`; `start_rings` accepts only
`FencedDmaAddr` (`hda.rs:430-444`) and is the only production caller of the ring-start sequence.
`logic::rings_start` writes `CORBLBASE/CORBUBASE` and `RIRBLBASE/RIRBUBASE` from those addresses
(`kernel/src/drivers/audio/hda_logic.rs:730-731, 759-760`), after `dma_base_ok` checks alignment and
the controller's address width (`hda_logic.rs:720-724`). The position-buffer registers are written
zero and never enabled (`hda_logic.rs:629-630`); R1A allocates no position buffer and does not
program the BDL.

The BDL is allocated and fenced (`hda.rs:759-765`) but no production code programs it: the host test
`ring_bases_reach_the_controller_only_as_fenced_addresses` asserts `logic::stream_program` and
`SD_CTL_RUN` are absent from the production half of `hda.rs`. The only `SD_BDPL/SD_BDPU` writer is
`hda_logic.rs:1053-1054`, reached only from the `neo-test-audio-hda-dma-fault` raw seam
(`hda.rs:1091-1189`), which is the deliberate negative control and is compiled out of product builds.
The host test `bus_mastering_is_set_in_one_place_behind_the_proof` also pins Bus Master Enable to the
one `grant_bus_master` call (`hda.rs:409-412`).

Concrete check: with `audio-hda` and `vtd`, `audio_hda_codec_identity` reads all three reported span
addresses against `dma_arena::bounds()` and fails if any lies outside
(`kernel/src/test_harness.rs:31128-31138`). **PASS for the shipped R1A path.** Note 1 covers the
type-level gap on the future BDL path.

## 2. PASS — a misbehaving controller stays bounded and does not take a lock in interrupt context

**Ring pointers.** The RIRB read pointer is reduced modulo the ring size the controller advertised
(`hda_logic.rs:503`), and every CORB/RIRB slot access is bounds-checked in the `Bus` implementation
(`hda.rs:294-318`). The CORB write pointer is always `next_corb()` modulo the ring
(`hda_logic.rs:466-471, 490-493`). No device-supplied pointer becomes an unchecked index.

**Response storm.** One pass consumes at most `RESPONSES_PER_PASS = 32`
(`hda_logic.rs:414, 504-505`); `drain_idle` is capped the same way (`hda_logic.rs:539`). The outer
verb loop is capped by `polls(VERB_DEADLINE_US)` with 100 µs steps (`hda_logic.rs:495, 524-529`).
Overrun, a response from another codec, or a timeout invalidates the transport
(`hda_logic.rs:497-526`); a second failure quarantines the controller (`hda.rs:486-526`). A controller
that never answers therefore costs at most two 100 ms deadlines (one ring recovery), then quarantine.

**Interrupt / starvation (I-14(b)).** The handler reads the summary, masks `INTCTL` before
acknowledging anything (`hda.rs:878-881`), visits at most the 30 real stream bits and the one RIRB
status (`hda_logic.rs:1093-1104`), and takes no lock, allocation, print or wait. The host test
`interrupt_handler_takes_no_lock_and_does_no_slow_work` enforces that shape, and the storm gate
quarantines after three fruitless service intervals (`hda_logic.rs:1149-1167`; `hda.rs:911-942`).

**DMA fault.** Under a driven IOMMU, the requester is confined to the fence domain and an
out-of-arena address faults (the `dma_fault` cell, item 6). Under `no-iommu`/`iommu-not-driven`, only
c1 holds by J.c.'s policy: the arena cannot stop a device that invents an address, and the boot notice
says so. That is a noticed policy residual, not a code fail; the kernel's own ring accesses remain
bounded in every mode (`hda.rs:323-343`, `dma_isolation_logic.rs:147-154`).

Concrete check: a controller reporting `RIRBWP = 0xffff` on a 16-entry RIRB is read as slot 15, and
the pass still exits at the 100 ms deadline; an unsolicited-response storm is drained 32 entries per
pass and `PENDING` saturates at 32 (`hda_logic.rs:1107-1113`). Host tests:
`verbs_wrap_both_rings`, `verb_timeout_is_bounded_and_invalidates`,
`response_from_another_codec_fails_the_verb`, `stale_entries_are_drained_before_a_verb`,
`storm_gate_quarantines_after_three_fruitless_passes`, `pending_saturates`.

## 3. PASS — device-read values are bounds-checked before use as indices

- `RIRBWP` is reduced modulo `rirb_entries` before any slot is read (`hda_logic.rs:503, 537`), and
  `next_rirb()` wraps at the same size (`hda_logic.rs:469-471`).
- `sub_nodes` validates the subordinate-node start and count against the 7-bit node address limit
  (`hda_logic.rs:834-844`); `hda.rs:539-547` uses only those validated values. A response
  `start=0x7f, count=2` returns `MalformedCodec`; `start=0` with a nonzero count is also refused.
- `Gcap::valid` caps the stream count at 30 and `stream_offset` returns `None` past it
  (`hda_logic.rs:258-274`); `isr_plan` masks `INTSTS` to the same count (`hda_logic.rs:1093-1104`).
- `ring_size_choice` only accepts an advertised 2/16/256-entry size and never invents one
  (`hda_logic.rs:364-374`).
- Codec vendor, revision and function-group-type words are used as values, not indices
  (`hda_logic.rs:849-876`).

Concrete check: `RIRBWP = 0xffff` on a 2-entry RIRB reaches slot 1 only; a codec returning
`start=0x7f, count=2` is refused with `malformed-codec`. Host tests:
`verbs_wrap_both_rings`, `discovery_is_bounded_and_refuses_malformed_ranges`,
`isr_plan_visits_only_real_streams`.

## 4. PASS — `no-iommu` and `iommu-not-driven` raise the notice and claim no isolation

`Isolation::NotDriven` is included in `arena_only_allowed` and therefore in `needs_notice`
(`kernel/src/drivers/dma_isolation_logic.rs:147-154`); `dma_isolation::init` stores `NOTICE_RAISED` and
emits the notice (`kernel/src/drivers/dma_isolation.rs:68-103`). The notice text names "no IOMMU that
this system drives" (`dma_isolation_logic.rs:192-193`).

Audio maps `NoIommu` to `ArenaOnlyNoIommu` and `NotDriven` to `ArenaOnlyNotDriven`
(`hda.rs:380-388`), prints `dma=arena-only (...)` once (`hda.rs:810-826`), and reports
`domain_id = 0`, `domain_root = 0` in those modes (`hda.rs:398-404`). The `DmaMode` docs state c1 only
(`hda.rs:323-343`). The three arena-only cells assert the mode, `domain_root == 0` and
`notice_raised()` (`test_harness.rs:31254-31309`); the remapped cell asserts the notice is absent
(`test_harness.rs:31238-31240`).

Concrete check: `-device amd-iommu` with `vtd` built yields `Isolation::NotDriven`
(`dma_isolation_logic.rs:122`); audio logs `arena-only (iommu-not-driven)` and the notice is raised;
no log line claims `iommu`.

## 5. PASS — unreadable tables refuse before any DMA structure or bus-master grant

`admit` returns `FirmwareTablesUnreadable` for `Isolation::Unreadable` and `IsolationUnknown` for an
undecided state (`hda.rs:382-384`), before the arena reservation (`hda.rs:391`), the three
allocations (`hda.rs:755-765`), the ring start (`hda.rs:769`) and `grant_bus_master`
(`hda.rs:784`). `bring_up` first writes the bind command, which clears Bus Master Enable and disables
INTx (`hda.rs:727-728`; `hda_logic.rs:1183-1188`), and `quiesce` masks and stops every engine before
admission (`hda_logic.rs:616-653`). `grant_bus_master` is the only Bus Master Enable setter and takes
the `Admitted` proof (`hda.rs:409-412`).

`dma_isolation` treats any damaged ACPI child as `Unreadable` (`dma_isolation_logic.rs:84-100`), so a
damaged DMAR cannot be mistaken for "no IOMMU". **PASS by code read**; there is no QEMU cell that
injects `Unreadable` (see note 3). Concrete check: a corrupt child table at boot produces
`dma=refused (firmware-tables-unreadable)`, Bus Master Enable reads 0, `debug_rings_running` reads
`(false, false)`, and `dma_arena::used_pages()` is 0.

## 6. PASS — the `storm` and `dma_fault` cells exercise the real paths; checked statically and with the host tests

**`audio_hda_storm`** (`test_harness.rs:31491-31647`). An unyielding thread calls the real
`handle_interrupt` body in a loop (`:31506-31515`) while 50 inferences must stay byte-identical
(`:31560-31571`). It asserts `pending() <= 32`, then waits for `State::Quarantined`
(`:31583-31591`), asserts `INTCTL == 0` (`:31612-31613`), `quarantined_pages == DMA_PAGES`
(`:31615-31619`) and no new arena pages (`:31621-31628`). If `StormGate::observe` never quarantines,
the wait fails; if `pending_add` does not saturate, the pending assertion fails; if the handler does
not mask, the `INTCTL` assertion fails. CI runs the QEMU gate at `NEO_SMP=4`
(`.github/workflows/ci.yml:578`), so the cell is not single-CPU in the gate; the local default is 1
(see note 4).

**`audio_hda_dma_fault`** (`test_harness.rs:31368-31481`). A 0x5a-filled canary is allocated outside
the arena, and `dma_arena::fence` must refuse it (`:31402-31404`). The test then points the RIRB
(a device write), the CORB (a device read) and a stream's descriptor list (a device read) at the
canary through the test-only raw seam (`hda.rs:1091-1189`). Each attempt must record a fault with
this requester's source-id at the canary page (`:31428-31451`), and the canary must remain intact.
The fenced path must be fault-free before and after (`:31406-31417, 31465-31477`). If the IOMMU
mapping were absent (identity), the attempts would not fault and the canary would change, so
`audio_hda_no_fault`/`audio_hda_canary_changed` fail the cell. The direct negative control puts the
requester back in the identity domain under
`#[cfg(feature = "neo-test-audio-hda-dma-fault-control")]` (`test_harness.rs:31386-31389`,
`kernel/Cargo.toml:1014`); like the repo's other controls (e.g. `neo-test-rtl8125-absent-control`) it
is a manual `NEO_TEST_EXTRA_FEATURES` run, not a `TEST_SCENARIOS` entry. I did not run it in this
relay.

Host tests cover the pure pieces behind both cells: `verbs_wrap_both_rings`,
`verb_timeout_is_bounded_and_invalidates`, `response_from_another_codec_fails_the_verb`,
`overrun_fails_the_verb_even_when_the_isr_acknowledged_it`, `stale_entries_are_drained_before_a_verb`,
`storm_gate_quarantines_after_three_fruitless_passes`, `pending_saturates`,
`interrupt_handler_takes_no_lock_and_does_no_slow_work`, and
`ring_bases_reach_the_controller_only_as_fenced_addresses`. **Honest limit:** I read the QEMU cells
and ran the host logic tests; I did not execute the eight `audio_hda_*` QEMU cells or the manual
control here.

## 7. PASS — no security blocker; five notes for R1B

1. **BDL witness gap before playback.** `StreamSetup.bdl_base` is a raw `u64`
   (`hda_logic.rs:999`) and `stream_program` writes `SD_BDPL/SD_BDPU` from it
   (`hda_logic.rs:1053-1054`); only `dma_base_ok` (alignment/4 GiB) is checked, not arena membership.
   Today only the test-only raw seam calls it, so R1A is contained, but R1B must take a
   `FencedDmaAddr` (and validate the whole BDL span) before the playback path can compile.
2. **Response matching is codec-address only.** `send_verb` accepts a solicited entry from the
   addressed codec without checking that it answers the outstanding verb/node
   (`hda_logic.rs:508-519`). After a ring restart a late response from the same codec could complete
   the next verb. For R1B's graph programming, carry a verb tag/generation or compare the expected
   node/verb before using the response.
3. **No `Unreadable` cell, and the explicit DMA-fault control is manual.** Item 5 is code-read
   only; `dma_isolation_*` covers no-iommu/DMAR/IVRS but not a damaged child table. Add a
   `tables-unreadable` cell (or a fault-injected `admit` test) and, if the project wants the
   "control must fail" claim enforced, a scenario entry or CI job for
   `neo-test-audio-hda-dma-fault-control`. The pure refusal-label test at
   `tools/audio-hda-logic-tests/src/tests.rs:1040` only checks labels.
4. **Pin the storm cell's CPU count.** `audio_hda_storm` relies on the CI-wide `NEO_SMP=4`
   (`ci.yml:578`); `xtask` defaults to 1 (`tools/xtask/src/main.rs:29625`) and `scenario_smp` has no
   entry for it (`tools/xtask/src/persist_scenarios.rs:84-90`). A local run can silently be
   single-CPU. Pin it with `scenario_smp` or assert the guest has at least two CPUs.
5. **Playback on `no-iommu`/`iommu-not-driven` is c1-only.** R1B adds PCM/BDL DMA; on those machines
   the fenced arena cannot stop a device that invents an address, and only the boot notice stands
   between that and memory. The R1A policy admits the control transport there; confirm that it is
   meant to extend to playback before R1B enables PCM DMA, or refuse playback on those machines
   until a per-requester c2 proof exists. Related teardown note: `stop()` clears Bus Master Enable and
   zeroes `MMIO` but does not disable MSI (`hda.rs:976-998`, `hda.rs:779-783`), so the IDT vector
   remains installed and a stray MSI still enters the bounded handler; R1B should disable MSI on
   teardown and assert it.

## Verdict

**7/7 PASS. No containment or security blocker for R1A.** The five notes above are R1B follow-ups;
note 1 (BDL witness) and note 2 (response matching) are the two I would close before the playback
path is wired to real DMA.

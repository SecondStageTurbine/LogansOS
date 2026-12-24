<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1031 — OT-126 HDA re-arm race re-check — jarvis

**Verdict: OPEN; not all checklist items close.** The mask/read-back/publication fix remains sound
at the mask-race scope. Items 5, (a), (b) and the product-isolation part of 6 close. Item 4 still
overstates the model's correspondence/coverage, item 6 retains one contradictory control contract,
and (d) has a concrete matched schedule where the base delivers one FIFO error and the fix delivers
zero. B-28 correctly records a pre-existing ownership defect, but that alone does not establish
that changing the re-arm's timing cannot worsen the handoff. I cannot give the requested full PR
clearance on that premise.

Reviewed the exact `a96f0e50b..30361ad4e` range on `claude/ot126-hda-rearm-race`, including
`f7a2989ac` (plan), `e2a89b494` (model), `c61e55ed6` (scenario/seam) and `30361ad4e` (note).
Fetched tip was `30361ad4e`; checked the product against `4834bae87` and the previous relay-1024
RETURN. References below are at `30361ad4e` unless explicitly marked `origin/main` or base.
`hda.rs` and `hda_logic.rs` mean files under `kernel/src/drivers/audio/`; `MODEL` means
`tools/audio-hda-logic-tests/src/rearm_model.rs`; `NOTE` means
`Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md`.

## 4. Model correspondence — OPEN; mask-liveness results reproduced

The additions are substantial and correctly ordered for the central mask proof. The two entry
PCs (`MODEL:116`), step lists (`MODEL:82`) and transitions (`MODEL:254`) now include entry,
summary, posted mask, read-back, mask count, leaf, W1C and shadow. Per-producer posted INTCTL
writes land at `MODEL:315`; fixed read-back cannot finish while its producer's queue is nonempty
(`MODEL:278`). These match the essential ordering in `hda.rs:1249`, `hda.rs:1257`,
`hda.rs:1264`, `hda.rs:1273`, `hda.rs:1274` and `hda.rs:1285`. The service loads the selected
count at `MODEL:218`, uses the real included `StormGate` through `MODEL:169`, and its terminal
helper now uses the same service rule (`MODEL:345`). The real logic is included at
`tools/audio-hda-logic-tests/src/lib.rs:26`.

I reproduced all four reported tallies, including **0 stuck paths** for fixed serialized and
concurrent handlers, **223,961,334,636,845** stuck off-mode paths and **20,212,645,222,704** stuck
no-read-back paths (`NOTE:313`). I accept that the previous review's 3,141 and 197,712 path counts
are not comparable: that independent exploration checked mask ordering without this status tail,
event injection or gate. Agreement on the mask property is the useful comparison.

The literal correspondence/coverage claim still has these gaps:

- **There is no no-error terminal path.** `MODEL:325` always adds an injection successor while
  `event_raised` is false; `MODEL:332` judges only states with no successors. Concrete omitted
  sequence: both handlers finish, all posted writes land, all three passes finish, and no FIFO
  error ever occurs. Instead of judging that state, the explorer must inject FIFOE and then
  judge a state with an event. `NOTE:308`'s "or never" and `MODEL:34`'s "or not at all" are false.
  A temporary copy with injection disabled found 0 fixed stuck paths in both forms, so this is
  a coverage/claim defect, not evidence that the mask fix fails without an error. Those quiet
  paths still need to be represented in the committed model or excluded from its claim.
- **The summary state cannot express a stream cause preceding the FIFO error.** `MODEL:276`
  sets `saw_stream` from the FIFOE-only `leaf`. Real INTSTS can already select that stream because
  BCIS is set, with FIFOE arriving later (`hda.rs:1257`, `hda.rs:1279`, `hda.rs:1285`). The
  concrete schedule in (d) uses exactly this history; the model cannot replay it without setting
  `saw_stream` explicitly. Summary selection needs an independent non-error cause if the model
  claims all such event placements through the tail.
- **FIFOE consumption is not itself service progress.** `MODEL:225` assigns `progress = bits`.
  Real `hda.rs:2175` counts the overrun, but returns progress only for actual playback work
  (`hda.rs:2213`, `hda.rs:2234`), combined with drain/answer/capture progress at `hda.rs:1336`.
  Concrete input: a stable playback position, no drain/answer, one newly published mask credit
  and FIFOE. The model resets fruitlessness as a progress pass; the code increments it. This
  does not defeat the two-credit mask result, but the states are not one-to-one gate states.

**Gate subcheck — CLOSED for the unchanged gate rule.** Two interrupt credits can produce at
most two nonzero-delta passes, so a third-fruitless-pass assertion inside that exploration would
be vacuous. The separate sequence through both the real gate and its wrapper (`MODEL:434`,
`MODEL:444`, `MODEL:458`), with the always-rearm falsification (`MODEL:474`), is enough to check
Rearm, Rearm, Quarantine and persistent quarantine. The existing direct test additionally covers
progress and quiet-pass resets (`tools/audio-hda-logic-tests/src/tests.rs:695`). This is sufficient
for that rule, not a three-interrupt integration exploration or validation of the model's
`progress = bits` abstraction.

## 5. Scenario crediting and late-mask falsification — CLOSED in source

The held handler snapshots MASKS before publishing entry (`hda.rs:2604`), and service publishes
the count it consumed only on a Rearm branch (`hda.rs:1351`). The cell now waits for
`MASKS > entry_masks` (`kernel/src/test_harness.rs:32621`), then requires consumed count beyond
that mark and INTCTL equal to the expected enabled value (`kernel/src/test_harness.rs:32633`).
It checks every held leg was credited (`kernel/src/test_harness.rs:32703`). In this cell all
handlers run serially on CPU 1 with IF clear; another handler cannot publish past this entry's
mark while this handler is held. The witness therefore identifies its own mask in this topology.

Concrete old-oracle false success: on H4, HELD becomes 4, INTCTL still reads the old enabled
value, and H4 waits before masking. The old cell accepts INTCTL immediately, credits leg 4 and
exits. The late-mask seam explicitly exposes this interval (`hda.rs:2613`, `hda.rs:2625`).
The new cell cannot credit at that point: H4 has neither advanced MASKS nor supplied a mask
credit the service can consume. An early enabled value alone satisfies neither new witness.

The primary hold now has a TSC deadline (`hda.rs:2593`, `hda.rs:2635`), with timeout accounting
at `hda.rs:2610`. The late-mask cell is registered and routed through the IOMMU path
(`tools/xtask/src/main.rs:6934`, `tools/xtask/src/main.rs:21467`); it requires an early enabled
observation for every held leg (`kernel/src/test_harness.rs:32715`). Its extra three-pass wait
is also time bounded, though its timeout result is discarded (`hda.rs:2629`): three extra
passes are requested, not guaranteed after timeout. The early-window and post-mask witnesses
still establish the crediting distinction.

Seat O reports 3/3 passes for each cell and `early_window_enabled=4` in each late-mask run
(`NOTE:349`). I did not run QEMU or the old cell with the new seam. Source inspection confirms
the old oracle can pass prematurely in the exposed interval and the new oracle cannot; those
reported runtime observations remain Seat O's evidence.

## 6. Wording and feature isolation — OPEN one stale contract; other corrections CLOSED

The kill switch is now expressly the single deliberate new product feature (`NOTE:213`,
`NOTE:281`; `kernel/Cargo.toml:446`). The other new features imply `neo-test`
(`kernel/Cargo.toml:1070`). The service's named load-target change, MASKS instead of IRQS, is
expressly the second semantic change (`NOTE:208`, `NOTE:362`). These corrections close.

The principal control descriptions now correctly say PASS on reproducing the race (`NOTE:83`,
`NOTE:126`, `NOTE:277`), matching `kernel/src/test_harness.rs:32683`. **One contradiction remains
at `NOTE:106`: the CP-124 discriminator still says the off cell "must fail with
`audio_hda_left_masked`".** Concrete control trace: service consumes the entry before H masks;
H masks last; the cell records `left_masked=1` and emits PASS `control=race_reproduced` at
`kernel/src/test_harness.rs:32690`. That is not the FAIL this table row still prescribes.
Correct that remaining row; the runtime control inversion itself is sound.

## (a) CP-75 / required pitfall consultation — CLOSED

The table is present at `NOTE:93`, with the revision provenance of unlanded CP entries. The
CP-75 row at `NOTE:101` now permits two fruitless re-arms and quarantines on the third, consistent
with `hda_logic.rs:1245` and the direct gate tests. Read it against
`docs/concurrency-pitfalls.md:3593` and the prior review's consultation of CP-9/72/76/116 and
CP-122/123/124 at their stated revisions. The direct-register/index-data distinction, unchanged
teardown serialization and no-lock/no-print handler still hold. CP-75's "consecutive" rule
means nonzero-delta fruitless passes; a quiet pass resets the count (`hda_logic.rs:1249`).
The separate CP-124 control wording defect is recorded in item 6 above.

## (b) Previous items 1, 3 and 7 — CLOSED, with the same scope limits

- **1, mask race:** `hda.rs:1264` masks, `hda.rs:1273` flushes, `hda.rs:1274` publishes with
  Release, and `hda.rs:1312` consumes with Acquire. No handler mask follows its own credit.
  A missed second handler's credit remains for a later pass; a consumed final credit orders
  the final enable after every completed mask. This assumes the stated same-device read-back
  ordering, eventual service execution and a running controller whose gate allows Rearm.
  Stop/quarantine intentionally remain masked (`hda.rs:1338`, `hda.rs:1354`). The off trace
  still consumes the entry before the late mask and stays masked. This is a latent cross-CPU
  race: product MSI still targets the BSP (`kernel/src/drivers/pci.rs:799`) and service still
  runs under CTRL (`hda.rs:1431`), whose acquisition disables local interrupts
  (`kernel/src/sync/irqsafe_mutex.rs:45`). No current-topology audible failure is established.
- **3, ISR discipline:** read the entire `hda.rs:1248` handler and the revised hold
  (`hda.rs:2596`). The read-back and test waits add no driver, PCI, allocator, scheduler or
  serial lock. The bounded hold uses atomics, TSC and spin hints. Retargeting's CTRL lock
  remains in test-thread context (`hda.rs:2654`). The host handler-discipline test passes.
- **7, emulator limits:** the scenario still requires a running MSI controller and CPU 1
  (`kernel/src/test_harness.rs:32572`). A gate without an emulated HDA device cannot exercise
  it. Emulated `intel-hda`/`hda-duplex` with the none audio backend exercises no physical audio
  device; success establishes neither silicon posted-write ordering/latency nor firmware,
  physical MSI routing, codec quirks or audible quality. The cell does not establish an
  exactly-once status ledger or PCM-frame conservation.

## (c) Product text against 4834bae87 — CLOSED by unchanged product source and prior audit

The re-check range adds only cfg-gated test operations to product source: the consumed-count
store at `hda.rs:1350` and the test helper section beginning `hda.rs:2564`. Its other executable
changes are in the test harness, host tests and xtask; new Cargo features do not alter defaults.
I checked the complete source diff both against `a96f0e50b` and against `4834bae87`. Off mode
still selects the base handler count and service load (`hda.rs:1276`, `hda.rs:1313`).

Relay 1024 independently built and compared the off-mode product kernels to `4834bae87`, finding
1,138 and 1,178 normalized functions unchanged, and kept named atomic targets when checking the
two fixed semantic changes (`Plans/RETURN-2026-12-23-hda-rearm-race-jarvis.md`, item 6, on
`origin/main`). Nothing in this range changes those product operations. I accept that result
continuing to apply. The fresh 0-different-function comparison at `NOTE:358` is Seat O's report;
I did not repeat product link/disassembly builds in this relay. No new test helper leaks into
product code by cfg inspection. This is not a claim of whole-image byte equality.

## (d) B-28 split / whether this change can worsen the handoff — OPEN

`docs/BACKLOG.md:33` on `origin/main` records the correct independent ownership problem and asks
for the replays plus a cross-CPU FIFO-injection cell. The permanent tests are present: the
normal replay pins counts 0 and 2 (`MODEL:564`); the two ignored tests name B-28 (`MODEL:494`,
`MODEL:571`). Both ignored tests fail when explicitly run. Separate design work for B-28 is
reasonable, and the prior lost/duplicate outcomes remain reachable on the base. **However,
unchanged handoff instructions do not imply unchanged delivery under a matched schedule.**

Concrete matched schedule, one handler H on CPU A, service passes S1/S2/S3 on CPU B, a running
playback stream, initially empty shadow and no FIFO error. INTSTS already selects the stream
because BCIS is set. No stop, quarantine, ring answer or further period progress is needed.
All relevant INTCTL writes can land immediately, so posted-write subtleties are unnecessary.

| Step | Common operations | Base / off | Fix |
|---|---|---|---|
| 1 | H increments IRQS and reads the stream summary; pauses before masking (`hda.rs:1249`, `hda.rs:1257`). | IRQS=1, MASKS=0 | Same |
| 2 | S1 loads its count, polls playback with no FIFOE, and finishes. | delta=1; Rearm clears the empty shadow and enables | delta=0; Idle |
| 3 | H masks, flushes in the fix, publishes MASKS=1, pauses before the leaf read. | Mask lands; entry credit already consumed | Mask lands; mask credit now available |
| 4 | S2 loads its count, then swaps the empty shadow and reads the leaf before FIFOE arrives (`hda.rs:2166`). | delta=0 | delta=1 |
| 5 | One FIFOE occurs. H's saved summary selects the stream; H reads BCIS/FIFOE, W1C-clears it and ORs it into IRQ_SDSTS (`hda.rs:1285`). | FIFOE in shadow, hardware clear | Same |
| 6 | S2 reaches its gate/re-arm decision (`hda.rs:1342`). | Idle: preserves shadow | Rearm: `hda.rs:1346` erases FIFOE |
| 7 | S3 polls hardware and shadow. | Overrun count becomes **1** | Overrun count remains **0** |

On the base the controller remains masked after step 3, but the service still polls on its timer;
it therefore delivers this event at step 7. On the fix the mask race closes and INTCTL becomes
enabled, while this particular status is lost. Base references for the same operations are
`kernel/src/drivers/audio/hda.rs:1288`, `:1316` and `:1320` at `4834bae87`.

I replayed this both through a temporary copy of the model (supplying its missing BCIS summary
state) and separately with the actual atomic operations, bit definitions, `StormGate` and
`abi_logic::Queue`. Both give base=1 and fix=0 for this single FIFO error. This is an operation
replay, not a hardware execution. It proves a worse handoff in this interleaving; it does not
show a new class of reachable status defect, a higher failure frequency, PCM loss or a failure
in today's same-CPU product topology. The stronger no-worsening premise in the checklist is
false, so the B-28 split needs that interaction explicitly resolved or acknowledged in the PR's
acceptance scope; merely citing base reachability does not close (d).

## Validation and provenance

- `cargo test -p audio-hda-logic-tests --locked -- --nocapture`: **136 passed, 2 ignored**;
  all four path tallies match Seat O's table.
- `cargo test -p audio-hda-logic-tests --locked b28_known_failing -- --ignored --nocapture`:
  **2 failed as documented**, confirming they are live known-failing properties.
- From `kernel/`, release `cargo check -Zjson-target-spec --locked --features <feature>`:
  **passed separately** for `neo-test-audio-hda-rearm-race`, `...-off` and `...-late-mask`.
  An initial combined invocation selected both exclusive off/late scenario constants and
  failed with duplicate SCENARIO; corrected to the three intended separate configurations.
- Temporary independent probes: **passed**, confirming the forced-event terminal omission,
  base=1/fix=0 matched-schedule delivery, and the same result with real atomics/gate/queue.
  A no-injection copy of the model also found **0 fixed stuck paths** (2,108,578 serialized
  paths; 537,985,745,328 concurrent paths), with stuck paths in both broken controls.
- `git diff --check a96f0e50b 30361ad4e`: passed.
- Semantic-search health check unavailable; used direct reads and exact-symbol searches.
- No QEMU run (executable unavailable), physical-device run, fresh product disassembly build
  or close-gate run. QEMU/regression passes and the fresh text counts in NOTE are Seat O's.
  The reviewed branch was not changed.

Cleanup: removed the relay-created `.relay-1031` worktree, its temporary probes/logs/binaries and build output after `cargo clean`; pruned worktree metadata. No pre-existing files or build output were removed.

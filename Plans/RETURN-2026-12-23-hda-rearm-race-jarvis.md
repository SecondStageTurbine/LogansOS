<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1024 — OT-126 HDA re-arm race — jarvis

**Verdict: FAIL the full checklist.** The mask/read-back/publication change closes the persistent
masked-controller race. It does not establish exactly-once consumer status delivery across CPUs;
the host model omits that handoff, and the scenario can credit a re-arm before its interrupt has
even masked. These status handoff problems already exist in the base when handler/service overlap;
this review does not claim that the counter change introduced them.

Reviewed the exact `5b1c44ea0..a96f0e50b` range on `claude/ot126-hda-rearm-race`, all nine files,
including `tools/audio-hda-logic-tests/src/lib.rs`. The fetched branch tip was `a96f0e50b`.
`4834bae87` is its code base: the intervening changes through `5b1c44ea0` change only the note.
Line references below are at `a96f0e50b` unless a revision is explicitly stated.
`hda.rs` means `kernel/src/drivers/audio/hda.rs`; `hda_logic.rs` and `abi_logic.rs` are
in the same directory. `test_harness.rs` means `kernel/src/test_harness.rs`, and `NOTE`
means `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md`.

## 1. Base race and closure, including a second interrupt — PASS for the stated mask race

The final note correctly qualifies the race as **latent** in the current product topology
(`Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:158`). MSI targets the BSP
(`kernel/src/drivers/pci.rs:799`); service spawning uses the current CPU's queue
(`kernel/src/sched/scheduler.rs:641`), and timed wakes use the token's CPU
(`kernel/src/sched/scheduler.rs:2569`). Service holds `CTRL` for the pass
(`kernel/src/drivers/audio/hda.rs:1427`); its mutex disables local interrupts before acquisition
(`kernel/src/sync/irqsafe_mutex.rs:45`). On that same CPU, the handler and pass cannot interleave.
Thus there is no demonstrated current-topology product failure or proven audible symptom.

On separate CPUs the base/off trace is real: A increments `IRQS`; B loads the new entry count,
consumes the delta and enables INTCTL; A then masks. Later passes see zero entry delta, so INTCTL
stays zero. The off branches preserve these operations (`hda.rs:1249`, `hda.rs:1277`,
`hda.rs:1314`, `hda.rs:1348`). Without a flush, simply changing counters still permits a posted
mask to land after B's enable.

The fix writes zero, reads INTCTL back, then publishes `MASKS` with Release (`hda.rs:1264`,
`hda.rs:1273`, `hda.rs:1274`); service consumes it with Acquire (`hda.rs:1312`). Under the
same-device read-back ordering assumed by the note/model, B cannot consume A's credit before
A's mask has reached the device. A second handler's later mask has its own later publication;
if a pass misses that publication, a subsequent pass consumes it. After the last completed
mask, eventual consumption of the final count orders an enable after every mask. This also
holds if handlers execute concurrently: a delayed publication cannot erase another RMW's
credit. There is no handler mask after its own publication. Same-CPU execution is the simpler
serialized case.

This is a liveness argument for a running controller, eventual service execution, and a gate
that permits re-arm. Stop/quarantine deliberately stay masked; no claim of unconditional
re-enabling is appropriate (`hda.rs:1338`, `hda.rs:1350`). Publication does **not** mean the
handler's later acknowledgements or status publication have completed.

Independent finite exploration of two handlers, three service loads and per-producer posted
writes found zero fixed stuck paths: 3,141 terminal paths with serialized handlers and 197,712
with concurrent handlers. Entry-count and mask-without-flush controls had stuck paths in both
cases. This extra model checks only mask liveness, with the same flush assumption; it does not
prove consumer delivery or device ordering on silicon.

## 2. No lost or duplicate consumer delivery — FAIL across CPUs

The count credits are conserved for the re-arm decision, but the stream-status handoff is not
exactly once. The consumer polls both hardware and an ISR shadow (`hda.rs:2162`); the ISR clears
the hardware leaf and publishes the shadow separately (`hda.rs:1285`, `hda.rs:1286`,
`hda.rs:1287`). Re-arm also clears that shadow unconditionally (`hda.rs:1346`). Neither path
excludes the handler on another CPU.

**Lost later event:** H1's summary includes the playback stream, and it has published
`MASKS=1` but has not reached its stream-leaf read. B starts a pass with delta 1 and finishes
its playback status read at `hda.rs:2162`, seeing no FIFO error. A FIFO error now occurs
while masked. H1 reads the stream leaf, W1C-clears FIFOE, and ORs FIFOE into `IRQ_SDSTS`.
B then executes its re-arm, storing zero into `IRQ_SDSTS` at `hda.rs:1346`. On the next pass,
both hardware and shadow are zero. The FIFO error never reaches `slot.queue.note_overrun()`
(`hda.rs:2171`). This counterexample does not require a second MSI to be emitted while masked:
the newly set leaf bit is consumed by H1 itself after its publication of re-arm credit.

**One event delivered twice:** H1 masks, flushes and publishes its credit. It reads FIFOE at
`hda.rs:1285` and pauses before W1C. B swaps an empty shadow and reads the still-set hardware
FIFOE at `hda.rs:2162`, calls `note_overrun`, and completes its re-arm/shadow clear. A resumes,
W1C-clears FIFOE and publishes that same FIFOE to the shadow. B's next pass consumes the shadow
and calls `note_overrun` again. One FIFO event increments the consumer-visible overrun count
twice (`kernel/src/drivers/audio/abi_logic.rs:475`, `abi_logic.rs:485`).

Sequential replay tests using the actual atomic operations, bit definitions and `abi_logic::Queue`
confirm an overrun count of 0 when status publication precedes the re-arm clear and 2 in the duplicate trace. They are operation
replays, not executions of the complete ISR under real hardware. These particular overlaps are
excluded by today's same-CPU topology, but permitted by the cross-CPU topology the new cell
intentionally creates. No PCM-frame loss or duplication is established by these examples.

## 3. Interrupt handler lock discipline — PASS

Read the complete handler (`hda.rs:1248`) and its callees: volatile register accesses
(`hda.rs:274`, `hda.rs:282`, `hda.rs:286`, `hda.rs:294`), pure `isr_plan`/`pending_add`, and
atomic operations. The new read-back acquires no lock. The test hold (`hda.rs:2576`) uses
atomics and a bounded spin, with no driver, PCI, scheduler, serial or allocator lock. MSI
retargeting takes `CTRL` only from test thread context (`hda.rs:2604`), never from the ISR.
The interrupt wrapper calls the handler and then the local APIC EOI (`kernel/src/arch/x86_64/idt.rs:1279`);
EOI writes the APIC register (`kernel/src/arch/x86_64/apic.rs:340`).

## 4. Model/code one-to-one correspondence — FAIL

The four modeled fixed-handler steps correspond to entry count, mask posting, read-back and
mask publication (`tools/audio-hda-logic-tests/src/rearm_model.rs:46`). However the handler then
ends in the model, while the real handler continues through summary-selected leaf reads, W1C,
shadow ORs and `PENDING` publication (`hda.rs:1279`). The model has one handler PC and two write
queues (`rearm_model.rs:61`), no second handler, leaf state, consumer, EOI, or stop state.
It cannot express either concrete trace in item 2. Its 63 fixed paths are not all interleavings
of the complete handler, consumer, re-arm and second interrupt.

The model's service rule is also different: any changed count posts an enable
(`rearm_model.rs:141`). Real service drains, checks running state, and asks `StormGate`
(`hda.rs:1318`, `hda.rs:1338`, `hda.rs:1342`). Concrete omitted history: three consecutive
passes each see delta 1 and no progress. The model re-enables on all three; real
`StormGate::observe` returns Rearm, Rearm, Quarantine (`kernel/src/drivers/audio/hda_logic.rs:1245`).
The terminal helper likewise re-enables any unconsumed count without consulting the gate
(`rearm_model.rs:173`). This is a useful abstraction of the narrow ordering bug, not a
one-to-one model of the code or an exactly-once proof.

## 5. Base/fix scenario and failing control — FAIL the oracle contract; runtime result OPEN

Both feature configurations pass release `cargo check`. The scenario does retarget MSI to
CPU 1 (`kernel/src/test_harness.rs:32575`); the APIC helper rejects an unregistered destination
(`kernel/src/arch/x86_64/apic.rs:435`), and the PCI helper finds the MSI capability, writes its
low address and checks read-back (`kernel/src/drivers/pci.rs:828`). The unchanged high address
is initialized to zero by MSI setup (`pci.rs:808`). Test registration and IOMMU routing include
both cells (`tools/xtask/src/main.rs:6918`, `main.rs:21456`).

**Premature success trace:** the first three held interrupts complete normally. On H4, A
observes the required service starts and increments `DEBUG_REARM_RACE_HELD` to 4 at
`hda.rs:2590`, then pauses before returning to its mask at `hda.rs:1264`. B sees held advance
(`test_harness.rs:32605`). INTCTL still contains the old enabled value. The wait explicitly
accepts that value immediately (`test_harness.rs:32617`), increments `rearmed`, and continues
(`test_harness.rs:32620`). The next loop sees held=4 and exits (`test_harness.rs:32585`), then
reports PASS (`test_harness.rs:32676`). H4 has not masked, published a mask count, or been
re-armed. Acquire of the held marker cannot order operations that occur after its Release.
This can certify the fourth leg without testing the fix on it. The note's promised assertion
that `MASKS` and service consumption advanced together is absent (`NOTE:80`); masks/rearms are
only printed (`test_harness.rs:32646`). Require a post-mask/completion witness and a subsequent
service consumption/re-arm before accepting INTCTL.

The control deliberately **passes the harness when the defect is observed**
(`test_harness.rs:32656`, `test_harness.rs:32663`). Thus the underlying enabled-INTCTL property
fails as intended, but the literal documented control result `FAIL reason=audio_hda_left_masked`
(`Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:83`, `NOTE:126`) is not what this code emits.
For the concrete old-order trace in item 1, control records `left_masked=1` and emits PASS
`control=race_reproduced`. That inversion is reasonable negative-test design, but the
dispatch/note's failure contract needs reconciliation.

I did not run either QEMU cell, transplant the seam onto the base, or execute the existing
audio integration cells: QEMU is unavailable. The three fixed passes, three inverted control
passes, and other audio-cell passes at `NOTE:184` are Seat O's reported results, not mine.
The absence of a runtime run is an open evidence item, not a claimed runtime failure.

## 6. Feature isolation — FAIL the literal all-features clause; product text scope PASS

The two `neo-test-audio-hda-rearm-race*` features imply `neo-test` (`kernel/Cargo.toml:1070`),
and the new seam/APIC/PCI functions are compiled only under the race-test feature
(`hda.rs:2565`, `apic.rs:434`, `pci.rs:827`). Harness code is test-only. The host module is
under `cfg(test)` (`tools/audio-hda-logic-tests/src/lib.rs:89`).

The literal claim that **all** new Cargo features are test-only is false:
`audio-hda-rearm-on-entry = ["audio-hda"]` (`kernel/Cargo.toml:446`) is an intentional product
kill switch. It enables no `neo-test` feature, and its product branches select the old behavior
(`hda.rs:1276`, `hda.rs:1313`). This is explicitly required by the note (`NOTE:115`), not an
accidental test-seam leak. It needs to be acknowledged as an exception to checklist wording.

Independently built eight release product kernels with the pinned toolchain, a fixed
`NEO_BUILD_ID=relay1024`, and `cargo rustc -Zjson-target-spec --release --locked [--features ...]
-- -Zlocation-detail=none`, from `kernel/`. Compared `4834bae87` to `a96f0e50b`, normalizing
function addresses, symbol hashes, RIP displacements and anonymous read-only-data locations,
while retaining named atomic targets. Result:

| Product configuration | Comparison with base |
|---|---|
| default, no audio | 1,008 functions unchanged; raw `.text` byte-identical |
| default + audio-hda, off mode | 1,138 functions unchanged after layout normalization |
| default + audio-bringup-capture, off mode | 1,178 functions unchanged after layout normalization |
| default + audio-hda, fix | Two functions differ: `audio_hda_interrupt_body` gains the INTCTL read; `hda::service_thread` loads MASKS instead of IRQS |
| default + audio-bringup-capture, fix | The same two changes |

The off-mode audio-only build initially showed 29 nearest-symbol annotation differences from
anonymous read-only-data placement; their differing target locations had matching byte prefixes,
and layout normalization removed those differences. No new test helper appeared in product
text. The fix also changes branch displacement/alignment padding within the handler. Whole-image
byte equality is not claimed for audio builds. Kernels with `audio-hda` enabled change for the
fix; kernels without it do not compile this module (`kernel/src/drivers/mod.rs:16`). Enabling
the product off switch restores the old normalized instructions. Other feature combinations
were inspected by cfg, not individually built.

The note's claim of only one changed function (`NOTE:204`) masks away the changed counter
target (`NOTE:207`). The service load's target is a semantic code change even though the
instruction shape is identical; this comparison preserves it. No product semantic text
changes beyond those two intended fix changes were found in the built configurations.

## 7. What a device-less emulator gate does not cover — PASS, with these limits

There are two meanings to distinguish. With no emulated HDA function, neither new cell can
exercise the race: `audio_hda_running()` requires a running controller, followed by an MSI-mode
check (`test_harness.rs:32569`). The host model alone cannot substitute for those paths.
The actual xtask cells attach `intel-hda` plus `hda-duplex` with a `none` audio backend
(`tools/xtask/src/main.rs:19050`), so they need no physical audio device and do exercise an
emulated MSI/driver path. They also require an available CPU 1; the ordinary SMP default is
one (`main.rs:9596`), while the reported runs use four.

Even successful emulated cells do not establish physical PCI/PCIe posted-write/read-back
ordering, its latency or a non-stalling read on a real controller; physical MSI routing and
firmware behavior; real codec quirks; or playback/capture quality. The race cell issues vendor
verbs and checks INTCTL, not an exactly-once stream/status ledger, PCM samples, two overlapping
handlers, or all acknowledgement/re-arm schedules. The host model supplies a modeled flush
ordering assumption, not a measurement of it. No silicon or audible result was checked here.

## Required pitfall-bank item — FAIL one claim; section present

The required consultation table is present (`Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md:93`).
Checked CP-9/72/75/76/116 in the bank, CP-122 at `4834bae87`, CP-123 at `ea24e440d`, and
CP-124 at `0b6a8b20e`, rather than assuming the unpublished entries were on main. The
direct-register/index-data distinction, BSP boot/service ordering and unchanged revoke
serialization are consistent with the cited code. The new handler work adds no print or lock.

However the CP-75 row says service re-enables **only after a pass that made progress**
(`NOTE:101`). Input `StormGate::new().observe(1, false)` returns Rearm, as does the second
fruitless pass; only the third quarantines (`hda_logic.rs:1257`). That assertion is false in
both base and fix. Correct the row to describe the two-pass allowance. The table also cannot
stand in for the missing cross-CPU status handoff argument in items 2 and 4.

## Validation and scope

- `cargo test -p audio-hda-logic-tests --locked`: **131 passed**, including all four re-arm
  model tests and existing storm-gate/handler-discipline tests.
- From `kernel/`, `cargo check -Zjson-target-spec --release --locked --features
  neo-test-audio-hda-rearm-race` and the corresponding `...-off`: **passed**. The first plain
  check without `-Zjson-target-spec` was rejected by Cargo; the corrected invocations passed.
- Eight product release builds and disassembly comparisons: **passed**, as detailed in item 6.
- Four temporary operation-replay checks: **passed**, confirming the lost-status, duplicate
  overrun, pre-mask held-marker and actual storm-gate outcomes described above.
- Temporary two-handler exploration: **passed** its positive/negative assertions, with the
  narrow scope and path counts stated in item 1.
- Semantic-search health check failed; used direct file reads and exact-symbol searches.
- No QEMU, close-gate, physical-device run or changes to the reviewed branch.

Cleanup: ran `cargo clean` for the relay-created `.relay1024` worktree and removed that worktree, its temporary replay/comparison scripts and all generated build output; pruned worktree metadata. No pre-existing files or build output were removed.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-126: the HD Audio service can re-arm before the handler's mask lands

Found while building the deterministic codec-identity check (relay 903; recorded in CP-124). A product defect on
the audio path, so it gets its own branch, review and PR. This note proposes the smallest fix, its test and its cost.
The fix is built (`d741fc26d` and after); what the build found is in **Built** at the end.

## The defect
The handler (`hda::handle_interrupt`) counts itself first, then masks:
1. `IRQS.fetch_add(1)` (entry);
2. read INTSTS;
3. `INTCTL = 0` (the mask), then `MASKS.fetch_add(1)`;
4. acknowledge the stream and RIRB status bits, then add to `PENDING`.

The service (`service_pass`; on another CPU, see **Built** for when that happens) re-arms on `IRQS`:
- `delta = IRQS - seen_irqs`;
- drain;
- `gate.observe(delta, progress)` returns `Rearm` for any `delta > 0` until the storm limit;
- on `Rearm`, `INTCTL = intctl` (enable).

The interleaving:
| CPU A (handler) | CPU B (service) |
|---|---|
| `IRQS += 1` | |
| | reads `IRQS` (delta 1), drains, `Rearm`: `INTCTL = enabled` |
| `INTCTL = 0` | |

The controller ends masked, and the interrupt that caused it is already counted. The next pass sees `delta = 0` and
returns `Idle`, so it never re-arms. Interrupts stay off until something else enables INTCTL (a stream START, through
`hw_start`).

**The consequence, exactly (relay 1007 item 1).** What this trace demonstrates is a persistent loss of controller
interrupt delivery: INTCTL stays masked until something else enables it, such as a playback START
(`hda_start`'s `intctl_enable!`). It is **not** shown to stall a stream, lose a period or cause a storm:
- playback and capture keep polling their stream positions every service pass;
- the service sleeps one tick between passes whether or not an interrupt came;
- verb callers poll for their responses.

So no audio path here waits on the interrupt, and an earlier draft's "interrupt-driven latency is lost" was wrong:
that latency doesn't exist in this driver. What is lost is:
- the masked interrupt path;
- the IRQ diagnostics, which freeze;
- the storm gate's sampling (it sees no interrupts, so it measures nothing).

No audible symptom is proven.

## The smallest fix: re-arm on a count published after the mask
1. The service's delta reads `MASKS` instead of `IRQS`: a count the handler bumps only after its mask write.
2. Before bumping it, the handler reads INTCTL back once. The read is non-posted: it can't complete until the mask
   write has reached the controller, so a service that sees the new `MASKS` can't have its enable overtaken by a
   mask still in flight. Without it, a posted mask write from CPU A could still be on its way when CPU B's enable
   is issued.
3. `MASKS.fetch_add` uses Release and the service's load uses Acquire. On x86 these compile to the same `lock add`
   and plain load; they state the order intended.

What doesn't change:
- `IRQS` keeps counting entries (diagnostics, the storm cell's "pending bounded" check);
- the gate's arithmetic, `PENDING`, and the order of the handler's mask and acknowledgements;
- the handler still takes no lock.

An entry that finds `MMIO == 0` (after stop) returns before masking, so it adds no `MASKS`: the service never re-arms
for it, which is right (nothing to re-arm).

**Why not the other options:**
- **Move `IRQS += 1` after the mask.** Same idea, but `IRQS` would no longer count entries that return early, which
  the stop path's diagnostics use. Two counters with one meaning each is clearer.
- **Make the service re-arm whenever INTCTL reads 0.** That re-arms after a deliberate stop or quarantine mask and
  turns a masked controller into a storm source. It needs the state check the gate already does, so it's a bigger
  change.
- **Take a lock in the handler.** I-14(a) forbids it, and the handler's whole design is lock-free.

## Its test
**A neo-test seam forces the interleaving.** With `neo-test-audio-hda-rearm-race`, the handler, after its entry
count and before its mask, waits (bounded, IF=0, test kernels only) for the service to finish one pass that saw it.
That is the bad order, made certain rather than lucky.

**The cell, `audio_hda_rearm_race`.**
- It boots the codec-identity path, sends 4 verbs with the seam armed, and after each requires:
  - the controller re-armed within a bounded number of ticks (`intctl_now == intctl_enabled`);
  - `MASKS` and the service's count advanced together.
- It passes only if the service re-arms after every forced interleaving.

**Control.** The same cell built against today's `IRQS` delta (a second feature that keeps the old source) must
observe `left_masked`, and passes when it does (`control=race_reproduced`). That shows the seam really produces the race and that the fix is what closes it.

**Existing cells:** codec_identity, its control, storm (whose fruitless-interrupt count must still quarantine),
recovery, playback, the bring-up and capture cells.

**Host:** the gate's logic is unchanged (`hda_logic::observe` takes a delta either way). A host model like
`window_model.rs` can walk the handler's and service's steps for both delta sources. With `IRQS` an interleaving
leaves the controller masked with nothing pending; with `MASKS` none does.

## Pitfall-bank consultation (relay 1007 item 5)
Entries on `main` are cited from `main`. CP-122 is on the audio stack (#231 @ `4834bae87`), CP-123 on the
deferred-log branch (`ea24e440d`) and CP-124 on the codec-identity branch (`0b6a8b20e`), none landed yet. Their
content is cited from those revisions, not inferred from the numbers.

| CP | Its trap | This change | Discriminator |
|---|---|---|---|
| CP-72 (an edge-triggered line left asserted when the ISR returns) | An edge source that is still asserted at ISR exit never interrupts again. | **Not applicable as written.** HDA uses MSI, and the handler acknowledges every status bit it read. This race isn't the device's line; it's the driver re-enabling INTCTL before its own mask lands. The shared rule (re-check after the last acknowledgement, so no event is lost between acknowledgement and re-enable) is what the fix applies to the enable: the service re-enables only on a count published after the mask. | `audio_hda_rearm_race` and its off control (below). |
| CP-75 (a level-triggered line EOI'd or unmasked while the device still asserts it) | Unmask while still asserted gives a storm. | **Guarded, unchanged.** The service re-enables on any pass whose delta is non-zero, progress or not, until the third consecutive pass without progress quarantines (the gate allows two fruitless re-arms; corrected after relay 1024). The fix changes which count the gate reads, not its rule: the gate gets the same deltas, later. | `audio_hda_storm` (fruitless interrupts must still quarantine, pending bounded); host `storm_gate_quarantines_after_three_fruitless_passes`. |
| CP-76 (two writers interleaving on the I/O APIC's index/data pair) | An index/data register pair written from two contexts. | **Not applicable.** HDA's INTCTL is a direct 32-bit register, not an index/data pair; its enabling writers are serialised by the driver lock. Recorded because the ordering here is also between two writers (the handler's mask, the service's enable) of one register. | Review item. |
| CP-116 (a driver that starts its service thread from its boot probe) | Interrupts taken before the service exists. | **Unchanged.** The handler still masks on entry; before the service runs, the controller stays masked. With the fix, an interrupt taken before the service exists bumps `MASKS` after its mask, and the service's first pass sees it and re-arms (the same `rearms > 0` that `audio_hda_codec_identity` requires). | `audio_hda_codec_identity` (`rearms > 0`), `audio_hda_no_iommu`. |
| CP-122 (authority checked at lookup, used after the revoke returned; #231 @ `4834bae87`) | Publication after revoke. | **Not touched, and teardown checked.** The case relay 1007 names: the last handle closes while an interrupt is pending. Teardown runs `hw_stop` first, which removes the stream's bit from `intctl` under the driver lock. A later re-arm, on either count source, writes the current `intctl` without that bit, so pending mask credit can't restore a removed stream's interrupt. The fix changes only the count the service reads. | `audio_hda_playback` (revoke legs), `audio_hda_revoke`, `audio_hda_recovery`. |
| CP-123 (a serial print under a driver lock; `ea24e440d`) | A wait under the driver lock. | **Not applicable.** The fix adds one MMIO read in the handler (no lock) and no print anywhere. | `audio_hda_bringup_capture_churn` (START hold bound) stays armed. |
| CP-124 (a counter shared by an interrupt handler and thread context that brackets an MMIO write; `0b6a8b20e`) | Classifying a read by a thread-side counter can excuse a fault. | **Applies to the method, and avoided.** The fix doesn't classify: the service consumes a count the handler publishes after a non-posted read-back of its own mask (Release), loaded with Acquire. It records this race as CP-124's product finding. The test-only window protocol there is independent, and is unchanged by this fix. | `audio_hda_rearm_race` (on) and `audio_hda_rearm_race_off` (must observe `left_masked`, and passes when it does: `control=race_reproduced`), plus a host model of both count sources. |
| Release/Acquire on a count (CP-9, store→load reordering) | A count read before the write it stands for. | **Guarded.** On x86 the `lock add` orders the earlier MMIO read and the mask write before the count is published, and the read-back makes the mask non-posted first. The Release/Acquire states the order for other architectures. | Review item; the host model. |

**Teardown rows (relay 1007).** Closing the last handle while an interrupt is pending removes that stream's bit
(`hw_stop`, from `teardown`), as above. If the handler's `MASKS` bump lands after teardown, the next pass sees a delta and re-arms with the
current `intctl`, which lacks the bit. That is one harmless re-enable of the controller summary bit, bounded by the
storm gate.

## The off mode (PM, 2026-12-13)
The fix is on wherever `audio-hda` is built. Its off mode is a feature, `audio-hda-rearm-on-entry`, off by default.
(Cargo features only add, so the switch is the feature that brings back the old code; an "on by default" feature
would have to be removed from every image's feature list to turn the fix off.) The off mode is today's code, bit for
bit:
- the service's delta reads `IRQS`;
- the handler has no read-back flush and bumps `MASKS` Relaxed.

How the old behaviour stays provable:
- **Off is the previous layer.** With the off mode built, the non-test HDA kernels (default+audio-hda,
  default+audio-bringup-capture) must disassemble identically to the base commit, with addresses and anonymous
  symbol names masked. This is the same check as for the codec-identity change.
- **The control proves the old path fails as it does today.** The control cell (`audio_hda_rearm_race_off`) is
  `audio_hda_rearm_race` built with the off mode. With the seam forcing the interleaving, it must observe the
  controller left masked. It then *passes* (`control=race_reproduced`), as the other controls do (relay 1024
  item 5). If it ever fails to see `left_masked`, the seam no longer reproduces the race, and the fix's test proves
  nothing.
- **On must fix it.** `audio_hda_rearm_race`, without the off mode, must re-arm after every forced interleaving.

Why keep an off mode for a defect fix at all: the kill-switch rule asks that a change be switchable back to the
previous layer, and this one changes when interrupts are re-enabled on a live device. If the read-back flush or the
new count source misbehaves on some controller (a read that stalls, or a count that never moves on a chip that
interrupts differently), turning the feature off restores today's polling-backed behaviour without a revert. Once
the fix has run on the Lenovo and the Zenbook, the off mode can be retired with a note, the way other kill-switches
are.

## What it costs
- **Product handler:** one extra uncached MMIO read per interrupt (the INTCTL read-back), about a microsecond on
  QEMU, under 1 µs on PCIe silicon. The handler already does one INTSTS read and up to 31 status reads, so this is
  one more of the same kind.
- **Product service:** none (it loads a different atomic).
- **Code:** about ten lines in `hda.rs` (the read, the counter switch, two orderings) behind the feature, a seam,
  one cell and its control, and a host model.
- **Risk:** the re-arm waits for the handler to finish its mask instead of racing it, a shorter window than before;
  no new wait.
- **Gate:** kernel-touching, not the SMP core (one driver's own handler and service). Quick tier per PR, and the
  full tier in its landing batch.

## Order
It branches from #231's head and lands after the audio stack. It isn't part of #231 (PM, 2026-12-13). The
codec-identity check's window protocol (CP-124) stays test-only and is independent of this fix. With the fix, the
read-back the check takes in the handler becomes the product's own flush read in effect, but the check keeps its
own copy so it still tests the mask on its own.

## Built (2026-12-13)
**What the build found: the race can't happen on today's kernel.** The interrupt and the service share a CPU:
- the MSI targets the BSP (`configure_msi_fixed_vector`, `msi_address_for_bsp`);
- the service thread is spawned from boot on the BSP (`start_service`, called from `main.rs` and the harness). Spawns
  go to the current CPU's ready queue, and its tick-sleep wakes return it to the CPU in its token, so it stays there;
- its pass runs under `CTRL`, an `IrqSafeMutex`, so interrupts are off on that CPU for the whole pass.

So the handler runs either wholly before or wholly after a pass, never inside one. Both writes come from the same CPU,
so they also reach the controller in order. The first build of the cell showed this: the seam's hold waited for a
pass that could only run on the CPU it was holding.

The defect is real but latent: one change away from happening. Any of these opens it:
- the MSI aimed at another CPU (interrupt balancing, per-CPU vectors);
- the service thread moved (a balancer, work stealing, or `start_service` called from a thread on an AP);
- a second service context.

Nothing pins today's arrangement or asserts it. I kept the fix because it costs one read per interrupt and makes the
driver correct whichever CPUs run it. Closing the gap the other way (asserting the two stay on one CPU) would turn
each of those future changes into a panic instead.

**So the cell moves the interrupt.** `audio_hda_rearm_race` retargets the controller's MSI to CPU 1 before its verbs
(test kernels only: `apic::msi_address_for_cpu`, `pci::set_msi_address_for_test`, `hda::debug_retarget_msi`), so the
handler and a pass really overlap. The seam records the CPU its held entry ran on; the cell fails unless it is 1.
- Not every verb's response interrupts (the verb's own polling can acknowledge RINTFL first), so the cell sends
  verbs until 4 have been held. A seam still armed after a verb is not a failure; the cell allows up to 200 verbs.
- A hold that runs out (no pass ran while it waited) is counted and reported, not taken as a race run.

**Results (local QEMU, NEO_SMP=4):**
| Cell | Result |
|---|---|
| `audio_hda_rearm_race` (3 runs) | pass: `irq_cpu=1 attempts=4 held=4 timeouts=0 rearmed=4 left_masked=0` |
| `audio_hda_rearm_race_off` (3 runs) | pass (the race reproduced): `irq_cpu=1 attempts=1 held=1 rearmed=0 left_masked=1` |
| codec_identity, storm, recovery, playback, bringup, bringup_capture, capture, revoke, no_iommu, dma_fault | pass |

Host model (`tools/audio-hda-logic-tests/src/rearm_model.rs`): every interleaving of one handler with three service
passes, each CPU's writes posted and landing in order per CPU. Today's code has runs that end masked for good. So does
a mask count published without the read-back, which shows the read-back is needed. The fix has none, over 63 runs that
include a pass inside the handler's window.

**Kernel text** (release, `-Zlocation-detail=none`, the same toolchain and build id; base `4834bae87`). The functions
were compared one by one, with addresses, symbol hashes and anonymous names masked. Whole-section hashes can't be
compared directly: a different feature set changes the crate's symbol hashes, and so the order of functions in
`.text`.
| Build | vs base |
|---|---|
| default+audio-hda, off mode | 1138 functions, 0 differ |
| default+audio-bringup-capture, off mode | 1178 functions, 0 differ |
| default+audio-hda, fix | 1 differs: `audio_hda_interrupt_body` gains `mov 0x20(%rax),%ecx` (the INTCTL read-back) before `lock incq MASKS` |
| default+audio-bringup-capture, fix | the same |

The comparison masks addresses, so it hides the service's change, which is semantic: its one counter load reads
`MASKS` instead of `IRQS` (`mov MASKS(%rip),%rcx`). That makes two semantic changes in all, the handler's read-back and
the service's load target (relay 1024 item 6, whose comparison kept named targets). On x86, Acquire and Relaxed loads
are the same instruction.

**Features.** Every new Cargo feature is test-only (it implies `neo-test`) except `audio-hda-rearm-on-entry`. That
one is the deliberate product kill switch: with it on, the product text is today's.

## Plan for relay 1024 (Jarvis), 2026-12-24: not built yet, for the PM's word
The review passes the mask race itself (item 1) and the handler's lock discipline (item 3). Below, for each failure,
is what this change does, what goes to a separate backlog item, and the test that would show the answer wrong.
Pitfall bank consulted: CP-14 (a lost wake from publish/consume order), CP-78 (status published before the
data it stands for), CP-80 (a wait bounded by spin iterations) and CP-75 (the gate's rule).

**Item 2, exactly-once status delivery across CPUs: split into a backlog item, not fixed here.** The reviewer's two
traces are real and already exist on the base:
- **lost:** the handler publishes its re-arm credit before it reads and clears the stream status, and the service's
  re-arm then stores 0 into `IRQ_SDSTS` over the handler's later OR;
- **duplicate:** the service reads the hardware leaf while the handler is about to W1C-clear it and publish the same
  bit.

Neither needs this change, and both need handler and service on different CPUs, which today's product topology
doesn't allow (item 1). Fixing them means one owner per status bit:
- either the handler alone clears and publishes, and the service only swaps the shadow; or the service alone reads
  hardware;
- the credit is published after the status, not before;
- the unconditional shadow clear at re-arm goes away.

That changes the polling path too (poll mode has no handler), so it is a design of its own, with its own review.
**Backlog item:** "HDA stream/RIRB status: exactly-once delivery when handler and service run on different CPUs".
- **Falsification test:** the reviewer's operation replays, made permanent host tests over the real atomics and
  `abi_logic::Queue`. One FIFO error must give exactly one overrun: today the lost trace gives 0 and the duplicate
  trace gives 2, and both tests are marked as known failures until the item lands.
- **On QEMU:** a cell with the MSI on CPU 1 that injects a FIFO error inside a held handler window and requires
  exactly one `EPIPE`.

**This change narrows its own claim to match.** The note and the PR claim only the mask race: a running controller
with interrupts pending is always re-armed eventually. They do not claim exactly-once status delivery across CPUs.

**Item 4, the host model: fixed here, by narrowing and by adding what was missing.**
- **The handler gets its whole tail:** summary read, leaf read, W1C, shadow OR, `PENDING`.
- **The service gets the real gate:** `StormGate::observe` itself, included from `hda_logic.rs`, not "any delta
  re-arms". It also gets the running check, and the end-state helper gets the same rule.
- **Two handlers, serialized and concurrent.** The reviewer's own counts (3,141 and 197,712 terminal paths) are a
  cross-check for the mask-liveness property.
- **What it asserts:**
  - mask liveness: no stuck path for the fix; stuck paths for the off mode and for the mask without read-back;
  - the gate: three fruitless passes give Rearm, Rearm, Quarantine and no enable after it;
  - status delivery: the lost and duplicate traces are *reachable*, on base and fix alike, as a test that will flip
    when the backlog item lands.
- **Falsification test:**
  - remove the read-back from the fixed handler, and the stuck-path count must go from 0 to non-zero;
  - make the gate re-arm on the third fruitless pass, and the gate assertion must fail;
  - give status a single owner in the model, and the reachability test must flip.

**Item 5, the scenario can credit a re-arm before its interrupt has masked: fixed here.**
- **The cause:** the cell accepts `intctl == enabled` as soon as `HELD` advances, and on the last leg the held handler
  hasn't masked yet.
- **The fix:** the seam records `MASKS` at its own entry. A leg is credited only when all three hold:
  - `MASKS` has passed that value, so this handler's mask was published;
  - `REARMS` has advanced after that;
  - INTCTL reads enabled.
- It also adds the assertion the note promised: across each leg, `MASKS` and the service's consumption advance
  together.
- **CP-80:** the seam's 50,000,000-spin bound becomes a TSC deadline, so its length doesn't depend on the CPU.
- **Falsification test:** a test-only delay between the seam's `HELD` increment and the mask (a second seam flag).
  The old cell passes with it; the new cell must keep waiting and credit the leg only after the mask and a later
  re-arm. With the fix off, the control must still see `left_masked`.

**The control's contract (item 5's second half): wording fixed here.** The control *passes* when it observes the
defect (`control=race_reproduced`). The note's "must fail with `reason=audio_hda_left_masked`" is corrected to say
so.

**Item 6, "all new features are test-only": wording fixed here.** Every new feature is test-only except
`audio-hda-rearm-on-entry`. That one is the deliberate product kill switch, and with it on the product text is
today's. The kernel-text paragraph also names the service's change: its counter load targets `MASKS` instead of
`IRQS`. That is a semantic change even though the instruction is the same.

**The CP-75 row: corrected here.** The service re-arms on any pass whose delta is non-zero, progress or not, until the
third consecutive pass without progress quarantines. It does not re-arm "only after a pass that made progress".

**Cost:** test, model and doc changes, plus the seam. The product handler and service are unchanged from
`a96f0e50b`, and the kernel-text proof is re-run. Local QEMU: the race cell and its control, three runs each, plus the
regression set. Close-gate. It stacks on #231 as before.

## Built for relay 1024 (2026-12-24)
The PM approved the plan above.

**What this change claims: the mask race only.** A running controller with a mask pending is always re-armed
eventually, by a pass that consumed that handler's mask count. It makes no claim about exactly-once status
delivery across CPUs: that is backlog **B-28** (`docs/BACKLOG.md`, row added on main at `e619899f7`), pre-existing on
the base, and not designed or built here.

**Item 4, the model** (`tools/audio-hda-logic-tests/src/rearm_model.rs`), rewritten:
- **The handler:** two entries, each with its whole tail: entry count, summary, posted mask, read-back (the fix),
  mask count, leaf read, W1C, shadow OR. They run serialized (one CPU) and concurrent (two). The second entry needs
  INTCTL enabled.
- **The service:** the real `StormGate`, included from `hda_logic.rs`. Each pass loads the count, consumes as
  `playback_pass` does (swap the shadow, OR in the leaf, note an overrun), then asks the gate. A re-arm stores 0 into
  the shadow and posts the enable.
- **A FIFO error** is raised at any point, or never. *Corrected after relay 1031:* the first version of this model
  had no run without an error, and it couldn't select the stream before the error. The version at `2c24f3185` has
  both: runs with no error are terminal and counted, and the stream's BCIS can already be set at the start. It also
  no longer counts a FIFO error as progress.
- **Search:** memoized, so the full interleaving space is counted. These counts are not comparable with the
  reviewer's 3,141 and 197,712: their model had no status tail, no event and no gate. What agrees is the result in
  kind (no stuck path with the fix; stuck paths in both broken forms).

| Form | Terminal paths | Ending masked | Status lost | Status doubled |
|---|---|---|---|---|
| fix, serialized | 61,403,817 | 0 | 189,692 | 57,860,616 |
| fix, concurrent | 15,839,869,424,286 | 0 | 12,963,707,008 | 15,634,897,617,432 |
| off mode (entry count), concurrent | 481,453,948,091,008 | 223,961,334,636,845 | 540,564,873,243 | 473,761,676,647,899 |
| mask count without the read-back, concurrent | 93,123,313,054,864 | 20,212,645,222,704 | 173,937,346,211 | 91,005,426,936,554 |

**Falsification tests, each shown failing in its broken form:**
- **Remove the read-back:** `without_the_read_back_the_mask_can_land_after_the_enable` asserts stuck runs appear
  (20,212,645,222,704). The same assertion for the fix holds at 0.
- **Break the gate:**
  - with the real gate, three fruitless passes give Rearm, Rearm, Quarantine (a direct test of `StormGate`);
  - in the model's gate wrapper, the real gate never re-arms after the third, while a gate that re-arms on every
    delta does (`a_gate_that_always_re_arms_fails_the_gate_property`);
  - the model's runs never reach three fruitless passes: they have two interrupts, so at most two non-zero deltas.
    That is why the gate property is checked on the sequence and not on the model's runs.
- **B-28:**
  - `b28_lost_and_duplicate_status_are_reachable` passes today, on the off mode and the fix alike, and flips when
    B-28 lands;
  - `b28_known_failing_one_fifo_error_gives_exactly_one_overrun` and the reviewer's two replays
    (`b28_known_failing_each_replay_gives_exactly_one_overrun`, on the real atomics, bit constants and
    `abi_logic::Queue`) are `#[ignore]`d with the row's number. Run with `--ignored`, they fail. The non-ignored
    `b28_replays_show_today_s_counts` pins today's 0 and 2.

**Item 5, the cell:**
- **Hold:** the seam records `MASKS` at its entry, and the hold is bounded by a TSC deadline (`4e9` cycles; CP-80)
  instead of a spin count.
- **Service:** it records the count each re-arm consumed (test-only, beside `REARMS`).
- **Crediting:** a leg is credited only when this handler's own mask count is published (`MASKS` past its entry
  value), then a re-arm has consumed it (consumed > entry value) with INTCTL reading enabled. Every held leg must be
  credited (`rearmed == held`).
- **Falsification cell:** `audio_hda_rearm_race_late_mask` (feature `neo-test-audio-hda-rearm-race-late-mask`). The
  held handler waits three more passes after the hold is counted before masking, and records whether INTCTL read
  enabled in that window. It did in every leg (4 of 4). So a cell crediting on INTCTL alone, the old cell, would have
  credited each leg before its mask, and this cell credited each only after.

**Results (local QEMU, NEO_SMP=4, three runs each):**

| Cell | Result |
|---|---|
| `audio_hda_rearm_race` | 3/3 pass: `held=4 rearmed=4 left_masked=0 timeouts=0` |
| `audio_hda_rearm_race_off` (control) | 3/3 pass: `held=1 left_masked=1` (the race reproduced) |
| `audio_hda_rearm_race_late_mask` | 3/3 pass: `held=4 rearmed=4`, `early_window_enabled=4`; run 3 had `timeouts=2` (holds that saw no pass within the deadline), counted, reported and retried, not credited |
| codec_identity, storm, recovery, playback, bringup, bringup_capture, capture, revoke, no_iommu, dma_fault | pass |

**Kernel text, re-run at `c61e55ed6`** (release, `-Zlocation-detail=none`, base `4834bae87`; per function, addresses
and hashes masked). The new seam and the service's consumed-count record are test-only, so the product text is the
same as at `a96f0e50b`:
- off mode: 1138 and 1178 functions, 0 differ;
- fix: only `audio_hda_interrupt_body` (the read-back) differs under the mask, and the service's one counter load
  targets `MASKS` instead of `IRQS`.

## Relay 1031 (Jarvis): (d) fixed in this change, item 4 narrowed, item 6 corrected (2026-12-24)

**(d): the fix lost a status the base delivered. Fixed here.** The reviewer's schedule:
- one handler on CPU A, with the stream already selected by BCIS;
- three service passes on CPU B;
- one FIFO error.

The base delivers the error at the third pass. The fix, as reviewed, delivers none. Its re-arm comes one pass later,
after the handler has ORed the error into `IRQ_SDSTS`, and that re-arm's `IRQ_SDSTS.store(0)` erases it. So
"B-28 already exists on the base" did not cover this: the change made one interleaving worse.

Two corrections were tried, and the matched model decided between them:
- **Clear only the bits the pass consumed: still worse.** It is worse than the base in 2,313 one-handler schedules.
  It fixes the reviewer's loss, but loses the base's de-duplication: the base's earlier clear also drops a handler's
  late OR of a bit its pass had already counted from the hardware leaf, and the fix's later pass then counts it
  again.
- **Clear where the base cleared: no worse, and no better.** The shadow is cleared on a pass whose entry count moved
  and that the base's gate would re-arm on. A second `StormGate`, fed entry deltas, decides it (`entry_gate`). The fix
  moves only the INTCTL enable.

| Variant | Matched schedules, 1 handler | Worse than the base | Better | 2 handlers: worse / better |
|---|---|---|---|---|
| reviewed fix (store 0 at its own re-arm) | 411,840 | 4,401 | 9,301 | 1,154,519,398 / 2,307,401,229 |
| clear only consumed bits | 411,840 | 2,313 | 3,665 | 669,552,025 / 1,165,731,733 |
| **clear at the base's point (built)** | 411,840 | **0** | **0** | **0 / 0** (of 70,114,902,000) |

"Worse" means the base delivers the FIFO error exactly once and the variant doesn't. "Better" is the reverse.

**What this makes the change claim:** within the matched model, the fix's stream status delivery is the base's,
schedule for schedule. The mask race is closed, and status handoff is neither better nor worse than before.
Exactly-once delivery across CPUs is still backlog B-28.

**Tests** (`tools/audio-hda-logic-tests/src/rearm_model.rs`):
- `the_reviewed_fix_loses_a_status_the_base_delivered` (falsification: worse > 0);
- `clearing_only_consumed_bits_is_still_worse_somewhere`;
- `clearing_at_the_base_s_point_delivers_what_the_base_delivers` (worse = better = 0, one handler or two);
- `matched_replay::reviewer_schedule_base_one_reviewed_fix_zero_corrected_fix_one`: the reviewer's schedule on the
  real atomics, `StormGate` and `abi_logic::Queue`, giving base 1, reviewed fix 0, corrected fix 1.

**The matched model's limits.**
- INTCTL writes land at once, so it says nothing about posted-write ordering; that is the mask model's job.
- FIFOE is never progress, and the second handler may enter at any time after the first. That way every step exists
  in both variants and the schedules stay matched.
- It compares delivery counts only, not timing.

**Item 4: the mask model, narrowed to what it establishes.** The model at `2c24f3185` now has:
- runs with no FIFO error (counted as `quiet`);
- a BCIS summary cause;
- FIFOE not counted as progress;
- the shadow cleared at the base's point.

What it establishes is narrower than "every interleaving of the handler and service". It establishes:
- *mask liveness*: across every interleaving of two handler entries (serialized or concurrent), three service
  passes, posted INTCTL writes and at most one FIFO error, the fix never ends with a running controller masked. Both
  broken forms do;
- *B-28's reachability*: lost and doubled status are reachable in this abstraction.

It is not a one-to-one model of the driver:
- the W1C lands at once;
- there is no ring drain, answer or playback progress, so the gate's progress input is always false;
- there is no stop, quarantine path or EOI;
- it has at most two interrupts, so the gate's third fruitless pass is never reached in it. That property is checked
  on the pass sequence instead.

| Form | Terminal paths | No error | Ending masked |
|---|---|---|---|
| fix, serialized | 127,024,790 | 4,217,156 | 0 |
| fix, concurrent | 32,755,710,339,228 | 1,075,971,490,656 | 0 |
| off mode, concurrent | 997,489,076,292,390 | 34,581,180,110,374 | 464,035,585,204,408 |
| mask count without the read-back, concurrent | 192,980,074,398,744 | 6,733,448,289,016 | 41,886,939,064,496 |

**Item 6:** the CP-124 row of the pitfall table now says the off cell passes when it observes `left_masked`.

**Results at `2c24f3185`** (local QEMU, NEO_SMP=4):
- `audio_hda_rearm_race`: 3/3 pass, `held=4 rearmed=4 left_masked=0 timeouts=0`;
- `audio_hda_rearm_race_off`: 3/3 pass, `held=1 left_masked=1` (the race reproduced);
- `audio_hda_rearm_race_late_mask`: 3/3 pass, `held=4 rearmed=4 early_window_enabled=4`;
- codec_identity, storm, recovery, playback, bringup, bringup_capture, capture, revoke, no_iommu and dma_fault all
  pass;
- host: 141 pass, plus 2 ignored known-failing (B-28), which fail when run with `--ignored`.

**Kernel text at `2c24f3185`** (against `4834bae87`, the same method as before):
- off mode: 1138 and 1178 functions, 0 differ;
- the fix changes three functions in the audio-bringup-capture build:
  - `audio_hda_interrupt_body` (the read-back);
  - `hda::service_thread` (the `MASKS` load and the entry gate, with `service_pass` inlined into it);
  - `_kernel_start`, where the inlined bring-up initialises the controller's two new fields (`entry_seen`,
    `entry_gate`), with the register allocation that follows from that;
- the audio-hda build also differs in `<rflags::InternalBitFlags as Debug>::fmt`, but only in trailing `int3`
  alignment padding, not in code.

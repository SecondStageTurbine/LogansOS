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

**Updated for the single-gate design (relay 1041 item 4).** The gate reads the entry count, as the base's does;
only the INTCTL enable waits, until as many entries have completed (masked, or returned at `MMIO == 0`) as the
decision counted. The rows below say that; earlier wording about a gate reading the mask count is gone.

| CP | Its trap | This change | Discriminator |
|---|---|---|---|
| CP-72 (an edge-triggered line left asserted when the ISR returns) | An edge source that is still asserted at ISR exit never interrupts again. | **Not applicable as written.** HDA uses MSI, and the handler acknowledges every status bit it read. This race isn't the device's line; it's the driver re-enabling INTCTL before its own mask lands. The shared rule (re-check after the last acknowledgement, so no event is lost between acknowledgement and re-enable) is what the fix applies to the enable: the service writes it only once the completions published after each mask's read-back reach the entries its decision counted. | `audio_hda_rearm_race` and its off control (below). |
| CP-75 (a level-triggered line EOI'd or unmasked while the device still asserts it) | Unmask while still asserted gives a storm. | **Guarded, unchanged.** The service re-enables on any pass whose delta is non-zero, progress or not, until the third consecutive pass without progress quarantines (the gate allows two fruitless re-arms; corrected after relay 1024). The fix doesn't change the gate at all: it reads the same entry deltas through the same code; only the enable that follows a Rearm can come later. | `audio_hda_storm` (fruitless interrupts must still quarantine, pending bounded); host `storm_gate_quarantines_after_three_fruitless_passes`. |
| CP-76 (two writers interleaving on the I/O APIC's index/data pair) | An index/data register pair written from two contexts. | **Not applicable.** HDA's INTCTL is a direct 32-bit register, not an index/data pair; its enabling writers are serialised by the driver lock. Recorded because the ordering here is also between two writers (the handler's mask, the service's enable) of one register. | Review item. |
| CP-116 (a driver that starts its service thread from its boot probe) | Interrupts taken before the service exists. | **Unchanged.** The handler still masks on entry; before the service runs, the controller stays masked. With the fix, an interrupt taken before the service exists is counted in `IRQS` and publishes `MASKS` after its mask; the service's first pass sees the entry, decides Rearm, and writes the enable once that mask is counted (the same `rearms > 0` that `audio_hda_codec_identity` requires). | `audio_hda_codec_identity` (`rearms > 0`), `audio_hda_no_iommu`. |
| CP-122 (authority checked at lookup, used after the revoke returned; #231 @ `4834bae87`) | Publication after revoke. | **Not touched, and teardown checked.** The case relay 1007 names: the last handle closes while an interrupt is pending. Teardown runs `hw_stop` first, which removes the stream's bit from `intctl` under the driver lock. A later enable, deferred or not, writes the current `intctl` without that bit, so a pending enable can't restore a removed stream's interrupt. The fix changes only when the enable is written. | `audio_hda_playback` (revoke legs), `audio_hda_revoke`, `audio_hda_recovery`. |
| CP-123 (a serial print under a driver lock; `ea24e440d`) | A wait under the driver lock. | **Not applicable.** The fix adds one MMIO read in the handler (no lock) and no print anywhere. | `audio_hda_bringup_capture_churn` (START hold bound) stays armed. |
| CP-124 (a counter shared by an interrupt handler and thread context that brackets an MMIO write; `0b6a8b20e`) | Classifying a read by a thread-side counter can excuse a fault. | **Applies to the method, and avoided.** The fix doesn't classify: the deferred enable waits on a count the handler publishes after a non-posted read-back of its own mask (Release), loaded with Acquire. It is an aggregate count, not a record of which entries completed (relay 1041 item 2). It records this race as CP-124's product finding. The test-only window protocol there is independent, and is unchanged by this fix. | `audio_hda_rearm_race` (on) and `audio_hda_rearm_race_off` (must observe `left_masked`, and passes when it does: `control=race_reproduced`), plus the host mask and matched models. |
| Release/Acquire on a count (CP-9, store→load reordering) | A count read before the write it stands for. | **Guarded.** On x86 the `lock add` orders the earlier MMIO read and the mask write before the count is published, and the read-back makes the mask non-posted first. The Release/Acquire states the order for other architectures. | Review item; the host model. |

**Teardown rows (relay 1007).** Closing the last handle while an interrupt is pending removes that stream's bit
(`hw_stop`, from `teardown`), as above. If that interrupt's entry is counted after the pass that tore the stream
down, the next pass sees the entry delta, decides Rearm, and writes the enable once as many completions are counted as
that decision saw entries (an aggregate count), with
the current `intctl`, which lacks the bit. That is one harmless re-enable of the controller summary bit, bounded by
the storm gate.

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

> **Superseded by the relay-1036 build below.** The two-gate design described here diverged from the base (witnesses A
> and B), and its kernel-text list ("three functions", then "0") was measured with a script that hid field-offset
> shifts. Kept as the record of what was reviewed.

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

## Built for relay 1036: one gate, the base's decisions, only the enable deferred (2026-12-25)

This replaces the two-gate design built for relay 1031 (`2c24f3185`). The plan is
`Plans/PLAN-2026-12-25-ot126-hda-rearm-single-gate.md`. The PM approved it with conditions 1 to 5, which are answered
below.

**What changed in the product** (`kernel/src/drivers/audio/hda.rs`):
- `service_pass` (`:1327`) is the base's code again: the gate observes the `IRQS` delta and the same progress. On
  Rearm it clears `PENDING` and `IRQ_SDSTS` and counts `REARMS` (`:1360-1362`). On Quarantine it quarantines. The
  Controller fields `entry_seen` and `entry_gate` are gone.
- The one change is to the base's `w32(INTCTL, ctrl.intctl)` on Rearm, which is still written in the off mode
  (`:1372`). The fix instead records the entry count the decision consumed, `REARM_WANT = ctrl.seen_irqs` (`:1374`).
  `deferred_enable` (`:1392`) runs at the end of every pass. It writes the enable once
  `MASKS + UNMASKED` has reached `REARM_WANT` and the controller is Running, then disarms (since relay 1041 a flag,
  `REARM_ARMED`, with the wrapping-distance test `hda_logic::rearm_enable_due`).
- `UNMASKED` (`:143`) counts handler entries that returned at `MMIO == 0` without touching a register (`:1270`).
- The handler keeps the read-back and the Release publication of `MASKS` (`:1291-1295`).
- `bring_up` clears the pending enable before it sets Running (`:1242`; since relay 1041 it clears `REARM_ARMED`).
- Off mode (`audio-hda-rearm-on-entry`): the base, with no read-back, no `UNMASKED` and no deferral.

### Condition 1: liveness, every way `IRQS` is counted without `MASKS`
`IRQS` has one increment, the handler's first statement (`:1264`). After it, an entry takes one of these paths:
- **`MMIO == 0`** (before bring-up, or after `stop` clears `MMIO`): counted in `UNMASKED` (`:1270`) and returns.
  A deferred enable therefore never waits on it.
- **`MMIO != 0`:** the mask write (`:1283`), the read-back and `MASKS` (`:1293-1294`) are unconditional. The summary
  (`INTSTS`) is read first, but nothing depends on its value before the mask. A spurious entry, or a summary that
  selects nothing, still masks and counts.
- **The race cell's seam** (`debug_rearm_race_hold`, `neo-test-audio-hda-rearm-race` only) sits between the entry count
  and the mask. It is bounded by TSC and always falls through to the mask.
- **No other path skips the mask on this branch.** The codec-identity branch
  (`claude/ot126-codec-identity-deterministic`) adds a control, `neo-test-audio-hda-isr-unmasked`, that leaves out the
  mask and `MASKS` on purpose. When the two stacks are combined, that control's branch must count `UNMASKED`, or a
  deferred enable would wait for ever in that control kernel. I'll make that change when the stacks meet. It is a
  test kernel only; the product build has no such branch.
- **Wrap and the sentinel (corrected in relay 1041).** The first version said the `u64` counters can't wrap. That was
  an assertion, not a bound, and the reviewer gave two states where it mattered: `REARM_WANT = u64::MAX` collided
  with the "none" sentinel, and a plain `done >= want` accepted one entry early across the wrap. Both are now handled
  rather than argued: a separate armed flag (`REARM_ARMED`), and the wrapping-distance test
  `hda_logic::rearm_enable_due`, correct while the counts differ by less than 2^63. That is an assumption, not a
  derived bound (relay 1050 corrected my "at most the entries in flight": completed entries after the snapshot also
  count); reaching it would take 2^63 entries between a decision and its check. The two states are host tests.
- **Another pass is always coming.** The service thread naps one tick and runs a pass (`service_thread`, the
  `nap(SERVICE_TICKS)` loop). A deferred enable is retried every tick, with or without interrupts.
- **Counts can be reordered, so the claim is the eventual one.** The deferred enable waits for a *number* of
  completions, not for the particular entries its decision counted. An entry counted *after* the decision can
  publish `MASKS` before one counted in it. The sum then reaches `REARM_WANT`, and the enable is written while the
  earlier entry's mask is still on its way; that mask can land after the enable (relay 1041's witness, now a test). But that later entry moved
  `IRQS`, so the next pass sees a nonzero delta. A nonzero delta is never Idle (`StormGate::observe`), so the next
  decision is a new Rearm, which waits for both, or Quarantine. So the controller is re-armed after the last
  outstanding mask, given that handlers finish, the service is scheduled, and the counts stay within 2^63. The
  three-entry mask model below includes this ordering, and
  `a_later_mask_can_stand_in_for_an_earlier_one_and_the_next_pass_re_arms` replays the reviewer's exact state.

### Condition 2: stop and quarantine
- `stop` (`:1514`) and `quarantine` (`:764`) set the state under `CTRL`, and `deferred_enable` runs under `CTRL`
  (from `service_thread`). It returns unless the state is Running (`:1394`). So no deferred enable follows a stop or
  a quarantine.
- `service_pass` itself returns early when the state isn't Running, before the gate (`:1353`), just as the base does.
- A deferred enable that was pending at a stop is not written later. `bring_up` clears `REARM_ARMED` before Running
  (relay 1041; `REARM_WANT` keeps its stale value, which is inert while the flag is clear), so a stale want can't
  be carried into a new bring-up.
- The write uses the current `ctrl.intctl`, so a stream bit removed by `hw_stop` while the enable waits isn't
  re-enabled.

### Condition 3: a static, not a Controller field
`CTRL` (`:617`) holds at most one controller (`Option<Controller>`): `init` (`:933`) binds the first supported HDA
function and never looks at another. So one `REARM_WANT` and one `UNMASKED` are enough. A static keeps the Controller's layout as the base has it,
so no field offset moves (condition 5). The doc comment at `:134-142` says so.

### Condition 4: item (d), all of it, before any equality claim
All in `tools/audio-hda-logic-tests/src/rearm_model.rs`.

**The matched model.** The base, the two-gate design and the single-gate fix each run from the same supplied
handler and service steps:
- three handler entries, each with the status tail and a BCIS summary cause;
- an optional FIFO error;
- four service passes, so three fruitless passes and quarantine are reachable;
- the real `StormGate`.

It compares, on every terminal path:
- the delivered count;
- the gate's verdict sequence;
- the pass on which each side first quarantined (since relay 1041; before, only whether each side ended quarantined);
- every enable the fix writes: it must be justified (a base Rearm decided it, at or before that pass) and covered
  (each base enable has a fix enable at or after it, unless the fix stopped or quarantined first).

| Policy | Terminal paths | Unequal deliveries | Unequal verdicts | Unequal first-quarantine pass | Unjustified enable | Uncovered enable |
|---|---|---|---|---|---|---|
| **single gate, deferred enable (built)** | 1,651,976,645,102,784,000 | **0** | **0** | **0** | **0** | **0** |
| two gates (`2c24f3185`) | 1,651,976,645,102,784,000 | 234,178,452,859,619,940 | 1,635,370,153,838,307,600 | 318,748,517,585,859,480 | 1,215,870,747,563,008,320 | 1,313,486,015,304,960 |

Across those paths, the base itself loses the FIFO error on 55,357,784,807,870,947 paths and delivers it at least twice on 1,393,551,703,206,737,200. Those
counts are B-28, the same for every policy. They aren't zero, and the change doesn't claim they are.

**Tests:**
- `the_fix_decides_what_the_base_decides`: every comparison above is 0 for the built fix.
- `the_two_gate_fix_differs_from_the_base` (falsification): verdicts and enables differ for the two-gate design.
- **Witnesses A and B, permanent tests:**
  - `witness_a_base_quarantines_where_the_two_gate_fix_re_enables`;
  - `witness_b_base_stays_running_where_the_two_gate_fix_quarantines`;
  - `witness_a_delivery::base_one_two_gate_two_fix_one`. It runs on the real atomics, the real `StormGate` and the
    real `abi_logic::Queue`, and gives base 1, two-gate 2, single gate 1.
- `relay_1031_schedule_is_delivered_by_the_fix`: the earlier reviewer schedule (base 1) gives 1.
- `b28_lost_and_duplicate_status_are_reachable`, plus the known-failing B-28 tests, which are kept ignored. Run with
  `--ignored`, they fail as before.

**The mask model, extended to three entries with the single gate.** It has posted INTCTL writes, one stray early-return
entry, four passes, the real gate and quarantine.

| Form | Terminal paths | Ending with a Running controller masked |
|---|---|---|
| **fix (built)** | 102,585,655,833,641 | **0** |
| off mode (the enable at the base's decision) | 402,532,696,807,630 | 136,718,836,395,908 |
| deferral without the read-back | 16,925,361,252,207 | 2,967,774,297,357 |
| deferral without counting early returns | 37,953,928,927,996 | 28,695,235,969,535 |

In no form is an enable written after quarantine (`enabled_after_quarantine = 0`). Tests:
- `the_fix_never_leaves_a_running_controller_masked`;
- `todays_code_can_leave_the_controller_masked`;
- `without_the_read_back_the_mask_can_land_after_the_enable`;
- `without_counting_early_returns_the_deferral_can_hang`.

**What the claim is now, and its limits.**
- On a given sequence of handler steps and service passes, every gate decision and every status consume and clear
  is the base's. The model checks this schedule for schedule; it doesn't search for agreement.
- The only difference is when the INTCTL enable is written: at or after the base's, never earlier.
- The mask race is closed.
- Interrupt *arrival* differs: an interrupt the base would have taken during the deferral arrives later. "Equal to the
  base" is about decisions, not the interrupt sequence.
- The matched model writes INTCTL at once (posted ordering is the mask model's job), counts deliveries, not timing,
  and has no ring drain or playback progress.
- Exactly-once status delivery across CPUs is still B-28's.

### Condition 5: product kernel text, measured correctly
**The earlier lists were wrong.** Up to `2c24f3185` this note reported 3 differing functions, then 0. That figure came
from `fncmp.py`, which masked every hex immediate, field displacements included. A field-offset shift then looked
like no change. That is how the two-gate design's new `Controller` fields went unreported. The reviewer counted 8 and 9
functions at `2c24f3185`, and `fncmp2.py` reproduces those lists exactly (plan, section (e)). `fncmp2.py` keeps
displacements and immediates, and masks only RIP-relative and absolute addresses, symbol hashes and trailing `int3`
padding. Every figure below comes from it.

Release builds, `-Zlocation-detail=none`, `NEO_BUILD_ID=equality`, base `4834bae87` against head `11796bb1c`:

| Build | Functions | Off mode differs | Fix differs |
|---|---|---|---|
| default + `audio-hda` | 1138 | 0 | 3 |
| default + `audio-bringup-capture` | 1178 | 0 | 3 |

**The fix's three functions, the same three in both builds:**
- `audio_hda_interrupt_body`: the read-back, the Release `MASKS`, and `UNMASKED` on the early return;
- `hda::service_thread`, with `service_pass` and `deferred_enable` inlined: the deferred enable;
- `_kernel_start`, with `bring_up` inlined: one instruction, the `REARM_WANT = u64::MAX` store just before the state
  becomes Running (`movq $-1` before `movb $0x4`).

No other function differs: no `Controller` method, no `capture::discover`. The design adds no field, so no offset
moves.

**What "0 differ" means for the off mode.** Every function has the same instructions, the same name and the same size
(1152 and 1192 text symbols, all equal). The raw `.text` bytes are not identical, though. The linker orders the
functions differently (the order follows symbol hashes, which change with the source), so addresses shift. That is
why `.rodata` jump tables and `.rela.dyn` differ by address only. I checked this directly rather than leaving it to
the masking.

### Results at `11796bb1c` (local QEMU, NEO_SMP=4)
The commits after `11796bb1c` change only two code comments (the handler's and the race cell's) and these notes,
so the kernel text and the runs above stand for them. A host source check (`interrupt_handler_takes_no_lock_and_does_no_slow_work`
counts `for ` in the handler's text) caught my first wording of the handler comment; the comment was reworded, the
check is unchanged.

- `audio_hda_rearm_race`: 3/3 pass. The last run's line: `held=4 rearmed=4 left_masked=0 timeouts=0`, interrupt on CPU 1.
- `audio_hda_rearm_race_off`: 3/3 pass, `held=1 left_masked=1`: the race reproduced on the base's code.
- `audio_hda_rearm_race_late_mask`: 3/3 pass, `held=4 rearmed=4 early_window_enabled=4`.
- The race cell's crediting is unchanged in meaning. `DEBUG_REARM_CONSUMED` is now stored at the deferred write itself,
  with the `MASKS` value then (`:1407`), so a leg is credited only by an enable written after its handler's mask.
- Regression set, every other `audio_hda_*` scenario (28), one run each: 26 pass. Two failed, both explained below.
- Host: `audio-hda-logic-tests` 143 pass. The 2 ignored known-failing B-28 tests fail when run with `--ignored`, as
  before.

**The two failures, neither from this change:**
- **`audio_hda_capture_scrub_kill` is flaky, and it fails on the base too.** It failed 3/3 on the base `4834bae87`,
  and 3/6 on the head. It fails always the same way: after the process is killed, the capture slot is still open
  (`slot_not_torn_down`, 6 s in). This cell is from my own R3 rung. It passed 5/5 on 2026-12-07, before R3 was
  rebased onto `main`. A bisect was void: the commit it called good (`c0da01057`) later failed too. The revoke form
  of the same leg (`audio_hda_capture_scrub_revoke`) passed 4/4. The kill leg waits for process teardown, which this
  branch doesn't touch. The cell isn't on `main`. I've reported it to the PM as its own finding.
- **`audio_hda_bringup_capture_lose`: one `kernel_panic` in 19 runs at the head.** The failure was in the regression batch, with nothing else running. The other 18 runs
  passed: the batch's re-run, then 5, then 12. My batch script kept only the failure reason, so the panic message and
  serial log were lost. I can't attribute it, either to this change or away from it. The scenario's path through
  this change is the deferred enable, which panics nowhere (no `unwrap`, no index, no assertion). That is an argument,
  not evidence. Every later run keeps the serial log of any failure. If it recurs, the log goes into a separate report.

## Relay 1041 (Jarvis): four items fixed (2026-12-25)
The `file:line` references in the relay-1036 section above are at `42269a2ed`, the reviewed head.

The review is `Plans/RETURN-2026-12-25-hda-rearm-single-gate-jarvis.md` on `main`. It closed the base's decisions,
both witnesses, stop and quarantine, static ownership, the product text and the capture evidence. Four items were open.

1. **Counter boundaries: handled.** `REARM_ARMED` (an `AtomicBool`) replaces the `u64::MAX` sentinel, so every count
   is usable. `hda_logic::rearm_enable_due(want, done)` tests the wrapping distance. Tests:
   - `a_want_of_u64_max_is_an_ordinary_count` (boundary A);
   - `a_want_past_the_wrap_waits_for_the_wrapped_count` (boundary B);
   - `the_due_test_holds_across_the_whole_ring`.
   Each boundary test also asserts that the reviewed form gets it wrong. Both models now call the product's function.
2. **Per-entry ordering: the claim was false as worded, and the effect is harmless.** The enable counts completions,
   not which entries completed, so a later entry's mask can stand in for an earlier one. The earlier mask can then
   land after the enable. The later entry's count makes the next pass decide again, so the controller is re-armed
   after the last outstanding mask, or quarantines. The race stays closed in the eventual sense, which is the claim
   now, here and in the code comment.
   - The reviewer's exact state is a permanent test:
     `a_later_mask_can_stand_in_for_an_earlier_one_and_the_next_pass_re_arms`.
   - No per-entry gate is needed for this. A completed-prefix guarantee would need per-entry records; nothing here
     claims one.
3. **Quarantine metric: it compares the pass now.** `unequal_quarantine_pass` compares the pass on which each side
   first quarantined. Single gate: 0. Two gates: 318,748,517,585,859,480 (the final-boolean check had 304,140,020,967,006,000).
4. **Stale wording:** the consultation rows (CP-72, CP-75, CP-116, CP-122, CP-124), the teardown paragraph, and the
   handler's and `deferred_enable`'s comments now describe the single gate.

**Results at `a6bd00e9f`** (local QEMU, NEO_SMP=4, logs kept):
- `audio_hda_rearm_race` 3/3 (`held=4 rearmed=4 left_masked=0 timeouts=0`);
- `_off` 3/3 (`held=1 left_masked=1`);
- `_late_mask` 3/3;
- codec_identity, storm, recovery, playback and bringup_capture pass.

Host: 147 pass; the 2 B-28 known failures still fail with `--ignored`.

Kernel text against `4834bae87`, with `fncmp2.py`:
- off mode: 0 of 1138 and 0 of 1178 functions differ;
- the fix differs in the same 3 functions in both builds;
- in `_kernel_start`, the one added instruction is now `movb $0x0` (the armed flag cleared) in place of the earlier
  `movq $-1`, just before the Running store.

Also from the review: the `stage_period` assertion (B-31) is reachable with no re-arm change, through the lose
control's `debug_lose` and `period_done`'s admission of a fifth period. That is recorded in B-31, not here.

## Relay 1050 (Jarvis): the re-check (2026-12-25)
The review is `Plans/RETURN-2026-12-25-hda-rearm-single-gate-recheck-jarvis.md` on `main`. It closed the product
findings at the stated scope. It listed comments that still contradicted the design; they are fixed, comments and docs
only:
- the Rearm comment in `service_pass` now uses the aggregate-count, eventual wording;
- `seen_irqs`' field comment says `IRQS` in both modes;
- `rearm_enable_due`'s comment states the 2^63 limit as an assumption, not a bound derived from entries in flight;
- the note's teardown paragraph, its wrap line and its bring-up lines name the aggregate count and `REARM_ARMED`.

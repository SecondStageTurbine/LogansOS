<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-126 HDA re-arm: one gate, the base's decisions, only the enable deferred (plan for relay 1036)

**Status:** approved and built (`11796bb1c`); the results are in `Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md`, "Built for relay 1036". It answers the PM's five questions after relay 1036 (Jarvis), the fourth round on this
lane.

**Why the current shape keeps opening seams.** Each round moved a *decision* to a new input:
- the gate on the mask count;
- the shadow clear first on the fix's own re-arm, then on a second gate fed entry deltas.

Two gates fed different delta sequences agree only while neither reaches its limit. A gate resets on a zero delta, so
grouping passes differently changes its history. Every fix so far has been a search for schedules where the two
agree. The shape below doesn't search: it changes no decision at all.

## (a) The reviewer's three-interrupt schedules, reproduced
A temporary host replay (not committed) fed the real `StormGate` the reviewer's `(entry_delta, mask_delta)` sequences:

| Witness | Inputs per pass | Base gate | Built fix: mask gate | Built fix: entry gate |
|---|---|---|---|---|
| A | (1,0) (1,1) (1,1) (0,1) | Rearm, Rearm, **Quarantine**, Quarantine | Idle, Rearm, **Rearm**, Quarantine | Rearm, Rearm, Quarantine |
| B | (2,1) (1,1) (0,1) | Rearm, Rearm, **Idle** | Rearm, Rearm, **Quarantine** | Rearm, Rearm |

- **A:** the base quarantines on pass 3 and the fix re-enables. The entry gate's Quarantine only skips the shadow
  clear; it doesn't stop the enable. That is the reviewer's route to base 1, fix 2.
- **B:** the base stays running, and the fix quarantines.

The reviewer's delivery replay for A (base 1, fix 2) follows from A's pass 3: the base fails the stream and stops,
while the fix's next pass consumes the handler's late OR. The build step makes it a permanent test (see (d)).

## (b) Yes: a single-gate design where equivalence is structural
**The rule.** `service_pass` is the base's code, unchanged:
- the gate observes the entry-count delta (`IRQS`) and the same progress;
- on Rearm it clears `PENDING` and the shadow and counts `REARMS`;
- on Quarantine it quarantines.

One statement changes: the base's immediate `ctrl.regs.w32(INTCTL, ctrl.intctl)` on Rearm becomes a **deferred
enable**:
- On Rearm, record the entry count the decision consumed: `REARM_WANT = ctrl.seen_irqs`. It is a static atomic, not
  a `Controller` field, so the controller's layout doesn't change (see (e)).
- At the end of every pass, while the controller is Running and `REARM_WANT` is set: if `MASKS` (Acquire) has reached
  `REARM_WANT`, write `INTCTL = ctrl.intctl` and clear `REARM_WANT`. When every counted entry has already masked,
  this happens in the same pass as the base's write, at the same point.

The handler keeps the fix's mask, read-back and Release publication of `MASKS`. The off mode
(`audio-hda-rearm-on-entry`) is the base, bit for bit: no read-back, no deferral.

**What is equal to the base, by construction.** Given the same handler steps and service passes, the gate sees the
same inputs through the same code. So all of these are the base's, because no statement that computes them changed:
- every gate verdict, including quarantine;
- every shadow clear, every `PENDING` reset and every `REARMS` count;
- every status consume, and so every delivered overrun.

This needs no search. The proof is that the diff from the base touches only the INTCTL write and the handler's tail.
The model's job becomes checking that this is so, not finding where two gates happen to agree.

**What differs, and only this.** An INTCTL enable is written at or after the base's write, for the same decision,
never earlier, and with `ctrl.intctl`'s current value. Every enable the base writes, the fix writes too, unless the
controller stopped or quarantined first. In that case the base's write would itself have been followed by the stop or
quarantine mask.

**Why the mask race stays closed.** A deferred enable is written only after every entry counted by its decision has
masked: `MASKS ≥ REARM_WANT`, and each entry publishes `MASKS` only after its mask's non-posted read-back. Two cases:
- **An entry counted after that decision:** its mask may still land after the enable. But it moves `IRQS`, so a later
  pass sees a non-zero delta. The base gate then returns Rearm, which defers a new enable until that entry has masked,
  or Quarantine, which masks on purpose.
- **An entry that returns early (`MMIO == 0`):** it publishes no `MASKS`. That happens only after stop, when the
  controller isn't Running and no deferred write happens.

**Edge cases checked in the design:**
- quarantine or stop while an enable is deferred: the write requires Running, so it never happens;
- a stream bit removed by `hw_stop` while an enable is deferred: the write uses the current `ctrl.intctl`, without the
  removed bit;
- `hw_start`'s own enable, under the driver lock: unchanged;
- `REARM_WANT` only increases between clears, because it is written under `CTRL` by the service alone.

## (c) The claim
If (b) holds, the claim is:
- the fix changes only when the INTCTL enable is written (at or after the base's, never earlier);
- every gate decision and every status consume and clear is the base's;
- the mask race is closed.

The residual for B-28 is exactly the base's status handoff, unchanged, so B-28 owns all of it.

Interrupt *arrival* differs: an enable deferred until masks catch up means some interrupts the base would have taken
arrive later. So "equal to the base" is a statement about decisions on a given sequence of handler steps and passes.
It doesn't say both controllers produce the same interrupt sequence.

## (d) The matched model, extended before any "worse 0" claim
1. **The policy under test:** `Variant::DeferredEnable`, the single gate on entry deltas with shadow clears at its
   Rearm, plus the deferred enable.
2. **At least three interrupts.** Three handler entries, at most two in flight at once, as in the reviewer's
   witnesses. Then three entries all in flight, if the state space allows. Four or more service passes, so that three
   fruitless passes and quarantine are reachable.
3. **A stronger comparison**, replacing "worse/better":
   - delivered counts equal on every terminal path (`0` vs `2` counts as unequal);
   - the gate verdict sequences equal;
   - quarantine reached on the same pass;
   - the fix's INTCTL enables are the base's, each at or after the base's pass.
4. **Witnesses A and B as permanent tests:**
   - on the built two-gate fix (`2c24f3185`'s policy), they diverge: A gives base 1, fix 2, and B gives a quarantine
     where the base is idle. That is the falsification;
   - with the deferred enable, both are equal to the base.
5. **The mask-liveness model, extended to three entries** with the single gate. The fix must have 0 stuck paths. Two
   falsifications must have stuck paths: the enable written at the base's decision (that is the base), and the
   deferral without the handler's read-back.

## (e) The true list of product functions that differ
My comparison script masked every hex immediate, field offsets included, so it hid layout shifts. That is how the note
came to claim three functions. Re-run now at `2c24f3185` with a script that keeps field displacements and immediates
and masks only absolute addresses, RIP-relative displacements, branch targets, symbol hashes and trailing `int3`
padding (`fncmp2.py`). It reproduces the reviewer's list exactly:
- default+audio-hda, 8 functions:
  - `Controller::discover_route`, `::identify`, `::quarantine`, `::snapshot` and `::verb`, all through field offsets;
  - `_kernel_start` (new fields initialised, field offsets);
  - `audio_hda_interrupt_body` (the read-back);
  - `hda::service_thread` (the entry gate, the `MASKS` load);
- default+audio-bringup-capture, 9: the same, plus `hda::capture::discover` (field offsets).

The cause is the two new `Controller` fields, `entry_seen` and `entry_gate`, which shift every later field. The
design in (b) adds no `Controller` field (`REARM_WANT` is a static), and it removes `entry_seen` and `entry_gate`.
The expected list is then only:
- `audio_hda_interrupt_body`;
- `hda::service_thread`, with `service_pass` inlined.

The build step confirms that with `fncmp2.py`, and reports anything else that differs and why.

## If the PM approves: the build, in order
1. Product: revert the entry gate and its fields, restore the base's `service_pass`, and add the deferred enable. Keep
   the handler's read-back and Release publication.
2. The race cell's crediting: `DEBUG_REARM_CONSUMED` records the `MASKS` value at the actual (deferred) write, not at
   the decision.
3. Models: the matched model and the mask model as in (d), with witnesses A and B as tests.
4. Local QEMU: the race cell, its control and the late-mask cell, 3 runs each, plus the regression set.
5. Kernel text with `fncmp2.py`, then the close-gate, then the note rewritten to these claims.

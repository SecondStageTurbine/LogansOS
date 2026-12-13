<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-126: the codec-identity mask check, redesigned (one page, for one design review)

The PM accepted the redesign on 2026-12-13 (relay 1008, Atlas round 3: items 2–5 open). Three rounds patched a
check that judged the handler by watching a live interrupt alongside live writers. Each round closed one
interleaving and the next review found another. This note replaces that check. Nothing is built yet.

## What is checked, and from where
In `audio_hda_codec_identity`, after the existing verbs and before the clean stop, the cell runs on the boot CPU (the
harness's `main` thread):
1. **Pause the service.** Set the existing `DEBUG_PAUSE` seam (today in the revoke cell; it moves to `neo-test`), and
   wait until the service reports `DEBUG_PAUSED`. The service is then parked between passes, holding nothing.
2. **Take `CTRL` on CPU 0.** It is an `IrqSafeMutex`, so interrupts are off on this CPU from here to step 7. The cell
   checks that `current_cpu_id() == 0` under the lock, and that the controller's MSI address register reads back the
   BSP's address with MSI Enable set. Otherwise it fails (`reason=audio_hda_check_not_on_msi_cpu`).
3. **Write `INTCTL = intctl_enabled`** and read it back: it must equal `intctl_enabled`, which shows the register
   takes the value.
4. **Call `handle_interrupt()` directly**, the same function the IDT stub calls. On this path the stub's EOI is not
   sent, because no interrupt was delivered.
5. **Read INTCTL back.** It must be 0 (`reason=audio_hda_handler_left_intctl` otherwise).
6. **Restore** `INTCTL = intctl_enabled` (the service would re-arm it anyway on the counts the direct call added).
7. **Drop `CTRL`**, clear the pause, and require one service pass afterwards, with `rearms` advancing.

The direct call bumps `IRQS` and `MASKS` once each. The cell reads both before step 4 and requires exactly +1 after.

## Why nothing can interleave
Between steps 3 and 5 only three things can change INTCTL: a write from this CPU, a write from another CPU, or the
controller itself. Each one, and why it can't happen:
- **The real handler on this CPU.** It only runs when an interrupt is delivered, and interrupts are off here.
  A message that arrives meanwhile waits in the local APIC and runs after step 7, when the result is already read.
- **The real handler on another CPU.** The controller's MSI targets the BSP, and step 2 reads the address back to
  make sure (the re-arm cell's retarget is a different scenario and kernel). No other vector calls `handle_interrupt`.
  `debug_simulate_isr_pass` exists only in the storm kernel and is called only by that cell.
- **The service's re-arm** (`service_pass`): it runs under `CTRL`, which this CPU holds, and the service is paused
  besides.
- **Every other INTCTL writer** runs under `CTRL`: `hw_start` (stream start), `stop_engines` (stop and quarantine),
  `dma_fault::poke`, and `logic::quiesce` when called from quarantine. `bring_up`'s write happens before the
  controller is published to `CTRL`, so it is already over. All of them wait for this CPU.
- **Other kernel code on this CPU**: an NMI handler (it doesn't touch the HDA), or a fault in the cell (that
  panics the run). Neither writes INTCTL.
- **The controller.** INTCTL is a software-written enable register, not a status register: the controller changes it
  only on a controller reset (CRST), and only the driver triggers one, under `CTRL`.

**On real hardware, SMM firmware** could in principle write any register. This check runs only in QEMU, which has
none that touches the HDA; on silicon it is not claimed.

So the read in step 5 is what the handler wrote. No overlap needs to be classified, and no timeout or interleaving
model is needed.

## What the control proves
`audio_hda_isr_unmasked` builds a handler that skips its INTCTL mask write (it already exists; the feature stays).
The same steps must read back nonzero in step 5, and the control passes only on that. That shows three things:
- step 5's 0 comes from the handler's mask write and from nothing else in steps 3–5;
- the check can fail;
- step 3's read-back shows the enable took, so a 0 isn't just a register that never held the enable.

## What real-interrupt evidence remains
These are claims that need no attribution to a verb, all from the existing counters:
- **a real message arrived:** `irqs > 0` before the direct call, with the controller in MSI mode;
- **a real entry executed the mask write:** `masks > 0` before the direct call. `MASKS` increments only after the
  write, on a path with no early return between them;
- **the service re-armed afterwards:** `rearms > 0` before the direct call.

Real delivery shows the handler runs; the direct call shows what it does to INTCTL.

**Given up:** there is no claim that each specific verb's own interrupt was masked. An MSI carries no identity, so
that claim was never provable by observation, and the window protocol and witness ring that chased it are what kept
producing new interleavings.

## What is removed (all test-only; the product handler is today's)
- the window protocol: `ISR_WINDOW`, `INTCTL_ENABLES`, the `intctl_enable!` macro, `isr_window_open` and
  `isr_window_close`, their budget and timeout counters;
- the witness ring (`ISR_WITNESS`, `isr_witness`) and `debug_read_vendor_slot`;
- the after-stop re-read of the counts;
- `tools/audio-hda-logic-tests/src/window_model.rs`, and the host source test of the window protocol;
- the cell's per-verb loop looking for a masked reading.

It keeps the 4 real verbs and their vendor-word checks.

The non-test kernel text is unchanged against the base: the same per-function comparison as the re-arm fix, for
default+audio-hda and default+audio-bringup-capture.

## What CP-124 now says
CP-124 keeps the trap and the general rule. Classifying a handler's read by a thread-side counter can excuse the fault
under test; detecting an overlap never shows a read is fine.

Its guard and discriminator change from the window protocol to **"take the check out of concurrency"**: judge the
handler's register effect from a point where nothing else can run or write: interrupts off on the target CPU, the
driver lock held and the service paused. The control is a handler with the effect removed.

The entry records that the protocol was built and then retired after three review rounds, and why. Each guard
against an interleaving made new ones, and a single-threaded check had none. The "how to find others" text stays.
Its "Also found" line now points at the re-arm fix (`claude/ot126-hda-rearm-race`), which also found that today's
CPU placement keeps that race latent.

## Order and cost
- **Build:** after this note's one design review. The cid branch keeps its history; one commit removes the protocol
  and adds the check.
- **Cells:** `audio_hda_codec_identity`, `audio_hda_isr_unmasked`, plus the regression set (storm, recovery,
  playback, bringup, bringup_capture, capture, revoke, no_iommu, dma_fault).
- **Proof:** the kernel-text proof, and the close-gate.
- **Code:** the cell's check adds about 40 lines; the removal takes out about 700 (the protocol, the model and its
  tests).

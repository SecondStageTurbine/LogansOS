<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-126: the codec-identity mask check, redesigned (one page, for one design review)

The PM accepted the redesign on 2026-12-13 (relay 1008, Atlas round 3: items 2–5 open). Three rounds patched a
check that judged the handler by watching a live interrupt alongside live writers. Each round closed one
interleaving and the next review found another. This note replaces that check. Nothing is built yet.

**Revised 2026-12-24 for relay 1023 (Chad):**
- item 2: the interrupt-off interval now has a stated bound and a full account of its effects;
- item 3: the normal and control builds now have separate counter rules;
- item 1: the loss of response attribution is now said in plain words.

**What this check does not do: it does not attribute any interrupt to any response.** It never says which verb's
response caused which interrupt, or that a particular verb's interrupt was masked. The four real verbs may complete
by polling alone, and nothing here shows that any one of them raised an interrupt.

## What is checked, and from where
In `audio_hda_codec_identity`, after the existing verbs and before the clean stop, the cell runs on the boot CPU (the
harness's `main` thread):
1. **Pause the service, with interrupts on.** Set the existing `DEBUG_PAUSE` seam (today in the revoke cell; it
   moves to `neo-test`). Then wait, yielding with IF=1, until the service reports `DEBUG_PAUSED`. The wait is
   bounded by the harness's usual `audio_hda_wait` budget (400,000 yields), and running out fails the cell
   (`reason=audio_hda_pause_not_acknowledged`). The service is then parked between passes, holding nothing.
2. **Take `CTRL` on CPU 0, without spinning with interrupts off.** The cell takes the lock with
   `IrqSafeMutex::try_lock` in a loop, at most 1,000 attempts, yielding with IF=1 between them.
   - A failed `try_lock` restores the caller's IF before it returns (`kernel/src/sync/irqsafe_mutex.rs:56-77`). So
     interrupts are off only during a single attempt, never across a wait.
   - Running out of attempts fails the cell (`reason=audio_hda_ctrl_busy`).
   - `lock()` is not used here: it disables interrupts before it waits, and its wait has no bound (relay 1023 item 2).

   Under the lock the cell checks that `current_cpu_id() == 0`, and that the controller's MSI address register reads
   back the BSP's address with MSI Enable set. Otherwise it fails (`reason=audio_hda_check_not_on_msi_cpu`).
3. **Write `INTCTL = intctl_enabled`** and read it back: it must equal `intctl_enabled`, which shows the register
   takes the value.
4. **Read `IRQS` and `MASKS`, then call `handle_interrupt()` directly**, the same function the IDT stub calls. On
   this path the stub's EOI is not sent, because no interrupt was delivered.
5. **Read INTCTL back, and read the two counters again.** The verdict is computed now, under the lock. Nothing is
   printed until step 7.
6. **Restore** `INTCTL = intctl_enabled` (the service would re-arm it anyway on the counts the direct call added).
7. **Drop `CTRL`.** Interrupts come back on here. Then print, clear the pause, and require one service pass afterwards,
   with `rearms` advancing. That wait runs with IF=1 and is bounded the same way as step 1's
   (`reason=audio_hda_no_service_pass_after_check`).

**The verdict, by build:**

| | normal (`audio_hda_codec_identity`) | control (`audio_hda_isr_unmasked`) |
|---|---|---|
| before the direct call | `irqs > 0`, `masks > 0`, `rearms > 0` | `irqs > 0` only. The control's handler skips both the mask write and `MASKS`, so `masks` stays 0; its re-arm count is not required (`test_harness.rs:32519-32523` today) |
| counter change across step 4 | `IRQS` +1, `MASKS` +1 | `IRQS` +1, `MASKS` +0 |
| step 5's INTCTL | 0 | `intctl_enabled`: the injected fault is caught, and the control passes |
| any other result | fails, naming what differed | fails: the check didn't catch the fault |

## The interrupt-off interval: its bound and its effects
**What it covers.** Interrupts are off on CPU 0 from the successful `try_lock` in step 2 to the drop in step 7, and
for the length of each failed attempt. The work between them is fixed: no loops wait on anything, nothing is printed
and nothing is allocated. It is at most:
- step 2's checks: one CPU-id read and two PCI config reads (the MSI address and control);
- step 3: one INTCTL write and one read;
- step 4: the counter loads, then the handler body:
  - one INTSTS read and one INTCTL mask write;
  - at most 30 stream status read/write pairs (the stream plan clamps at 30, `hda_logic.rs:1189-1198`);
  - one RIRB status read/write pair;
  - a fixed handful of atomics;
- step 5: one INTCTL read and two counter loads;
- step 6: one INTCTL write.

That is about 70 MMIO or config accesses in all. In QEMU each is one trap to the device model. This bounds the
*work*, not a host wall-clock time: a vCPU can be descheduled by the host at any point, and nothing in the guest can
rule that out.

**Its effects on this CPU:**
- the timer tick, device interrupts and maskable IPIs (reschedule, TLB shootdown) wait until step 7;
- an HDA message that arrives meanwhile waits in the local APIC and runs after step 7;
- several pending interrupts on one vector coalesce into one delivery:
  - the HDA handler reads status, not a count of messages, so it loses nothing;
  - timer ticks that fall while interrupts are off fold together, so several tick counts can be lost, not one
    (relay 1028). Tick-sleep deadlines run late by about the interval's length. The work bound gives no number for
    the ticks lost;
- an NMI can still run; its handler doesn't touch the HDA.

**Its effects on other CPUs.** Their own interrupts stay enabled, but two things on them can wait for CPU 0:
- **a thread that wants `CTRL`**: a syscall into the audio driver, or `report()`. With `lock()` it waits with its
  own interrupts off, for up to the bound above;
- **a CPU that sends CPU 0 a shootdown or other IPI and waits for the acknowledgement**: it waits until step 7.

Neither wait can last longer than the interval itself, because CPU 0 waits on nothing while it holds the lock.

**The waits are outside it.** The pause acknowledgement (step 1), the lock attempts (step 2) and the service pass
afterwards (step 7) all run with IF=1, each with its own bound and its own failure reason.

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
`audio_hda_isr_unmasked` builds a handler that skips its INTCTL mask write and its `MASKS` increment (it already
exists; the feature stays). It runs the same steps under the control column of the verdict table: no real-mask or
re-arm evidence is required before the call, `MASKS` must not move, and step 5 must read back `intctl_enabled`. The
control passes only on that. That shows three things:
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

**Given up, in plain words: response attribution.** The check makes no claim that any verb's response raised an
interrupt, or that the interrupt it raised was masked. It doesn't tie any interrupt to any response.
- What it shows is narrower: real interrupts happened and executed the mask write, and the handler's code, run once in
  isolation, leaves INTCTL at 0.
- An MSI carries no identity, so attribution was never provable by observation. The window protocol and witness ring
  that chased it are what kept producing new interleavings (relay 1023 item 1: it passes because this is given up, not
  solved).
- These counters can't show that every real interrupt masked: an intermittent fault that only real entries hit, the
  IDT stub and EOI path, or behaviour on real hardware or under SMM.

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

## Built (2026-12-24, after relay 1028)
Built as designed, on `claude/ot126-codec-identity-deterministic`.

**Product:**
- the handler's mask and its `MASKS` count sit in one block, skipped only by the control feature
  `neo-test-audio-hda-isr-unmasked`;
- the pause seam (`debug_pause_service`) moves from the revoke cell's feature to `neo-test`;
- `hda::debug_isolated_mask_check` (test-only) runs steps 2-6: a bounded `try_lock` (1,000 attempts, yielding with
  IF=1), the CPU and MSI-routing checks (`pci::msi_address_readback`, test-only), the enable and its read-back, the
  direct call, the read and the restore. It returns its readings, and the harness prints them after the lock is
  dropped.

**Harness:** the shared helper `audio_hda_transport_irq_and_stop` keeps the four real verbs and their vendor-word
checks, then runs the per-build verdict and the bounded waits, pause and post-check pass, from the table above. The
no-IOMMU, IOMMU-not-driven and AMD-IOMMU cells share the helper, so they run the check too.

**Removed:**
- the window protocol, its counters and the `intctl_enable!` macro;
- the witness ring and `debug_read_vendor_slot`;
- the after-stop re-read and the per-verb masked-reading loop;
- `window_model.rs` and its source test.

CP-124 is updated to match.

**Results (local QEMU, NEO_SMP=4):**

| Cell | Result |
|---|---|
| `audio_hda_codec_identity` | 3/3 pass: `took=0xc0000000 after=0x0 irqs_delta=1 masks_delta=1` |
| `audio_hda_isr_unmasked` (control) | 3/3 pass, caught: `took=0xc0000000 after=0xc0000000 irqs_delta=1 masks_delta=0` |
| no_iommu, no_vtd, amd_iommu, admit_fail, storm, recovery, playback, bringup, bringup_capture, capture, revoke, dma_fault | pass |

**Kernel text at `3a626d0df`**, against base `4834bae87`: release, `-Zlocation-detail=none`, compared per function with
addresses and hashes masked. default+audio-hda has 1138 functions and default+audio-bringup-capture has 1178. **0
differ** in either. The product handler is the base's.

**Re-measured at `ded8a47f7` (2026-12-25).** The figure above came from `fncmp.py`, which masked every hex
immediate, field offsets included. On the re-arm branch, that hid real layout shifts. So I re-ran this branch's
kernel text with `fncmp2.py`, which keeps displacements and immediates and masks only addresses, symbol hashes and
`int3` padding. Base `4834bae87` against head `ded8a47f7`, the same two builds:
- **0 functions differ in either build.**
- Every text symbol has the same name and size: 1152 and 1192 of them.
- **`.text` is byte-identical** in both builds, so this result doesn't rest on the masking at all.

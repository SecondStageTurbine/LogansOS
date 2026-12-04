<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 451-453: reviews of Seat K's Lenovo first-boot fixes (OT-123 Phase 2) (2026-12-04)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

**Background for all three:** `docs/THINK-2026-12-04-lenovo-80e3-bringup.md` on `main`. §1 is the hardware, §2 the
Intel-assumption audit, §3 the trap bank, §5 the fix list these PRs implement. The target is a Lenovo 80E3 (AMD
A8-6410), our first AMD machine. It has no serial port, so what the progress console prints is the diagnostic.

Each review has one common item: **the prior-art section the build needed is present in the PR body, and its claims
hold** (traps and discriminators for a driver; licenses and dates for anything borrowed). A missing section fails
that item.

## Section 451: Depak, a bundle of four small PRs

**MODEL** DeepSeek. These are contained changes: boot-time identity lines and feature guards, with no SMP core and
no new syscall. Answer per PR.

### #140, `25346507`: `cpu:` and `fb:` identity lines on the progress console (fix 2(a) and 5)
- [ ] `kernel/src/drivers/fb/identity_logic.rs`: the `cpu:` line's vendor, family, model and stepping are decoded
  correctly from CPUID leaf 1, including the extended family and model rules. Those rules differ for AMD (extended
  family is added only when the base family is 0xF) and Intel.
  - Check it against the A8-6410's raw value in the THINK's §1.6 (family 16h, model 30h).
- [ ] The `fb:` line prints width, height, pitch, bpp and the colour masks **before** any assertion on bpp, so a
  mode we don't handle is named on screen rather than a silent stop.
- [ ] The host KATs (`tools/boot-identity-logic-tests`) pin at least one Intel and one AMD decode by hand-computed
  values, not by calling the code under test.
- [ ] Nothing here changes behaviour on a machine that already boots: it only prints.

### #141, `c1100737`: name every storage controller we don't drive (fix 2(d))
- [ ] `kernel/src/drivers/pci.rs`: every mass-storage-class PCI function is logged with its vendor, device,
  subclass and programming interface, including IDE mode (`1022:7800`), with the hint to set AHCI in firmware setup.
- [ ] It only reads PCI configuration space: it writes nothing, enables no bus mastering, and claims no device.
- [ ] A machine with no unhandled controller prints nothing new.

### #144, `9a1b78ea`: guard the CPUID leaf-7 and 0x8000_0008 reads by their max leaf (fix 2(e))
- [ ] Each of the three call sites checks the maximum basic or extended leaf before reading. On a CPU whose maximum
  is lower, the code takes the safe default; say what that default is at each site.
- [ ] On a CPU that has the leaves, behaviour is unchanged. `kernel/src/ai/ops/qk_matmul.rs` still selects AVX2
  only when leaf 7 reports it **and** the OS has enabled the AVX state.

### #145, `3af26704`: name the USB host controllers we don't drive (fix 5)
- [ ] `kernel/src/drivers/usb/xhci_silicon.rs`: EHCI, OHCI and UHCI controllers found on PCI are listed in
  `usb-summary` as present but not driven, by programming interface.
- [ ] It only reads configuration space, and changes nothing for the xHCI controllers we do drive.

**RETURN:** `Plans/RETURN-2026-12-04-ot123-bundle-depak.md` on `codex/ot123-bundle-depak`.

## Section 452: Chad, #142, HPET read and written 32 bits at a time (fix 2(b))

**MODEL** GPT-6.1-Sol, **EFFORT** high.
Why: it reworks the reference clock's access to a timer, which is timer core.

- **Head:** `eab2bb36` on `claude/ot123-hpet32`.

**Items:**
- [ ] **The 64-bit counter read** (`kernel/src/acpi/timers_logic.rs`, `kernel/src/arch/x86_64/refclock.rs`): two
  32-bit reads with a high/low/high check, retried when the high half changes. It can't return a torn value.
  - Give the interleaving the check defends against.
  - Say what bounds the retries.
- [ ] **A 32-bit-only HPET** (the capability bit says the counter is 32 bits wide): wraparound is handled, and
  calibration over the measured interval can't be wrong by a wrap.
- [ ] **Register access widths:** capabilities, configuration and the counter are each accessed with 32-bit reads
  and writes only, at the right offsets. A write to the configuration register preserves the bits it doesn't own.
- [ ] **Callers:** every caller of the reference clock gets the same values as before on a machine where 64-bit
  access worked. No caller runs in an interrupt handler in a way the retry loop could stall.
- [ ] **The host KATs** (`tools/acpi-timer-logic-tests`) pin the torn-read case and the 32-bit wrap by hand-laid
  sequences.
- [ ] **Pitfall bank:** `docs/concurrency-pitfalls.md`: which CP rows this touches (timer reads from more than one
  CPU, calibration), and whether the PR states them.

**RETURN:** `Plans/RETURN-2026-12-04-pr142-hpet32-review-chad.md` on `codex/pr142-hpet32-review-chad`.

## Section 453: Janus, #143, the i8042 AUX port as a standard PS/2 mouse (fix 2(c))

**MODEL** GPT-6-Luna, **EFFORT** high.
Why: it is one contained driver, with no SMP core and no new syscall.

- **Head:** `c0d74da0` on `claude/ot123-ps2-mouse`. (One QEMU shard of its run was still in progress when this was
  written. Review the code; the PM checks the run.)

**Items:**
- [ ] **AUX enable ordering:** the controller's command-byte changes, enabling the AUX port, and the device's reset
  and enable-reporting are in an order that can't lose the keyboard. A failure at any step leaves the keyboard
  working, and the AUX port disabled.
- [ ] **Byte routing:** a byte from the AUX port can never be parsed as a keyboard scancode, and the reverse. Give
  the status-register bit used, and the `file:line`.
- [ ] **Packet parsing** (`i8042_logic.rs`): the 3-byte packet's sync bit, sign and overflow bits are handled.
  - A desynchronized stream resynchronizes.
  - A packet with the overflow bits set can't produce a huge jump.
- [ ] **Interrupt path (I-14):** the IRQ 12 handler takes no AI-governance lock, does bounded work, and can't storm.
  The driver has no DMA; say so with the evidence.
- [ ] **Trap-mining:** the PR body's trap bank covers touchpads in PS/2 fallback mode (Synaptics, Elantech), with
  a discriminator for each trap.
- [ ] **The scenario and KATs:** the QEMU scenario can fail (a mouse that never reports fails it), and the feature
  off leaves the keyboard driver bit-for-bit as it was.
- [ ] **Nothing weakened.**

**RETURN:** `Plans/RETURN-2026-12-04-pr143-ps2-mouse-review-janus.md` on `codex/pr143-ps2-mouse-review-janus`.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — Seat K: first-try boot on the Lenovo 80E3 (AMD A8-6410), OT-123

**J.c. (2026-12-04):** *"Give me one dedicated seat to make sure we can boot up as well as possible on it first try.
Gather all the knowledge and prior art we can from the web and let's get working on it."*

Seat K is that seat. It has one lane: get LogansOS to boot on this laptop on the first run, and make every way it can
still fail diagnosable from that run. The machine arrives in a few days. Everything up to the first run is done before
it arrives.

## The machine
- **Lenovo machine type 80E3.** Verify the marketing name from public sources; it is believed to be a G50-45.
- **CPU:** AMD A8-6410 APU. Believed Beema (Puma cores, family 16h, model 30h–3Fh). It has 4 cores.
- **GPU:** Radeon R5, GCN. **RAM:** 6 GB.
- **What we already know about our gaps:**
  - **RDRAND.** It may be missing, or present but unreliable on family 16h; this is **OT-122**. Today the kernel would
    take #UD at the first `rdrand` (`kernel/src/rng/entropy.rs:53-72`) and could not seed its DRBG.
  - **No Radeon driver.** We only need the firmware (GOP) framebuffer. A driver is a separate, research-only thread
    and not this lane.
  - **The kernel has no CPU-vendor check anywhere.** `grep -rn "AuthenticAMD\|GenuineIntel" kernel/src` finds nothing,
    and every bare-metal target so far has been Intel. Any Intel-only assumption is a first-boot risk.
- **No serial port.** Evidence is photos of the screen and the fb progress console (below).

## J.c.'s decision on the seed (2026-12-04)
OT-122 said a jitter-only fallback is a D6 design decision for J.c. He has now said we build what this machine needs.
So a seed path for CPUs without usable RDRAND is **in scope**, under these conditions:
- it is designed in a THINK first;
- it carries the prior-art survey (licenses and last-commit dates);
- Muse (Gwen) does the security review before merge, since this is security code written by a Claude seat.

What stays the same: when no approved entropy source is available, the kernel still fails closed with a clear message.
It never runs on an unseeded DRBG.

## Read first (`git fetch origin && git show origin/main:<path>`)
- `CLAUDE.md`: the process rules. Read the bare-metal, driver trap-mining, concurrency pitfall-bank, prior-art survey
  and byte-oracle sections closely.
- `docs/OPEN-THREADS.md`: the rows for OT-122 and OT-123.
- `docs/runbook-baremetal-zenbook-s14.md`: the shape your runbook copies (photo evidence, the progress console,
  boot-select).
- `kernel/src/rng/entropy.rs`, `kernel/src/rng/drbg.rs`, `kernel/src/rng/mod.rs`.
- `kernel/src/arch/x86_64/` (APIC, x2APIC, SMP, LAPIC timer, TSC calibration), `kernel/src/drivers/iommu/`
  (VT-d only), `kernel/src/drivers/block/ahci.rs`, `kernel/src/drivers/usb/xhci*.rs`, `kernel/src/drivers/ps2/`.
- `docs/concurrency-pitfalls.md`: needed if any fix touches SMP, timers or interrupts.

## Phase 1: the knowledge pack (a THINK, before any code)
Write `docs/THINK-2026-12-04-lenovo-80e3-bringup.md`. It has four parts.

**1. The hardware inventory, from public sources.**
- Sources to use:
  - public Linux hardware probes for 80E3 machines (`dmesg`, `lspci -nn`, `lsusb`, ACPI table lists);
  - raw CPUID dumps for the A8-6410 (for example InstLatx64);
  - AMD's BIOS and Kernel Developer's Guide for family 16h models 30h–3Fh;
  - the Linux and BSD driver source for each device (read for principle only; GPL code is never copied).
- **What the inventory must settle:**
  - every PCI device with its vendor and device ID: the SATA controller and its mode, every USB controller (xHCI and
    any EHCI/OHCI), Ethernet, Wi-Fi, HD audio, SD reader, the IOMMU if there is one;
  - **which physical USB ports are on xHCI and which are on EHCI/OHCI.** We have no EHCI driver yet, so today a boot
    stick or USB adapter in an EHCI-only port is invisible to us. J.c. (2026-12-04): we build for it (Phase 2);
  - whether the keyboard and touchpad are PS/2 through the EC, or I2C-HID;
  - the screen resolution and whether GOP offers it;
  - **the exact CPUID feature set.** At least: RDRAND, RDSEED, x2APIC, PCID, INVPCID, SMEP, SMAP, XSAVE and its
    sub-leaves, AVX, AVX2, BMI1/2, invariant TSC, and MWAIT;
  - which firmware keys open the boot menu and setup (the Novo button), the Secure Boot and CSM settings, and whether
    the firmware boots from USB on every port.
- **The rule for exact data.** CPUID words, PCI IDs and register offsets come from raw files fetched with `curl` or
  `git`, never through a summarizing web fetch (the byte-oracle rule).
- **What may not be pushed.** This repo is public. Do not commit a full ACPI table dump or a real-machine inventory
  file from a probe site. Cite the source URL and copy only the specific values we act on.

**2. The Intel-assumption audit of our kernel.** Go through the boot path in order: firmware handoff, GDT/IDT,
paging, CPUID use, MSRs, APIC and x2APIC, TSC and LAPIC timer calibration, SMP AP startup, the IOMMU, the RNG, the
framebuffer, PS/2, AHCI, xHCI. For each step, give:
- what it assumes;
- whether it holds on this CPU, with a `file:line` for the code;
- the evidence from part 1.

Areas known to need checking:
- MSRs that exist only on Intel, or that #GP on AMD when read or written;
- CPUID leaves read without checking the maximum leaf (for example TSC frequency from leaf 15h, which AMD doesn't
  have);
- code that requires x2APIC;
- PCID/INVPCID used without a feature check;
- the IOMMU: we have VT-d only. With no DMAR table, do we refuse to boot or run degraded? The answer has to fit
  I-14(c);
- XSAVE area sizes;
- the `memchr` AVX/XSAVE check, and any other AVX2 use in userland;
- HPET and PIT availability for calibration.

**3. The first-boot trap bank.** List every way the first run can still fail, seeded from prior art (Linux and BSD
quirks for this chipset and laptop, OSDev, forums), not just from first principles. For each trap, say:
- what the photo or progress console shows;
- how that maps to a cause;
- any capture we must add **now** so the failing run still identifies the cause.

The pre-seeded traps include:
- RDRAND (#UD, or all-ones);
- the boot stick or USB adapter in an EHCI-only port;
- Secure Boot on;
- a GOP mode we don't handle;
- an AMD-only MSR #GP;
- a TSC calibration that hangs or comes out wrong;
- AP startup on AMD;
- the AHCI controller in IDE mode;
- an EC-routed PS/2 keyboard that needs a quirk.

**4. The prior-art survey table** (`CLAUDE.md`, "Unfamiliar features"). For the jitter-entropy seed path and for
anything else we may borrow, give one row per candidate with:
- the license;
- the last commit date and SHA;
- whether it fits our kernel;
- what we would take.

`jitterentropy-library` (dual BSD/GPL; use the BSD side) is the obvious candidate. Read Linux `random.c` for
principle only.

## Phase 2: the fixes (small PRs, each with its own gate)
1. **OT-122 plus the seed path.** Do the CPUID check, reject all-ones draws, and add the approved non-RDRAND source
   designed in your THINK. Add host KATs for each case.
   - **Gate:** the production-RNG boot scenario passes on an AMD-like CPU model with no RDRAND. It must also still fail
     closed when every source is disabled.
   - The kill-switch rule applies: with the new path disabled, behaviour is bit-for-bit what it was before.
   - **Muse review before merge.**
2. **Every Intel-only assumption the audit finds**, one PR per class, each with a scenario that would have caught it.
3. **The rehearsal scenario.** Add a QEMU scenario that boots the product kernel under TCG on a CPU model as close to
   this one as QEMU allows: `vendor=AuthenticAMD`, family, model and stepping from the CPUID dump, `-rdrand`, and no
   features the real part lacks. It runs to the desktop. The aim is to find on a runner what would otherwise break on
   the first real boot.
   - Hermeticity rule: the scenario must be deterministic on every runner.
   - It may not need host CPU features.
4. **USB 2 host support (EHCI, plus OHCI if the USB 1.1 companions matter).** J.c. (2026-12-04): *"yes we can [use
   USB 2-only ports] if we build for it."* This is a driver build, so the full driver rules apply: trap-mining for this
   exact controller (Linux `ehci-hcd` read for principle only; the EHCI 1.0 spec; BSD and other permissively licensed
   drivers in the survey), the I-14 fault-containment analysis, and all DMA through `dma_arena::fence(...)`. Mass
   storage, HID and the USB Ethernet path must work on those ports. QEMU emulates EHCI (`-device usb-ehci`), so the gate
   is a QEMU scenario that boots and reads a stick on an EHCI-only bus. Order it after the RNG fix: for the first
   run, the runbook names the xHCI port, so the first boot doesn't depend on this.
5. **The fb progress console** must show enough to localize the traps in the bank, since we can't read serial.

## Phase 3: the runbook and the image
Write `docs/runbook-baremetal-lenovo-80e3.md`, shaped like the Zenbook runbook. It covers:
- the firmware settings to change, and how to undo them;
- which USB port to use for the stick, and for a network adapter if one is needed (a hub is acceptable if that is
  the only xHCI port);
- how to boot it;
- what to photograph, and when;
- what each progress-console stage means.

Then give the exact build command for the image J.c. writes to the stick.

**The internal disk may be overwritten.** J.c. (2026-12-04): *"yes we can overwrite the hard drive."* So this laptop
is our first real machine for the installer and disk-write tests: the full install to the internal disk, the disk log
sink, and NeoFS on real SATA through AHCI. The write guard stays on as for every target; configure it so this disk is
an allowed target and write that configuration into the runbook. Nothing about the Zenbook changes: its Windows drive
is still never written. Plan the installer run as a later run, after the USB boot works.

## Phase 4: the first run (when it arrives)
J.c. runs it and sends photos. You read them, map what you see against the trap bank, and fix forward. Each run must
be conclusive whether it passes or fails.

## Rules
- Commit and push at every checkpoint. Every result is a pushed artifact.
- No model identifiers in commits or PR text. No personal details, LAN addresses, hostnames or serial numbers in
  anything you push.
- Never push to `main`, and never force-push a branch that isn't yours. The PM lands PRs; don't merge them.
- Kernel-touching PRs need the full 4-shard gate green on the exact head, plus `scripts/worker-close-gate.sh`.
- Don't ask J.c. to run things on his PC. The bare-metal run itself is the one exception: it is his machine.
- Cross-family reviews are queued by the PM. Report when a PR is ready, and say which review kind it needs: Muse for
  RNG security, GPT-6.1-Sol for SMP/timer/memory, GPT-6-Luna for contained code.
- Any decision that is J.c.'s goes in your report as one question. Don't make it yourself.

## Close / report
After Phase 1, and at each PR, report:
- the artifact path and SHA;
- the top risks still open, ranked;
- what you need from J.c. or the PM.

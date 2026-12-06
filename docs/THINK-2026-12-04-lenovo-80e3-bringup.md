<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK — first-try boot on the Lenovo 80E3 (AMD A8-6410), OT-123 Phase 1

**Seat K.** Dispatch: `Plans/DISPATCH-2026-12-04-seat-k-lenovo-80e3.md` (as updated at `fc494769`: EHCI is in scope;
the internal disk may be overwritten). Base audited: `origin/main` at `496541bf4`.

This is the knowledge pack for our first AMD target. It has four parts: the hardware inventory (§1), the
Intel-assumption audit of the boot path (§2), the first-boot trap bank (§3), and the prior-art survey (§4). §5 gives
the Phase 2 fix order, §6 the open questions.

**Headline.** Today's product image probably **boots** on this machine. The A8-6410 *does* report RDRAND, and it
works from a cold boot, so OT-122's #UD does not fire here. No unguarded Intel-only MSR or CPUID leaf is on the boot
path. The first run's real risks are elsewhere:
1. **USB:** the laptop has **one** port on xHCI. The other two USB-A ports are on EHCI, which we don't drive. The
   touchpad is PS/2 AUX, which our i8042 driver leaves disabled. So the boot stick and any USB keyboard, mouse or
   network adapter all compete for one socket.
2. **Firmware:** Secure Boot is probably on (units shipped with Windows 8.1).
3. **SATA in IDE mode** on about 1 unit in 10: no internal disk, which blocks the later installer run.
4. **Slow, not hung:** no AVX2, so boot-model preload takes the scalar path on a 2 GHz Puma core. A long pause on
   the progress console must not be read as a hang.

RDRAND remains a Phase 2 priority, but as an entropy-*quality* fix (Linux hides RDRAND on this family; Rust's
`getrandom` refuses it below family 17h), not as a first-boot blocker.

## Source rules used

- **Exact values** (CPUID words, PCI IDs, register offsets, MSR numbers) come from raw files fetched with `git` or
  `curl`. Nothing exact was taken from a search snippet or a summarizing fetch.
- **Probe data:** linux-hardware.org itself was not reachable from the cloud container, so its probe logs were read
  from the project's GitHub mirrors, which hold the same files: `linuxhw/Dmesg`, `linuxhw/HWInfo`, `linuxhw/ACPI`,
  `linuxhw/DMI`, directory `Notebook/Lenovo/G50-45/G50-45 80E3/`. Counts like "183 of 204" are over the logs in
  that directory. **No full ACPI dump, memory map or per-machine inventory is copied here**; only the values we act on.
- **CPUID:** InstLatx64, `AuthenticAMD/AuthenticAMD0730F01_K16_Beema_CPUID.txt` (an A8-6410 dump),
  `https://github.com/InstLatx64/InstLatx64` at `17be9a9`.
- **Linux** (`torvalds/linux` master at `007722b8`, 2026-12-03) is GPL-2.0: **read for principle only**. File paths
  are cited as `L:<path>`. No Linux code is copied into this document or the kernel.
- **Not reachable** from the container: amd.com (the BKDG), lenovo.com (PSREF/HMM), git.kernel.org,
  lore.kernel.org. Where a claim rests on a search result only, it is marked *(search only)*.

---

## 1. Hardware inventory

### 1.1 The machine
- **Machine type 80E3 = Lenovo G50-45** (DMI `Version: Lenovo G50-45`, family IDEAPAD; board "Lancer 5B2"). 2014
  platform.
- **Firmware: Insyde H2O, UEFI 2.31.** BIOS line `A2CNxxWW`; the newest seen in probes is A2CN45WW (2016).
- 15.6" **1366×768** panel. Two SO-DIMM slots; **6 GB = 4 GB + 2 GB**, single-channel DDR3L. The integrated GPU's
  carve-out is **1 GiB** on A8 units (about 5 GiB usable).

### 1.2 PCI devices (bus 0 fixed on every unit)

| BDF | ID | Class | Device | Our driver |
|---|---|---|---|---|
| 00:00.0 | 1022:1566 | 0600 | Root complex (fam 16h M30h) | — |
| 00:01.0 | 1002:9851 | 0300 | Radeon R5 (Mullins/Beema iGPU) | GOP framebuffer only |
| 00:01.1 | 1002:9840 | 0403 | iGPU HDMI audio | — |
| 00:08.0 | **1022:1537** | 1080 | **PSP / crypto co-processor (CCP v3)** | — (see §4.1: TRNG) |
| 00:10.0 | **1022:7814** | 0c0330 | **xHCI** (HCI 1.00) | `xhci.rs` |
| 00:11.0 | **1022:7801** or **1022:7800** | **010601** AHCI or **01018f** IDE | **SATA** | `ahci.rs` (AHCI class only) |
| 00:12.0 | **1022:7808** | 0c0320 | **EHCI #1** | none |
| 00:13.0 | **1022:7808** | 0c0320 | **EHCI #2** | none |
| 00:14.0 | 1022:780b | 0c05 | SMBus (FCH) | — |
| 00:14.2 | 1022:780d | 0403 | HD audio | — |
| 00:14.3 | 1022:780e | 0601 | LPC bridge (EC, i8042) | `ps2/` |
| 00:14.7 | 1022:7813 | 0805 | FCH SD host (not the wired card reader) | — |
| 00:18.0–.5 | 1022:1580…1585 | 0600 | Northbridge functions | — |

Behind the PCIe root ports (varies by unit):
- **Ethernet:** Realtek **10ec:8168** (RTL8111/8168). We have no driver for it; `rtl8125.rs` matches `0x8125` only.
- **Wi-Fi:** one of Atheros 168c:0036, Realtek 10ec:b723, Broadcom 14e4:4365 / 14e4:43ae, Atheros 168c:0041. Not
  on the boot path.
- Some units have a switchable discrete GPU, 1002:666f or 1002:6660. Not on the boot path.
- **No OHCI** (1022:7807/7809) on any probe. **No IOMMU function** (1022:1567) on any probe.

**SATA mode.** 183 of 204 logs show `1022:7801` class `010601` (AHCI). **21 show `1022:7800` class `01018f` (IDE
mode)**, a BIOS setting. Linux still drives IDE mode with AHCI by rewriting the class code
(`L:drivers/pci/quirks.c`, `quirk_amd_ide_mode`). AHCI parameters seen: AHCI 1.3, 32 slots, 1 or 2 ports, 64-bit,
NCQ. Port 0 is the disk.

### 1.3 USB: which physical port is on which controller

From the `lsusb`-equivalent enumeration in 205 dmesg logs:

| Controller | Root port | What is there |
|---|---|---|
| **xHCI 00:10.0** | port 1 (USB 2 lane + USB 3 lane) | **the one USB 3.0 socket** |
| xHCI 00:10.0 | port 2 | never populated in any log (not wired) |
| **EHCI 00:12.0** | port 1 → **rate-matching hub 0438:7900** (4 ports) | hub port 1 and 4: **the two USB 2.0 sockets**; hub port 3: card reader (Realtek USB 0bda:0129) |
| **EHCI 00:13.0** | port 1 → rate-matching hub 0438:7900 | hub port 2: webcam; hub port 3: Bluetooth |

Consequences:
- **Exactly one physical socket works with today's kernel**: the USB 3.0 one. *Which side it is on is not settled
  from raw sources.* Reviews place it on the left *(search only)*; it is normally the one with the blue tongue.
- On this FCH there is **no** Intel-style switch that re-routes USB 2 ports to xHCI (no XUSB2PR). The EHCI ports
  are hard-wired.
- **There is no OHCI companion.** Low- and full-speed devices on the USB 2.0 sockets (keyboards, mice) reach EHCI
  through the rate-matching hub's **transaction translator**. So an EHCI driver must (a) enumerate a hub before it
  sees any socket and (b) do **split transactions** for keyboards and mice. A high-speed stick needs (a) only. This
  changes the EHCI build (§3.3, trap E3): OHCI is not needed on this laptop.

### 1.4 Keyboard and touchpad
- **Both are PS/2 on the i8042**, ports 0x60/0x64, IRQ 1 and 12. The keyboard is "AT Translated Set 2" (205/205
  logs). The touchpad is Synaptics (108 logs) or Elantech (96 logs) on the AUX port. **No log mentions I2C-HID.**
- The FADT `IAPC_BOOT_ARCH` has the 8042 flag set. Linux has **no** i8042 quirk entry for this model
  (`L:drivers/input/serio/i8042-acpipnpio.h`).
- Both touchpad families answer as a standard PS/2 mouse until a vendor protocol is negotiated, so a plain PS/2
  mouse driver would work.

### 1.5 Display and GOP
- `efifb: mode is 1366x768x32, linelength=5632` in 70 logs: **pitch 5632 bytes = 1408 pixels, not width×4.**
- 37 logs show the bootloader picked **1024×768** (`linelength=4096`) instead of the native mode.
- Pixel format x8r8g8b8 (`size=8:8:8:8`), which is BGRX in memory: what `fb/mod.rs` assumes.
- Framebuffer base 0xE0000000 (the iGPU aperture) in nearly all logs.

### 1.6 CPUID (A8-6410, raw from the InstLatx64 dump; EAX-EBX-ECX-EDX)

```
CPUID 00000000: 0000000D-68747541-444D4163-69746E65 [AuthenticAMD]
CPUID 00000001: 00730F01-00040800-7ED8220B-178BFBFF
CPUID 00000005: 00000040-00000040-00000003-00000000
CPUID 00000006: 00000000-00000000-00000001-00000000
CPUID 00000007: 00000000-00000008-00000000-00000000
CPUID 0000000D: 00000007-00000340-00000340-00000000 [SL 00]
CPUID 0000000D: 00000001-00000000-00000000-00000000 [SL 01]
CPUID 0000000D: 00000100-00000240-00000000-00000000 [SL 02]
CPUID 80000000: 8000001E-68747541-444D4163-69746E65
CPUID 80000001: 00730F01-00000000-1D4037FF-2FD3FBFF
CPUID 80000007: 00000000-00000001-00002800-000033D9
CPUID 80000008: 00003028-00000000-00003003-00000000
```

Decoded (checked bit by bit against the words above):

| Feature | Bit | Value | Note |
|---|---|---|---|
| Family / model / stepping | 1.EAX | **16h / 30h / 1** | base F + ext 7; model ext 3 |
| Max basic / extended leaf | 0.EAX, 8000_0000.EAX | **0x0D** / 0x8000001E | **no leaf 0x15, 0x16**; 0xB and 4 reserved |
| RDRAND | 1.ECX[30] | **1** | but see OT-122 and §3.1 trap T5 |
| RDSEED | 7.EBX[18] | 0 | |
| x2APIC | 1.ECX[21] | **0** | xAPIC MMIO at 0xFEE00000 only |
| TSC-deadline | 1.ECX[24] | **0** | LAPIC timer runs periodic |
| PCID / INVPCID | 1.ECX[17] / 7.EBX[10] | 0 / 0 | |
| SMEP / SMAP | 7.EBX[7] / [20] | **0 / 0** | |
| FSGSBASE | 7.EBX[0] | 0 | |
| XSAVE / OSXSAVE | 1.ECX[26] / [27] | 1 / 1 | XCR0 mask x87\|SSE\|AVX; **area 832 bytes (0x340)**; XSAVEOPT only, no XSAVEC/XSAVES |
| AVX / AVX2 | 1.ECX[28] / 7.EBX[5] | **1 / 0** | |
| BMI1 / BMI2 | 7.EBX[3] / [8] | 1 / 0 | |
| AES, PCLMUL, F16C, MOVBE, POPCNT, SSE4.1/4.2 | 1.ECX | 1 | |
| MONITOR/MWAIT | 1.ECX[3] | 1 | leaf 5 EDX = 0: no C-substates; Linux idles with HLT here |
| ARAT | 6.EAX[2] | 0 | Linux assumes ARAT for AMD family > 11h (`L:arch/x86/kernel/cpu/amd.c`) |
| NX, 1 GiB pages, RDTSCP | 8000_0001.EDX[20], [26], [27] | 1, 1, 1 | |
| Invariant TSC | 8000_0007.EDX[8] | **1** | about 2.0 GHz |
| Address sizes | 8000_0008.EAX | 40-bit phys, 48-bit virt | 4 cores (ECX[7:0] = 3) |
| APIC IDs | 1.EBX[31:24] on each CPU | **0, 1, 2, 3** | contiguous |

### 1.7 Platform timers, interrupts, IOMMU (from the ACPI tables in the probe mirror; values only)
- **MADT:** LAPIC at 0xFEE00000, four enabled CPUs (APIC IDs 0–3), PCAT_COMPAT. **Two IOAPICs**: 0xFEC00000
  (GSI 0–23) and 0xFEC01000 (GSI 24–55). Overrides: IRQ0 → GSI 2; SCI → GSI 9, level, active-low. LAPIC NMI on
  LINT1.
- **HPET** at 0xFED00000: **32-bit main counter**, 14.318 MHz, 3 comparators.
- **ACPI PM timer:** I/O 0x408, 32-bit.
- **MCFG:** 0xF8000000, buses 0–0x3F. (We use CF8/CFC, which also works.)
- **FADT reset register:** SystemIO 0xB0, value 0xFB (an Insyde SMI port). Our power code also has 0xCF9 and 8042
  0xFE fallbacks (`kernel/src/acpi/power.rs:238-290`).
- **No DMAR and no IVRS table** in any of 213 logs, and no IOMMU PCI function. **This machine exposes no IOMMU.**
- Linux calibrates the TSC against the PIT here and finds it about 1996 MHz.

### 1.8 Firmware use *(search only: Lenovo pages were not reachable)*
- **Novo button**: a pinhole on the side (most reports: the left, near the power jack). With the machine off,
  pressing it gives the Novo menu: Normal Startup / BIOS Setup / Boot Menu / System Recovery. The most reliable
  path on this model.
- **F2** (or Fn+F2) for setup, **F12** (or Fn+F12) for the boot menu, at the Lenovo logo.
- **Secure Boot:** probe logs show both states (31 enabled, 82 disabled). Units with a Windows key in ACPI (MSDM
  table, present here) normally ship with it on. **Limine is unsigned, so Secure Boot must be off.**
- Boot tab: Boot Mode UEFI / Legacy Support; USB Boot Enabled/Disabled. Keep **UEFI**, USB Boot **Enabled**.
- The firmware has its own EHCI and xHCI drivers, so it should boot the stick from **any** port. Our kernel then
  sees only the xHCI port (§3.1 trap T1).

### 1.9 Not settled, and how the first boot settles each
| Item | How the first boot settles it |
|---|---|
| Which side the USB 3.0 socket is on | The blue socket by eye; confirmed by the `usb-summary` (xHCI root port 1 connected) |
| This unit's SATA mode | A new `pci:` line naming 00:11.0's ID and class (§5, item 2b) |
| Secure Boot state, exact setup labels | J.c. at the first power-on |
| Whether the PSP's TRNG is usable | Phase 2 RNG work logs its probe |
| BKDG 52740 URL (amd.com was blocked) | Fetch from a machine that can reach amd.com |

---

## 2. Intel-assumption audit of the boot path

The audited image is the **product image**: `PRODUCT_IMAGE_KERNEL_FEATURES` (`tools/xtask/src/main.rs:8356`) on top
of `desktop`. It builds `kernel-rng`, `lapic-timer`, `fb-progress-console`, `hwp-performance`, `xsave-fpu`,
`ps2-keyboard`, `usb-host` and `i2c-hid-touchpad`, and **not** `vtd`, `xhci-silicon` or `accel-intel`. Nothing in
`kernel/src` checks the CPU vendor string.

| # | Step | What it assumes | Holds on the A8-6410? | Code | Evidence |
|---|---|---|---|---|---|
| 1 | Limine requests | 64-bit UEFI, GOP | yes | `kernel/src/main.rs:138-218` | §1.1 |
| 2 | MP request with the x2APIC flag | Limine falls back to xAPIC | **yes**: the flag only permits x2APIC | `arch/x86_64/smp.rs:25-31` | §1.6 x2APIC=0 |
| 3 | Framebuffer | **32 bpp asserted**; masks ignored, BGRX assumed; pitch honoured | yes: 32 bpp x8r8g8b8, pitch 5632 honoured | `drivers/fb/mod.rs:82,101-105` | §1.5 |
| 4 | CR0/CR4 | OSXSAVE only after XSAVE+AVX checks; SMEP/SMAP only if CPUID says so; no PCID/FSGSBASE/UMIP use | yes: SMEP/SMAP stay off | `arch/x86_64/mod.rs:181-193, 367-377`; `fpu.rs:371-384` | §1.6 |
| 5 | Paging | NX inherited from Limine's EFER.NXE; PGE; 1 GiB leaves | yes | `mm/paging.rs:55-64, 103-159` | §1.6 NX, 1 GiB |
| 6 | SYSCALL | EFER/STAR/LSTAR/CSTAR/SFMASK; SYSENTER only if SEP; return by IRETQ (no SYSRET quirks) | yes | `arch/x86_64/syscall.rs:664-735, 809-871` | AMD-native MSRs |
| 7 | CPUID uses | leaf 7 and 0xD guarded by max leaf; 0x15/0x16 guarded; 0xB falls back to leaf 1 | yes. Two unguarded reads are harmless here: leaf 7 in `ai/ops/qk_matmul.rs:1171` and 0x8000_0008 in `acpi/mod.rs:512` | see Code | max leaf 0xD |
| 8 | MSRs | 0x6E0 only in TSC-deadline mode; 0x198 only if EIST; 0x770/0x771/0x774 only if HWP; APERF/MPERF if EffFreq | **yes**: every Intel-only MSR is CPUID-gated; 0xCE, 0x1A0, 0x199, 0x19C, 0x1A2, 0x10A are used nowhere | `arch/x86_64/lapic_timer.rs:143-147, 312-341`; `cpufreq.rs:48-130` | §1.6 |
| 9 | APIC | mode from Limine and APIC_BASE.EXTD; xAPIC MMIO | yes: `mode=xapic` | `arch/x86_64/apic.rs:96-160` | §1.7 |
| 10 | IOAPIC | MADT types 1 and 2; up to 4 IOAPICs | yes: 2 IOAPICs | `acpi/madt_logic.rs:16, 68-92`; `arch/x86_64/ioapic.rs:137-170` | §1.7 |
| 11 | Reference clocks | HPET from ACPI, read with **64-bit MMIO**; counter masked to 32 bits when narrow; PM timer cross-check | probably: a 32-bit HPET is handled by the mask. Linux uses only 32-bit accesses on HPET | `arch/x86_64/refclock.rs:78-92, 102-146, 170-200` | §1.7 32-bit HPET |
| 12 | TSC and LAPIC calibration | leaf 0x15/0x16 if present, else measured against HPET and checked against the PM timer (5%) | yes: measured path; **periodic LAPIC mode** (no TSC-deadline), which is the mode QEMU TCG already exercises | `arch/x86_64/lapic_timer.rs:151-173, 271-461` | §1.6 |
| 13 | PIT/PIC fallback tick | firmware set LINT0 to ExtINT (we never program LINT0) | probably (PCAT_COMPAT); only matters if the LAPIC tick fails | `arch/x86_64/apic.rs` (no LVT LINT writes) | §1.7 |
| 14 | SMP | Limine INIT-SIPI; CPU index → APIC ID by table, non-contiguous IDs allowed; serialized bring-up | yes | `arch/x86_64/smp.rs:149-280` | IDs 0–3 |
| 15 | FPU | XCR0 = x87\|SSE\|AVX; size from leaf 0xD, checked against the component sum | yes: 832 bytes | `arch/x86_64/fpu.rs:18-22, 324-384` | §1.6 |
| 16 | IOMMU | VT-d only, and only under `vtd` (not in the product image). With `vtd` and no DMAR it logs and runs without | yes (degrades). **I-14(c2) has nothing to attach to on this machine**; (c1), the fenced DMA arena, still holds. **J.c., 2026-12-04 (CLAUDE.md, I-14):** with no IOMMU at all, decided from the firmware tables (no DMAR, no IVRS), drivers may run DMA under (c1) alone, and the OS says so once in the boot log and in Settings. **That notice isn't in the code yet** | `drivers/iommu/mod.rs:374-380`; `drivers/usb/xhci.rs:600-605`; `drivers/dma_arena.rs:145` | §1.7 no DMAR/IVRS |
| 17 | RNG | **`rdrand` with no CPUID check**; CF-only validity; jitter mix | does not fault here (RDRAND=1). Weak in two ways, below | `main.rs:739-743` → `rng/drbg.rs:31-35` → `rng/entropy.rs:53-83` | §1.6, OT-122 |
| 18 | PS/2 | probe at 0x60/0x64; 8042 flag logged, not required; **AUX port disabled** | keyboard yes; **touchpad no** | `drivers/ps2/mod.rs:3`; `drivers/ps2/i8042.rs:354-420` | §1.4 |
| 19 | AHCI | chosen by **class 01/06/01 only**; no Intel PCS pokes | AHCI mode yes; **IDE mode (`7800`/`01018f`) gives no disk** | `drivers/pci.rs:1068-1072`; `drivers/block/ahci.rs` | §1.2 |
| 20 | xHCI | first class 0C/03/30 function; USBLEGSUP handoff; no Intel 0xD0/0xD8 routing writes; hub + TT support | yes, for its **one** wired socket | `drivers/usb/xhci.rs:589-655, 801-837, 1367-1388, 1602+` | §1.3 |
| 21 | USB 2 ports | "every port is behind xHCI" (true on Intel PCH ≥ 8-series) | **no**: two sockets, card reader, webcam and Bluetooth are on EHCI | no EHCI driver exists | §1.3 |
| 22 | PCI | CF8/CFC, buses 0–255 | yes | `drivers/pci.rs:4-29, 287-307` | — |
| 23 | Compile targets | kernel and userland specs have `"features": ""`; AVX2 kernels chosen at runtime | yes: scalar matmul path, **slower** | `kernel/x86_64-neoplutarch.json`; `ai/ops/qk_matmul.rs:1124-1175` | §1.6 AVX2=0 |
| 24 | `boot-neofs` | mounts device 0 | device 0 is likely the internal SATA disk; it holds no NeoFS, so boot continues; the write guard refuses writes until an install claims the disk | `fs/mod.rs:1336-1365`; `drivers/block/write_guard_logic.rs` | §1.2 |

**Two RNG weaknesses (row 17), both for Phase 2:**
- `rdrand_valid` (`rng/entropy.rs:80-83`) accepts any word with CF=1, including the all-ones value that family
  15h/16h parts can return after a resume whose firmware didn't restore RDRAND. Linux hides RDRAND on every family
  15h/16h part for this reason (`L:arch/x86/kernel/cpu/amd.c`, `clear_rdrand_cpuid_bit`, through MSR `0xC0011004`
  bit 62), and 106 of the G50-45 logs print that Linux did. We don't suspend today, so this is latent.
- **The jitter mix contributes almost nothing.** `timer_jitter_64` (`rng/entropy.rs:88-120`) computes a "variable
  delay" count and passes it to `black_box`, but never loops on it, so the two `rdtsc` reads are separated only by
  the `lfence`. The XOR adds a near-constant small value. This is not a new hazard (the module documents jitter as
  mix-only), but it means the DRBG seed today is RDRAND and nothing else.

**Silent degrades, not blockers:** no frequency request on AMD (no AMD P-state/CPPC support; `cpufreq.rs:111-114`);
the AVX2 matmul is off; no IOMMU containment; AMD FXSAVE/XSAVE do not save the x87 FIP/FDP pointers unless an
exception is pending, so they can leak between threads (`arch/x86_64/fpu.rs:42-74`; Linux works around it).

**What the CI gate already covers.** The default QEMU model is `qemu64,+rdrand,+smep,+smap`; others use `max` or
`max,+x2apic` (`tools/xtask/src/main.rs:17113-17121`). Under TCG, `qemu64` reports **AuthenticAMD** with max leaf
0xD, no leaf 0x15/0x16, no TSC-deadline and xAPIC. So the gate already boots the vendor string, the periodic LAPIC
timer and xAPIC that this machine uses. **What it cannot show:** a CPU without RDRAND (every model adds it, and
`neo-test` kernels use a fixed seed, `rng/mod.rs:37-41`); a #GP on an unknown MSR (TCG returns 0); real HPET
access-width rules; EHCI-only ports. The rehearsal scenario (§5 item 3) targets the first; the audit above covered
the MSRs by reading.

---

## 3. First-boot trap bank

Each trap: what the photo or progress console shows, the cause it maps to, and any capture we must add **now** so a
failing run still names its cause. The fb progress console (`drivers/fb/progress.rs`) mirrors every kernel line to
the screen from right after `mm::init` (`main.rs:728-732`), so everything after that point is photographable.
Before it, only Limine's own screens are.

### 3.1 Boot path

| # | Trap | What the screen shows | Cause it maps to | Capture to add now |
|---|---|---|---|---|
| T1 | **Stick or USB device in an EHCI socket** | Boot works (the firmware reads the stick on any port). Later `usb-summary` shows no device, `keyboard=none mouse=none`, and holds 30 s | The device is in a USB 2.0 socket; we drive only xHCI | `usb-summary` should list **EHCI controllers present but not driven** (`ehci 00:12.0 1022:7808 present, no driver`), so the photo says why. §5 item 5 |
| T2 | **Secure Boot on** | Firmware error or straight to Windows; no Limine menu | Limine is unsigned | none (procedure: runbook) |
| T3 | **CSM/Legacy boot picked** | Limine BIOS menu, or no framebuffer | The firmware booted the stick in legacy mode | none (runbook: UEFI only; pick the "EFI USB Device" entry) |
| T4 | **GOP at 1024×768**, or a bpp other than 32 | Smaller picture (fine), or a panic `requires a 32-bpp framebuffer` | Limine picked a non-native mode (37 logs); bpp is 32 in every log | Log `fb: WxH pitch bpp masks` at init (one line, before the assert) |
| T5 | **RDRAND** (OT-122) | Today: `rng: CSPRNG initialized` (it works at cold boot). After the Phase 2 fix, a `rng:` line names each source and its health result | All-ones after a resume (latent); `#UD` only on a CPU without RDRAND (not this one) | Phase 2 RNG fix logs `rng: rdrand cpuid=1 selftest=pass allones=0 credited=no; jitter … ; ccp …` |
| T6 | **AMD-only MSR #GP** | `fatal GENERAL_PROTECTION` with RIP | an unguarded MSR | The audit found **none** on the boot path. The #GP handler already prints RIP (`arch/x86_64/idt.rs:890-930`). Add a `cpu:` line at boot (vendor, family/model/stepping, feature bits) so the photo carries the CPU too |
| T7 | **Timer calibration** | `timer: hpet at 0xfed00000 hz=14318180 counter=32-bit`, then `tsc rate=… source=hpet checked=acpi-pm`. Bad cases: `implausible period`, `rate MISMATCH`, `LAPIC tick … NO TICK … demoting`, `NO TICK SOURCE` | 64-bit MMIO on a 32-bit-access-only HPET, or a PM-timer mismatch | Present today. Phase 2: switch HPET to 32-bit accesses (Linux does) |
| T8 | **AP startup** | `smp:` lines; an AP missing, or a hang after `starting AP n` | Limine INIT-SIPI timing, or an AP rejecting the BSP's FPU plan | Present (serialized bring-up logs each AP). No Limine issue found for Kabini/Beema *(search only, a negative)* |
| T9 | **SATA in IDE mode** | Boot continues; no internal disk; nothing says why | BIOS SATA mode = IDE (`1022:7800`, class `01018f`) | Log every mass-storage-class function: `pci: 00:11.0 1022:7800 class 01018f (IDE mode: not driven; set SATA to AHCI in setup)`. §5 item 2 |
| T10 | **PS/2 keyboard via the EC** | `ps2: keyboard …` line; keys work or don't | EC i8042 timing; Linux has no quirk for this model | Present. If it fails, the photo shows the probe result |
| T11 | **Touchpad does nothing** | No pointer movement; `i2c-hid: no match (…)` | PS/2 AUX disabled by design (`drivers/ps2/mod.rs:3`); the I2C-HID lane is Zenbook-only | Expected today. §5 item 2c adds a PS/2 mouse |
| T12 | **Looks hung, is slow** | Progress console stops on a boot-model line for a long time | Scalar matmul (no AVX2) on a 2 GHz core | Make boot-model preload print a progress line at a fixed interval, with the matmul path (`scalar`/`avx2`), so a photo distinguishes slow from stuck. §5 item 5 |
| T13 | **Low or odd memory map** | `mm:` lines; an allocation panic | 1 GiB carve-out; a non-contiguous low map | Present: `mm::init` logs the map summary. Expect about 5 GiB usable |
| T14 | **Internal disk writes** | `block: WRITE REFUSED … table=gpt` lines | The write guard protecting the existing Windows/GPT disk | Expected until the installer run (§3.4) |
| T15 | **Reset/power-off** | Power-off or restart doesn't happen | FADT reset is an SMI port (0xB0/0xFB) | Fallbacks 0xCF9 and 0xFE exist (`acpi/power.rs`). Hold the power button |
| T16 | **The jitter source fails its health tests on the real machine** (Phase 2 item 1) | `[ kernel ] rng: cpu=amd family=0x16 rdrand=ok credited=false jitter=FAIL gcd=… samples=… stuck=… rct_max=… apt_max=… attempts=…`, then `[ kernel ] rng: FAIL-CLOSED at init: no credited entropy source: jitter=FAIL <test> count=<n> rdrand=ok,not-credited cpu=amd family=0x16`, then the panic screen | `<test>` names it: `rct`/`rct-permanent` (the timer delta, or its 2nd/3rd derivative, stuck at zero for 90/180 samples in a row: a coarse or frozen TSC), `apt`/`apt-permanent` (one delta value fills 459/479 of a 512-sample window), `starved` (too many stuck samples spread out), `no-timer` (the TSC never moved). `gcd` shows the timer's step. By design the laptop then **does not boot**: RDRAND is not credited on AMD below family 17h (the policy in `kernel/src/rng/seed_logic.rs`, one constant) | Present in the Phase 2 RNG PR: the `rng:` line with the counters, and the named fail-closed line, both on the progress console before the panic. If it happens, the photo of those two lines is the whole diagnosis; the fix is a tuning of the noise loop or J.c.'s call on RDRAND credit, not a fallback |

### 3.2 Things that are *not* traps here, and why
- **x2APIC:** Limine leaves the CPU in xAPIC; the kernel follows Limine's report (row 2/9).
- **TSC-deadline, leaf 0x15/0x16:** gated; periodic LAPIC mode is the CI-tested path.
- **E400/C1E:** Linux sets that bug only for K8 and family 10h, never 16h (`L:arch/x86/kernel/cpu/amd.c`,
  `L:arch/x86/kernel/process.c`).
- **Family 16h erratum 793** (MSR 0xC0011020 bit 15) and the DRAM-scrub quirk: models 00h–0Fh (Kabini) only, not 30h.
- **HPET quirks:** Linux's force-enable and MSI-disable quirks match Intel ICH, VIA, NVIDIA and ATI SB IDs, none of
  this FCH (`L:arch/x86/kernel/quirks.c`).
- **ARAT:** CPUID says 0, but Linux treats AMD family > 11h as ARAT and idles with HLT here. Our kernel idles with
  HLT and does not consult ARAT.
- **xHCI quirks:** the AMD PLL quirk covers SB800/Hudson-2/Bolton and isochronous transfers only; nothing in
  `L:drivers/usb/host/xhci-pci.c` names `0x7814` beyond remote wakeup.

### 3.3 EHCI trap bank (for the Phase 2 EHCI build; J.c., 2026-12-04)

The controller is `1022:7808`, twice. There is no OHCI. Every external socket is behind a rate-matching hub
(`0438:7900`) on EHCI root port 1.

| # | Trap | Symptom | Cause / source | Discriminator |
|---|---|---|---|---|
| E1 | **Null frame-list pointer makes the controller DMA outside its memory** | Memory corruption once the periodic schedule runs | AMD SB700/SB800/Hudson-2/3 EHCI may read or write memory that isn't its own when a frame-list slot is a null pointer with the T-bit set. Linux sets `use_dummy_qh` for `1022:7808`, so every slot points to an inactive dummy QH (`L:drivers/usb/host/ehci-pci.c:169-171`). FreeBSD/OpenBSD don't apply it. **This is an I-14(c) containment item**: the dummy QH and frame list live in the fenced DMA arena, and no slot is ever a bare terminate | `ehci: dummy_qh=… framelist=… all_slots_dummy=1`; a host KAT that builds the frame list and asserts no slot is a bare `T=1` |
| E2 | **BIOS still owns the controller (legacy USB emulation)** | Stray SMIs; stalls; the keyboard works in setup but stops later | EECP → USBLEGSUP: set OS-owned, wait up to 1 s for BIOS-owned to clear, then **write USBLEGCTLSTS = 0 to disable every SMI** even if the handoff timed out (`L:drivers/usb/host/pci-quirks.c`, `ehci_bios_handoff`) | `ehci: eecp=… legsup=… -> … after N ms; legctlsts=…` |
| E3 | **Nothing appears on the sockets** | Root port 1 shows a hub and nothing else | Both sockets are hub ports of the rate-matching hub. The EHCI driver must enumerate a **hub** first, then its ports | `ehci: port1 hub 0438:7900 ports=4`, then one line per hub port |
| E4 | **Keyboard or mouse missing, stick fine** | High-speed stick enumerates; HID devices don't | With no OHCI, low/full-speed devices need **split transactions** through the hub's TT: QH hub address and port, S-mask/C-mask for interrupt endpoints. Not needed for a high-speed stick | `ehci: dev … speed=low|full via tt hub=… port=…`; split-transaction counters |
| E5 | **Schedule enable races** | Controller halts, or transfers never complete | EHCI 1.0 §4.1 ordering: CTRLDSSEGMENT, USBINTR, PERIODICLISTBASE, ASYNCLISTADDR, then RS, then CONFIGFLAG; enable PSE/ASE only after the lists are valid, and wait for PSS/ASS to match before changing them | `ehci: cmd=… sts=… pss= ass=` at each transition |
| E6 | **64-bit addressing** | DMA to the wrong 4 GiB segment | If HCCPARAMS bit 0 is set, CTRLDSSEGMENT applies to every QH/qTD/frame list. The FCH value is unknown, so allocate every EHCI structure below 4 GiB anyway | `ehci: hccparams=… 64bit=…` |
| E7 | **Port routing** | Ports stay with a companion that doesn't exist | Write CONFIGFLAG = 1 after start. With no companion, PORTSC.PORT_OWNER must never be set; a low-speed device on a *root* port has nowhere to go (not a case on this board, where root port 1 is the hub) | `ehci: n_cc=0 n_pcc=…` from HCSPARAMS; refuse to hand off when `n_cc=0` |
| E8 | **PLL / prefetch / hang quirks** | none expected | Linux applies them to SB600/SB700/SB800/Hudson-2/Bolton by SMBus revision, not to this FCH (Yangtze class, *inference from the revision table*). Remote wakeup only matters for suspend | `usb: amd smbus 780b rev=… gen=… quirks=none` |
| E9 | **IRQ routing** | No interrupts | Use the PCI interrupt line through the IOAPIC; poll as a fallback until IRQs are proven (Linux clears its EHCI IO watchdog for AMD, which suggests IRQs are reliable) | `ehci: irq=gsiN count=…` in the summary |
| E10 | **Unlinking a queue head without the async-advance doorbell** (added 2026-12-05, review of #168) | Use-after-free by the controller: it can still hold a removed QH (or follow its link) in its cache, so a page freed or reused right after the unlink gets read or written by DMA | After taking a QH off the async ring, set USBCMD.IAAD (bit 6) and wait for USBSTS.IAA (bit 5), then write 1 to clear it, before the QH, its qTDs or its buffers are freed or reused (EHCI 1.0 §4.8.2; every EHCI driver does this). Interrupt QHs on the periodic schedule instead wait for the frame to pass. **E1 never unlinks:** every QH it links, including an unclaimed device's control QH and each interrupt QH, stays linked for the controller's life, so no reachable page is ever freed. The first unlink (a hub port's device in E2, or a device detach) must ring the doorbell, bounded; if IAA never comes, the page is kept (leaked), never freed | `ehci: unlink qh=… iaa=N us` or `ehci: unlink qh=… iaa timeout - page kept`; a host KAT on the unlink sequence (IAAD written, IAA acked, the page freed only after it) |
| E11 | **EHCI on a machine with a driven IOMMU** (added 2026-12-05, review 508 of #168) | EHCI would take bus mastering before VT-d puts its function in the fence domain, so its DMA would be unconfined for that window | `usb::init` runs before `iommu::init`, and E1 has no proof that the EHCI function is remapped into the arena. **E1 refuses `remapping`** before bus mastering, and `tables-unreadable` and `unknown` too; `no-iommu` and `iommu-not-driven` run in the fenced arena under the plain notice (J.c., 2026-12-05, CLAUDE.md I-14). Follow-up (`docs/THINK-2026-12-06-ehci-e11-remapping.md`): at `usb::init`, clear BME and read it back as the very first operation, touching config space only; bring EHCI up after VT-d init; fence its source-id (`iommu::fence_source_id`) and check the result; confirm the handoff; reset; and only then enable bus mastering (see also E12, E13). The 80E3 is `no-iommu`, so this costs nothing there | `ehci: N controller(s) found - not driven: isolation=remapping …`; KAT `isolation_state_decides_whether_ehci_runs`; scenario `usb_ehci_iommu` (DMAR without `vtd`: iommu-not-driven, runs, notice up) |
| E12 | **An RMRR scoped to the EHCI** (added 2026-12-06, relay 642) | The VT-d fence domain maps the arena only, so it drops any RMRR naming the EHCI. BIOS legacy emulation that still uses its reserved schedule would fault, or the controller would break mid-handoff | Never map the RMRR, which keeps (c2) exact. In the deferred (Remapping) path, drive the controller only after a **confirmed** handoff (BIOS_OWNED clear, SMI enables read back 0); an unconfirmed one refuses it with BME still 0. `acpi::dmar` gains RMRR device scopes, with a hand-laid byte fixture. ADR-050's "RMRRs honored inherently" is true only for identity domains, and the same drop applies to xHCI and the RTL8125 once fenced | `ehci: rmrr [..] scoped to sid=… not mapped; handoff released=…`; KAT `after_iommu_verdict` (rmrr × handoff); the DMAR RMRR-scope parse KAT |
| E13 | **Companion UHCI/OHCI functions** (N_CC > 0; added 2026-12-06, relay 642) | Companions are separate PCI functions with their own SIDs; the EHCI's fence doesn't contain them, and firmware may leave their BME set | Never claimed (no UHCI/OHCI driver). In the deferred path, before the fence, clear each companion's BME (class 0x0C03, prog-if 0x00/0x10, same bus and device) and read it back; a stuck BME refuses the EHCI. BME=0 means no DMA, so a companion is not fenced | `ehci: companion 00:1d.0 uhci bme=0 (unclaimed)`; KAT for the companion match; `usb_ehci_vtd` on `ich9-usb-ehci1` plus `ich9-usb-uhci1`–`3` (each companion BME = 0) |

**I-14 analysis for the EHCI build (to be completed in its dispatch):** (a) the ISR takes no governance lock, as
xHCI's doesn't; (b) a storming controller degrades as xHCI's does; (c) every DMA structure (frame list, QH, qTD,
buffers) comes from `dma_arena::fence(...)`. **On this machine (c2) is unavailable** (no IOMMU), so the arena fence
and trap E1's dummy-QH rule are the whole containment story. That is the same position as xHCI on this machine,
and J.c.'s rule of 2026-12-04 for a machine with no IOMMU at all allows it (CLAUDE.md, the I-14 section): DMA under
(c1) alone, with a plain notice in the boot log and Settings. We claim the full I-14 guarantee only where (c2) exists.

### 3.4 The internal disk (J.c., 2026-12-04: it may be overwritten)
- **No guard change is needed for the first run.** The disk presumably holds a Windows GPT, so the write guard
  refuses every write (T14), as on the Zenbook.
- **The installer path already exists.** OT-87's install claim (`kernel/src/drivers/block/install_claim.rs`)
  hands the installer a `ClaimedWriter`, the only path past the guard, after an explicit claim of one enumerated
  disk. After the install, the guard's partition rule (`write_guard_logic.rs:466`, a LogansOS-typed GPT entry with a
  sealed NeoFS superblock) makes the installed partition writable.
- So "this disk is an allowed target" means: **the installer run claims it, by procedure**. The runbook (Phase 3)
  will say which disk the installer offers (AHCI port 0, its size) and that `PROTECTED_SERIALS` stays empty for this
  machine. The bare-metal log sink would need its sealed header provisioned on this disk; that belongs to the
  installer run, not the first boot.
- If the unit is in IDE mode (T9), set SATA to AHCI before the installer run.

---

## 4. Prior-art survey

Licences and last commits checked on 2026-12-04 through the GitHub REST API and raw files.

### 4.1 Entropy for the seed path (OT-122)

| Candidate | Licence | Last commit (date, SHA) | Alive? | Fit for our `no_std` kernel | What we'd take |
|---|---|---|---|---|---|
| **jitterentropy-library** (smuellerDD/jitterentropy-library) | **BSD-3-Clause or GPL-2.0, at our choice** (`LICENSE`, `LICENSE.bsd`): we take BSD-3 | 2026-11-22, `fbbe36ed459a9f4eeb6caecfe66efe581a638fba` | Very active; Linux's in-tree jitter RNG; SP 800-90B documentation | Portable C; needs only a high-resolution timer (invariant TSC here) and memory | **Design and health-test parameters**: the repetition count test (RCT) and adaptive proportion test (APT) of SP 800-90B §4.4, the startup test, the memory-access noise loop. Exact constants from raw `src/jitterentropy-health.c`. Port to Rust; vendor nothing unless the port needs a table |
| Linux `drivers/char/random.c` (`try_to_generate_entropy`) | GPL-2.0 | Linux `007722b8` (2026-12-03) | Alive | — | **Principle only**: spin on the cycle counter while a timer interrupt fires, mixing until seeded |
| `rand_jitter` (rust-random/rngs) | MIT OR Apache-2.0 | 2026-11-18, `aeaa3f312f915fdf72f0d43af6a84197b079bf81` (0.6.1) | Alive | No health tests; its README says it is not suited for cryptographic use | **Nothing** |
| `jitterentropy-rs` | BSD-3-Clause OR GPL-2.0-or-later | 2026-11-30, `7dd9b85a57f31724490630361cc0236527b15b80` (0.1.1) | Very young; its README says it must not be used as a production entropy source | Looks `no_std`-capable; unvalidated | **Nothing now.** A cross-check for our port later |
| `getrandom` (rust-random) | MIT OR Apache-2.0 | 2026-11-30, `ca83fda92187b0ac1135e122064961e8f46e32a2` (0.4.3) | Alive | Userland bridge to our syscall | **Design**: its RDRAND backend refuses AMD below family 17h, and its self-test counts all-ones as a repeat (`src/backends/rdrand.rs`) |
| FreeBSD `random(4)` (Fortuna, `random_harvestq`) | BSD-2-Clause | 2026-12-04, `de89d4ab0773cc0b68ed191c2184621e2db060f6` | Alive | Pool design fits a kernel | **Design**: RDRAND is one harvested source among several; the loader-preloaded `/boot/entropy` cache |
| OpenBSD `rnd.c` + boot `mdrandom.c` | ISC / BSD | 2026-12-03, `aac78ac89d5fa22c5ee8a4bfd6ab7c9bfa852a0a` | Alive | Simple boot-seed model | **Design**: the bootloader loads a seed file and XORs in RDTSC folds and RDRAND (**XORed, never trusted alone**); the kernel says whether it got a good seed |
| **Limine entropy request** | BSD-2-Clause | limine `7166c8600f2aba95b4ea171f4cf4131515f8ea1e` (2026-11-28) | Alive | One request, returns u64 values | **Mix in, never credit.** Limine's `hw_entropy()` tries RDSEED, then **RDRAND with no self-test**, then the firmware RNG only for bytes RDRAND didn't fill, then a PCG seeded from RDTSC (`common/lib/rand.s2.c`). On this CPU that is cold-boot RDRAND: not independent of it |
| UEFI `EFI_RNG_PROTOCOL` | spec | — | — | Pre-ExitBootServices only; reached through Limine only when RDRAND fails | Nothing directly. Whether this Insyde firmware installs it is unknown |
| **AMD CCP v3 TRNG** in the PSP, `1022:1537` | hardware (Linux driver GPL, principle only) | — | — | **Present on every 80E3 probe (00:08.0).** Linux binds `0x1537` to `ccpv3` on BAR 2 (`L:drivers/crypto/ccp/sp-pci.c:555`); the TRNG is a 32-bit read at `TRNG_OUT_REG` = 0x00C, where 0 means not ready (`L:drivers/crypto/ccp/ccp-dev.h:42`, `ccp-dev.c:515`) | **A candidate independent hardware source.** Whether it is enabled at runtime on this firmware is unverified; probe it and run the same health tests on its raw output |
| Seed file on the boot medium | — | — | — | Read as a Limine module; must be rewritten before use, so it needs a writable medium the kernel can reach (xHCI socket, or the internal disk after install) | **Design, later**: credit only after a fresh seed is written back |
| TPM2 `GetRandom` | spec | — | — | No evidence of a TPM on this 2014 model | **Nothing** unless ACPI shows a `TPM2` table |

**Proposed seed design (to be detailed in the Phase 2 RNG PR and reviewed by Muse):**
1. **Credited sources:** our Rust port of jitterentropy's design over RDTSC, once its startup and continuous health
   tests pass; and the CCP TRNG if present, with the same health tests on its raw output.
2. **Mixed in, not credited, on AMD below family 17h:** RDRAND (after a CPUID check, a repeat and all-ones self-test,
   correct CF handling) and Limine's entropy values. On Intel and AMD ≥ 17h, RDRAND stays credited, as today.
3. **Conditioning:** all inputs are hashed into the existing SHA-256 seed mix (`rng/drbg.rs:104-121`) before the
   ChaCha20 DRBG; no change to the DRBG.
4. **Fail closed:** the DRBG is not seeded until 256 credited bits are collected. A permanent health-test failure
   disables that source with a `rng: source=… FAIL rct|apt` line. If no credited source remains, the kernel panics
   with a clear framebuffer message, as D6 requires today. It never runs on RDRAND or PCG output alone where RDRAND
   is not trusted.
5. **Kill-switch:** a feature (e.g. `rng-jitter-seed`) off ⇒ today's seeding bit for bit. The CPUID check and the
   all-ones rejection are OT-122's fixes and are on in both modes; they change only the failing cases (a #UD becomes a
   named panic; an all-ones word becomes a failed draw).
6. **Gate:** host KATs for each health test against fixed inputs (including a stuck source and an all-ones RDRAND),
   plus the rehearsal scenario (§5 item 3) booting the product RNG path on `-rdrand`, and a scenario where every
   source is disabled and the boot fails closed.
7. **Health state across retries and reseeds (review F1, #139).** One health-test state serves every attempt of a
   collection. An intermittent failure (RCT 90, APT 459) withholds that attempt's output, but testing goes on with
   the same counters, so a source that stays bad reaches the permanent cutoffs (RCT 180, APT 479) and stops the
   collection. Every APT observation counts toward its 512-sample window, failing ones included. **Nothing carries
   across reseeds:** each collection starts fresh. A permanent failure has already failed closed by then, and a source
   that recovered is tested anew from its start-up test. The collector loop is pure code (`seed_logic::collect_jitter`),
   host-tested through its retry path.
8. **Threat model: what the jitter source does not defend against (security read 487, item 2).** An attacker who
   controls the CPU's timing environment can make the jitter source look healthy while predictable. A hostile
   hypervisor is the main case: it can present a steady, scripted TSC. The health tests catch stuck and heavily biased
   timers, not a well-designed deterministic one; a stream like `1,2,1,2,…` passes them (review 486's qualification
   limit). **This is outside the threat model.** A hypervisor that controls timing can also read the seed and the DRBG
   state straight out of guest memory, so no in-guest entropy source protects against it. On bare metal (the 80E3),
   the timing environment is the CPU's own. The H = 1/3 bit per sample figure is upstream's design floor, not a
   measurement of our loop on this CPU; a measurement on the 80E3 is a follow-up, before shipping long-term
   post-quantum secrets (OT-129).
9. **The kill-switch build credits RDRAND on pre-Zen AMD (accepted, PM 2026-12-04).** With `rng-jitter-seed` off, the
   seed comes from RDRAND as it did before OT-122, now with the CPUID check and the all-ones rejection. That is the
   previous behaviour, kept so the kill-switch is the previous layer. The product image builds the new path, which
   never credits RDRAND below family 17h.

### 4.2 EHCI (Phase 2 item 4)

| Candidate | Licence | Last commit (date, SHA) | Alive? | Fit | What we'd take |
|---|---|---|---|---|---|
| Haiku `src/add-ons/kernel/busses/usb/ehci.cpp` | MIT | 2026-12-03, `aa1a2e466a7cdba963e6fa29cc35819f5d2b44b0` | Alive | Small, hobby-OS shaped. **Closest fit** | **Design, and code where useful** (MIT, vendorable under `third_party/`): init sequence, root-hub handling, periodic schedule, split transactions |
| FreeBSD `sys/dev/usb/controller/ehci.c`, `ehci_pci.c` | BSD-2-Clause | 2026-12-04, `de89d4ab0773cc0b68ed191c2184621e2db060f6` | Alive | Mature; tied to the usb(4) framework | **Design reference**: handoff, QH/qTD layout, TT handling. No dummy-QH quirk for `7808` (we add it, E1) |
| OpenBSD `sys/dev/usb/ehci.c` | BSD-2 / ISC | 2026-12-03, `aac78ac89d5fa22c5ee8a4bfd6ab7c9bfa852a0a` | Alive | Compact, readable | **Design** |
| NetBSD `sys/dev/usb/ehci.c` | BSD-2 | 2026-12-03, `043aa5f2eb7bc617eb9f360f0804f721cf1ec840` | Alive | The common ancestor | Read for history |
| SerenityOS `Kernel/Bus/USB/EHCI` | BSD-2-Clause | 2026-12-02, `7bfaa8171d0059a6e7bb8c6481f2e828330a6dd1` | Alive, but its EHCI is a stub | Low | Register layout only |
| Redox `drivers` | MIT | 2025-11-29, `20ffe4d7f4a85b7cc1f59495d7e6e355fed4cb06` | Alive | xHCI only | Nothing |
| crates.io `ehci` / `ohci` | — | searched 2026-12-04 | No host-controller crate exists | — | Nothing; writing our own is justified |
| Linux `drivers/usb/host/ehci-*.c`, `pci-quirks.c` | GPL-2.0 | `007722b8` | Alive | — | **Principle only**: traps E1, E2, E5, E8 |
| U-Boot `drivers/usb/host/ehci-hcd.c` | GPL-2.0+ | not fetched | Alive | — | Principle only: a minimal polled design for bring-up |
| Intel **EHCI 1.0** spec (+ 1.1 addendum) | Intel royalty-free | 2002 | Final | Normative | The authority for E5–E7. URL from search; to be fetched raw for the build |
| OHCI 1.0a spec | — | 1999 | Final | **Not needed on this laptop** (no OHCI) | Skip unless another target needs it |

**QEMU for the EHCI gate:** QEMU's `-device usb-ehci` (and `ich9-usb-ehci1`) models EHCI. To match this board, put a
`usb-hub` on the EHCI bus and the test stick and a `usb-kbd` behind it, so the gate exercises hub enumeration (E3) and
split transactions (E4). QEMU's EHCI uses Intel IDs, so the `7808` dummy-QH rule (E1) is proven by a host KAT, not
by QEMU. *(Device lines not yet booted.)*

### 4.3 Other candidates considered
- **AMD IOMMU (AMD-Vi):** not applicable. This firmware publishes no IVRS table and no IOMMU function.
- **RTL8111/8168 Ethernet:** not on the boot path; no driver. A network adapter, if a run needs one, goes on the xHCI
  socket (through a hub).

---

## 5. Phase 2: proposed fixes, in order

1. **OT-122 + the seed path** (§4.1). CPUID check, all-ones rejection, jitter source with SP 800-90B health tests,
   CCP TRNG probe, fail closed. Host KATs; the product-RNG boot passes on a no-RDRAND AMD-like model and fails closed
   with every source off. **Review: Muse (RNG security, Claude-authored).** Not a first-boot blocker here, but first
   because it is the one already approved and security-relevant.
2. **Intel-assumption and visibility fixes, one small PR per class**, each with a scenario or KAT that would have
   caught it:
   - (a) **Framebuffer:** log `fb: WxH pitch bpp masks` before the bpp assert; honour the colour masks instead of
     assuming BGRX. KAT on the swizzle. *Review: GPT-6-Luna.*
   - (b) **HPET 32-bit accessors** (two 32-bit reads with a hi/lo/hi check on a 64-bit counter; 32-bit reads for caps
     and config), as Linux does. Host KAT on the read logic. *Review: GPT-6.1-Sol (timer).*
   - (c) **PS/2 AUX mouse** (the touchpad in standard PS/2 mouse mode). With one xHCI socket this is the cheapest way
     to get a pointer. It is a small new driver, so it carries its own trap-mining (Synaptics/Elantech in PS/2
     fallback, i8042 AUX enable ordering) and the I-14 note (no DMA). *Review: GPT-6-Luna.* **This is a new item not
     in the dispatch; PM to confirm scope.**
   - (d) **Storage visibility:** log every mass-storage-class PCI function, including IDE mode (`1022:7800`), with
     the hint to set AHCI in setup. Whether to also port Linux's class-rewrite quirk is a later choice; the setup
     switch is enough for this machine. *Review: GPT-6-Luna.*
   - (e) Max-leaf guards for the two unguarded CPUID reads (row 7). Trivial; can ride with (a).
3. **The rehearsal scenario.** Boot the product kernel under TCG on a CPU model built from §1.6:
   `-cpu qemu64,vendor=AuthenticAMD,family=22,model=48,stepping=1,+sse4.1,+sse4.2,+popcnt,+movbe,+aes,+pclmulqdq,+xsave,+avx,+f16c,+bmi1,+lahf-lm,+abm,+sse4a,-rdrand,-x2apic`
   (to be tuned against the QEMU version on the runners), `-smp 4 -m 6G`, run to the desktop. Two variants: `-rdrand`
   (exercises the seed path) and `+rdrand` (matches the silicon). Deterministic on every runner, and it needs no
   host CPU feature because TCG emulates it all. *If TCG's desktop path is too slow for the budget, the scenario
   stops at the first desktop frame.*
4. **EHCI** (§3.3, §4.2): EHCI only, no OHCI; hub enumeration and split transactions; dummy-QH frame list; BIOS
   handoff with SMI disable; everything in the fenced arena. Mass storage, HID and the USB Ethernet path on the
   USB 2.0 sockets. Gate: a QEMU scenario with an EHCI-only bus and a hub. *Review: GPT-6-Luna, or GPT-6.1-Sol if it
   touches shared USB core paths.*
5. **Progress-console visibility** (can ride with the PRs above where it fits): a `cpu:` line at boot (vendor,
   family/model/stepping, the feature bits of §1.6); `usb-summary` lists EHCI controllers found but not driven;
   boot-model preload prints periodic progress with the matmul path; the `pci:` storage line from 2(d).

**Rehearsal finding R1 (from the Phase 2 RNG PR's local boots, 2026-12-04).** Under QEMU 8.2 TCG,
`-cpu qemu64,+xsave,+avx` **without `+xsaveopt`** stops silently after Limine loads the modules: the kernel prints no
line. `+xsave` alone, `+avx` alone, and `+xsave,+avx,+xsaveopt` all boot. Nothing in `kernel/src` keys on XSAVEOPT, so
the hang is in the bootloader or before the kernel's first serial line. The A8-6410 reports XSAVEOPT
(CPUID 0xD.1 EAX = 1, §1.6), so the silicon is not in this case and the RNG boot cases use `+xsaveopt`. The rehearsal
PR (item 3) runs the XSAVE/AVX combinations down to the cause.

**The CCP TRNG** (§4.1) is not in the first RNG PR: PCI enumeration runs after `rng::init`, so it joins at the first
reseed in its own follow-up PR, with the same health tests on its raw output.

For the **first run**, items 1, 2(a), 2(d) and 5 matter most; the runbook (Phase 3) names the xHCI socket, so the
first boot doesn't depend on item 4.

---

## 6. Open questions

**Decided — RDRAND credit (J.c., 2026-12-04).** Go with the recommendation: on AMD families below 17h, RDRAND is
mixed into the seed but **not credited**. The seed rests on the jitter source (and the CCP TRNG once it is wired in),
and the kernel fails closed if those fail their health tests (trap T16). The policy is one constant,
`RDRAND_CREDIT_PRE_ZEN_AMD` in `kernel/src/rng/seed_logic.rs`; there is no fallback that credits RDRAND.

**For the PM:**
- Scope check on 2(c), the PS/2 mouse (not in the dispatch).
- The AMD BKDG 52740 and the EHCI 1.0 spec could not be fetched from the container; the EHCI build needs the spec
  from a raw source.

**For the first run (logistics, not decisions):** a small USB hub for the one xHCI socket (stick + keyboard or mouse)
would make the first run less dependent on Phase 2 item 2(c).

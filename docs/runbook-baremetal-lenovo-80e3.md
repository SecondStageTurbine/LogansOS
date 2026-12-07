<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Runbook — bare-metal runs on the Lenovo 80E3 (G50-45, AMD A8-6410)

**Status:** operational runbook (Seat K, OT-123 Phase 3). **Created:** 2026-12-04.
**Knowledge pack:** `docs/THINK-2026-12-04-lenovo-80e3-bringup.md`. Its §1 has the hardware, §3 the trap bank
(T1–T16) that this runbook's "What the screen means" section reads against.

This is the access, boot and evidence procedure for every bare-metal run on the Lenovo. It has the same shape as
`docs/runbook-baremetal-zenbook-s14.md`: no serial port, so **photos of the screen are the evidence**.

## The target

| | |
|---|---|
| Machine | Lenovo G50-45, machine type 80E3 (2014; Insyde H2O UEFI 2.31) |
| CPU | AMD A8-6410 APU: family 16h model 30h, 4 cores, xAPIC only, RDRAND present but not credited (J.c., 2026-12-04) |
| Memory | 6 GB (4 + 2), about 5 GB usable (1 GB graphics carve-out) |
| Graphics | Radeon R5. GOP framebuffer only; we don't drive the GPU |
| IOMMU | **None**: no DMAR or IVRS table. Under J.c.'s rule of 2026-12-04 (CLAUDE.md, I-14), drivers run DMA inside the fenced DMA arena only, and the OS says so once in the boot log and Settings ("this machine can't isolate devices from memory"). The full I-14 guarantee isn't claimed on this machine |
| Display | 15.6" 1366×768 (GOP pitch 5632 bytes = 1408 px) |
| Internal disk | SATA on the FCH (`1022:7801` AHCI, or `1022:7800` if the firmware is in IDE mode). **May be overwritten** (J.c., 2026-12-04), but only by the installer run, never by the first boot |
| Keyboard, touchpad | PS/2 on the EC (i8042). The touchpad works as a plain PS/2 mouse (`ps2-mouse`, PR #143) |
| USB | **One USB 3.0 socket on xHCI: the only one we drive.** The two USB 2.0 sockets are on EHCI, which we don't drive yet (OT-123 Phase 2 item 4) |
| Serial | None |
| Boot medium | A USB stick in the **USB 3.0 socket** |

## Before the first run: what must be on `main`

The image is built from `main`. For the first run, these OT-123 PRs should have landed (each one closes a trap or
names its cause on screen):

| PR | What it gives the first run |
|---|---|
| #139 | The seed path. Without it, the product image seeds from RDRAND alone (works on this CPU at cold boot) |
| #140 | The `cpu:` and `fb:` lines |
| #141 | The storage line (names an IDE-mode SATA controller) |
| #142 | HPET accessed 32 bits at a time |
| #143 | The touchpad as a mouse |
| #144 | CPUID max-leaf guards |
| #145 | `usb-summary` names the EHCI controllers it doesn't drive |
| #163 | The USB host seam (the EHCI work below needs it; on its own it changes nothing on screen) |
| #171 | `dma: isolation=no-iommu …` and the no-IOMMU notice |
| #168, #169, #170 | EHCI: the USB 2.0 sockets, the hub behind them, USB keyboards and mice there. Only in the `--usb-ehci` image (below) |

An image without some of them still boots. It just shows less, as the trap bank says.

## HARD RULE: the first boot writes nothing to the internal disk

The write guard (`GuardedDevice`, PR #85/#88) is on in every image. The internal disk ships with Windows (or
whatever the previous owner left), so its partition table protects every byte, and the first boot can't write it.
The screen says so if anything tries: `block: WRITE REFUSED device=N … table=gpt …`. That's expected (trap T14).

**The internal disk becomes a target only through the installer**, later, after the USB boot works. See
*The installer run* below.

## Firmware settings (once, with the machine off)

Open setup: with the machine **off**, press the **Novo button**, a pinhole on the left side near the power jack
(*search-only* source), then choose **BIOS Setup**. Or press **F2** (or **Fn+F2**) at the Lenovo logo.

| Tab | Setting | Set to | Why | Undo |
|---|---|---|---|---|
| Security | **Secure Boot** | **Disabled** | Limine is unsigned (trap T2) | Set back to Enabled |
| Boot | **Boot Mode** | **UEFI** (not "Legacy Support") | We boot UEFI/GOP only (trap T3) | As found |
| Boot | **USB Boot** | **Enabled** | — | As found |
| Configuration | **SATA Controller Mode** (if offered) | **AHCI** | IDE mode means we see no disk (trap T9); only matters for the installer run | As found |

**Write down every setting as you found it** before changing it, so it can be undone exactly.

## Preparing the stick (on the PL's PC)

1. Build the **Lenovo run image** from `main`: the product image (`desktop` and the product extras, the same as
   the Zenbook's) plus the named extras below. The exact command:

       cargo xtask iso --with-model <neom> --usb-ehci

   This produces `boot/neoplutarch.iso`. `<neom>` is the same model file the Zenbook runs use.

   | Extra | Flag | Why | Without it |
   |---|---|---|---|
   | `usb-ehci` | `--usb-ehci` | The two USB 2.0 sockets, the card reader, the webcam and Bluetooth sit behind EHCI and its rate-matching hub (EHCI THINK, E1–E3) | The image still boots from the USB 3.0 socket; the USB 2.0 sockets stay `present, NOT driven` |

   `usb-ehci` stays out of the product default until this machine proves it on silicon (merge bar vs acceptance
   bar). `dma-isolation` (the notice) is already in `desktop`. The EHCI PRs (#168–#170) are on `main`, so
   `--usb-ehci` builds; xtask refuses a flag it doesn't know, so a typo fails the build instead of quietly
   leaving EHCI out.

   **Write down the image's identity** for the run record: `git rev-parse --short HEAD` (the `main` commit) and
   `sha256sum boot/neoplutarch.iso` (or `Get-FileHash` on Windows), and which command was used. The kernel's own
   build id prints before the progress console starts, so it isn't on the screen yet (a one-line follow-up will
   put it on the `cpu:`/`fb:` lines; #140 has landed, the follow-up hasn't).
2. Write it to the stick as a raw image: Rufus in **DD image mode**, or `dd if=neoplutarch.iso of=/dev/sdX bs=4M
   conv=fsync` on Linux. **Check the target is the stick**, by its size, not the PC's own disk.

## Booting the run (the PL, at the laptop)

1. Power the laptop **off** fully.
2. Put the stick in the **USB 3.0 socket**. It's normally the blue one; reviews put it on the left
   (*search-only*). If unsure, try one socket, and if the screen's `usb-summary` shows the stick isn't on xHCI,
   move it.
3. Nothing else needs plugging in: the keyboard and touchpad are built in. If you add a USB keyboard or mouse,
   it must go **into the same USB 3.0 socket through a small hub**, since that's the only socket we drive. The
   kernel loads everything it needs from the stick into memory at boot, so the stick may come out after the
   desktop is up and the socket can take a mouse instead.
4. Power on and press **F12** (or **Fn+F12**) at the Lenovo logo for the boot menu, or Novo → **Boot Menu**.
   Choose the stick's **EFI** entry.
5. **Let it run to the end** (the desktop, or a stop), and don't interrupt it. Then take the photos below.
6. Power off, remove the stick, and undo the firmware settings if the laptop must go back to how it was.

## What to photograph, and when

The fb progress console mirrors every kernel line to the screen from just after memory init. The newest line
is the one directly above the blank row. Take a sharp, straight-on photo of the whole screen, plus a closer one
of the area around the blank row if the text is small.

1. **Wherever the run stops**, whether at the desktop, a panic screen or a hang. This is the main photo.
2. **Early-boot identity**, if the run stops before the desktop. These lines come first, and the photo of the
   stop usually still shows them; if they've scrolled off, say so:
   - `cpu: vendor=AuthenticAMD family=0x16 model=0x30 stepping=1 … x2apic=0 tsc-deadline=0 rdrand=1 …`
   - `fb: 1366x768 pitch=5632 (1408 px) bpp=32 … layout=xrgb8888` (or `1024x768`, or whatever GOP gave)
   - `rng: cpu=amd family=0x16 rdrand=ok credited=false jitter=ok … attempts=1`
   - `cpu: x87 pointers leak_expected=1 leak_seen=… fnstenv=… fop=… wide=… fninit_clears=… fldenv_clears=… scrub=…`
     (it is printed before the console starts, and drawn again right after the `cpu:`/`fb:` identity lines; with the x87 pointer scrub,
     CP-117). **Photograph this line on every run until it's recorded once**, whether or not the run stops: QEMU
     can't stand in for the silicon here, so this photo is the only evidence of what the A8-6410 does.
3. **The corner overlay** (bottom left, from the freeze watchdog). It's redrawn once a second from a second CPU.
   - If the progress console seems stuck on one line, photograph the corner **twice, about 10 s apart**.
   - `t=` and the weight index moving between the two photos means **slow, not hung** (trap T12, typically the
     boot-model preload).
   - Both frozen means a real hang.
4. **The `usb-summary:` block**, just before the desktop takes the screen. It names the xHCI socket's device and
   every EHCI controller that is `present, NOT driven`.
5. **The `i8042:` lines**: the keyboard's, and the touchpad's `i8042: aux port2=… reset=… id=… report=… live=…`.
6. At the desktop: whether **the touchpad moves the pointer** and **the keyboard types**, by eye. A photo of the
   pointer moved off-centre is enough.

### The x87 pointer line: what the photo of it must show

Copied word for word from relay 711's RETURN (`Plans/RETURN-2026-12-07-fxsave-scrub-recheck2-depak.md`, section 4).

The line is one logical line (it may wrap; photograph the whole line, and the line below it):

```
cpu: x87 pointers leak_expected=<0|1> leak_seen=<0|1> fnstenv=<ok|unusable> fop=<seeded|untested> wide=<fxsave64|unobservable> fninit_clears=<0|1> fldenv_clears=<0|1|-> scrub=<none|fninit|fldenv>[ UNVERIFIED]
```

When the scrub is unverified, the *next* line is the separate warning:

```
WARNING: x87 pointer scrub UNVERIFIED: the self-test did not see it clear the pointers; another thread's x87 pointers may be visible
```

| Case | What the photo must show | Reading |
|---|---|---|
| **Clean, no scrub needed** (e.g. Intel, or AMD with XSaveErPtr) | `leak_expected=0 leak_seen=0 fnstenv=ok fop=<seeded\|untested> wide=<fxsave64\|unobservable> … scrub=none`; no `UNVERIFIED`, no WARNING | The CPUID prediction and the self-test agree there is no leak, so no scrub is published. On the A8 this is *not* the expected line (`leak_expected` should be 1); if seen, record it as a surprise. |
| **Leaking-and-scrubbed** (the 80E3's expected case) | `leak_expected=1 leak_seen=1 fnstenv=ok fop=<seeded\|untested> wide=<fxsave64\|unobservable>` and either `fninit_clears=1 fldenv_clears=- scrub=fninit` (the expected first choice) or `fninit_clears=0 fldenv_clears=1 scrub=fldenv` (FNINIT failed, FLDENV verified). No `UNVERIFIED`, no WARNING. | `leak_seen=1` is the expected leak and proves the test has power. `fninit_clears=1` (or `fldenv_clears=1`) says the chosen scrub left the pointers at zero in the checked view. **For a full-width verdict the photo must also show `wide=fxsave64`.** If `wide=unobservable`, only the low 32 bits were checked; that is a low-32 verdict, not a full 64-bit one, and must be reported. `fop=untested` means FOP clearing was not measured; `fop=seeded` means it was covered. |
| **UNVERIFIED** | `… fninit_clears=0` and `fldenv_clears=<0\|->`, `scrub=fninit`, the report line ends ` UNVERIFIED`, and the next line is the `WARNING: x87 pointer scrub UNVERIFIED: …` line. | No scrub was seen to clear the pointers. The code still publishes FNINIT (fail closed, per the vendor manuals), but another thread's x87 pointers may be visible; record and report. `fnstenv=unusable` means nothing could be measured, so `leak_seen=0` then means "not measured", not "no leak". |

## What the screen means (boot order)

| Stage on screen | Normal | If it goes wrong, look for | Trap |
|---|---|---|---|
| Nothing after the boot menu | — | Secure Boot on; stick not a raw image; legacy mode chosen | T2, T3 |
| `limine:` lines, then nothing | Kernel lines follow at once | A hang here is before the kernel's first line: photograph it | R1 (QEMU only so far) |
| `cpu:` / `fb:` | As above | `layout=OTHER` (wrong colours, boot goes on); a smaller mode than 1366×768 (fine) | T4, T6 |
| `cpu: x87 pointers …` | `leak_expected=1 leak_seen=1 fnstenv=ok fninit_clears=1 fldenv_clears=- scrub=fninit` | Boot goes on whatever it says; record the whole line. `fop=untested`: this part didn't record FOP for the seed, so FOP clearing wasn't measured. `wide=unobservable`: the 64-bit view couldn't be read, so only the low 32 bits were checked. `scrub=fldenv`: FNINIT didn't verify; fine only with `wide=fxsave64`, otherwise report it. A `WARNING: x87 pointer scrub UNVERIFIED` line below it: no scrub was seen to clear the pointers, so another thread's x87 pointers may be visible; report it. `fnstenv=unusable`: nothing could be measured (`leak_seen=0` then means "not measured"). `leak_expected=1 leak_seen=0`: the part restored the pointers despite the CPUID bit; record it | CP-117 |
| `rng:` | `jitter=ok … credited=false` | **`rng: FAIL-CLOSED at init: … jitter=FAIL <test> count=<n>`**, then the panic screen. By design the laptop doesn't boot. The photo of those two lines is the whole diagnosis | T5, T16 |
| `apic: mode=xAPIC`, `smp: AP cpu_id=1..3 ready`, `AP ready-barrier cleared (3/3)` | Four CPUs | An AP missing or a hang after `starting AP n` | T8 |
| `timer: hpet at 0xfed00000 hz=14318179 counter=32-bit`, `tsc rate=… source=hpet checked=acpi-pm … (within 5%)`, `LAPIC tick mode=periodic` | | `implausible period`, `rate MISMATCH`, `demoting`, `NO TICK SOURCE` | T7 |
| `pci: AHCI controller …` or `pci: storage controller … IDE (legacy) mode - not driven; set SATA mode to AHCI` | AHCI | The IDE line means: set AHCI in setup before the installer run | T9 |
| `i8042: aux … live=true`, `i8042: present=yes … kbd=Ack` | Both | `live=false` with a reason (`absent`, `self-test-timeout`, …): no touchpad, keyboard fine | T10, T11 |
| `BOOTMODEL preload … stage=start` … `ok=true … ticks=` | Can take a while (scalar code on this CPU) | Corner overlay frozen = hang; moving = wait | T12 |
| `block: WRITE REFUSED … table=gpt` | Expected on the first boot | — | T14 |
| `dma: isolation=no-iommu dmar=false ivrs=false iommu_pci=false …`, then `NOTICE: this machine can't isolate devices from memory (no IOMMU): device DMA runs in the fenced arena only` | Both, once (#171) | `isolation=iommu-not-driven` or `tables-unreadable`: the firmware tables or a PCI function aren't what the table at the top says. Photograph the `dma:` lines | — |
| `usb-summary:` | The stick on xHCI root port 1; `machine dma isolation=no-iommu`. Without `--usb-ehci`: `ehci … present, NOT driven` twice | `keyboard=none mouse=none` is fine (built-in PS/2 is not USB) | T1 |
| `ehci:` (the `--usb-ehci` image) | Per controller: `found … companions=0`, `handoff … smi=off`, `running … frame_list=dummy-qh(all 1024)`, then `port 1 hub … 0438:7900 ports=4 …`. A stick in a USB 2.0 socket: `… hub N port P address A high-speed …`; a USB keyboard or mouse: `… low-speed (split) …` / `full-speed (split)` | `… would not run`, `… schedules would not start`, `… reset did not enable the device (status=…)` or `… enumeration failed: <reason>`: photograph the `ehci:` lines | EHCI trap bank E1–E9 |
| The desktop | | Pointer doesn't move: photograph the `i8042: aux` line | T11 |

**T17 (new): the pinned desktop resolution.** The product image asks Limine for 1920×1080, and this panel's GOP
probably doesn't offer it. I expect Limine to fall back to its automatic choice, and the desktop sizes itself from
the real framebuffer (`SYS_FB_OUTPUT_QUERY`). The `fb:` line shows what was set. If the picture is cropped,
stretched or blank while the progress console was fine, that's this trap: photograph it.

## Dry run: the first boot, stage by stage

The first run is **conclusive whether it boots or not** when the photos tell which stage it reached and why it
stopped there. Walk this list before the run, and keep it open during it. Each stage names what its photo should
show. A stage that doesn't appear is the stop. The **last stage reached** plus **the line on screen at the stop**
is the result.

**Before power-on (no photos):**
- [ ] Firmware settings recorded as found, then set as in the table above.
- [ ] Image identity written down: the `main` commit, the ISO's SHA-256, and the command (with or without
      `--usb-ehci`).
- [ ] The stick is in the **USB 3.0 socket**. A USB keyboard or mouse goes in only through a hub on that socket,
      or (in the `--usb-ehci` image) in a USB 2.0 socket.

| # | Stage | Photo | Pass looks like | A stop here means | Trap |
|---|---|---|---|---|---|
| 1 | Boot menu | Only if the stick isn't listed | The stick's **EFI** entry is listed | Secure Boot on, legacy mode, or a stick not written as a raw image | T2, T3 |
| 2 | Limine | Only on a stop | Limine's screen, then text within a few seconds | A hang before the kernel's first line | R1 |
| 3 | First lines on screen | **Yes, always** (the identity photo) | `fb-progress: on 1366x768 …`, `cpu: vendor=AuthenticAMD family=0x16 model=0x30 …`, `fb: 1366x768 pitch=5632 …` | A blank or garbled screen after Limine: the framebuffer (T4/T6), or a hang before the console started | T4, T6, R1 |
| 4 | Entropy | On a stop | `rng: cpu=amd family=0x16 rdrand=ok credited=false jitter=ok …` | `rng: FAIL-CLOSED at init: … jitter=FAIL <test> count=<n>` and the panic screen. **Correct behaviour, by design**; the two lines are the diagnosis | T5, T16 |
| 5 | DMA isolation | **Yes** | `dma: isolation=no-iommu dmar=false ivrs=false iommu_pci=false`, then the `NOTICE:` line | Another `isolation=` value: photograph it (see the table above) | — |
| 6 | Boot CPU and storage | On a stop | `apic: mode=xAPIC …`; `pci: AHCI controller …` or the `IDE (legacy) mode` line | A hang in the APIC or PCI scan | T8, T9 |
| 7 | USB and keyboard | On a stop | xHCI found and the stick on it; `i8042: present=yes … kbd=Ack`; `i8042: aux … live=true` | `live=false (reason)` is not a stop: the boot goes on without the touchpad | T1, T10, T11 |
| 8 | Other CPUs | On a stop | `smp: AP cpu_id=1..3 ready`, `AP ready-barrier cleared (3/3)` | An AP missing, or a hang after `starting AP n` | T8 |
| 9 | Timer | On a stop | `timer: hpet … counter=32-bit`, `tsc rate=… (within 5%)`, `LAPIC tick mode=periodic` | `implausible period`, `rate MISMATCH`, `demoting`, `NO TICK SOURCE` | T7 |
| 10 | Model preload | **The corner, twice, about 10 s apart**, if the console sits still | `BOOTMODEL preload … stage=start`, later `ok=true …` | Corner `t=` frozen in both photos: a hang. Moving: slow, wait | T12 |
| 11 | USB summary | **Yes** | `usb-summary:` block: the stick on xHCI; `machine dma isolation=no-iommu`; EHCI `present, NOT driven` (or, with `--usb-ehci`, the `ehci:` lines: hub `0438:7900 ports=4`, then devices in the USB 2.0 sockets) | — | T1 |
| 12 | Desktop | **Yes**, plus one of the pointer moved off-centre | The desktop at the panel's resolution; the touchpad moves the pointer; the keyboard types | Cropped, stretched or blank while the console was fine: T17. Pointer doesn't move: photograph the `i8042: aux` line | T11, T17 |

**Reading the result:**
- **It booted:** stage 12 passed. Record the run with photos 3, 5, 11 and 12.
- **It stopped:** the last stage that passed, the stop photo (the newest line is just above the blank row), and
  photo 3. Each stop above names a trap, so the next build targets that trap.
- **A stop the table doesn't name:** that's new knowledge, not a failed run. Photograph the screen, the corner
  overlay twice, and the stage-3 lines if they're still visible. It becomes a new trap row.
- Photos of a stop are enough. Don't reboot to "try again" before they're taken: a second boot can stop
  somewhere else and hide the first stop.

**What to send back:** the photos named above, the image identity (commit, SHA-256, command), the firmware
settings as found, and which socket the stick was in. The Seat K PR that reads them fills in the run record
below.

## The installer run (later, after the USB boot works)

J.c. (2026-12-04): this laptop's internal disk may be overwritten. It's our first real target for the installer and
the disk-write tests.

- **Set SATA to AHCI in setup first** (if the first boot showed the IDE line).
- **The write guard stays on.** The internal disk becomes writable only through the installer's own claim (OT-87,
  `kernel/src/drivers/block/install_claim.rs`):
  - the installer lists the disks it found;
  - you pick the internal disk (AHCI port 0; check its size against the laptop's disk, never the stick);
  - the installer claims it and writes the new partition table and NeoFS volume.
  - After that, the guard's partition rule makes only the LogansOS partition writable.
  - No guard setting changes, and `PROTECTED_SERIALS` stays empty for this machine.
- The installer image and its exact steps are a separate dispatch. This runbook gets that section once the first
  USB boot has passed.

## Recording a run

Add a row below in the PR that reads the run's photos.

| Date | Image (main commit) | Stops at | Trap matched | Notes |
|---|---|---|---|---|
| | | | | |

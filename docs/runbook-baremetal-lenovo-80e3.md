<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Runbook — bare-metal runs on the Lenovo 80E3 (G50-45, AMD A8-6410)

**Status:** operational runbook (Seat K, OT-123 Phase 3). **Created:** 2026-12-04.
**Knowledge pack:** `docs/THINK-2026-12-04-lenovo-80e3-bringup.md`. Its §1 has the hardware, §3 the trap bank
(T1–T16) that this runbook's "What the screen means" section reads against.

This is the access, boot and evidence procedure for every bare-metal run on the Lenovo. It has the same shape as
`docs/runbook-baremetal-zenbook-s14.md`: no serial port, so **photos of the screen are the evidence**.

## At the machine: the one-page checklist (first network run)

Everything below this page is the reference. At the laptop this page is enough. It assumes the PM has sent the
link to the **Lenovo run image** workflow run, and the firmware is already set (**Firmware settings**, below).

**Bring**
- [ ] The USB stick, written from that run's `neoplutarch.iso`, with the SHA-256 checked against `RUN-IMAGE.txt`
      (**Preparing the stick**).
- [ ] `RUN-IMAGE.txt` (its `main commit` is the `build: id=` line on screen).
- [ ] The USB Ethernet adapter (AX88179), a small USB hub, an Ethernet cable, and a free port on the router.
- [ ] The charger: **run on mains power** the whole time.
- [ ] A phone for photos, and for a video as backup.

**Each boot**
1. Laptop off. Set up the rung (below), cable to the router, adapter's link light on.
2. **Start a video** of the screen, then power on. **F12** (or Fn+F12) → the stick's **EFI** entry.
3. Don't touch anything until the screen stops scrolling. The first lines (`build: id=…`, `cpu:`, `pci: network …`)
   scroll away fast; the video catches them.
4. **The screen holds twice, up to 30 s each, just before the desktop.**
   - Hold 1 ends with `usb-summary: NO keyboard or mouse …`: press **Shift** (or wait).
   - Hold 2 ends with `i2c-hid: holding this screen 30 s for a photo (press Shift to continue)`. **Photograph the
     whole screen now, in the first few seconds.** It shows the `usb-summary:` block and the `net-summary:` lines.
     Then press Shift. (`TOUCHPAD NOT WORKING` on that screen is expected on this laptop.)
5. At the desktop, photograph it. Stop the video.
6. Read the first `net-summary: eth0 status=…` line on your hold-2 photo, and use the table to pick the next step.

**The ladder** (try rung 1 first; move only as the table says)

| Rung | Setup |
|---|---|
| 1 | The hub in the **USB 3.0 socket** (the blue one), holding **both** the stick and the adapter |
| 2 | The adapter **directly in the USB 3.0 socket**, the stick in a **USB 2.0 socket**. If the F12 menu doesn't list the stick there, this rung is out: go to rung 3 |
| 3 | Boot the last rung again; if it says the same, try another router port or cable once more |

| The hold-2 photo says | On rung 1 | On rung 2 | On rung 3 |
|---|---|---|---|
| `status=lease` | **Done.** Send everything back | **Done** | **Done** |
| `status=no-device`, and **no** `net-summary: usb … vid=0b95` line | Rung 2 | Stop: send the photos | Stop |
| `status=no-device`, with a `net-summary: usb … vid=0b95 … claimed=none` line | **Stop**: the adapter was seen but not bound. Send the photos | Stop | Stop |
| `status=no-link` | Check the cable and the link light, then rung 3 | Rung 3 | Stop |
| `status=no-lease … offers=0` | Rung 3 | Rung 3 | Stop |
| `status=no-lease`, `offers` above `acks` | Rung 3, on a different router port | Rung 3 | Stop |

"Stop" means that's the evidence for the next image: no more boots are needed.

**A USB endpoint halt is not the router (B-23).** On `status=no-lease`, compare `tx_complete` with the attempt count
(the N in `dhcp_attempts=N/4`), and look in the video for a `cdc-ecm: bulk-in completion code=` or
`cdc-ecm: bulk-out completion code=` line. If `tx_complete` is lower than N, or either line is there, the adapter's
USB pipe halted: note it, and don't change router ports for it. A second boot, or unplugging and replugging the
adapter before it, may clear it.

**Send back**
- [ ] Every photo and video, named or noted by boot (boot 1 rung 1, boot 2 rung 2, …).
- [ ] At least once: a sharp photo (or a clear video frame) of the `pci: network …` lines from early in the boot.
      They name both network chips, and the Wi-Fi card's `subsys=0x17aa:0x…` tells whether it has one antenna or
      two (OT-131). They come early, with the other `pci:` lines; if the video is blurred there, say so.
- [ ] For each boot: which socket held the stick, which held the adapter, whether the hub was used, whether the
      adapter's link light was on, and which router port.
- [ ] The `main commit` and `ISO SHA-256` from `RUN-IMAGE.txt`, and the firmware settings as you found them.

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
| #140 | The `cpu:` and `fb:` lines (the `build:` line before them comes with the run-image workflow's PR) |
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

The write guard (`GuardedDevice`, PR #85/#88) is on in every image. **What protects a disk is the absence of our
own sealed markers, not its partition table**, so a blank or wiped disk is as safe as one with Windows on it.

This laptop's disk is a 1 TB spinning hard disk with no operating system on it (the seller's sheet, 2026-12-13).
From the code at `main`:

- **A device's writes are judged once, from its contents** (`write_guard_logic::judge`,
  `kernel/src/drivers/block/write_guard_logic.rs:524-617`). A write reaches the driver only inside an extent one of
  three sealed markers claims:
  - a NeoFS superblock: magic plus a BLAKE3 seal (`:531-556`, `:162-163`);
  - a `NEO_LOG_v1` log-sink header: magic, version 3, BLAKE3 seal (`:558-571`, `:184-188`);
  - a valid scratch sector at the disk's end (`:573-582`).

  The partition table only takes claims away (`:585-611`), never adds one. A blank, wiped or foreign disk carries
  none of the three, so it has no claim, `writes_allowed()` is false (`kernel/src/drivers/block/mod.rs:466-468`),
  and every write is refused:
  - `write_block` asks `write_allowed` and returns `WriteRefused` before the driver sees the request
    (`mod.rs:665-669`);
  - `write_allowed`/`write_range_allowed` (`mod.rs:493-516`) let a write through only if its whole byte range lies
    in one armed extent, and with no claims there is none;
  - the judgement logs the refusal for a device with no claim (`mod.rs:524-541`).
- **Nothing in the first-boot image tries to write it:**
  - the image's kernel features have no `installer` (so no install claim, the one path past the guard) and no
    block log sink (`PRODUCT_IMAGE_KERNEL_FEATURES`, `tools/xtask/src/main.rs:9457-9559`);
  - the log sink, in an image that has it, refuses any disk without a sealed `NEO_LOG_v1` header before writing
    (`kernel/src/log/block_sink.rs:165-184`);
  - `boot-neofs` mounts device 0 only if it carries a valid NeoFS superblock, and otherwise logs
    `boot-neofs: no valid NeoFS superblock; boot continues` (`kernel/src/fs/mod.rs:1626-1659`).
- **The judgement runs at the first write**, not at boot, so on a first boot that writes nothing there may be no
  `block:` line at all. If anything does try, the screen says:
  `block: WRITE REFUSED device=N driver=… table=none blocked_by_table=0 - no sealed NeoPlutarch marker on free space; this disk is never written`
  (`table=none` for a blank disk; a disk with a table says `gpt` or `mbr`). That's expected (trap T14).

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

## Preparing the stick

The image is built by CI, not on the PL's PC. The PM runs the **Lenovo run image** workflow
(`.github/workflows/lenovo-run-image.yml`, manual dispatch only) on `main` and sends the link to its run.

1. **Download** the run's artifact, `lenovo-run-image-<commit>`, a zip holding three files:
   - `neoplutarch.iso`, the image;
   - `RUN-IMAGE.txt`, its record: the `main` commit, the build id, the command, and the ISO's SHA-256;
   - `MODEL-LICENSE-Apache-2.0.txt`, the model's licence.

   The image is the product image (`desktop` and the product extras, the same as the Zenbook's) plus the extras
   below, built with exactly:

       cargo xtask iso --with-model <neom> --usb-ehci --evidence-holds

   `<neom>` is Arthur's pinned model, after `neomc import`, the same as the preview's and the Zenbook runs'. The
   workflow fetches it, checks its licence and its SHA-256 the way `preview-image.yml` does, and fails on any
   mismatch.

   | Extra | Flag | Why | Without it |
   |---|---|---|---|
   | `usb-ehci` | `--usb-ehci` | The two USB 2.0 sockets, the card reader, the webcam and Bluetooth sit behind EHCI and its rate-matching hub (EHCI THINK, E1–E3) | The image still boots from the USB 3.0 socket; the USB 2.0 sockets stay `present, NOT driven` |
   | `boot-evidence-holds` | `--evidence-holds` | This laptop has no serial port, so the evidence is a photo. The holds keep the USB and network summaries on screen long enough to take one (see **The held screens** below) | The same lines print, but the desktop replaces them within a second or two |

   `usb-ehci` stays out of the product default until this machine proves it on silicon (merge bar vs acceptance
   bar). `boot-evidence-holds` stays out of image A because image A must not wait at boot. `dma-isolation` (the
   notice) is already in `desktop`. xtask refuses a flag it doesn't know, so a typo
   fails the build instead of quietly leaving EHCI out.
2. **Check the ISO** against `RUN-IMAGE.txt` before writing it:
   - on Windows, `Get-FileHash neoplutarch.iso -Algorithm SHA256`;
   - on Linux, `sha256sum neoplutarch.iso`.

   The hash must equal the `ISO SHA-256:` line. If it doesn't, don't use the file; download it again.
3. **Write it to the stick** as a raw image: Rufus in **DD image mode** (Rufus asks ISO or DD; choose DD). On
   Linux, `dd if=neoplutarch.iso of=/dev/sdX bs=4M conv=fsync` works too. **Check the target is the stick**, by
   its size, not the PC's own disk.
4. **Keep `RUN-IMAGE.txt`** with the photos: its `main commit` and `ISO SHA-256` go in the run row. The screen
   shows the same commit early on, as `build: id=<commit>` just before the `cpu:` line, so a photo names the exact
   image.

**Alternative: building it locally** (only if CI can't). From a `main` checkout, with the model imported as above,
run `cargo xtask iso --with-model <neom> --usb-ehci --evidence-holds`. It produces `boot/neoplutarch.iso`. Then record
`git rev-parse HEAD` and the ISO's SHA-256 yourself, and continue at step 3.

## Booting the run (the PL, at the laptop)

1. **Run on mains power**, with the charger plugged in for the whole run. The battery arrived at 14% and is at
   78% health, so a run on battery could cut out mid-boot and look like a hang.
2. Power the laptop **off** fully.
3. Put the stick in the **USB 3.0 socket**. It's normally the blue one; reviews put it on the left
   (*search-only*). If unsure, try one socket, and if the screen's `usb-summary` shows the stick isn't on xHCI,
   move it.
4. Nothing else needs plugging in: the keyboard and touchpad are built in. If you add a USB keyboard or mouse,
   it must go **into the same USB 3.0 socket through a small hub**, since that's the only socket we drive. The
   kernel loads everything it needs from the stick into memory at boot, so the stick may come out after the
   desktop is up and the socket can take a mouse instead.
5. Power on and press **F12** (or **Fn+F12**) at the Lenovo logo for the boot menu, or Novo → **Boot Menu**.
   Choose the stick's **EFI** entry.
6. **Let it run to the end** (the desktop, or a stop), and don't interrupt it. Just before the desktop the boot
   **holds the screen twice, for up to 30 s each** (below). Take that photo during each hold, then press **Shift**
   to go on, or wait. Then take the photos below.
7. Power off, remove the stick, and undo the firmware settings if the laptop must go back to how it was.

## What to photograph, and when

The fb progress console mirrors every kernel line to the screen from just after memory init. The newest line
is the one directly above the blank row. Take a sharp, straight-on photo of the whole screen, plus a closer one
of the area around the blank row if the text is small.

1. **Wherever the run stops**, whether at the desktop, a panic screen or a hang. This is the main photo.
2. **Early-boot identity**, if the run stops before the desktop. These lines come first, and the photo of the
   stop usually still shows them; if they've scrolled off, say so:
   - `build: id=<the main commit>`: must equal `RUN-IMAGE.txt`'s `main commit`
   - `cpu: vendor=AuthenticAMD family=0x16 model=0x30 stepping=1 … x2apic=0 tsc-deadline=0 rdrand=1 …`
   - `fb: 1366x768 pitch=5632 (1408 px) bpp=32 … layout=xrgb8888` (or `1024x768`, or whatever GOP gave)
   - `rng: cpu=amd family=0x16 rdrand=ok credited=false jitter=ok … attempts=1`
3. **The corner overlay** (bottom left, from the freeze watchdog). It's redrawn once a second from a second CPU.
   - If the progress console seems stuck on one line, photograph the corner **twice, about 10 s apart**.
   - `t=` and the weight index moving between the two photos means **slow, not hung** (trap T12, typically the
     boot-model preload).
   - Both frozen means a real hang.
4. **The `usb-summary:` block**, just before the desktop takes the screen. It names the xHCI socket's device and
   every EHCI controller that is `present, NOT driven`. With `--evidence-holds` this is **hold 1** and **hold 2**
   below.
5. **The `i8042:` lines**: the keyboard's, and the touchpad's `i8042: aux port2=… reset=… id=… report=… live=…`.
6. At the desktop: whether **the touchpad moves the pointer** and **the keyboard types**, by eye. A photo of the
   pointer moved off-centre is enough.

## The held screens (the `--evidence-holds` image)

Just before the desktop, the boot stops twice so the summaries can be photographed. Each hold is **bounded**: it
ends by itself after 30 s at most, and **Shift** (any key on the built-in keyboard) ends it at once. Neither waits
for anything to be plugged in or pressed, so a run where nobody touches the laptop reaches the desktop about
65 s later than image A would (QEMU, no input: 30.2 s and 30.1 s, then the desktop).

| Hold | The bottom line says | What is on screen | Photo |
|---|---|---|---|
| 1 | `usb-summary: NO keyboard or mouse after 5 s - holding this screen up to 30 s (plugging one in, or a key press, ends the hold)` | The `usb-summary:` block: the controllers, each port, every device and the driver that took it | **Optional.** Hold 2 repeats it with more below it. Press Shift, or wait |
| 2 | `i2c-hid: holding this screen 30 s for a photo (press Shift to continue)` | From the top: the `usb-summary:` block, `rtl8125: pci 10ec:8125 absent` (expected: this laptop has no RTL8125), the `net-summary:` lines, then the `i2c-hid:` lines | **Yes: the network photo.** Take it in the first few seconds, before the countdown lines push the top up. Then press Shift |

Hold 1 is skipped when a USB keyboard or mouse is bound. An input check (6 s) runs instead: press a key and move the
mouse when it says `INPUT CHECK`. If the USB device sends nothing, the screen is held up to 30 s; USB input or a
key on the built-in keyboard ends that hold too. Every hold ends at its deadline when nothing is pressed.

**`i2c-hid: TOUCHPAD NOT WORKING … touchpad not present` is expected on this laptop.** Its touchpad is on the PS/2
port (`i8042: aux …`), not I2C, and that check is the Zenbook's. The hold is useful here only because it keeps the
network lines on screen.

**The `net-summary:` lines** (OT-123 C1) say how far the USB network adapter got:

| First line, `net-summary: eth0 status=` | Meaning | After the two status lines |
|---|---|---|
| `lease` | The adapter bound and DHCP reached a lease within the attempts | `net-summary: adapter host=… port=… vid=… pid=… claimed=cdc-ecm` |
| `no-lease` | The adapter bound and DHCP was tried, but no lease was taken within the attempts. DHCP is tried unless the adapter reported its link down **and** sent no frame while the link settled, so this does not show the link was up: an adapter that reported link down but had already delivered a frame ends here too. The counters show how far DHCP got (below); they don't say why no lease was taken | the `adapter` line |
| `no-link` | The adapter bound, reported its link down while the link settled, and delivered no frame. DHCP was not tried (`dhcp_attempts=0/4`) | the `adapter` line |
| `no-device` | No device was bound by the network driver (`cdc-ecm`): nothing enumerated, or what did enumerate was claimed by another driver or by none | Every USB device seen, `net-summary: usb i/n host=… vid=… pid=… class=… claimed=<driver>\|none` (eight at most, then a count), or `no usb devices enumerated` |
| `not-run` | No outcome was recorded: the bring-up didn't run in this image | — |

The adapter line is kept apart from the eight-device list, so it is printed however many devices enumerated
before the adapter.

The status takes two lines (so neither is wider than the 170 columns of a 1366-pixel screen): the first ends at
`acks=`, the second is `net-summary: eth0 tx_complete=… fence_refusals=… ep_errors=…`. The counters are the
evidence for the next build:
- `dhcp_attempts=N/4`: DHCP discovers sent, out of 4;
- `rx_frames=`: frames received from the adapter, of any kind;
- `offers=` and `acks=`: DHCP offers and acks among them. `offers=0` means none arrived, `offers` above `acks`
  means an offer arrived without a matching ack, whatever the cause;
- `tx_complete=`: frames the adapter confirmed it sent;
- `fence_refusals=`: DMA addresses the fence refused, which must be 0.
- `ep_errors=`: error completions on the adapter's two bulk data pipes (frames in and out). The notification
  pipe, which reports the link, is not counted, so 0 says nothing about it. Above 0 with `no-lease` usually means
  a data pipe halted (B-23: not recovered yet); a second boot or a replug may clear it.

The lines carry only these fields: decimal counts of at most ten digits (a larger count prints as `9999999999+`), the 4-digit `vid`/`pid`, the 2-digit `class`, the bus position,
and words from fixed lists. A host test (`tools/boot-eth0-logic-tests`) holds every line to those shapes, and checks
that no MAC address (in any common form), IPv4 or IPv6 address, or free text such as a serial string can appear. The `vid`/`pid`
pair names the adapter model, so it can be checked against the network THINK
(`docs/THINK-2026-12-13-lenovo-80e3-network.md`).

## What the screen means (boot order)

| Stage on screen | Normal | If it goes wrong, look for | Trap |
|---|---|---|---|
| Nothing after the boot menu | — | Secure Boot on; stick not a raw image; legacy mode chosen | T2, T3 |
| `limine:` lines, then nothing | Kernel lines follow at once | A hang here is before the kernel's first line: photograph it | R1 (QEMU only so far) |
| `cpu:` / `fb:` | As above | `layout=OTHER` (wrong colours, boot goes on); a smaller mode than 1366×768 (fine) | T4, T6 |
| `rng:` | `jitter=ok … credited=false` | **`rng: FAIL-CLOSED at init: … jitter=FAIL <test> count=<n>`**, then the panic screen. By design the laptop doesn't boot. The photo of those two lines is the whole diagnosis | T5, T16 |
| `apic: mode=xAPIC`, `smp: AP cpu_id=1..3 ready`, `AP ready-barrier cleared (3/3)` | Four CPUs | An AP missing or a hang after `starting AP n` | T8 |
| `timer: hpet at 0xfed00000 hz=14318179 counter=32-bit`, `tsc rate=… source=hpet checked=acpi-pm … (within 5%)`, `LAPIC tick mode=periodic` | | `implausible period`, `rate MISMATCH`, `demoting`, `NO TICK SOURCE` | T7 |
| `pci: AHCI controller …` or `pci: storage controller … IDE (legacy) mode - not driven; set SATA mode to AHCI` | AHCI | The IDE line means: set AHCI in setup before the installer run | T9 |
| `i8042: aux … live=true`, `i8042: present=yes … kbd=Ack` | Both | `live=false` with a reason (`absent`, `self-test-timeout`, …): no touchpad, keyboard fine | T10, T11 |
| `BOOTMODEL preload … stage=start` … `ok=true … ticks=` | Can take a while (scalar code on this CPU) | Corner overlay frozen = hang; moving = wait | T12 |
| `block: WRITE REFUSED … table=none …` (or `table=gpt`/`mbr`) | Only if something tries to write; a first boot may show no `block:` line at all. `table=none` is this laptop's blank disk | `writes armed device=N …` for the internal disk on the first boot: stop and photograph (no first-boot writer should arm it) | T14 |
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
      `--usb-ehci` and `--evidence-holds`).
- [ ] The stick is in the **USB 3.0 socket**. A USB keyboard or mouse goes in only through a hub on that socket,
      or (in the `--usb-ehci` image) in a USB 2.0 socket.

| # | Stage | Photo | Pass looks like | A stop here means | Trap |
|---|---|---|---|---|---|
| 1 | Boot menu | Only if the stick isn't listed | The stick's **EFI** entry is listed | Secure Boot on, legacy mode, or a stick not written as a raw image | T2, T3 |
| 2 | Limine | Only on a stop | Limine's screen, then text within a few seconds | A hang before the kernel's first line | R1 |
| 3 | First lines on screen | **Yes, always** (the identity photo) | `fb-progress: on 1366x768 …`, `build: id=<commit>`, `cpu: vendor=AuthenticAMD family=0x16 model=0x30 …`, `fb: 1366x768 pitch=5632 …` | A blank or garbled screen after Limine: the framebuffer (T4/T6), or a hang before the console started | T4, T6, R1 |
| 4 | Entropy | On a stop | `rng: cpu=amd family=0x16 rdrand=ok credited=false jitter=ok …` | `rng: FAIL-CLOSED at init: … jitter=FAIL <test> count=<n>` and the panic screen. **Correct behaviour, by design**; the two lines are the diagnosis | T5, T16 |
| 5 | DMA isolation | **Yes** | `dma: isolation=no-iommu dmar=false ivrs=false iommu_pci=false`, then the `NOTICE:` line | Another `isolation=` value: photograph it (see the table above) | — |
| 6 | Boot CPU and storage | On a stop | `apic: mode=xAPIC …`; `pci: AHCI controller …` or the `IDE (legacy) mode` line | A hang in the APIC or PCI scan | T8, T9 |
| 7 | USB and keyboard | On a stop | xHCI found and the stick on it; `i8042: present=yes … kbd=Ack`; `i8042: aux … live=true` | `live=false (reason)` is not a stop: the boot goes on without the touchpad | T1, T10, T11 |
| 8 | Other CPUs | On a stop | `smp: AP cpu_id=1..3 ready`, `AP ready-barrier cleared (3/3)` | An AP missing, or a hang after `starting AP n` | T8 |
| 9 | Timer | On a stop | `timer: hpet … counter=32-bit`, `tsc rate=… (within 5%)`, `LAPIC tick mode=periodic` | `implausible period`, `rate MISMATCH`, `demoting`, `NO TICK SOURCE` | T7 |
| 10 | Model preload | **The corner, twice, about 10 s apart**, if the console sits still | `BOOTMODEL preload … stage=start`, later `ok=true …` | Corner `t=` frozen in both photos: a hang. Moving: slow, wait | T12 |
| 11 | USB and network summary (holds 1 and 2) | **Yes, during hold 2** | `usb-summary:` block, then the `net-summary:` lines (see **The held screens**). The `usb-summary:` block: the stick on xHCI; `machine dma isolation=no-iommu`; EHCI `present, NOT driven` (or, with `--usb-ehci`, the `ehci:` lines: hub `0438:7900 ports=4`, then devices in the USB 2.0 sockets) | — | T1 |
| 12 | Desktop | **Yes**, plus one of the pointer moved off-centre | The desktop at the panel's resolution; the touchpad moves the pointer; the keyboard types | Cropped, stretched or blank while the console was fine: T17. Pointer doesn't move: photograph the `i8042: aux` line | T11, T17 |

**Reading the result:**
- **It booted:** stage 12 passed. Record the run with photos 3, 5, 11 (hold 2) and 12.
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
- **The disk is a spinning hard disk** (1 TB, laptop class), not an SSD, so expect the installer's writes and any
  later disk tests to be much slower than on the Zenbook's NVMe: every seek costs milliseconds, sequential writes
  are on the order of 100 MB/s at best, and small scattered writes far less. A long pause at a write step is expected; the corner overlay's `t=` moving means slow, not
  hung (as T12). Timeouts sized for NVMe may need checking against this disk before they're read as failures.
- The installer image and its exact steps are a separate dispatch. This runbook gets that section once the first
  USB boot has passed.

## The audio run (OT-126 R2 acceptance; later, needs J.c.)

The driver is `audio-hda` (default off). The plan is on PR #157 ("OT-126 R2A plan"). This run is the acceptance step
for the internal speaker and the headphone jack. It needs a non-product image built with the kernel feature `audio-bringup` (it pulls `audio-hda`,
the playback root and `fb-progress-console`) and neo-init's feature `audio-bringup`. neo-init plays the program as
its first step, closes the playback root and checks it is gone, then idles: **nothing else starts in this image**
(no desktop). The line `audio-bringup: played=3 root=closed` says the program played whole three times and the
root is gone. The kernel refuses to build the root into the product
image.

**Containment:** this machine has no IOMMU, so the audio controller's DMA runs in the fenced arena only, and the
no-IOMMU notice says so on screen. The full I-14 guarantee isn't claimed here.

**Procedure:**
1. Boot with nothing in the headphone jack. Our driver sets the gain itself, starting 20 dB below each amp's 0 dB
   point, so the laptop's volume keys do nothing here.
2. The program plays three times: 0.5 s of 1 kHz on the left, 0.5 s of 1.5 kHz on the right, 0.5 s of both, 0.5 s of
   silence, then STOP.
3. Listen: left then right then both, no pop at start or stop, silence after. Photograph the `audio-hda:` lines.
4. Plug headphones in during a repeat: a `jack ... hp=in` line and a `route switch to=hp` line appear, and the
   sound moves to the headphones. Unplug: `hp=out`, back to the speaker. Photograph those lines.
5. Warm reboot (from the OS, no power-off) and repeat step 3 once.

**What the audio lines mean (boot order):**

| Line | Normal | If it goes wrong | Bank |
|---|---|---|---|
| `audio-hda: controller 1022:780d ... at 00:14.2` | The FCH controller | `is not a supported controller, not bound` names what was found instead | A3 |
| `audio-hda: snoop 0x42=0x.. (was 0x..) set, read back` | Low three bits read `010` | `did not read back`, then `dma=refused (snoop-not-set) ... rings=never-started`: no DMA was started | A1 |
| `dma-isolation: ... no-iommu ...` | The platform notice | Missing: photograph the early lines | |
| `audio-hda: codec cad=0 14f1510f ssid=17aa:....` | The Conexant CX20751/2 | Only an HDMI codec, or none: A2/A3. The `ssid` is new evidence for us: record it | A2, A3 |
| `audio-hda: w .. caps=.. pin=.. cfg=.. conn=[..]` | One line per widget: the real graph | Photograph all of them on the first run; they replace the research shape in the host fixture | A4 |
| `audio-hda: graph differs from CX20751/2 profile: <what>` | Absent | Present: the BIOS pin configs differ from the expected shape; the route still uses the generic choice | A4 |
| `audio-hda: jack pin=0x16 sense=0x........ hp=out` | `hp=out` with nothing plugged in | `hp=in` with nothing plugged in: sense stuck or inverted | A8 |
| `audio-hda: route spk pin=0x17 ...`, `route hp pin=0x16 ...`, `active=spk ... attenuation_qdb=80` | Both routes found | `route none (...)` names the reason | A4 |
| `audio-hda: readback <what> nid=.. got=.. want=..` | Absent | A setting that didn't take: the node and the values point at power, select, pin control, EAPD, format, stream or an amp | A5, A6 |
| `audio-hda: stream ... closed stopped=true completed=...` | After each program | `stopped=false`, then `quarantined`: the stream wouldn't stop | |

**Silent with no readback line:** the stream ran and every setting took, so suspect EAPD polarity (A6) or the
physical amplifier, not the driver's route. Say so in the run's notes.

## The microphone run (OT-126 R3 acceptance; later, needs J.c.)

The same bring-up image, built with the kernel feature `audio-bringup-capture` (it adds the capture root to
`audio-bringup`) and neo-init's feature `audio-bringup-capture`. After the three plays above, the step:
1. turns the microphone indicator on (a red `MIC` strip, top right) before any capture starts;
2. plays 1 kHz through the speaker for 2 s while recording 2 s from the internal microphone;
3. records 2 s more with the speaker quiet;
4. stops, turns the indicator off, closes the capture root, then the playback root.

It prints measures only, never a sample: the RMS level and the 1 kHz and 1.5 kHz amplitudes of the left channel,
over the last 1.75 s of each leg. QEMU's microphone input is silence, so the emulator proves the path and the
privacy rules but not the content (PM decision D1); **the content is proven here**.

**Procedure:** nothing in the headphone jack; the room quiet; the lid open. Boot, wait for the `audio-bringup: done`
line. Photograph the indicator while the capture legs run (it is on for about 4 s), and the lines below.

| Line | Normal | If it goes wrong |
|---|---|---|
| `audio-hda: capture route adc=0x13 path=[13] pin=0x1a device=10 pin_control=0x20 amps=2 sd=0` | ADC 0x13 from the internal mic 0x1a (the exact codec facts note) | `capture none (...)` names why; another pin or ADC: photograph the `w` lines |
| `audio-hda: mic indicator on gen=N shown=true` | Before each `capture gen=.. running` line | `shown=false` then `capture refused: indicator not shown`: no capture ran |
| `audio-hda: capture gen=.. running` | Twice (tone, quiet) | Absent: the START failed; the line before it names why |
| `audio-hda: mic indicator off` | After each leg's STOP | Missing, or the strip stays on: photograph it. `mic indicator stays on (capture stop not proven)` means the stream wouldn't stop and the controller quarantined |
| `audio-bringup: capture tone rms=.. a1000=.. a1500=..` | `a1000` well above the quiet leg's | All zero: the ADC delivered silence; check the readback lines and the route |
| `audio-bringup: capture quiet rms=.. a1000=..` | Near the noise floor | High: a noisy room or a feedback path |
| `audio-bringup: capture content=PASS` | 1 kHz heard (at least 8x quiet, 4x the 1.5 kHz figure) | `FAIL`: record both legs' figures in the notes |

**Privacy check on the first period (bank C1, snoop):** the first period read after a fresh START must not repeat
the previous session's audio; with snoop read back as set (R2A) and the ring zeroed at each STOP, a repeat would show
as a tone figure in the quiet leg. Record the quiet leg's figures every run.

## Recording a run

Add a row below in the PR that reads the run's photos.

| Date | Image (main commit, ISO SHA-256 from `RUN-IMAGE.txt`) | Stops at | Trap matched | Notes |
|---|---|---|---|---|
| | | | | |

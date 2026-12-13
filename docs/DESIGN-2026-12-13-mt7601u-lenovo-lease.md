<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: the shortest honest road to a Wi-Fi lease on the Lenovo, through the MT7601U dongle

**Status:** design only; no build. **Seat:** R. **Date:** 2026-12-13. **Base:** `main` at `69220aaeb`.
**Asked by:** the PM (2026-12-13), for J.c.: *"J.c. wants that laptop on Wi-Fi."* The Lenovo's own card (AR9565) has
no driver and stays the long lane (`docs/DESIGN-2026-12-13-ar9565-wifi-skeleton.md`, branch
`claude/ot131-ar9565-design`). This note is the dongle road.
**Read with:** Seat K's `docs/THINK-2026-12-13-lenovo-80e3-network.md` (§3.2, the dongle "not for Monday" list this
note answers item by item), the Lenovo runbook `docs/runbook-baremetal-lenovo-80e3.md`, and OT-39 in
`docs/OPEN-THREADS.md`.

## 0. The road in one view

Four items, each needing the ones above it:

| # | Item | Needs | Where it can be proven |
|---|---|---|---|
| A | An image that carries the dongle's driver and firmware | nothing | QEMU (the module is staged, its hash is checked, the driver binds nothing and says so) |
| B | The owner gives the network's name and password at run time, and the password is never shown, logged or kept | A, plus a connect path that runs after boot (§2.1) | QEMU for everything but the radio: typing, masking, the syscall, the wipe, the no-leak search |
| C | The first blind run on the Lenovo's AMD xHCI, conclusive from photos | A, B | The Lenovo only |
| D | The cold lease | C | The radio half on any xHCI machine; the Lenovo for the Lenovo |

**The decoupling that shortens it:** the dongle is a USB device, so D's radio unknowns (OT-39: broadcast RX, hardware
GTK decryption, the real RX ring, the interface index) can be proven on *any* machine with an xHCI socket, not only
the Lenovo. The Lenovo adds two unknowns of its own: its AMD xHCI, and a hub shared with the boot stick. A run that
fails on the Lenovo after a lease on another machine points at those two.

**What it costs, in our units:** A and B are host and QEMU work with no blind loop: two builds, each through the
quick tier. B adds a syscall, so it takes a second reviewer (CLAUDE.md, big rungs), and its secret handling takes a
security read. C and D are blind runs; plan on several cycles, because OT-39's four paths have never run on silicon.

## 1. Item A: the image

### 1.1 Which image

A product-image flag, like `--usb-ehci` (`tools/xtask/src/main.rs`, `parse_image_flags`): `--wifi-dongle` adds the
features `mt7601u` and `mt7601u-scan-logic` (the step-2 switch-over, which also removes the open-twin defect) and
**refuses to build without the firmware** (today a missing blob only prints a note and the driver fails at run time;
for this image it is a build error). Image A without the flag is unchanged, bit for bit. No new scenario is needed
for the product image; the QEMU proof is item A's own cell (§5).

### 1.2 The firmware: licence, pin, fetch, never committed

- **The file:** `mediatek/mt7601u.bin` from `linux-firmware`, read at commit `7d1d3d659ed51dc821c846aefa2fff66e988dca2`
  (2026-12-12, the commit Seat K's THINK uses), fetched raw from the upstream project's GitLab
  (`gitlab.com/kernel-firmware/linux-firmware`). **45,412 bytes, SHA-256
  `4511b1d840e22aea2bf5fdca419c91c0d94cbfb291b9ac4f8be6d9100d1a7046`.** The file last changed upstream at `8451c2b1d529`
  (2023-04-18). `WHENCE` gives version 34.
- **The licence** (`LICENSES/LICENCE.ralink-a-mediatek-company-firmware` at that commit, read raw): redistribution
  in binary form without modification is permitted if the copyright notice and disclaimer are reproduced; no reverse
  engineering, decompilation or disassembly; a limited patent licence for use with an operating system under an
  OSI-approved licence (ours is MPL-2.0).
- **What that means for us:**
  - **Never committed.** The tree already ignores `*.bin`, and the blob stays out of git, as OT-27a set.
  - **Fetched, never copied by hand:** a script `scripts/fetch-mt7601u-firmware.sh` takes the pinned commit, fetches
    with `curl`, checks the SHA-256 and the length, and writes `kernel/assets/firmware/mediatek/mt7601u.bin` plus the
    licence text next to it. A mismatch deletes the file and fails.
  - **The kernel checks it too:** `firmware_blob()` (`mt7601u/mod.rs:92` onward) today checks only that the module
    exists. It gains the pinned length and SHA-256 (the kernel already has SHA-256 under `wifi`), and prints
    `mt7601u: firmware bytes=45412 sha256=ok` or `…=mismatch` before any upload. That is also item C's first
    discriminator.
  - **The licence travels with it:** the image stages the licence text as a module next to the blob, which meets the
    notice condition.
- **The decision this needs from J.c. (one question):** `CLAUDE.md` approves shipping AMD GPU and Intel Wi-Fi firmware
  in our images, but not MediaTek's. The Lenovo run image is built by CI on manual dispatch (PR #234), and a CI
  artifact of a public repository is a redistribution. So either J.c. approves the MT7601U blob under the same rule
  as Intel's (pinned, fetched, licence shipped, never modified, loaded only behind its driver's feature), or the
  dongle image is built where the blob already is, outside CI. The licence allows the first; the vision (a computer
  that works) argues for it. It is his call, asked once.

## 2. Item B: giving the network name and password at run time

### 2.1 The shape problem first

Today the driver scans, associates and runs DHCP **once, inside `bind`**, during USB initialisation
(`mt7601u/mod.rs:5216-5240`), with a target set *before* bind (`set_target`) or baked into a test build
(`configured_target`, `:590-620`, an uncommitted constant under `neo-test-mt7601u-assoc-baremetal`). At that point no
userland exists to ask the owner anything. So B needs, before any credential work:
- **a connect path after bind:** bind keeps the scan-only behaviour it has without a target; a kernel thread
  (`wifi-connect`) waits for a join request, rescans, runs `maybe_associate`, and on `Connected` registers `wlan0`
  and runs the existing bounded DHCP sequence (the code after `:5228`, moved into a function both paths call);
- **one request at a time;** a new request cancels the old one and wipes its secret (§2.4).

### 2.2 Prior art for credential entry (the 2026-10-27 survey rule)

Read for design only; no code is taken from any of them. Licences and heads checked from this session where the host
was reachable; where it wasn't, that is said.

| Project | How the passphrase is entered and held | Licence | Head checked | What we take |
|---|---|---|---|---|
| OpenBSD `ifconfig` + `net80211` | `ifconfig wpakey` turns the passphrase into the 256-bit PSK with PBKDF2 **in userland** (`sbin/ifconfig/ifconfig.c:2323`) and hands the kernel only the PSK (`SIOCS80211WPAPSK`, root only). The kernel never returns the key: the get ioctl answers "set" with the key bytes zeroed (`sys/net80211/ieee80211_ioctl.c:715-721`). `ifconfig` does not explicitly wipe the passphrase after use | BSD/ISC (file headers) | clone head `0e4e76f4286b`, 2026-12-13 | **The key idea:** the passphrase dies where it was typed; the kernel holds only the PMK and never gives it back. Plus the gap to avoid: wipe the passphrase buffer explicitly |
| Raspberry Pi Imager | The owner types the passphrase on another computer; Imager writes it into a first-boot file on the boot partition (`rpi-preseed.toml`, or `wpa_supplicant.conf` / cloud-init on older formats; `doc/os_customisation_formats.md`), applied once at first boot. A 64-hex-digit value is treated as a raw PSK (`src/customization_generator.cpp:50-51`) | Apache-2.0 (`license.txt`) | `59702384339f`, 2026-12-11 | **Rejected as our first route:** it leaves the secret at rest, in plain text, on removable media we can't wipe. Kept as a later option only if the file carries the PSK, never the passphrase |
| NetworkManager | Secret agents: the passphrase is asked for by a registered agent at connect time and can be marked not-saved (`psk-flags`) | GPL-2.0-or-later (from its COPYING; the project API reports no licence field) | `487fc645cc13`, 2026-12-10 | **The not-saved mode:** in our first version nothing is ever saved |
| iwd | An agent API (`RequestPassphrase`) on D-Bus; saved networks in `/var/lib/iwd/<ssid>.psk`, which can hold `PreSharedKey` instead of `Passphrase` | LGPL-2.1-or-later (from memory: **not checked here**, the host was refused) | not checked | **Store the PSK, not the passphrase,** when saving comes |
| wpa_supplicant (hostap) | Config `psk=` as a passphrase or a 64-hex PSK; `wpa_passphrase` prints the PSK; key material shown in debug only with `-K` | BSD-3-Clause (from memory: **not checked here**, the host was refused) | not checked | **Debug output never contains keys unless deliberately turned on**; we don't have the "on" |
| Ours: the lock screen | `neo-init`'s lock reads the password into `neo_atrium::keys::Line`, draws it masked, and `wipe()`s it with volatile writes (`userland/neo-atrium/src/keys.rs:177-185`); the prompt log names the prompt, never the text (`desktop_session/lock.rs:716-721`) | MPL-2.0 (ours) | `main` `69220aaeb` | **The entry field, the masking and the wipe.** One gap to fix first: `keys::Line` derives `Clone` and `Debug`, so a careless copy or `{:?}` would leak it; the secret field needs its own type without either |
| Ours: the vault (ADR-075) | A userland vault holds secrets under the login password, with least-rights grants | MPL-2.0 (ours) | `main` | **Where "remember this network" goes later,** holding the PMK. Not in the first version |

Also checked: Debian-style `/etc/network/interfaces` `wpa-psk` and Windows WLAN profiles hold the key on disk for
reuse. That is the "remember" feature again, out of scope here.

### 2.3 The design

**Entry (userland).** A "Join Wi-Fi" card in `neo-init`'s desktop session, built like the lock screen, with two
fields:
- the network name, shown as typed (it is the owner's own network, on his own screen);
- the password, drawn as a fixed run of dots **whose count doesn't follow the length** (the lock's mask shows one
  per character, and the length is itself a hint). It is held in a new `SecretLine` type: `keys::Line`'s editing
  without `Clone` or `Debug`, wiped on drop and on every exit from the card.

**The hand-off (OpenBSD's shape).** On Enter, `neo-init` computes the PMK itself (PBKDF2-HMAC-SHA1, 4096 rounds, the
SSID as salt: the same function the kernel uses, `net::wpa::kdf::pmk_from_passphrase`, mounted into userland with
the RustCrypto `pbkdf2` and `sha1` crates the kernel's `wifi` feature already uses; RustCrypto in userland was
ratified on 2026-07-20, ADR-075) and wipes the passphrase **before** the syscall. The kernel never receives the
passphrase. One new syscall, `SYS_WIFI_JOIN(ssid_ptr, ssid_len, pmk_ptr, flags)`:
- it is accepted only from the session process that holds the desktop's input focus capability (the WM); anything
  else gets `EPERM`;
- the kernel copies the PMK into its one slot (§2.4) and wipes the user page's copy with the same volatile writes
  before returning; `neo-init` wipes its own copy after the call returns either way.

An open network sends no PMK (`flags` says open).

**What is printed.** Nothing about the secret, ever, anywhere. About the request, one line:
`wifi: join requested ssid_len=N security=wpa2|open`. The network's name isn't printed either: photos of runs end up
in RETURNs, and RETURNs end up in the repository.

### 2.4 Where the secret lives, and when it is wiped

| Where | What | Lifetime | Wiped by |
|---|---|---|---|
| `neo-init`, `SecretLine` | the passphrase as typed | from the first key to Enter or Esc | volatile zeroing on Enter (after the PMK is derived), on Esc, on the card closing for any reason, and on drop |
| `neo-init`, a `[u8; 32]` on the stack | the PMK | from the derivation to the syscall's return | volatile zeroing right after the syscall, success or not |
| Kernel, the syscall's copy-in buffer | the PMK | inside the syscall | volatile zeroing before return |
| Kernel, `WIFI_SECRET` (one static slot, its own lock, a non-`Clone`, non-`Debug` type) | the PMK and the SSID | from the join request until the join is given up, a new join replaces it, the owner disconnects, or `wlan0` goes down | volatile zeroing of the slot on each of those, and the slot reads all zeros after |
| The driver's per-attempt `AssocTarget` | **today a clone of the PMK** (`AssocTarget` derives `Clone`; `maybe_associate` clones the base for every candidate, `:4111`) | — | **changed:** `AssocTarget` stops holding the PMK; the 4-way borrows it from `WIFI_SECRET` for the duration of one handshake. No copy outlives the call |
| The 4-way's PTK and GTK | derived keys | while associated | they go to the chip's key table (hardware CCMP), as today; the software copies are wiped after install |

Never written to the log sink, the NVMe sink, NeoFS, the boot stick or any file, in this version.
**"Remember this network"** comes later, through the vault (ADR-075), storing the PMK, never the passphrase.

### 2.5 The no-leak proof (QEMU, before any radio)

A scenario `wifi_join_secret` types a canary passphrase into the Join card through QEMU's monitor (`sendkey`), with
no dongle present, and checks:
- the request line appears with the right length and security, and the outcome is `no-device`;
- the canary's bytes, its PMK in hex and raw, and the SSID appear nowhere: not on serial (which the framebuffer
  console mirrors), not in the log sink, not in a framebuffer dump read back by the harness;
- after the outcome, a test-only probe reports one boolean, `wifi_secret_slot_zero=true`; the probe never prints
  the slot.

Plus host tests: the `SecretLine` editing and wipe, the PBKDF2 against IEEE 802.11i's published vectors (raw from
the standard's annex, never through a summarising fetch), and a compile-time check that the secret types implement
neither `Clone` nor `Debug`.

## 3. Item C: the first blind run on the Lenovo's AMD xHCI

No serial port, so the evidence is photos of the screen (the framebuffer progress console). Every line below is
short enough to read in a photo, and **none names a network, a BSSID or a key.** The bind-time list of every scanned
network with its SSID (`mt7601u/mod.rs:5068-5080`) and the `STATE bss` lines (`:5204-5213`) move behind the
bare-metal test features; the product image prints counts only. The failover line prints the candidate's index and
channel, not its BSSID.

### 3.1 The lines, in order, and what each one rules out

| Stage | The line (photo-readable) | Pass | Fail means |
|---|---|---|---|
| 1. Controller | the existing `usb-summary` / xHCI lines | the AMD xHCI named and running | not a Wi-Fi fault: a USB host fault (Seat K's traps) |
| 2. Device | `mt7601u: bound 148f:7601 port=P hub=H speed=high` (the hub and port added) | the dongle enumerated behind the hub | enumeration on this xHCI or hub: compare with the AX88179 on the same hub |
| 3. Firmware | `mt7601u: firmware bytes=45412 sha256=ok`, then the existing upload lines | the blob is the pinned one and uploaded | `absent`: the image (item A); `mismatch`: the staging; upload timeout: bulk transfer timing on this xHCI |
| 4. Radio up | the existing MAC/eFUSE/calibration lines (the MAC shown as its vendor half only) | the chip answers its MCU | an MCU response timeout on this host: the OT-27 MCU traps |
| 5. Scan | the existing survey hop lines (counts), the scan summary, and step 2's `scan frames dropped malformed= table_full= evicted= replaced=` | `bss total` above zero | zero networks heard: the RX path on this xHCI (the RX ring, OT-39) |
| 6. Join | `wifi: join requested ssid_len=N security=wpa2` | the owner's request reached the kernel | absent: the Join card or the syscall (item B) |
| 7. Match | `mt7601u: K candidate(s) for the target (by name M, wrong security S)` | K > 0 | K = 0, M = 0: the network isn't on 2.4 GHz, or is hidden; K = 0, S > 0: its security isn't WPA2-PSK with CCMP (WPA3-only, TKIP) |
| 8. Auth and association | `mt7601u: candidate i/K ch=C auth=status assoc=status` | both 0 | a status code from the AP; a timeout means the AP didn't hear us (wrong channel, steering) |
| 9. Keys | `wpa: 4way m1 m2 m3 m4` progress and `gtk installed` | all four and the GTK | stops after m2 with an AP deauth: **the password is wrong** (say it on screen in those words); no m1: the AP isn't doing PSK |
| 10. Interface | `mt7601u: wlan0 registered as net device index=I` | I = 0, or DHCP bound to I | I ≠ 0 with the AX88179 also present: OT-40; unplug the wired adapter for this run, or the interface fix lands first |
| 11. Lease | the DORA breadcrumbs, then `wlan0: link up ip=present router=present dns=present` | all present | no offer: OT-39's broadcast RX filter (T-046/T-047); offer, no ack: TX or GTK decryption (OT-39) |
| 12. Verdict | **`wifi: result stage=<name> code=<n>`**, one line, printed last whatever happened | `stage=lease code=0` | the stage it stopped at, by name |

Line 12 is new and is the run's conclusive answer: J.c. photographs one line, and it says pass or names the stage.
The lease line prints `present`, not the addresses: a LAN address doesn't belong in a RETURN.

### 3.2 Traps for this machine, pre-seeded

| Trap | Discriminator |
|---|---|
| The dongle and the stick on one hub starve each other's bulk bandwidth | Stage 3's upload time on screen; compare with the same image's eth0 run on the same hub |
| The AMD xHCI's interrupter or event-ring timing differs from Intel's, so the MCU response path times out | Stage 4's `mcu-resp-timeout` line names the request; the bounded budget terminates instead of hanging |
| No IOMMU (no DMAR, no IVRS): the xHCI's DMA runs in the fenced arena only, with the notice | `dma: isolation=no-iommu` on screen, as for every driver here (the I-14 rule for this machine) |
| A channel switch wedges the MCU (the driver's own comment at `:4078-4083`) | The post-bind connect parks on the candidate's channel and doesn't survey again unless the first scan is stale; a retune failure is its own stage-8 code |
| The network is WPA2/WPA3 mixed but MFP-required, or WPA3-only | Stage 7's "wrong security" count |
| Power saving on the hub port suspends the dongle mid-run | Stage 2 repeated by the port service if it re-enumerates; a second `bound` line is this |

## 4. Item D: the cold lease

**What counts as proven:** from power-off, the image boots on the Lenovo, the owner joins once through the card, and
`wifi: result stage=lease code=0` appears, followed by one use of the link: a DNS lookup and a TCP connect
(the existing `dns=` check, plus one fetch the browser lane already does). **Twice, from cold,** so one good run
isn't luck. The photos of lines 5, 7, 9, 11 and 12 are the evidence; the RETURN quotes them with the addresses as
`present`.

**What QEMU proves first** (no radio):
- the DORA logic over `wlan0` (the hermetic `mt7601u_wlan0_dora` scenario on `main`);
- item A (the module staged, the hash checked, no device bound) and item B (§2.5);
- the post-bind connect path's control flow, with the radio replaced by the scripted AP that `wpa3_sae` already
  uses for its seam (a new cell over the same seam for WPA2).

**What only real hardware shows:** OT-39's four paths (broadcast RX through the hardware filter, hardware GTK
decryption of a broadcast, the real RX ring, the interface index), and on the Lenovo, its xHCI and hub. The first
three can be proven on any xHCI machine with the dongle, ahead of the Lenovo.

## 5. Gates and kill-switches

- **A:** `--wifi-dongle` off ≡ image A, bit for bit (the recipe's comparison). Its QEMU cell: the module staged and
  hashed, `mt7601u: no device` with nothing bound.
- **B:** a new syscall plus a secret, so: the quick tier, a second reviewer from outside the pair, and a security read
  (a DeepSeek or Daybreak Blue stand-in first; Muse last, per the 2026-12-04 rules). Off (no `--wifi-dongle`) ≡
  today. The `wifi_join_secret` scenario is merge-blocking for B.
- **C and D:** acceptance milestones, not merge gates (the merge-bar rule).
- **Fault containment (I-14):** the dongle rides the xHCI driver's existing containment. No new lock on the
  governance path: the join syscall takes only `WIFI_SECRET`'s lock and the driver's device lock.

## 6. Open questions, each with its owner

1. **J.c.:** may images ship the MT7601U firmware under the same rule as Intel's (§1.2)? One question, asked by the PM.
2. **PM:** whether B's PMK-in-userland split (OpenBSD's) is accepted over a kernel-side derivation. The split keeps
   the passphrase out of the kernel entirely; the cost is a PBKDF2 in `neo-init`, which adds the `pbkdf2` and `sha1`
   crates to userland (`login-core` doesn't use them today).
3. **Seat K:** the hub model on the Lenovo, and whether the Monday photos show the xHCI lines this run reads
   against.

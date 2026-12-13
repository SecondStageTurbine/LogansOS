<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: the shortest honest road to a Wi-Fi lease on the Lenovo, through the MT7601U dongle

**Status:** design only; no build. **Revision 2** (2026-12-13), after relay 937's review
(`Plans/RETURN-2026-12-13-mt7601u-lenovo-lease-note-jarvis.md`): section A passed and is kept, with the whole licence
shipped; sections B, C and D are rewritten as contracts. **Seat:** R. **Base:** `main` at `e463a51e5` (the review's
snapshot); `driver` below means `kernel/src/drivers/usb/mt7601u/mod.rs` at that commit.
**Asked by:** the PM (2026-12-13), for J.c.: *"J.c. wants that laptop on Wi-Fi."* The Lenovo's own card (AR9565) has
no driver and stays the long lane (`docs/DESIGN-2026-12-13-ar9565-wifi-skeleton.md`, branch
`claude/ot131-ar9565-design`). This note is the dongle road.
**Read with:** Seat K's `docs/THINK-2026-12-13-lenovo-80e3-network.md` §3.2, the Lenovo runbook
`docs/runbook-baremetal-lenovo-80e3.md`, OT-39 in `docs/OPEN-THREADS.md`, and ADR-075 (the vault's threat boundary,
which §2.2 adopts).

## 0. The road in one view

| # | Item | Needs | Where it can be proven |
|---|---|---|---|
| A | An image with the dongle's driver and its checked firmware | nothing | QEMU: a boot-time module validator, device or not (§1.3) |
| B | The owner joins a network at run time; the password's handling has a stated, tested contract | A | Host tests for the state machine and the secret types; QEMU for the syscall, the worker and the wipes, with a scripted radio (§4.1) |
| C | The first blind run on the Lenovo, conclusive from photos | A, B | The Lenovo only |
| D | The cold lease, then DNS and TCP over `wlan0` | C | The radio half on any machine with an xHCI socket; the Lenovo for the Lenovo |

**What another machine's lease narrows, and what it doesn't:** OT-39's paths (broadcast RX through the hardware
filter, hardware GTK decryption, the real RX ring) can be proven with the dongle on any xHCI machine first. A later
failure on the Lenovo then points *towards* its AMD xHCI and the shared hub, but doesn't prove they are the only
differences: radio conditions, the access point's policy, power and cold/warm state also differ.

**Cost, in our units:** A and B are builds with no blind loop. B adds a syscall and a secret, so it takes a second
reviewer from outside the pair and a security read (a DeepSeek or Daybreak Blue stand-in first, Muse last). B also
adds a worker thread with locks, so the concurrency pitfall bank is consulted and the AAG takes a cross-family lens on
it. C and D are blind runs: several cycles, because OT-39's paths have never run on silicon.

## 1. Item A: the image (passed relay 937; one change)

### 1.1 Which image

A product-image flag like `--usb-ehci` (`tools/xtask/src/main.rs`, `parse_image_flags`): `--wifi-dongle` adds
`mt7601u`, `mt7601u-scan-logic` (the step-2 switch-over, which also removes the open-twin defect) and
`net-log-redact` (§3.2), and **refuses to build without the firmware**. Today a missing blob only prints a note
(`tools/xtask/src/main.rs:13602`). Image A without the flag is unchanged, bit for bit.

### 1.2 The firmware: licence, pin, fetch, never committed

- **The file:** `mediatek/mt7601u.bin` from `linux-firmware` at `7d1d3d659ed51dc821c846aefa2fff66e988dca2`
  (2026-12-12), fetched raw from `gitlab.com/kernel-firmware/linux-firmware`. **45,412 bytes, SHA-256
  `4511b1d840e22aea2bf5fdca419c91c0d94cbfb291b9ac4f8be6d9100d1a7046`**, version 34 (`WHENCE`). Relay 937 fetched it
  independently and matched both.
- **The licence:** `LICENSES/LICENCE.ralink-a-mediatek-company-firmware` at that commit. It permits redistribution and
  use in binary form without modification, provided the copyright notice and disclaimer are reproduced. It forbids
  using Ralink's or its suppliers' names to endorse derived products, and it forbids reverse engineering,
  decompilation and disassembly. A limited patent licence covers use with an OS under an OSI-approved licence.
  **The image ships the whole licence text, verbatim**, as a module next to the blob. A paraphrase is not shipped.
- **Never committed.** `*.bin` is ignored (`.gitignore:10`). An ignore rule doesn't stop `git add -f`, so the
  build's review checks the tree for the blob.
- **Fetched by script:** `scripts/fetch-mt7601u-firmware.sh` pins the commit, fetches the blob and the licence with
  `curl`, checks the length and SHA-256, and deletes both on any mismatch.
- **J.c.'s decision (asked by the PM, not yet answered):** whether CI-built images may carry the blob under the
  Intel rule. The alternative is building the dongle image outside CI.

### 1.3 The firmware check, device or not (the relay-937 change)

The check can't live only in `firmware_blob()`. That runs inside `load_firmware` during bind (`driver:2034`), so it
never runs with no dongle present. A warm dongle with firmware still resident skips it too (`driver:2015`). So:
- **At boot, in a `--wifi-dongle` image, the kernel validates the staged module before any USB bring-up.** It checks
  presence, the exact length and the SHA-256, and prints one line:
  `mt7601u: firmware module absent|short|hash-mismatch|ok`. Any result but `ok` marks the driver disabled for this
  boot, so it never uploads a bad blob.
- `load_firmware` uses the validated slice only. It prints `firmware: cold upload` or `firmware: resident`, so a cold
  proof can show that the upload really ran (§4.2).
- **The QEMU cell** stages four variants (missing, short, wrong hash, valid) and checks the line for each. Device
  presence plays no part.

## 2. Item B: joining a network at run time

### 2.1 What exists and what is new

Bind already only scans and parks the device (`driver:5093-5103`). Association runs later, from
`run_configured_association` (`driver:5112`), today called by the bare-metal scenario's run function. What is new is
a **production join path**:
- a request from the owner (the syscall, §2.4);
- a **worker** that owns the request's lifecycle (§2.5);
- repeated joins, replacement, cancellation and interface-down teardown;
- one verdict per request (§3.1).

**Scope of version 1:** WPA2-PSK with CCMP, and open networks. A join for anything else is refused.
- **WPA3-SAE is out of scope.** A WPA2 PMK is not an SAE password and can't produce the SAE password element
  (`kernel/src/net/wpa/sae_sm.rs:90-99`). SAE needs its own credential design, so v1 refuses it.
- **A saved credential is not in v1 either.** When it comes (the vault, ADR-075), it is bound to the network name and
  the AKM. A PMK is password-equivalent for that WPA2 network.

### 2.2 The secret-handling contract: what is guaranteed, and what isn't

**Threat boundary (adopted from ADR-075 §§35, 45):**
- In scope: our own log, sink, screen and panic outputs; ordinary process and kernel memory reuse; abnormal exit of
  the window manager (WM).
- Out of scope: anyone with physical memory access, a debugger, a VM snapshot or a privileged memory capture. Those
  can read live secrets. We don't claim otherwise.

**Guaranteed** (each item has its mechanism in §2.3 and its test in §4.1):
1. **Nothing about the passphrase or PMK is ever formatted.** No log, sink, progress-console or panic line, and no
   pixel beyond a fixed mask. Secret types implement neither `Debug` nor `Display`, and are never assertion operands
   (§2.3 step 6).
2. **The passphrase exists only in the WM's secret page, and never reaches the kernel.**
3. **Every buffer this design names is zeroed on every path the code controls,** before the next state is
   published: success, error, cancel, replacement, interface down, WM exit (including a panic, §2.3 step 2).
4. **The kernel holds at most one live PMK.** It sits in worker-owned storage, and every transient copy (syscall
   scratch, mailbox) is wiped before the copy that replaces it is published.

**Not guaranteed (stated limits):**
- **Transient input representations.** HID reports, kernel input queue slots and the decoded `Key::Char`
  (`userland/neo-atrium/src/keys.rs:10`, `Copy`) carry one character each in flight. The WM zeroes its own event
  array after each decode and drains and zeroes its focus queue when the card closes. Kernel input ring slots are
  overwritten as the ring wraps; they aren't scrubbed in v1.
- **Compiler copies outside the guarded storage.** Register spills and stack temporaries that the language doesn't
  expose. These are mitigated by never moving secret values: they live in fixed storage and are passed by reference.
  They are not proven absent.
- **Device-side copies once the dongle is unplugged.** The chip's key table can only be cleared while the device is
  reachable.

### 2.3 The mechanisms

1. **The secret page (userland).** The Join card's password field is a `SecretLine`. It edits in place inside one
   page mapped with a new mapping flag, `MAP_SECRET`. The type has no `Clone`, `Copy`, `Debug` or `Display`, and is
   never moved: the card holds a reference into the page. Backspace zeroes the removed byte, not only the length. On
   Enter, Esc, card close and drop, the whole capacity is wiped with volatile writes.
2. **Teardown wipe (kernel).** Pages mapped `MAP_SECRET` are zeroed by the kernel on unmap and on process teardown,
   before their frames return to the free list (`kernel/src/mm/pmap.rs:1575`, `kernel/src/mm/frame.rs:509`). That
   covers the WM's panic path, which exits without unwinding (`userland/neo-init/src/main.rs:9277`), so `Drop` never
   runs there. The PBKDF2 output buffer and its scratch also live in that page.
3. **The PMK in userland, in place.** On Enter, the card derives the PMK (PBKDF2-HMAC-SHA1, 4096 rounds, the SSID as
   salt; the function at `kernel/src/net/wpa/kdf.rs:27`, mounted with the RustCrypto `pbkdf2` and `sha1` crates)
   **into a destination inside the secret page**, using the vault's guarded-output discipline
   (`userland/vault-core/src/lib.rs:121-126`) rather than a return-by-value key. It then wipes the passphrase,
   calls the syscall with the PMK's address, and wipes the PMK whatever the call returned.
4. **The syscall's copy (kernel), following `sys_net_tcp_enable_tls_impl`** (`kernel/src/arch/x86_64/syscall.rs:6294`):
   - check the user PMK buffer writable;
   - copy it in with the fault-tolerant copy;
   - zero the user copy with `zero_user_bytes` (`:1972`) **before** anything is queued;
   - a wipe that faults returns `EFAULT`, the kernel scratch is wiped, and nothing is queued;
   - the kernel scratch is wiped on every return.
5. **The mailbox and the worker's storage (kernel).** §2.5 has the ownership rules. The mailbox holds at most one
   pending request. Dequeuing copies the PMK into the worker's fixed buffer and zeroes the mailbox slot in place,
   under the mailbox lock.
6. **Handshake material.** The 4-way's PRF output, PTK and GTK scratch move from heap `Vec`s and `Clone`/`Debug`
   types (`kernel/src/net/wpa/kdf.rs:36`, `:85`, `:100`; `driver:3823`, `:3914`) into fixed guarded buffers with no
   `Clone` or `Debug`. They are wiped on success **and** on every failure return (M3 timeout `driver:3860`, register
   write failure `:3494`), not only after install. Chip-write scratch (`driver:3489`) is wiped after each write.
7. **USB and hardware copies.** Key register words travel in vendor-request setup fields (`driver:1313`) into xHCI
   EP0 setup TRBs (`kernel/src/drivers/usb/xhci.rs:2549`). Key writes use a `secret` flag: once the completion event
   retires the TRB, the host zeroes that ring entry. On disconnect, interface down and request replacement, the
   worker clears the chip's pairwise and group key slots while the device is reachable (a stated limit otherwise).
8. **No secret formatting.** Secret types don't implement `Debug` or `Display`, so a `{:?}` won't compile. A host
   test checks those trait bounds at compile time. Review rule: no `assert!` or `unwrap`/`expect` message takes a
   secret operand; the review greps the files that touch secrets for it.

### 2.4 The syscall contract

**`SYS_WIFI_JOIN(ssid_ptr, ssid_len, key_ptr, key_len, flags) -> i64`** gets a number reserved outside the full
compositor block (`kernel/src/arch/x86_64/syscall.rs:308-358`). It is mirrored in libneo with feature-off `ENOSYS` in
both. It is **asynchronous**: success returns the request's generation (a `u64`, never 0). The result comes from
`SYS_WIFI_STATUS` and the verdict line.

| Check, in order | Result on failure |
|---|---|
| Feature off (no `--wifi-dongle`) | `ENOSYS` |
| The caller holds the input system: `caller_holds_input_system()` (`:10511`), the same check activation uses (`:10231`). Focus objects and activators are not enough: clients can mint those (`:10155`, `:10179`, the warning at `:10220`) | `EPERM` |
| `flags` uses only known bits: `OPEN` (bit 0), `CANCEL` (bit 1). Unknown bits are refused; `OPEN` and `CANCEL` together are refused | `EINVAL` |
| `CANCEL`: `ssid_ptr`/`ssid_len` and `key_ptr`/`key_len` all zero | `EINVAL` |
| Join: `ssid_len` from 1 to 32. The range is in the user half without overflow (`validate_user_buf`, `:1678`) | `EINVAL` / `EFAULT` |
| `OPEN`: `key_ptr` null and `key_len` 0 | `EINVAL` |
| WPA2: `key_len` exactly 32, the range valid, **every page of it writable** (`check_user_writable`) | `EINVAL` / `EFAULT` |
| Copy the SSID and the key in with the fault-tolerant copy (`:1822`) | `EFAULT`, scratch wiped |
| Zero the user key with `zero_user_bytes` before queuing (TLS precedent, CP-99) | `EFAULT`, scratch wiped, nothing queued |
| No MT7601U bound, or the driver disabled by §1.3 | `ENODEV`, scratch wiped |
| Queue the request (§2.5) | the generation |

**`SYS_WIFI_STATUS(out_ptr, out_len)`** copies out `{generation, stage, code, link_up}` for the latest request. It
holds no name, no address and no key. It takes the same input-system check. The Join card polls it to show progress.

**Revocation:**
- The authority is the input-system handle. When the WM exits, its handles drop. The kernel's handle-drop path for
  that handle posts a `CANCEL` for the current request; the reason is `wm-gone`.
- A restarted WM can join again; it can't read or resume the old request.

### 2.5 The worker: ownership, lock order and teardown

**One kernel thread, `wifi-join`, owns every request's lifecycle.** The syscall only enqueues, and never waits for
the worker.

- **The mailbox** is a single-entry slot under its own lock, `WIFI_MAILBOX`. **That lock is a leaf: nothing is
  acquired while holding it.**
  - The syscall takes it only to:
    - write a new request (zeroing any request still waiting there);
    - raise `cancel_gen` to the new request's generation.
  - The worker takes it only to dequeue.
  - Neither ever holds it while taking the device lock, so the secret-and-device inversion relay 937 describes can't
    happen.
- **The device lock** (`USB_DEVICE`, ordered) is taken by the worker for one bounded operation at a time:
  - a scan hop, one auth exchange, one association exchange, one handshake message, one key write;
  - with interrupts off, as the existing RX and TX paths require (`driver:4878`, `:4889`, `:5284`);
  - each operation is bounded by the existing budgets (`SCAN_BULK_BUDGET`, the MCU response budget);
  - the lock is released between operations, so the net-rx path never spins behind a long radio wait.
  - Today `run_configured_association` holds the guard across the whole of `maybe_associate` (`driver:5220`). The
    worker splits it at those boundaries.
- **One reader of management and EAPOL frames during a join.** While a request is active, the data path's RX
  (`driver:4007`) hands management and EAPOL frames to the worker's queue instead of dropping them (`driver:3412`).
  So the data path can't consume a handshake frame.
- **Generations.** Each request gets a generation. Replacing the globals `CONNECTED`, `GTK_INSTALLED` and `LINK_UP`
  (`driver:511`, `:516`, `:526`), the status is one record `{generation, stage, code, link_up}`, published only by
  the worker and only for the current generation.
- **Cancellation points.** The worker compares its generation with `cancel_gen`:
  - before each bounded operation;
  - before using the key;
  - before publishing association;
  - before starting DHCP;
  - before publishing the verdict.
- **Teardown order, the same for replacement, `CANCEL`, `wm-gone` and interface down.** These steps complete before
  the worker takes the next request:
  1. stop DHCP for this generation;
  2. mark `wlan0` down;
  3. clear the chip's key slots (if reachable);
  4. zero the worker's PMK, PTK and GTK buffers and the retired TRBs;
  5. publish the terminal verdict for the old generation (`superseded`, `cancelled`, `wm-gone` or `down`);
  6. only then take the next request.
  So an old request can't resurrect the link or erase its replacement's secret: the replacement's secret is in the
  mailbox, which the old request never touches.
- **`wlan0` is registered once.** The first successful join registers it (`kernel/src/drivers/net/mod.rs:55`
  appends). Later joins reuse that index and only flip its state. Interface down is a worker request like any other.
  Today's net device has no down method (`kernel/src/net/device.rs:63`), so the down flag lives in `WifiNetDevice`
  and its TX and RX return early without taking the device lock.
- **Joining during the boot scan.** The worker starts after bind. A request that arrives while bind's scan is still
  running waits in the mailbox. There is no interruption.
- **Rescan rule.** If the target's name is in the table and the last survey is less than 120 s old, the worker parks
  directly on a candidate's channel (the targeted path). Otherwise it runs **one** survey for this request. That
  avoids an unconditional retune before each join, given the MCU-wedge comment (`driver:4077-4083`).
- **Terminal device states.** A latched unusable command path (`driver:1238`) or a retune failure (`driver:4102`)
  ends this and every later request with `code=24` / `31` until replug or reboot. The device is not reusable then.
- **Governance liveness (I-14).** No governance lock is taken. Every wait is bounded. Cancellation is honoured within
  one bounded operation.

## 3. Item C: the first blind run, conclusive from photos

### 3.1 The verdict codebook

Each line reports the **observed terminal condition**, not a root cause. Advice, where given, is labelled as advice.

`wifi: result req=<generation> stage=<stage> code=<n> [detail]`: exactly one per request, printed by the worker after
its teardown. `req=` stops a stale verdict being mistaken for the current one.

| Stage | Code | Observed condition | Detail printed |
|---|---|---|---|
| image | 1 / 2 / 3 | firmware module absent / short / hash mismatch | — |
| device | 10 | no MT7601U present | — |
| device | 11 | present on a controller we don't drive (EHCI) | the controller's PCI address |
| device | 12 / 13 | enumeration or endpoint setup failed / DMA arena allocation failed (`driver:4981`, `:5018`) | the step |
| radio | 20 / 21 | firmware upload timed out / device unresponsive (`driver:1962`, `:1964`) | the budget used |
| radio | 22 / 23 / 24 | MCU init failed / EEPROM or calibration invalid / command path latched unusable | the step |
| request | 40 / 41 / 42 / 43 / 44 | refused / superseded / cancelled / interface down / WM gone | — |
| scan | 30 / 31 | scan empty / retune failed | channels completed, frames dropped by class |
| match | 50 / 51 | no network with that name / name matches but security doesn't fit | count by name, count wrong-security, and the parsed AKM/cipher/MFP class of the first mismatch |
| assoc | 60 / 61 | auth status ≠ 0 / association status ≠ 0 | the status code |
| assoc | 62 / 63 | auth timeout / association timeout | TX completions and directed RX counts (`driver:3677`) |
| keys | 70 | handshake timeout | the last message seen (none, M1, M3) |
| keys | 71 | handshake rejected | deauth reason code. *Advice:* check the password, and whether the AP's RSN element matches (`driver:3830`) |
| keys | 72 / 73 | key install failed / no GTK | the step |
| lease | 80 / 81 / 82 / 83 / 84 | no offer / offer, no ack / NAK / lease invalid / DHCP interface ≠ `wlan0`'s registered index | the last DORA transition |
| online | 90 / 91 | DNS failed / TCP connect failed, both over `wlan0` | — |
| online | 0 | lease valid, then a DNS lookup and a TCP connect over `wlan0` succeeded | — |

### 3.2 The lines on screen, and every emitter that must change

**Each stage prints its own line on the way.** The stage lines and their pass conditions are in §3.3.

**Under `net-log-redact` (on in the `--wifi-dongle` image),** each emitter that names a network, an address or a key
changes at its source:

| Emitter | Today | In this image |
|---|---|---|
| `driver:5068-5080` | every scanned BSSID and SSID | counts only |
| `driver:5204-5213` | `STATE bss` lines | counts only |
| `driver:4114` | failover BSSID | `candidate i/K ch=C` |
| `driver:3531` | AP address and its register form | omitted |
| `driver:3644` | association address | omitted |
| `driver:3329` | raw TX dump | not compiled |
| `driver:4412` | the device MAC | vendor half only |
| `kernel/src/net/dhcpv4.rs:317`, `:328` | lease addresses | `present` |
| `driver:5336`, `:5380` | lease and result addresses | `present` |

The other two output routes:
- **The panic path** (`kernel/src/panic.rs:49`, mirrored to screen and sink by `serial.rs:92`) is covered by §2.3
  step 8.
- **SSIDs in the association frame and the DMA buffers** (`driver:3708`) are never dumped in this image.

### 3.3 Stages, what each one localises, and the traps

| Stage | Pass | A failure localises to (not a proven cause) |
|---|---|---|
| Controller (existing `usb-summary`) | the AMD xHCI running | USB host, before Wi-Fi. The boot prints its own result line, so a missing Wi-Fi verdict is explained |
| Device | `mt7601u: bound 148f:7601 port=P hub=H speed=high` | codes 10-13. A dongle in a USB 2.0 socket is "present on EHCI, not driven" (11), not a failure |
| Firmware | module `ok`, `cold upload` | codes 1-3 or 20-21. A timeout records the budget, not "xHCI timing" (power or a stalled endpoint fit too) |
| Radio up | the existing MCU, EEPROM and calibration lines | codes 22-24 |
| Scan | `bss total` > 0, plus step 2's drop counter line | code 30. Zero networks: no AP in range, the AP on a channel not heard, or the RX path; the counts narrow it |
| Join | `wifi: join requested req=G ssid_len=N security=wpa2` | absent: the card or the syscall |
| Match | `K candidate(s)` | codes 50-51. A typo and a powered-off AP look the same as a hidden or 5 GHz-only AP; the line doesn't guess which |
| Auth/assoc | statuses 0 | codes 60-63. A timeout can be TX, RX, steering or AP silence; the counters narrow it |
| Keys | `4way m1 m2 m3 m4`, `gtk installed` | codes 70-73 |
| Interface | `wlan0 index=I dhcp_if=I` | code 84 when they differ. `main` already binds DHCP to the registered index (`driver:5237`, `:5266`), so a non-zero index is not a failure |
| Lease | `wlan0: link up ip=present router=present dns=present` | codes 80-83. No offer can also be a server with DHCP off |
| Online | `stage=online code=0` | codes 90-91 |

**Traps, pre-seeded:**
- the hub shared with the stick (bandwidth, port power saving: a second `bound` line);
- the AMD xHCI's event and MCU-response timing;
- the dongle routed to EHCI (code 11);
- endpoint or arena allocation failures (code 12/13);
- an invalid EEPROM or calibration (code 23);
- a latched command path (code 24);
- a stale scan or channel (the rescan rule, §2.5);
- the MCU wedge on retune (`driver:4077`);
- stale interface or DHCP state on rejoin (generations, §2.5);
- WPA2 networks with MFP required, or WPA3-only (code 51 with the parsed class).

**DMA isolation:** the machine's class comes from `dma_isolation_logic` (`kernel/src/drivers/dma_isolation_logic.rs:109`,
`:150`). That covers table readability and IOMMU PCI functions too, not only "no DMAR, no IVRS". Both no-IOMMU and
not-driven run arena-only with the notice on screen. Arena validation is not hardware remapping, and the notice says
so.

## 4. Item D: the cold lease, and the QEMU-first split

### 4.1 What QEMU and the host prove first

**Host tests:**
- the join state machine as a pure module (`wifi_join_logic`). Every interleaving: a duplicate join, replacement at
  each stage, `CANCEL` and down at each stage, a join during the boot scan, no device, `wm-gone`. Each must end in
  exactly one verdict for the right generation, with the zeroing step before the next request;
- the syscall's validation table (§2.4) as a pure function;
- the `SecretLine` editing and wipe, including the bytes removed by backspace;
- the mask: the rendered pixels for password lengths 1, 8 and 63 must be identical;
- compile-time checks that the secret types implement none of `Clone`, `Copy`, `Debug`, `Display`;
- PBKDF2 against the IEEE 802.11i published vectors, read raw.

**QEMU, `wifi_join_secret` (merge-blocking for B).** The real syscall, mailbox, worker, generations and teardown run
against a **scripted radio**: a test backend behind the same driver seam the worker calls. It scripts scan results,
auth, association and a WPA2 4-way, with the authenticator half modelled on `wpa3_sae`'s MockAp. Only the radio is
replaced. It drives:
- a canary passphrase typed with QEMU `sendkey`;
- replacement mid-handshake, `CANCEL`, down, a WM kill (including a panic), and a client without the input system
  (`EPERM`);
- the bad inputs: SSID 0 and 33, a 31-byte key, unknown flags, a key spanning an unmapped page, a read-only key page.

It checks:
- the canary, its PMK (hex and raw) and the PTK appear on no serial, sink or panic output. The SSID is excluded from
  the framebuffer check only, because the card shows it on purpose;
- the mask pixels don't vary with length;
- after each teardown, a test-only probe reports one boolean, `wifi_secret_storage_zero=true` (worker buffers,
  mailbox, retired TRBs);
- after a WM kill, the freed `MAP_SECRET` frames read zero;
- exactly one verdict per generation, and no stale `online` verdict after a replacement.

**Not proven by these:** the real radio, OT-39's paths and the Lenovo's xHCI and hub. The existing
`mt7601u_wlan0_dora` and `wpa3_sae` scenarios are prerequisites for the logic, not coverage of the production worker
(they don't run it).

### 4.2 The cold proof on silicon

- **Cold:** the dongle and the hub lose power between boots (unplugged, or the machine fully off with the hub
  unpowered), and the screen shows `firmware: cold upload`. A resident firmware (`driver:2015`) makes it a warm run,
  which doesn't count.
- **Isolated:** the AX88179 is unplugged, so DNS and TCP can only use `wlan0`. If it stays plugged in, the online
  stage must show the route went through `wlan0`.
- **Passed:** `wifi: result req=G stage=online code=0` on two cold boots, each after one join through the card.
  The photos of the scan, match, keys, lease and verdict lines are the evidence. The RETURN quotes them; the lines
  already carry no addresses.

## 5. Gates and kill-switches

- **A:** `--wifi-dongle` off ≡ image A, bit for bit (the recipe's comparison). The firmware-module cell (§1.3).
- **B:** the quick tier with `wifi_join_secret` merge-blocking. Reviews:
  - a second reviewer from outside the pair (new syscall, new lock);
  - a security read (stand-ins first);
  - a cross-family AAG lens on the worker and lock order.
  - The concurrency pitfall bank is consulted for the mailbox, the worker and the IF-off device-lock discipline.
  - `MAP_SECRET`'s teardown wipe is a memory-manager change: its own small rung, with its own test, before B.
- **C and D:** acceptance milestones, not merge gates.
- **I-14:**
  - the worker takes no governance lock; every wait is bounded; the mailbox lock is a leaf;
  - the device lock is held IF-off for one bounded operation at a time;
  - the isolation notice is the machine's real class (§3.3).

## 6. Prior art for credential entry (the 2026-10-27 survey rule)

Design only; no code is taken. Relay 937 re-checked the reachable rows.

| Project | What it does | Licence | Head checked | What we take |
|---|---|---|---|---|
| OpenBSD `ifconfig` + `net80211` | PBKDF2 in userland (`sbin/ifconfig/ifconfig.c:2323`); only the PSK enters the kernel (`SIOCS80211WPAPSK`, root only, `sys/net80211/ieee80211_ioctl.c:702`); the get call hides the key (`:715-721`). It also derives the SAE PT (`ifconfig.c:2327`), so its interface is broader than a PMK-only one. The passphrase isn't explicitly wiped | BSD-style headers on these files | `0e4e76f4286b`, 2026-12-13 | The split: the passphrase never reaches the kernel, and the kernel never returns the key. Plus the wipe OpenBSD omits |
| Raspberry Pi Imager | Writes Wi-Fi settings to a first-boot TOML on the FAT boot partition, applied once (`doc/os_customisation_formats.md:17`); a 64-hex value is a raw PSK (`src/customization_generator.cpp:50`) | Apache-2.0 for its main code (`license.txt`) | `59702384339f`, 2026-12-11 | Rejected: it leaves a usable secret (even a PSK) at rest on media we can't wipe |
| NetworkManager | Secret agents; `NOT_SAVED` secrets (`src/libnm-core-public/nm-setting.h:48`, `:63`; `psk-flags`, `nm-setting-wireless-security.c:1632`) | GPL-2.0-or-later for the daemon component surveyed (`nm-agent-manager.c:1`); the project is mixed GPL-2.0-or-later / LGPL-2.1-or-later | `487fc645cc13`, 2026-12-10 | Not saved by default |
| iwd | An agent API; saved networks can hold `PreSharedKey` | not checked here: the host was refused; recalled as LGPL-2.1-or-later | not checked | Save the PSK, never the passphrase (later) |
| hostap / wpa_supplicant | Keys appear in debug output only with `-K` | not checked here: the host was refused; recalled as BSD-3-Clause | not checked | No "show keys" switch exists in ours at all |
| Ours: the lock screen | `keys::Line` with a volatile `wipe()` (`userland/neo-atrium/src/keys.rs:177`); the prompt log names only the prompt (`desktop_session/lock.rs:716-721`) | MPL-2.0 | `main` | The field and the wipe. Not reused as is: `Line` derives `Clone` and `Debug` (`keys.rs:127`), backspace only shortens it (`:151`), and the mask follows the length (`desktop_session.rs:1109-1124`) |
| Ours: the vault (ADR-075) | Guarded, non-`Clone`, non-`Debug` secret types; in-place KDF output (`userland/vault-core/src/lib.rs:58`, `:75`, `:121-126`); a stated dump and physical-access boundary (ADR-075 `:35`, `:45`) | MPL-2.0 | `main` | The ownership discipline and the threat boundary (§2.2). Later, "remember this network" |

## 7. Open questions

1. **J.c.:** MediaTek firmware in CI-built images (§1.2). Asked by the PM.
2. **PM:** whether `MAP_SECRET` (a kernel memory-manager change) is accepted as the way to make the WM-panic wipe
   true. The alternative is narrowing guarantee 3 to exclude an abnormal WM exit.
3. **PM:** the syscall number's block.

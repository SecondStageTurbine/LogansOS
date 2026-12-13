<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: the shortest honest road to a Wi-Fi lease on the Lenovo, through the MT7601U dongle

**Status:** design only; no build. **Revision 3** (2026-12-13), after relay 946's review
(`Plans/RETURN-2026-12-13-mt7601u-lenovo-lease-note-r2-jarvis.md`): a key inventory by stage replaces "one live
PMK"; admission and loss of authority are one transaction on an owner epoch; a join can wait while the dongle binds;
every accepted request keeps its verdict through an event ring; abnormal key-bearing USB transfers are retired
before they are zeroed; the success lifecycle is separated from teardown; the codebook and tests are closed out.
Revision 2 answered relay 937 (`Plans/RETURN-2026-12-13-mt7601u-lenovo-lease-note-jarvis.md`). **Seat:** R. **Base:** `main` at `e463a51e5` (the review's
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
  `mt7601u: firmware module absent|short|long|hash-mismatch|ok`. Any result but `ok` marks the driver disabled for this
  boot, so it never uploads a bad blob.
- `load_firmware` uses the validated slice only. It prints `firmware: cold upload` or `firmware: resident`, so a cold
  proof can show that the upload really ran (§4.2).
- **The QEMU cell** stages five variants (missing, short, long, wrong hash, valid) and checks the line for each. Device
  presence plays no part.

## 2. Item B: joining a network at run time

### 2.1 What exists and what is new

Bind already only scans and parks the device (`driver:5093-5103`). Association runs later, from
`run_configured_association` (`driver:5112`), today called by the bare-metal scenario's run function. What is new is
a **production join path**:
- a request from the owner (§2.4);
- a **worker** that owns each accepted request's lifecycle (§2.5);
- repeated joins, replacement, cancellation, loss of authority and interface down;
- exactly one **join verdict** per accepted request, and later **link events** for a request that went online (§2.6).

**Scope of version 1:** WPA2-PSK with CCMP, and open networks. Anything else is refused.
- **WPA3-SAE is refused** because a WPA2 PMK is not an SAE password (`kernel/src/net/wpa/sae_sm.rs:90-99`).
- **A saved credential is not in v1.** When it comes (the vault, ADR-075), it is bound to the network name and AKM.
  A PMK is password-equivalent for that WPA2 network.

### 2.2 The secret-handling contract

**Threat boundary (ADR-075 §§35, 45):**
- In scope: our log, sink, progress-console, panic and pixel outputs; ordinary reuse of freed process and kernel
  memory; abnormal exit of the WM.
- Out of scope: physical memory access, a debugger, a VM snapshot, a privileged capture.

**Guarantees** (each has its mechanism in §2.3-2.5 and its test in §4.1):
1. **Nothing about the passphrase or a key is ever formatted.** No log, sink, progress-console or panic line, and no
   pixel beyond the fixed mask. Secret types implement neither `Debug` nor `Display`, and are never assertion
   operands.
2. **The assembled passphrase exists only in the WM's secret page** (the `SecretLine` buffer) **and never reaches the
   kernel.** This covers the assembled entry buffer; the per-key input events are a stated limit below.
3. **Every buffer in the key inventory below is zeroed on every path the code controls,** before the step that ends
   its owner's use is published. That covers success, error, cancel, replacement, loss of authority, interface
   down and WM exit, including a WM panic, through the secret page (§2.3 step 2).
4. **A bounded key inventory with one owner per stage.** It replaces revision 2's "at most one live PMK", which
   §2.5's own pending-plus-active design contradicted.

**The key inventory: every copy of a PMK, by stage**

| # | Where | Owner | Exists from → to | Count at most | Wiped by |
|---|---|---|---|---|---|
| K1 | the WM's secret page: the PBKDF2 output | the Join card | derivation → syscall return | 1 | the card, every return; the kernel's secret-page teardown on WM exit |
| K2 | the syscall's guarded stack buffer `JoinScratch` (32 bytes, fixed, no `Clone`/`Debug`) | the syscall | copy-in → return | 1 per call in flight | explicit volatile wipe on every return, including a fault part-way through the copy |
| K3 | the mailbox's pending slot | the mailbox (leaf lock) | admission → dequeue or replacement | 1 | dequeue (copied to K4, slot zeroed in place) or replacement (zeroed before the new one is written), under the mailbox lock |
| K4 | the worker's active buffer | the worker, for one generation | dequeue → that generation's teardown | 1 | teardown step 4 (§2.6) |
| K5 | the 4-way's derived material: PRF output, PTK (KCK, KEK, TK), GTK | the worker, for the active generation | derived → installed (TK, GTK) or → teardown (KCK, KEK) | 1 set | TK and GTK scratch: after install, success or failure. KCK and KEK: kept while the link is up, for group rekeys; wiped at teardown |
| K6 | key words in EP0 setup TRBs and the chip-write scratch | the xHCI ring, for one tracked transfer | submission → retirement (§2.5, retirement) | 1 transfer | after retirement, normal or forced; never while the controller may still own it |
| K7 | the chip's key table | the device | install → clear | 1 pairwise + 1 group | teardown step 3, under the same retirement rule |

**At rest, simultaneously:** at most K3 (one pending request) plus K4 and K5 (one active request). **Transiently:**
K1 and K2 for one join call, and K6 for one transfer. **Never:** a copy per candidate. `AssocTarget` stops carrying the
PMK (today `driver:577`, cloned at `:4062` and `:4111`); the association borrows K4.

**Not guaranteed (stated limits):**
- **Per-key input events:** HID reports, kernel input-ring slots, focus events, the WM's event array and decoded
  `Key::Char` values (`userland/neo-atrium/src/keys.rs:10`, `:25`). The WM zeroes its event array after each decode
  and drains and zeroes its focus queue when the card closes. Kernel input-ring slots are overwritten as the ring
  wraps; they aren't scrubbed in v1.
- **Compiler and library temporaries:** register spills and stack temporaries, including RustCrypto's internal
  PBKDF2 and HMAC state. In-place output reduces them; nothing proves them absent. "In the page" means only
  storage the caller places there itself.
- **Kernel-memory reads by the kernel itself** (the HHDM), and **the device after unplug**.

### 2.3 The mechanisms

1. **The secret page (userland).** The password field is a `SecretLine`. It edits in place inside a page from
   `SYS_MAP_SECRET` (its own rung: `docs/DESIGN-2026-12-13-secret-pages.md`, branch `claude/ot131-secret-pages`).
   - It has no `Clone`, `Copy`, `Debug` or `Display`, and is never moved.
   - Backspace zeroes the removed byte.
   - The whole capacity is zeroed on Enter, Esc, card close and drop.
2. **Teardown wipe (kernel).** The secret-page rung zeroes such frames on unmap and on process teardown: after the
   TLB shootdown, before the free. That covers the WM's abort panic (`userland/neo-init/src/main.rs:9277`).
3. **The PMK in userland, in place.** PBKDF2-HMAC-SHA1, 4096 rounds, the SSID as salt, written into K1 inside the
   page, using the vault's guarded-output discipline (`userland/vault-core/src/lib.rs:121-131`).
   - Then the passphrase is wiped.
   - Then the syscall is called with K1's address.
   - Then K1 is wiped, whatever the call returned.
4. **The copy-in (kernel)** never uses `copy_user_bytes`. That helper copies into a `Vec`'s capacity before setting
   its length (`kernel/src/arch/x86_64/syscall.rs:1822-1828`), so a fault part-way through can free copied key
   bytes the caller never sees.
   - Instead, the fault-tolerant `user_copy` writes straight into `JoinScratch` (K2), a fixed 32-byte buffer on the
     syscall's stack. A partial copy stays inside K2, and K2 is wiped on every return.
   - The user copy is zeroed with `zero_user_bytes` (`:1972`) after `check_user_writable`, following the TLS
     precedent (`:6294-6322`).
   - A fault during that wipe returns `EFAULT` and nothing is queued. The user page may then be partly wiped; the
     guarantee is "nothing queued", not "the user copy erased" (the precedent's own note).
5. **The mailbox and the worker (kernel):** §2.5.
6. **Handshake material (K5)** lives in fixed guarded buffers, with no `Clone` or `Debug`. Every exit wipes them:
   success, M3 timeout (`driver:3808`/`:3860`), M3 MIC or parse failure (`:3889`, `:3891`), GTK unwrap failure
   (`:3963`), M4 transmit error, the first key-write failure (`:3494`) and cancellation. Chip-write scratch
   (`driver:3489`) is wiped after each write.
7. **USB key transfers (K6) and the chip table (K7):** the retirement rule in §2.5.
8. **No secret formatting:** the secret types don't implement `Debug` or `Display`, so a `{:?}` won't compile. A
   compile-time test checks the trait bounds. Review rule: no `assert!`, `unwrap` or `expect` message takes a secret
   operand.

### 2.4 The syscall contract

`SYS_WIFI_JOIN(ssid_ptr, ssid_len, key_ptr, key_len, flags) -> i64` and `SYS_WIFI_STATUS(out_ptr, out_len) -> i64`.
Numbers come from the block the PM claims (proposed in the secret-page note §8), mirrored in libneo, with feature-off
`ENOSYS` in both.

**Synchronous refusals are outside the verdict protocol.** A refused call gets an errno, no generation, no worker
event and no verdict line. The card shows the refusal. Revision 2's code 40 is removed.

**The owner epoch (admission versus loss of authority).** The kernel keeps `WIFI_OWNER_EPOCH`, a counter changed
only under the mailbox lock.
- **The loss hook.** An InputSystem handle can leave a process through close, revoke, drain or process exit; every
  one passes the handle-removal chokepoint (`kernel/src/sched/process.rs:2278`, `notify_removed`). There the kernel
  takes the mailbox lock, which is a leaf (nothing is acquired under it, so taking it under the handle-table lock is
  safe). Under it:
  1. it increments `WIFI_OWNER_EPOCH`;
  2. it zeroes K3 and records a `wm-gone` terminal event for the pending request;
  3. it raises `cancel_through` to cover the active request, if that request's owner epoch is older.
  A delayed old event carries the epoch it retires, so it can never cancel a request admitted under a newer epoch.
- **Admission is one transaction against that hook:**
  1. read `E = WIFI_OWNER_EPOCH` **before** the holder check;
  2. check `caller_holds_input_system()` (`syscall.rs:10511`, which requires the InputSystem kind with USE and
     SYSTEM rights, `process.rs:2432`);
  3. validate and copy (table below);
  4. under the mailbox lock: if `WIFI_OWNER_EPOCH != E`, refuse with `EPERM` and wipe K2. Otherwise admit, with
     `owner_epoch = E`.
- **Why that is enough:**
  - If the holder left before step 1, step 2 fails.
  - If it left after step 2, its hook either ran before step 4 (the epoch differs, so the join is refused) or runs
    after it (and then cancels what was just admitted).
  - So an admitted request can't outlive the authority that admitted it.

**Validation, in order:**

| Check | Result |
|---|---|
| Feature off | `ENOSYS` |
| Epoch read, then the holder check | `EPERM` |
| `flags` uses only `OPEN` (bit 0) and `CANCEL` (bit 1), not both | `EINVAL` |
| `CANCEL`: all four pointer and length arguments zero. Allowed in any device state, so retained state can always be retired | `EINVAL` |
| Join: `ssid_len` 1-32, range valid (`validate_user_buf`, `:1678`) | `EINVAL` / `EFAULT` |
| `OPEN`: key null and `key_len` 0 | `EINVAL` |
| WPA2: `key_len` exactly 32, range valid, every page writable (`check_user_writable`) | `EINVAL` / `EFAULT` |
| Copy the SSID and key into K2 with `user_copy` (step 4 above) | `EFAULT`, K2 wiped |
| Zero the user key (`zero_user_bytes`) | `EFAULT`, K2 wiped, nothing queued |
| Device state `Absent`, `Disabled` (§1.3) or `Terminal` | `ENODEV`, K2 wiped |
| Under the mailbox lock: the epoch check, then admit or replace | the new generation, or `EPERM` |

**Device states for admission:**
- `Discovered`: the dongle enumerated (`148f:7601`) and bind is running, including bind's boot scan (`driver:5063`,
  before `BOUND` at `:5098`).
- `Bound`.
- Both admit a join.
- If bind then fails, the worker retires the pending request with a device or radio verdict and zeroes K3.

**`SYS_WIFI_STATUS` is scoped to the owner epoch.** It returns the latest record `{generation, stage, code,
link_up}` only if that record's `owner_epoch` equals the current one. Otherwise it returns an empty record
(generation 0). A restarted WM can't read the old WM's requests. Records hold no names, addresses or keys.

### 2.5 The worker: ownership, ordering, retirement

**One kernel thread, `wifi-join`.** The syscall only admits, and never waits for the worker.

- **The mailbox** (`WIFI_MAILBOX`, a leaf lock) holds:
  - K3, the pending request;
  - `WIFI_OWNER_EPOCH`, `cancel_through` and the next generation;
  - the status record;
  - an **event ring** of terminal events `{owner_epoch, generation, stage, code}`, 16 entries.
- **The event ring is how no accepted request vanishes.** When request C replaces pending B, the admission zeroes
  B's key and appends B's `superseded` event under the same lock. B's verdict survives without its key. The worker
  drains the ring and prints one verdict line per event. If the ring is full, the oldest entries are counted in a
  `verdicts_dropped=` field on the next line, so nothing is lost silently.
- **The ordering point** is the mailbox lock. Every cancellation check (the worker compares its active generation
  with `cancel_through`) and every status or event publication happens under it. So a cancel and a publication
  can't interleave.
- **The device lock** (`USB_DEVICE`) is taken for one bounded operation at a time, with interrupts off, never
  together with the mailbox lock in either order. Today `driver:5220` holds it across the whole association; the
  worker splits it at operation boundaries.
- **One reader** of management and EAPOL frames during a join: the data path's RX (`driver:4007`) hands them to the
  worker's queue.
- **Cancellation points**, all under the mailbox lock: before each bounded operation, before key use, before
  publishing association, before DHCP, and before the verdict.
- **DHCP per generation.** Today's client is one shared instance (`kernel/src/net/dhcpv4.rs:23`). The worker tags it
  with the generation that started it, and stopping a generation stops it.
- **Rescan rule:** if the target's name is in the table and the last survey is under 120 s old, park directly on a
  candidate's channel; otherwise run one survey for this request.

**Retirement of key-bearing transfers (K6, K7)**, for every exit, including abnormal ones:
1. Every vendor request that carries key words is a **tracked secret transfer**. Its ring entries and data buffer are
   recorded, and they stay recorded across retries.
2. **Normal completion:** after the transfer event retires it, the host zeroes its setup TRB and data buffer.
3. **No completion, a stall or a desync** (`kernel/src/drivers/usb/xhci.rs:2581`, `:2591`, `:2600`): the worker
   stops EP0 and waits, bounded, for the command to complete. Stop Endpoint and Reset Endpoint exist
   (`xhci.rs:1144-1151`, used for bulk recovery at `:2208-2211`). Then it moves the dequeue pointer past the entry
   (`cmd_set_tr_dequeue`, `:1158`). The ring is host-owned again, so the entry and the buffer are zeroed. Zeroing
   never happens while the controller may still own the entry.
4. **The chip-clear writes** (teardown step 3) follow the same rule.
5. **If the stop, reset or clear can't complete within its budget,** the device goes `Terminal`:
   - the verdict is `radio code 26` (a key transfer not retired) or `27` (chip keys not confirmed cleared);
   - no further request is admitted (`ENODEV`);
   - the line says the erasure is **not confirmed**.
   Recovery is a controller reset or a reboot, never silent reuse.

### 2.6 Lifecycle: the join verdict, the online link, and teardown

- **Join verdict, exactly one per accepted generation:**
  - `online code=0` once the lease is valid and a DNS lookup and a TCP connect over `wlan0` succeeded;
  - or a failure code;
  - or a request code: superseded, cancelled, down, wm-gone.
- **On success: no teardown.** Only the success-only scratch is wiped: PRF output, TK and GTK scratch,
  chip-write scratch and retired TRBs. The link stays up. The worker keeps K4 (the PMK) and K5's KCK and KEK for
  group rekeys while the generation is active.
- **A generation that went online stays active until** one of:
  - a replacing join;
  - `CANCEL`;
  - loss of authority;
  - interface down;
  - link loss (deauthentication, beacon loss).
  At that point the worker prints a **link event**, `wifi: link ended req=G reason=<…>`. That is a second lifecycle
  line, not a second verdict. Then it runs teardown.
- **Teardown** runs for any generation that ends, after a failure verdict or after a link event. Its steps, in
  order:
  1. stop that generation's DHCP;
  2. mark `wlan0` down (the flag in `WifiNetDevice`, whose TX and RX then return early without the device lock);
  3. clear the chip's key slots under the retirement rule;
  4. zero K4 and K5 and any retained K6;
  5. publish the terminal event;
  6. only then dequeue the next request.
- **`wlan0` is registered once** (`kernel/src/drivers/net/mod.rs:55` appends) and reused; later generations flip its
  state.
- **Terminal device states** (a latched command path, `driver:1238`; a retune failure, `:4102`; an unretired
  transfer): no further admission until a replug or a reboot.

## 3. Item C: the first blind run, conclusive from photos

### 3.1 The verdict codebook

Each line reports the **observed terminal condition**, not a root cause. Advice, where given, is labelled as advice.
**Synchronous syscall refusals aren't verdicts** (§2.4); the card shows them.

`wifi: result req=<generation> stage=<stage> code=<n> [detail]`: exactly one per accepted generation, printed by the
worker from the event ring (§2.5). A later `wifi: link ended req=G reason=<…>` is a lifecycle line, not a verdict
(§2.6).

| Stage | Code | Observed condition | Detail printed |
|---|---|---|---|
| image | 1 / 2 / 3 / 4 | firmware module absent / short / long / hash mismatch (exact length is the acceptance predicate) | — |
| device | 10 | no MT7601U enumerated | — |
| device | 11 | enumerated on a controller we don't drive. Classified from the enumerated controller, never from which socket was used | the controller's PCI address and class |
| device | 12 / 13 | enumeration or endpoint setup failed / DMA arena allocation failed (`driver:4976`, `:4981`, `:5018`) | the step |
| radio | 20 / 21 | firmware upload timed out / device unresponsive (`driver:1962`, `:1964`) | the budget used |
| radio | 22 | MCU initialisation failed | the step |
| radio | 23 | EEPROM or calibration data read failed (I/O) / read but invalid (content) | `io` or `content`, and the field |
| radio | 24 | command path latched unusable (`driver:1238`) | — |
| radio | 25 | deferred post-association calibration failed (`driver:3772`) | the step |
| radio | 26 / 27 | a key transfer not retired / chip keys not confirmed cleared (§2.5); device terminal, erasure not confirmed | the step |
| scan | 30 / 31 | scan empty / retune failed | channels completed, frames dropped by class |
| match | 50 / 51 | no network with that name / name matches but security doesn't fit | count by name, count wrong-security, the first mismatch's parsed AKM/cipher/MFP class |
| assoc | 60 / 61 | auth status ≠ 0 / association status ≠ 0 | the status code |
| assoc | 62 / 63 | auth timeout / association timeout | TX completions and directed RX counts (`driver:3677`) |
| keys | 70 | handshake timeout | the last message seen (none, M1, M3) and the directed RX count |
| keys | 71 | deauthentication or disassociation observed during the handshake | its reason code. *Advice:* check the password, and whether the AP's RSN element matches (`driver:3830`) |
| keys | 72 / 73 | key install failed / no GTK | the step |
| keys | 74 / 75 / 76 | M3 MIC check failed / M3 didn't parse / GTK unwrap failed (`driver:3889`, `:3891`, `:3963`) | — *Advice for 74:* check the password |
| lease | 80 / 81 / 82 / 83 / 84 | no offer / offer, no ack / NAK observed / lease invalid / DHCP interface ≠ `wlan0`'s registered index | the last DORA transition. **Implementation condition for 82:** the DHCP client records a NAK as its own observation; today `dhcpv4.rs:331` drops everything but Offer and Ack, so a NAK can't be inferred from a timeout |
| online | 90 / 91 | DNS failed / TCP connect failed, over `wlan0` | — |
| online | 0 | lease valid, then a DNS lookup and a TCP connect over `wlan0` succeeded; the link stays up (§2.6) | — |
| request | 41 / 42 / 43 / 44 | superseded / cancelled / interface down / WM gone (before going online) | — |

### 3.2 The lines on screen, and every emitter that must change

**Each stage prints its own line on the way.** The stage lines and their pass conditions are in §3.3.

**Under `net-log-redact` (on in the `--wifi-dongle` image)**, each emitter that names a network, an address or a key
changes at its source. Each one that **claims a cause** becomes observations only:

| Emitter | Today | In this image |
|---|---|---|
| `driver:5068-5080` | every scanned BSSID and SSID | counts only |
| `driver:5204-5213` | `STATE bss` lines | counts only |
| `driver:4114` | failover BSSID | `candidate i/K ch=C` |
| `driver:3531` | AP address and its register form | omitted |
| `driver:3644` | association address | omitted |
| `driver:3329` | raw TX dump | not compiled |
| `driver:4412` | device MAC | vendor half only |
| `kernel/src/net/dhcpv4.rs:317`, `:328` | lease addresses | `present` |
| `driver:5336`, `:5380` | lease and result addresses | `present` |
| **`driver:3864`** | the M3-timeout line infers "directed RX zero ⇒ the AP rejected M2 (MIC/PTK)" | `4way: m3 not received directed_rx=N`: observations, no inference. A correct password with an AP that never sends, or RX that loses every directed frame, prints the same numbers and no false claim |

The other two output routes:
- **The panic path** (`kernel/src/panic.rs:49`, mirrored by `serial.rs:92`) is covered by §2.3 step 8.
- **SSIDs in the association frame and the DMA buffers** (`driver:3708`) are never dumped in this image.

### 3.3 Stages, what each one localises, and the traps

| Stage | Pass | A failure localises to (not a proven cause) |
|---|---|---|
| Controller (existing `usb-summary`) | the AMD xHCI running | USB host, before Wi-Fi. The boot prints its own result line |
| Device | `mt7601u: bound 148f:7601 controller=<pci> port=P hub=H speed=high` | codes 10-13. The controller is read from enumeration; a dongle in a USB 2.0 socket may still be on xHCI, or on EHCI (code 11) |
| Firmware | module `ok`, `cold upload` | codes 1-4 or 20-21. A timeout records the budget, not "xHCI timing" |
| Radio up | the existing MCU, EEPROM and calibration lines | codes 22-25 |
| Scan | `bss total` > 0, plus step 2's drop counter line | code 30. No AP in range, an unheard channel, or the RX path; the counts narrow it |
| Join | `wifi: join accepted req=G ssid_len=N security=wpa2` | absent: the card, a refused syscall (shown on the card) or no admission |
| Match | `K candidate(s)` | codes 50-51 |
| Auth/assoc | statuses 0 | codes 60-63 |
| Keys | `4way m1 m2 m3 m4`, `gtk installed` | codes 70-76 |
| Interface | `wlan0 index=I dhcp_if=I` | code 84 if they differ |
| Lease | `wlan0: link up ip=present router=present dns=present` | codes 80-83 |
| Online | `stage=online code=0` | codes 90-91 |

**Traps, pre-seeded:**
- the hub shared with the stick;
- the AMD xHCI's event and MCU timing;
- the dongle on a controller we don't drive (code 11);
- endpoint or arena allocation failures;
- EEPROM read versus content (code 23);
- deferred calibration (code 25);
- a latched command path;
- a stale scan;
- the MCU wedge on retune (`driver:4077`);
- stale interface or DHCP state on rejoin (generations);
- a key transfer that never completes (codes 26/27);
- WPA2 networks with MFP required, or WPA3-only (code 51).

**DMA isolation:** the class comes from `dma_isolation_logic` (`kernel/src/drivers/dma_isolation_logic.rs:109`,
`:150`). Both no-IOMMU and not-driven run arena-only with the notice; arena validation is not hardware remapping.

## 4. Item D: the cold lease, and the QEMU-first split

### 4.1 What QEMU and the host prove first

Every oracle below comes with a **deliberate leak as its negative control**: a test-only fault that keeps one
covered copy, or prints one. The oracle must fail on it, which proves it can see the leak it guards against.

**Host tests:**
- the join and lifecycle state machine as a pure module, covering every interleaving:
  - a duplicate join;
  - replacement at each stage, including **B accepted pending and replaced by C before dequeue** (B must get exactly
    one `superseded` verdict, and its key must be zeroed);
  - `CANCEL`, down, link loss and `wm-gone` at each stage;
  - **admission racing the loss hook** at each point of §2.4's transaction (before the epoch read, between the holder
    check and the mailbox lock, after admission);
  - a delayed old-epoch event arriving after a new WM's join (it must not cancel the new join);
  - a join during bind (`Discovered`), then bind failing;
  - success, then a link event;
  - the event ring overflowing (the `verdicts_dropped=` count).
  Each must end in exactly one verdict per accepted generation, with the right owner epoch, and the K3/K4/K5 wipes
  before the next dequeue;
- the validation table as a pure function;
- `SecretLine` editing and wipe, including bytes removed by backspace;
- the K2 copy path with a fault injected after 0, 1, 16 and 31 bytes: K2 reads zero after each;
- compile-time checks that the secret types implement none of `Clone`, `Copy`, `Debug`, `Display`;
- PBKDF2 against the IEEE 802.11i published vectors, read raw.

**QEMU, `wifi_join_secret` (merge-blocking for B).** It runs the real syscall, mailbox, owner epoch, worker, event
ring and teardown against a **scripted radio** (only the radio half is replaced). It drives:
- a canary passphrase typed with `sendkey`;
- the authority cases: a client without the input system; an InputSystem close, revoke and drain each during an
  admission (paused at the transaction's steps by a test hook); WM death; and a restarted WM calling
  `SYS_WIFI_STATUS` (it must get the empty record);
- **mid-copy and mid-wipe faults:** a sibling thread unmaps the key page while the copy or the wipe is part-way
  through (a test hook pauses between pages), not only pages invalid at entry;
- the bad inputs: SSID 0 and 33, a 31-byte key, unknown flags, read-only and unmapped key pages;
- replacement while pending and while active, `CANCEL`, down, and a WM panic.

It checks:
- the canary, its PMK (hex and raw) and the PTK appear on no serial, sink or panic output;
- **the framebuffer:** the mask region matches the expected fixed-mask pixels exactly. The whole frame is compared
  against a reference rendered without the secret, and must differ only where the visible SSID is expected. A test
  build that draws the canary as text must fail the same check (the negative control);
- the `wifi_secret_storage_zero=true` probe (one boolean) after every teardown, covering K2, K3, K4, K5, retired K6
  and chip-write scratch;
- freed secret-page frames read zero (the secret-page rung's probe);
- exactly one verdict per accepted generation, and no stale `online` after a replacement.

**QEMU, `secret_usb_transfer`: the low-level key-transfer path, on real xHCI.** A vendor request that carries a
canary as a tracked secret transfer is sent to a device QEMU models (`usb-kbd`'s EP0). A test hook then forces:
- a normal completion;
- a missing completion;
- a stall;
- a retry.
After each, the probe reads the ring entry and the data buffer: both must be zero, and only after the Stop or Reset
Endpoint completed. Another hook makes the stop command time out; that must take the device to `Terminal` with code
26, and admit nothing after.

**Not proven by these:** the real radio, OT-39's paths, the Lenovo's xHCI and hub. `mt7601u_wlan0_dora` and
`wpa3_sae` are prerequisites for the logic, not coverage of the worker. These tests prove the stated inventory and
output guarantee, not the excluded input or compiler copies.

### 4.2 The cold proof on silicon

- **Cold:** the dongle and the hub lose power between boots, and the screen shows `firmware: cold upload`.
- **Isolated:** the AX88179 is unplugged, or the online stage shows the route went through `wlan0`.
- **Passed:** `wifi: result req=G stage=online code=0` on two cold boots, each after one join through the card, with
  the link still up afterwards (§2.6). The photos of the scan, match, keys, lease and verdict lines are the evidence.

## 5. Gates and kill-switches

- **A:** `--wifi-dongle` off ≡ image A, bit for bit (the recipe's comparison). The firmware-module cell (§1.3).
- **B:** the quick tier with `wifi_join_secret` and `secret_usb_transfer` merge-blocking (the latter touches the
  xHCI EP0 path, so B may be full-alone if `gate-plan` says so). Reviews:
  - a second reviewer from outside the pair (new syscall, new lock);
  - a security read (stand-ins first);
  - a cross-family AAG lens on the worker and lock order.
  - The concurrency pitfall bank is consulted for the mailbox, the owner-epoch hook under the handle-table lock, the
    worker, and the IF-off device-lock discipline.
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

1. **J.c.:** MediaTek firmware in CI-built images (§1.2). Asked by the PM; nothing in A goes into a CI image until he
   answers.
2. **PM:** the syscall numbers. They are proposed in the secret-page note's §8, and none is assumed until claimed.
3. **The secret-page rung** (`docs/DESIGN-2026-12-13-secret-pages.md`) goes to its own core-memory design read. This
   note's guarantee 3 depends on it for the WM-panic case.

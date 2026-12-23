<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: the shortest honest road to a Wi-Fi lease on the Lenovo, through the MT7601U dongle

**Status:** design only; no build. **2026-12-23:** §1.4 added, the CI workflow for J.c.'s firmware decision.
**Status:** design only; no build. **Revision 4** (2026-12-13), after relay 958's review
(`Plans/RETURN-2026-12-13-mt7601u-lenovo-lease-note-r3-jarvis.md`), and after a promise-by-promise pass of my own
(§2.7):
- the erasure promise is per copy, one table, with the handshake and unwrap buffers listed;
- device state lives under the mailbox lock, with a table of every event in every state;
- a verdict slot is reserved at admission, so nothing is dropped, and verdicts and link events are separate types;
- USB retirement is ordered and gated, erases only the secret fields, and quarantines what it can't prove;
- the tests cover each of these.
Earlier rounds: relays 937, 946.
**Seat:** R. **Base:** `main` at `e463a51e5` (the review's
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
- **J.c.'s decision (2026-12-13): yes.** A CI-built public Lenovo image may carry the blob, unmodified, with its
  licence. §1.4 designs the workflow.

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

### 1.4 The CI workflow for the dongle image (J.c.'s decision of 2026-12-13)

**J.c.'s words** (2026-12-13, about 16:00 UTC, recorded in `Plans/PM-STATE.md`): *"Yes to the firmware, and take all
seven recommendations."* The firmware half, as the PM recorded it: the CI-built public Lenovo image may include
MediaTek's MT7601U firmware file, unmodified, with its licence file. This section designs that. Nothing here is
built yet: no workflow is changed and no blob is committed. The builder is PR #255 plus one follow-on PR (below).

**What exists (PR #255, head `86c9b7f44`):**
- `scripts/fetch-mt7601u-firmware.sh` holds the pins and fetches both files raw with `curl`. It deletes both on any
  mismatch.
- `cargo xtask … --wifi-dongle` refuses to build unless both files on disk match `fw_check_logic::PRODUCT_PIN` and
  `LICENCE_PIN`. A host test ties the script's pins to those constants.
- Under `CI`, an unflagged build stages no blob, even one it finds on disk.
- At boot the kernel checks the module and prints `mt7601u: firmware module <word>`. Any word but `ok` leaves the
  driver unregistered.

The follow-on PR adds the CI path on top of these.

#### 1.4.1 The flag and its default

- **One workflow, one input.** `.github/workflows/lenovo-run-image.yml` gains a `workflow_dispatch` input
  `wifi_dongle` (type `boolean`, **default `false`**). I don't recommend a second workflow file: it would copy the
  model pins and the container steps, and the existing "keep the two equal" comment shows what that drift costs.
- **The value reaches the shell as an environment variable, never as expression text in a script** (relay 855
  item 3): `WIFI_DONGLE: ${{ inputs.wifi_dongle }}` on the steps that need it.
- **`scripts/preview/build-lenovo-run-image.sh` reads `WIFI_DONGLE`:**
  - `true` appends `--wifi-dongle` to the command array;
  - `false` or unset adds nothing;
  - any other value fails the run. A typo must not quietly build the other image.
- **The main-only guard stays first**, so a dongle image is built only from `main`.
- **No other workflow gets the input.** `preview-image.yml` keeps `CI=true` and never passes the flag (PR #255). J.c.'s
  decision names the Lenovo image only.
- **`--wifi-dongle`'s other features** (§1.1: `mt7601u-scan-logic` and `net-log-redact`) join the flag's feature list
  when those PRs land. Until then the flag adds `mt7601u` only, and the record (§1.4.4) prints the feature list it
  built with, so a photo is never read against the wrong feature set.

#### 1.4.2 Where the firmware comes from

- **Source:** `gitlab.com/kernel-firmware/linux-firmware`, raw, at commit
  `7d1d3d659ed51dc821c846aefa2fff66e988dca2` (2026-12-12).
  - `mediatek/mt7601u.bin`: **45,412 bytes, SHA-256 `4511b1d840e22aea2bf5fdca419c91c0d94cbfb291b9ac4f8be6d9100d1a7046`**.
  - `LICENSES/LICENCE.ralink-a-mediatek-company-firmware`: **2,100 bytes, SHA-256
    `8568352b57f3574f9d5b2753cdb7c6e5eb2b79e82fbb9c9ba6566947467ef508`**.
- **The fetcher is the same script.** A new step, "Fetch the MT7601U firmware and its licence", runs
  `bash scripts/fetch-mt7601u-firmware.sh` on the runner after checkout, before the build step, and only
  `if: inputs.wifi_dongle`. The pins stay in one place, and the host test still ties them to the kernel's constants.
  - The script's header line "no CI job runs this script" changes to name this step as its one CI caller.
  - The script gains `--retry 5` on its `curl`, as the model fetch has.
- **The host is not trusted; the pin is.** A changed or truncated file fails the length or hash check, whatever
  served it. No mirror and no fallback host: if gitlab.com is down, the run fails and is re-fired (infra, not a
  verdict).
- **The files never leave the build except inside the ISO and as the licence copy beside it.** The upload step's path
  list is explicit, so `mt7601u.bin` is never an artifact file on its own.
- **Moving the pin** to a newer linux-firmware commit is a reviewed PR that changes the script and `fw_check_logic`
  together. If the licence file's hash changes, the new text goes to J.c. before it ships (§1.4.7).

#### 1.4.3 Fail closed, three times

A checksum mismatch at any layer ends with no image, never with an image built some other way:

| Layer | Catches | What happens |
|---|---|---|
| The fetch step | A wrong, short or long download, from any host | The script deletes both files and exits 1. The build step never runs; no artifact |
| xtask `--wifi-dongle` | A file on disk that changed after the fetch, or a stale one | xtask refuses before building anything; the run fails; no artifact |
| The boot check | A module damaged in the image or on the stick | The driver stays unregistered for that boot; the screen line says why (§1.4.4) |

There is no "build without the firmware instead" path. A run dispatched with `wifi_dongle: true` either produces a
dongle image whose blob matched the pin three times, or it fails.

#### 1.4.4 What the image, the record and the screen say

**In the image:**
- the blob as the boot module `/modules/mt7601u-fw` (PR #255);
- the licence, verbatim, as the boot module `mt7601u-fw-licence` (PR #255), **and** as
  `/licenses/LICENCE.ralink-a-mediatek-company-firmware` in the ISO file system, beside `NOTICE`, `OFL-*` and
  `Apache-2.0.txt`, so it can be read from the stick without booting. This is a third entry in xtask's
  licence-staging lists, used only with `--wifi-dongle`.

**In the artifact:**
- the name is `lenovo-run-image-wifi-dongle-<sha>` instead of `lenovo-run-image-<sha>`, so two downloads can't be
  confused;
- `FIRMWARE-LICENCE-MT7601U.txt` sits beside the ISO (a copy of the licence), as `MODEL-LICENSE-Apache-2.0.txt` does
  today.

**In `NOTICE`:** the "VENDORED DEVICE FIRMWARE" entry is stale. It cites the WHENCE word "Redistributable" and a
licence file name with underscores. It is rewritten to state:
- the pinned commit;
- the blob's length and SHA-256;
- the licence file's path at that commit and its SHA-256;
- that only images built with `--wifi-dongle` carry the blob, as `/modules/mt7601u-fw`, with the full licence at
  `/licenses/`;
- the licence's terms in one line each: binary redistribution without modification; the notice reproduced; no
  endorsement by name; no reverse engineering, decompilation or disassembly.
`NOTICE` is text and is committed as usual; it ships in every image.

**In `RUN-IMAGE.txt` (the image's record):**
- the command line, with `--wifi-dongle` when it was passed;
- a `Firmware:` block, always present: `Firmware: none (built without --wifi-dongle)`, or the source commit, file
  name, length, SHA-256, licence name and SHA-256, and where each was staged;
- the kernel features the flag added.
The step summary prints the same record. The record isn't the image, so its new line in the flag-off case doesn't
touch the kill-switch (§1.4.5).

**On the screen (the `usb-summary:` block, held for the photo by `--evidence-holds`):** one new line, only in an
image built with `mt7601u`:
`firmware: mt7601u <word> pin=4511b1d8 licence=<ok|absent|mismatch>`, where `<word>` is the boot check's
(`ok`, `absent`, `short`, `long`, `hash-mismatch`).
- Today's `mt7601u: firmware module …` line goes to serial, which the Lenovo doesn't have. The summary is what a
  photo shows.
- **The licence gets a kernel-side check too.** The boot check also holds the `mt7601u-fw-licence` module to
  `LICENCE_PIN`, and the driver registers only if both match. An image that somehow carries the blob without its
  licence then doesn't use the blob, and says so.
- An image without `mt7601u` prints no such line, so the flag-off screen is unchanged.

#### 1.4.5 The kill-switch: flag off is today's image

With `wifi_dongle: false` (the default):
- the fetch step is skipped, so no firmware file exists in the run;
- the command line is exactly today's;
- xtask's CI guard stages no blob, even if one were on disk.

**The byte-for-byte proof is expressible.** xtask builds ISOs reproducibly: the xorriso timestamp comes from
`SOURCE_DATE_EPOCH` or the HEAD commit's time (`iso_source_date_epoch`), and the build id is pinned to the commit.
The follow-on PR's recipe, on its own commit, in the dev container:
1. Run `build-lenovo-run-image.sh` with `WIFI_DONGLE=false`.
2. Run today's command directly: `cargo xtask iso --with-model … --usb-ehci --evidence-holds`, with the same
   `NEO_BUILD_ID` and `SOURCE_DATE_EPOCH`.
3. The two ISOs' SHA-256 must be equal.

A host test also checks that the build script adds nothing to the command unless `WIFI_DONGLE` is exactly `true`.

**One more guard, against the blob reaching any other image:**
- every xtask image build (`iso`, `vm-image`, the test images) refuses when a staged file's SHA-256 equals
  `PRODUCT_PIN`'s hash and the build wasn't run with `--wifi-dongle`;
- the check is by hash, not by name, so a renamed copy is caught too;
- the test cell's synthetic blob has its own pin and isn't affected;
- it backs up PR #255's CI-only guard and also holds for local builds.

The restored `target/` cache is a second reason for the guard. `ci.yml` saves the cache and never stages the blob,
and xtask rebuilds `target/iso-root` from scratch on every build. So no blob should reach the cache either way; the
hash check proves it rather than assuming it.

#### 1.4.6 Tests and gate for the follow-on PR

- **Host tests:**
  - the workflow's `wifi_dongle` input defaults to `false`, and only `lenovo-run-image.yml` has it (read from the
    YAML text);
  - the build script's flag handling (`true`, `false`, unset, garbage);
  - the hash guard refuses an unflagged build with a staged file matching the pin, and accepts the flagged one and
    the test cell's blob;
  - the boot check's licence leg, in `fw_check_logic`.
- **QEMU:** the firmware-check cell (§1.3) gains the licence variants: licence absent, and licence mismatched with a
  valid blob. Both must leave the driver unregistered and print the summary line.
- **The recipe:** the byte comparison of §1.4.5, reported with both SHA-256s.
- **Tier:** the PR touches a workflow, so `gate-plan` puts it in `full-alone`.
- **Review:** a cross-family checklist read. It covers the items above, plus "did this change weaken any test,
  budget, timeout or guard?" and a check that no `.bin` is in the tree (`git ls-files '*.bin'`).
- **Order:** after PR #255 lands, as its own PR.

#### 1.4.7 What needs J.c.'s word

1. **Where "public" ends.** This design publishes the dongle image only as a workflow artifact of a manual run on a
   public repository: anyone signed in to GitHub can download it for 30 days. Attaching it to a GitHub Release, or
   publishing it anywhere else, is a release, which is J.c.'s. **Recommendation: the workflow artifact only, for
   now.**
2. **A licence text change.** If a future linux-firmware commit changes the licence file, the new text goes to J.c.
   before an image ships it. A pin move with the same licence hash is a normal reviewed PR. **Recommendation: as
   stated.**

Nothing else here needs him. The flag, its default, the checks and the record follow from his decision as recorded.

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

**Two guarantees hold everywhere:**
- **G1. Nothing about the passphrase or a key is ever formatted.** No log, sink, progress-console or panic line, and
  no pixel beyond the fixed mask. The secret types implement neither `Debug` nor `Display`, and are never assertion
  operands.
- **G2. The assembled passphrase exists only in the WM's secret page (the `SecretLine` buffer) and never reaches the
  kernel.** This is about the assembled buffer; the per-key input events are a stated limit below.

**Every other erasure promise is per copy.** The table is the whole promise; no sentence elsewhere in this note
widens or narrows it.
- "Wiped" means a volatile zero of the copy's **full capacity**, done by the named owner, before the named event is
  published.
- "Quarantined" means the copy can't be proven free of controller ownership, so it is kept, never freed or reused,
  and owned by the device's terminal record until a controller reset or a reboot. It is reported as
  `erasure=unconfirmed` (§2.5).

| # | Copy | Owner | Lives from → to | How many | Wiped when | Quarantine possible? |
|---|---|---|---|---|---|---|
| K1 | PBKDF2 output, in the WM's secret page | the Join card | derivation → syscall return | one per card | every return of the call; on WM exit, the secret-page rung zeroes the page's frames | no |
| K2 | `JoinScratch`, 32 bytes on the syscall's kernel stack | the syscall | copy-in start → syscall return | one per **in-flight call** (WM threads aren't serialised before the mailbox) | every return, including a fault part-way through the copy | no |
| K3 | the mailbox's pending slot | the mailbox (leaf lock) | admission → dequeue, replacement, loss hook or device retirement | ≤ 1 | at each of those, under the mailbox lock (dequeue copies to K4 first) | no |
| K4 | the worker's active PMK | the worker, for one generation | dequeue → that generation's teardown | ≤ 1 | teardown step 4 (§2.6) | no |
| K5a | PRF output buffer, at its full allocated capacity (`kernel/src/net/wpa/kdf.rs:38`, `:49`), including the truncated tail | the worker | derivation → split into K5b and K5c | ≤ 1 | right after the split, on every path | no |
| K5b | KCK and KEK | the worker, for one generation | split → teardown | ≤ 1 pair | teardown step 4. **Kept while the link is up**, for group rekeys (`driver:3847`, `:3888`, `:3915`, `:3974`) | no |
| K5c | TK scratch | the worker | split → install attempt | ≤ 1 | after the install attempt, success or failure | no |
| K5d | GTK unwrap: the helper's state `r`, `block` and `ga` (`kernel/src/net/wpa/keywrap.rs:39`, `:46`, `:56`), the plaintext (`:58`, `:60`), and the caller's output (`driver:3914`) | the worker | unwrap start → install attempt | ≤ 1 set, per unwrap (the 4-way's M3 and each group rekey) | **redesigned:** the helper takes a caller-supplied `UnwrapScratch` (guarded, no `Clone`/`Debug`) holding all of `r`, `block`, `ga` and the plaintext, with no other locals. It is wiped on success, on an integrity failure (`:64`) and on every other return | no |
| K6 | key words in an EP0 setup TRB's parameter fields, and the chip-write data buffer (`driver:1313`, `:1325`, `:1333`; `xhci.rs:2549`, `:2559`) | the xHCI ring, per tracked attempt | submission → retirement | **≤ 1 physical attempt per logical key write**: a retry is never submitted until the previous attempt has retired (§2.5) | after retirement, normal or forced; never while the controller may own it | **yes** (§2.5): forced retirement that can't be proven |
| K7 | the chip's pairwise and group key slots (`driver:3899`, `:3920`) | the device | install → clear | 1 pairwise + 1 group | teardown step 3, by key writes that follow K6's rule | **yes**: the clear can't be confirmed, or the dongle is unplugged |

**At rest at once:** at most K3 + K4 + K5b + K7 (one pending request and one active or online generation).
**Transiently:** K1, K2 (one per in-flight call), K5a, K5c, K5d and K6.
**Never:** a copy per candidate. `AssocTarget` loses the PMK (today `driver:577`, cloned at `:4062`, `:4111`); the
association borrows K4.

**Authority loss** invalidates a request immediately (§2.4) and cancels it at the worker's next checkpoint (bounded,
§2.5). Its copies are then wiped by the table above; K6 and K7 may end up quarantined.

**Not guaranteed (stated limits):**
- per-key input events: HID reports, kernel input-ring slots, focus events, the WM's event array, decoded
  `Key::Char`. The WM zeroes its event array after each decode and drains and zeroes its focus queue on close;
  kernel ring slots are overwritten as the ring wraps;
- compiler and library temporaries: register spills, stack temporaries, RustCrypto's internal PBKDF2 and HMAC state.
  This doesn't excuse **repository-owned** buffers such as K5d; those are in the table;
- kernel reads through the HHDM; K7 after unplug; quarantined K6 and K7 until reset.

### 2.3 The mechanisms

1. **The secret page (userland).** The password field is a `SecretLine` in a page from `SYS_MAP_SECRET`
   (`docs/DESIGN-2026-12-13-secret-pages.md`).
   - It has no `Clone`, `Copy`, `Debug` or `Display`, and is never moved.
   - Backspace zeroes the removed byte; the whole capacity is zeroed on Enter, Esc, close and drop.
   - On WM exit, the rung zeroes the page's frames after the shootdown and before they can be reused.
2. **K1:** PBKDF2-HMAC-SHA1, 4096 rounds, the SSID as salt, written into K1 in the page (the vault's discipline,
   `userland/vault-core/src/lib.rs:121-131`). Then the passphrase is wiped, the syscall called, and K1 wiped
   whatever it returned.
3. **Copy-in (kernel).**
   - **The key** goes through `user_copy` straight into K2. A partial copy stays in K2, and K2 is wiped on every
     return. `copy_user_bytes`, whose `Vec` can strand a partial copy (`syscall.rs:1822-1828`), is never used.
   - **The SSID** goes into a separate 32-byte non-secret buffer (`JoinName`).
   - The user key is zeroed with `zero_user_bytes` after `check_user_writable`, following the TLS precedent
     (`:6294-6322`). If that wipe faults, the call returns `EFAULT` and nothing is queued; the user copy may then be
     partly wiped.
4. **Handshake material:** K5a-K5d as in the table. Every wipe runs on all returns. The helpers write only into
   caller-supplied guarded buffers.
5. **USB and the chip:** §2.5's retirement rule.
6. **No secret formatting:** a compile-time check that the secret types lack `Debug` and `Display`. Review rule: no
   `assert!`, `unwrap` or `expect` message takes a secret operand.

### 2.4 Device states, the syscall, and every event in every state

**Device state lives under the mailbox lock.** `WIFI_MAILBOX`, a leaf lock, holds:
- the device state;
- `WIFI_OWNER_EPOCH`;
- K3 and the pending request's reservation;
- `cancel_through`;
- the status record;
- the verdict ring (§2.5).

Every device transition takes this lock: bind start and finish, bind failure, a terminal transition, unplug and
`Disabled`. So does the final admission check. A transition can't interleave with an admission, because admission's
**last** step re-reads the device state under that same lock.

**The states:**
- `Absent`: no dongle enumerated.
- `Disabled`: the firmware module failed §1.3.
- `Discovered`: enumerated; bind running, including bind's scan.
- `Idle`: bound; no generation active.
- `Joining`: a generation active, before its verdict.
- `Online`: a generation's verdict was `online code=0`, and the link is up.
- `Terminal`: a latched command path, a retune failure, or a retirement that couldn't be proven.

**What each event does in each state** (all under the mailbox lock, except the worker's own operations).

**The pending action is common to every state (relay 967 item 3).** `CANCEL`, owner loss, unplug and a terminal
transition each first retire any pending request in K3, under the lock and in that same critical section: K3 is
wiped, and its reservation is filled once with that event's verdict (`cancelled`, `wm-gone`, `device code=10`, or
the terminal code), `erasure=confirmed` (a pending request has no hardware to tear down). Only then is the active or
online generation cancelled, by raising `cancel_through`, and its own verdict or `LinkEnded` follows its teardown. A
pending request is therefore never dequeued after an event that should have retired it. The table cells below state
the rest.


| State | JOIN (admission) | CANCEL | Owner loss (the hook) | Unplug | Bind fails / terminal transition |
|---|---|---|---|---|---|
| `Absent` | `ENODEV` | accepted (nothing to cancel) | epoch bump | — | — |
| `Disabled` | `ENODEV` | accepted | epoch bump | → `Absent` | — |
| `Discovered` | admitted into K3 (it waits for bind) | wipes K3 and records its `cancelled` verdict | epoch bump; K3 wiped, `wm-gone` verdict | → `Absent`: K3 wiped, verdict `device code=10` | → `Terminal` or `Absent`: K3 wiped, verdict with the bind failure's code |
| `Idle` | admitted; the worker dequeues | pending action if K3 holds one (K3 wiped, `cancelled`) | epoch bump; K3 wiped, `wm-gone` | → `Absent`: K3 wiped, verdict `device code=10` | → `Terminal`: K3 wiped, verdict with the code |
| `Joining` | admitted into K3, replacing any pending one (that one gets `superseded`); raises `cancel_through` to the active generation | pending action (K3 wiped, `cancelled`); then raises `cancel_through` to the active generation | epoch bump; K3 wiped (`wm-gone`); `cancel_through` raised if the active generation's epoch is older | → `Absent`: K3 wiped, verdict `device code=10`; the active generation is cancelled, and its verdict `device code=10` comes after its teardown, which finds the device gone (`erasure=unconfirmed`: the unplug limit) | → `Terminal`: K3 wiped, verdict with the terminal code; the active generation is cancelled, and its verdict carries the terminal code |
| `Online` | as `Joining`: the online generation is cancelled and gets a `link ended` line | pending action (K3 wiped, `cancelled`); then raises `cancel_through`; the online generation gets `link ended reason=cancel` | pending action (K3 wiped, `wm-gone`); then as `Joining`; `link ended reason=wm-gone` | → `Absent`: pending action (K3 wiped, `device code=10`); then `link ended reason=unplug`, teardown (K7 unconfirmed) | → `Terminal`: pending action (K3 wiped, the terminal code); then `link ended reason=terminal` |
| `Terminal` | `ENODEV` | accepted | epoch bump | → `Absent` (a replug starts again from `Discovered`) | — |

**The worker's own events** (also under the lock; relay 967 asked for them written down):
- **Bind finished:** `Discovered` → `Idle` only. In `Absent` or `Terminal` it changes nothing: a delayed bind
  completion never overwrites an unplug or a failure. Ready is published only after the device object exists.
- **Dequeue:** takes K3 only in `Idle`, or in `Joining`/`Online` once the active generation's teardown is complete;
  the state becomes `Joining`. An empty K3 means nothing to dequeue.
- **Join success:** `Joining` → `Online`, only if the generation is still at or above `cancel_through`; otherwise
  it is torn down as cancelled.
- **Teardown complete:** `Joining`/`Online` → `Idle`, then the next dequeue if K3 holds one.

**`SYS_WIFI_JOIN(ssid_ptr, ssid_len, key_ptr, key_len, flags)`** is `0x61`, and **`SYS_WIFI_STATUS(out_ptr,
out_len)`** is `0x62` (claimed). Both are mirrored in libneo, with feature-off `ENOSYS`. Admission is one transaction:
1. `ENOSYS` if the feature is off.
2. Read `E = WIFI_OWNER_EPOCH`.
3. `caller_holds_input_system()` (`syscall.rs:10511`; InputSystem with USE and SYSTEM, `process.rs:2432`,
   non-delegable, `:455-459`); else `EPERM`.
4. Flags: only `OPEN` (bit 0) and `CANCEL` (bit 1), not both; else `EINVAL`. **`CANCEL` skips to step 8**: it has no
   readiness or input checks beyond all-zero pointers and lengths.
5. Join inputs:
   - `ssid_len` 1-32 and a valid range;
   - `OPEN` with a null key and `key_len` 0;
   - WPA2 with `key_len` exactly 32, a valid range and every page writable;
   - else `EINVAL` or `EFAULT`.
6. Copy the SSID into `JoinName` and the key into K2 (§2.3); a fault returns `EFAULT` with K2 wiped.
7. Zero the user key; a fault returns `EFAULT` with K2 wiped, and nothing queued.
8. **Under the mailbox lock:**
   - if `WIFI_OWNER_EPOCH != E`: `EPERM`;
   - for a join, if the state is `Absent`, `Disabled` or `Terminal`: `ENODEV`;
   - for a join, if no verdict slot can be reserved: `EAGAIN` (§2.5);
   - otherwise admit or cancel per the table, and return the generation (or 0 for `CANCEL`).
   - K2 is wiped before the syscall returns, on every path.

**The loss hook** runs synchronously at the handle-removal chokepoint (`process.rs:2278`, reached from close `:2400`,
revoke `:2450`, `:2466`, drain `:2494` and exit `:3528`). Under the mailbox lock it bumps the epoch and applies the
table's owner-loss column. The hook never takes the handle-table lock under the mailbox lock, and admission releases
the mailbox before taking the handle-table lock, so the order stays acyclic.

**Status** is scoped to the owner epoch: a record from an older epoch reads as empty (generation 0).

### 2.5 The worker, the verdict ring, and USB retirement

**The worker (`wifi-join`) is the only thread that touches the radio.**
- The syscall and the hook never wait for it.
- The device lock (`USB_DEVICE`) is taken for one bounded operation at a time, with interrupts off, and never
  together with the mailbox lock in either order.
- Management and EAPOL frames go to the worker's queue while a generation is active (`driver:4007`).
- Cancellation points, each under the mailbox lock: before each operation, before key use, before publishing
  association, before DHCP, and before the verdict.
- DHCP is tagged with its generation (`dhcpv4.rs:23`) and stopped with it.
- **Rescan rule:** if the target's name is in the table and the last survey is under 120 s old, park on a candidate's
  channel; otherwise run one survey.

**Verdicts: exactly one per accepted generation, with nothing dropped.**
- **Reservation.** Every admitted join reserves one slot in the 16-slot verdict ring at admission (step 8). The
  reservation travels with the generation and is filled exactly once. If no slot is free, the join is refused with
  `EAGAIN`: a synchronous refusal the card shows, not an accepted request. So the ring can't overflow, and there is
  no drop policy.
- **Two event kinds,** typed so one can't be mistaken for the other:
  - `Verdict {owner_epoch, generation, stage, code, erasure}`: the reserved slot, filled once;
  - `LinkEnded {generation, reason, erasure}`: printed directly by the worker, which is the only producer. It needs
    no ring slot.
- **Who fills a verdict:**
  - for the pending request, whoever retires it: admission (`superseded`), the hook (`wm-gone`), `CANCEL`
    (`cancelled`), or a device transition (its code);
  - for the active generation, the worker. A generation is marked as having a verdict the moment its slot is
    filled. **A second fill is a bug** (debug assertion); the worker's later lines for that generation are
    `LinkEnded` only.
- **Printing.** The worker prints filled slots in generation order (the `wifi: result …` line), then frees each.
- **The commit point for a failed join:**
  1. the worker runs teardown steps 1-4 (§2.6);
  2. it fills the verdict with the **first** observed terminal condition as `stage`/`code`, and the teardown's
     outcome as `erasure=confirmed` or `unconfirmed`;
  3. it prints it.
  For an online generation, the success verdict was filled when it went online; the later `LinkEnded` line carries
  that teardown's `erasure`. Retirement failures never fill a second verdict: they appear as `erasure=unconfirmed`,
  and also as the verdict's code (26/27) only if they were the first terminal condition of a join still without a
  verdict.

**USB retirement for key-bearing transfers (K6), and the chip-clear writes (K7):**
- **Tracking:** every vendor request carrying key words is a tracked attempt. A retry (today `driver:1321`, `:1329`)
  is submitted **only after the previous attempt is retired**. If it can't be retired, there is no retry, and the
  device goes `Terminal`.
- **Normal completion:** the transfer event retires the attempt, and the host erases the setup TRB's **parameter
  fields** (the request words carrying key bits) and the data buffer. It does **not** zero the control dword: the
  cycle bit stays as published (`xhci.rs:1959-1965`; cycle start and wrap, `xhci_ring_logic.rs:275`, `:285-294`), so
  a later lap's ownership stays correct. No Stop or Reset is needed.
- **Missing completion, stall or desync** (`xhci.rs:2581`, `:2591`, `:2600`), in strict order, each step gated on its
  own success. The bulk wrapper is not reused, because it requeues even when the stop failed (`xhci.rs:2164`,
  `:2185`).
  1. Quiesce EP0 with the state-appropriate command (Reset for Halted, Stop for running, none if already Stopped;
     `recover_endpoint_stop`'s choice, `:2198`). The command must complete with code 1 within its budget.
  2. `cmd_set_tr_dequeue` (`:1158`) to the entry after the attempt, with the correct DCS for the lap. It must
     complete with code 1 within its budget.
  3. Only then erase the parameter fields and the data buffer, as in a normal completion. The attempt is retired.
  4. An event naming a retired attempt's TRB that arrives later is ignored and counted.
- **Any step failing or timing out:**
  - the attempt's TRB and data buffer are **quarantined**: owned by the device's terminal record, never erased,
    freed or reused while the controller may own them;
  - EP0 isn't used again;
  - the device goes `Terminal` (the table's terminal column runs: K3 wiped, the active generation cancelled);
  - `erasure=unconfirmed`.
  Recovery is a controller reset (Disable Slot, or HCRST) or a reboot. After a successful Disable Slot, the
  quarantined buffers are erased.
- **Unplug:** the slot is disabled. If Disable Slot completes, retained attempts are erased; if not, they stay
  quarantined. K7 is unreachable: `erasure=unconfirmed` (a stated limit).

### 2.6 Lifecycle: the join verdict, the online link, and teardown

- **A generation's verdict** is one of:
  - `online code=0`: the lease is valid, then a DNS lookup and a TCP connect over `wlan0` succeeded;
  - a failure (§3.1);
  - a request code: superseded, cancelled, down, wm-gone.
- **Going online runs no teardown.** At that moment the worker wipes only the success scratch: K5a (already wiped
  at the split), K5c, K5d and the retired K6 attempts. It keeps K4, K5b and K7, and the generation stays active
  (`Online`).
- **An online generation ends** on a replacing join, `CANCEL`, owner loss, interface down, link loss
  (deauthentication, beacon loss), unplug or a terminal transition. The worker then:
  1. runs teardown;
  2. prints `wifi: link ended req=G reason=<…> erasure=<…>`;
  3. dequeues the next request.
- **Teardown,** for any generation that ends, in order:
  1. stop that generation's DHCP;
  2. mark `wlan0` down (`WifiNetDevice`'s flag; its TX and RX then return early without the device lock);
  3. clear the chip's key slots (K7) with key writes under §2.5's rule;
  4. wipe K4, K5b, and any K5c, K5d or retired K6 still held. Quarantined K6 is left to the terminal record;
  5. (failed joins) fill the verdict, or (online) print `LinkEnded`, with the `erasure` result;
  6. dequeue the next request.
- `wlan0` is registered once (`kernel/src/drivers/net/mod.rs:55`) and reused.

### 2.7 Promise check (the pass the PM asked for)

Each promise in §2.2-2.6, the sentence that could contradict it, and how they're reconciled:

| Promise | Could be contradicted by | Reconciled |
|---|---|---|
| G1, no secret formatting | panic output (`kernel/src/panic.rs:49`); existing diagnostic lines | secret types lack `Debug`/`Display`; §3.2 redacts every emitter |
| G2, the passphrase only in the secret page | per-key input events | a stated limit; G2 covers the assembled buffer only |
| The per-copy table is the whole erasure promise | revision 3's "every buffer zeroed on every path" and "every exit wipes the handshake buffers" | both sentences removed. Each copy's row is its only statement; K5b survives success; K6/K7 can be quarantined |
| ≤ 1 physical K6 attempt | retries at `driver:1321`, `:1329` | no retry before retirement; retirement failure ends in `Terminal`, not a retry |
| K1/K2 bounds | concurrent WM threads | K2 is per in-flight call, said so |
| Authority loss ends a request | erasure that can't be confirmed | "ends" means invalidated now and cancelled at the next checkpoint; erasure per the table, possibly unconfirmed |
| Admission respects device state | a bind failure or terminal transition between validation and admission | device state is read last, under the mailbox lock, where every transition happens |
| Exactly one verdict per accepted generation | a ring overflow; a teardown after a failure verdict; `LinkEnded` | reservation at admission (else `EAGAIN`); the verdict filled once, after teardown; `LinkEnded` a separate type |
| Success keeps the link up | teardown after the verdict | success runs no teardown; teardown runs only when a generation ends |
| Erasure after retirement only | zeroing a whole TRB, the cycle bit | only the parameter fields and data are erased; the cycle and control fields are kept |
| CANCEL works in any state | JOIN-only checks | CANCEL skips readiness and input checks |

## 3. Item C: the first blind run, conclusive from photos

### 3.1 The verdict codebook

Each line reports the **observed terminal condition**, not a root cause. Advice, where given, is labelled as advice.
Synchronous syscall refusals (including `EAGAIN` for a full verdict ring) aren't verdicts: the card shows them.

`wifi: result req=<generation> stage=<stage> code=<n> erasure=<confirmed|unconfirmed> [detail]` is printed **exactly
once per accepted generation**, from its reserved slot (§2.5). `stage`/`code` give the first terminal condition;
`erasure` gives the teardown's outcome. A generation that went online later prints `wifi: link ended req=G
reason=<…> erasure=<…>`, a separate event type, never a second verdict (§2.6).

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
| radio | 26 / 27 | a key transfer couldn't be retired / chip keys couldn't be confirmed cleared, **when that was the first terminal condition of a join still without a verdict**. In every other case a retirement failure shows only as `erasure=unconfirmed`. The device is `Terminal` | the failed step (stop/reset, set-dequeue, clear) |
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

Every oracle has a **deliberate fault as its negative control**: a test build that keeps one covered copy, prints
one, drops or duplicates one event, or erases one TRB too early. The oracle must fail on it.

**Host tests:**
- **The state machine** as a pure model of §2.4's table. Every state × every event, plus these interleavings:
  - admission paused after validation, then each transition (bind failure, terminal, unplug), then admission
    resumes. It must get `ENODEV`, with K2 wiped and no slot used;
  - each transition first, then admission. Same result;
  - a pending request when the device goes `Terminal` or `Absent`: K3 wiped and its verdict filled;
  - `CANCEL` in every state (accepted, no readiness check);
  - **the Online cancellation oracle (relay 967 repair 1), written from this sentence, not from the table:** A
    online → JOIN B admitted (pending) → `CANCEL` before A's next checkpoint. Expected: B's key wiped, B gets
    exactly one `cancelled` verdict, A gets exactly one `LinkEnded reason=cancel`, and the scripted radio sees no
    operation for B. Reversed order (`CANCEL`, then a genuinely later JOIN B): B proceeds and connects. The same
    with a pending request at Online unplug, Online owner loss and Online terminal: the pending request gets its
    one verdict and no radio operation. The control is a build that skips the pending action only in `Online`; it
    must fail;
  - a delayed bind completion after unplug or a terminal transition: the state stays `Absent` or `Terminal`;
  - pending B replaced by C before dequeue: B gets exactly one `superseded` verdict, and its key is zeroed;
  - the admission-versus-loss race at each transaction step;
  - a delayed old-epoch event after a new WM's join (it must not cancel it);
  - success then a link event; success then a group rekey (K5b survives, K5d wiped after the install);
  - **ring full:** 16 reserved slots, then a 17th join, which must get `EAGAIN`. Emitted verdicts equal admitted
    generations, with none dropped, duplicated or out of order. The controls are a test build that drops an event
    and one that fills a slot twice: each must fail.
- The validation table as a pure function.
- `SecretLine` editing and wipe, including the bytes removed by backspace.
- **The K2 copy** with a fault after 0, 1, 16 and 31 bytes, and K2 inspected **before** the syscall frame is reused
  (a test hook at the return), not only at teardown.
- **K5:** the PRF buffer's full capacity, including the truncated tail; KCK/KEK, TK and the unwrap scratch `r`,
  `block`, `ga` and plaintext, on success **and** on an integrity failure. The controls are a test build keeping
  `r`, and one keeping `block`: each must fail.
- Compile-time checks that the secret types implement none of `Clone`, `Copy`, `Debug`, `Display`.
- PBKDF2 against the IEEE 802.11i vectors, read raw.

**QEMU, `wifi_join_secret` (merge-blocking for B).** It runs the real syscall, mailbox, epoch, device-state
transitions, worker, verdict ring and teardown against a **scripted radio**. It drives:
- a canary passphrase typed with `sendkey`;
- the authority cases: no input system (`EPERM`); close, revoke and drain each during an admission, paused at each
  step by a hook; WM death; a restarted WM's `STATUS` (empty);
- **mid-copy and mid-wipe faults with the key placed straddling a page boundary,** and a sibling unmapping the
  second page while the copy or the wipe is part-way through (a hook pauses inside the copy);
- the bad inputs (SSID 0 and 33, a 31-byte key, unknown flags, read-only and unmapped key pages);
- replacement while pending and while active, `CANCEL`, down, a WM panic;
- a scripted bind failure and a scripted terminal transition racing an admission, in both orders;
- 17 joins against a held worker, to fill the ring.

It checks:
- the canary, its PMK (hex and raw), the PTK and the GTK appear on no serial, sink or panic output;
- the framebuffer: exact expected mask pixels and an exact reference frame, apart from the intended SSID; the
  control is a build that renders the canary, which must fail;
- `wifi_secret_storage_zero=true` (one boolean) after each teardown, covering K2, K3, K4, K5a-K5d and retired K6.
  While a generation is online, a separate probe shows K5b present and the success scratch zero;
- freed secret-page frames read zero (the secret-page rung's probe);
- emitted verdicts equal admitted generations, none dropped or duplicated; the `LinkEnded` lines are separate.

**QEMU, `secret_usb_transfer`, on real QEMU xHCI.** Each leg sends a tracked attempt carrying a canary to
`usb-kbd`'s EP0. Separate legs with separate oracles:
- **normal completion (relay 967 repair 2):** a class `SET_REPORT` (bmRequestType `0x21`, bRequest `0x09`, wValue
  `0x0200`, wIndex 0) with a 32-byte OUT data stage holding the canary, its first byte `0x00` so no LED changes.
  QEMU's HID control handler accepts it: `HID_SET_REPORT` on a keyboard calls `hid_keyboard_write`, which takes any
  length above zero and reads only the first byte (`hw/usb/dev-hid.c` `usb_hid_handle_control`, `hw/input/hid.c`
  `hid_keyboard_write`, qemu `master` at `20c0565dea3c`, read raw 2026-12-13; source inspection, not yet a run). No
  Stop or Reset issued; after the Status-stage event, the Setup TRB's parameter fields and the data buffer read zero
  and the cycle bit is unchanged. A precondition check fails the leg if the completion is anything but success;
- **stall:** the key-bearing **vendor** request, which that handler's default branch stalls. It is the stall input of
  the forced-retirement leg below;
- **forced retirement** after each of: a missing completion, a stall and a desync. The Stop or Reset completes, then
  Set TR Dequeue completes, then the erasure. Each step is checked in order;
- **ring wrap:** attempts across a cycle-bit wrap. After erasure every entry's cycle bit is what the lap requires, so
  no stale entry looks newly published. The control is a build that zeroes the whole TRB, which must fail on the
  wrap;
- **late completion:** an event for an already retired attempt arrives; it is ignored and counted, and nothing is
  reused;
- **retry ownership:** a retry is attempted while the first attempt is unretired; it is refused (no second physical
  attempt), and the device goes `Terminal`;
- **the failure branches,** each injected: stop or reset times out; Set TR Dequeue fails or times out after a
  successful stop; the chip-clear write fails. Each leaves the attempt **quarantined** (buffers unerased, owned by
  the terminal record, never freed or reused: an allocator probe confirms), the device `Terminal`, the pending
  request retired, and new joins `ENODEV`. The verdict or `LinkEnded` line says `erasure=unconfirmed`. The control
  is a build that erases after a failed Set TR Dequeue, which must fail the ownership probe.

**Not proven by these:** the real radio, OT-39's paths, the Lenovo's xHCI and hub. These tests prove the per-copy
table and the output guarantees, not the stated limits.

### 4.2 The cold proof on silicon

- **Cold:** the dongle and the hub lose power between boots, and the screen shows `firmware: cold upload`.
- **Isolated:** the AX88179 is unplugged, or the online stage shows the route went through `wlan0`.
- **Passed:** `wifi: result req=G stage=online code=0` on two cold boots, each after one join through the card, with
  the link still up afterwards (§2.6). The photos of the scan, match, keys, lease and verdict lines are the evidence.

## 5. Gates and kill-switches

- **A:** `--wifi-dongle` off ≡ image A, bit for bit (the recipe's comparison). The firmware-module cell (§1.3).
  The CI workflow's input off ≡ today's Lenovo run image, ISO SHA-256 equal (§1.4.5).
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

1. **J.c.:** MediaTek firmware in CI-built images: answered yes on 2026-12-13 (§1.2). Two follow-ups are his, each
   with a recommendation: where "public" ends, and a licence text change (§1.4.7).
2. **The secret-page rung** (`docs/DESIGN-2026-12-13-secret-pages.md`) goes to its own core-memory design read. This
   note's guarantee 3 depends on it for the WM-panic case.

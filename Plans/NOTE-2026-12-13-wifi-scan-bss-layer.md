<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: a chip-independent Wi-Fi scan and BSS layer, lifted out of the MT7601U driver

**Seat:** R. **Date:** 2026-12-13. **Status:** scoping note, no build. **Asked by:** the PM, after Seat K's
`docs/THINK-2026-12-13-lenovo-80e3-network.md` §2.2 named this as the first missing piece for the AR9565.
Line numbers are `origin/main` at the time of writing.

## 1. What is in the MT7601U driver today

The scan and BSS code is spread over three places. Only the frame parsing is already pure.

| Piece | Where | Chip-specific? |
|---|---|---|
| Beacon/probe-response parsing: BSSID (addr3), SSID (EID 0), channel (DS Parameter Set EID 3, then the HT Operation primary channel EID 61) | `drivers/usb/mt7601u/rx_logic.rs:88-180` (`Bss`, `frame_bssid`, `frame_ssid`, `frame_channel`) | **No**: pure 802.11, already host-tested (`tools/net-rx-logic-tests`, `ai-ops-tests`) |
| RXWI and DMA-segment walking (`next_seg_len`, `rxwi_*`, `segment_frame`) | `rx_logic.rs:18-84` | **Yes**: the MT7601U's RX descriptor |
| The BSS table: a `Vec<Bss>` capped at `MAX_BSS = 64`, deduplicated by BSSID, first sighting wins | `mt7601u/mod.rs:252`, `record_bss` `:2513` | **No**, but written inline |
| The scan loop: targeted (park on a configured channel and dwell) or a full survey over the EEPROM's regulatory range, dwelling `SCAN_DWELL_PASSES` x `SCAN_DWELL_STEP_US` per channel, tagging each heard BSS | `scan` `:3180-3330`, `drain_rx`/`parse_rx` `:2453-2511` | **Mixed**. The plan (which channels, how long, targeted versus survey) is generic. Tuning (`set_channel_accounted`, inline `CAL_BW`, the MCU wedge ledger, `terminalize_channel_failure`), the response-slot drain and `xhci::poll_events` are the chip's |
| BSS selection and failover: filter by SSID, optionally by the parked channel, order by channel, try each until one connects | `maybe_associate` `:4061-4140` | **No**: policy, but it calls the driver's `associate` directly |
| The target (`AssocTarget`: SSID, BSSID, channel, open, PMK) and its baked test config | `:560-630` | **No** |

The MLME frames, RSN constants and the WPA2/WPA3 crypto are already chip-independent in `net/wifi` and `net/wpa`
(`mlme_logic.rs`, `sae_connect.rs` with its `ConnectSeam`). Seat K's §2.2 lists them.

## 2. What the shared layer would be

One pure module, `kernel/src/net/wifi/scan_logic.rs`, plus one small trait. Everything in it is host-testable.

1. **`parse_bss(frame, tuned_channel, rssi: Option<i8>) -> Option<BssInfo>`.** `frame_bssid`/`frame_ssid`/
   `frame_channel` move here and become one walk over the information elements, with one bounds-checked IE
   iterator. The `BssInfo` keeps what both drivers need to choose and to build an association request:
   - BSSID, SSID (hidden SSIDs kept as "hidden", not as an empty match), channel (DS, then HT primary, then tuned);
   - beacon interval and the capability field (ESS, Privacy, short preamble);
   - supported and extended rates (EIDs 1 and 50);
   - the RSN element's parsed AKM and cipher suites and MFP bits, reusing `mlme_logic`'s constants. This lets
     selection skip a network whose security doesn't match the target (for example WPA3-only, when the target
     is WPA2-PSK);
   - HT Capabilities present, for the AR9565's later 802.11n rung (the association request doesn't send it yet);
   - RSSI where the radio reports it, and probe-response versus beacon.

   `rx_logic` keeps only the MT7601U's RXWI and segment code, and calls `parse_bss` (it can also pass the RXWI's
   RSSI, which today it doesn't read).
2. **`BssTable`, fixed capacity.** Update-in-place by BSSID: newest channel and RSSI, last-seen scan pass. An
   explicit policy when it is full (today the 65th network is dropped silently; it should at least be counted and
   printed). Fixed capacity also keeps it allocation-free, which matters if it is ever filled from an RX path that
   holds a lock.
3. **Selection: `candidates(&table, &target) -> impl Iterator<Item = (bssid, channel)>`.** SSID match, security
   compatible with the target, the parked-channel filter, then an order. Today's order is lowest channel first,
   and that is proven on silicon (the mesh case: the ch6 steering node ignores our auth and the ch11 node accepts
   it). So the order is a parameter: the MT7601U keeps "by channel" unchanged, and a new radio may choose "by RSSI".
   Failover stays a loop in the caller.
4. **The scan plan, behind a small trait.** Something like `trait ScanRadio { fn tune(&mut self, ch: u8) ->
   Result<(), TuneFailure>; fn dwell(&mut self, step: Dwell, sink: &mut dyn FnMut(&[u8], Option<i8>)); }`, plus
   a pure `plan(target, regulatory_channels) -> ScanPlan` (targeted, or survey over the allowed channels, with
   dwell counts). The generic loop runs the plan; each chip supplies tuning and RX. The MT7601U's
   tune-failure terminalization, deferred calibration and wedge ledger stay inside its `tune`. A failed tune still
   ends the scan with the chip's own terminal line. The AR9565 implements the same two calls on its own registers.

## 3. What stays in each driver

- RX descriptors and DMA buffers (MT7601U RXWI on USB bulk; AR9565 descriptors on PCI DMA, through the arena).
- Tuning, calibration, the regulatory domain from its EEPROM (the MT7601U's `reg_start`/`reg_num`, the AR9565's
  EEPROM code through ISC `ath/regd.c`), TX wrapping, key installation, and every recovery policy.
- The chip's own breadcrumbs. The generic loop prints one line per channel, and the chip prints its own.

## 4. How the lift would go (steps, cycles and gates)

| Step | What | Kernel-touching? | Gate | Kill-switch |
|---|---|---|---|---|
| 1 | `scan_logic.rs` with `parse_bss`, `BssTable`, `candidates`, `plan`; host KATs on hand-laid beacon and probe-response bytes (the byte-oracle rule: fixtures written from the 802.11 element layout, not captured through a summarizing fetch). The existing `rx_logic` frame tests move over unchanged as oracles | No (host-only module, no caller yet) | push CI | not needed: no caller |
| 2 | The MT7601U calls `parse_bss`/`BssTable`/`candidates` instead of its inline code, with the "by channel" order and the same breadcrumbs | Yes | quick tier, plus the `mt7601u_*` cells; the bare-metal scan is outside the gate (it needs real air) | `wifi` off is unchanged; with `wifi` on, the same BSS list and the same failover order for the same frames (a host test replays recorded frame sequences through the old and new code) |
| 3 | The `ScanRadio` trait and the generic loop; the MT7601U's `scan` becomes its two trait calls | Yes | as step 2 | as step 2; the serial lines the bring-up runbooks read stay the same text |
| 4 | The AR9565 driver uses steps 1-3 from its first scan rung | Yes (that driver's own lane) | its THINK | its own |

**Step 1 as built** (`kernel/src/net/wifi/scan_logic.rs`, tests in `tools/wifi-scan-logic-tests`; not in the
kernel's module tree, so no kernel build compiles it yet):
- `parse_bss` rejects the whole frame on any malformed element: a header cut off, a length past the end, an SSID
  over 32 bytes, a DS Parameter Set that isn't 1 byte, HT Capabilities that aren't 26 bytes or HT Operation that
  isn't 22, Supported Rates of 0 or more than 8 bytes, an empty Extended Rates, a duplicated SSID/DS/HT/RSN/rates
  element, or an RSN element whose version, counts or capabilities don't fit. Each shape has its own test. A
  sweep sets every element byte of each frame to all 256 values, and cuts every prefix; nothing panics, and a
  prefix parses only at an element boundary.
- **Malformed frames are dropped (the PM's ruling, relay 886 item 8; decided before step 2).**
  - **The change:** today `frame_bssid` records a BSS whatever its elements hold, and `frame_ssid` and
    `frame_channel` disagree on a malformed element: one gives up, the other keeps what it had.
  - **The reviewer's example:** a frame with a good BSSID and SSID followed by a DS Parameter Set cut to
    `[3, 2, 6]` (length 2, one byte present). Today the MT7601U records that BSS with its tuned channel. The
    new parser drops the frame.
  - **The ruling:** the frame is dropped, and **the driver counts the drops and logs the count** (one line per
    scan, beside the BSS total). There is **no lenient mode**. A network that sends only malformed beacons is
    not joined.
  - **Step 2:** its replay test reports how many of the recorded frames are now dropped. That number is
    evidence, not a reason to reopen the ruling.
- **The RSN element (relay 886 item 1).** The standard lets every field after the version be left out, but
  only from the end; each one left out takes a default:
  - group data cipher: CCMP-128;
  - pairwise list: {CCMP-128};
  - AKM list: {802.1X};
  - capabilities: 0;
  - group management cipher: BIP-CMAC-128.

  OpenBSD's `ieee80211_parse_rsn_body` (read for principle) applies the same defaults. So the element may end
  after the version or after any whole field. It is **refused** when it ends inside a field (a 1-3 byte
  cipher, a 1-byte count, a list shorter than its count, a PMKID list cut short) or carries bytes after the
  group management cipher. The parser keeps a field left out as `None`, and `compatible` applies the default
  explicitly (`Rsn::effective_*`). Consequence: a version-only element means AKM 802.1X, which matches neither
  target.
- **What each target accepts (relay 886 item 2).**
  - **Open:** no RSN element and Privacy clear. Privacy without RSN (WEP, WPA1) matches nothing.
  - **Both secured targets:** the group data cipher must be CCMP-128 and the pairwise list must include it.
    **A TKIP group cipher is refused** (the PM's ruling): a mixed-mode network sends broadcast and multicast
    under TKIP, which we don't implement or accept. Pairwise TKIP offered beside CCMP is fine.
  - **The rule behind the rest (the PM's ruling, relay 897):** the scan policy never calls compatible what
    this build's handshake can't complete. It widens when the handshake support lands, not before.
  - **WPA2-PSK:** AKM PSK (type 2).
    - PSK-SHA256 (type 6) alone is refused: `net/wpa/kdf.rs` has only the SHA-1 derivation.
    - **MFP Required is refused.** The association request on `main` (`mlme_logic.rs`, the WPA2 builder)
      advertises RSN capabilities 0, so an access point that requires management frame protection would
      reject us. MFP Capable without Required is accepted, because such an access point admits a station
      without it.
  - **WPA3-SAE: only when the caller says the handshake can do SAE.** `compatible` and `Target` take a
    `Handshake { sae }`.
    - On `main`, SAE is compile-time gated (`wpa3-sae`, off by default) **and** behind a runtime switch
      (`sae_connect::sae_enabled`, default off).
    - So a caller sets `sae` only when both are on. A default build never selects a network it can't join,
      even a good WPA3 one; a transition-mode network is then chosen as WPA2.
    - With SAE on, WPA3 needs AKM SAE (type 8), MFP Capable, and the group management cipher BIP-CMAC-128,
      the one `net/wpa/bip.rs` implements.
- **The table when full (relay 886 item 5).** `BssTable::set_wanted(ssid)` names the network we're looking for.
  - A new **wanted** network (that SSID, not hidden) arriving at a full table evicts the unwanted entry heard
    longest ago: lowest last pass, then earliest in the table. The eviction is counted (`evicted()`), and it
    costs one pass over at most N entries.
  - A new unwanted network is dropped and counted (`dropped()`).
  - **A table full of wanted networks** (relay 897): a new wanted one replaces the wanted entry with the
    weakest signal (no RSSI counts as weakest), heard longest ago, and the replacement is counted
    (`replaced()`). One pass over at most N entries.
  - So a flood of other networks can't hide the wanted one (the test floods a 4-entry table with 10 others),
    and **the first N forged beacons carrying the wanted name can't freeze the table**: the real access point
    still gets in (the test fills the table with four forgeries first).
  - A known network still updates in place when the table is full.
  - **The limit, plainly:** a name in a beacon proves nothing. Anyone can send beacons with the wanted SSID,
    and this table authenticates nobody. A forger who keeps sending more beacons, or louder ones, can still
    push the real access point out of the table. Forged entries stay candidates and may be tried first.
    **Only the handshake proves an access point knows the key:** a forged one fails the PSK or SAE exchange,
    and the caller moves to the next candidate. The table bounds the damage to delay; it does not remove it.

Steps 1 and 2 are one dependency chain. Step 3 can wait until the AR9565 THINK settles how that chip reports
RX completion (interrupt or polled), so the trait isn't designed around USB polling alone. None of these steps
needs the Lenovo. Step 2's risk is a behaviour change in a driver proven on silicon (OT-27), so it wants an
MT7601U bare-metal rerun as its acceptance milestone, not as a merge gate (the merge-bar rule).

## 4a. Step 2's replay kill-switch plan (design only; the PM, 2026-12-13)

Step 2 moves the MT7601U driver from its inline scan code to `scan_logic`. It is kernel-touching, and its
acceptance is a bare-metal rerun. This section fixes, before any code, how the old and new paths are compared,
what counts as the same output, and what is meant to change.

**What is compared.** Both sides are pure functions of the same frame sequence, so the comparison runs on the
host (a test in `tools/wifi-scan-logic-tests`):
- **Old:** a frozen copy of today's path, kept in the test crate as the oracle:
  - `rx_logic::frame_bssid`, `frame_ssid` and `frame_channel` (already host-mounted);
  - the inline `parse_rx` tagging (`frame_channel` or the tuned channel);
  - `record_bss` (first sighting wins, capped at 64);
  - `maybe_associate`'s candidate filter and order (SSID match, optional parked channel, lowest channel
    first, stable).
  The copy is the code at the step-2 base commit, named in the test, and never edited after.
- **New:** `parse_bss` → `BssTable<64>` with `set_wanted(target SSID)` → `candidates(…, Order::ByChannel)`. The
  RSSI is `None`, because the MT7601U's RXWI RSSI isn't read today, so the order is unchanged.
- **The input** is a sequence of `(frame bytes, tuned channel)` pairs, fed to both sides in the same order.

**The corpus** (all committed, all synthetic):
1. Every hand-laid frame in `tools/wifi-scan-logic-tests/src/frames.rs` and the existing `rx_logic` beacon
   fixture (`tools/ai-ops-tests`, `mt7601u_w1_rx_beacon_oracle`; `tools/net-rx-logic-tests` has no beacon
   fixture).
2. Sequences built from them for the cases the MT7601U lane met:
   - a mesh (one SSID, several BSSIDs on channels 1, 6 and 11, the loud steering node first);
   - an overlapping-channel sighting (tuned 3, DS 6);
   - a hidden network revealed by a probe response;
   - more than 64 networks;
   - a targeted (parked-channel) scan;
   - a later sighting that moves the channel, a security mix, the `[3, 2, 6]` frame, an open network with the
     target's name, and a hidden network against a zero-filled target.
3. A deterministic mutation corpus: every byte of every fixture set to every value, alone and after a good
   sighting of the target, plus every prefix of each fixture, so the malformed cases are covered exhaustively,
   not by sampling.
4. **Real air, local only.** A `neo-test` capture mode in the MT7601U driver may dump raw beacon bytes to the
   log sink on the bare-metal run, and the replay can run on them on the PL's machine. **Captures are never
   committed:** a neighbour's SSID and BSSID are personal data. The rules:
   - the dump mode's output goes under a `wifi-captures/` directory, which `.gitignore` ignores wherever it
     sits; no capture is copied anywhere else in the tree;
   - the real-air replay reports **class counts only**: no BSSID, SSID, frame bytes or example list (the
     synthetic examples printed for the committed corpus don't apply to it). The type enforces it: a capture
     run uses `replay_counts`, whose `ClassCounts` holds seven integers (six class counts and the number of
     unclassified differences) and nothing else. The detailed report, with example addresses and descriptions,
     is private to the test crate and runs on the invented corpus only (relay 914 item 6);
   - nothing from a capture goes into a RETURN, a PR, a commit message or a relay beyond those counts.

**What counts as the same output.** For each sequence, compare three things:
- the list of recorded BSSIDs and its order;
- for each BSS, its SSID and channel;
- the candidate list (BSSID, channel) in order for the target.

Every difference must fall into one of the deliberate classes below. **Any difference that falls in no class
fails the replay** (an unclassified difference is a regression, not a judgement call).

**What changes on purpose** (each class is counted and printed by the replay; the PM's rulings are cited):

| Class | Old | New | Why |
|---|---|---|---|
| D1 malformed frame | recorded (the BSSID always; SSID and channel as far as each lenient parser got) | dropped, and counted | relay 886 item 8: dropped and counted, no lenient mode. Example `[3, 2, 6]` |
| D2 security mismatch | a candidate (the old filter has no security check) | not a candidate | relay 886 item 2, relay 897: TKIP group, no CCMP, PSK-SHA256 only, WPA2 with MFP Required, WPA3 without SAE in this build, WEP/WPA1 |
| D3 later sighting updates the BSS | first sighting kept (channel, SSID) | DS/HT channel and SSID updated in place; a tuned-only sighting never overwrites an element's channel | step 1's table; the overlapping-channel trap |
| D4 hidden then revealed | stays as first heard (empty SSID, never a candidate) | SSID filled from the probe response, can become a candidate | step 1's table |
| D5 more than 64 networks | the 65th onward dropped | a wanted network evicts an unwanted one, or replaces the weakest wanted one; counted | relays 886 item 5 and 897 |
| D6 a hidden SSID equal to the target's length | could match a zero-filled target (old compares bytes only) | never a candidate | step 1: a hidden network never matches |

For every class the replay prints the count, and the first three examples' BSSIDs (synthetic ones; the local
real-air run prints counts only).

**The serial lines.** The bring-up runbooks read these, and they keep the same text:
- `mt7601u: survey hop ch=… dwell done — bss total=… (+… this channel)`;
- `targeted scan ch=… dwell done`;
- `scan summary — …`;
- the `bss=` field of the gate frame.

One line is added per scan: `mt7601u: scan frames dropped malformed=… table_full=… evicted=… replaced=…`.
That is the counter the PM's ruling asks the driver to log. `bss total` counts table entries, as today.

**The kernel kill-switch.**
- `scan_logic` is compiled only with `wifi` (which `mt7601u` implies). A kernel without `wifi` is byte-identical,
  checked with the OT-132 recipe's comparison at image A's settings.
- `mt7601u` isn't in image A's feature list.
- With `wifi` on, the replay above is the behavioural half of the kill-switch.

**Gates and acceptance.**
- **The merge gate:** the host replay green with every difference classified, the `mt7601u_*` cells (QEMU,
  device-less: they cover the control flow only), and the recipe for the `wifi`-off kernel.
- **The acceptance milestone,** not a merge gate (the merge-bar rule): a bare-metal rerun of
  `mt7601u_assoc_baremetal`. The same access point must be joined, the lease taken, and the new counter line
  read. It waits for a runner window and for J.c. at the OptiPlex.

**Discriminators for that run:**
- `bss total` against the last run on that site;
- `malformed=` (non-zero names frames the old code would have kept);
- the candidate order line;
- the association outcome.

"Fewer BSSes, `malformed` > 0, same AP joined" is a pass. "Target not found, `malformed` > 0" points at a frame
shape class D1 drops that the access point really sends. The local real-air replay names that shape.

**What happens after "target not found, `malformed` > 0"** (decided now, so the run's outcome can't be argued
afterwards):
1. The acceptance milestone is **not met**. The merged code stays (it cleared the merge bar), and the ledger says
   the milestone is open.
2. The dropped frame is described **by its shape, not its contents**: which `ParseError` rejected it, the element
   ID and declared length where the walk stopped, and the frame's length. That is logged as a class (for
   example `Overrun at element 3, declared 2, 1 left`), with a count. Never its bytes, the network's name or its
   BSSID (rule 4 above).
3. A synthetic frame of that shape is added to the committed corpus, hand-laid, with the AP's identity invented.
   The replay then shows the D1 it causes, like any other.
4. **The strict rule doesn't change quietly.** Accepting that shape is a new design decision: a written
   proposal to the PM, naming the shape, why real access points send it, and what accepting it costs (what else
   the parser would then take). No tolerance is added to `parse_bss` in the same change as the evidence, and no
   lenient mode is added under a flag.
5. Until the PM rules, the driver keeps the strict behaviour.

**The host half (built 2026-12-13, no gate needed).** In `tools/wifi-scan-logic-tests`:
- `old_path.rs`: the frozen old path at `050fda2162ab` (the scan code last changed at `d4a7e8397`). The three
  `rx_logic` functions are copied verbatim; `parse_rx`'s tagging, `record_bss` and the candidate filter are
  restated as functions, each citing its lines. Its header says it is never edited to make a replay pass.
- `replay.rs`: runs both paths, compares the recorded list, each BSS's SSID and channel, and the candidates in
  order, and puts each difference into D1-D6. Anything else is listed as unclassified. It also checks the
  `malformed` counter against the frames the new parser rejects. **Each difference needs a cause of its own**
  (relay 914 item 2), taken from the two paths' per-frame traces, never from what else happened in the sequence:
  - a network the new path lacks is D5 only if the new table turned that network away or evicted it, and D1
    only if the new parser rejected every frame of it;
  - a network only the new path has is D5 only if the old cap turned that network away;
  - a changed channel or SSID is D3 only if that network had a later good sighting, and D1 only if the old path
    took it from a frame the new parser rejects;
  - two networks in a different order are D1 only if one of those two was first recorded by the old path from
    a rejected frame (the new table's eviction keeps the survivors' order, so nothing else can move them); two
    candidates in a different order need one of the two to have its own changed channel or moved position.
- `corpus.rs`: a frame builder (IEEE layouts, invented addresses) and the designed sequences, each with the class
  counts it must produce.
- `replay_tests.rs`: the designed sequences give exactly their classes; the mutation sweep and prefix cuts give no
  unclassified difference, and the sweep must see both agreeing and differing cases; a tampered new output
  (swapped candidate order, a moved single-sighting channel, a lost network, a wrong counter) is caught. The
  reviewer's two cases are tests too: a reordered mesh beside an unrelated malformed beacon, and a lost
  network beside an unrelated full-table event, both unclassified. A test checks that the count-only result
  matches the detailed counts and prints no name or address.
- The kernel switch-over waits for the PM's word and a runner window.

**The switch-over branch** (`claude/ot131-wifi-scan-switchover`, stacked on this note's branch; no PR until the PM
says so):
- **The feature:** `mt7601u-scan-logic = ["mt7601u"]`, off by default and in no image list. It mounts
  `net::wifi::scan_logic` (with `allow(dead_code)`: the scan plan and RSSI order wait for step 3).
- **Three touches in `mt7601u/mod.rs`, each with today's code kept under `cfg(not(...))`:**
  - `parse_rx` hands each frame to `record_frame`: `parse_bss(frame, cur_channel, None)`; a malformed beacon is
    dropped and counted, a non-beacon ignored; then `BssTable<64>::insert`, and the `bss` list is rebuilt as a
    mirror of the table so every serial line, `bss total` and `BSS_COUNT` keep their meaning;
  - `scan()` marks the target's SSID wanted, and prints the counter line
    `mt7601u: scan frames dropped malformed=… table_full=… evicted=… replaced=…` after both the targeted and the
    survey scan;
  - `maybe_associate` takes its candidates from `scan_logic::candidates` (by channel), with `Security::Open` for an
    open target and `Security::Wpa2Psk` otherwise, `Handshake::DEFAULT`. The open-twin defect goes with it (D2).
  - The table is boxed (64 entries are several KiB). **The insert's age is exactly the replay's step index**
    (relay 936 item 3): the driver numbers every frame handed to `record_frame` since bind, rejected and
    non-beacon frames included, and the replay numbers every step. A host test pins it with the reviewer's
    sequence (ages 0 and 3 across a malformed beacon and a short data frame).
  - **`parse_bss` decides the type before the length** (relay 936 item 2): a short frame of another type, the
    one-byte `[0x08]` included, is `NotBeacon` and ignored, never counted malformed; an empty frame has no type
    and is ignored too, as the old path ignores anything under 24 bytes. Only a beacon or probe response under
    36 bytes is `TooShort`. The replay's frozen old path doesn't change, and no designed sequence's class counts
    moved.
- **Off is today's path:** release kernels built from the base (`9be3561b1`) and the branch with `mt7601u`, and with
  `neo-test-mt7601u-scan-baremetal`, have identical `.text`, `.rodata` and `.requests`. `.data` differs in 8 words,
  every one a panic-location line number in `mt7601u/mod.rs`, shifted by exactly the lines inserted above it
  (+10 and +105 after the relay-936 fixes; re-checked at that commit).
- **On:** the replay above is the behavioural proof. Kernel clippy with the feature on adds no warning in the
  touched files (the feature combination's 33 dead-code warnings elsewhere are on the base too); the default
  kernel clippy is clean.
- **No QEMU cell runs the scan path** either way (`mt7601u_scan_baremetal` and `mt7601u_assoc_baremetal` are
  bare-metal only). The acceptance run builds `mt7601u_assoc_baremetal` with `mt7601u-scan-logic` added. Whether
  that becomes its own scenario entry is the PM's call: it touches xtask, which makes the PR full-alone.

## 5. Traps to carry into step 1's bank (from the MT7601U lane)

- **The tuned channel is not the AP's channel.** A strong AP on an overlapping channel is heard while tuned
  elsewhere. DS Parameter Set wins, then HT primary, then tuned. This cost a bare-metal day (`rx_logic.rs:146-157`).
- **One SSID, several BSSIDs (a mesh).** One node steers 2.4 GHz clients away by ignoring auth. Keep every
  matching BSS and fail over; don't pick the first match or only the strongest.
- **A hidden SSID** is an SSID element of length 0, or of the right length with zero bytes. Neither is a match for a
  configured SSID.
- **Truncated or overlong IEs.** The walk stops at the first element that runs past the frame. Today `frame_ssid`
  returns `None` there while `frame_channel` breaks and keeps what it had: one rule for both.
- **Duplicate sightings.** The same BSSID arrives on several channels and as both a beacon and a probe response.
  Update in place; the DS channel decides.
- **Channels 12-14** are allowed only by some regulatory domains. The plan takes the chip's list and never adds
  to it.
- **WPA3 transition mode** advertises PSK and SAE AKMs in one RSN element. Selection must accept it for either
  target, and the association must pick the AKM the target asks for.

## 6. Licences and the prior-art survey (the 2026-10-27 rule)

Nothing is copied from anywhere. The layer is our own code on the 802.11 element layouts (IEEE 802.11-2020
§9.3.3.2, §9.3.3.10, §9.4.1.4, §9.4.2.2-4, §9.4.2.24, §9.4.2.55-56). The AR9565 side can use ISC `ath9k` code
under the vendoring rule; that belongs to its own THINK, not to this layer.

Each source was read raw, with `git` (a blobless depth-1 clone) or `curl` of `raw.githubusercontent.com`, and the
crates' metadata through the crates.io API. **The last commit to each file couldn't be determined from this
session** (the GitHub API is refused here), so the commit read and its committer date are given, as in Seat K's
THINK.

| Project | What it does | Licence | Read at (commit, date) | What we take |
|---|---|---|---|---|
| FreeBSD `net80211` (`ieee80211_input.c` `ieee80211_parse_beacon`, `ieee80211_scan_sta.c`) | Beacon parse and scan cache. On an element running past the end it discards the frame (`IEEE80211_VERIFY_LENGTH` → `IEEE80211_BPARSE_BADIELEN`); it rejects an SSID over 32 bytes and a DS Parameter Set whose length isn't 1 | BSD-2-Clause (SPDX header) | `fc71b89d21ee`, 2026-12-13 | **The principle only**: reject the whole frame. It ignores one trailing byte (`while (efrm - frm > 1)`); we reject that too |
| OpenBSD `net80211` (`ieee80211_input.c`) | Beacon parse | BSD (Onoe, Leffler, Bergamini notices) | `0e4e76f4286b`, 2026-12-13 | Cross-check only |
| Linux `net/wireless/scan.c` (cfg80211) | BSS table, element walk (`for_each_element`) | GPL-2.0 | `09a36f3815fa` (master on 2026-12-13; Seat K's THINK reads it at committer date 2026-12-12) | **Principle only, nothing copied** |
| Rust `ieee80211` crate (`Frostie314159/ieee80211-rs`) | `no_std` 802.11 frame parsing and building | MIT OR Apache-2.0 | crate 0.5.9 (2025-08-16); repo HEAD `a2690f6015327f53`, 2025-10-26 | Nothing. It pulls in `bitfield-struct`, `macro-bits`, `mac-parser`, `const_soft_float` and crypto crates for a job that is about 300 lines here. It has had no release for four months; alive, not abandoned |
| Rust `libwifi` crate (`nukesor/libwifi`) | 802.11 frame parsing (std, for monitor-mode tools) | MIT OR Apache-2.0 | crate 0.5.0 (2026-02-23); repo HEAD `8dc3b3d1c427`, 2026-10-26 | Nothing: `std`, built for capture tools |
| IWD `src/scan.c` | Scan and BSS ranking in a userspace supplicant | LGPL-2.1 | **not read**: `git.kernel.org` is refused by this session's network policy | — |

**Why our own code:** the kernel needs `core` only, no allocation, a fixed-capacity table and a reject-whole-frame
rule we can state and test. Both Rust crates would bring dependency trees into the kernel for less than that.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: the MT7601U open-twin defect on `main`, and its smallest fix

**Status:** a fix note; no code on this branch. **Seat:** R. **Date:** 2026-12-13. **Base:** `main` at
`a8681d0e7`. **Found by:** the step-2 replay's `open_twin` case
(`tools/wifi-scan-logic-tests/src/corpus.rs`, branch `claude/ot131-wifi-scan-bss-note`). Relay 914 item 8 agreed it
is a real defect on `main`.

## 1. The defect

`maybe_associate` (`kernel/src/drivers/usb/mt7601u/mod.rs:4061` onward) builds its candidate list from every
scanned BSS whose SSID equals the target's, on the parked channel if one is set (`:4086-4092`). It never looks at
the network's security. The target does say what it wants: `AssocTarget::open` (`:573-574`), which the association
then uses to choose open authentication or the WPA2 4-way (`:3653`, `:3667`, `:3712`, `:3721`).

So when an open network carries the same name as the configured WPA2 network (a guest network, a misconfigured
repeater, or a deliberate copy), it becomes a candidate, sorted among the real ones by channel. The driver
authenticates to it, gets no RSN in the association, and the 4-way never completes; only then does failover move
on. If the twin's channel sorts first, every attempt spends a failed association on it before the real network.
The reverse also holds: an open target would try a WPA2 or WEP network of the same name.

## 2. The smallest change

Three touches, all in the MT7601U driver; no new invariant, no new lock, no change to any byte layout we send.
1. **`rx_logic.rs`:** two fields on `Bss`, `privacy: bool` (capability bit 4, bytes 34-35 of the frame,
   IEEE 802.11-2020 §9.4.1.4) and `rsn: bool` (an RSN element, ID 48, present). One new pure function,
   `frame_security(frame) -> (bool, bool)`, with the same bounded walk as `frame_ssid`: a frame under 36 bytes or
   with an element running past the end gives what was found before that point. And one predicate:
   ```text
   security_fits(bss, open) = if open { !bss.privacy && !bss.rsn } else { bss.rsn }
   ```
   `frame_bssid` sets both fields to `false`, as it does `channel` and the SSID today.
2. **`mod.rs` `parse_rx`** (`:2489-2503`): set `(bss.privacy, bss.rsn) = rx_logic::frame_security(frame)` next
   to the channel and SSID.
3. **`mod.rs` `maybe_associate`** (`:4086-4092`): one more filter, `.filter(|b| rx_logic::security_fits(b,
   base.open))`. If that empties the list, the existing "assoc target SSID not found" line prints, extended
   with `(n matched by name, wrong security)` so the run log tells the two apart.

**What it doesn't do.** It only separates "has RSN" from "has none". A WPA2 target still tries an RSN network
whose suites it can't complete (TKIP group, SAE only, MFP required); those are class D2 of the step-2 switch-over,
where `scan_logic::compatible` checks the suites in full. This fix is the part that needs no RSN parser.

## 3. Its test

Host-only, in `tools/ai-ops-tests` (which mounts `rx_logic.rs`, `lib.rs:137-138`), next to
`mt7601u_w1_rx_beacon_oracle`:
- hand-laid frames, written byte by byte from the IEEE layouts (not by our builders): an open beacon (Privacy
  clear, no RSN), a WEP beacon (Privacy set, no RSN), a WPA2 beacon (Privacy set, RSN with CCMP/PSK), and a WPA2
  beacon whose RSN element runs past the end of the frame;
- `frame_security` on each: `(false, false)`, `(true, false)`, `(true, true)`, and `(true, false)` for the
  truncated one, because the walk stops before it;
- `security_fits` on all four for `open = true` and `open = false`: an open target takes only the first; a WPA2
  target takes only the third;
- a frame under 36 bytes gives `(false, false)` and never panics; plus every prefix of the WPA2 frame.

The step-2 replay corpus then changes in one place: the `open_twin` case stops being a D2 difference, because the
old path no longer picks the twin. That is the evidence the fix did what it says.

## 4. Can it land ahead of the switch-over?

**Yes; it is independent.** It touches only the MT7601U driver and its host tests, which the switch-over also
touches, so whichever lands second rebases. What landing it first costs:
- **The replay's freeze moves.** `old_path.rs` is frozen at `050fda2162ab` and its header says the freeze moves to
  the commit that changes the real path, with the new copy reviewed as such. The fix is such a commit: the frozen
  copy gains the two fields and the filter, and `open_twin`'s expected D2 count becomes zero.
- **Its gate:** kernel-touching (the MT7601U driver; not the SMP core), so the quick tier with the `mt7601u_*`
  cells, which are device-less and only cover the control flow. The host test above is the real check.
- **Its acceptance:** a dongle run against a network that has an open twin. Nothing is set up for that, so the host
  test is the evidence.

**My recommendation:** fold it into the switch-over unless a dongle run is planned before the switch-over lands.
The switch-over's `compatible()` covers this case and the TKIP, SAE-only and MFP-required twins with it, and folding
avoids moving the freeze twice. If a dongle run comes first (for example the Lenovo with the dongle, see the
answer to the PM), land this first: it is three small touches and a host test.

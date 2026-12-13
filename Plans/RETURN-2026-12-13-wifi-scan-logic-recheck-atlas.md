<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 897 — Wi-Fi scan logic narrow re-check

Reviewed `claude/ot131-wifi-scan-bss-note` at `36492cd80f02832ea853b593a7fad338ab212a73`, range `6b9857210..36492cd80`. The base is the reviewed `d2654002c` code; the intervening rebase is documented as docs-only. This is a host-only source and test review.

## Checklist

1. **CLOSED — RSN field boundaries and defaults.** `kernel/src/net/wifi/scan_logic.rs:365-448` parses version then each optional whole field, rejecting partial fields, short count lists, and trailing bytes after the group management cipher (`445-446`). Absent values remain `None`; `Rsn::effective_*` at `188-202` applies defaults centrally. The defaults agree with IEEE 802.11-2020 §9.4.2.24 and the cipher selector tables: group CCMP-128, pairwise `{CCMP-128}`, AKM `{802.1X}`, capabilities 0, and (when omitted) BIP-CMAC-128 group management cipher. A version-only body `[1,0]` therefore defaults to AKM 802.1X and matches neither WPA2-PSK nor WPA3-SAE (`compatible`, `651-665`; test `tools/wifi-scan-logic-tests/src/tests.rs:186-188`). The seven body boundaries `[2,6,12,18,20,38,42]` parse and every other length through 42 is refused (`tests.rs:131-165`).

2. **OPEN — policy has a WPA2 MFP handshake mismatch.** The policy correctly requires group CCMP and pairwise CCMP, PSK for WPA2 (not PSK-SHA256 alone), SAE plus MFPC for WPA3, and BIP-CMAC-128 for MFP-required WPA2 or SAE (`scan_logic.rs:630-665`). The exact TKIP-group example is tested and refused (`tests.rs:195-200`); pairwise TKIP alongside CCMP is allowed, while TKIP-only pairwise is refused (`201-211`). PSK-SHA256-only is refused (`212-216`). However, a WPA2 RSNE with CCMP group/pairwise, PSK AKM, MFPC|MFPR capabilities, and BIP-CMAC-128 passes `compatible` (the exact bytes are `tests.rs:240-244`), while main's WPA2 association builder emits capabilities zero (`kernel/src/net/wifi/mlme_logic.rs:217-242`) and thus does not advertise MFP capability. Such an AP requires an MFPC-capable station and will reject that association; add MFPC/PMF support before advertising this network as compatible, or reject it in scan policy. SAE has an implementation on main, but it is compile-time gated and runtime disabled by default (`sae_connect.rs:15-33`); the WPA2 MFP example is independently sufficient for this finding.

3. **CLOSED — independent frame oracles.** The prior review's pass still holds: fixture layouts and expected fields are explicitly hand-laid and are not derived by calling the parser (`tools/wifi-scan-logic-tests/src/frames.rs:3-87`; tests `13-78`). The rebase's code changes preserve that structure.

4. **CLOSED — malformed cases and sweeps.** The prior review's pass still holds. The bounded element walk uses checked slices (`scan_logic.rs:93-132`); malformed IE/RSN cases and the whole-frame rejection example are covered in tests (`tests.rs:247-427`). Every fixture prefix and element-byte mutation is exercised (`430-449`), and the dedicated prefix test asserts that only element boundaries parse (`452-469`). The new RSN body prefix sweep is also explicit (`131-165`).

5. **OPEN — spoofed wanted SSIDs can occupy all slots.** The eviction code defines wanted solely by visible SSID equality (`scan_logic.rs:517-531`) and preserves every wanted-looking entry when full (`586-608`). The note says a flood of other networks cannot hide the wanted one (`Plans/NOTE-2026-12-13-wifi-scan-bss-layer.md:117-125`), but does not state the same-SSID spoofing limit. Concrete input: set wanted SSID to `home`; send distinct valid beacons with unique BSSIDs and visible SSID `home` until all `N` slots contain them; then send the real AP's distinct BSSID with SSID `home`. It is deemed wanted, but there is no unwanted victim, so insertion is dropped and counted. The attacker can therefore crowd out the genuine BSSID with forged wanted-SSID beacons. State this in the note and decide whether the policy needs a stronger discriminator.

6. **CLOSED — candidate filters, ordering, hidden SSIDs and channels.** The prior pass still holds: candidates filter hidden/SSID/security/channel and preserve the documented order (`scan_logic.rs:689-760`); relevant tests cover hidden SSIDs, ordering, channel and security behavior (`tests.rs:506-523` and the candidate tests following the table tests). No change in this range weakens those checks.

7. **CLOSED — prior-art survey and traps.** The prior pass still holds. The note includes the trap list (`Plans/NOTE-2026-12-13-wifi-scan-bss-layer.md:132-147`) and the prior-art survey with licenses, read revisions/dates, and reuse decisions (`149-170`). I checked that those sections and claims remain present; I did not independently reproduce each upstream read.

8. **CLOSED — malformed-frame ruling and example.** The note explicitly says malformed frames are dropped and counted, with no lenient mode, and includes the reviewer's truncated DS example `[3, 2, 6]` (`Plans/NOTE-2026-12-13-wifi-scan-bss-layer.md:82-92`).

9. **CLOSED — five earlier passes.** The prior passes on items 3, 4, 6, 7, and 9 remain true. This is still host-only scan logic: the note says the file is not in the kernel module tree (`NOTE:74-75`), and `kernel/src/net/wifi/mod.rs` still does not declare it. The other four are checked above.

## Commands and limits

- Fetched `origin`, read the standing dispatch and relay queue line, and reviewed the exact named range. RAG health was unavailable (connection refused); direct source reads used instead.
- No tests, build, QEMU, or kernel run were performed. The test assertions cited above were read, not executed.

Removed the registered worktree created for this relay after pushing this RETURN; no other worktrees or pre-existing untracked files were removed.

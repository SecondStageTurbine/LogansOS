// SPDX-License-Identifier: MPL-2.0
//! Host KATs for the boot-time eth0 status decisions.

#![allow(dead_code)]

#[path = "../../../kernel/src/drivers/usb/boot_eth0_logic.rs"]
mod boot_eth0_logic;

#[cfg(test)]
mod tests {
    use super::boot_eth0_logic::*;

    #[test]
    fn no_device_stops_before_dhcp() {
        assert_eq!(
            pre_dhcp_decision(false, false, false),
            PreDhcpDecision::NoDevice
        );
    }

    #[test]
    fn explicit_down_without_rx_is_no_link() {
        assert_eq!(
            pre_dhcp_decision(true, true, false),
            PreDhcpDecision::NoLink
        );
    }

    #[test]
    fn explicit_down_with_rx_still_attempts_dhcp() {
        assert_eq!(
            pre_dhcp_decision(true, true, true),
            PreDhcpDecision::AttemptDhcp
        );
    }

    #[test]
    fn silent_or_unknown_link_attempts_dhcp() {
        assert_eq!(
            pre_dhcp_decision(true, false, false),
            PreDhcpDecision::AttemptDhcp
        );
    }

    #[test]
    fn final_status_is_lease_or_no_lease_only() {
        assert_eq!(final_dhcp_status(true), BootEth0Status::Lease);
        assert_eq!(final_dhcp_status(false), BootEth0Status::NoLease);
    }

    #[test]
    fn status_codes_round_trip() {
        for status in [
            BootEth0Status::NotStarted,
            BootEth0Status::NoDevice,
            BootEth0Status::NoLink,
            BootEth0Status::NoLease,
            BootEth0Status::Lease,
        ] {
            assert_eq!(BootEth0Status::from_code(status.code()), status);
        }
        assert_eq!(BootEth0Status::from_code(99), BootEth0Status::NotStarted);
    }

    // --- The evidence summary (C1) -------------------------------------

    fn log(devices: &[SeenDevice]) -> SeenLog {
        let mut seen = SeenLog::new();
        for d in devices {
            seen.note(*d);
        }
        seen
    }

    fn lines(ev: &Evidence, devices: &[SeenDevice]) -> Vec<String> {
        let mut out = Vec::new();
        summary(ev, &log(devices), |l| out.push(l.to_string()));
        out
    }

    fn dev(vid: u16, pid: u16, class: u8, claimed: Option<&'static str>) -> SeenDevice {
        SeenDevice {
            host: UsbHost::Xhci,
            port: 1,
            route: 0x1,
            speed: "high",
            vid,
            pid,
            class,
            claimed_by: claimed,
        }
    }

    fn ev(status: BootEth0Status) -> Evidence {
        Evidence {
            status,
            attempts: 4,
            attempts_max: 4,
            rx_frames: 12,
            offers: 0,
            acks: 0,
            tx_complete: 4,
            fence_refusals: 0,
            ep_errors: 0,
        }
    }

    #[test]
    fn a_lease_prints_the_status_and_the_adapter() {
        let mut e = ev(BootEth0Status::Lease);
        e.attempts = 1;
        e.offers = 1;
        e.acks = 1;
        let stick = dev(0x0781, 0x5567, 0x00, Some("usb-storage"));
        let adapter = dev(0x0b95, 0x1790, 0xff, Some(CDC_ECM_DRIVER));
        assert_eq!(
            lines(&e, &[stick, adapter]),
            vec![
                "net-summary: eth0 status=lease dhcp_attempts=1/4 rx_frames=12 offers=1 acks=1",
                "net-summary: eth0 tx_complete=4 fence_refusals=0 ep_errors=0",
                "net-summary: adapter host=xhci port=1 route=0x1 speed=high vid=0b95 pid=1790 class=ff claimed=cdc-ecm",
            ]
        );
    }

    #[test]
    fn no_lease_and_no_link_still_name_the_adapter() {
        for (status, word) in [
            (BootEth0Status::NoLease, "no-lease"),
            (BootEth0Status::NoLink, "no-link"),
        ] {
            let l = lines(
                &ev(status),
                &[dev(0x0b95, 0x1790, 0xff, Some(CDC_ECM_DRIVER))],
            );
            assert_eq!(l.len(), 3);
            assert!(
                l[0].starts_with(&format!("net-summary: eth0 status={word} ")),
                "{}",
                l[0]
            );
            assert!(
                l[1].starts_with("net-summary: eth0 tx_complete="),
                "{}",
                l[1]
            );
            assert!(l[2].starts_with("net-summary: adapter "), "{}", l[2]);
        }
    }

    #[test]
    fn no_device_lists_every_device_and_what_claimed_it() {
        // The adapter enumerated but nothing bound it: that is "seen, not
        // bound", told apart from "not seen" by its line.
        let l = lines(
            &Evidence::NOT_RUN,
            &[
                dev(0x0781, 0x5567, 0x00, Some("usb-storage")),
                dev(0x0b95, 0x1790, 0xff, None),
            ],
        );
        assert_eq!(
            l,
            vec![
                "net-summary: eth0 status=not-run dhcp_attempts=0/0 rx_frames=0 offers=0 acks=0",
                "net-summary: eth0 tx_complete=0 fence_refusals=0 ep_errors=0",
                "net-summary: usb 1/2 host=xhci port=1 route=0x1 speed=high vid=0781 pid=5567 class=00 claimed=usb-storage",
                "net-summary: usb 2/2 host=xhci port=1 route=0x1 speed=high vid=0b95 pid=1790 class=ff claimed=none",
            ]
        );
    }

    #[test]
    fn no_device_and_nothing_enumerated_says_so() {
        let l = lines(&ev(BootEth0Status::NoDevice), &[]);
        assert_eq!(
            l[2],
            "net-summary: no usb devices enumerated (hubs are not listed)"
        );
        assert_eq!(l.len(), 3);
    }

    #[test]
    fn the_device_list_is_capped() {
        let all: Vec<SeenDevice> = (0..11u16).map(|i| dev(0x1000 + i, 1, 0, None)).collect();
        let l = lines(&ev(BootEth0Status::NoDevice), &all);
        assert_eq!(l.len(), 2 + SEEN_SHOWN + 1);
        assert!(l[2].starts_with("net-summary: usb 1/11 "), "{}", l[2]);
        assert!(
            l[SEEN_SHOWN + 1].starts_with("net-summary: usb 8/11 "),
            "{}",
            l[SEEN_SHOWN + 1]
        );
        assert_eq!(
            l[SEEN_SHOWN + 2],
            "net-summary: ... 3 more usb devices not shown"
        );
        assert_eq!(SEEN_SHOWN, 8);
    }

    #[test]
    fn an_adapter_past_the_cap_is_still_printed() {
        // Relay 895 (2): eight other devices, then the adapter ninth.
        let mut all: Vec<SeenDevice> = (0..8u16).map(|i| dev(0x1000 + i, 1, 0, None)).collect();
        all.push(dev(0x0b95, 0x1790, 0xff, Some(CDC_ECM_DRIVER)));
        all.push(dev(0x2000, 2, 0, None));
        let seen = log(&all);
        assert_eq!(seen.total(), 10);
        assert_eq!(seen.kept().count(), SEEN_SHOWN);
        assert_eq!(seen.adapter().map(|d| d.vid), Some(0x0b95));
        let l = lines(&ev(BootEth0Status::NoLease), &all);
        assert_eq!(l.len(), 3);
        assert_eq!(
            l[2],
            "net-summary: adapter host=xhci port=1 route=0x1 speed=high vid=0b95 pid=1790 class=ff claimed=cdc-ecm"
        );
    }

    #[test]
    fn the_first_adapter_is_the_one_kept() {
        let first = dev(0x0b95, 0x1790, 0xff, Some(CDC_ECM_DRIVER));
        let second = dev(0x0525, 0xa4a2, 0x02, Some(CDC_ECM_DRIVER));
        assert_eq!(log(&[first, second]).adapter(), Some(&first));
    }

    // --- Privacy: every line held to its fields' shapes (relay 895 (3)) --

    /// A count: at most ten digits, or the saturated `9999999999+`.
    fn is_dec(v: &str) -> bool {
        let digits = v.strip_suffix('+').unwrap_or(v);
        (v == digits || digits == "9999999999")
            && !digits.is_empty()
            && digits.len() <= 10
            && digits.bytes().all(|b| b.is_ascii_digit())
    }

    fn is_hex(v: &str, len: usize) -> bool {
        v.len() == len && v.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    fn is_ratio(v: &str) -> bool {
        v.split_once('/')
            .is_some_and(|(a, b)| is_dec(a) && is_dec(b))
    }

    /// One `key=value` token: the key is one the summary prints, and the
    /// value has that key's shape.
    fn field_ok(key: &str, value: &str) -> bool {
        match key {
            "status" => ["lease", "no-lease", "no-link", "no-device", "not-run"].contains(&value),
            "dhcp_attempts" => is_ratio(value),
            "rx_frames" | "offers" | "acks" | "tx_complete" | "fence_refusals" | "ep_errors" => {
                is_dec(value)
            }
            "host" => ["xhci", "ehci"].contains(&value),
            "port" => is_dec(value) && value.parse::<u16>().is_ok_and(|p| p <= 255),
            "route" => value
                .strip_prefix("0x")
                .is_some_and(|h| (1..=5).contains(&h.len()) && is_hex(h, h.len())),
            "speed" => ["low", "full", "high", "super", "unknown"].contains(&value),
            "vid" | "pid" => is_hex(value, 4),
            "class" => is_hex(value, 2),
            "claimed" => [
                "none",
                "cdc-ecm",
                "usb-storage",
                "hid-mouse",
                "hid-keyboard",
                "mt7601u",
            ]
            .contains(&value),
            _ => false,
        }
    }

    /// The words a line may carry outside `key=value`.
    fn word_ok(word: &str) -> bool {
        [
            "eth0",
            "adapter",
            "usb",
            "no",
            "devices",
            "enumerated",
            "(hubs",
            "are",
            "not",
            "listed)",
            "...",
            "more",
            "shown",
        ]
        .contains(&word)
            || is_ratio(word)
            || is_dec(word)
    }

    /// A MAC address in any common form: six hex pairs split by ':', '-' or
    /// '.', three 4-digit groups split by '.', or 12 hex digits in a row
    /// (all digits included: counts are capped at ten digits, relay 899).
    fn looks_like_mac(text: &str) -> bool {
        let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
        let words: Vec<&str> = text
            .split(|c: char| c.is_whitespace() || c == '=')
            .collect();
        words.iter().any(|w| {
            [':', '-', '.'].iter().any(|&sep| {
                let parts: Vec<&str> = w.split(sep).collect();
                (parts.len() == 6 && parts.iter().all(|p| hex(p, 2)))
                    || (sep == '.' && parts.len() == 3 && parts.iter().all(|p| hex(p, 4)))
            })
        }) || text
            .split(|c: char| !c.is_ascii_hexdigit())
            .any(|run| run.len() >= 12)
    }

    fn looks_like_ip(text: &str) -> bool {
        // IPv4: a dotted quad. IPv6: any ':' (every form has one).
        text.contains(':')
            || text
                .split(|c: char| !(c.is_ascii_digit() || c == '.'))
                .any(|w| w.split('.').count() == 4 && w.split('.').all(|p| !p.is_empty()))
    }

    /// The check, on one line.
    fn line_is_private(line: &str) -> Result<(), String> {
        let body = line
            .strip_prefix("net-summary: ")
            .ok_or_else(|| format!("no prefix: {line}"))?;
        for token in body.split(' ') {
            let ok = match token.split_once('=') {
                Some((k, v)) => field_ok(k, v),
                None => word_ok(token),
            };
            if !ok {
                return Err(format!("token {token:?} is not a summary field: {line}"));
            }
        }
        if looks_like_mac(body) || looks_like_ip(body) {
            return Err(format!("address-shaped text: {line}"));
        }
        Ok(())
    }

    #[test]
    fn the_privacy_check_catches_what_it_claims_to() {
        // Each line here is what a leak would look like; each must fail.
        for bad in [
            "net-summary: adapter mac=02:00:00:aa:bb:cc",
            "net-summary: adapter 02-00-00-aa-bb-cc",
            "net-summary: adapter 0200.00aa.bbcc",
            "net-summary: adapter 020000aabbcc",
            "net-summary: eth0 ip=192.168.1.20",
            "net-summary: eth0 192.168.1.20",
            "net-summary: eth0 fe80::1",
            "net-summary: eth0 router=10.0.0.1",
            "net-summary: adapter serial=SERIAL-SENTINEL-123",
            "net-summary: adapter SERIAL-SENTINEL-123",
            "net-summary: adapter claimed=SERIAL-SENTINEL-123",
            "net-summary: adapter vid=0b95aabbccdd",
            "net-summary: adapter route=0x1234567",
            // Relay 899: a MAC written as twelve digits in a count field.
            "net-summary: eth0 rx_frames=020000001234",
            "net-summary: eth0 dhcp_attempts=020000001234/4",
            "net-summary: usb 1/020000001234",
            "net-summary: eth0 rx_frames=12345678901",
            "net-summary: eth0 rx_frames=12345678901+",
        ] {
            assert!(line_is_private(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn endpoint_errors_are_printed() {
        // B-23: a halted pipe's error completions show on the photo.
        let mut e = ev(BootEth0Status::NoLease);
        e.ep_errors = 2;
        let l = lines(&e, &[]);
        assert!(l[1].ends_with(" fence_refusals=0 ep_errors=2"), "{}", l[1]);
        line_is_private(&l[1]).unwrap();
    }

    #[test]
    fn counts_print_at_most_ten_digits() {
        assert_eq!(Count(0).to_string(), "0");
        assert_eq!(Count(COUNT_MAX).to_string(), "9999999999");
        assert_eq!(Count(COUNT_MAX + 1).to_string(), "9999999999+");
        assert_eq!(Count(20_000_001_234).to_string(), "9999999999+");
        assert_eq!(Count(u64::MAX).to_string(), "9999999999+");
        // u32::MAX (an attempt count) is ten digits and prints as is.
        assert_eq!(Count(u64::from(u32::MAX)).to_string(), "4294967295");
        let mut e = ev(BootEth0Status::NoLease);
        e.rx_frames = 20_000_001_234;
        let l = lines(&e, &[]);
        assert!(l[0].contains(" rx_frames=9999999999+ "), "{}", l[0]);
        line_is_private(&l[0]).unwrap();
    }

    #[test]
    fn nothing_identifies_the_machine_or_network() {
        // Every line of every outcome, with the counters and ids at their
        // extremes, holds only the summary's fields in their shapes.
        let extremes = Evidence {
            status: BootEth0Status::Lease,
            attempts: u32::MAX,
            attempts_max: u32::MAX,
            rx_frames: u64::MAX,
            offers: u64::MAX,
            acks: u64::MAX,
            tx_complete: u64::MAX,
            fence_refusals: u64::MAX,
            ep_errors: u64::MAX,
        };
        let mut wide = dev(0xffff, 0xffff, 0xff, Some(CDC_ECM_DRIVER));
        wide.port = u8::MAX;
        wide.route = u32::MAX;
        wide.host = UsbHost::Ehci;
        let others: Vec<SeenDevice> = (0..11u16)
            .map(|i| {
                let mut d = dev(0xfff0 + i, 0xabcd, 0xfe, None);
                d.speed = ["low", "full", "high", "super", "unknown"][usize::from(i) % 5];
                d.claimed_by = [
                    None,
                    Some("usb-storage"),
                    Some("hid-mouse"),
                    Some("hid-keyboard"),
                    Some("mt7601u"),
                ][usize::from(i) % 5];
                d
            })
            .collect();
        let statuses = [
            BootEth0Status::NotStarted,
            BootEth0Status::NoDevice,
            BootEth0Status::NoLink,
            BootEth0Status::NoLease,
            BootEth0Status::Lease,
        ];
        let mut checked = 0;
        for status in statuses {
            let e = Evidence { status, ..extremes };
            for devices in [&[wide][..], &others[..], &[][..]] {
                for line in lines(&e, devices) {
                    line_is_private(&line).unwrap();
                    checked += 1;
                }
            }
        }
        assert!(checked >= 5 * (3 + 11 + 3), "{checked}");
    }

    #[test]
    fn every_line_fits_the_screen_at_its_widest() {
        // Relay 1004 (2): 170 columns at 1366 pixels. Every counter and the
        // attempts at their maxima, the longest status word, and devices at
        // their widest (an EHCI device on port 255 at a five-tier route, the
        // longest speed and driver names, numbered past the cap).
        assert_eq!(LINE_MAX, 170);
        let max = Evidence {
            status: BootEth0Status::NoDevice,
            attempts: u32::MAX,
            attempts_max: u32::MAX,
            rx_frames: u64::MAX,
            offers: u64::MAX,
            acks: u64::MAX,
            tx_complete: u64::MAX,
            fence_refusals: u64::MAX,
            ep_errors: u64::MAX,
        };
        let mut widest = 0;
        for status in [
            BootEth0Status::NotStarted,
            BootEth0Status::NoDevice,
            BootEth0Status::NoLink,
            BootEth0Status::NoLease,
            BootEth0Status::Lease,
        ] {
            let e = Evidence { status, ..max };
            let mut wide = dev(0xffff, 0xffff, 0xff, Some("hid-keyboard"));
            wide.port = u8::MAX;
            wide.route = u32::MAX;
            wide.host = UsbHost::Ehci;
            wide.speed = "unknown";
            let many: Vec<SeenDevice> = (0..20).map(|_| wide).collect();
            let mut adapter = wide;
            adapter.claimed_by = Some(CDC_ECM_DRIVER);
            for devices in [&many[..], &[adapter][..], &[][..]] {
                for line in lines(&e, devices) {
                    assert!(
                        line.len() <= LINE_MAX,
                        "{} > {}: {line}",
                        line.len(),
                        LINE_MAX
                    );
                    widest = widest.max(line.len());
                }
            }
        }
        // The two status lines at their maxima.
        let l = lines(&max, &[]);
        assert_eq!(l[0].len(), 128, "{}", l[0]);
        assert_eq!(l[1].len(), 90, "{}", l[1]);
        assert!(widest <= LINE_MAX);
    }
}

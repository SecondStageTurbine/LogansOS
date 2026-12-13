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

    fn lines(ev: &Evidence, kept: &[SeenDevice], total: usize) -> Vec<String> {
        let mut out = Vec::new();
        summary(ev, kept, total, |l| out.push(l.to_string()));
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
            lines(&e, &[stick, adapter], 2),
            vec![
                "net-summary: eth0 status=lease dhcp_attempts=1/4 rx_frames=12 offers=1 acks=1 tx_complete=4 fence_refusals=0",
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
                1,
            );
            assert_eq!(l.len(), 2);
            assert!(
                l[0].starts_with(&format!("net-summary: eth0 status={word} ")),
                "{}",
                l[0]
            );
            assert!(l[1].starts_with("net-summary: adapter "), "{}", l[1]);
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
            2,
        );
        assert_eq!(
            l,
            vec![
                "net-summary: eth0 status=not-run dhcp_attempts=0/0 rx_frames=0 offers=0 acks=0 tx_complete=0 fence_refusals=0",
                "net-summary: usb 1/2 host=xhci port=1 route=0x1 speed=high vid=0781 pid=5567 class=00 claimed=usb-storage",
                "net-summary: usb 2/2 host=xhci port=1 route=0x1 speed=high vid=0b95 pid=1790 class=ff claimed=none",
            ]
        );
    }

    #[test]
    fn no_device_and_nothing_enumerated_says_so() {
        let l = lines(&ev(BootEth0Status::NoDevice), &[], 0);
        assert_eq!(
            l[1],
            "net-summary: no usb devices enumerated (hubs are not listed)"
        );
        assert_eq!(l.len(), 2);
    }

    #[test]
    fn the_device_list_is_capped() {
        let kept: Vec<SeenDevice> = (0..SEEN_SHOWN as u16)
            .map(|i| dev(0x1000 + i, 1, 0, None))
            .collect();
        let l = lines(&ev(BootEth0Status::NoDevice), &kept, 11);
        assert_eq!(l.len(), 1 + SEEN_SHOWN + 1);
        assert!(l[1].starts_with("net-summary: usb 1/11 "), "{}", l[1]);
        assert!(
            l[SEEN_SHOWN].starts_with("net-summary: usb 8/11 "),
            "{}",
            l[SEEN_SHOWN]
        );
        assert_eq!(
            l[SEEN_SHOWN + 1],
            "net-summary: ... 3 more usb devices not shown"
        );
        assert_eq!(SEEN_SHOWN, 8);
    }

    #[test]
    fn nothing_identifies_the_machine_or_network() {
        // The lines carry no MAC address and no IPv4 address: no ':'-separated
        // hex pairs and no dotted quads.
        let mut e = ev(BootEth0Status::Lease);
        e.offers = 1;
        e.acks = 1;
        for line in lines(&e, &[dev(0x0b95, 0x1790, 0xff, Some(CDC_ECM_DRIVER))], 1) {
            let after_prefix = line.trim_start_matches("net-summary:");
            assert!(!after_prefix.contains(':'), "{line}");
            assert!(
                !line
                    .split(|c: char| !(c.is_ascii_digit() || c == '.'))
                    .any(|w| w.matches('.').count() == 3),
                "{line}"
            );
        }
    }
}

// SPDX-License-Identifier: MPL-2.0
use crate::frames::*;
use crate::scan_logic::*;

fn with(prefix: &[u8], elems: &[u8]) -> Vec<u8> {
    let mut v = prefix.to_vec();
    v.extend_from_slice(elems);
    v
}

// --- The oracles: each hand-laid frame, every field --------------------------

#[test]
fn beacon_wpa2_parses_field_by_field() {
    let b = parse_bss(BEACON_WPA2_CH6, 3, Some(-40)).unwrap();
    assert_eq!(b.bssid, [0x02, 0x11, 0x22, 0x33, 0x44, 0x55]);
    assert_eq!(b.ssid(), b"home");
    assert!(!b.hidden);
    // DS wins over the tuned channel (3, an overlapping channel).
    assert_eq!((b.channel, b.channel_source), (6, ChannelSource::Ds));
    assert_eq!(b.beacon_interval, 100);
    assert_eq!(b.capability, 0x0411);
    assert_eq!(
        &b.rates[..b.rates_len as usize],
        &[
            0x82, 0x84, 0x8b, 0x96, 0x0c, 0x12, 0x18, 0x24, 0x30, 0x48, 0x60, 0x6c
        ]
    );
    assert_eq!(b.rates_dropped, 0);
    assert_eq!(
        b.rsn,
        Some(Rsn {
            group: Some(CIPHER_CCMP),
            pairwise: 1 << CIPHER_CCMP,
            akm: 1 << AKM_PSK,
            other_suites: 0,
            caps: 0,
        })
    );
    assert!(!b.ht_capable);
    assert_eq!(b.rssi, Some(-40));
    assert!(!b.is_probe_resp);
    assert!(compatible(&b, Security::Wpa2Psk));
    assert!(!compatible(&b, Security::Wpa3Sae));
    assert!(!compatible(&b, Security::Open));
}

#[test]
fn probe_response_transition_mode_ht_primary() {
    let b = parse_bss(PROBE_RESP_TRANSITION_HT_CH11, 9, None).unwrap();
    assert!(b.is_probe_resp);
    assert_eq!(b.bssid, [0x02, 0xaa, 0xbb, 0xcc, 0xdd, 0xee]);
    assert_eq!(
        (b.channel, b.channel_source),
        (11, ChannelSource::HtPrimary)
    );
    assert!(b.ht_capable);
    let r = b.rsn.unwrap();
    assert!(r.has_akm(AKM_PSK) && r.has_akm(AKM_SAE));
    assert_eq!(r.caps, RSN_CAP_MFPC);
    // WPA3 transition mode: either target may join it.
    assert!(compatible(&b, Security::Wpa2Psk));
    assert!(compatible(&b, Security::Wpa3Sae));
    assert!(!compatible(&b, Security::Open));
}

#[test]
fn hidden_open_beacon() {
    let b = parse_bss(BEACON_OPEN_HIDDEN_CH1, 1, None).unwrap();
    assert!(b.hidden);
    assert_eq!(b.ssid_len, 0);
    assert_eq!(b.rsn, None);
    assert!(compatible(&b, Security::Open));
    // An SSID of the right length made of zero bytes is hidden too.
    let z = with(BEACON_PREFIX_PRIVACY, &[0x00, 0x04, 0, 0, 0, 0]);
    let b = parse_bss(&z, 1, None).unwrap();
    assert!(b.hidden && b.ssid_len == 4);
}

#[test]
fn privacy_without_rsn_matches_nothing() {
    // WEP or WPA1: Privacy set, no RSN element.
    let f = with(BEACON_PREFIX_PRIVACY, &[0x00, 0x01, b'x']);
    let b = parse_bss(&f, 4, None).unwrap();
    for s in [Security::Open, Security::Wpa2Psk, Security::Wpa3Sae] {
        assert!(!compatible(&b, s), "{s:?}");
    }
}

#[test]
fn no_channel_element_uses_the_tuned_channel() {
    let f = with(BEACON_PREFIX_PRIVACY, &[0x00, 0x01, b'x']);
    let b = parse_bss(&f, 4, None).unwrap();
    assert_eq!((b.channel, b.channel_source), (4, ChannelSource::Tuned));
    // No elements at all is well formed too.
    let b = parse_bss(BEACON_PREFIX_PRIVACY, 7, None).unwrap();
    assert_eq!((b.channel, b.hidden), (7, true));
}

#[test]
fn ds_wins_over_ht_primary_whatever_the_order() {
    let mut ht = vec![0x3d, 0x16, 0x09];
    ht.extend_from_slice(&[0; 21]);
    for elems in [
        [ht.clone(), vec![0x03, 0x01, 0x05]].concat(),
        [vec![0x03, 0x01, 0x05], ht.clone()].concat(),
    ] {
        let b = parse_bss(&with(BEACON_PREFIX_PRIVACY, &elems), 1, None).unwrap();
        assert_eq!((b.channel, b.channel_source), (5, ChannelSource::Ds));
    }
}

#[test]
fn rsn_variants() {
    // Version only, then version and group: both well formed.
    assert_eq!(parse_rsn(&[1, 0]), Ok(Rsn::default()));
    let r = parse_rsn(&[1, 0, 0x00, 0x0f, 0xac, 0x04]).unwrap();
    assert_eq!((r.group, r.pairwise, r.akm), (Some(CIPHER_CCMP), 0, 0));
    // A vendor suite is counted, not mapped.
    let r = parse_rsn(&[1, 0, 0x00, 0x50, 0xf2, 0x04, 1, 0, 0x00, 0x50, 0xf2, 0x04]).unwrap();
    assert_eq!((r.group, r.pairwise, r.other_suites), (None, 0, 2));
    // A PMKID list after the capabilities is accepted unread.
    let mut d = vec![
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 8, 0xc0, 0,
    ];
    d.extend_from_slice(&[1, 0]);
    d.extend_from_slice(&[0xab; 16]);
    let r = parse_rsn(&d).unwrap();
    assert_eq!(r.caps, RSN_CAP_MFPR | RSN_CAP_MFPC);
    // SAE without MFP capable is not WPA3.
    let f = with(
        BEACON_PREFIX_PRIVACY,
        &[
            0x00, 0x01, b'x', 0x30, 0x14, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0,
            0x0f, 0xac, 8, 0, 0,
        ],
    );
    let b = parse_bss(&f, 1, None).unwrap();
    assert!(!compatible(&b, Security::Wpa3Sae));
}

// --- Malformed shapes: one test each, each rejected without a panic -----------

fn reject(elems: &[u8]) -> ParseError {
    parse_bss(&with(BEACON_PREFIX_PRIVACY, elems), 1, None).unwrap_err()
}

#[test]
fn too_short_and_not_a_beacon() {
    assert_eq!(
        parse_bss(&BEACON_PREFIX_PRIVACY[..35], 1, None),
        Err(ParseError::TooShort)
    );
    assert_eq!(parse_bss(&[], 1, None), Err(ParseError::TooShort));
    let mut f = BEACON_PREFIX_PRIVACY.to_vec();
    f[0] = 0xb0; // authentication
    assert_eq!(parse_bss(&f, 1, None), Err(ParseError::NotBeacon));
}

#[test]
fn an_element_header_cut_off() {
    assert_eq!(reject(&[0x00]), ParseError::HeaderTruncated { at: 0 });
    assert_eq!(
        reject(&[0x00, 0x01, b'x', 0x03]),
        ParseError::HeaderTruncated { at: 3 }
    );
}

#[test]
fn an_element_running_past_the_end() {
    assert_eq!(
        reject(&[0x00, 0x05, b'a', b'b']),
        ParseError::Overrun {
            at: 0,
            id: 0,
            len: 5
        }
    );
    // The last element of a good frame, its length one too long.
    let mut f = BEACON_WPA2_CH6.to_vec();
    let n = f.len();
    f[n - 5] = 0x05;
    assert!(matches!(
        parse_bss(&f, 1, None),
        Err(ParseError::Overrun {
            id: 0x32,
            len: 5,
            ..
        })
    ));
    // A 255-byte length with almost nothing behind it.
    assert!(matches!(
        reject(&[0xdd, 0xff, 1, 2, 3]),
        ParseError::Overrun {
            id: 0xdd,
            len: 0xff,
            ..
        }
    ));
}

#[test]
fn an_ssid_over_32_bytes() {
    let mut e = vec![0x00, 33];
    e.extend_from_slice(&[b'a'; 33]);
    assert_eq!(reject(&e), ParseError::BadLength { id: 0, len: 33 });
    let mut e = vec![0x00, 32];
    e.extend_from_slice(&[b'a'; 32]);
    assert_eq!(
        parse_bss(&with(BEACON_PREFIX_PRIVACY, &e), 1, None)
            .unwrap()
            .ssid_len,
        32
    );
}

#[test]
fn a_ds_parameter_set_that_is_not_one_byte() {
    assert_eq!(
        reject(&[0x03, 0x00]),
        ParseError::BadLength { id: 3, len: 0 }
    );
    assert_eq!(
        reject(&[0x03, 0x02, 6, 6]),
        ParseError::BadLength { id: 3, len: 2 }
    );
}

#[test]
fn ht_elements_of_the_wrong_length() {
    let mut e = vec![0x3d, 21];
    e.extend_from_slice(&[0; 21]);
    assert_eq!(reject(&e), ParseError::BadLength { id: 61, len: 21 });
    let mut e = vec![0x2d, 25];
    e.extend_from_slice(&[0; 25]);
    assert_eq!(reject(&e), ParseError::BadLength { id: 45, len: 25 });
}

#[test]
fn rates_elements_of_the_wrong_length() {
    assert_eq!(
        reject(&[0x01, 0x00]),
        ParseError::BadLength { id: 1, len: 0 }
    );
    assert_eq!(
        reject(&[0x01, 9, 1, 2, 3, 4, 5, 6, 7, 8, 9]),
        ParseError::BadLength { id: 1, len: 9 }
    );
    assert_eq!(
        reject(&[0x32, 0x00]),
        ParseError::BadLength { id: 50, len: 0 }
    );
    // Extended rates past the kept 16 are counted, not an error.
    let mut e = vec![0x01, 8, 1, 2, 3, 4, 5, 6, 7, 8, 0x32, 12];
    e.extend_from_slice(&[9; 12]);
    let b = parse_bss(&with(BEACON_PREFIX_PRIVACY, &e), 1, None).unwrap();
    assert_eq!((b.rates_len, b.rates_dropped), (16, 4));
}

#[test]
fn elements_that_may_appear_once_appearing_twice() {
    assert_eq!(
        reject(&[0x00, 0x01, b'a', 0x00, 0x01, b'b']),
        ParseError::Duplicate { id: 0 }
    );
    assert_eq!(
        reject(&[0x03, 0x01, 1, 0x03, 0x01, 6]),
        ParseError::Duplicate { id: 3 }
    );
    assert_eq!(
        reject(&[0x30, 0x02, 1, 0, 0x30, 0x02, 1, 0]),
        ParseError::Duplicate { id: 48 }
    );
}

#[test]
fn rsn_elements_that_do_not_parse() {
    // Shorter than the version, or the wrong version.
    assert_eq!(parse_rsn(&[]), Err(ParseError::BadRsn));
    assert_eq!(parse_rsn(&[1]), Err(ParseError::BadRsn));
    assert_eq!(parse_rsn(&[2, 0]), Err(ParseError::BadRsn));
    // A group suite cut short.
    assert_eq!(parse_rsn(&[1, 0, 0, 0x0f, 0xac]), Err(ParseError::BadRsn));
    // A pairwise count of 3 with one suite behind it.
    assert_eq!(
        parse_rsn(&[1, 0, 0, 0x0f, 0xac, 4, 3, 0, 0, 0x0f, 0xac, 4]),
        Err(ParseError::BadRsn)
    );
    // A count of 0xffff (262140 bytes of suites) in a short element.
    assert_eq!(
        parse_rsn(&[1, 0, 0, 0x0f, 0xac, 4, 0xff, 0xff, 0, 0x0f, 0xac, 4]),
        Err(ParseError::BadRsn)
    );
    // A count cut to one byte.
    assert_eq!(
        parse_rsn(&[1, 0, 0, 0x0f, 0xac, 4, 1]),
        Err(ParseError::BadRsn)
    );
    // Capabilities cut to one byte.
    assert_eq!(
        parse_rsn(&[
            1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0
        ]),
        Err(ParseError::BadRsn)
    );
    // And the whole frame is rejected for it.
    assert_eq!(reject(&[0x30, 0x01, 1]), ParseError::BadRsn);
}

#[test]
fn every_prefix_and_every_length_byte_changed_never_panics() {
    for good in [
        BEACON_WPA2_CH6,
        PROBE_RESP_TRANSITION_HT_CH11,
        BEACON_OPEN_HIDDEN_CH1,
    ] {
        // Every prefix: a frame cut anywhere inside its elements is rejected
        // (the elements no longer tile it); at an element boundary it parses.
        for n in 0..=good.len() {
            let _ = parse_bss(&good[..n], 1, None);
        }
        // Every byte of the elements set to every value.
        for i in FIXED_LEN..good.len() {
            for v in 0..=255u8 {
                let mut f = good.to_vec();
                f[i] = v;
                let _ = parse_bss(&f, 1, None);
            }
        }
    }
}

#[test]
fn a_prefix_parses_only_at_an_element_boundary() {
    let good = BEACON_WPA2_CH6;
    // Element boundaries after the fixed fields: SSID 6, rates 10, DS 3,
    // RSN 22, ext rates 6.
    let mut ok = vec![FIXED_LEN];
    for l in [6usize, 10, 3, 22, 6] {
        ok.push(ok.last().unwrap() + l);
    }
    assert_eq!(*ok.last().unwrap(), good.len());
    for n in FIXED_LEN..=good.len() {
        assert_eq!(
            parse_bss(&good[..n], 1, None).is_ok(),
            ok.contains(&n),
            "prefix {n}"
        );
    }
}

// --- The table -----------------------------------------------------------------

fn bss(last: u8, ch: u8, src: ChannelSource, rssi: Option<i8>) -> BssInfo {
    let mut b = parse_bss(BEACON_WPA2_CH6, ch, rssi).unwrap();
    b.bssid[5] = last;
    b.channel = ch;
    b.channel_source = src;
    b
}

#[test]
fn the_table_updates_in_place() {
    let mut t: BssTable<4> = BssTable::new();
    assert_eq!(
        t.insert(bss(1, 6, ChannelSource::Ds, Some(-50)), 0),
        Insert::New
    );
    // Heard again while tuned to 3, no channel element, no RSSI: the DS
    // channel and the old RSSI stay; the pass advances.
    assert_eq!(
        t.insert(bss(1, 3, ChannelSource::Tuned, None), 1),
        Insert::Updated
    );
    let e = t.get(&bss(1, 0, ChannelSource::Tuned, None).bssid).unwrap();
    assert_eq!(
        (e.info.channel, e.info.rssi, e.last_pass),
        (6, Some(-50), 1)
    );
    // A newer DS channel and RSSI replace them.
    t.insert(bss(1, 11, ChannelSource::Ds, Some(-30)), 2);
    let e = t.iter().next().unwrap();
    assert_eq!((e.info.channel, e.info.rssi), (11, Some(-30)));
    assert_eq!(t.len(), 1);
}

#[test]
fn a_hidden_sighting_does_not_erase_a_known_ssid() {
    let mut t: BssTable<2> = BssTable::new();
    t.insert(bss(1, 6, ChannelSource::Ds, None), 0);
    let mut h = bss(1, 6, ChannelSource::Ds, None);
    h.ssid = [0; MAX_SSID];
    h.ssid_len = 0;
    h.hidden = true;
    t.insert(h, 1);
    let e = t.iter().next().unwrap();
    assert_eq!(e.info.ssid(), b"home");
    assert!(!e.info.hidden);
    // The reverse: a hidden network revealed by a probe response.
    let mut t: BssTable<2> = BssTable::new();
    t.insert(h, 0);
    t.insert(bss(1, 6, ChannelSource::Ds, None), 1);
    assert_eq!(t.iter().next().unwrap().info.ssid(), b"home");
}

#[test]
fn the_full_policy_is_counted() {
    let mut t: BssTable<2> = BssTable::new();
    assert_eq!(t.insert(bss(1, 1, ChannelSource::Ds, None), 0), Insert::New);
    assert_eq!(t.insert(bss(2, 6, ChannelSource::Ds, None), 0), Insert::New);
    assert_eq!(t.dropped(), 0);
    // A third network: dropped and counted, the table unchanged.
    assert_eq!(
        t.insert(bss(3, 11, ChannelSource::Ds, None), 0),
        Insert::Full
    );
    assert_eq!(
        t.insert(bss(4, 11, ChannelSource::Ds, None), 0),
        Insert::Full
    );
    assert_eq!((t.len(), t.dropped()), (2, 2));
    // A known network still updates in a full table, and isn't counted.
    assert_eq!(
        t.insert(bss(2, 6, ChannelSource::Ds, Some(-20)), 1),
        Insert::Updated
    );
    assert_eq!(t.dropped(), 2);
    let order: Vec<u8> = t.iter().map(|e| e.info.bssid[5]).collect();
    assert_eq!(order, [1, 2]);
    // A zero-capacity table drops everything.
    let mut z: BssTable<0> = BssTable::new();
    assert_eq!(
        z.insert(bss(1, 1, ChannelSource::Ds, None), 0),
        Insert::Full
    );
    assert_eq!((z.len(), z.dropped()), (0, 1));
}

// --- Candidates ------------------------------------------------------------------

#[test]
fn candidates_by_channel_and_by_rssi() {
    let mut t: BssTable<8> = BssTable::new();
    t.insert(bss(1, 11, ChannelSource::Ds, Some(-70)), 0);
    t.insert(bss(2, 6, ChannelSource::Ds, Some(-30)), 0); // the loud mesh node
    t.insert(bss(3, 1, ChannelSource::Ds, None), 0);
    t.insert(bss(4, 6, ChannelSource::Ds, Some(-60)), 0);
    let mut other = bss(5, 1, ChannelSource::Ds, Some(-10));
    other.ssid[0] = b'x'; // another SSID
    t.insert(other, 0);
    let mut hidden = bss(6, 1, ChannelSource::Ds, Some(-10));
    hidden.hidden = true;
    t.insert(hidden, 0);
    let target = Target {
        ssid: b"home",
        security: Security::Wpa2Psk,
        channel: 0,
    };
    let mut out = [([0u8; 6], 0u8); 8];
    let n = candidates(&t, &target, Order::ByChannel, &mut out);
    let got: Vec<(u8, u8)> = out[..n].iter().map(|(b, c)| (b[5], *c)).collect();
    // Lowest channel first, then first heard.
    assert_eq!(got, [(3, 1), (2, 6), (4, 6), (1, 11)]);
    let n = candidates(&t, &target, Order::ByRssi, &mut out);
    let got: Vec<u8> = out[..n].iter().map(|(b, _)| b[5]).collect();
    // Strongest first; no RSSI last.
    assert_eq!(got, [2, 4, 1, 3]);
    // The parked-channel filter.
    let parked = Target {
        channel: 6,
        ..target
    };
    let n = candidates(&t, &parked, Order::ByChannel, &mut out);
    assert_eq!(n, 2);
    // A security mismatch matches nothing.
    let sae = Target {
        security: Security::Wpa3Sae,
        ..target
    };
    assert_eq!(candidates(&t, &sae, Order::ByChannel, &mut out), 0);
    // A short output keeps the first in order and reports the total.
    let mut one = [([0u8; 6], 0u8); 1];
    assert_eq!(candidates(&t, &target, Order::ByChannel, &mut one), 4);
    assert_eq!(one[0].0[5], 3);
}

// --- The plan ----------------------------------------------------------------------

#[test]
fn the_scan_plan() {
    assert_eq!(
        plan(0, 1, 11),
        Ok(ScanPlan::Survey {
            first: 1,
            count: 11
        })
    );
    assert_eq!(
        plan(0, 1, 11).unwrap().channels().collect::<Vec<_>>(),
        (1..=11).collect::<Vec<u8>>()
    );
    assert_eq!(plan(11, 1, 11), Ok(ScanPlan::Targeted(11)));
    assert_eq!(
        plan(11, 1, 11).unwrap().channels().collect::<Vec<_>>(),
        [11]
    );
    // Never a channel the chip's range doesn't allow.
    assert_eq!(plan(12, 1, 11), Err(PlanError::ChannelNotAllowed(12)));
    assert_eq!(plan(1, 2, 10), Err(PlanError::ChannelNotAllowed(1)));
    assert_eq!(plan(14, 1, 14), Ok(ScanPlan::Targeted(14)));
    assert_eq!(plan(0, 0, 11), Err(PlanError::BadRange));
    assert_eq!(plan(0, 1, 0), Err(PlanError::BadRange));
    assert_eq!(plan(0, 10, 6), Err(PlanError::BadRange));
    assert_eq!(plan(0, 200, 200), Err(PlanError::BadRange));
}

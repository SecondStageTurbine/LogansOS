// SPDX-License-Identifier: MPL-2.0
use crate::frames::*;
use crate::scan_logic::*;

/// A build whose handshake can complete WPA3-SAE.
const SAE_ON: Handshake = Handshake { sae: true };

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
            group: Some(Suite::ieee(CIPHER_CCMP)),
            pairwise: Some(SuiteSet::only(CIPHER_CCMP)),
            akm: Some(SuiteSet::only(AKM_PSK)),
            caps: Some(0),
            pmkid_count: None,
            group_mgmt: None,
        })
    );
    assert!(!b.ht_capable);
    assert_eq!(b.rssi, Some(-40));
    assert!(!b.is_probe_resp);
    assert!(compatible(&b, Security::Wpa2Psk, Handshake::DEFAULT));
    assert!(!compatible(&b, Security::Wpa3Sae, SAE_ON));
    assert!(!compatible(&b, Security::Open, Handshake::DEFAULT));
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
    assert!(r.effective_akm().has(AKM_PSK) && r.effective_akm().has(AKM_SAE));
    assert_eq!(r.caps, Some(RSN_CAP_MFPC));
    // The group management cipher is left out: BIP-CMAC-128 by default.
    assert_eq!(r.group_mgmt, None);
    assert!(r.effective_group_mgmt().is(CIPHER_BIP_CMAC_128));
    // WPA3 transition mode: either target may join it.
    assert!(compatible(&b, Security::Wpa2Psk, Handshake::DEFAULT));
    assert!(compatible(&b, Security::Wpa3Sae, SAE_ON));
    assert!(!compatible(&b, Security::Open, Handshake::DEFAULT));
}

#[test]
fn hidden_open_beacon() {
    let b = parse_bss(BEACON_OPEN_HIDDEN_CH1, 1, None).unwrap();
    assert!(b.hidden);
    assert_eq!(b.ssid_len, 0);
    assert_eq!(b.rsn, None);
    assert!(compatible(&b, Security::Open, Handshake::DEFAULT));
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
        assert!(!compatible(&b, s, SAE_ON), "{s:?}");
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

/// The RSN element's legal truncations (relay 886 item 1): the body may end
/// after the version or after any whole field, and each field left out takes
/// the standard's default, applied by the `effective_*` methods.
#[test]
fn rsn_truncations_at_field_boundaries_take_the_defaults() {
    // Version only: every default.
    let r = parse_rsn(&[1, 0]).unwrap();
    assert_eq!(r, Rsn::default());
    assert!(r.effective_group().is(CIPHER_CCMP));
    assert_eq!(r.effective_pairwise(), SuiteSet::only(CIPHER_CCMP));
    assert_eq!(r.effective_akm(), SuiteSet::only(AKM_8021X));
    assert_eq!(r.effective_caps(), 0);
    assert!(r.effective_group_mgmt().is(CIPHER_BIP_CMAC_128));
    // Each boundary in turn: the fields up to it present, the rest absent.
    let full: &[u8] = &[
        1, 0, // version
        0, 0x0f, 0xac, 4, // group CCMP
        1, 0, 0, 0x0f, 0xac, 4, // pairwise CCMP
        1, 0, 0, 0x0f, 0xac, 2, // AKM PSK
        0x80, 0, // caps MFPC
        1, 0, // PMKID count 1
        0xab, 0xab, 0xab, 0xab, 0xab, 0xab, 0xab, 0xab, 0xab, 0xab, 0xab, 0xab, 0xab, 0xab, 0xab,
        0xab, // the PMKID
        0, 0x0f, 0xac, 6, // group management BIP-CMAC-128
    ];
    let boundaries = [2usize, 6, 12, 18, 20, 38, 42];
    for (k, &end) in boundaries.iter().enumerate() {
        let r = parse_rsn(&full[..end]).unwrap_or_else(|e| panic!("end {end}: {e:?}"));
        assert_eq!(r.group.is_some(), k >= 1, "end {end}");
        assert_eq!(r.pairwise.is_some(), k >= 2, "end {end}");
        assert_eq!(r.akm.is_some(), k >= 3, "end {end}");
        assert_eq!(r.caps.is_some(), k >= 4, "end {end}");
        assert_eq!(r.pmkid_count.is_some(), k >= 5, "end {end}");
        assert_eq!(r.group_mgmt.is_some(), k >= 6, "end {end}");
    }
    // Every other length ends inside a field: refused.
    for end in 0..=full.len() {
        if !boundaries.contains(&end) {
            assert_eq!(
                parse_rsn(&full[..end]),
                Err(ParseError::BadRsn),
                "end {end}"
            );
        }
    }
    // A byte after the group management cipher: refused.
    let mut longer = full.to_vec();
    longer.push(0);
    assert_eq!(parse_rsn(&longer), Err(ParseError::BadRsn));
    // A suite under another OUI is counted, not mapped.
    let r = parse_rsn(&[1, 0, 0x00, 0x50, 0xf2, 0x04, 1, 0, 0x00, 0x50, 0xf2, 0x04]).unwrap();
    assert_eq!(
        r.group,
        Some(Suite {
            oui: [0x00, 0x50, 0xf2],
            kind: 4
        })
    );
    assert_eq!(r.pairwise, Some(SuiteSet { ieee: 0, other: 1 }));
}

/// `compatible` with the defaults applied (relay 886 items 1 and 2).
#[test]
fn compatible_applies_the_defaults_and_the_cipher_policy() {
    let frame = |rsn: &[u8]| {
        let mut e = vec![0x00, 0x01, b'x', 0x30, rsn.len() as u8];
        e.extend_from_slice(rsn);
        parse_bss(&with(BEACON_PREFIX_PRIVACY, &e), 1, None).unwrap()
    };
    // Version only: the AKM defaults to 802.1X, which neither target is.
    let b = frame(&[1, 0]);
    assert!(
        !compatible(&b, Security::Wpa2Psk, Handshake::DEFAULT)
            && !compatible(&b, Security::Wpa3Sae, SAE_ON)
    );
    // Group, pairwise and AKM PSK, nothing after: WPA2-PSK with the default
    // capabilities (no MFP).
    let b = frame(&[
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2,
    ]);
    assert!(compatible(&b, Security::Wpa2Psk, Handshake::DEFAULT));
    // The reviewer's example: group TKIP, pairwise CCMP, AKM PSK. Mixed mode
    // is refused (the PM's ruling).
    let tkip_group = [
        1, 0, 0, 0x0f, 0xac, 2, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0, 0,
    ];
    assert!(!compatible(
        &frame(&tkip_group),
        Security::Wpa2Psk,
        Handshake::DEFAULT
    ));
    // Pairwise TKIP offered beside CCMP is fine.
    let both = [
        1, 0, 0, 0x0f, 0xac, 4, 2, 0, 0, 0x0f, 0xac, 2, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2,
        0, 0,
    ];
    assert!(compatible(
        &frame(&both),
        Security::Wpa2Psk,
        Handshake::DEFAULT
    ));
    // Pairwise TKIP only: refused.
    let tkip_only = [
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 1, 0, 0, 0x0f, 0xac, 2, 0, 0,
    ];
    assert!(!compatible(
        &frame(&tkip_only),
        Security::Wpa2Psk,
        Handshake::DEFAULT
    ));
    // PSK-SHA256 alone: refused (no SHA-256 key derivation yet).
    let sha256 = [
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 6, 0, 0,
    ];
    assert!(!compatible(
        &frame(&sha256),
        Security::Wpa2Psk,
        Handshake::DEFAULT
    ));
    // SAE without MFP Capable is not WPA3.
    let sae_nomfp = [
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 8, 0, 0,
    ];
    assert!(!compatible(&frame(&sae_nomfp), Security::Wpa3Sae, SAE_ON));
    // SAE with MFPC and the group management cipher left out (BIP by
    // default): WPA3.
    let sae = [
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 8, 0x80, 0,
    ];
    assert!(compatible(&frame(&sae), Security::Wpa3Sae, SAE_ON));
    // SAE with MFPC but BIP-GMAC-256 (type 12) named: refused.
    let gmac = [
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 8, 0x80, 0, 0, 0, 0,
        0x0f, 0xac, 12,
    ];
    assert!(!compatible(&frame(&gmac), Security::Wpa3Sae, SAE_ON));
    // WPA2-PSK with MFP Required is refused whatever its group management
    // cipher (relay 897): our association request advertises capabilities 0,
    // so such an access point would reject us.
    let psk_mfpr = [
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0xc0, 0, 0, 0, 0,
        0x0f, 0xac, 12,
    ];
    assert!(!compatible(
        &frame(&psk_mfpr),
        Security::Wpa2Psk,
        Handshake::DEFAULT
    ));
    let psk_mfpr_bip = [
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0xc0, 0, 0, 0, 0,
        0x0f, 0xac, 6,
    ];
    assert!(!compatible(
        &frame(&psk_mfpr_bip),
        Security::Wpa2Psk,
        Handshake::DEFAULT
    ));
    // MFP Capable without Required: accepted (such an access point admits a
    // station without management frame protection).
    let psk_mfpc = [
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0x80, 0,
    ];
    assert!(compatible(
        &frame(&psk_mfpc),
        Security::Wpa2Psk,
        Handshake::DEFAULT
    ));
    // WPA3 needs a handshake that can do SAE (relay 897): a default build
    // never calls a WPA3 network compatible, even a good one.
    assert!(!compatible(
        &frame(&sae),
        Security::Wpa3Sae,
        Handshake::DEFAULT
    ));
    // A transition-mode network: WPA2 in a default build, both with SAE.
    let b = parse_bss(PROBE_RESP_TRANSITION_HT_CH11, 1, None).unwrap();
    assert!(compatible(&b, Security::Wpa2Psk, Handshake::DEFAULT));
    assert!(!compatible(&b, Security::Wpa3Sae, Handshake::DEFAULT));
    assert!(compatible(&b, Security::Wpa3Sae, SAE_ON));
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
    assert_eq!(parse_bss(&[0x80], 1, None), Err(ParseError::TooShort));
    assert_eq!(parse_bss(&[0x50, 0x00], 1, None), Err(ParseError::TooShort));
    let mut f = BEACON_PREFIX_PRIVACY.to_vec();
    f[0] = 0xb0; // authentication
    assert_eq!(parse_bss(&f, 1, None), Err(ParseError::NotBeacon));
}

/// Relay 936 item 2: the type is decided before the length, so a short frame
/// of another type is ignored, never counted as a malformed beacon. An empty
/// frame has no type: ignored too, as the old path ignores it.
#[test]
fn a_short_frame_of_another_type_is_not_a_beacon() {
    assert_eq!(parse_bss(&[], 1, None), Err(ParseError::NotBeacon));
    assert_eq!(parse_bss(&[0x08], 1, None), Err(ParseError::NotBeacon));
    assert_eq!(
        parse_bss(&[0x08, 0x02, 0x00], 1, None),
        Err(ParseError::NotBeacon)
    );
    let mut data = BEACON_PREFIX_PRIVACY[..30].to_vec();
    data[0] = 0x88; // QoS data, cut short
    assert_eq!(parse_bss(&data, 1, None), Err(ParseError::NotBeacon));
    // Every first byte on a one-byte frame: only the two beacon types count.
    for b in 0..=255u8 {
        let want = if b == 0x80 || b == 0x50 {
            ParseError::TooShort
        } else {
            ParseError::NotBeacon
        };
        assert_eq!(parse_bss(&[b], 1, None), Err(want), "{b:#x}");
    }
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
    // A group suite cut short (1 to 3 bytes).
    for n in 3..=5 {
        let d = [1, 0, 0, 0x0f, 0xac];
        assert_eq!(parse_rsn(&d[..n]), Err(ParseError::BadRsn), "{n}");
    }
    // A PMKID count of 2 with one PMKID behind it.
    let mut d = vec![
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0, 0, 2, 0,
    ];
    d.extend_from_slice(&[0xab; 16]);
    assert_eq!(parse_rsn(&d), Err(ParseError::BadRsn));
    // The group management cipher cut to 2 bytes.
    let d = [
        1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0, 0, 0, 0, 0, 0x0f,
    ];
    assert_eq!(parse_rsn(&d), Err(ParseError::BadRsn));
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

/// Relay 886 item 5: a flood of other networks can't keep the wanted one out.
#[test]
fn a_flood_does_not_hide_the_wanted_network() {
    let other = |last: u8, pass: u32| {
        let mut b = bss(last, 1, ChannelSource::Ds, None);
        b.ssid[..4].copy_from_slice(b"spam");
        (b, pass)
    };
    let mut t: BssTable<4> = BssTable::new();
    t.set_wanted(b"home");
    // Ten unwanted networks over passes 0..10: four kept, six dropped.
    for k in 0..10u8 {
        let (b, p) = other(100 + k, k as u32);
        t.insert(b, p);
    }
    assert_eq!((t.len(), t.dropped(), t.evicted()), (4, 6, 0));
    // The first two are heard again in a later pass, so the oldest unwanted is
    // now the third (102, last heard in pass 2).
    t.insert(other(100, 20).0, 20);
    t.insert(other(101, 21).0, 21);
    // The wanted network arrives: it evicts 102, and is a candidate.
    assert_eq!(
        t.insert(bss(1, 6, ChannelSource::Ds, Some(-50)), 22),
        Insert::Evicted
    );
    assert_eq!((t.len(), t.dropped(), t.evicted()), (4, 6, 1));
    let kept: Vec<u8> = t.iter().map(|e| e.info.bssid[5]).collect();
    assert_eq!(kept, [100, 101, 103, 1]);
    let target = Target {
        ssid: b"home",
        security: Security::Wpa2Psk,
        handshake: Handshake::DEFAULT,
        channel: 0,
    };
    let mut out = [([0u8; 6], 0u8); 4];
    assert_eq!(candidates(&t, &target, Order::ByChannel, &mut out), 1);
    // More unwanted networks: still dropped, never evicting.
    assert_eq!(t.insert(other(200, 30).0, 30), Insert::Full);
    assert_eq!(t.dropped(), 7);
    // A second wanted BSS (a mesh node) evicts the next oldest unwanted.
    assert_eq!(
        t.insert(bss(2, 11, ChannelSource::Ds, None), 31),
        Insert::Evicted
    );
    // A table full of wanted networks: a further wanted one replaces the
    // weakest, oldest wanted entry (relay 897), so it can't be frozen.
    let mut w: BssTable<2> = BssTable::new();
    w.set_wanted(b"home");
    w.insert(bss(1, 1, ChannelSource::Ds, Some(-40)), 0);
    w.insert(bss(2, 6, ChannelSource::Ds, Some(-80)), 0);
    assert_eq!(
        w.insert(bss(3, 11, ChannelSource::Ds, None), 1),
        Insert::Replaced
    );
    let kept: Vec<u8> = w.iter().map(|e| e.info.bssid[5]).collect();
    assert_eq!(kept, [1, 3]);
    assert_eq!((w.dropped(), w.evicted(), w.replaced()), (0, 0, 1));
    // A hidden network is never wanted, so it never evicts.
    let mut h = bss(4, 1, ChannelSource::Ds, None);
    h.hidden = true;
    assert!(!t.is_wanted(&h));
    // No wanted SSID set: a full table drops everything new, as before.
    let mut n: BssTable<1> = BssTable::new();
    n.insert(other(1, 0).0, 0);
    assert_eq!(
        n.insert(bss(2, 1, ChannelSource::Ds, None), 0),
        Insert::Full
    );
    // An SSID longer than 32 bytes clears the wanted SSID.
    t.set_wanted(&[b'a'; 33]);
    assert!(!t.is_wanted(&bss(1, 6, ChannelSource::Ds, None)));
}

/// Relay 897: forged beacons carrying the wanted name fill the table first;
/// the real access point still gets in.
#[test]
fn forged_wanted_beacons_cannot_freeze_the_table() {
    let mut t: BssTable<4> = BssTable::new();
    t.set_wanted(b"home");
    // Four forgeries, all named "home", heard first. Two have no RSSI.
    t.insert(bss(0xf1, 6, ChannelSource::Ds, None), 0);
    t.insert(bss(0xf2, 6, ChannelSource::Ds, Some(-60)), 0);
    t.insert(bss(0xf3, 6, ChannelSource::Ds, None), 1);
    t.insert(bss(0xf4, 6, ChannelSource::Ds, Some(-70)), 1);
    assert_eq!(t.len(), 4);
    // The real access point replaces the weakest (no RSSI) forgery heard
    // longest ago, 0xf1.
    assert_eq!(
        t.insert(bss(0x01, 11, ChannelSource::Ds, Some(-45)), 2),
        Insert::Replaced
    );
    let kept: Vec<u8> = t.iter().map(|e| e.info.bssid[5]).collect();
    assert_eq!(kept, [0xf2, 0xf3, 0xf4, 0x01]);
    // Then the next weakest: 0xf3 (no RSSI), before any with a signal.
    t.insert(bss(0xf5, 6, ChannelSource::Ds, Some(-30)), 3);
    let kept: Vec<u8> = t.iter().map(|e| e.info.bssid[5]).collect();
    assert_eq!(kept, [0xf2, 0xf4, 0x01, 0xf5]);
    // Then the weakest with a signal: 0xf4 at -70.
    t.insert(bss(0xf6, 6, ChannelSource::Ds, Some(-50)), 4);
    let kept: Vec<u8> = t.iter().map(|e| e.info.bssid[5]).collect();
    assert_eq!(kept, [0xf2, 0x01, 0xf5, 0xf6]);
    assert_eq!((t.replaced(), t.evicted(), t.dropped()), (3, 0, 0));
    // The real access point is still a candidate. This only keeps it in the
    // table: it authenticates nobody, and the forgeries stay candidates too.
    let target = Target {
        ssid: b"home",
        security: Security::Wpa2Psk,
        handshake: Handshake::DEFAULT,
        channel: 0,
    };
    let mut out = [([0u8; 6], 0u8); 4];
    let n = candidates(&t, &target, Order::ByChannel, &mut out);
    assert_eq!(n, 4);
    assert!(out[..n].iter().any(|(b, _)| b[5] == 0x01));
    // A known BSSID still updates in place in a full table.
    assert_eq!(
        t.insert(bss(0x01, 11, ChannelSource::Ds, Some(-44)), 5),
        Insert::Updated
    );
    assert_eq!(t.replaced(), 3);
}

/// Relay 897: a target's WPA3 acceptance follows the handshake it states.
#[test]
fn a_default_build_never_selects_a_wpa3_only_network() {
    let mut t: BssTable<4> = BssTable::new();
    let mut b = parse_bss(PROBE_RESP_TRANSITION_HT_CH11, 1, None).unwrap();
    // Make it WPA3-only: AKM SAE alone.
    let mut r = b.rsn.unwrap();
    r.akm = Some(SuiteSet::only(AKM_SAE));
    b.rsn = Some(r);
    t.insert(b, 0);
    let mut out = [([0u8; 6], 0u8); 4];
    let sae = Target {
        ssid: b"home",
        security: Security::Wpa3Sae,
        handshake: Handshake::DEFAULT,
        channel: 0,
    };
    assert_eq!(candidates(&t, &sae, Order::ByChannel, &mut out), 0);
    let sae_on = Target {
        handshake: SAE_ON,
        ..sae
    };
    assert_eq!(candidates(&t, &sae_on, Order::ByChannel, &mut out), 1);
    // And a WPA2 target never picks it.
    let wpa2 = Target {
        security: Security::Wpa2Psk,
        ..sae_on
    };
    assert_eq!(candidates(&t, &wpa2, Order::ByChannel, &mut out), 0);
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
        handshake: Handshake::DEFAULT,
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

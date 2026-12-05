// SPDX-License-Identifier: MPL-2.0
//! Command and notification KATs. Every expected byte string is laid out by
//! hand from the pinned headers' structs (offsets in the comments).

use crate::cmd_logic::*;

#[test]
fn sizes_by_hand() {
    // iwl_phy_cfg_cmd_v3: 4 + calib 8 + filters 16
    assert_eq!(PHY_CFG_V3_LEN, 28);
    // general v11 36, channel v8 4 + 68*8, periodic 2*4 + 2 + 2,
    // probe v4: preq (4 + 3*4 + 4 + 512) + 4 + 20*(2+32) + 8*4 + 16*6
    assert_eq!(SCAN_CHANNEL_V8_LEN, 548);
    assert_eq!(SCAN_PROBE_V4_LEN, 1344);
    assert_eq!(SCAN_REQ_V18_LEN, 1948);
    // uid, 4 bytes, tsf 8, 112*8 results, ebs 1+3, ebs map 8
    assert_eq!(SCAN_ITER_V3_LEN, 924);
    // status flags, 2 * lmac(48), umac 16, sku 12, imr 16, platform 8
    assert_eq!(ALIVE_V8_LEN, 152);
}

#[test]
fn wide_headers() {
    // INIT_EXTENDED_CFG: cmd 0x03, group 0x02, seq 0x0005, len 4, rsvd, ver 0
    assert_eq!(
        encode_wide_hdr(group::SYSTEM, id::INIT_EXTENDED_CFG, 0, 0x0005, 4).unwrap(),
        [0x03, 0x02, 0x05, 0x00, 0x04, 0x00, 0x00, 0x00]
    );
    // PHY_CONFIGURATION: cmd 0x6a, group 0, seq 0x0006, len 28, ver 3
    assert_eq!(
        encode_wide_hdr(group::LEGACY, id::PHY_CONFIGURATION, 3, 0x0006, 28).unwrap(),
        [0x6a, 0x00, 0x06, 0x00, 0x1c, 0x00, 0x00, 0x03]
    );
    // SCAN_REQ_UMAC on queue 0 slot 0x7f: cmd 0x0d, group 1, len 1948 = 0x079c, ver 18
    assert_eq!(
        encode_wide_hdr(group::LONG, id::SCAN_REQ_UMAC, 18, 0x007f, 1948).unwrap(),
        [0x0d, 0x01, 0x7f, 0x00, 0x9c, 0x07, 0x00, 0x12]
    );
    assert_eq!(
        encode_wide_hdr(0, 0, 0, 0, 65536),
        Err(CmdError::PayloadTooLong { len: 65536 })
    );
}

/// ALIVE v8 as the device would deliver it: len_n_flags, header, payload.
#[rustfmt::skip]
fn alive_packet() -> Vec<u8> {
    let mut v = vec![
        0x9c, 0x00, 0x00, 0x00,       // len 156 = 4-byte header + 152 payload
        0x01, 0x00, 0x00, 0x80,       // cmd ALIVE, group 0, seq 0x8000 (unsolicited)
        // payload @0
        0xfe, 0xca, 0x01, 0x00,       // status 0xCAFE, flags RFKILL
        // lmac[0] @4
        0x4d, 0x00, 0x00, 0x00,  0x01, 0x00, 0x00, 0x00,  // major 0x4d, minor 1
        0x01, 0x02, 0x00, 0x00,                           // subtype 1, type 2, mac, opt
        0x00, 0x00, 0x00, 0x00,                           // timestamp
        0x00, 0x10, 0x40, 0x00,                           // error_event_table_ptr
    ];
    v.extend_from_slice(&[0u8; 28]);  // rest of lmac[0] dbg ptrs -> @52
    v.extend_from_slice(&[0u8; 48]);  // lmac[1] -> @100
    v.extend_from_slice(&[
        0x6d, 0x00, 0x00, 0x00,  0x1c, 0x46, 0x65, 0xb1,  // umac major 109, minor
        0x00, 0x20, 0x40, 0x00,  0x00, 0x00, 0x00, 0x00,  // error_info_addr, print buf
        0x31, 0x11, 0x05, 0x00,  0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00, // sku @116
        0x00, 0x00, 0x00, 0x80,  0x01, 0x00, 0x00, 0x00,  // imr base @128
        0x00, 0x00, 0x10, 0x00,  0x01, 0x00, 0x00, 0x00,  // imr size, enabled
        0x08, 0x07, 0x06, 0x05,  0x04, 0x03, 0x02, 0x01,  // platform_id @144
    ]);
    v
}

#[test]
fn alive_v8_decodes() {
    let pkt = alive_packet();
    assert_eq!(pkt.len(), 160);
    let p = decode_packet(&pkt).unwrap();
    assert!(p.is(group::LEGACY, id::ALIVE));
    assert!(p.unsolicited());
    assert_eq!(p.payload.len(), 152);
    let a = decode_alive(p.payload).unwrap();
    assert!(a.ok());
    assert!(a.rfkill());
    assert_eq!(a.lmac0, (0x4d, 1, 2, 1));
    assert_eq!(a.lmac0_error_table, 0x0040_1000);
    assert_eq!((a.umac_major, a.umac_minor), (109, 0xb165_461c));
    assert_eq!(a.umac_error_table, 0x0040_2000);
    assert_eq!(a.sku_id, [0x0005_1131, 0, 0]);
    assert_eq!(
        (a.imr_base, a.imr_size, a.imr_enabled),
        (0x1_8000_0000, 0x0010_0000, 1)
    );
    assert_eq!(a.platform_id, Some(0x0102_0304_0506_0708));
}

#[test]
fn alive_v7_and_bad_sizes() {
    let pkt = alive_packet();
    let a = decode_alive(&pkt[8..8 + 144]).unwrap();
    assert_eq!(a.platform_id, None);
    assert_eq!(a.sku_id, [0x0005_1131, 0, 0]);
    assert_eq!(
        decode_alive(&pkt[8..8 + 150]),
        Err(CmdError::UnknownSize { got: 150 })
    );
    // 0xDEAD
    let mut bad = pkt.clone();
    bad[8] = 0xad;
    bad[9] = 0xde;
    assert!(!decode_alive(&bad[8..]).unwrap().ok());
}

#[test]
fn packet_framing_refusals() {
    let pkt = alive_packet();
    // a frame that claims more than the buffer holds
    assert!(decode_packet(&pkt[..100]).is_err());
    // a frame with length < 4 (no header)
    assert!(decode_packet(&[0x02, 0, 0, 0, 0, 0, 0, 0]).is_err());
    // the 13:0 length field ignores the flag bits above it
    let mut f = pkt.clone();
    f[2] = 0x3f; // RX queue bits set
    assert_eq!(decode_packet(&f).unwrap().payload.len(), 152);
}

#[test]
fn init_commands() {
    // BIT(IWL_INIT_PHY) = 1 << 2
    assert_eq!(
        encode_init_extended_cfg(true, false, false),
        [0x04, 0, 0, 0]
    );
    assert_eq!(encode_init_extended_cfg(true, true, true), [0x07, 0, 0, 0]);
    // PHY_SKU 0x00330018: TX chains 3 (bits 19:16), RX chains 3 (bits 23:20)
    assert_eq!(phy_cfg_word(0x0033_0018, None, None), 0x0033_0018);
    assert_eq!(phy_cfg_word(0x0033_0018, Some(0x1), None), 0x0031_0018);
    assert_eq!(phy_cfg_word(0x0033_0018, Some(0x2), Some(0x1)), 0x0012_0018);
    #[rustfmt::skip]
    let want = [
        0x18, 0x00, 0x33, 0x00,                         // phy_cfg
        0x04, 0x03, 0x02, 0x01,  0x0d, 0x0c, 0x0b, 0x0a, // flow, event
        0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00, // four filters
    ];
    assert_eq!(
        encode_phy_cfg_v3(0x0033_0018, 0x0102_0304, 0x0a0b_0c0d, [0; 4]),
        want
    );
    assert_eq!(decode_pnvm_complete(&[0, 0, 0, 0]), Ok(0));
    assert_eq!(
        decode_status(&[1, 2]),
        Err(CmdError::Short { want: 4, got: 2 })
    );
}

#[test]
fn scan_cfg_v5() {
    assert_eq!(
        encode_scan_cfg_v5(3, 3),
        [0, 0, 0, 0, 0x03, 0, 0, 0, 0x03, 0, 0, 0]
    );
}

#[test]
fn passive_scan_v18_bytes() {
    let mut out = [0u8; SCAN_REQ_V18_LEN];
    encode_passive_scan_v18(1, &[1, 6, 36], &mut out).unwrap();
    #[rustfmt::skip]
    let head: [u8; 72] = [
        0x01, 0x00, 0x00, 0x00,  0x06, 0x00, 0x00, 0x00,  // uid 1, ooc priority EXT_6
        // general params @8
        0x06, 0x08,              // flags: PASS_ALL | NTFY_ITER_COMPLETE | FORCE_PASSIVE
        0x00, 0x00,              // reserved, link id
        0x0a, 0x0a,              // active dwell LB, HB
        0x00, 0x00, 0x00, 0x00,  // adwell 2g, 5g, social, flags2
        0x00, 0x00,              // adwell budget
        0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  // max out of time
        0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  // suspend
        0x06, 0x00, 0x00, 0x00,  // scan priority
        0x6e, 0x6e, 0x00, 0x00,  // passive dwell 110 LB/HB, fragments
        // channel params @44
        0x00, 0x03, 0x00, 0x00,  // flags, count 3, n_aps_override
        0x00, 0x00, 0x00, 0x40,  0x01, 0x00, 0x01, 0x00,  // ch 1, 2.4 GHz (1<<30), iter 1
        0x00, 0x00, 0x00, 0x40,  0x06, 0x00, 0x01, 0x00,  // ch 6
        0x00, 0x00, 0x00, 0x00,  0x24, 0x00, 0x01, 0x00,  // ch 36, 5 GHz (0)
    ];
    assert_eq!(&out[..72], &head);
    // the other 65 channel slots are zero up to the periodic params at 592
    assert!(out[72..592].iter().all(|&b| b == 0));
    // periodic: interval 0, iter_count 1; delay 0
    assert_eq!(&out[592..604], &[0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // probe params: all zero
    assert!(out[604..].iter().all(|&b| b == 0));
}

#[test]
fn passive_scan_refusals() {
    let mut out = [0u8; SCAN_REQ_V18_LEN];
    assert_eq!(
        encode_passive_scan_v18(1, &[], &mut out),
        Err(CmdError::TooManyChannels { n: 0 })
    );
    assert_eq!(
        encode_passive_scan_v18(1, &[1; 69], &mut out),
        Err(CmdError::TooManyChannels { n: 69 })
    );
    // 6 GHz is not offered (channel numbers there overlap 2.4/5 GHz ones,
    // so the band is decided by the number range we accept: 15..=35 refused)
    assert_eq!(
        encode_passive_scan_v18(1, &[1, 20], &mut out),
        Err(CmdError::BadChannel { ch: 20 })
    );
    assert_eq!(
        encode_passive_scan_v18(1, &[0], &mut out),
        Err(CmdError::BadChannel { ch: 0 })
    );
}

#[test]
fn scan_notifications() {
    assert_eq!(decode_scan_start(&[0x07, 0, 0, 0, 0, 0, 0, 0]), Ok(7));
    #[rustfmt::skip]
    let c = [
        0x01, 0x00, 0x00, 0x00,  0x00, 0x01, 0x01, 0x00,
        0x10, 0x27, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    ];
    assert_eq!(
        decode_scan_complete(&c).unwrap(),
        ScanComplete {
            uid: 1,
            last_schedule: 0,
            last_iter: 1,
            status: 1,
            ebs_status: 0,
            time_from_last_iter: 10000
        }
    );
    let mut it = vec![0u8; 924];
    it[0] = 0x01; // uid
    it[4] = 2; // scanned channels
    it[5] = 1; // status
    it[7] = 36; // last channel
    it[8..16].copy_from_slice(&[0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01]);
    it[16..24].copy_from_slice(&[0x01, 0x01, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00]);
    it[24..32].copy_from_slice(&[0x24, 0x00, 0x00, 0x00, 0x6e, 0x00, 0x00, 0x00]);
    it[912] = 1; // ebs status
    let mut res = Vec::new();
    let s = decode_scan_iter_v3(&it, |r| res.push(r)).unwrap();
    assert_eq!(
        (s.uid, s.scanned_channels, s.status, s.last_channel),
        (1, 2, 1, 36)
    );
    assert_eq!(s.start_tsf, 0x0102_0304_0506_0708);
    assert_eq!(s.ebs_status, 1);
    assert_eq!(
        res,
        vec![
            ChannelResult {
                channel: 1,
                band: 1,
                probe_status: 0,
                num_probe_not_sent: 0,
                duration: 100
            },
            ChannelResult {
                channel: 36,
                band: 0,
                probe_status: 0,
                num_probe_not_sent: 0,
                duration: 110
            },
        ]
    );
    it[4] = 113;
    assert_eq!(
        decode_scan_iter_v3(&it, |_| {}),
        Err(CmdError::TooManyChannels { n: 113 })
    );
    assert!(decode_scan_iter_v3(&it[..923], |_| {}).is_err());
}

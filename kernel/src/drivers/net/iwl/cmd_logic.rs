// SPDX-License-Identifier: MPL-2.0
//! OT-131 item 3: the host-command and notification formats the BE211's
//! first rungs use, as encode/decode. `core` only, no allocation; host KATs
//! with hand-laid byte oracles in `tools/iwl-logic-tests`.
//!
//! Layouts from the pinned Linux headers (`torvalds/linux` @
//! `c3500c5ef648855b0063e763d3847688fe68711d`, iwlwifi `fw/api/cmdhdr.h`,
//! `alive.h`, `commands.h`, `config.h`, `scan.h`, `nvm-reg.h`,
//! `iwl-trans.h`), read for the byte layout only. The command *versions*
//! are the ones the pinned firmware's `CMD_VERSIONS` table declares
//! (`ucode_logic::cmd_version`): ALIVE notification v8, PHY_CONFIGURATION v3,
//! SCAN_CFG v5, SCAN_REQ_UMAC v18, SCAN_ITERATION_COMPLETE v3, SCAN_COMPLETE
//! v1, SCAN_START v1, PNVM_INIT_COMPLETE v1. A pinned-image host implements
//! exactly these and refuses a firmware that declares others.
//!
//! The first scan is **passive**: it transmits nothing (no probe request),
//! so it needs no transmit-power or regulatory decision (see the platform
//! data note). Active scanning is a later rung.

#![allow(dead_code)] // host-oracled core; the command path is a later rung

/// Command groups (`enum iwl_mvm_command_groups`).
pub mod group {
    pub const LEGACY: u8 = 0x0;
    pub const LONG: u8 = 0x1;
    pub const SYSTEM: u8 = 0x2;
    pub const REGULATORY_AND_NVM: u8 = 0xc;
}

/// The command and notification ids used by the first rungs.
pub mod id {
    // legacy group
    pub const ALIVE: u8 = 0x01;
    pub const INIT_COMPLETE: u8 = 0x04;
    pub const SCAN_COMPLETE_UMAC: u8 = 0x0f;
    pub const PHY_CONFIGURATION: u8 = 0x6a;
    pub const SCAN_START_UMAC: u8 = 0xb2;
    pub const SCAN_ITER_COMPLETE_UMAC: u8 = 0xb5;
    // long group
    pub const SCAN_CFG: u8 = 0x0c;
    pub const SCAN_REQ_UMAC: u8 = 0x0d;
    pub const SCAN_ABORT_UMAC: u8 = 0x0e;
    // system group
    pub const INIT_EXTENDED_CFG: u8 = 0x03;
    // regulatory-and-NVM group
    pub const PNVM_INIT_COMPLETE: u8 = 0xfe;
}

/// The versions this host implements (and requires of the image).
pub mod ver {
    pub const ALIVE_NOTIF: u8 = 8;
    pub const PHY_CONFIGURATION: u8 = 3;
    pub const SCAN_CFG: u8 = 5;
    pub const SCAN_REQ_UMAC: u8 = 18;
    pub const SCAN_ITER_COMPLETE_NOTIF: u8 = 3;
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CmdError {
    /// The payload does not fit the 16-bit length field.
    PayloadTooLong { len: usize },
    /// A notification shorter than its version's fixed size.
    Short { want: usize, got: usize },
    /// A length that is not one of the known versions' sizes.
    UnknownSize { got: usize },
    /// More channels than the request can carry.
    TooManyChannels { n: usize },
    /// A channel number that is not a 2.4/5 GHz channel.
    BadChannel { ch: u8 },
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn le64(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

// ---------------------------------------------------------------------------
// Host command header. On the gen2 transport every host command carries the
// 8-byte wide header: cmd, group, sequence(le16), length(le16, payload
// only), reserved, version.
// ---------------------------------------------------------------------------

pub const WIDE_HDR_LEN: usize = 8;

pub fn encode_wide_hdr(
    group: u8,
    cmd: u8,
    version: u8,
    seq: u16,
    payload_len: usize,
) -> Result<[u8; WIDE_HDR_LEN], CmdError> {
    if payload_len > u16::MAX as usize {
        return Err(CmdError::PayloadTooLong { len: payload_len });
    }
    let mut h = [0u8; WIDE_HDR_LEN];
    h[0] = cmd;
    h[1] = group;
    h[2..4].copy_from_slice(&seq.to_le_bytes());
    h[4..6].copy_from_slice(&(payload_len as u16).to_le_bytes());
    h[6] = 0;
    h[7] = version;
    Ok(h)
}

// ---------------------------------------------------------------------------
// Device-to-host packets: `len_n_flags`(le32) + a 4-byte header {cmd, group,
// sequence(le16)} + payload. Sequence bit 15 marks an unsolicited
// notification; otherwise it echoes the command's sequence.
// ---------------------------------------------------------------------------

pub const PKT_HDR_LEN: usize = 8;
pub const SEQ_UNSOLICITED: u16 = 0x8000;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Packet<'a> {
    pub group: u8,
    pub cmd: u8,
    pub seq: u16,
    pub payload: &'a [u8],
}

impl Packet<'_> {
    pub fn unsolicited(&self) -> bool {
        self.seq & SEQ_UNSOLICITED != 0
    }
    pub fn is(&self, group: u8, cmd: u8) -> bool {
        self.group == group && self.cmd == cmd
    }
}

/// Decode one packet at the start of `buf`. The frame length (bits 13:0)
/// includes the 4-byte command header but not `len_n_flags` itself.
pub fn decode_packet(buf: &[u8]) -> Result<Packet<'_>, CmdError> {
    if buf.len() < PKT_HDR_LEN {
        return Err(CmdError::Short {
            want: PKT_HDR_LEN,
            got: buf.len(),
        });
    }
    let len = (le32(buf, 0) & 0x3FFF) as usize;
    if len < 4 || 4 + len > buf.len() {
        return Err(CmdError::Short {
            want: 4 + len.max(4),
            got: buf.len(),
        });
    }
    Ok(Packet {
        cmd: buf[4],
        group: buf[5],
        seq: le16(buf, 6),
        payload: &buf[PKT_HDR_LEN..4 + len],
    })
}

// ---------------------------------------------------------------------------
// ALIVE (v8: 152 bytes; v7: 144 bytes, no platform_id).
// ---------------------------------------------------------------------------

pub const ALIVE_STATUS_OK: u16 = 0xCAFE;
pub const ALIVE_STATUS_ERR: u16 = 0xDEAD;
pub const ALIVE_V7_LEN: usize = 144;
pub const ALIVE_V8_LEN: usize = 152;
const LMAC_ALIVE_LEN: usize = 48;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Alive {
    pub status: u16,
    pub flags: u16,
    /// LMAC 0: (ucode_major, ucode_minor, ver_type, ver_subtype).
    pub lmac0: (u32, u32, u8, u8),
    pub lmac0_error_table: u32,
    pub umac_major: u32,
    pub umac_minor: u32,
    pub umac_error_table: u32,
    pub sku_id: [u32; 3],
    pub imr_base: u64,
    pub imr_size: u32,
    pub imr_enabled: u32,
    pub platform_id: Option<u64>,
}

impl Alive {
    pub fn ok(&self) -> bool {
        self.status == ALIVE_STATUS_OK
    }
    pub fn rfkill(&self) -> bool {
        self.flags & 1 != 0
    }
}

pub fn decode_alive(p: &[u8]) -> Result<Alive, CmdError> {
    let v8 = match p.len() {
        ALIVE_V8_LEN => true,
        ALIVE_V7_LEN => false,
        got => return Err(CmdError::UnknownSize { got }),
    };
    let l0 = 4;
    let umac = 4 + 2 * LMAC_ALIVE_LEN; // 100
    let sku = umac + 16; // 116
    let imr = sku + 12; // 128
    Ok(Alive {
        status: le16(p, 0),
        flags: le16(p, 2),
        lmac0: (le32(p, l0), le32(p, l0 + 4), p[l0 + 9], p[l0 + 8]),
        lmac0_error_table: le32(p, l0 + 16),
        umac_major: le32(p, umac),
        umac_minor: le32(p, umac + 4),
        umac_error_table: le32(p, umac + 8),
        sku_id: [le32(p, sku), le32(p, sku + 4), le32(p, sku + 8)],
        imr_base: le64(p, imr),
        imr_size: le32(p, imr + 8),
        imr_enabled: le32(p, imr + 12),
        platform_id: v8.then(|| le64(p, imr + 16)),
    })
}

// ---------------------------------------------------------------------------
// Init: INIT_EXTENDED_CFG (system 0x03) says which commands the host will
// send before init completes; the host then sends PHY_CONFIGURATION and
// waits for INIT_COMPLETE (legacy 0x04). PNVM load (between ALIVE and these)
// ends with PNVM_INIT_COMPLETE (regulatory 0xfe) carrying a status word.
// ---------------------------------------------------------------------------

/// `enum iwl_extended_cfg_flags` bit numbers.
pub const INIT_DEBUG_CFG: u32 = 0;
pub const INIT_NVM: u32 = 1;
pub const INIT_PHY: u32 = 2;

pub fn encode_init_extended_cfg(phy: bool, nvm: bool, debug: bool) -> [u8; 4] {
    let f = (u32::from(debug) << INIT_DEBUG_CFG)
        | (u32::from(nvm) << INIT_NVM)
        | (u32::from(phy) << INIT_PHY);
    f.to_le_bytes()
}

/// PHY-config chain masks (`enum iwl_fw_phy_cfg`).
pub const PHY_TX_CHAIN_POS: u32 = 16;
pub const PHY_RX_CHAIN_POS: u32 = 20;
pub const PHY_CHAIN_MASK: u32 = 0xF;

/// The word the host sends: the image's `PHY_SKU` with its TX/RX chain
/// fields narrowed by any NVM-reported antenna masks.
pub fn phy_cfg_word(phy_sku: u32, nvm_tx: Option<u8>, nvm_rx: Option<u8>) -> u32 {
    let fw_tx = (phy_sku >> PHY_TX_CHAIN_POS) & PHY_CHAIN_MASK;
    let fw_rx = (phy_sku >> PHY_RX_CHAIN_POS) & PHY_CHAIN_MASK;
    let tx = nvm_tx.map_or(fw_tx, |m| fw_tx & u32::from(m) & PHY_CHAIN_MASK);
    let rx = nvm_rx.map_or(fw_rx, |m| fw_rx & u32::from(m) & PHY_CHAIN_MASK);
    let keep = !((PHY_CHAIN_MASK << PHY_TX_CHAIN_POS) | (PHY_CHAIN_MASK << PHY_RX_CHAIN_POS));
    phy_sku & (keep | (tx << PHY_TX_CHAIN_POS) | (rx << PHY_RX_CHAIN_POS))
}

pub const PHY_CFG_V3_LEN: usize = 28;

/// `struct iwl_phy_cfg_cmd_v3`: phy_cfg, calib {flow, event}, four filter ids.
pub fn encode_phy_cfg_v3(
    phy_cfg: u32,
    flow_trigger: u32,
    event_trigger: u32,
    filters: [u32; 4],
) -> [u8; PHY_CFG_V3_LEN] {
    let mut b = [0u8; PHY_CFG_V3_LEN];
    b[0..4].copy_from_slice(&phy_cfg.to_le_bytes());
    b[4..8].copy_from_slice(&flow_trigger.to_le_bytes());
    b[8..12].copy_from_slice(&event_trigger.to_le_bytes());
    for (i, f) in filters.iter().enumerate() {
        b[12 + 4 * i..16 + 4 * i].copy_from_slice(&f.to_le_bytes());
    }
    b
}

/// The PNVM load status the device reports; 0 is success.
pub fn decode_pnvm_complete(p: &[u8]) -> Result<u32, CmdError> {
    if p.len() < 4 {
        return Err(CmdError::Short {
            want: 4,
            got: p.len(),
        });
    }
    Ok(le32(p, 0))
}

/// The generic response every command can return: a single status word.
pub fn decode_status(p: &[u8]) -> Result<u32, CmdError> {
    decode_pnvm_complete(p)
}

// ---------------------------------------------------------------------------
// Scan.
// ---------------------------------------------------------------------------

pub const SCAN_CFG_V5_LEN: usize = 12;

/// `struct iwl_scan_config` v5: cam, promisc, (deprecated) bcast sta,
/// reserved, then the TX and RX chain masks.
pub fn encode_scan_cfg_v5(tx_chains: u32, rx_chains: u32) -> [u8; SCAN_CFG_V5_LEN] {
    let mut b = [0u8; SCAN_CFG_V5_LEN];
    b[4..8].copy_from_slice(&tx_chains.to_le_bytes());
    b[8..12].copy_from_slice(&rx_chains.to_le_bytes());
    b
}

/// Band codes in a channel's flags (bits 31:30).
pub const PHY_BAND_5: u32 = 0;
pub const PHY_BAND_24: u32 = 1;
pub const CHAN_BAND_POS: u32 = 30;

/// General-flags v2 bits used by the first scan.
pub mod genflags {
    pub const PASS_ALL: u16 = 1 << 1;
    pub const NTFY_ITER_COMPLETE: u16 = 1 << 2;
    pub const FORCE_PASSIVE: u16 = 1 << 11;
}

/// Priority `IWL_SCAN_PRIORITY_EXT_6` (the reference driver's for a
/// regular scan): the seventh value of `enum iwl_scan_priority_ext`, 6.
pub const SCAN_PRIORITY_EXT_6: u32 = 6;

pub const SCAN_MAX_CHANNELS_V8: usize = 68;
/// Sizes of the v18 request's parts.
pub const SCAN_GENERAL_V11_LEN: usize = 36;
pub const SCAN_CHAN_CFG_LEN: usize = 8;
pub const SCAN_CHANNEL_V8_LEN: usize = 4 + SCAN_MAX_CHANNELS_V8 * SCAN_CHAN_CFG_LEN;
pub const SCAN_PERIODIC_V1_LEN: usize = 12;
pub const SCAN_PROBE_V4_LEN: usize = 532 + 4 + 20 * 34 + 8 * 4 + 16 * 6;
pub const SCAN_REQ_V18_LEN: usize =
    8 + SCAN_GENERAL_V11_LEN + SCAN_CHANNEL_V8_LEN + SCAN_PERIODIC_V1_LEN + SCAN_PROBE_V4_LEN;

/// Dwell defaults (TU), as the reference driver's regular scan.
pub const DWELL_ACTIVE: u8 = 10;
pub const DWELL_PASSIVE: u8 = 110;

/// The 2.4 GHz channels 1..=14 and the 5 GHz channels 36..=177 (the scan
/// request carries a channel number and a band; 6 GHz is excluded: it is UHB).
pub fn band_of(ch: u8) -> Option<u32> {
    match ch {
        1..=14 => Some(PHY_BAND_24),
        36..=177 => Some(PHY_BAND_5),
        _ => None,
    }
}

/// Encode a one-shot passive scan request (v18) over `channels`. No SSIDs,
/// no probe template, no adaptive dwell: the device listens on each
/// channel for `passive_dwell` TU and reports what it hears.
pub fn encode_passive_scan_v18(
    uid: u32,
    channels: &[u8],
    out: &mut [u8; SCAN_REQ_V18_LEN],
) -> Result<(), CmdError> {
    if channels.is_empty() || channels.len() > SCAN_MAX_CHANNELS_V8 {
        return Err(CmdError::TooManyChannels { n: channels.len() });
    }
    for &c in channels {
        band_of(c).ok_or(CmdError::BadChannel { ch: c })?;
    }
    *out = [0; SCAN_REQ_V18_LEN];
    out[0..4].copy_from_slice(&uid.to_le_bytes());
    out[4..8].copy_from_slice(&SCAN_PRIORITY_EXT_6.to_le_bytes()); // ooc_priority
    // general params v11 @ 8
    let g = 8;
    let flags = genflags::PASS_ALL | genflags::NTFY_ITER_COMPLETE | genflags::FORCE_PASSIVE;
    out[g..g + 2].copy_from_slice(&flags.to_le_bytes());
    // [g+2] reserved, [g+3] scan_start_mac_or_link_id = 0
    out[g + 4] = DWELL_ACTIVE; // active_dwell[LB]
    out[g + 5] = DWELL_ACTIVE; // active_dwell[HB]
    // adwell defaults, flags2, adwell budget, max_out, suspend: zero
    out[g + 28..g + 32].copy_from_slice(&SCAN_PRIORITY_EXT_6.to_le_bytes());
    out[g + 32] = DWELL_PASSIVE; // passive_dwell[LB]
    out[g + 33] = DWELL_PASSIVE; // passive_dwell[HB]
    // num_of_fragments: zero (not fragmented)
    // channel params v8 @ 44
    let c = g + SCAN_GENERAL_V11_LEN;
    out[c] = 0; // channel flags (no EBS)
    out[c + 1] = channels.len() as u8;
    // n_aps_override: zero (no adaptive dwell)
    for (i, &ch) in channels.iter().enumerate() {
        let o = c + 4 + i * SCAN_CHAN_CFG_LEN;
        let band = band_of(ch).unwrap_or(PHY_BAND_5);
        out[o..o + 4].copy_from_slice(&(band << CHAN_BAND_POS).to_le_bytes());
        out[o + 4] = ch;
        out[o + 5] = 0; // psd_20 (v5) / band (v2): unused
        out[o + 6] = 1; // iter_count
        out[o + 7] = 0; // iter_interval
    }
    // periodic params @ c + 548: one plan, one iteration, no delay
    let p = c + SCAN_CHANNEL_V8_LEN;
    out[p..p + 2].copy_from_slice(&0u16.to_le_bytes()); // interval
    out[p + 2] = 1; // iter_count
    // probe params v4: all zero (no probe template, no SSIDs)
    Ok(())
}

/// SCAN_START (v1): uid + reserved.
pub fn decode_scan_start(p: &[u8]) -> Result<u32, CmdError> {
    if p.len() < 8 {
        return Err(CmdError::Short {
            want: 8,
            got: p.len(),
        });
    }
    Ok(le32(p, 0))
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ScanComplete {
    pub uid: u32,
    pub last_schedule: u8,
    pub last_iter: u8,
    /// 1 = completed, 2 = aborted.
    pub status: u8,
    pub ebs_status: u8,
    pub time_from_last_iter: u32,
}

pub const SCAN_COMPLETE_V1_LEN: usize = 16;

pub fn decode_scan_complete(p: &[u8]) -> Result<ScanComplete, CmdError> {
    if p.len() < SCAN_COMPLETE_V1_LEN {
        return Err(CmdError::Short {
            want: SCAN_COMPLETE_V1_LEN,
            got: p.len(),
        });
    }
    Ok(ScanComplete {
        uid: le32(p, 0),
        last_schedule: p[4],
        last_iter: p[5],
        status: p[6],
        ebs_status: p[7],
        time_from_last_iter: le32(p, 8),
    })
}

/// Per-channel result inside SCAN_ITERATION_COMPLETE.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ChannelResult {
    pub channel: u8,
    pub band: u8,
    pub probe_status: u8,
    pub num_probe_not_sent: u8,
    pub duration: u32,
}

pub const SCAN_MAX_NOTIF_RESULTS: usize = 112;
/// v3: uid, scanned, status, bt, last, tsf(8), 112 × 8 results, ebs(4), ebs map(8).
pub const SCAN_ITER_V3_LEN: usize = 16 + SCAN_MAX_NOTIF_RESULTS * 8 + 4 + 8;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ScanIter {
    pub uid: u32,
    pub scanned_channels: u8,
    pub status: u8,
    pub last_channel: u8,
    pub start_tsf: u64,
    pub ebs_status: u8,
}

/// Decode the fixed part, and hand back the `scanned_channels` results
/// through `f` (refusing a count above the array).
pub fn decode_scan_iter_v3(
    p: &[u8],
    mut f: impl FnMut(ChannelResult),
) -> Result<ScanIter, CmdError> {
    if p.len() < SCAN_ITER_V3_LEN {
        return Err(CmdError::Short {
            want: SCAN_ITER_V3_LEN,
            got: p.len(),
        });
    }
    let n = p[4] as usize;
    if n > SCAN_MAX_NOTIF_RESULTS {
        return Err(CmdError::TooManyChannels { n });
    }
    for i in 0..n {
        let o = 16 + i * 8;
        f(ChannelResult {
            channel: p[o],
            band: p[o + 1],
            probe_status: p[o + 2],
            num_probe_not_sent: p[o + 3],
            duration: le32(p, o + 4),
        });
    }
    let e = 16 + SCAN_MAX_NOTIF_RESULTS * 8;
    Ok(ScanIter {
        uid: le32(p, 0),
        scanned_channels: p[4],
        status: p[5],
        last_channel: p[7],
        start_tsf: le64(p, 8),
        ebs_status: p[e],
    })
}

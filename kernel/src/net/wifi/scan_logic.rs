// SPDX-License-Identifier: MPL-2.0
//! A chip-independent Wi-Fi scan and BSS layer (step 1 of
//! `Plans/NOTE-2026-12-13-wifi-scan-bss-layer.md`): parse a beacon or probe
//! response into a [`BssInfo`], keep the networks heard in a fixed-capacity
//! [`BssTable`], choose candidates for a [`Target`], and plan which channels a
//! scan visits. Pure `core`, no allocation, host-tested
//! (`tools/wifi-scan-logic-tests`). No kernel code calls it yet: step 2 moves
//! the MT7601U driver onto it.
//!
//! **Malformed input.** Every element walk is bounded by the buffer it is
//! given. A frame whose elements don't tile its body exactly (an element header
//! cut off, a length running past the end), or an element longer than its
//! definition allows (an SSID over 32 bytes, a DS Parameter Set that isn't one
//! byte, an RSN element whose suite counts run past it), is rejected whole, as
//! FreeBSD's `ieee80211_parse_beacon` discards it (read for principle). Nothing
//! is ever read past the slice.
//!
//! Layouts: IEEE 802.11-2020 §9.3.3.2 (Beacon), §9.3.3.10 (Probe Response),
//! §9.4.1.4 (Capability Information), §9.4.2.2 (SSID), §9.4.2.3 (Supported
//! Rates), §9.4.2.4 (DS Parameter Set), §9.4.2.24 (RSNE), §9.4.2.55 (HT
//! Capabilities), §9.4.2.56 (HT Operation).

/// Management header (24) plus the fixed beacon/probe-response fields:
/// timestamp (8), beacon interval (2), capability (2).
pub const FIXED_LEN: usize = 24 + 12;
/// Frame Control byte 0 of a beacon and of a probe response (type management).
pub const FC0_BEACON: u8 = 0x80;
pub const FC0_PROBE_RESP: u8 = 0x50;

pub const EID_SSID: u8 = 0;
pub const EID_SUPP_RATES: u8 = 1;
pub const EID_DS_PARAMS: u8 = 3;
pub const EID_HT_CAPABILITY: u8 = 45;
pub const EID_RSN: u8 = 48;
pub const EID_EXT_SUPP_RATES: u8 = 50;
pub const EID_HT_OPERATION: u8 = 61;

pub const MAX_SSID: usize = 32;
/// Supported Rates carries at most 8 rates (§9.4.2.3).
pub const MAX_SUPP_RATES: usize = 8;
/// The rates kept per BSS (Supported plus Extended). More are counted, not kept.
pub const MAX_RATES: usize = 16;
/// HT Capabilities is 26 bytes and HT Operation 22 (§9.4.2.55, §9.4.2.56).
pub const HT_CAP_LEN: usize = 26;
pub const HT_OP_LEN: usize = 22;

/// Capability Information bits used here (§9.4.1.4).
pub const CAP_ESS: u16 = 1 << 0;
pub const CAP_PRIVACY: u16 = 1 << 4;

/// The IEEE 802.11 suite OUI (00-0F-AC).
pub const RSN_OUI: [u8; 3] = [0x00, 0x0f, 0xac];
pub const CIPHER_CCMP: u8 = 4;
pub const AKM_PSK: u8 = 2;
pub const AKM_PSK_SHA256: u8 = 6;
pub const AKM_SAE: u8 = 8;
/// RSN Capabilities: management frame protection required / capable.
pub const RSN_CAP_MFPR: u16 = 1 << 6;
pub const RSN_CAP_MFPC: u16 = 1 << 7;

/// Why a frame was rejected.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Shorter than the header plus the fixed fields.
    TooShort,
    /// Not a beacon or a probe response.
    NotBeacon,
    /// One byte left where an element header needs two.
    HeaderTruncated { at: usize },
    /// An element's length runs past the end of the frame.
    Overrun { at: usize, id: u8, len: u8 },
    /// An element longer or shorter than its definition allows.
    BadLength { id: u8, len: u8 },
    /// An element that may appear once appeared twice.
    Duplicate { id: u8 },
    /// An RSN element that doesn't parse (version, counts or trailing bytes).
    BadRsn,
}

/// One information element: its ID and its body.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Element<'a> {
    pub id: u8,
    pub data: &'a [u8],
}

/// A bounded walk over a run of elements. Yields `Err` once for the first
/// element that doesn't fit, then stops.
pub struct Elements<'a> {
    buf: &'a [u8],
    off: usize,
    done: bool,
}

pub fn elements(buf: &[u8]) -> Elements<'_> {
    Elements {
        buf,
        off: 0,
        done: false,
    }
}

impl<'a> Iterator for Elements<'a> {
    type Item = Result<Element<'a>, ParseError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.off == self.buf.len() {
            return None;
        }
        let rest = &self.buf[self.off..];
        let (Some(&id), Some(&len)) = (rest.first(), rest.get(1)) else {
            self.done = true;
            return Some(Err(ParseError::HeaderTruncated { at: self.off }));
        };
        let Some(data) = rest.get(2..2 + len as usize) else {
            self.done = true;
            return Some(Err(ParseError::Overrun {
                at: self.off,
                id,
                len,
            }));
        };
        self.off += 2 + len as usize;
        Some(Ok(Element { id, data }))
    }
}

/// Where a BSS's channel came from.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChannelSource {
    /// DS Parameter Set: authoritative.
    Ds,
    /// HT Operation's primary channel (no DS Parameter Set).
    HtPrimary,
    /// Neither element: the channel the radio was tuned to when it heard it.
    Tuned,
}

/// A parsed RSN element: suites under the 00-0F-AC OUI as bit masks (bit n is
/// suite type n, types 0..=15), plus a count of suites under any other OUI.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct Rsn {
    pub group: Option<u8>,
    pub pairwise: u16,
    pub akm: u16,
    pub other_suites: u8,
    pub caps: u16,
}

impl Rsn {
    pub const fn has_akm(&self, t: u8) -> bool {
        t < 16 && self.akm & (1 << t) != 0
    }
    pub const fn has_pairwise(&self, t: u8) -> bool {
        t < 16 && self.pairwise & (1 << t) != 0
    }
}

/// What one beacon or probe response says about its network.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BssInfo {
    pub bssid: [u8; 6],
    pub ssid: [u8; MAX_SSID],
    pub ssid_len: u8,
    /// The SSID element was empty or all zero bytes (a hidden network).
    pub hidden: bool,
    pub channel: u8,
    pub channel_source: ChannelSource,
    pub beacon_interval: u16,
    pub capability: u16,
    pub rates: [u8; MAX_RATES],
    pub rates_len: u8,
    /// Rates beyond [`MAX_RATES`] that were not kept.
    pub rates_dropped: u8,
    pub rsn: Option<Rsn>,
    pub ht_capable: bool,
    pub rssi: Option<i8>,
    pub is_probe_resp: bool,
}

impl BssInfo {
    pub fn ssid(&self) -> &[u8] {
        &self.ssid[..self.ssid_len as usize]
    }
}

/// Parse a beacon or probe response (the 802.11 frame, from Frame Control,
/// no FCS). `tuned` is the channel the radio was on; `rssi` is what the
/// radio reported, if anything.
pub fn parse_bss(frame: &[u8], tuned: u8, rssi: Option<i8>) -> Result<BssInfo, ParseError> {
    if frame.len() < FIXED_LEN {
        return Err(ParseError::TooShort);
    }
    let is_probe_resp = match frame[0] {
        FC0_BEACON => false,
        FC0_PROBE_RESP => true,
        _ => return Err(ParseError::NotBeacon),
    };
    let mut bssid = [0u8; 6];
    bssid.copy_from_slice(&frame[16..22]);
    let mut info = BssInfo {
        bssid,
        ssid: [0; MAX_SSID],
        ssid_len: 0,
        hidden: true,
        channel: tuned,
        channel_source: ChannelSource::Tuned,
        beacon_interval: u16::from_le_bytes([frame[32], frame[33]]),
        capability: u16::from_le_bytes([frame[34], frame[35]]),
        rates: [0; MAX_RATES],
        rates_len: 0,
        rates_dropped: 0,
        rsn: None,
        ht_capable: false,
        rssi,
        is_probe_resp,
    };
    let (mut seen_ssid, mut seen_ds, mut seen_htop, mut seen_supp, mut seen_ext) =
        (false, false, false, false, false);
    let mut ht_primary = None;
    for e in elements(&frame[FIXED_LEN..]) {
        let e = e?;
        let len = e.data.len() as u8;
        let once = |seen: &mut bool| {
            if core::mem::replace(seen, true) {
                Err(ParseError::Duplicate { id: e.id })
            } else {
                Ok(())
            }
        };
        match e.id {
            EID_SSID => {
                once(&mut seen_ssid)?;
                if e.data.len() > MAX_SSID {
                    return Err(ParseError::BadLength { id: e.id, len });
                }
                info.ssid[..e.data.len()].copy_from_slice(e.data);
                info.ssid_len = len;
                info.hidden = e.data.iter().all(|&b| b == 0);
            }
            EID_SUPP_RATES | EID_EXT_SUPP_RATES => {
                if e.id == EID_SUPP_RATES {
                    once(&mut seen_supp)?;
                    if e.data.is_empty() || e.data.len() > MAX_SUPP_RATES {
                        return Err(ParseError::BadLength { id: e.id, len });
                    }
                } else {
                    once(&mut seen_ext)?;
                    if e.data.is_empty() {
                        return Err(ParseError::BadLength { id: e.id, len });
                    }
                }
                for &r in e.data {
                    if (info.rates_len as usize) < MAX_RATES {
                        info.rates[info.rates_len as usize] = r;
                        info.rates_len += 1;
                    } else {
                        info.rates_dropped = info.rates_dropped.saturating_add(1);
                    }
                }
            }
            EID_DS_PARAMS => {
                once(&mut seen_ds)?;
                if e.data.len() != 1 {
                    return Err(ParseError::BadLength { id: e.id, len });
                }
                info.channel = e.data[0];
                info.channel_source = ChannelSource::Ds;
            }
            EID_HT_OPERATION => {
                once(&mut seen_htop)?;
                if e.data.len() != HT_OP_LEN {
                    return Err(ParseError::BadLength { id: e.id, len });
                }
                ht_primary = Some(e.data[0]);
            }
            EID_HT_CAPABILITY => {
                if info.ht_capable {
                    return Err(ParseError::Duplicate { id: e.id });
                }
                if e.data.len() != HT_CAP_LEN {
                    return Err(ParseError::BadLength { id: e.id, len });
                }
                info.ht_capable = true;
            }
            EID_RSN => {
                if info.rsn.is_some() {
                    return Err(ParseError::Duplicate { id: e.id });
                }
                info.rsn = Some(parse_rsn(e.data)?);
            }
            _ => {}
        }
    }
    if info.channel_source == ChannelSource::Tuned
        && let Some(p) = ht_primary
    {
        info.channel = p;
        info.channel_source = ChannelSource::HtPrimary;
    }
    Ok(info)
}

/// Parse an RSN element body (§9.4.2.24): version 1, then optionally the group
/// cipher, the pairwise list, the AKM list and the capabilities, each field
/// present only if every earlier one is. Anything after the capabilities (PMKID
/// list, group management cipher) is accepted unread. A count that runs past
/// the element is rejected.
pub fn parse_rsn(d: &[u8]) -> Result<Rsn, ParseError> {
    let mut r = Rsn::default();
    let Some(ver) = d.get(0..2) else {
        return Err(ParseError::BadRsn);
    };
    if u16::from_le_bytes([ver[0], ver[1]]) != 1 {
        return Err(ParseError::BadRsn);
    }
    let mut off = 2;
    if off == d.len() {
        return Ok(r);
    }
    let suite = |s: &[u8]| -> (bool, u8) { (s[..3] == RSN_OUI, s[3]) };
    let Some(g) = d.get(off..off + 4) else {
        return Err(ParseError::BadRsn);
    };
    let (std, t) = suite(g);
    if std {
        r.group = Some(t);
    } else {
        r.other_suites = r.other_suites.saturating_add(1);
    }
    off += 4;
    for list in 0..2 {
        if off == d.len() {
            return Ok(r);
        }
        let Some(c) = d.get(off..off + 2) else {
            return Err(ParseError::BadRsn);
        };
        let count = u16::from_le_bytes([c[0], c[1]]) as usize;
        off += 2;
        let Some(bytes) = count.checked_mul(4).and_then(|n| d.get(off..off + n)) else {
            return Err(ParseError::BadRsn);
        };
        for s in bytes.chunks_exact(4) {
            let (std, t) = suite(s);
            if std && t < 16 {
                if list == 0 {
                    r.pairwise |= 1 << t;
                } else {
                    r.akm |= 1 << t;
                }
            } else {
                r.other_suites = r.other_suites.saturating_add(1);
            }
        }
        off += bytes.len();
    }
    if off == d.len() {
        return Ok(r);
    }
    let Some(c) = d.get(off..off + 2) else {
        return Err(ParseError::BadRsn);
    };
    r.caps = u16::from_le_bytes([c[0], c[1]]);
    Ok(r)
}

/// What a table insert did.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Insert {
    New,
    Updated,
    /// The table was full and this BSSID wasn't in it: dropped and counted.
    Full,
}

/// One table entry: the latest information and the scan pass it was last
/// heard in.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub info: BssInfo,
    pub last_pass: u32,
}

/// The networks heard, at most `N`, in the order first heard. An insert for a
/// BSSID already present updates it in place:
/// - the channel, unless the new sighting only has the tuned channel and the
///   old one came from an element;
/// - the RSSI, if the new sighting reports one;
/// - the SSID, if the old one was hidden and the new one isn't (a probe
///   response can reveal a hidden network);
/// - everything else from the newest sighting.
///
/// An insert of a new BSSID into a full table is dropped and counted in
/// [`BssTable::dropped`].
pub struct BssTable<const N: usize> {
    entries: [Option<Entry>; N],
    len: usize,
    dropped: u32,
}

impl<const N: usize> Default for BssTable<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> BssTable<N> {
    pub const fn new() -> Self {
        BssTable {
            entries: [None; N],
            len: 0,
            dropped: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// New BSSIDs dropped because the table was full.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    pub fn iter(&self) -> impl Iterator<Item = &Entry> {
        self.entries[..self.len].iter().flatten()
    }

    pub fn get(&self, bssid: &[u8; 6]) -> Option<&Entry> {
        self.iter().find(|e| &e.info.bssid == bssid)
    }

    pub fn insert(&mut self, info: BssInfo, pass: u32) -> Insert {
        if let Some(e) = self.entries[..self.len]
            .iter_mut()
            .flatten()
            .find(|e| e.info.bssid == info.bssid)
        {
            let old = e.info;
            let mut new = info;
            if new.channel_source == ChannelSource::Tuned
                && old.channel_source != ChannelSource::Tuned
            {
                new.channel = old.channel;
                new.channel_source = old.channel_source;
            }
            if new.rssi.is_none() {
                new.rssi = old.rssi;
            }
            if new.hidden && !old.hidden {
                new.ssid = old.ssid;
                new.ssid_len = old.ssid_len;
                new.hidden = false;
            }
            e.info = new;
            e.last_pass = pass;
            return Insert::Updated;
        }
        if self.len == N {
            self.dropped = self.dropped.saturating_add(1);
            return Insert::Full;
        }
        self.entries[self.len] = Some(Entry {
            info,
            last_pass: pass,
        });
        self.len += 1;
        Insert::New
    }
}

/// The security a target asks for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Security {
    /// No RSN element and the Privacy bit clear.
    Open,
    /// WPA2-PSK: AKM PSK (or PSK-SHA256), pairwise CCMP.
    Wpa2Psk,
    /// WPA3-SAE: AKM SAE, pairwise CCMP, MFP capable.
    Wpa3Sae,
}

/// Whether a network can be joined with `want`. A WPA3 transition-mode network
/// (PSK and SAE in one RSN element) is compatible with either. A network with
/// the Privacy bit and no RSN element (WEP or WPA1) is compatible with none.
pub fn compatible(info: &BssInfo, want: Security) -> bool {
    match (want, info.rsn) {
        (Security::Open, None) => info.capability & CAP_PRIVACY == 0,
        (Security::Open, Some(_)) => false,
        (_, None) => false,
        (Security::Wpa2Psk, Some(r)) => {
            (r.has_akm(AKM_PSK) || r.has_akm(AKM_PSK_SHA256)) && r.has_pairwise(CIPHER_CCMP)
        }
        (Security::Wpa3Sae, Some(r)) => {
            r.has_akm(AKM_SAE) && r.has_pairwise(CIPHER_CCMP) && r.caps & RSN_CAP_MFPC != 0
        }
    }
}

/// What to look for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Target<'a> {
    pub ssid: &'a [u8],
    pub security: Security,
    /// Only consider networks on this channel (0: any).
    pub channel: u8,
}

/// The order candidates are tried in.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// Lowest channel first, then first heard (the MT7601U's silicon-proven
    /// order: a mesh node that steers 2.4 GHz clients away is not tried first
    /// just because it is loud).
    ByChannel,
    /// Strongest first; no RSSI sorts last; then lowest channel, then first
    /// heard.
    ByRssi,
}

/// Fill `out` with the BSSIDs and channels of every network matching `t`, in
/// `order`, and return how many were written. A hidden network never matches.
/// If more match than `out` holds, the first `out.len()` in order are kept and
/// the return value is the number that matched in all.
pub fn candidates<const N: usize>(
    table: &BssTable<N>,
    t: &Target<'_>,
    order: Order,
    out: &mut [([u8; 6], u8)],
) -> usize {
    // Insertion-sort indices into a fixed array: at most N entries.
    let mut idx = [0usize; N];
    let mut n = 0;
    for (i, e) in table.entries[..table.len].iter().enumerate() {
        let Some(e) = e else { continue };
        let b = &e.info;
        if b.hidden || b.ssid() != t.ssid || !compatible(b, t.security) {
            continue;
        }
        if t.channel != 0 && b.channel != t.channel {
            continue;
        }
        idx[n] = i;
        n += 1;
    }
    let key = |i: usize| {
        let b = &table.entries[i]
            .as_ref()
            .expect("selected entries are present")
            .info;
        match order {
            Order::ByChannel => (0i16, b.channel, i),
            Order::ByRssi => (b.rssi.map_or(i16::MAX, |r| -(r as i16)), b.channel, i),
        }
    };
    for a in 1..n {
        let mut j = a;
        while j > 0 && key(idx[j - 1]) > key(idx[j]) {
            idx.swap(j - 1, j);
            j -= 1;
        }
    }
    for (slot, &i) in out.iter_mut().zip(idx[..n].iter()) {
        let b = &table.entries[i]
            .as_ref()
            .expect("selected entries are present")
            .info;
        *slot = (b.bssid, b.channel);
    }
    n
}

/// Which channels a scan visits.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ScanPlan {
    /// Park on one channel and dwell (a target with a known channel).
    Targeted(u8),
    /// Visit `count` channels from `first`, in order.
    Survey { first: u8, count: u8 },
}

/// Why no plan could be made.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// The chip's regulatory range is empty or leaves 2.4 GHz channels 1-14.
    BadRange,
    /// The target's channel is outside the chip's regulatory range.
    ChannelNotAllowed(u8),
}

/// The plan for a target channel (0: unknown) and the chip's regulatory range
/// (`first`, `count`; e.g. the MT7601U's EEPROM `reg_start`/`reg_num`). A plan
/// never adds a channel the chip's range doesn't allow.
pub fn plan(target_channel: u8, first: u8, count: u8) -> Result<ScanPlan, PlanError> {
    let last = first as u16 + count as u16;
    if first == 0 || count == 0 || last > 15 {
        return Err(PlanError::BadRange);
    }
    if target_channel == 0 {
        return Ok(ScanPlan::Survey { first, count });
    }
    if (target_channel as u16) < first as u16 || target_channel as u16 >= last {
        return Err(PlanError::ChannelNotAllowed(target_channel));
    }
    Ok(ScanPlan::Targeted(target_channel))
}

impl ScanPlan {
    /// The channels, in the order visited.
    pub fn channels(self) -> impl Iterator<Item = u8> {
        let (a, n) = match self {
            ScanPlan::Targeted(c) => (c, 1),
            ScanPlan::Survey { first, count } => (first, count),
        };
        (0..n).map(move |i| a + i)
    }
}

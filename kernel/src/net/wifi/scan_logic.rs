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
pub const CIPHER_TKIP: u8 = 2;
pub const CIPHER_CCMP: u8 = 4;
/// BIP-CMAC-128, the group management cipher (§9.4.2.24.2, Table 9-149).
pub const CIPHER_BIP_CMAC_128: u8 = 6;
pub const AKM_8021X: u8 = 1;
pub const AKM_PSK: u8 = 2;
pub const AKM_PSK_SHA256: u8 = 6;
pub const AKM_SAE: u8 = 8;
/// A PMKID is 16 bytes (§9.4.2.24.5).
pub const PMKID_LEN: usize = 16;
/// RSN Capabilities: management frame protection required / capable.
pub const RSN_CAP_MFPR: u16 = 1 << 6;
pub const RSN_CAP_MFPC: u16 = 1 << 7;

/// Why a frame was rejected.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// A beacon or probe response shorter than the header plus the fixed
    /// fields.
    TooShort,
    /// Not a beacon or a probe response (including an empty frame, which has
    /// no type at all). Decided from Frame Control alone, before any length
    /// check, so a short frame of another type is never counted as a
    /// malformed beacon (relay 936 item 2).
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

/// A cipher or AKM suite selector: an OUI and a type.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Suite {
    pub oui: [u8; 3],
    pub kind: u8,
}

impl Suite {
    /// The suite `kind` under the IEEE 802.11 OUI 00-0F-AC.
    pub const fn ieee(kind: u8) -> Suite {
        Suite { oui: RSN_OUI, kind }
    }

    pub fn is(&self, kind: u8) -> bool {
        self.oui == RSN_OUI && self.kind == kind
    }
}

/// A list of suites: the 00-0F-AC types 0..=15 as a bit mask (bit n is type n),
/// and a count of the suites under any other OUI or above type 15.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct SuiteSet {
    pub ieee: u16,
    pub other: u8,
}

impl SuiteSet {
    pub const fn only(kind: u8) -> SuiteSet {
        SuiteSet {
            ieee: 1 << kind,
            other: 0,
        }
    }

    pub const fn has(&self, kind: u8) -> bool {
        kind < 16 && self.ieee & (1 << kind) != 0
    }
}

/// A parsed RSN element (§9.4.2.24.1). Every field after the version may be
/// left out, but only from the end: a field is present only if every field
/// before it is. A field left out is `None` here, and the standard's default
/// for it is applied by the `effective_*` methods, never silently at parse
/// time. The defaults (also those OpenBSD's `ieee80211_parse_rsn_body`
/// applies, read for principle): group data cipher CCMP-128, pairwise list
/// {CCMP-128}, AKM list {802.1X}, capabilities 0, group management cipher
/// BIP-CMAC-128.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct Rsn {
    pub group: Option<Suite>,
    pub pairwise: Option<SuiteSet>,
    pub akm: Option<SuiteSet>,
    pub caps: Option<u16>,
    pub pmkid_count: Option<u16>,
    pub group_mgmt: Option<Suite>,
}

impl Rsn {
    pub fn effective_group(&self) -> Suite {
        self.group.unwrap_or(Suite::ieee(CIPHER_CCMP))
    }
    pub fn effective_pairwise(&self) -> SuiteSet {
        self.pairwise.unwrap_or(SuiteSet::only(CIPHER_CCMP))
    }
    pub fn effective_akm(&self) -> SuiteSet {
        self.akm.unwrap_or(SuiteSet::only(AKM_8021X))
    }
    pub fn effective_caps(&self) -> u16 {
        self.caps.unwrap_or(0)
    }
    pub fn effective_group_mgmt(&self) -> Suite {
        self.group_mgmt.unwrap_or(Suite::ieee(CIPHER_BIP_CMAC_128))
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
    // The type first: only a beacon or probe response can be malformed.
    let is_probe_resp = match frame.first() {
        Some(&FC0_BEACON) => false,
        Some(&FC0_PROBE_RESP) => true,
        _ => return Err(ParseError::NotBeacon),
    };
    if frame.len() < FIXED_LEN {
        return Err(ParseError::TooShort);
    }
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

/// Parse an RSN element body (§9.4.2.24.1). The layout is the version (2
/// bytes, must be 1), then the group data cipher (4), the pairwise count (2)
/// and list (4 each), the AKM count (2) and list (4 each), the capabilities
/// (2), the PMKID count (2) and list (16 each), and the group management
/// cipher (4).
///
/// The element may end after the version or after any whole field, and the
/// fields left out take their defaults ([`Rsn`]). It is rejected when it ends
/// inside a field (a cipher of 1-3 bytes, a count of 1 byte, a list shorter
/// than its count) or has bytes after the group management cipher.
pub fn parse_rsn(d: &[u8]) -> Result<Rsn, ParseError> {
    let mut r = Rsn::default();
    let Some(ver) = d.get(0..2) else {
        return Err(ParseError::BadRsn);
    };
    if u16::from_le_bytes([ver[0], ver[1]]) != 1 {
        return Err(ParseError::BadRsn);
    }
    let mut off = 2;
    // The next field, or the end. `None`: the element ended cleanly here.
    let take = |off: &mut usize, n: usize| -> Result<Option<&[u8]>, ParseError> {
        if *off == d.len() {
            return Ok(None);
        }
        let f = d.get(*off..*off + n).ok_or(ParseError::BadRsn)?;
        *off += n;
        Ok(Some(f))
    };
    let suite = |s: &[u8]| Suite {
        oui: [s[0], s[1], s[2]],
        kind: s[3],
    };
    let list = |off: &mut usize, item: usize| -> Result<Option<(u16, &[u8])>, ParseError> {
        let Some(c) = take(off, 2)? else {
            return Ok(None);
        };
        let count = u16::from_le_bytes([c[0], c[1]]);
        let n = (count as usize)
            .checked_mul(item)
            .ok_or(ParseError::BadRsn)?;
        let items = d.get(*off..*off + n).ok_or(ParseError::BadRsn)?;
        *off += n;
        Ok(Some((count, items)))
    };
    let set = |items: &[u8]| {
        let mut s = SuiteSet::default();
        for x in items.chunks_exact(4) {
            let x = suite(x);
            if x.oui == RSN_OUI && x.kind < 16 {
                s.ieee |= 1 << x.kind;
            } else {
                s.other = s.other.saturating_add(1);
            }
        }
        s
    };
    let Some(g) = take(&mut off, 4)? else {
        return Ok(r);
    };
    r.group = Some(suite(g));
    let Some((_, p)) = list(&mut off, 4)? else {
        return Ok(r);
    };
    r.pairwise = Some(set(p));
    let Some((_, a)) = list(&mut off, 4)? else {
        return Ok(r);
    };
    r.akm = Some(set(a));
    let Some(c) = take(&mut off, 2)? else {
        return Ok(r);
    };
    r.caps = Some(u16::from_le_bytes([c[0], c[1]]));
    let Some((n, _)) = list(&mut off, PMKID_LEN)? else {
        return Ok(r);
    };
    r.pmkid_count = Some(n);
    let Some(m) = take(&mut off, 4)? else {
        return Ok(r);
    };
    r.group_mgmt = Some(suite(m));
    if off != d.len() {
        return Err(ParseError::BadRsn);
    }
    Ok(r)
}

/// What a table insert did.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Insert {
    New,
    Updated,
    /// The table was full and this BSSID wasn't in it: dropped and counted.
    Full,
    /// The table was full and this network is wanted: the oldest unwanted
    /// entry was evicted for it, and counted.
    Evicted,
    /// The table was full of wanted networks and this one is wanted too: the
    /// wanted entry with the weakest signal, heard longest ago, was replaced,
    /// and counted.
    Replaced,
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
/// A new BSSID inserted into a full table (relay 886 item 5):
/// - if it is **wanted** (its SSID is the one set with
///   [`BssTable::set_wanted`], not hidden) and some entry is not, the
///   unwanted entry heard longest ago (lowest pass, then earliest in the
///   table) is removed, the new one appended, and the eviction counted in
///   [`BssTable::evicted`]. One pass over at most `N` entries;
/// - if it is wanted and every entry is wanted too, the wanted entry with
///   the weakest signal (no RSSI counts as weakest), heard longest ago, is
///   replaced, and the replacement counted in [`BssTable::replaced`] (relay
///   897). One pass over at most `N` entries;
/// - otherwise (an unwanted network) it is dropped and counted in
///   [`BssTable::dropped`].
///
/// So a flood of other networks can't keep the wanted one out, and forged
/// beacons carrying the wanted name can't freeze the table by arriving first.
/// **What this does not defend against:** it authenticates nobody. A forger
/// who keeps sending more, or louder, beacons with the wanted name can still
/// push the real access point out, and a forged entry may be tried first.
/// Only the handshake (the PSK or SAE exchange) proves an access point knows
/// the key; a forged one fails it, and the caller moves to the next candidate.
pub struct BssTable<const N: usize> {
    entries: [Option<Entry>; N],
    len: usize,
    dropped: u32,
    evicted: u32,
    replaced: u32,
    wanted: [u8; MAX_SSID],
    wanted_len: Option<u8>,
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
            evicted: 0,
            replaced: 0,
            wanted: [0; MAX_SSID],
            wanted_len: None,
        }
    }

    /// The SSID a full table keeps room for. An SSID longer than 32 bytes
    /// can't be a network's, so it clears the wanted SSID.
    pub fn set_wanted(&mut self, ssid: &[u8]) {
        if ssid.len() > MAX_SSID {
            self.wanted_len = None;
            return;
        }
        self.wanted[..ssid.len()].copy_from_slice(ssid);
        self.wanted_len = Some(ssid.len() as u8);
    }

    /// Whether `info` is a wanted network.
    pub fn is_wanted(&self, info: &BssInfo) -> bool {
        self.wanted_len
            .is_some_and(|n| !info.hidden && info.ssid() == &self.wanted[..n as usize])
    }

    /// Unwanted entries evicted for wanted ones.
    pub fn evicted(&self) -> u32 {
        self.evicted
    }

    /// Wanted entries replaced by newer wanted ones in a table full of them.
    pub fn replaced(&self) -> u32 {
        self.replaced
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
            let victim = if self.is_wanted(&info) {
                self.entries[..self.len]
                    .iter()
                    .enumerate()
                    .filter_map(|(i, e)| e.as_ref().map(|e| (i, e)))
                    .filter(|(_, e)| !self.is_wanted(&e.info))
                    .min_by_key(|&(i, e)| (e.last_pass, i))
                    .map(|(i, _)| i)
            } else {
                None
            };
            // Relay 897: a table full of wanted entries (forged beacons can
            // carry the wanted name) replaces the weakest, oldest of them, so
            // the first N forgeries can't freeze it.
            let (v, outcome) = match victim {
                Some(v) => (v, Insert::Evicted),
                None if self.is_wanted(&info) => {
                    let Some(v) = self.entries[..self.len]
                        .iter()
                        .enumerate()
                        .filter_map(|(i, e)| e.as_ref().map(|e| (i, e)))
                        .min_by_key(|&(i, e)| {
                            (e.info.rssi.map_or(i16::MIN, i16::from), e.last_pass, i)
                        })
                        .map(|(i, _)| i)
                    else {
                        self.dropped = self.dropped.saturating_add(1);
                        return Insert::Full;
                    };
                    (v, Insert::Replaced)
                }
                None => {
                    self.dropped = self.dropped.saturating_add(1);
                    return Insert::Full;
                }
            };
            self.entries.copy_within(v + 1..self.len, v);
            self.entries[self.len - 1] = Some(Entry {
                info,
                last_pass: pass,
            });
            if outcome == Insert::Evicted {
                self.evicted = self.evicted.saturating_add(1);
            } else {
                self.replaced = self.replaced.saturating_add(1);
            }
            return outcome;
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
    /// WPA2-PSK.
    Wpa2Psk,
    /// WPA3-SAE.
    Wpa3Sae,
}

/// What the handshake code in this build can complete. A network the
/// handshake can't finish is never called compatible (the PM's ruling, relay
/// 897): widening the scan policy comes with the handshake support, not before.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Handshake {
    /// WPA3-SAE can be completed: the caller sets this only when the
    /// `wpa3-sae` feature is built **and** its runtime switch
    /// (`net::wifi::sae_connect::sae_enabled`) is on. Both are off by default
    /// on `main`.
    pub sae: bool,
}

impl Handshake {
    /// What a default build completes: open and WPA2-PSK only.
    pub const DEFAULT: Handshake = Handshake { sae: false };
}

/// Whether a network can be joined with `want` by a handshake that can do
/// `hs`, from the RSN element with the standard's defaults applied ([`Rsn`]).
/// What each target accepts, and why:
/// - **Open:** no RSN element and the Privacy bit clear. Privacy without RSN
///   (WEP, WPA1) matches no target.
/// - **Both secured targets:** the group data cipher must be CCMP-128, and
///   the pairwise list must include CCMP-128: CCMP is the cipher we have
///   (`net/wpa/ccmp.rs`). **A TKIP group cipher is refused** (the PM's
///   ruling, 2026-12-13): a mixed-mode network sends its broadcast and
///   multicast under TKIP, which we neither implement nor accept. Pairwise
///   TKIP offered *beside* CCMP is fine; we use CCMP.
/// - **WPA2-PSK:** the AKM list includes PSK (type 2). PSK-SHA256 (type 6)
///   alone is refused: its key derivation uses HMAC-SHA256, and `net/wpa/kdf.rs`
///   has the SHA-1 derivation only. **MFP Required is refused** (relay 897):
///   the association request on `main` (`mlme_logic.rs`) advertises RSN
///   capabilities 0, so an access point that requires management frame
///   protection would reject us. MFP Capable without Required is accepted:
///   such an access point admits a station without it.
/// - **WPA3-SAE:** only when `hs.sae`; then the AKM list includes SAE (type
///   8), the capabilities have MFP Capable (WPA3 requires management frame
///   protection), and the group management cipher is BIP-CMAC-128, the one
///   `net/wpa/bip.rs` implements.
///
/// A WPA3 transition-mode network (PSK and SAE in one element) is compatible
/// with WPA2-PSK, and with WPA3-SAE where `hs.sae`; the association must use
/// the AKM asked for.
pub fn compatible(info: &BssInfo, want: Security, hs: Handshake) -> bool {
    let r = match (want, info.rsn) {
        (Security::Open, None) => return info.capability & CAP_PRIVACY == 0,
        (Security::Open, Some(_)) | (_, None) => return false,
        (_, Some(r)) => r,
    };
    let caps = r.effective_caps();
    let ciphers = r.effective_group().is(CIPHER_CCMP) && r.effective_pairwise().has(CIPHER_CCMP);
    let bip = r.effective_group_mgmt().is(CIPHER_BIP_CMAC_128);
    let akm = r.effective_akm();
    match want {
        Security::Open => false,
        Security::Wpa2Psk => ciphers && akm.has(AKM_PSK) && caps & RSN_CAP_MFPR == 0,
        Security::Wpa3Sae => {
            hs.sae && ciphers && akm.has(AKM_SAE) && caps & RSN_CAP_MFPC != 0 && bip
        }
    }
}

/// What to look for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Target<'a> {
    pub ssid: &'a [u8],
    pub security: Security,
    /// What this build's handshake can complete ([`Handshake`]).
    pub handshake: Handshake,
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
        if b.hidden || b.ssid() != t.ssid || !compatible(b, t.security, t.handshake) {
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

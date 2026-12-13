// SPDX-License-Identifier: MPL-2.0
//! Step 2's replay kill-switch (`Plans/NOTE-2026-12-13-wifi-scan-bss-layer.md`
//! §4a): run one frame sequence through the frozen old path (`old_path`) and
//! through `scan_logic`, compare what each records and which candidates each
//! picks, and put every difference into one of the deliberate classes D1-D6.
//! A difference no class explains is reported as unclassified, and the replay
//! fails on any.

use crate::old_path;
use crate::scan_logic::{
    BssInfo, BssTable, Handshake, Insert, Order, Security, Target, candidates, compatible,
    parse_bss,
};
use std::collections::BTreeMap;

/// One received frame and the channel the radio was tuned to.
#[derive(Clone, Debug)]
pub struct Step {
    pub frame: Vec<u8>,
    pub tuned: u8,
}

/// What a path recorded for one BSS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rec {
    pub bssid: [u8; 6],
    pub ssid: Vec<u8>,
    pub channel: u8,
}

/// What a path produced for one sequence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Out {
    pub recorded: Vec<Rec>,
    pub candidates: Vec<([u8; 6], u8)>,
}

/// The new path's counters (the line step 2 adds to the driver).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub malformed: u32,
    pub table_full: u32,
    pub evicted: u32,
    pub replaced: u32,
}

/// The deliberate classes (note §4a).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    /// A malformed frame: recorded by the old path, dropped and counted by the
    /// new one.
    D1Malformed,
    /// A network whose security the handshake can't complete: an old
    /// candidate, not a new one.
    D2Security,
    /// A later sighting updates the channel or SSID in place.
    D3Update,
    /// A hidden network revealed by a later frame.
    D4Revealed,
    /// The full-table policy (the old cap of 64 against evict/replace).
    D5Full,
    /// A hidden SSID never matches.
    D6Hidden,
}

pub const CLASSES: [Class; 6] = [
    Class::D1Malformed,
    Class::D2Security,
    Class::D3Update,
    Class::D4Revealed,
    Class::D5Full,
    Class::D6Hidden,
];

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub counts: BTreeMap<Class, u32>,
    /// Up to three example BSSIDs per class.
    pub examples: BTreeMap<Class, Vec<[u8; 6]>>,
    pub unclassified: Vec<String>,
}

impl Report {
    fn note(&mut self, c: Class, b: [u8; 6]) {
        *self.counts.entry(c).or_default() += 1;
        let ex = self.examples.entry(c).or_default();
        if ex.len() < 3 {
            ex.push(b);
        }
    }
    fn unexplained(&mut self, what: String) {
        self.unclassified.push(what);
    }
    pub fn count(&self, c: Class) -> u32 {
        self.counts.get(&c).copied().unwrap_or(0)
    }
}

/// The frozen old path over a sequence.
pub fn run_old(steps: &[Step], ssid: &[u8], stay_ch: u8) -> Out {
    let mut list = Vec::new();
    for s in steps {
        if let Some(b) = old_path::tag(&s.frame, s.tuned) {
            old_path::record_bss(&mut list, b);
        }
    }
    Out {
        recorded: list
            .iter()
            .map(|b| Rec {
                bssid: b.bssid,
                ssid: b.ssid[..b.ssid_len as usize].to_vec(),
                channel: b.channel,
            })
            .collect(),
        candidates: old_path::candidates(&list, ssid, stay_ch),
    }
}

/// The new path over a sequence: `parse_bss` → `BssTable<64>` with the target
/// wanted → `candidates(ByChannel)`, RSSI `None` (the MT7601U doesn't read
/// it), WPA2-PSK in a default build.
pub fn run_new(steps: &[Step], ssid: &[u8], stay_ch: u8) -> (Out, Counters, Vec<BssInfo>) {
    let mut t: BssTable<{ old_path::MAX_BSS }> = BssTable::new();
    t.set_wanted(ssid);
    let mut c = Counters::default();
    for (i, s) in steps.iter().enumerate() {
        match parse_bss(&s.frame, s.tuned, None) {
            Ok(info) => match t.insert(info, i as u32) {
                Insert::Full => c.table_full += 1,
                Insert::Evicted => c.evicted += 1,
                Insert::Replaced => c.replaced += 1,
                Insert::New | Insert::Updated => {}
            },
            // Not a beacon at all is not a malformed beacon: neither path
            // records it.
            Err(crate::scan_logic::ParseError::NotBeacon) => {}
            Err(_) => c.malformed += 1,
        }
    }
    let target = Target {
        ssid,
        security: Security::Wpa2Psk,
        handshake: Handshake::DEFAULT,
        channel: stay_ch,
    };
    let mut out = [([0u8; 6], 0u8); old_path::MAX_BSS];
    let n = candidates(&t, &target, Order::ByChannel, &mut out);
    let infos: Vec<BssInfo> = t.iter().map(|e| e.info).collect();
    (
        Out {
            recorded: infos
                .iter()
                .map(|b| Rec {
                    bssid: b.bssid,
                    ssid: b.ssid().to_vec(),
                    channel: b.channel,
                })
                .collect(),
            candidates: out[..n.min(out.len())].to_vec(),
        },
        c,
        infos,
    )
}

/// Compare and classify. `old`/`new` are the two paths' outputs for `steps`;
/// `infos` and `counters` come from `run_new`.
pub fn classify(
    steps: &[Step],
    old: &Out,
    new: &Out,
    infos: &[BssInfo],
    counters: &Counters,
) -> Report {
    let mut r = Report::default();
    // Every frame the old path takes but the new one rejects: D1.
    let mut old_sightings: BTreeMap<[u8; 6], Vec<usize>> = BTreeMap::new();
    let mut good_sightings: BTreeMap<[u8; 6], Vec<usize>> = BTreeMap::new();
    let mut malformed_frames = 0u32;
    // The counter the driver will log: every beacon-typed frame the new
    // parser rejects, whether or not the old path took it (a beacon under 24
    // bytes is rejected by both, but only the new path counts it).
    let new_rejects = steps
        .iter()
        .filter(|s| {
            matches!(
                parse_bss(&s.frame, s.tuned, None),
                Err(e) if e != crate::scan_logic::ParseError::NotBeacon
            )
        })
        .count() as u32;
    for (i, s) in steps.iter().enumerate() {
        let Some(b) = old_path::frame_bssid(&s.frame) else {
            continue;
        };
        old_sightings.entry(b.bssid).or_default().push(i);
        match parse_bss(&s.frame, s.tuned, None) {
            Ok(_) => good_sightings.entry(b.bssid).or_default().push(i),
            Err(_) => {
                malformed_frames += 1;
                r.note(Class::D1Malformed, b.bssid);
            }
        }
    }
    if new_rejects != counters.malformed {
        r.unexplained(format!(
            "malformed counter {} but the parser rejects {} frames",
            counters.malformed, new_rejects
        ));
    }
    let full_activity = counters.table_full + counters.evicted + counters.replaced > 0;
    let old_capped = old.recorded.len() == old_path::MAX_BSS;
    let info = |b: &[u8; 6]| infos.iter().find(|i| &i.bssid == b);
    let good = |b: &[u8; 6]| good_sightings.get(b).map_or(0, |v| v.len());
    let first_old_malformed = |b: &[u8; 6]| {
        let first = old_sightings.get(b).and_then(|v| v.first());
        first.is_some_and(|f| !good_sightings.get(b).is_some_and(|g| g.contains(f)))
    };
    let new_rec = |b: &[u8; 6]| new.recorded.iter().find(|x| &x.bssid == b);
    let old_rec = |b: &[u8; 6]| old.recorded.iter().find(|x| &x.bssid == b);

    // Recorded networks.
    for o in &old.recorded {
        match new_rec(&o.bssid) {
            None if good(&o.bssid) == 0 => r.note(Class::D1Malformed, o.bssid),
            None if full_activity => r.note(Class::D5Full, o.bssid),
            None => r.unexplained(format!("{:02x?} recorded by old only, no cause", o.bssid)),
            Some(n) => {
                if n.channel != o.channel {
                    if good(&o.bssid) > 1 {
                        r.note(Class::D3Update, o.bssid);
                    } else if first_old_malformed(&o.bssid) {
                        r.note(Class::D1Malformed, o.bssid);
                    } else {
                        r.unexplained(format!(
                            "{:02x?} channel {} (old) vs {} (new), one sighting",
                            o.bssid, o.channel, n.channel
                        ));
                    }
                }
                if n.ssid != o.ssid {
                    let old_hidden = o.ssid.iter().all(|&b| b == 0);
                    if old_hidden && good(&o.bssid) > 1 {
                        r.note(Class::D4Revealed, o.bssid);
                    } else if good(&o.bssid) > 1 {
                        r.note(Class::D3Update, o.bssid);
                    } else if first_old_malformed(&o.bssid) {
                        r.note(Class::D1Malformed, o.bssid);
                    } else {
                        r.unexplained(format!("{:02x?} SSID differs, one sighting", o.bssid));
                    }
                }
            }
        }
    }
    for n in &new.recorded {
        if old_rec(&n.bssid).is_none() {
            if old_capped {
                r.note(Class::D5Full, n.bssid);
            } else {
                r.unexplained(format!("{:02x?} recorded by new only, no cause", n.bssid));
            }
        }
    }
    // The order of the networks both recorded.
    let common_old: Vec<_> = old
        .recorded
        .iter()
        .filter(|o| new_rec(&o.bssid).is_some())
        .map(|o| o.bssid)
        .collect();
    let common_new: Vec<_> = new
        .recorded
        .iter()
        .filter(|n| old_rec(&n.bssid).is_some())
        .map(|n| n.bssid)
        .collect();
    if common_old != common_new {
        if counters.evicted + counters.replaced > 0 {
            r.note(Class::D5Full, common_new[0]);
        } else if malformed_frames > 0 {
            r.note(Class::D1Malformed, common_new[0]);
        } else {
            r.unexplained("recorded order differs, no cause".to_string());
        }
    }

    // Candidates.
    let in_new_c = |b: &[u8; 6]| new.candidates.iter().any(|(x, _)| x == b);
    let in_old_c = |b: &[u8; 6]| old.candidates.iter().any(|(x, _)| x == b);
    let changed = |b: &[u8; 6]| match (old_rec(b), new_rec(b)) {
        (Some(o), Some(n)) => o.channel != n.channel || o.ssid != n.ssid,
        _ => false,
    };
    for (b, _) in &old.candidates {
        if in_new_c(b) {
            continue;
        }
        match info(b) {
            None if good(b) == 0 => r.note(Class::D1Malformed, *b),
            None if full_activity => r.note(Class::D5Full, *b),
            None => r.unexplained(format!("{:02x?} an old candidate, gone, no cause", b)),
            Some(i) if !compatible(i, Security::Wpa2Psk, Handshake::DEFAULT) => {
                r.note(Class::D2Security, *b)
            }
            Some(i) if i.hidden => r.note(Class::D6Hidden, *b),
            Some(_) if changed(b) => r.note(Class::D3Update, *b),
            Some(_) => r.unexplained(format!("{:02x?} an old candidate, not new, no cause", b)),
        }
    }
    for (b, _) in &new.candidates {
        if in_old_c(b) {
            continue;
        }
        match old_rec(b) {
            None if old_capped => r.note(Class::D5Full, *b),
            None => r.unexplained(format!("{:02x?} a new candidate, unknown to old", b)),
            Some(o) if o.ssid.iter().all(|&x| x == 0) => r.note(Class::D4Revealed, *b),
            Some(_) if changed(b) => r.note(Class::D3Update, *b),
            Some(_) => r.unexplained(format!("{:02x?} a new candidate only, no cause", b)),
        }
    }
    let common_c_old: Vec<_> = old.candidates.iter().filter(|(b, _)| in_new_c(b)).collect();
    let common_c_new: Vec<_> = new.candidates.iter().filter(|(b, _)| in_old_c(b)).collect();
    let order_old: Vec<_> = common_c_old.iter().map(|(b, _)| *b).collect();
    let order_new: Vec<_> = common_c_new.iter().map(|(b, _)| *b).collect();
    if order_old != order_new {
        if order_new.iter().any(changed) {
            r.note(Class::D3Update, order_new[0]);
        } else if counters.evicted + counters.replaced > 0 {
            r.note(Class::D5Full, order_new[0]);
        } else if malformed_frames > 0 {
            r.note(Class::D1Malformed, order_new[0]);
        } else {
            r.unexplained("candidate order differs, no cause".to_string());
        }
    }
    r
}

/// Run both paths over `steps` and classify.
pub fn replay(steps: &[Step], ssid: &[u8], stay_ch: u8) -> (Report, Out, Out, Counters) {
    let old = run_old(steps, ssid, stay_ch);
    let (new, counters, infos) = run_new(steps, ssid, stay_ch);
    let report = classify(steps, &old, &new, &infos, &counters);
    (report, old, new, counters)
}

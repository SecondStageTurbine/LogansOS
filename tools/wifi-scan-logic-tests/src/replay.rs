// SPDX-License-Identifier: MPL-2.0
//! Step 2's replay kill-switch (`Plans/NOTE-2026-12-13-wifi-scan-bss-layer.md`
//! §4a): run one frame sequence through the frozen old path (`old_path`) and
//! through `scan_logic`, compare what each records and which candidates each
//! picks, and put every difference into one of the deliberate classes D1-D6.
//!
//! Each difference is tied to its own cause, found in the two paths' per-frame
//! traces: a network the new path lacks is D5 only if the new table turned
//! *that* network away or removed *it*; an order difference is D1 only if one
//! of *the two networks swapped* was first recorded by the old path from a
//! frame the new parser rejects. Activity elsewhere in the sequence explains
//! nothing. A difference with no cause of its own is unclassified, and the
//! replay fails on any (relay 914 item 2).
//!
//! Two results (relay 914 item 6):
//! - [`replay_counts`] gives a [`ClassCounts`]: class counts and the number of
//!   unclassified differences, nothing else. It is the only result a run over
//!   real captures may use. Its fields are integers, so it can't carry a
//!   BSSID, an SSID or text.
//! - The detailed report (example addresses and descriptions) is
//!   crate-private, for the invented corpus in `corpus.rs` only.

use crate::old_path;
use crate::scan_logic::{
    BssInfo, BssTable, Handshake, Insert, Order, ParseError, Security, Target, candidates,
    compatible, parse_bss,
};
use std::collections::{BTreeMap, BTreeSet};

type Addr = [u8; 6];

/// One received frame and the channel the radio was tuned to.
#[derive(Clone, Debug)]
pub struct Step {
    pub frame: Vec<u8>,
    pub tuned: u8,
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

/// The only result a replay of real captures may report: how many
/// differences fell in each class, and how many in none. Integers only; it
/// holds no address, name, frame byte or text (note §4a rule 4).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassCounts {
    counts: [u32; 6],
    unclassified: u32,
}

// Seven `u32`s and nothing else: a field that could hold an address or a name
// would change the size.
const _: () = assert!(core::mem::size_of::<ClassCounts>() == 7 * 4);

impl ClassCounts {
    pub fn get(&self, c: Class) -> u32 {
        self.counts[c as usize]
    }
    pub fn unclassified(&self) -> u32 {
        self.unclassified
    }
    /// The replay passes when every difference is classified.
    pub fn pass(&self) -> bool {
        self.unclassified == 0
    }
}

/// Replay `steps` for the target `ssid` (parked on `stay_ch`, 0 for a survey)
/// and return the counts only. The entry point for real captures.
pub fn replay_counts(steps: &[Step], ssid: &[u8], stay_ch: u8) -> ClassCounts {
    replay(steps, ssid, stay_ch).0.counts()
}

// --- The detailed form: the invented corpus only ----------------------------

/// What a path recorded for one BSS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rec {
    pub bssid: Addr,
    pub ssid: Vec<u8>,
    pub channel: u8,
}

/// What a path produced for one sequence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Out {
    pub recorded: Vec<Rec>,
    pub candidates: Vec<(Addr, u8)>,
}

/// The new path's counters (the line step 2 adds to the driver).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counters {
    pub malformed: u32,
    pub table_full: u32,
    pub evicted: u32,
    pub replaced: u32,
}

/// The old path's run: its output, and the networks its cap of 64 turned away
/// (never recorded, seen while the list was full).
#[derive(Clone, Debug, Default)]
pub(crate) struct OldRun {
    pub out: Out,
    pub capped: BTreeSet<Addr>,
}

/// The new path's run: its output and counters, the table's final entries,
/// and per network what the full-table policy did to it.
#[derive(Clone, Debug, Default)]
pub(crate) struct NewRun {
    pub out: Out,
    pub counters: Counters,
    pub infos: Vec<BssInfo>,
    /// Each final entry's age: the index of the step that last updated it.
    /// The driver uses the same per-frame index (every frame, rejected ones
    /// included), so eviction picks the same victim (relay 936 item 3).
    pub ages: Vec<(Addr, u32)>,
    /// Networks an insert was refused for (`Insert::Full`).
    pub turned_away: BTreeSet<Addr>,
    /// Networks removed from the table to make room (evicted or replaced).
    pub removed: BTreeSet<Addr>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Report {
    pub counts: BTreeMap<Class, u32>,
    /// Up to three example BSSIDs per class (invented corpus only).
    pub examples: BTreeMap<Class, Vec<Addr>>,
    pub unclassified: Vec<String>,
}

impl Report {
    fn note(&mut self, c: Class, b: Addr) {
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
    /// Drop everything but the numbers.
    pub fn counts(&self) -> ClassCounts {
        let mut c = ClassCounts::default();
        for k in CLASSES {
            c.counts[k as usize] = self.count(k);
        }
        c.unclassified = u32::try_from(self.unclassified.len()).unwrap_or(u32::MAX);
        c
    }
}

/// The frozen old path over a sequence.
pub(crate) fn run_old(steps: &[Step], ssid: &[u8], stay_ch: u8) -> OldRun {
    let mut list: Vec<old_path::Bss> = Vec::new();
    let mut capped = BTreeSet::new();
    for s in steps {
        if let Some(b) = old_path::tag(&s.frame, s.tuned) {
            let known = list.iter().any(|x| x.bssid == b.bssid);
            if !old_path::record_bss(&mut list, b) && !known {
                capped.insert(b.bssid);
            }
        }
    }
    OldRun {
        out: Out {
            recorded: list
                .iter()
                .map(|b| Rec {
                    bssid: b.bssid,
                    ssid: b.ssid[..b.ssid_len as usize].to_vec(),
                    channel: b.channel,
                })
                .collect(),
            candidates: old_path::candidates(&list, ssid, stay_ch),
        },
        capped,
    }
}

/// The new path over a sequence: `parse_bss` → `BssTable<64>` with the target
/// wanted → `candidates(ByChannel)`, RSSI `None` (the MT7601U doesn't read
/// it), WPA2-PSK in a default build.
pub(crate) fn run_new(steps: &[Step], ssid: &[u8], stay_ch: u8) -> NewRun {
    let mut t: BssTable<{ old_path::MAX_BSS }> = BssTable::new();
    t.set_wanted(ssid);
    let mut r = NewRun::default();
    for (i, s) in steps.iter().enumerate() {
        match parse_bss(&s.frame, s.tuned, None) {
            Ok(info) => {
                let before: BTreeSet<Addr> = t.iter().map(|e| e.info.bssid).collect();
                match t.insert(info, i as u32) {
                    Insert::Full => {
                        r.counters.table_full += 1;
                        r.turned_away.insert(info.bssid);
                    }
                    outcome @ (Insert::Evicted | Insert::Replaced) => {
                        if outcome == Insert::Evicted {
                            r.counters.evicted += 1;
                        } else {
                            r.counters.replaced += 1;
                        }
                        let after: BTreeSet<Addr> = t.iter().map(|e| e.info.bssid).collect();
                        r.removed.extend(before.difference(&after));
                    }
                    Insert::New | Insert::Updated => {}
                }
            }
            // Not a beacon at all is not a malformed beacon: neither path
            // records it.
            Err(ParseError::NotBeacon) => {}
            Err(_) => r.counters.malformed += 1,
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
    r.infos = t.iter().map(|e| e.info).collect();
    r.ages = t.iter().map(|e| (e.info.bssid, e.last_pass)).collect();
    r.out = Out {
        recorded: r
            .infos
            .iter()
            .map(|b| Rec {
                bssid: b.bssid,
                ssid: b.ssid().to_vec(),
                channel: b.channel,
            })
            .collect(),
        candidates: out[..n.min(out.len())].to_vec(),
    };
    r
}

/// The pairs whose relative order differs between `a` and `b` (two orders of
/// the same set of addresses), as they stand in `a`.
fn inverted(a: &[Addr], b: &[Addr]) -> Vec<(Addr, Addr)> {
    let pos: BTreeMap<Addr, usize> = b.iter().enumerate().map(|(i, x)| (*x, i)).collect();
    let mut v = Vec::new();
    for i in 0..a.len() {
        for j in i + 1..a.len() {
            if pos[&a[i]] > pos[&a[j]] {
                v.push((a[i], a[j]));
            }
        }
    }
    v
}

/// Compare and classify. `new` is the new path's output (the tamper tests
/// replace it); `trace` is the new path's real run, whose per-network events
/// are the only causes the classifier accepts.
pub(crate) fn classify(steps: &[Step], old: &OldRun, new: &Out, trace: &NewRun) -> Report {
    let mut r = Report::default();
    let (o, n) = (&old.out, new);

    // Per network: the frames the old path took, and which of them the new
    // parser also accepts.
    let mut old_sightings: BTreeMap<Addr, Vec<usize>> = BTreeMap::new();
    let mut good_sightings: BTreeMap<Addr, Vec<usize>> = BTreeMap::new();
    for (i, s) in steps.iter().enumerate() {
        let Some(b) = old_path::frame_bssid(&s.frame) else {
            continue;
        };
        old_sightings.entry(b.bssid).or_default().push(i);
        match parse_bss(&s.frame, s.tuned, None) {
            Ok(_) => good_sightings.entry(b.bssid).or_default().push(i),
            // D1 for the frame itself.
            Err(_) => r.note(Class::D1Malformed, b.bssid),
        }
    }
    // The counter the driver will log: every beacon-typed frame the new
    // parser rejects (a beacon under 24 bytes is rejected by both paths, but
    // only the new one counts it).
    let new_rejects = steps
        .iter()
        .filter(
            |s| matches!(parse_bss(&s.frame, s.tuned, None), Err(e) if e != ParseError::NotBeacon),
        )
        .count() as u32;
    if new_rejects != trace.counters.malformed {
        r.unexplained(format!(
            "malformed counter {} but the parser rejects {} frames",
            trace.counters.malformed, new_rejects
        ));
    }

    let good = |b: &Addr| good_sightings.get(b).map_or(0, |v| v.len());
    // The old path recorded `b` from a frame the new parser rejects: its
    // channel, SSID and list position came from that frame.
    let first_old_malformed = |b: &Addr| {
        let first = old_sightings.get(b).and_then(|v| v.first());
        first.is_some_and(|f| !good_sightings.get(b).is_some_and(|g| g.contains(f)))
    };
    // The new table turned `b` away or removed it: the only D5 cause for a
    // network the new path lacks.
    let new_full_lost = |b: &Addr| trace.turned_away.contains(b) || trace.removed.contains(b);
    let new_rec = |b: &Addr| n.recorded.iter().find(|x| &x.bssid == b);
    let old_rec = |b: &Addr| o.recorded.iter().find(|x| &x.bssid == b);
    let info = |b: &Addr| trace.infos.iter().find(|i| &i.bssid == b);
    // Why `b`'s channel or SSID differs between the paths: a later sighting
    // (D3) or an old record taken from a rejected frame (D1); `None` if
    // neither applies to `b` itself.
    let change_cause = |b: &Addr| -> Option<Class> {
        if good(b) > 1 {
            Some(Class::D3Update)
        } else if first_old_malformed(b) {
            Some(Class::D1Malformed)
        } else {
            None
        }
    };
    let changed = |b: &Addr| {
        old_rec(b)
            .zip(new_rec(b))
            .is_some_and(|(x, y)| x.channel != y.channel || x.ssid != y.ssid)
    };

    // Recorded networks.
    for x in &o.recorded {
        let b = x.bssid;
        match new_rec(&b) {
            None if good(&b) == 0 => r.note(Class::D1Malformed, b),
            None if new_full_lost(&b) => r.note(Class::D5Full, b),
            None => r.unexplained(format!(
                "{b:02x?} recorded by old only, no cause of its own"
            )),
            Some(y) => {
                if y.channel != x.channel {
                    match change_cause(&b) {
                        Some(c) => r.note(c, b),
                        None => r.unexplained(format!(
                            "{b:02x?} channel {} (old) vs {} (new), no cause of its own",
                            x.channel, y.channel
                        )),
                    }
                }
                if y.ssid != x.ssid {
                    let old_hidden = x.ssid.iter().all(|&c| c == 0);
                    if old_hidden && good(&b) > 1 {
                        r.note(Class::D4Revealed, b);
                    } else {
                        match change_cause(&b) {
                            Some(c) => r.note(c, b),
                            None => {
                                r.unexplained(format!("{b:02x?} SSID differs, no cause of its own"))
                            }
                        }
                    }
                }
            }
        }
    }
    for y in &n.recorded {
        if old_rec(&y.bssid).is_none() {
            if old.capped.contains(&y.bssid) {
                r.note(Class::D5Full, y.bssid);
            } else {
                r.unexplained(format!(
                    "{:02x?} recorded by new only, not turned away by the old cap",
                    y.bssid
                ));
            }
        }
    }

    // The order of the networks both recorded. Eviction keeps the survivors'
    // order and appends, as the old path does, so only a network whose old
    // position came from a frame the new parser rejects can move.
    let common_old: Vec<Addr> = o
        .recorded
        .iter()
        .map(|x| x.bssid)
        .filter(|b| new_rec(b).is_some())
        .collect();
    let common_new: Vec<Addr> = n
        .recorded
        .iter()
        .map(|y| y.bssid)
        .filter(|b| old_rec(b).is_some())
        .collect();
    let mut moved = BTreeSet::new();
    for (a, b) in inverted(&common_old, &common_new) {
        match [a, b].into_iter().find(|x| first_old_malformed(x)) {
            Some(x) => {
                if moved.insert(x) {
                    r.note(Class::D1Malformed, x);
                }
            }
            None => r.unexplained(format!(
                "{a:02x?} and {b:02x?} recorded in a different order, no cause of their own"
            )),
        }
    }

    // Candidates.
    let in_new_c = |b: &Addr| n.candidates.iter().any(|(x, _)| x == b);
    let in_old_c = |b: &Addr| o.candidates.iter().any(|(x, _)| x == b);
    for (b, _) in &o.candidates {
        if in_new_c(b) {
            continue;
        }
        match (new_rec(b), info(b)) {
            (None, _) if good(b) == 0 => r.note(Class::D1Malformed, *b),
            (None, _) if new_full_lost(b) => r.note(Class::D5Full, *b),
            (Some(_), Some(i)) if !compatible(i, Security::Wpa2Psk, Handshake::DEFAULT) => {
                r.note(Class::D2Security, *b)
            }
            (Some(_), Some(i)) if i.hidden => r.note(Class::D6Hidden, *b),
            (Some(_), Some(_)) if changed(b) && change_cause(b).is_some() => {
                r.note(change_cause(b).expect("checked"), *b)
            }
            _ => r.unexplained(format!(
                "{b:02x?} an old candidate, not a new one, no cause of its own"
            )),
        }
    }
    for (b, _) in &n.candidates {
        if in_old_c(b) {
            continue;
        }
        match old_rec(b) {
            None if old.capped.contains(b) => r.note(Class::D5Full, *b),
            Some(x) if x.ssid.iter().all(|&c| c == 0) && good(b) > 1 => {
                r.note(Class::D4Revealed, *b)
            }
            Some(_) if changed(b) && change_cause(b).is_some() => {
                r.note(change_cause(b).expect("checked"), *b)
            }
            _ => r.unexplained(format!(
                "{b:02x?} a new candidate only, no cause of its own"
            )),
        }
    }
    // Candidate order: by channel, ties by table position. A swapped pair
    // needs one of its own two networks to have a changed channel or a moved
    // table position.
    let order_old: Vec<Addr> = o
        .candidates
        .iter()
        .map(|(b, _)| *b)
        .filter(|b| in_new_c(b))
        .collect();
    let order_new: Vec<Addr> = n
        .candidates
        .iter()
        .map(|(b, _)| *b)
        .filter(|b| in_old_c(b))
        .collect();
    let mut reordered = BTreeSet::new();
    for (a, b) in inverted(&order_old, &order_new) {
        let cause = [a, b].into_iter().find_map(|x| {
            let channel_moved = old_rec(&x)
                .zip(new_rec(&x))
                .is_some_and(|(p, q)| p.channel != q.channel);
            if channel_moved {
                change_cause(&x).map(|c| (x, c))
            } else if first_old_malformed(&x) {
                Some((x, Class::D1Malformed))
            } else {
                None
            }
        });
        match cause {
            Some((x, c)) => {
                if reordered.insert(x) {
                    r.note(c, x);
                }
            }
            None => r.unexplained(format!(
                "{a:02x?} and {b:02x?} candidates in a different order, no cause of their own"
            )),
        }
    }
    r
}

/// Run both paths over `steps` and classify (the detailed form).
pub(crate) fn replay(steps: &[Step], ssid: &[u8], stay_ch: u8) -> (Report, Out, Out, Counters) {
    let old = run_old(steps, ssid, stay_ch);
    let new = run_new(steps, ssid, stay_ch);
    let report = classify(steps, &old, &new.out, &new);
    (report, old.out, new.out, new.counters)
}

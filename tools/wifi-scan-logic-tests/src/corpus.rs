// SPDX-License-Identifier: MPL-2.0
//! The replay's synthetic corpus (note §4a): beacons and probe responses
//! assembled from the IEEE 802.11-2020 layouts (§9.3.3.2, §9.3.3.10, the
//! elements in §9.4.2), with invented addresses and names. Nothing here was
//! captured from the air. Real-air captures are never committed (note §4a);
//! they live under `wifi-captures/`, which git ignores.

use crate::replay::Step;

/// The security an assembled beacon advertises.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Sec {
    /// No RSN element, Privacy clear.
    Open,
    /// RSN: group CCMP, pairwise CCMP, AKM PSK, caps 0.
    Wpa2,
    /// RSN: group TKIP, pairwise CCMP, AKM PSK (mixed mode).
    TkipGroup,
    /// RSN: as `Wpa2`, caps MFPC|MFPR.
    Wpa2Mfpr,
    /// RSN: AKM SAE only, caps MFPC.
    Wpa3Only,
    /// RSN: AKM PSK and SAE, caps MFPC.
    Transition,
}

/// One assembled frame's fields.
#[derive(Clone, Debug)]
pub struct B {
    /// The BSSID is 02:5c:00:00:hi:lo.
    pub id: u16,
    pub ssid: Vec<u8>,
    pub ds: Option<u8>,
    pub ht_primary: Option<u8>,
    pub sec: Sec,
    pub probe: bool,
}

impl B {
    pub fn new(id: u16, ssid: &[u8], ds: Option<u8>, sec: Sec) -> B {
        B {
            id,
            ssid: ssid.to_vec(),
            ds,
            ht_primary: None,
            sec,
            probe: false,
        }
    }
}

pub fn bssid(id: u16) -> [u8; 6] {
    [0x02, 0x5c, 0, 0, (id >> 8) as u8, id as u8]
}

fn rsn(sec: Sec) -> Option<Vec<u8>> {
    let suite = |t: u8| [0x00, 0x0f, 0xac, t];
    let (group, akms, caps): (u8, &[u8], u16) = match sec {
        Sec::Open => return None,
        Sec::Wpa2 => (4, &[2], 0),
        Sec::TkipGroup => (2, &[2], 0),
        Sec::Wpa2Mfpr => (4, &[2], 0x00c0),
        Sec::Wpa3Only => (4, &[8], 0x0080),
        Sec::Transition => (4, &[2, 8], 0x0080),
    };
    let mut e = vec![1, 0];
    e.extend_from_slice(&suite(group));
    e.extend_from_slice(&[1, 0]);
    e.extend_from_slice(&suite(4));
    e.extend_from_slice(&[akms.len() as u8, 0]);
    for &a in akms {
        e.extend_from_slice(&suite(a));
    }
    e.extend_from_slice(&caps.to_le_bytes());
    Some(e)
}

/// Assemble a beacon (or probe response) from `b`.
pub fn frame(b: &B) -> Vec<u8> {
    let bs = bssid(b.id);
    let mut f = vec![if b.probe { 0x50 } else { 0x80 }, 0x00, 0x00, 0x00];
    f.extend_from_slice(&[0xff; 6]); // addr1
    f.extend_from_slice(&bs); // addr2
    f.extend_from_slice(&bs); // addr3: BSSID
    f.extend_from_slice(&[0x00, 0x00]); // sequence
    f.extend_from_slice(&[0; 8]); // timestamp
    f.extend_from_slice(&100u16.to_le_bytes()); // beacon interval
    let privacy = if b.sec == Sec::Open { 0 } else { 0x0010 };
    f.extend_from_slice(&(0x0001u16 | privacy).to_le_bytes()); // capability
    f.push(0);
    f.push(b.ssid.len() as u8);
    f.extend_from_slice(&b.ssid);
    f.extend_from_slice(&[0x01, 0x01, 0x82]); // one supported rate
    if let Some(ch) = b.ds {
        f.extend_from_slice(&[0x03, 0x01, ch]);
    }
    if let Some(e) = rsn(b.sec) {
        f.push(0x30);
        f.push(e.len() as u8);
        f.extend_from_slice(&e);
    }
    if let Some(p) = b.ht_primary {
        f.extend_from_slice(&[0x3d, 22, p]);
        f.extend_from_slice(&[0; 21]);
    }
    f
}

fn step(b: &B, tuned: u8) -> Step {
    Step {
        frame: frame(b),
        tuned,
    }
}

/// One replay case: the frames, the target SSID, the parked channel (0: a
/// survey), and the class counts it must produce (zero for every class not
/// listed).
pub struct Case {
    pub name: &'static str,
    pub steps: Vec<Step>,
    pub ssid: &'static [u8],
    pub stay: u8,
    pub expect: &'static [(crate::replay::Class, u32)],
}

/// The sequences from the MT7601U lane, each with what it must produce.
pub fn cases() -> Vec<Case> {
    use crate::replay::Class::*;
    let home = |id: u16, ch: u8| B::new(id, b"home", Some(ch), Sec::Wpa2);
    let mut reveal = home(1, 6);
    reveal.probe = true;
    let mut flood: Vec<Step> = (0..70u16)
        .map(|i| step(&B::new(100 + i, b"spam", Some(1), Sec::Wpa2), 1))
        .collect();
    flood.push(step(&home(1, 6), 6));
    let mut cut = frame(&B::new(2, b"home", None, Sec::Open));
    cut.extend_from_slice(&[3, 2, 6]);
    vec![
        // A mesh: one SSID on channels 6 (the loud steering node, heard first),
        // 11 and 1. Same output.
        Case {
            name: "mesh",
            steps: vec![
                step(&home(1, 6), 6),
                step(&home(2, 11), 11),
                step(&home(3, 1), 1),
            ],
            ssid: b"home",
            stay: 0,
            expect: &[],
        },
        // Parked on channel 11: only the node there. Same output.
        Case {
            name: "targeted",
            steps: vec![
                step(&home(1, 6), 11),
                step(&home(2, 11), 11),
                step(&home(3, 1), 11),
            ],
            ssid: b"home",
            stay: 11,
            expect: &[],
        },
        // Heard while tuned to 3, its DS says 6. Same output (both read the DS).
        Case {
            name: "overlap",
            steps: vec![step(&home(1, 6), 3)],
            ssid: b"home",
            stay: 0,
            expect: &[],
        },
        // A beacon without DS or HT heard while tuned to 1, then one with DS 6:
        // the old path keeps 1, the new updates to 6 (D3, in the recorded list).
        Case {
            name: "later_update",
            steps: vec![
                step(&B::new(1, b"home", None, Sec::Wpa2), 1),
                step(&home(1, 6), 6),
            ],
            ssid: b"home",
            stay: 0,
            expect: &[(D3Update, 1)],
        },
        // Hidden, then revealed by a probe response: D4, recorded and candidate.
        Case {
            name: "hidden_revealed",
            steps: vec![
                step(&B::new(1, b"", Some(6), Sec::Wpa2), 6),
                step(&reveal, 6),
            ],
            ssid: b"home",
            stay: 0,
            expect: &[(D4Revealed, 2)],
        },
        // Seventy other networks, then the wanted one: the old cap drops it, the
        // new table evicts for it (D5: the old-only recorded network, the
        // new-only recorded one, and the new-only candidate).
        Case {
            name: "flood",
            steps: flood,
            ssid: b"home",
            stay: 0,
            expect: &[(D5Full, 3)],
        },
        // Security the handshake can't complete: TKIP group, MFP Required,
        // WPA3-only. Each is an old candidate only (D2). The good one and the
        // transition-mode one stay candidates.
        Case {
            name: "security_mix",
            steps: vec![
                step(&B::new(1, b"home", Some(1), Sec::TkipGroup), 1),
                step(&B::new(2, b"home", Some(6), Sec::Wpa2Mfpr), 6),
                step(&B::new(3, b"home", Some(11), Sec::Wpa3Only), 11),
                step(&B::new(4, b"home", Some(6), Sec::Wpa2), 6),
                step(&B::new(5, b"home", Some(11), Sec::Transition), 11),
            ],
            ssid: b"home",
            stay: 0,
            expect: &[(D2Security, 3)],
        },
        // The reviewer's example: a good SSID, then a DS Parameter Set cut to
        // [3, 2, 6]. The old path records it on the tuned channel; the new drops
        // the frame (D1 for the frame, for the network, and for the candidate).
        Case {
            name: "malformed_ds",
            steps: vec![
                step(&home(1, 1), 1),
                Step {
                    frame: cut,
                    tuned: 6,
                },
            ],
            ssid: b"home",
            stay: 0,
            expect: &[(D1Malformed, 3)],
        },
        // A hidden network whose zero-filled SSID is as long as a zero-filled
        // target: the old path compares bytes and matches it; the new one
        // never matches a hidden network (D6).
        Case {
            name: "zero_target",
            steps: vec![step(&B::new(1, &[0; 4], Some(6), Sec::Wpa2), 6)],
            ssid: &[0; 4],
            stay: 0,
            expect: &[(D6Hidden, 1)],
        },
        // An open network with the wanted name, next to the real WPA2 one. The
        // driver is set up for WPA2-PSK: the old path would also pick the open
        // one (and fail its handshake there); the new one doesn't (D2).
        Case {
            name: "open_twin",
            steps: vec![
                step(&B::new(1, b"home", Some(1), Sec::Open), 1),
                step(&home(2, 6), 6),
            ],
            ssid: b"home",
            stay: 0,
            expect: &[(D2Security, 1)],
        },
    ]
}

/// Every frame the corpus can assemble, for the mutation sweep: one of each
/// security kind, with and without HT, as beacon and probe response.
pub fn sweep_frames() -> Vec<Vec<u8>> {
    let mut v = Vec::new();
    for sec in [
        Sec::Open,
        Sec::Wpa2,
        Sec::TkipGroup,
        Sec::Wpa2Mfpr,
        Sec::Wpa3Only,
        Sec::Transition,
    ] {
        for (ht, probe) in [(None, false), (Some(6), true)] {
            let mut b = B::new(1, b"home", Some(6), sec);
            b.ht_primary = ht;
            b.probe = probe;
            v.push(frame(&b));
        }
    }
    v
}

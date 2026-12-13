// SPDX-License-Identifier: MPL-2.0
//! Step 2's replay over the synthetic corpus (note §4a): every designed
//! sequence gives exactly its expected classes, the mutation sweep and prefix
//! cuts give no unclassified difference, and a tampered new output is caught.

use crate::corpus::{B, Sec, cases, frame, sweep_frames};
use crate::frames;
use crate::replay::{
    CLASSES, Class, ClassCounts, Step, classify, replay, replay_counts, run_new, run_old,
};

/// The `rx_logic` beacon fixture from `tools/ai-ops-tests/src/lib.rs`
/// (`mt7601u_w1_rx_beacon_oracle`), byte for byte: SSID "Test" and an empty
/// Supported Rates element.
const RX_LOGIC_W1_BEACON: [u8; 44] = [
    0x80, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55,
    0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0x64, 0x00, 0x01, 0x00,
    0x00, 0x04, b'T', b'e', b's', b't', 0x01, 0x00,
];

/// That fixture's empty Supported Rates element is malformed (§9.4.2.3: one
/// to eight rates), so the new path drops what the old one recorded: D1 for
/// the frame, the network and the candidate.
#[test]
fn the_rx_logic_fixture_is_d1() {
    let steps = [Step {
        frame: RX_LOGIC_W1_BEACON.to_vec(),
        tuned: 1,
    }];
    let (r, _, _, c) = replay(&steps, b"Test", 0);
    assert!(r.unclassified.is_empty(), "{:?}", r.unclassified);
    assert_eq!(r.count(Class::D1Malformed), 3);
    assert_eq!(c.malformed, 1);
}

/// Returns the replay's total class count, so a sweep can show it saw
/// differences and not only identical outputs.
fn assert_clean(name: &str, steps: &[Step], ssid: &[u8], stay: u8) -> u32 {
    let (r, old, new, c) = replay(steps, ssid, stay);
    assert!(
        r.unclassified.is_empty(),
        "{name}: unclassified {:?}\nold {:?}\nnew {:?}\ncounters {:?}",
        r.unclassified,
        old,
        new,
        c
    );
    r.counts.values().sum()
}

#[test]
fn designed_sequences_give_their_classes() {
    for case in cases() {
        let (r, old, new, c) = replay(&case.steps, case.ssid, case.stay);
        assert!(
            r.unclassified.is_empty(),
            "{}: unclassified {:?}",
            case.name,
            r.unclassified
        );
        for class in CLASSES {
            let want = case
                .expect
                .iter()
                .find(|(k, _)| *k == class)
                .map_or(0, |(_, n)| *n);
            assert_eq!(
                r.count(class),
                want,
                "{}: {:?}\nold {:?}\nnew {:?}\ncounters {:?}",
                case.name,
                class,
                old,
                new,
                c
            );
        }
        if case.expect.is_empty() {
            assert_eq!(old, new, "{}: same output expected", case.name);
        }
    }
}

#[test]
fn flood_counts_on_the_new_path() {
    let case = cases().into_iter().find(|c| c.name == "flood").unwrap();
    let c = run_new(&case.steps, case.ssid, case.stay).counters;
    assert_eq!(
        (c.table_full, c.evicted, c.replaced, c.malformed),
        (6, 1, 0, 0)
    );
}

#[test]
fn malformed_counter_matches() {
    let case = cases()
        .into_iter()
        .find(|c| c.name == "malformed_ds")
        .unwrap();
    let c = run_new(&case.steps, case.ssid, case.stay).counters;
    assert_eq!(c.malformed, 1);
}

/// Every hand-laid fixture and every assembled frame, each byte set to every
/// value, alone and after a good sighting of the target: never an
/// unclassified difference.
#[test]
fn mutation_sweep_is_classified() {
    let mut bases: Vec<Vec<u8>> = sweep_frames();
    bases.push(RX_LOGIC_W1_BEACON.to_vec());
    for f in [
        frames::BEACON_WPA2_CH6,
        frames::PROBE_RESP_TRANSITION_HT_CH11,
        frames::BEACON_OPEN_HIDDEN_CH1,
        frames::BEACON_PREFIX_PRIVACY,
    ] {
        bases.push(f.to_vec());
    }
    let good = frame(&B::new(0x7fff, b"home", Some(1), Sec::Wpa2));
    let (mut same, mut differ) = (0u32, 0u32);
    for base in &bases {
        for i in 0..base.len() {
            for v in 0..=255u8 {
                let mut m = base.clone();
                if m[i] == v {
                    continue;
                }
                m[i] = v;
                let one = [Step {
                    frame: m.clone(),
                    tuned: 3,
                }];
                match assert_clean(&format!("byte {i}={v:#x}"), &one, b"home", 0) {
                    0 => same += 1,
                    _ => differ += 1,
                }
                let two = [
                    Step {
                        frame: good.clone(),
                        tuned: 1,
                    },
                    Step { frame: m, tuned: 3 },
                ];
                assert_clean(&format!("after good, byte {i}={v:#x}"), &two, b"home", 0);
            }
        }
    }
    // Both outcomes occur: mutations the two paths agree on, and ones that
    // differ in a deliberate class.
    assert!(same > 1000 && differ > 1000, "same {same}, differ {differ}");
}

/// Every prefix of every base frame (the cuts a short USB read makes).
#[test]
fn prefix_cuts_are_classified() {
    let mut bases: Vec<Vec<u8>> = sweep_frames();
    bases.push(RX_LOGIC_W1_BEACON.to_vec());
    bases.push(frames::BEACON_WPA2_CH6.to_vec());
    bases.push(frames::BEACON_OPEN_HIDDEN_CH1.to_vec());
    bases.push(frames::BEACON_PREFIX_PRIVACY.to_vec());
    bases.push(frames::PROBE_RESP_TRANSITION_HT_CH11.to_vec());
    for base in &bases {
        for n in 0..=base.len() {
            let one = [Step {
                frame: base[..n].to_vec(),
                tuned: 6,
            }];
            let _ = assert_clean(&format!("cut {n}"), &one, b"home", 0);
        }
    }
}

/// The classifier must catch a new path that differs for no deliberate
/// reason: a swapped candidate order, a moved single-sighting channel, a lost
/// network, a wrong counter.
#[test]
fn tampered_output_is_unclassified() {
    let all = cases();
    let mesh = all.iter().find(|c| c.name == "mesh").unwrap();
    let old = run_old(&mesh.steps, mesh.ssid, mesh.stay);
    let trace = run_new(&mesh.steps, mesh.ssid, mesh.stay);
    let new = &trace.out;
    let unclassified = |out| classify(&mesh.steps, &old, out, &trace).unclassified;
    assert!(unclassified(new).is_empty());

    let mut swapped = new.clone();
    swapped.candidates.reverse();
    assert!(
        !unclassified(&swapped).is_empty(),
        "swapped order not caught"
    );

    let mut moved = new.clone();
    moved.recorded[0].channel = 7;
    assert!(!unclassified(&moved).is_empty(), "moved channel not caught");

    let mut lost = new.clone();
    let gone = lost.recorded.remove(1).bssid;
    lost.candidates.retain(|(b, _)| *b != gone);
    assert!(!unclassified(&lost).is_empty(), "lost network not caught");

    let mut bad_count = trace.clone();
    bad_count.counters.malformed = 1;
    let r = classify(&mesh.steps, &old, new, &bad_count);
    assert!(
        !r.unclassified.is_empty(),
        "wrong malformed counter not caught"
    );
}

/// Relay 914 item 2, first example: the mesh's candidates reordered, in a
/// sequence that also holds an unrelated malformed beacon. The malformed
/// frame belongs to another network, so it explains nothing about the order.
#[test]
fn a_reorder_beside_an_unrelated_malformed_frame_is_unclassified() {
    let mesh = cases().into_iter().find(|c| c.name == "mesh").unwrap();
    let mut steps = mesh.steps.clone();
    let mut cut = frame(&B::new(0x50, b"other", None, Sec::Open));
    cut.extend_from_slice(&[3, 2, 6]);
    steps.push(Step {
        frame: cut,
        tuned: 6,
    });

    let old = run_old(&steps, mesh.ssid, mesh.stay);
    let trace = run_new(&steps, mesh.ssid, mesh.stay);
    assert_eq!(trace.counters.malformed, 1);
    // Honest: the malformed frame is D1 for its own network, nothing else.
    let r = classify(&steps, &old, &trace.out, &trace);
    assert!(r.unclassified.is_empty(), "{:?}", r.unclassified);
    assert_eq!(r.count(Class::D1Malformed), 2);

    let mut swapped = trace.out.clone();
    swapped.candidates.reverse();
    let r = classify(&steps, &old, &swapped, &trace);
    assert!(!r.unclassified.is_empty(), "reorder absorbed by D1");
    assert_eq!(
        r.count(Class::D1Malformed),
        2,
        "no extra D1 for the reorder"
    );
}

/// Relay 914 item 2, second example: a good recorded network lost, in a
/// sequence with a full-table event that concerns other networks.
#[test]
fn a_lost_network_beside_an_unrelated_full_table_event_is_unclassified() {
    let flood = cases().into_iter().find(|c| c.name == "flood").unwrap();
    let old = run_old(&flood.steps, flood.ssid, flood.stay);
    let trace = run_new(&flood.steps, flood.ssid, flood.stay);
    assert!(trace.counters.table_full + trace.counters.evicted > 0);
    let r = classify(&flood.steps, &old, &trace.out, &trace);
    assert!(r.unclassified.is_empty(), "{:?}", r.unclassified);

    // A spam network the table neither turned away nor evicted.
    let victim = crate::corpus::bssid(150);
    assert!(!trace.turned_away.contains(&victim) && !trace.removed.contains(&victim));
    let mut lost = trace.out.clone();
    lost.recorded.retain(|x| x.bssid != victim);
    let r = classify(&flood.steps, &old, &lost, &trace);
    assert!(!r.unclassified.is_empty(), "loss absorbed by D5");
    assert_eq!(r.count(Class::D5Full), 3, "no extra D5 for the loss");
}

/// Relay 914 item 6: the real-capture result is counts only.
#[test]
fn the_count_only_result_holds_no_address_or_name() {
    // Seven integers: no room for a 6-byte address next to the counts, and no
    // pointer for a name or a string.
    assert_eq!(core::mem::size_of::<ClassCounts>(), 7 * 4);
    for case in cases() {
        let counts = replay_counts(&case.steps, case.ssid, case.stay);
        let (r, _, _, _) = replay(&case.steps, case.ssid, case.stay);
        assert!(counts.pass(), "{}", case.name);
        for k in CLASSES {
            assert_eq!(counts.get(k), r.count(k), "{}: {k:?}", case.name);
        }
        // What it prints: names of fields and numbers, never the SSID or a
        // BSSID (invented ones start 02:5c, printed as `2, 92`).
        let shown = format!("{counts:?}");
        assert!(
            !shown.contains("home") && !shown.contains("spam"),
            "{shown}"
        );
        assert!(!shown.contains("2, 92, 0, 0"), "{shown}");
        assert!(
            shown
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " {}[]:,_".contains(c)),
            "{shown}"
        );
    }
}

/// Relay 936 items 2 and 3, the reviewer's sequence plus a short data frame:
/// a good A, a malformed beacon, the one-byte data frame `[0x08]`, a good B.
/// Only the malformed beacon counts as malformed, and the ages are the step
/// indices with the gaps (A = 0, B = 3): the per-frame index the driver now
/// uses.
#[test]
fn ages_are_step_indices_and_short_non_beacons_are_ignored() {
    let mut cut = frame(&B::new(9, b"x", None, Sec::Open));
    cut.extend_from_slice(&[3, 2, 6]);
    let steps = [
        Step {
            frame: frame(&B::new(1, b"home", Some(1), Sec::Wpa2)),
            tuned: 1,
        },
        Step {
            frame: cut,
            tuned: 1,
        },
        Step {
            frame: vec![0x08],
            tuned: 1,
        },
        Step {
            frame: frame(&B::new(2, b"home", Some(6), Sec::Wpa2)),
            tuned: 6,
        },
    ];
    let run = run_new(&steps, b"home", 0);
    assert_eq!(run.counters.malformed, 1);
    let age = |id| {
        run.ages
            .iter()
            .find(|(b, _)| *b == crate::corpus::bssid(id))
            .unwrap()
            .1
    };
    assert_eq!((age(1), age(2)), (0, 3));
    let (r, _, _, _) = replay(&steps, b"home", 0);
    assert!(r.unclassified.is_empty(), "{:?}", r.unclassified);
}

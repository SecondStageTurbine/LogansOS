// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0c: `facts` against `docs/THINK-2026-12-07-ot128-t0c-hardware-facts.md`
//! §2.5's table, row by row, with hand-written inputs and expected writes.

use crate::facts::*;

const AVX2: u32 = 1;
const VNNI: u32 = 2;

/// The stored machine: 16 CPUs reported, 16 the normal count, AVX2 + VNNI, no GPU.
const STORED: Facts = Facts {
    cpus_reported: 16,
    cpus_admitted_max: 16,
    features: AVX2 | VNNI,
    gpu_gib: 0,
};

const fn now(b: u32, features: u32) -> Now {
    Now {
        cpus_reported: 16,
        cpus_admitted: b,
        features,
        gpu_gib: 0,
    }
}

const NONE: Notice = Notice {
    fields: 0,
    from_cpus: 0,
    from_features: 0,
    from_gpu_gib: 0,
};

fn boot_at(run: CoreRun, n: Now) -> BootTx {
    boot(Some(&STORED), run, NONE, &n)
}

#[test]
fn classify_each_case() {
    assert_eq!(classify(None, &now(16, AVX2)), Class::First);
    assert_eq!(classify(Some(&STORED), &now(16, AVX2)), Class::Complete);
    assert_eq!(classify(Some(&STORED), &now(14, AVX2)), Class::Degraded(14));
    let fewer = Facts {
        cpus_admitted_max: 14,
        ..STORED
    };
    assert_eq!(classify(Some(&fewer), &now(16, AVX2)), Class::Refined);
    let other = Now {
        cpus_reported: 8,
        ..now(8, AVX2)
    };
    assert_eq!(classify(Some(&STORED), &other), Class::Changed);
}

#[test]
fn core_run_raw_round_trips_and_refuses() {
    for r in [
        CoreRun::Normal,
        CoreRun::Counting { b: 14, n: 0 },
        CoreRun::Counting { b: 14, n: 2 },
        CoreRun::Asked { b: 14 },
    ] {
        assert_eq!(CoreRun::from_raw(r.to_raw()), Some(r));
    }
    assert_eq!(CoreRun::Counting { b: 14, n: 1 }.to_raw(), 0x000E_0101);
    assert_eq!(CoreRun::Asked { b: 14 }.to_raw(), 0x000E_0002);
    for bad in [
        3,
        0x0001_0301,
        0x0000_0101,
        0x000E_0102,
        0x0100_0000,
        0x0000_0100,
    ] {
        assert_eq!(CoreRun::from_raw(bad), None, "{bad:#x}");
    }
}

#[test]
fn row_1_complete_from_normal_changes_nothing() {
    let tx = boot_at(CoreRun::Normal, now(16, AVX2 | VNNI));
    assert_eq!(tx.run, CoreRun::Normal);
    assert_eq!((tx.facts, tx.discard_speed, tx.notice), (None, false, NONE));
    assert!(!tx.health && !tx.ask);
}

#[test]
fn row_2_refined_stores_quietly() {
    let fewer = Facts {
        cpus_admitted_max: 14,
        features: AVX2,
        ..STORED
    };
    let tx = boot(Some(&fewer), CoreRun::Normal, NONE, &now(16, AVX2 | VNNI));
    assert_eq!(tx.run, CoreRun::Normal);
    assert_eq!(tx.facts, Some(STORED));
    assert!(tx.discard_speed);
    assert_eq!(
        tx.notice, NONE,
        "more cores starting isn't a hardware change"
    );
}

#[test]
fn rows_3_to_5_three_degraded_boots_ask() {
    let t1 = boot_at(CoreRun::Normal, now(14, AVX2 | VNNI));
    assert_eq!(t1.run, CoreRun::Counting { b: 14, n: 1 });
    assert!(t1.health && !t1.ask && t1.facts.is_none());
    let t2 = boot_at(t1.run, now(14, AVX2 | VNNI));
    assert_eq!(t2.run, CoreRun::Counting { b: 14, n: 2 });
    assert!(!t2.ask);
    let t3 = boot_at(t2.run, now(14, AVX2 | VNNI));
    assert_eq!(t3.run, CoreRun::Asked { b: 14 });
    assert!(t3.ask && t3.facts.is_none() && !t3.discard_speed);
}

#[test]
fn row_6_a_different_count_restarts_the_run() {
    let tx = boot_at(CoreRun::Counting { b: 14, n: 2 }, now(13, AVX2));
    assert_eq!(tx.run, CoreRun::Counting { b: 13, n: 1 });
    assert!(!tx.ask);
}

#[test]
fn rows_7_and_10_a_complete_boot_ends_the_run() {
    for run in [CoreRun::Counting { b: 14, n: 2 }, CoreRun::Asked { b: 14 }] {
        let tx = boot_at(run, now(16, AVX2 | VNNI));
        assert_eq!(tx.run, CoreRun::Normal);
        assert_eq!((tx.facts, tx.notice), (None, NONE));
        assert!(!tx.ask);
    }
}

#[test]
fn rows_7_and_10_compose_with_a_feature_change() {
    // Relay 852 2a: the run ends and the features changed, in one record.
    for run in [CoreRun::Counting { b: 14, n: 1 }, CoreRun::Asked { b: 14 }] {
        let tx = boot_at(run, now(16, AVX2));
        assert_eq!(tx.run, CoreRun::Normal);
        assert_eq!(
            tx.facts,
            Some(Facts {
                features: AVX2,
                ..STORED
            })
        );
        assert!(tx.discard_speed);
        assert_eq!(
            tx.notice,
            Notice {
                fields: FIELD_FEATURES,
                from_cpus: 16,
                from_features: AVX2 | VNNI,
                from_gpu_gib: 0,
            }
        );
    }
    // And from a refined boot with a GPU appearing: only the GPU is news.
    let fewer = Facts {
        cpus_admitted_max: 14,
        ..STORED
    };
    let tx = boot(
        Some(&fewer),
        CoreRun::Asked { b: 14 },
        NONE,
        &Now {
            gpu_gib: 8,
            ..now(16, AVX2 | VNNI)
        },
    );
    assert_eq!(tx.run, CoreRun::Normal);
    assert_eq!(tx.notice.fields, FIELD_GPU);
}

#[test]
fn row_8_a_reboot_with_no_answer_keeps_the_question() {
    let tx = boot_at(CoreRun::Asked { b: 14 }, now(14, AVX2));
    assert_eq!(tx.run, CoreRun::Asked { b: 14 });
    assert!(tx.ask && tx.health && tx.facts.is_none());
}

#[test]
fn row_9_a_different_count_withdraws_the_question() {
    let tx = boot_at(CoreRun::Asked { b: 14 }, now(13, AVX2));
    assert_eq!(tx.run, CoreRun::Counting { b: 13, n: 1 });
    assert!(!tx.ask);
}

#[test]
fn row_11_accept_commits_the_count_and_the_features() {
    let a = answer(&STORED, CoreRun::Asked { b: 14 }, &now(14, AVX2), true).unwrap();
    assert_eq!(a.run, CoreRun::Normal);
    assert_eq!(
        a.facts,
        Some(Facts {
            cpus_admitted_max: 14,
            features: AVX2,
            ..STORED
        })
    );
    assert!(a.discard_speed);
    // The next boot at 14 is complete; and if the core comes back, row 2.
    let accepted = a.facts.unwrap();
    assert_eq!(classify(Some(&accepted), &now(14, AVX2)), Class::Complete);
    let back = boot(
        Some(&accepted),
        CoreRun::Normal,
        NONE,
        &now(16, AVX2 | VNNI),
    );
    assert_eq!(back.facts, Some(STORED));
}

#[test]
fn row_12_an_answer_for_another_count_writes_nothing() {
    assert_eq!(
        answer(&STORED, CoreRun::Asked { b: 14 }, &now(13, AVX2), true),
        None
    );
}

#[test]
fn row_13_decline_asks_again_after_exactly_three_more() {
    let d = answer(&STORED, CoreRun::Asked { b: 14 }, &now(14, AVX2), false).unwrap();
    assert_eq!(d.run, CoreRun::Counting { b: 14, n: 0 });
    assert_eq!((d.facts, d.discard_speed), (None, false));
    let mut run = d.run;
    for i in 1..=3 {
        let tx = boot_at(run, now(14, AVX2));
        run = tx.run;
        assert_eq!(tx.ask, i == 3, "boot {i}");
    }
    assert_eq!(run, CoreRun::Asked { b: 14 });
}

#[test]
fn row_14_a_hardware_change_resets_everything() {
    let other = Now {
        cpus_reported: 8,
        cpus_admitted: 8,
        features: AVX2,
        gpu_gib: 0,
    };
    let tx = boot_at(CoreRun::Asked { b: 14 }, other);
    assert_eq!(tx.run, CoreRun::Normal);
    assert_eq!(
        tx.facts,
        Some(Facts {
            cpus_reported: 8,
            cpus_admitted_max: 8,
            features: AVX2,
            gpu_gib: 0,
        })
    );
    assert!(tx.discard_speed);
    assert_eq!(tx.notice.fields, FIELD_CORES | FIELD_FEATURES);
    assert_eq!(tx.notice.from_cpus, 16);
}

#[test]
fn answers_with_no_matching_question_write_nothing() {
    let n = now(14, AVX2);
    assert_eq!(answer(&STORED, CoreRun::Normal, &n, true), None);
    assert_eq!(
        answer(&STORED, CoreRun::Counting { b: 14, n: 1 }, &n, false),
        None
    );
    // A duplicate accept: after row 11 the run is Normal.
    let a = answer(&STORED, CoreRun::Asked { b: 14 }, &n, true).unwrap();
    assert_eq!(answer(&a.facts.unwrap(), a.run, &n, true), None);
}

#[test]
fn first_boot_stores_and_shows() {
    let tx = boot(None, CoreRun::Normal, NONE, &now(16, AVX2));
    assert!(tx.first);
    assert_eq!(
        tx.facts,
        Some(Facts {
            features: AVX2,
            ..STORED
        })
    );
}

#[test]
fn notices_merge_to_the_net_change() {
    let gpu8 = Facts {
        gpu_gib: 8,
        ..STORED
    };
    let first = NONE.merged(&STORED, &gpu8);
    assert_eq!(first.fields, FIELD_GPU);
    assert_eq!(first.from_gpu_gib, 0);
    // Unacknowledged, then the GPU goes again: nothing net, cleared.
    assert_eq!(first.merged(&gpu8, &STORED), NONE);
    // Unacknowledged, then features change too: oldest "from" for each.
    let both = Facts {
        features: AVX2,
        ..gpu8
    };
    let second = first.merged(&gpu8, &both);
    assert_eq!(second.fields, FIELD_GPU | FIELD_FEATURES);
    assert_eq!(
        (second.from_gpu_gib, second.from_features),
        (0, AVX2 | VNNI)
    );
}

#[test]
fn the_load_check_uses_this_boots_features() {
    assert!(may_run(AVX2, AVX2 | VNNI));
    assert!(!may_run(VNNI, AVX2));
    assert!(may_run(0, 0));
}

#[test]
fn the_settings_packing_round_trips() {
    // Hand-written: A 16, max 14 is 0x000E_0010.
    let f = Facts {
        cpus_admitted_max: 14,
        ..STORED
    };
    assert_eq!(facts_cpus_key(&f), 0x000E_0010);
    assert_eq!(facts_from_keys(0x000E_0010, AVX2 | VNNI, 0), Ok(Some(f)));
    assert_eq!(facts_from_keys(0, 0, 0), Ok(None));
    let n = Notice {
        fields: FIELD_FEATURES | FIELD_GPU,
        from_cpus: 16,
        from_features: AVX2 | VNNI,
        from_gpu_gib: 8,
    };
    assert_eq!(notice_key(&n), 0x0010_0006);
    assert_eq!(notice_from_keys(0x0010_0006, AVX2 | VNNI, 8), Ok(n));
    assert_eq!(notice_from_keys(0, 0, 0), Ok(NONE));
}

/// Relay 882 item 4: every value no boot writes is refused, one per shape.
#[test]
fn malformed_facts_keys_are_refused() {
    use Malformed::*;
    for (cpus, features, gpu, want) in [
        (0, AVX2, 0, FactsStrayFields),
        (0, 0, 8, FactsStrayFields),
        (0x0001_0000, 0, 0, FactsNoCpus),
        (0x0000_0001, 0, 0, FactsNoAdmitted),
        (0x0011_0010, 0, 0, FactsAdmittedAboveReported),
        (0x0010_0010, 0x10, 0, FactsUndefinedFeature),
    ] {
        assert_eq!(
            facts_from_keys(cpus, features, gpu),
            Err(want),
            "{cpus:#x} {features:#x} {gpu}"
        );
    }
    // The edges that are valid: one CPU, all admitted; B equal to A.
    assert!(facts_from_keys(0x0001_0001, 0, 0).is_ok());
    assert!(facts_from_keys(0x0010_0010, 0xF, 0).is_ok());
}

#[test]
fn malformed_notice_keys_are_refused() {
    use Malformed::*;
    for (n, from_features, from_gpu, want) in [
        (0x0000_0008, 0, 0, NoticeUndefinedField),
        (0x0010_0100, 0, 0, NoticeUndefinedField),
        (0x0010_0000, 0, 0, NoticeStrayFrom),
        (0, AVX2, 0, NoticeStrayFrom),
        (0, 0, 8, NoticeStrayFrom),
        (0x0000_0001, 0, 0, NoticeNoFromCpus),
        (0x0010_0002, 0x10, 0, NoticeUndefinedFeature),
    ] {
        assert_eq!(
            notice_from_keys(n, from_features, from_gpu),
            Err(want),
            "{n:#x} {from_features:#x} {from_gpu}"
        );
    }
    // A GPU-only notice needs no "from" A.
    assert!(notice_from_keys(0x0000_0004, 0, 8).is_ok());
}

/// Relay 907 item 1: a notice that names a field the stored facts show as
/// unchanged, or a notice with no facts, is refused; real changes pass.
#[test]
fn notice_is_checked_against_the_facts() {
    use Malformed::*;
    let facts = Facts {
        cpus_reported: 16,
        cpus_admitted_max: 16,
        features: AVX2,
        gpu_gib: 0,
    };
    let gpu_none_to_none = Notice {
        fields: FIELD_GPU,
        from_gpu_gib: 0,
        ..Notice::default()
    };
    assert_eq!(
        notice_against_facts(gpu_none_to_none, Some(&facts)),
        Err(NoticeUnchangedField)
    );
    let cores_same = Notice {
        fields: FIELD_CORES,
        from_cpus: 16,
        ..Notice::default()
    };
    assert_eq!(
        notice_against_facts(cores_same, Some(&facts)),
        Err(NoticeUnchangedField)
    );
    let features_same = Notice {
        fields: FIELD_FEATURES,
        from_features: AVX2,
        ..Notice::default()
    };
    assert_eq!(
        notice_against_facts(features_same, Some(&facts)),
        Err(NoticeUnchangedField)
    );
    let real = Notice {
        fields: FIELD_CORES | FIELD_GPU,
        from_cpus: 8,
        from_gpu_gib: 8,
        ..Notice::default()
    };
    assert_eq!(notice_against_facts(real, Some(&facts)), Ok(real));
    assert_eq!(notice_against_facts(real, None), Err(NoticeWithoutFacts));
    assert_eq!(
        notice_against_facts(Notice::default(), None),
        Ok(Notice::default())
    );
}

// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0c-3c: `words` against hand-written sentences.

extern crate std;
use crate::facts::*;
use crate::words::*;
use std::string::String;

const AVX2: u32 = 1;
const VNNI: u32 = 2;
const AMX: u32 = 8;

fn facts(cpus: u32, features: u32, gpu_gib: u32) -> Facts {
    Facts {
        cpus_reported: cpus,
        cpus_admitted_max: cpus,
        features,
        gpu_gib,
    }
}

#[test]
fn health_line() {
    let mut s = String::new();
    assert_eq!(health(&mut s, 16, 14), Ok(true));
    assert_eq!(s, "2 of 16 cores didn't start this boot.");
    let mut s = String::new();
    assert_eq!(health(&mut s, 16, 16), Ok(false));
    assert_eq!(s, "");
}

#[test]
fn notice_cores_only() {
    let n = Notice {
        fields: FIELD_CORES,
        from_cpus: 8,
        ..Notice::default()
    };
    let mut s = String::new();
    assert_eq!(notice(&mut s, &n, &facts(16, AVX2, 0)), Ok(true));
    assert_eq!(s, "This machine has changed: cores from 8 to 16.");
}

#[test]
fn notice_every_field() {
    let n = Notice {
        fields: FIELD_CORES | FIELD_FEATURES | FIELD_GPU,
        from_cpus: 8,
        from_features: AVX2,
        from_gpu_gib: 0,
    };
    let mut s = String::new();
    assert_eq!(
        notice(&mut s, &n, &facts(16, AVX2 | VNNI | AMX, 8)),
        Ok(true)
    );
    assert_eq!(
        s,
        "This machine has changed: cores from 8 to 16, CPU features from AVX2 to \
         AVX2, AVX-VNNI and AMX-INT8, graphics memory from none to 8 GiB."
    );
}

#[test]
fn notice_lost_features_and_gpu() {
    let n = Notice {
        fields: FIELD_FEATURES | FIELD_GPU,
        from_cpus: 16,
        from_features: AVX2 | VNNI,
        from_gpu_gib: 8,
    };
    let mut s = String::new();
    assert_eq!(notice(&mut s, &n, &facts(16, 0, 0)), Ok(true));
    assert_eq!(
        s,
        "This machine has changed: CPU features from AVX2 and AVX-VNNI to none, \
         graphics memory from 8 GiB to none."
    );
}

#[test]
fn no_notice_writes_nothing() {
    let mut s = String::new();
    assert_eq!(
        notice(&mut s, &Notice::default(), &facts(16, AVX2, 0)),
        Ok(false)
    );
    assert_eq!(s, "");
}

#[test]
fn core_question() {
    let mut s = String::new();
    question(&mut s, 14, 16).unwrap();
    assert_eq!(
        s,
        "Only 14 of 16 cores have started on the last 3 boots. \
         Is 14 this machine's normal number of cores?"
    );
}

#[test]
fn wrap_cuts_at_spaces() {
    let lines: std::vec::Vec<&str> =
        wrap("This machine has changed: cores from 8 to 16.", 20).collect();
    assert_eq!(
        lines,
        ["This machine has", "changed: cores from", "8 to 16."]
    );
    // Exactly the width fits; a longer word stands alone, uncut.
    assert_eq!(
        wrap("abcd efgh", 4).collect::<std::vec::Vec<_>>(),
        ["abcd", "efgh"]
    );
    assert_eq!(
        wrap("a verylongword b", 4).collect::<std::vec::Vec<_>>(),
        ["a", "verylongword", "b"]
    );
    assert_eq!(wrap("", 10).count(), 0);
    assert_eq!(wrap("short", 10).collect::<std::vec::Vec<_>>(), ["short"]);
}

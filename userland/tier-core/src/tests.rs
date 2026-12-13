// SPDX-License-Identifier: MPL-2.0
//! T0a's KAT: hand-written machines and files, with the answer written down
//! from the NOTE's table, not computed by the code under test.

use super::*;

const GIB: u64 = 1 << 30;
const MIB: u64 = 1 << 20;

/// A Zenbook-like machine: 32 GiB, AVX2 + AVX-VNNI, 16 cores, no GPU.
const ZENBOOK: Machine = Machine {
    ram_bytes: 32 * GIB,
    model_budget_bytes: 28 * GIB,
    cpu: CpuFeatures(CpuFeatures::AVX2 | CpuFeatures::AVX_VNNI),
    cores: 16,
    bandwidth_mbps: 0,
    usable_gpu_bytes: 0,
    volume_free_bytes: 100 * GIB,
};

/// An old laptop: 8 GiB, no AVX2, 4 cores.
const LENOVO: Machine = Machine {
    ram_bytes: 8 * GIB,
    model_budget_bytes: 6 * GIB,
    cpu: CpuFeatures(0),
    cores: 4,
    bandwidth_mbps: 0,
    usable_gpu_bytes: 0,
    volume_free_bytes: 20 * GIB,
};

const Q: Candidate = Candidate {
    tier: Tier::Q,
    file_bytes: 680 * MIB,
    resident_bytes: 800 * MIB,
    needs: CpuFeatures(0),
    present: true,
};

/// A ~4B Q8_0 file needing AVX2.
const T2: Candidate = Candidate {
    tier: Tier::T2,
    file_bytes: 4300 * MIB,
    resident_bytes: 4800 * MIB,
    needs: CpuFeatures(CpuFeatures::AVX2),
    present: true,
};

#[test]
fn headroom_is_the_larger_of_2_gib_and_an_eighth() {
    assert_eq!(headroom(8 * GIB), 2 * GIB);
    assert_eq!(headroom(16 * GIB), 2 * GIB);
    assert_eq!(headroom(32 * GIB), 4 * GIB);
    assert_eq!(headroom(0), 2 * GIB);
}

#[test]
fn no_larger_file_proposes_q() {
    assert_eq!(
        propose(&ZENBOOK, &Q, None, None),
        Proposal::Q(WhyQ::NoLarger)
    );
}

#[test]
fn a_missing_feature_proposes_q() {
    assert_eq!(
        propose(&LENOVO, &Q, Some(&T2), Some(50)),
        Proposal::Q(WhyQ::MissingFeature)
    );
}

#[test]
fn too_little_memory_proposes_q() {
    // 800 MiB + 4800 MiB + 2 GiB headroom = 7.5 GiB > a 7 GiB budget.
    let m = Machine {
        model_budget_bytes: 7 * GIB,
        cpu: CpuFeatures(CpuFeatures::AVX2),
        ..LENOVO
    };
    assert_eq!(
        propose(&m, &Q, Some(&T2), Some(50)),
        Proposal::Q(WhyQ::NoMemory)
    );
}

#[test]
fn exactly_enough_memory_fits() {
    // 800 + 4800 MiB + 2048 MiB headroom = 7648 MiB.
    let m = Machine {
        model_budget_bytes: 7648 * MIB,
        cpu: CpuFeatures(CpuFeatures::AVX2),
        ..LENOVO
    };
    assert_eq!(
        propose(&m, &Q, Some(&T2), Some(50)),
        Proposal::Ready {
            tier: Tier::T2,
            ms_per_token: 50
        }
    );
    let short = Machine {
        model_budget_bytes: 7648 * MIB - 1,
        ..m
    };
    assert_eq!(
        propose(&short, &Q, Some(&T2), Some(50)),
        Proposal::Q(WhyQ::NoMemory)
    );
}

#[test]
fn an_absent_file_that_fits_asks_for_it() {
    let absent = Candidate {
        present: false,
        ..T2
    };
    assert_eq!(
        propose(&ZENBOOK, &Q, Some(&absent), None),
        Proposal::NeedsFile {
            tier: Tier::T2,
            file_bytes: 4300 * MIB
        }
    );
}

#[test]
fn an_absent_file_with_no_space_proposes_q() {
    let absent = Candidate {
        present: false,
        ..T2
    };
    let full = Machine {
        volume_free_bytes: 4300 * MIB - 1,
        ..ZENBOOK
    };
    assert_eq!(
        propose(&full, &Q, Some(&absent), None),
        Proposal::Q(WhyQ::NoSpace)
    );
}

#[test]
fn a_present_file_is_timed_before_it_is_proposed() {
    assert_eq!(
        propose(&ZENBOOK, &Q, Some(&T2), None),
        Proposal::NeedsMeasurement { tier: Tier::T2 }
    );
}

#[test]
fn the_bar_is_100_ms_inclusive() {
    assert_eq!(
        propose(&ZENBOOK, &Q, Some(&T2), Some(100)),
        Proposal::Ready {
            tier: Tier::T2,
            ms_per_token: 100
        }
    );
    assert_eq!(
        propose(&ZENBOOK, &Q, Some(&T2), Some(101)),
        Proposal::Q(WhyQ::TooSlow { ms_per_token: 101 })
    );
}

#[test]
fn the_checks_run_in_the_notes_order() {
    // Missing a feature AND absent AND slow: the feature check decides.
    let absent = Candidate {
        present: false,
        ..T2
    };
    assert_eq!(
        propose(&LENOVO, &Q, Some(&absent), Some(500)),
        Proposal::Q(WhyQ::MissingFeature)
    );
    // No memory AND absent: memory decides before space.
    let tight = Machine {
        model_budget_bytes: GIB,
        volume_free_bytes: 0,
        ..ZENBOOK
    };
    assert_eq!(
        propose(&tight, &Q, Some(&absent), None),
        Proposal::Q(WhyQ::NoMemory)
    );
}

#[test]
fn overflowing_sizes_read_as_no_memory() {
    let huge = Candidate {
        resident_bytes: u64::MAX,
        ..T2
    };
    assert_eq!(
        propose(&ZENBOOK, &Q, Some(&huge), Some(1)),
        Proposal::Q(WhyQ::NoMemory)
    );
}

#[test]
fn the_same_inputs_give_the_same_proposal() {
    for ms in [None, Some(0), Some(100), Some(101), Some(u32::MAX)] {
        let a = propose(&ZENBOOK, &Q, Some(&T2), ms);
        let b = propose(&ZENBOOK, &Q, Some(&T2), ms);
        assert_eq!(a, b);
    }
}

#[test]
fn choice_setting_values_round_trip() {
    assert_eq!(Choice::Auto.to_setting(), 0);
    assert_eq!(Choice::Pin(Tier::Q).to_setting(), 1);
    assert_eq!(Choice::Pin(Tier::T5).to_setting(), 6);
    for v in 0..=6 {
        assert_eq!(Choice::from_setting(v).map(Choice::to_setting), Some(v));
    }
    assert_eq!(Choice::from_setting(7), None);
    assert_eq!(Choice::from_setting(u32::MAX), None);
}

/// FNV-1a over `ram GiB u64, cpu u32, cores u32, gpu GiB u64`, little-endian,
/// computed outside this crate (Python, `struct.pack('<QIIQ', ...)`); the FNV
/// parameters check against the published vector FNV-1a("a") = 0xe40c292c.
#[test]
fn fingerprint_matches_the_hand_computed_values() {
    assert_eq!(fingerprint(&ZENBOOK), 0xe839_c616);
    let small = Machine {
        ram_bytes: 16 * GIB,
        cpu: CpuFeatures(CpuFeatures::AVX2),
        cores: 8,
        ..ZENBOOK
    };
    assert_eq!(fingerprint(&small), 0x16f0_a9fc);
    let gpu = Machine {
        usable_gpu_bytes: 24 * GIB,
        ..ZENBOOK
    };
    assert_eq!(fingerprint(&gpu), 0xfd2e_cd0e);
}

#[test]
fn fingerprint_ignores_what_moves_between_boots() {
    let other_boot = Machine {
        model_budget_bytes: 27 * GIB,
        bandwidth_mbps: 90_000,
        volume_free_bytes: 3 * GIB,
        ram_bytes: 32 * GIB + 500 * MIB,
        ..ZENBOOK
    };
    assert_eq!(fingerprint(&other_boot), fingerprint(&ZENBOOK));
}

#[test]
fn fingerprint_ignores_unknown_feature_bits() {
    let extra = Machine {
        cpu: CpuFeatures(ZENBOOK.cpu.0 | 1 << 31),
        ..ZENBOOK
    };
    assert_eq!(fingerprint(&extra), fingerprint(&ZENBOOK));
}

#[test]
fn auto_runs_a_ready_proposal() {
    let p = propose(&ZENBOOK, &Q, Some(&T2), Some(60));
    let d = resolve(&ZENBOOK, &Q, &p, Choice::Auto, None, 0xe839_c616);
    assert_eq!(
        d,
        Decision {
            run: Tier::T2,
            show: Show::No,
            fingerprint: 0xe839_c616
        }
    );
}

#[test]
fn auto_runs_q_until_the_proposal_is_ready() {
    for p in [
        Proposal::NeedsMeasurement { tier: Tier::T2 },
        Proposal::NeedsFile {
            tier: Tier::T2,
            file_bytes: 1,
        },
        Proposal::Q(WhyQ::TooSlow { ms_per_token: 200 }),
    ] {
        let d = resolve(&ZENBOOK, &Q, &p, Choice::Auto, None, 0xe839_c616);
        assert_eq!(d.run, Tier::Q);
        assert_eq!(d.show, Show::No);
    }
}

#[test]
fn the_first_boot_and_a_hardware_change_show_the_owner() {
    let p = propose(&ZENBOOK, &Q, Some(&T2), Some(60));
    assert_eq!(
        resolve(&ZENBOOK, &Q, &p, Choice::Auto, None, 0).show,
        Show::FirstBoot
    );
    assert_eq!(
        resolve(&ZENBOOK, &Q, &p, Choice::Auto, None, 0x16f0_a9fc).show,
        Show::HardwareChanged
    );
}

#[test]
fn a_pin_runs_even_when_slow() {
    // The owner picked T2 on purpose: the speed bar doesn't apply to a pin.
    let p = propose(&ZENBOOK, &Q, Some(&T2), Some(400));
    assert_eq!(p, Proposal::Q(WhyQ::TooSlow { ms_per_token: 400 }));
    let d = resolve(
        &ZENBOOK,
        &Q,
        &p,
        Choice::Pin(Tier::T2),
        Some(&T2),
        0xe839_c616,
    );
    assert_eq!(d.run, Tier::T2);
    assert_eq!(d.show, Show::No);
}

#[test]
fn a_pin_down_to_q_runs_q() {
    let p = propose(&ZENBOOK, &Q, Some(&T2), Some(60));
    let d = resolve(&ZENBOOK, &Q, &p, Choice::Pin(Tier::Q), None, 0xe839_c616);
    assert_eq!(d.run, Tier::Q);
    assert_eq!(d.show, Show::No);
}

#[test]
fn a_pin_that_cannot_run_falls_back_to_q_and_says_so() {
    let p = propose(&LENOVO, &Q, Some(&T2), None);
    let fp = fingerprint(&LENOVO);
    let absent = Candidate {
        present: false,
        ..T2
    };
    // Missing feature, absent file, no file at all, the wrong tier's file.
    for pinned in [Some(&T2), None] {
        let d = resolve(&LENOVO, &Q, &p, Choice::Pin(Tier::T2), pinned, fp);
        assert_eq!((d.run, d.show), (Tier::Q, Show::PinUnavailable));
    }
    let d = resolve(
        &ZENBOOK,
        &Q,
        &p,
        Choice::Pin(Tier::T2),
        Some(&absent),
        0xe839_c616,
    );
    assert_eq!((d.run, d.show), (Tier::Q, Show::PinUnavailable));
    let d = resolve(
        &ZENBOOK,
        &Q,
        &p,
        Choice::Pin(Tier::T3),
        Some(&T2),
        0xe839_c616,
    );
    assert_eq!((d.run, d.show), (Tier::Q, Show::PinUnavailable));
}

#[test]
fn resolve_never_reports_a_changed_choice() {
    // `Decision` carries no choice: only the owner changes the setting. This
    // pins that shape (a field added later must come with its own rule).
    let p = propose(&ZENBOOK, &Q, Some(&T2), Some(60));
    let Decision {
        run: _,
        show: _,
        fingerprint: _,
    } = resolve(&ZENBOOK, &Q, &p, Choice::Auto, None, 0);
}

#[test]
fn a_zero_hash_is_remapped_to_one() {
    // Relay 777: the ZENBOOK machine with 4,788,885,501 GiB of usable GPU
    // memory. Its layout is
    // 2000000000000000 03000000 10000000 fd97701d01000000; FNV-1a 32 over
    // those 24 bytes is exactly 0, computed outside this crate (Python,
    // offset 0x811C9DC5, prime 0x01000193). 0 means "no fingerprint
    // stored", so the result must be 1.
    let m = Machine {
        usable_gpu_bytes: 5_142_026_652_770_893_824,
        ..ZENBOOK
    };
    assert_eq!(m.usable_gpu_bytes >> 30, 4_788_885_501);
    assert_eq!(fingerprint(&m), 1);
}

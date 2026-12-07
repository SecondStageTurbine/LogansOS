// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/rng/seed_logic.rs` (OT-122 / OT-123): the RDRAND
//! credit policy, the RDRAND self-test, the jitter source's SP 800-90B health
//! tests and the fail-closed verdict.
//!
//! The real module is mounted through `#[path]`, so these tests exercise the
//! exact code the kernel runs. Independent oracles, written out by hand rather
//! than computed from the code under test:
//! - the CPUID words of the target CPU, an AMD A8-6410, copied from the raw
//!   InstLatx64 dump `AuthenticAMD/AuthenticAMD0730F01_K16_Beema_CPUID.txt`
//!   (github.com/InstLatx64/InstLatx64 at `17be9a9`):
//!   `CPUID 00000000: 0000000D-68747541-444D4163-69746E65` and
//!   `CPUID 00000001: 00730F01-00040800-7ED8220B-178BFBFF` (EAX-EBX-ECX-EDX);
//! - the vendor strings' little-endian words ("Genu" "ineI" "ntel");
//! - the health-test cutoffs, restated from jitterentropy-library's raw
//!   `src/jitterentropy-health.c` / `.h` and `jitterentropy.h` at `fbbe36ed`
//!   (BSD-3-Clause side): osr 3, RCT 30·osr / 60·osr, APT window 512 with
//!   `jent_apt_cutoff_lookup[2]` = 459 and `..._permanent_lookup[2]` = 479,
//!   (256 + 65)·osr samples per 256-bit output.

#![allow(dead_code)]

#[path = "../../../kernel/src/rng/seed_logic.rs"]
mod seed_logic;

#[path = "../../../kernel/src/rng/ccp_logic.rs"]
mod ccp_logic;

#[cfg(test)]
mod tests {
    use super::seed_logic::*;

    /// The A8-6410 from its raw CPUID words (leaf 0: EAX, EBX, EDX, ECX in
    /// the order `from_cpuid` takes them; leaf 1: EAX, ECX).
    fn a8_6410() -> CpuInfo {
        CpuInfo::from_cpuid(
            0x0000_000D,
            0x6874_7541,
            0x6974_6E65,
            0x444D_4163,
            Some((0x0073_0F01, 0x7ED8_220B)),
        )
    }

    /// "GenuineIntel": EBX "Genu", EDX "ineI", ECX "ntel"; leaf-1 EAX of a
    /// family-6 part, ECX with bit 30 (RDRAND) set.
    fn intel() -> CpuInfo {
        CpuInfo::from_cpuid(
            0x16,
            0x756E_6547,
            0x4965_6E69,
            0x6C65_746E,
            Some((0x0009_06EA, 1 << 30)),
        )
    }

    /// An AMD Zen part: base family 0xF + extended 0x8 = 0x17.
    fn zen() -> CpuInfo {
        CpuInfo::from_cpuid(
            0x0D,
            0x6874_7541,
            0x6974_6E65,
            0x444D_4163,
            Some((0x0080_0F11, 1 << 30)),
        )
    }

    #[test]
    fn constants_match_jitterentropy() {
        assert_eq!(OSR, 3);
        assert_eq!(SAMPLES_PER_SEED, 963);
        assert_eq!(RCT_CUTOFF, 90);
        assert_eq!(RCT_CUTOFF_PERMANENT, 180);
        assert_eq!(APT_WINDOW, 512);
        assert_eq!(APT_CUTOFF, 459);
        assert_eq!(APT_CUTOFF_PERMANENT, 479);
        assert_eq!(STARTUP_SAMPLES, 1024);
    }

    #[test]
    fn decodes_the_a8_6410() {
        let cpu = a8_6410();
        assert_eq!(cpu.vendor, Vendor::Amd);
        assert_eq!(cpu.family, 0x16);
        assert!(cpu.rdrand, "the A8-6410 reports RDRAND (1.ECX bit 30)");
    }

    #[test]
    fn decodes_intel_and_zen() {
        assert_eq!(intel().vendor, Vendor::Intel);
        assert_eq!(intel().family, 6);
        assert_eq!(zen().vendor, Vendor::Amd);
        assert_eq!(zen().family, 0x17);
        let other = CpuInfo::from_cpuid(0x0D, 1, 2, 3, Some((0x0073_0F01, 1 << 30)));
        assert_eq!(other.vendor, Vendor::Other);
    }

    #[test]
    fn no_leaf_1_means_no_rdrand() {
        let cpu = CpuInfo::from_cpuid(
            0,
            0x6874_7541,
            0x6974_6E65,
            0x444D_4163,
            Some((0x0073_0F01, 1 << 30)),
        );
        assert!(!cpu.rdrand);
        let cpu = CpuInfo::from_cpuid(0x0D, 0x6874_7541, 0x6974_6E65, 0x444D_4163, None);
        assert!(!cpu.rdrand);
    }

    #[test]
    fn credit_policy() {
        // The one switch J.c.'s answer flips.
        assert_eq!(rdrand_credited(&a8_6410()), RDRAND_CREDIT_PRE_ZEN_AMD);
        const {
            assert!(
                !RDRAND_CREDIT_PRE_ZEN_AMD,
                "default: mixed in, not credited, on AMD below 17h (J.c., 2026-12-04)"
            )
        };
        assert!(rdrand_credited(&intel()));
        assert!(rdrand_credited(&zen()));
        let fam15 = CpuInfo {
            vendor: Vendor::Amd,
            family: 0x15,
            rdrand: true,
        };
        assert!(!rdrand_credited(&fam15));
        let no_rdrand = CpuInfo {
            rdrand: false,
            ..intel()
        };
        assert!(!rdrand_credited(&no_rdrand));
    }

    #[test]
    fn rdrand_word_validity() {
        assert!(rdrand_word_ok(1, 0x0123_4567_89ab_cdef));
        assert!(
            !rdrand_word_ok(0, 0x0123_4567_89ab_cdef),
            "CF=0 is an underflow"
        );
        assert!(
            !rdrand_word_ok(1, u64::MAX),
            "all-ones with CF=1 is the AMD resume failure"
        );
        assert!(rdrand_word_ok(1, 0), "zero with CF=1 is a valid value");
    }

    #[test]
    fn rdrand_selftest_cases() {
        let distinct = [
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(5),
            Some(6),
            Some(7),
            Some(8),
        ];
        assert_eq!(rdrand_selftest(&distinct), RdrandStatus::Ok);

        let mut all_ones = distinct;
        all_ones[3] = Some(u64::MAX);
        assert_eq!(rdrand_selftest(&all_ones), RdrandStatus::DrawFailed);

        let mut missing = distinct;
        missing[7] = None;
        assert_eq!(rdrand_selftest(&missing), RdrandStatus::DrawFailed);

        let stuck = [Some(9); 8];
        assert_eq!(
            rdrand_selftest(&stuck),
            RdrandStatus::Repeats { changes: 0 }
        );

        // Exactly five changes of seven passes; four does not.
        let five = [
            Some(1),
            Some(1),
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(5),
            Some(6),
        ];
        assert_eq!(rdrand_selftest(&five), RdrandStatus::Ok);
        let four = [
            Some(1),
            Some(1),
            Some(1),
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(5),
        ];
        assert_eq!(rdrand_selftest(&four), RdrandStatus::Repeats { changes: 4 });
    }

    #[test]
    fn gcd_cases() {
        assert_eq!(gcd(0, 0), 0);
        assert_eq!(gcd(0, 12), 12);
        assert_eq!(gcd(64, 192), 64);
        assert_eq!(gcd(17, 5), 1);
    }

    /// A deterministic jittery stream (an LCG mapped to 100..1100).
    fn jittery(n: usize) -> impl Iterator<Item = u64> {
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        (0..n).map(move |_| {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            100 + (x >> 33) % 1000
        })
    }

    #[test]
    fn a_jittery_stream_passes() {
        let mut h = Health::new();
        let mut good = 0;
        for d in jittery(20_000) {
            match h.insert(d) {
                Ok(Sample::Good) => good += 1,
                Ok(_) => {}
                Err(f) => panic!("unexpected failure {f:?}"),
            }
        }
        assert!(good > 19_000, "good={good}");
    }

    #[test]
    fn the_first_two_deltas_only_prime() {
        let mut h = Health::new();
        assert_eq!(h.insert(5), Ok(Sample::Prime));
        assert_eq!(h.insert(9), Ok(Sample::Prime));
        // delta 20, delta2 11, delta3 7: all non-zero.
        assert_eq!(h.insert(20), Ok(Sample::Good));
    }

    #[test]
    fn a_constant_timer_trips_the_rct_at_90() {
        let mut h = Health::new();
        assert_eq!(h.insert(7), Ok(Sample::Prime));
        assert_eq!(h.insert(7), Ok(Sample::Prime));
        for i in 1..RCT_CUTOFF {
            assert_eq!(h.insert(7), Ok(Sample::Stuck), "stuck sample {i}");
        }
        assert_eq!(
            h.insert(7),
            Err(HealthFailure::Rct {
                permanent: false,
                count: 90
            })
        );
    }

    #[test]
    fn the_rct_turns_permanent_at_180() {
        let mut h = Health::new();
        let mut last = None;
        for _ in 0..(2 + RCT_CUTOFF_PERMANENT) {
            last = Some(h.insert(7));
        }
        assert_eq!(
            last,
            Some(Err(HealthFailure::Rct {
                permanent: true,
                count: 180
            }))
        );
    }

    #[test]
    fn a_good_sample_resets_the_rct() {
        let mut h = Health::new();
        h.insert(7).unwrap();
        h.insert(7).unwrap();
        for _ in 0..80 {
            assert_eq!(h.insert(7), Ok(Sample::Stuck));
        }
        // 7 → 50 → 13: delta2 43, delta3 (-37 - 43) both non-zero.
        assert_eq!(h.insert(50), Ok(Sample::Good));
        assert_eq!(h.insert(13), Ok(Sample::Good));
        for _ in 0..80 {
            assert!(h.insert(13).is_ok());
        }
        assert_eq!(h.rct_max, 80);
    }

    /// Nine copies of one value then a varying one: runs of stuck samples
    /// far below the RCT cutoff, but the value fills 90% of each APT window.
    #[test]
    fn a_dominant_value_trips_the_apt_at_459() {
        let mut h = Health::new();
        let mut y = 1000u64;
        let mut result = None;
        'outer: for _ in 0..200 {
            for _ in 0..9 {
                if let Err(f) = h.insert(5) {
                    result = Some(f);
                    break 'outer;
                }
            }
            y += 13;
            if let Err(f) = h.insert(y) {
                result = Some(f);
                break 'outer;
            }
        }
        assert_eq!(
            result,
            Some(HealthFailure::Apt {
                permanent: false,
                count: 459
            })
        );
        assert!(h.rct_max < RCT_CUTOFF);
    }

    #[test]
    fn health_failure_names() {
        let f = HealthFailure::Apt {
            permanent: true,
            count: 479,
        };
        assert_eq!(f.test(), "apt-permanent");
        assert!(f.permanent());
        assert_eq!(f.count(), 479);
        let f = HealthFailure::Rct {
            permanent: false,
            count: 90,
        };
        assert_eq!(f.test(), "rct");
        assert!(!f.permanent());
    }

    #[test]
    fn a8_boots_on_jitter_alone() {
        let inputs = SeedInputs {
            cpu: a8_6410(),
            rdrand: RdrandStatus::Ok,
            jitter: JitterStatus::Ok,
        };
        assert_eq!(
            seed_decision(inputs),
            Ok(Credited {
                rdrand: false,
                jitter: true
            })
        );
    }

    #[test]
    fn a8_fails_closed_when_jitter_fails_and_names_the_test() {
        let inputs = SeedInputs {
            cpu: a8_6410(),
            rdrand: RdrandStatus::Ok,
            jitter: JitterStatus::Failed(HealthFailure::Apt {
                permanent: true,
                count: 479,
            }),
        };
        let err = seed_decision(inputs).expect_err("RDRAND alone is not credited on family 16h");
        assert_eq!(
            err.reason().to_string(),
            "no credited entropy source: jitter=FAIL apt-permanent count=479 rdrand=ok,not-credited cpu=amd family=0x16"
        );
    }

    #[test]
    fn starved_jitter_is_named() {
        let inputs = SeedInputs {
            cpu: a8_6410(),
            rdrand: RdrandStatus::Absent,
            jitter: JitterStatus::Starved {
                good: 12,
                total: 7704,
            },
        };
        assert_eq!(
            seed_decision(inputs).unwrap_err().reason().to_string(),
            "no credited entropy source: jitter=FAIL starved good=12 of 7704 rdrand=absent cpu=amd family=0x16"
        );
    }

    #[test]
    fn intel_boots_on_rdrand_when_jitter_fails() {
        let inputs = SeedInputs {
            cpu: intel(),
            rdrand: RdrandStatus::Ok,
            jitter: JitterStatus::Failed(HealthFailure::Rct {
                permanent: true,
                count: 180,
            }),
        };
        assert_eq!(
            seed_decision(inputs),
            Ok(Credited {
                rdrand: true,
                jitter: false
            })
        );
    }

    #[test]
    fn a_failed_rdrand_selftest_is_not_credited_even_on_intel() {
        let inputs = SeedInputs {
            cpu: intel(),
            rdrand: RdrandStatus::Repeats { changes: 2 },
            jitter: JitterStatus::Disabled,
        };
        assert_eq!(
            seed_decision(inputs).unwrap_err().reason().to_string(),
            "no credited entropy source: jitter=disabled rdrand=repeats(changes=2) cpu=intel family=0x6"
        );
    }

    #[test]
    fn every_source_off_fails_closed() {
        let inputs = SeedInputs {
            cpu: a8_6410(),
            rdrand: RdrandStatus::Absent,
            jitter: JitterStatus::Disabled,
        };
        assert_eq!(
            seed_decision(inputs).unwrap_err().reason().to_string(),
            "no credited entropy source: jitter=disabled rdrand=absent cpu=amd family=0x16"
        );
    }

    // --- Review F1 (#139): the collector keeps health state across retries ---

    /// Run the real collector over a scripted delta stream; count what it
    /// absorbed into the final attempt's hash.
    fn run(mut stream: impl FnMut(u64) -> u64) -> (JitterStatus, JitterStats, u32, u32) {
        let mut i = 0u64;
        let mut begins = 0u32;
        let mut raws_since_begin = 0u32;
        let (status, stats) = collect_jitter(
            || {
                let d = stream(i);
                i += 1;
                d
            },
            |a| match a {
                Absorb::Begin => {
                    begins += 1;
                    raws_since_begin = 0;
                }
                Absorb::Raw(_) => raws_since_begin += 1,
            },
        );
        (status, stats, begins, raws_since_begin)
    }

    /// A deterministic stream of distinct-ish deltas that the health tests
    /// accept (a 64-bit LCG, values 1000..9000).
    fn good(i: u64) -> u64 {
        let x = i
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        1000 + (x >> 33) % 8000
    }

    #[test]
    fn a_stuck_source_reaches_the_permanent_rct_cutoff_through_the_collector() {
        // Every delta is 7 (Jarvis's input): GCD 7, so every normalised
        // delta is 1 and every second derivative is 0. Before the fix each
        // attempt rebuilt Health and stopped at count=90, attempts=3.
        let (status, stats, begins, _) = run(|_| 7);
        assert_eq!(
            status,
            JitterStatus::Failed(HealthFailure::Rct {
                permanent: true,
                count: 180
            })
        );
        assert_eq!(stats.attempts, 1, "a permanent failure ends the collection");
        assert_eq!(begins, 1);
        assert_eq!(stats.rct_max, 180);
    }

    #[test]
    fn a_biased_source_reaches_the_permanent_apt_cutoff_through_the_collector() {
        // Nineteen deltas of 5, then one distinct one: about 486 of every 512
        // are the window's base, past the permanent cutoff (479). The
        // distinct deltas keep the RCT far from its cutoff.
        let (status, stats, _, _) = run(|i| if i % 20 < 19 { 5 } else { 1000 + i });
        assert_eq!(
            status,
            JitterStatus::Failed(HealthFailure::Apt {
                permanent: true,
                count: 479
            })
        );
        assert_eq!(stats.attempts, 1);
        assert!(stats.rct_max < 90, "rct_max={}", stats.rct_max);
    }

    #[test]
    fn nine_in_ten_bias_stays_intermittent_and_never_credits() {
        // Jarvis's second input: nine of ten repeat. About 461 of 512 is past
        // the intermittent cutoff (459) and short of the permanent one (479),
        // so every attempt fails intermittently and nothing is credited.
        let (status, stats, begins, _) = run(|i| if i % 10 < 9 { 5 } else { 1000 + i });
        assert!(
            matches!(
                status,
                JitterStatus::Failed(HealthFailure::Apt {
                    permanent: false,
                    ..
                })
            ),
            "{status:?}"
        );
        assert_eq!((stats.attempts, begins), (MAX_ATTEMPTS, MAX_ATTEMPTS));
    }

    #[test]
    fn a_source_that_recovers_is_credited_on_a_later_attempt() {
        // 1024 calibration deltas, then 100 stuck deltas in the first
        // attempt's start-up test (RCT intermittent at 90), then good ones.
        // The first attempt's output is withheld; the second is credited, and
        // its hash holds exactly its own collection deltas.
        let (status, stats, begins, raws) = run(|i| {
            if (1030..1130).contains(&i) {
                7
            } else {
                good(i)
            }
        });
        assert_eq!(status, JitterStatus::Ok);
        assert_eq!((stats.attempts, begins), (2, 2));
        assert!(raws >= SAMPLES_PER_SEED, "raws={raws}");
        assert_eq!(raws, stats.samples);
    }

    #[test]
    fn a_healthy_source_is_credited_first_time() {
        let (status, stats, begins, raws) = run(good);
        assert_eq!(status, JitterStatus::Ok);
        assert_eq!((stats.attempts, begins), (1, 1));
        assert_eq!(raws, stats.samples);
        assert_eq!(stats.gcd, 1);
    }
}

/// OT-123: the AMD CCP v3 TRNG source (`kernel/src/rng/ccp_logic.rs`).
/// Oracles written out by hand: the register offsets and IDs from Linux's raw
/// `drivers/crypto/ccp/` (v6.12, `adc218676eef`; `ccp-dev.h:41-42`,
/// `sp-pci.c:460,524`), read for the values only; the cutoffs recomputed here
/// from the SP 800-90B formulas, independently of the constants.
#[cfg(test)]
mod ccp {
    use super::ccp_logic::*;
    use super::seed_logic::HealthFailure;

    #[test]
    fn ids_and_offsets() {
        assert_eq!((VENDOR_AMD, DEVICE_CCP_V3), (0x1022, 0x1537));
        assert_eq!((CLASS, SUBCLASS), (0x10, 0x80));
        assert_eq!(BAR_INDEX, 2);
        assert_eq!((Q_MASK_REG, TRNG_OUT_REG), (0x000, 0x00c));
        const { assert!(MAP_LEN >= TRNG_OUT_REG + 4) };
        assert_eq!(COMMAND_MEMORY, 0x0002);
    }

    #[test]
    fn rct_cutoffs_follow_the_formula() {
        // C = 1 + ceil(a / H) for alpha = 2^-a.
        let c = |a: u32| 1 + a.div_ceil(H_BITS_PER_WORD);
        assert_eq!(H_BITS_PER_WORD, 8);
        assert_eq!((RCT_CUTOFF, RCT_CUTOFF_PERMANENT), (c(30), c(60)));
        assert_eq!((RCT_CUTOFF, RCT_CUTOFF_PERMANENT), (5, 9));
    }

    /// ln P(X >= c) for X ~ Bin(n, p), summed term by term in log space.
    fn ln_tail(n: u32, p: f64, c: u32) -> f64 {
        let ln_fact = |k: u32| (1..=k).map(|i| (i as f64).ln()).sum::<f64>();
        let terms: Vec<f64> = (c..=n)
            .map(|k| {
                ln_fact(n) - ln_fact(k) - ln_fact(n - k)
                    + k as f64 * p.ln()
                    + (n - k) as f64 * (1.0 - p).ln()
            })
            .collect();
        let m = terms.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        m + terms.iter().map(|t| (t - m).exp()).sum::<f64>().ln()
    }

    #[test]
    fn apt_cutoffs_follow_the_formula() {
        // C = 1 + CRITBINOM(W, 2^-H, 1 - alpha): the smallest C with
        // P(X >= C) <= alpha, and C - 1 must not qualify.
        let p = (2.0f64).powi(-(H_BITS_PER_WORD as i32));
        for (c, a) in [(APT_CUTOFF, 30.0f64), (APT_CUTOFF_PERMANENT, 60.0)] {
            let ln_alpha = -a * 2.0f64.ln();
            assert!(ln_tail(APT_WINDOW, p, c) <= ln_alpha, "C={c} alpha=2^-{a}");
            assert!(
                ln_tail(APT_WINDOW, p, c - 1) > ln_alpha,
                "C-1={} alpha=2^-{a}",
                c - 1
            );
        }
        assert_eq!(
            (APT_WINDOW, APT_CUTOFF, APT_CUTOFF_PERMANENT),
            (512, 16, 25)
        );
    }

    #[test]
    fn words_per_seed_cover_256_bits_plus_the_margin() {
        assert_eq!(WORDS_PER_SEED, 41);
        assert!(WORDS_PER_SEED as u32 * H_BITS_PER_WORD >= 256 + 65);
        assert!((WORDS_PER_SEED as u32 - 1) * H_BITS_PER_WORD < 256 + 65);
        assert_eq!(STARTUP_WORDS, 1024);
    }

    #[test]
    fn the_probe_takes_only_a_decoding_ccp_v3() {
        assert_eq!(check_function(0x1022, 0x1537, 0x10, 0x80, 0x0006), Ok(()));
        assert_eq!(check_function(0x1022, 0x1537, 0x10, 0x80, 0x0002), Ok(()));
        // Decode off: reported, never turned on.
        assert_eq!(
            check_function(0x1022, 0x1537, 0x10, 0x80, 0x0004),
            Err(CcpStatus::DecodeOff { command: 0x0004 })
        );
        // CCP-5a, another class, another vendor: not ours.
        assert_eq!(
            check_function(0x1022, 0x1456, 0x10, 0x80, 2),
            Err(CcpStatus::Absent)
        );
        assert_eq!(
            check_function(0x1022, 0x1537, 0x10, 0x00, 2),
            Err(CcpStatus::Absent)
        );
        assert_eq!(
            check_function(0x8086, 0x1537, 0x10, 0x80, 2),
            Err(CcpStatus::Absent)
        );
    }

    #[test]
    fn the_power_state_is_read_and_named_never_inferred() {
        // PMCSR bits 1:0 (PCI PM 1.2): 00 D0, 01 D1, 10 D2, 11 D3hot. Other
        // bits (PME_En, NoSoftReset, PME_Status) don't matter.
        assert_eq!(PMCSR_POWER_STATE, 0x0003);
        assert_eq!(check_power(None), Ok(()), "no PM capability: always D0");
        assert_eq!(check_power(Some(0x0000)), Ok(()));
        assert_eq!(check_power(Some(0x8108)), Ok(()), "D0 with PME bits set");
        assert_eq!(
            check_power(Some(0x0001)),
            Err(CcpStatus::NotD0 { state: 1 })
        );
        assert_eq!(
            check_power(Some(0x0002)),
            Err(CcpStatus::NotD0 { state: 2 })
        );
        assert_eq!(
            check_power(Some(0x0103)),
            Err(CcpStatus::NotD0 { state: 3 })
        );
        assert_eq!(
            CcpStatus::NotD0 { state: 3 }.to_string(),
            "not-d0 state=D3hot"
        );
        assert_eq!(CcpStatus::NotD0 { state: 1 }.to_string(), "not-d0 state=D1");
        assert!(CcpStatus::NotD0 { state: 2 }.retired());
    }

    #[test]
    fn the_line_before_the_first_read_names_the_function() {
        let line = ReadingLine {
            bus: 0,
            device: 8,
            function: 0,
            bar2: 0xfeb0_0000,
            command: 0x0006,
        };
        assert_eq!(
            line.to_string(),
            "rng: ccp reading 00:08.0 bar2=0xfeb00000 cmd=0x0006"
        );
    }

    #[test]
    fn the_queue_mask_must_show_a_queue() {
        assert_eq!(check_queues(0), Err(CcpStatus::QueuesDisabled { qmr: 0 }));
        assert_eq!(check_queues(u32::MAX), Err(CcpStatus::AllOnes));
        assert_eq!(check_queues(0x1f), Ok(()));
        assert_eq!(check_queues(0x1), Ok(()));
    }

    /// A word stream with no repeats: a 32-bit LCG (Numerical Recipes).
    fn lcg(seed: u32) -> impl FnMut() -> u32 {
        let mut x = seed;
        move || {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            x | 1 // never 0
        }
    }

    #[test]
    fn distinct_words_pass() {
        let mut h = WordHealth::new();
        let mut next = lcg(7);
        for _ in 0..100_000 {
            assert_eq!(h.insert(next()), Ok(()));
        }
        assert_eq!(h.rct_max, 1);
        assert!(h.apt_max <= 2);
    }

    #[test]
    fn rct_trips_at_5_and_9() {
        let mut h = WordHealth::new();
        for _ in 0..4 {
            assert_eq!(h.insert(0xabcd), Ok(()));
        }
        assert_eq!(h.insert(0x1234), Ok(()), "a different word resets the run");
        let mut h = WordHealth::new();
        for _ in 0..4 {
            h.insert(0xabcd).unwrap();
        }
        assert_eq!(
            h.insert(0xabcd),
            Err(HealthFailure::Rct {
                permanent: false,
                count: 5
            })
        );
        for n in 6..=8 {
            assert_eq!(
                h.insert(0xabcd),
                Err(HealthFailure::Rct {
                    permanent: false,
                    count: n
                })
            );
        }
        assert_eq!(
            h.insert(0xabcd),
            Err(HealthFailure::Rct {
                permanent: true,
                count: 9
            })
        );
    }

    #[test]
    fn apt_trips_at_16_and_25() {
        // The base word every other word (never twice in a row, so the RCT
        // stays quiet): the base's count reaches 16 at word 31.
        let mut h = WordHealth::new();
        let mut other = lcg(3);
        let mut out = Ok(());
        let mut n = 0;
        while out.is_ok() {
            n += 1;
            out = h.insert(if n % 2 == 1 { 0x5555 } else { other() });
        }
        assert_eq!(
            (n, out),
            (
                31,
                Err(HealthFailure::Apt {
                    permanent: false,
                    count: 16
                })
            )
        );
        // The same state goes on to the permanent cutoff (continuous testing).
        loop {
            n += 1;
            let r = h.insert(if n % 2 == 1 { 0x5555 } else { other() });
            if let Err(HealthFailure::Apt {
                permanent: true,
                count,
            }) = r
            {
                assert_eq!((n, count), (49, 25));
                break;
            }
        }
    }

    #[test]
    fn the_apt_window_restarts_after_512() {
        // 14 bases spread over a window (one every 37 words) never trip; the
        // next window starts its own count.
        let mut h = WordHealth::new();
        let mut other = lcg(11);
        for round in 0..4 {
            for i in 0..APT_WINDOW {
                let w = if i % 37 == 0 { 0x7777 } else { other() };
                assert_eq!(h.insert(w), Ok(()), "round {round} word {i}");
            }
        }
        assert!(h.apt_max < APT_CUTOFF);
    }

    #[test]
    fn draw_skips_up_to_11_zeros_and_stops_at_12() {
        let mut h = WordHealth::new();
        let mut words = lcg(5);
        let mut i = 0;
        // Eleven zeros before each word: still a full draw.
        let read = || {
            i += 1;
            if i % 12 == 0 { words() } else { 0 }
        };
        let mut kept = Vec::new();
        let mut waits = 0;
        assert_eq!(
            draw(read, || waits += 1, &mut h, 10, |w| kept.push(w)),
            CcpStatus::Ok
        );
        assert_eq!(kept.len(), 10);
        assert!(kept.iter().all(|&w| w != 0));
        assert_eq!(waits, 10 * 11, "one wait after every zero");
        // Twelve in a row: not ready after eleven waits, nothing kept.
        let mut h = WordHealth::new();
        let (mut kept, mut waits) = (0, 0);
        assert_eq!(
            draw(|| 0, || waits += 1, &mut h, 10, |_| kept += 1),
            CcpStatus::NotReady { zeros: 12 }
        );
        assert_eq!((kept, waits), (0, 11));
    }

    #[test]
    fn draw_stops_on_all_ones_and_on_a_health_failure() {
        let mut h = WordHealth::new();
        assert_eq!(
            draw(|| u32::MAX, || {}, &mut h, 4, |_| {}),
            CcpStatus::AllOnes
        );
        let mut h = WordHealth::new();
        let mut kept = 0;
        assert_eq!(
            draw(|| 0x5eed_5eed, || {}, &mut h, STARTUP_WORDS, |_| kept += 1),
            CcpStatus::Failed(HealthFailure::Rct {
                permanent: false,
                count: 5
            })
        );
        assert_eq!(
            kept, 4,
            "words before the failure were kept; the draw is not mixed in"
        );
        let mut h = WordHealth::new();
        assert_eq!(
            draw(lcg(9), || {}, &mut h, STARTUP_WORDS, |_| {}),
            CcpStatus::Ok
        );
        assert_eq!(h.words, STARTUP_WORDS as u64);
    }

    #[test]
    fn the_retry_wait_is_time_rounded_up_never_truncated() {
        // CP-80's cases: unknown rate, a sub-MHz rate, a non-integral MHz
        // rate, a common rate, and saturation.
        assert_eq!(ZERO_RETRY_US, 100);
        assert_eq!(retry_wait_cycles(0, 100), None);
        assert_eq!(retry_wait_cycles(500_000, 100), Some(50));
        assert_eq!(retry_wait_cycles(500_001, 100), Some(51));
        assert_eq!(retry_wait_cycles(2_399_999_999, 100), Some(240_000));
        assert_eq!(retry_wait_cycles(2_000_000_000, 100), Some(200_000));
        assert_eq!(retry_wait_cycles(1, 1), Some(1));
        assert_eq!(retry_wait_cycles(u64::MAX, u64::MAX), Some(u64::MAX));
    }

    #[test]
    fn only_ok_and_intermittent_failures_stay_in_service() {
        let intermittent = CcpStatus::Failed(HealthFailure::Apt {
            permanent: false,
            count: 16,
        });
        let permanent = CcpStatus::Failed(HealthFailure::Rct {
            permanent: true,
            count: 9,
        });
        assert!(!CcpStatus::Ok.retired());
        assert!(!intermittent.retired());
        for s in [
            permanent,
            CcpStatus::NotReady { zeros: 12 },
            CcpStatus::AllOnes,
            CcpStatus::Absent,
            CcpStatus::Disabled,
            CcpStatus::NoBar,
            CcpStatus::BarTooSmall { size: 8 },
            CcpStatus::NoClock,
            CcpStatus::DecodeOff { command: 0 },
            CcpStatus::QueuesDisabled { qmr: 0 },
        ] {
            assert!(s.retired(), "{s:?}");
        }
    }

    /// Every status the CCP can report, for the policy tables.
    fn every_status() -> Vec<CcpStatus> {
        vec![
            CcpStatus::Ok,
            CcpStatus::Disabled,
            CcpStatus::Absent,
            CcpStatus::DecodeOff { command: 0 },
            CcpStatus::NoBar,
            CcpStatus::BarTooSmall { size: 8 },
            CcpStatus::NoClock,
            CcpStatus::NotD0 { state: 3 },
            CcpStatus::QueuesDisabled { qmr: 0 },
            CcpStatus::AllOnes,
            CcpStatus::NotReady { zeros: 12 },
            CcpStatus::Failed(HealthFailure::Rct {
                permanent: false,
                count: 5,
            }),
            CcpStatus::Failed(HealthFailure::Apt {
                permanent: true,
                count: 25,
            }),
        ]
    }

    #[test]
    fn the_ccp_never_makes_a_failed_base_proceed() {
        // Relay 730 F1 and the PM's ruling: additive only. A reseed goes
        // ahead exactly when the base sources delivered, whatever the CCP did.
        assert!(!seed_with_ccp_ok(false, CcpStatus::Ok));
        for s in every_status() {
            assert!(!seed_with_ccp_ok(false, s), "{s:?} rescued a failed base");
            assert!(seed_with_ccp_ok(true, s), "{s:?} blocked a good base");
        }
    }

    #[test]
    fn only_an_ok_draw_is_mixed_in() {
        for s in every_status() {
            assert_eq!(ccp_words_mixed(s), s == CcpStatus::Ok, "{s:?}");
        }
    }

    #[test]
    fn an_undersized_bar_is_refused() {
        // Relay 729 item 1: BAR 2 must hold both registers (MAP_LEN bytes).
        assert_eq!(check_bar_size(None), Err(CcpStatus::NoBar));
        assert_eq!(
            check_bar_size(Some(8)),
            Err(CcpStatus::BarTooSmall { size: 8 })
        );
        assert_eq!(
            check_bar_size(Some(MAP_LEN as u64 - 1)),
            Err(CcpStatus::BarTooSmall { size: 15 })
        );
        assert_eq!(check_bar_size(Some(MAP_LEN as u64)), Ok(()));
        assert_eq!(check_bar_size(Some(0x2000)), Ok(()));
        assert_eq!(
            CcpStatus::BarTooSmall { size: 8 }.to_string(),
            "bar-too-small size=0x8"
        );
    }

    #[test]
    fn the_boot_line_words() {
        let line = |s: CcpStatus| s.to_string();
        assert_eq!(line(CcpStatus::Ok), "ok");
        assert_eq!(line(CcpStatus::Absent), "absent");
        assert_eq!(line(CcpStatus::Disabled), "disabled");
        assert_eq!(line(CcpStatus::NoBar), "no-bar");
        assert_eq!(line(CcpStatus::NoClock), "no-clock");
        assert_eq!(line(CcpStatus::AllOnes), "all-ones");
        assert_eq!(
            line(CcpStatus::DecodeOff { command: 0x0004 }),
            "decode-off cmd=0x0004"
        );
        assert_eq!(
            line(CcpStatus::QueuesDisabled { qmr: 0 }),
            "queues-disabled qmr=0x0"
        );
        assert_eq!(
            line(CcpStatus::NotReady { zeros: 12 }),
            "not-ready zeros=12"
        );
        assert_eq!(
            line(CcpStatus::Failed(HealthFailure::Rct {
                permanent: true,
                count: 9
            })),
            "FAIL rct-permanent count=9"
        );
        assert_eq!(
            line(CcpStatus::Failed(HealthFailure::Apt {
                permanent: false,
                count: 16
            })),
            "FAIL apt count=16"
        );
    }
}

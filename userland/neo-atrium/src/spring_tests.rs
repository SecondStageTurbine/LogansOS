// SPDX-License-Identifier: MPL-2.0
//! OT-127 I4a: the spring's KATs.
//!
//! The oracle values below were computed by
//! `docs/design/interface-2026-12-13/spring_oracle.py`, a different method
//! from the module's: `exp(A·dt)` by its Taylor series in 60-digit decimals,
//! not Flutter's closed form through `libm`, and integer steps in Python's
//! own arithmetic. They are typed here as numbers, never derived from the code
//! under test.

use crate::spring::{
    BLOOM, GENTLE, MAX_FRAMES, Motion, REST_U, REST_X, SNAPPY, SUB, Spring, SpringSpec,
};

const OVER: SpringSpec = SpringSpec {
    duration_ms: 400,
    bounce_permille: -300,
};

/// The oracle's Q30 frame matrices.
const ORACLE: [(SpringSpec, [i64; 4]); 4] = [
    (SNAPPY, [1021728826, 757360232, -92282048, 492991639]),
    (BLOOM, [1048263046, 878833086, -47592510, 700589678]),
    (GENTLE, [1059171727, 901781214, -27469827, 744390700]),
    (OVER, [1044789196, 747524435, -51234517, 485642226]),
];

/// Every kind of spring: critical (SNAPPY, GENTLE), under- (BLOOM) and
/// overdamped (OVER). The f64 closed form and the series agree to within
/// two Q30 units (2e-9): rounding, not a different spring.
#[test]
fn the_frame_matrix_is_the_oracles() {
    for (spec, want) in ORACLE {
        let got = Spring::new(spec).m;
        for i in 0..4 {
            assert!(
                (got[i] - want[i]).abs() <= 2,
                "{spec:?} m[{i}]: {} vs the oracle's {}",
                got[i],
                want[i]
            );
        }
    }
}

/// The integer step, on the oracle's own matrix, gives the oracle's own
/// frames exactly: 100 px from the target, at rest, 12 frames.
#[test]
fn the_integer_steps_are_the_oracles() {
    let want: [(SpringSpec, [(i64, i64); 12]); 2] = [
        (
            SNAPPY,
            [
                (24360, -2200),
                (21628, -3104),
                (18391, -3284),
                (15184, -3088),
                (12270, -2723),
                (9755, -2305),
                (7657, -1897),
                (5948, -1529),
                (4581, -1213),
                (3504, -951),
                (2663, -738),
                (2013, -568),
            ],
        ),
        (
            BLOOM,
            [
                (24993, -1135),
                (23471, -1848),
                (21402, -2246),
                (19056, -2414),
                (16628, -2420),
                (14253, -2316),
                (12019, -2143),
                (9980, -1931),
                (8163, -1702),
                (6576, -1472),
                (5215, -1252),
                (4067, -1048),
            ],
        ),
    ];
    for (spec, frames) in want {
        let m = ORACLE.iter().find(|(s, _)| *s == spec).unwrap().1;
        let spring = Spring { m };
        let (mut x, mut u) = (100 * SUB, 0);
        for (k, &f) in frames.iter().enumerate() {
            (x, u) = spring.step(x, u);
            assert_eq!((x, u), f, "{spec:?} frame {}", k + 1);
        }
    }
}

/// A retarget mid-flight keeps the value and the velocity: no jump, no
/// stop. Then it goes to the new target.
#[test]
fn a_new_target_redirects_from_where_it_is() {
    let mut m = Motion::at_rest(Spring::new(SNAPPY), 0);
    m.retarget(400 * SUB);
    for _ in 0..6 {
        m.step();
    }
    let (at, speed) = (m.value(), m.velocity());
    assert!(at > 0 && at < 400 * SUB && speed > 0, "{at} {speed}");
    m.retarget(-100 * SUB);
    assert_eq!((m.value(), m.velocity()), (at, speed), "continuous");
    let next = m.step();
    assert!(next > at, "still carried forward one frame: {next} vs {at}");
    for _ in 0..MAX_FRAMES {
        m.step();
    }
    assert_eq!(m.value(), -100 * SUB);
    assert!(m.at_rest_now());
}

#[test]
fn a_fling_adds_velocity_and_settles_back() {
    let mut m = Motion::at_rest(Spring::new(BLOOM), 50 * SUB);
    m.fling(20 * SUB);
    let first = m.step();
    assert!(first > 50 * SUB, "{first}");
    let mut n = 0;
    while !m.at_rest_now() {
        m.step();
        n += 1;
        assert!(n < 300, "settled");
    }
    assert_eq!(m.value(), 50 * SUB);
}

#[test]
fn a_jump_is_there_at_once_and_still() {
    let mut m = Motion::at_rest(Spring::new(GENTLE), 0);
    m.retarget(10 * SUB);
    m.step();
    m.jump(70 * SUB);
    assert_eq!(m.value(), 70 * SUB);
    assert!(m.at_rest_now());
    assert_eq!(m.step(), 70 * SUB);
}

/// Every named spring, from every start on a grid (±4000 px away, ±200 px a
/// frame), comes to rest at its target well inside the guard, and once at
/// rest it stays.
#[test]
fn named_springs_settle_well_inside_the_guard() {
    for spec in [SNAPPY, BLOOM, GENTLE, OVER] {
        let spring = Spring::new(spec);
        let mut worst = 0;
        for x in (-4000..=4000).step_by(250) {
            for u in (-200..=200).step_by(50) {
                let mut m = Motion::at_rest(spring, 0);
                m.retarget(-x * SUB);
                m.fling(u * SUB);
                let mut n = 0;
                while !m.at_rest_now() {
                    m.step();
                    n += 1;
                    assert!(n < 240, "{spec:?} from x={x} u={u}: not at rest by 4 s");
                }
                assert_eq!(m.value(), m.target());
                worst = worst.max(n);
            }
        }
        // A settle is a whole number of the spring's own durations, never
        // the guard.
        assert!(worst < MAX_FRAMES / 2, "{spec:?}: {worst}");
    }
}

/// A critically damped spring released at rest never overshoots its
/// target (by more than the rest band).
#[test]
fn a_critical_spring_from_rest_never_overshoots() {
    for spec in [SNAPPY, GENTLE] {
        for px in [1, 7, 100, 1000, 4000] {
            let mut m = Motion::at_rest(Spring::new(spec), px * SUB);
            m.retarget(0);
            while !m.at_rest_now() {
                let v = m.step();
                assert!(v >= -REST_X, "{spec:?} from {px}px: {v}");
            }
        }
    }
}

/// Rest is the band: inside it the value snaps, outside it moves.
#[test]
fn rest_is_a_quarter_pixel_and_a_sixteenth_a_frame() {
    assert_eq!((REST_X, REST_U), (64, 16));
    let mut m = Motion::at_rest(Spring::new(SNAPPY), 0);
    m.retarget(REST_X / 2);
    m.step();
    assert!(m.at_rest_now());
    assert_eq!(m.value(), REST_X / 2);
}

/// The bounce is clamped: past ±500 it is ±500.
#[test]
fn the_bounce_is_clamped() {
    let at = |b| {
        Spring::new(SpringSpec {
            duration_ms: 300,
            bounce_permille: b,
        })
    };
    assert_eq!(at(900), at(500));
    assert_eq!(at(-900), at(-500));
}

/// At bounce 0 the spring is critical; the f64 discriminant is a rounding
/// error from 0 there, so the module treats a near-zero one as critical (the
/// other forms divide by its root; without that GENTLE misses the oracle by
/// 6 Q30 units). The matrix is smooth
/// through bounce 0 for every duration from 50 ms to 2 s: it sits at the
/// midpoint of its neighbours a thousandth of a bounce either side, to within
/// 2^-18 (a blown-up division misses by far more).
#[test]
fn bounce_zero_is_smooth_for_every_duration() {
    for d in 50..=2000 {
        let at = |b| {
            Spring::new(SpringSpec {
                duration_ms: d,
                bounce_permille: b,
            })
            .m
        };
        let (lo, mid, hi) = (at(-1), at(0), at(1));
        for i in 0..4 {
            let off = (2 * mid[i] - lo[i] - hi[i]).abs();
            assert!(
                off <= 1 << 13,
                "{d} ms m[{i}]: {} {} {}",
                lo[i],
                mid[i],
                hi[i]
            );
        }
    }
}

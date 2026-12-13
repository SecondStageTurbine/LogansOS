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
    BLOOM, DURATION_MS, GENTLE, M_MAX, MAX_FRAMES, Motion, POS_MAX, REST_U, REST_X, SNAPPY, SUB,
    Spring, SpringSpec, U_MAX, X_MAX,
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
        let got = Spring::new(spec).matrix();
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
        let spring = Spring::from_q30(m);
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
            .matrix()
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

// Relay 919 items 2 and 3: the domain, and what each entry point does
// outside it.

/// Every spec in the domain (every duration from 16 ms to 10 s, bounce in
/// steps of 0.025, and the clamped extremes past both ends) has every matrix
/// entry within ±M_MAX. The largest seen is reported; it is about 1.0.
#[test]
fn every_spec_in_the_domain_has_a_bounded_matrix() {
    let mut worst = 0i64;
    let mut check = |d: u32, b: i32| {
        let m = Spring::new(SpringSpec {
            duration_ms: d,
            bounce_permille: b,
        })
        .matrix();
        for e in m {
            assert!(e.abs() <= M_MAX, "{d} ms {b}: {m:?}");
            worst = worst.max(e.abs());
        }
    };
    for d in DURATION_MS.0..=DURATION_MS.1 {
        for b in (-500..=500).step_by(25) {
            check(d, b);
        }
    }
    for d in [0, 1, 15, 10_001, u32::MAX] {
        for b in [i32::MIN, -501, 0, 501, i32::MAX] {
            check(d, b);
        }
    }
    // The real entries stay far inside the bound (about 1.0 in Q30).
    assert!(worst < (1 << 30) + (1 << 28), "{worst}");
}

/// At every corner of the domain, for the named springs and for the worst
/// matrices the type allows (every sign of ±M_MAX), the step equals the exact
/// i128 rounding and fits within 2^28: no overflow, no narrowing.
#[test]
fn steps_at_the_domain_corners_are_exact() {
    let mut springs: alloc::vec::Vec<Spring> =
        [SNAPPY, BLOOM, GENTLE, OVER].map(Spring::new).to_vec();
    for signs in 0..16u32 {
        let e = |i: u32| if signs >> i & 1 == 1 { M_MAX } else { -M_MAX };
        springs.push(Spring::from_q30([e(0), e(1), e(2), e(3)]));
    }
    let edges = |max: i64| [-max, -max + 1, -1, 0, 1, max - 1, max];
    for spring in springs {
        let m = spring.matrix();
        for x in edges(X_MAX) {
            for u in edges(U_MAX) {
                let exact = |a: i64, b: i64| {
                    (i128::from(a) * i128::from(x) + i128::from(b) * i128::from(u) + (1 << 29))
                        >> 30
                };
                let (want_x, want_u) = (exact(m[0], m[1]), exact(m[2], m[3]));
                assert!(want_x.abs() <= 1 << 28 && want_u.abs() <= 1 << 28);
                let got = spring.step_exact(x, u);
                assert_eq!((i128::from(got.0), i128::from(got.1)), (want_x, want_u));
            }
        }
    }
}

/// A hand-built matrix past the bound is clamped into it, so the reviewer's
/// input (every entry and both state values at i64::MIN) steps without
/// overflow, inside the domain.
#[test]
fn an_extreme_matrix_and_state_are_clamped() {
    let spring = Spring::from_q30([i64::MIN; 4]);
    assert_eq!(spring.matrix(), [-M_MAX; 4]);
    let (x, u) = spring.step(i64::MIN, i64::MIN);
    assert!(x.abs() <= X_MAX && u.abs() <= U_MAX, "{x} {u}");
    // The reviewer's second input: SNAPPY from i64::MAX.
    let (x, u) = Spring::new(SNAPPY).step(i64::MAX, i64::MAX);
    assert!(x.abs() <= X_MAX && u.abs() <= U_MAX, "{x} {u}");
}

/// Outside the domain every entry point clamps; nothing overflows.
#[test]
fn entry_points_clamp_outside_the_domain() {
    let spring = Spring::new(SNAPPY);
    let mut m = Motion::at_rest(spring, i64::MAX);
    assert_eq!(m.value(), POS_MAX, "at_rest clamps");
    // The reviewer's input: from i64::MAX to i64::MIN.
    m.retarget(i64::MIN);
    assert_eq!(m.target(), -POS_MAX, "retarget clamps the target");
    assert_eq!(m.value(), POS_MAX, "and keeps the value");
    for _ in 0..MAX_FRAMES {
        m.step();
    }
    assert_eq!(m.value(), -POS_MAX);
    // Repeated flings add until the velocity bound, then hold it.
    m.fling(i64::MAX);
    assert_eq!(m.velocity(), U_MAX);
    m.fling(1);
    assert_eq!(m.velocity(), U_MAX, "clamped, not wrapped");
    m.fling(-1);
    assert_eq!(m.velocity(), U_MAX - 1, "adds exactly inside the domain");
    m.fling(i64::MIN);
    assert_eq!(m.velocity(), -1);
    m.jump(i64::MIN);
    assert_eq!((m.value(), m.velocity()), (-POS_MAX, 0), "jump clamps");
    // Stepping at the edge with the largest velocity stays in the domain.
    m.fling(i64::MIN);
    for _ in 0..MAX_FRAMES {
        let v = m.step();
        assert!(v.abs() <= POS_MAX, "{v}");
        assert!(m.velocity().abs() <= U_MAX);
    }
}

/// Relay 932: the reviewer's input. At the position maximum with the
/// velocity maximum, one step would carry the value past the domain; it
/// stops at the edge instead, still. Every step of every named spring from
/// the domain's corners returns a value within ±POS_MAX.
#[test]
fn a_step_never_returns_a_value_past_the_domain() {
    let mut m = Motion::at_rest(Spring::new(SNAPPY), POS_MAX);
    m.fling(U_MAX);
    assert_eq!(m.step(), POS_MAX);
    assert_eq!(m.velocity(), 0, "stopped at the edge");
    for spec in [SNAPPY, BLOOM, GENTLE, OVER] {
        for (at, target, u) in [
            (POS_MAX, -POS_MAX, U_MAX),
            (POS_MAX, -POS_MAX, -U_MAX),
            (-POS_MAX, POS_MAX, U_MAX),
            (-POS_MAX, POS_MAX, -U_MAX),
            (POS_MAX, POS_MAX, U_MAX),
            (-POS_MAX, -POS_MAX, -U_MAX),
        ] {
            let mut m = Motion::at_rest(Spring::new(spec), at);
            m.retarget(target);
            m.fling(u);
            for _ in 0..MAX_FRAMES {
                let v = m.step();
                assert!(v.abs() <= POS_MAX, "{spec:?} {at} {target} {u}: {v}");
            }
            assert_eq!(m.value(), m.target());
        }
    }
}

// OT-127 I4b: the bloom.

use crate::layout::Rect;
use crate::motion::{self, Shape};
use crate::spring::{BLOOM_FRAME_BOUND, Bloom, OPEN};

/// The spring path's drawing at DM-1's weights is DM-1's, byte for byte:
/// for every frame of both bloom plans (12 Grow, 10 Shrink), the iris and the
/// frame equal DM-1's, on synthetic F and T planes.
#[test]
fn the_weighted_frame_at_dm1_weights_is_dm1s_frame() {
    let (w, h) = (64usize, 40usize);
    let from: alloc::vec::Vec<u32> = (0..w * h)
        .map(|i| (i as u32).wrapping_mul(2654435761))
        .collect();
    let to: alloc::vec::Vec<u32> = (0..w * h)
        .map(|i| (i as u32).wrapping_mul(40503) ^ 0x00FF_00FF)
        .collect();
    let anchor = Rect::new(20, 10, 8, 6);
    let rect = Rect::new(4, 3, 50, 30);
    for (shape, n) in [(Shape::Grow, 12), (Shape::Shrink, 10), (Shape::Dissolve, 6)] {
        for k in 1..=n {
            let a = motion::weight(k, n);
            let iris = motion::iris(shape, anchor, rect, k, n);
            assert_eq!(
                motion::iris_weighted(shape, anchor, rect, a),
                iris,
                "{shape:?} {k}/{n}"
            );
            let (mut dm1, mut ours) = (from.clone(), from.clone());
            motion::frame(&mut dm1, &from, &to, w, rect, shape, iris, k, n);
            motion::frame_weighted(&mut ours, &from, &to, w, rect, shape, iris, a);
            assert!(dm1 == ours, "{shape:?} frame {k}/{n}");
        }
    }
}

/// §3.2's table: a repeat is a no-op; a change retargets from where it is.
#[test]
fn bloom_requests_retarget_from_where_it_is() {
    let spring = Spring::new(BLOOM);
    let mut b = Bloom::opening(spring);
    assert!(b.opening_now());
    assert!(!b.request(true), "a second bloom while opening is a no-op");
    for _ in 0..4 {
        b.step();
    }
    let mid = b.weight();
    assert!(mid > 0 && mid < 256, "{mid}");
    assert!(b.request(false), "hiding mid-bloom retargets");
    assert_eq!(b.weight(), mid, "from where it is");
    assert_eq!(b.frames(), 0, "a new motion's count");
    assert!(!b.request(false), "a repeat is a no-op");
    let next = b.step();
    assert!(
        next >= mid,
        "the speed it had still carries it one frame: {next} {mid}"
    );
    assert!(b.request(true), "bloom again before rest");
    let mut n = 0;
    while !b.at_rest() {
        b.step();
        n += 1;
    }
    assert_eq!(b.weight(), 256);
    assert!(n <= BLOOM_FRAME_BOUND, "{n}");
}

/// The scenario's bound, from the stepper: a bloom rests in 38 frames, a
/// close started after 1..=39 frames of bloom in at most 39, both within
/// BLOOM_FRAME_BOUND; a close from open likewise.
#[test]
fn every_bloom_motion_rests_within_the_bound() {
    let spring = Spring::new(BLOOM);
    let rest = |mut b: Bloom| {
        let mut n = 0;
        while !b.at_rest() {
            b.step();
            n += 1;
            assert!(n <= 600);
        }
        (n, b.weight())
    };
    assert_eq!(rest(Bloom::opening(spring)), (38, 256));
    let (n, w) = rest(Bloom::closing(spring));
    assert!(n <= BLOOM_FRAME_BOUND && w == 0, "{n} {w}");
    let mut worst = 0;
    for k in 1..=39 {
        let mut b = Bloom::opening(spring);
        for _ in 0..k {
            b.step();
        }
        b.request(false);
        let (n, w) = rest(b);
        assert_eq!(w, 0, "closed after turning back at frame {k}");
        worst = worst.max(n);
    }
    assert!(worst <= 39, "{worst}");
    const { assert!(39 <= BLOOM_FRAME_BOUND) };
    assert_eq!(OPEN, 256 * SUB);
}

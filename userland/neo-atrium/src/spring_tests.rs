// SPDX-License-Identifier: MPL-2.0
//! KATs for the interruptible spring (OT-127 I4). The oracle is the closed
//! form of a critically damped spring, evaluated in floating point here,
//! independent of the stepper's integer matrix.

use crate::spring::{A11, A12, A21, A22, OMEGA_MILLI, Spring};

const W: f64 = OMEGA_MILLI as f64 / 1000.0;

/// The closed form: offset and velocity after `t` frames.
fn exact(x0: f64, v0: f64, t: f64) -> (f64, f64) {
    let e = libm::exp(-W * t);
    (
        e * ((1.0 + W * t) * x0 + t * v0),
        e * (-W * W * t * x0 + (1.0 - W * t) * v0),
    )
}

#[test]
fn the_frame_matrix_is_the_closed_form_at_one_frame() {
    let e = libm::exp(-W);
    let q = |v: f64| libm::round(v * 65536.0) as i64;
    assert_eq!(A11, q(e * (1.0 + W)));
    assert_eq!(A12, q(e));
    assert_eq!(A21, q(-W * W * e));
    assert_eq!(A22, q(e * (1.0 - W)));
}

/// From rest 1000 px away, every frame is within 1 px of the exact curve,
/// never overshoots, and it settles exactly on the target.
#[test]
fn a_move_follows_the_exact_curve_without_overshoot() {
    let mut s = Spring::at(0);
    s.set_target(1000);
    let mut frames = 0;
    let mut last = 0;
    while !s.settled() {
        frames += 1;
        let p = s.step();
        let (x, _) = exact(-1000.0, 0.0, frames as f64);
        let want = 1000.0 + x;
        assert!(
            (p as f64 - want).abs() <= 1.0,
            "frame {frames}: {p} vs {want:.2}"
        );
        assert!(p <= 1000, "overshoot at frame {frames}: {p}");
        assert!(p >= last, "moved backwards at frame {frames}");
        last = p;
        assert!(frames < 200, "never settled");
    }
    assert_eq!(s.position(), 1000);
    // The first frame the exact curve is within half a pixel and half a
    // pixel per frame of rest (frame 34 for this move).
    let settle = (1..200)
        .find(|&t| {
            let (x, v) = exact(-1000.0, 0.0, t as f64);
            x.abs() < 0.5 && v.abs() < 0.5
        })
        .unwrap();
    assert_eq!(settle, 34);
    assert_eq!(
        frames, settle,
        "the stepper settles when the exact curve does"
    );
}

/// Grabbed mid-flight: a new target keeps the position and the velocity, so
/// the frame after the retarget is no jump, and it then settles on the new
/// target.
#[test]
fn retargeting_mid_flight_keeps_position_and_velocity() {
    let mut s = Spring::at(0);
    s.set_target(1000);
    for _ in 0..5 {
        s.step();
    }
    let (pos, vel) = (s.position(), s.velocity_q16());
    s.set_target(200);
    assert_eq!(s.position(), pos, "retargeting moves nothing");
    assert_eq!(s.velocity_q16(), vel, "and keeps the velocity");
    let next = s.step();
    // Still moving forward this frame (the velocity carries it), by no more
    // than the speed it had.
    assert!(
        next >= pos && next - pos <= (vel >> 16) + 1,
        "{pos} -> {next}"
    );
    while !s.settled() {
        s.step();
    }
    assert_eq!(s.position(), 200);
}

#[test]
fn reduce_motion_jumps_to_the_target() {
    let mut s = Spring::at(10);
    s.set_target(-500);
    s.jump();
    assert!(s.settled());
    assert_eq!(s.position(), -500);
    assert_eq!(s.step(), -500);
}

#[test]
fn at_rest_it_stays_put() {
    let mut s = Spring::at(42);
    for _ in 0..100 {
        assert_eq!(s.step(), 42);
    }
    s.set_target(42);
    assert!(s.settled());
}

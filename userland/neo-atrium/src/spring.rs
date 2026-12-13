// SPDX-License-Identifier: MPL-2.0
//! OT-127 I4a: interruptible spring motion, stepped in integers
//! (`docs/THINK-2026-12-13-interface-i4a-springs.md`).
//!
//! A value moves toward its target like a damped spring: a new target, or a
//! fling, mid-flight redirects it from where it is and how fast it is going,
//! so nothing ever waits out a transition (the design language's
//! interruptibility, THINK-2026-07-10 "Interruptibility").
//!
//! **The math.** A spring of mass 1, stiffness `k` and damping `c`:
//! `x'' = -k·x - c·x'`, `x` the displacement from the target. `k` and `c`
//! come from a perceptual duration and bounce as Flutter's
//! `SpringDescription.withDurationAndBounce` gives them (BSD-3-Clause,
//! `packages/flutter/lib/src/physics/spring_simulation.dart`, master at
//! `e9c4dc6f4`, read 2026-12-13; the same as SwiftUI's
//! `spring(duration:bounce:)`): `k = 4π²/T²`, damping ratio `ζ = 1 − bounce`
//! for a positive bounce and `1/(bounce + 1)` otherwise, `c = 2ζ√k`. Its
//! closed-form solution (Flutter's `_CriticalSolution`,
//! `_OverdampedSolution`, `_UnderdampedSolution`, ported as math) is linear
//! in the start state, so one frame of it is a 2×2 matrix `M`:
//! `(x, u)` after one frame is `M·(x, u)`. [`Spring::new`] evaluates `M` once,
//! in `f64` through `libm` (identical on every host), and stores it in Q30.
//!
//! **The steps are integers.** Position is in 1/256 px ([`SUB`]), velocity in
//! 1/256 px per frame; a frame is `x' = ⌊(m00·x + m01·u + 2²⁹) / 2³⁰⌋` and
//! `u' = ⌊(m10·x + m11·u + 2²⁹) / 2³⁰⌋` (i128, so no product overflows).
//! The same start gives the same frames on every machine, and the test
//! oracle steps them independently.
//!
//! **Rest.** Once `|x| ≤` [`REST_X`] and `|u| ≤` [`REST_U`] the value snaps to
//! its target and stops; past [`MAX_FRAMES`] it snaps regardless (a guard the
//! named springs never reach, by test).
//!
//! **Pacing.** One step per 60 Hz frame (`motion::FRAME_NS`), as DM-1: a
//! slow frame delays the motion, it never skips a step.

/// Sub-pixel units per pixel.
pub const SUB: i64 = 256;
/// At rest within a quarter pixel of the target...
pub const REST_X: i64 = SUB / 4;
/// ...moving less than 1/16 px a frame.
pub const REST_U: i64 = SUB / 16;
/// Ten seconds at 60 Hz: the guard. No named spring gets near it.
pub const MAX_FRAMES: u32 = 600;
/// One frame, seconds (60 Hz, `motion::FRAME_NS`).
const DT: f64 = 1.0 / 60.0;
const Q: u32 = 30;

/// A spring's perceptual description (Flutter's and SwiftUI's).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpringSpec {
    /// About the time to settle; for a bouncy spring, its period. Positive.
    pub duration_ms: u32,
    /// Bounce, thousandths: 0 is critically damped, up to 500 bouncy, down to
    /// −500 sluggish. Clamped to that range.
    pub bounce_permille: i32,
}

/// Provisional, to be tuned by J.c. looking at frames (the I4 look).
/// Interactive motion that must feel immediate: a window following a drag's
/// release, a panel closing.
pub const SNAPPY: SpringSpec = SpringSpec {
    duration_ms: 300,
    bounce_permille: 0,
};
/// A bloom: the Lens opening, a Workfield arriving. A little overshoot.
pub const BLOOM: SpringSpec = SpringSpec {
    duration_ms: 450,
    bounce_permille: 150,
};
/// Ambient motion: nothing fast.
pub const GENTLE: SpringSpec = SpringSpec {
    duration_ms: 600,
    bounce_permille: 0,
};

/// One frame of a spring, Q30: `(x, u) ← M·(x, u)`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Spring {
    pub m: [i64; 4],
}

impl Spring {
    pub fn new(spec: SpringSpec) -> Self {
        let [x1, x2, v1, v2] = unit_responses(spec, DT);
        // Velocity per frame, u = v·dt: x' = x1·x + (x2/dt)·u, u' = (v1·dt)·x + v2·u.
        Self {
            m: [q30(x1), q30(x2 / DT), q30(v1 * DT), q30(v2)],
        }
    }

    /// One frame from `(x, u)`.
    pub fn step(&self, x: i64, u: i64) -> (i64, i64) {
        let half = 1i128 << (Q - 1);
        let row = |a: i64, b: i64| {
            ((i128::from(a) * i128::from(x) + i128::from(b) * i128::from(u) + half) >> Q) as i64
        };
        (row(self.m[0], self.m[1]), row(self.m[2], self.m[3]))
    }
}

fn q30(v: f64) -> i64 {
    libm::round(v * f64::from(1u32 << Q)) as i64
}

/// The spring's state after `t` seconds from `(1, 0)` and from `(0, 1)`
/// (position, velocity per second): `[x1, x2, v1, v2]`. Flutter's three
/// closed forms, by the sign of `c² − 4mk`.
fn unit_responses(spec: SpringSpec, t: f64) -> [f64; 4] {
    let (k, c) = constants(spec);
    // At bounce 0 (ζ = 1) the f64 discriminant is a rounding error from 0,
    // and the other two closed forms divide by its root: the cancellation
    // costs GENTLE 6 Q30 units against the oracle. Flutter compares with 0
    // exactly; within a relative 1e-9 it is critical here.
    let disc = c * c - 4.0 * k;
    let disc = if disc.abs() <= 4.0 * k * 1e-9 {
        0.0
    } else {
        disc
    };

    let solve = |x0: f64, v0: f64| -> (f64, f64) {
        if disc > 0.0 {
            let s = libm::sqrt(disc);
            let (r1, r2) = ((-c - s) / 2.0, (-c + s) / 2.0);
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let (e1, e2) = (libm::exp(r1 * t), libm::exp(r2 * t));
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        } else if disc < 0.0 {
            let w = libm::sqrt(4.0 * k - c * c) / 2.0;
            let r = -c / 2.0;
            let (c1, c2) = (x0, (v0 - r * x0) / w);
            let (e, cs, sn) = (libm::exp(r * t), libm::cos(w * t), libm::sin(w * t));
            (
                e * (c1 * cs + c2 * sn),
                e * (c2 * w * cs - c1 * w * sn) + r * e * (c2 * sn + c1 * cs),
            )
        } else {
            let r = -c / 2.0;
            let (c1, c2) = (x0, v0 - r * x0);
            let e = libm::exp(r * t);
            ((c1 + c2 * t) * e, r * (c1 + c2 * t) * e + c2 * e)
        }
    };
    let ((x1, v1), (x2, v2)) = (solve(1.0, 0.0), solve(0.0, 1.0));
    [x1, x2, v1, v2]
}

/// `(k, c)` for mass 1 (Flutter's `withDurationAndBounce`).
fn constants(spec: SpringSpec) -> (f64, f64) {
    let t = f64::from(spec.duration_ms.max(1)) / 1000.0;
    let pi = core::f64::consts::PI;
    let k = 4.0 * pi * pi / (t * t);
    let bounce = f64::from(spec.bounce_permille.clamp(-500, 500)) / 1000.0;
    let zeta = if bounce > 0.0 {
        1.0 - bounce
    } else {
        1.0 / (bounce + 1.0)
    };
    (k, zeta * 2.0 * libm::sqrt(k))
}

/// A value in motion toward a target, interruptible.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Motion {
    spring: Spring,
    target: i64,
    /// Displacement from the target and velocity, sub-pixel units.
    x: i64,
    u: i64,
    frames: u32,
}

impl Motion {
    /// At rest at `at` (sub-pixels).
    pub fn at_rest(spring: Spring, at: i64) -> Self {
        Self {
            spring,
            target: at,
            x: 0,
            u: 0,
            frames: 0,
        }
    }

    /// Where it is now.
    pub fn value(&self) -> i64 {
        self.target + self.x
    }

    /// Its velocity, sub-pixels per frame.
    pub fn velocity(&self) -> i64 {
        self.u
    }

    pub fn target(&self) -> i64 {
        self.target
    }

    pub fn at_rest_now(&self) -> bool {
        self.x == 0 && self.u == 0
    }

    /// Redirect toward `target` from where it is, at the speed it has: no
    /// jump, no stop (the interruption).
    pub fn retarget(&mut self, target: i64) {
        let at = self.value();
        self.target = target;
        self.x = at - target;
        self.frames = 0;
    }

    /// Add velocity (a fling's release), sub-pixels per frame.
    pub fn fling(&mut self, u: i64) {
        self.u = self.u.saturating_add(u);
        self.frames = 0;
    }

    /// Reduce Motion, or any cut: there at once, still.
    pub fn jump(&mut self, target: i64) {
        *self = Self::at_rest(self.spring, target);
    }

    /// One frame; returns the new value.
    pub fn step(&mut self) -> i64 {
        if self.at_rest_now() {
            return self.target;
        }
        let (x, u) = self.spring.step(self.x, self.u);
        self.frames += 1;
        if (x.abs() <= REST_X && u.abs() <= REST_U) || self.frames >= MAX_FRAMES {
            self.x = 0;
            self.u = 0;
        } else {
            self.x = x;
            self.u = u;
        }
        self.value()
    }
}

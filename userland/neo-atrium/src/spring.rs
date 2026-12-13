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
//! **The domain (relay 919).** A position (a target, a value) lies within
//! ±[`POS_MAX`] (2²⁴ sub-pixels: ±65 536 px, four times a 16K screen's width,
//! so any on-screen coordinate with room to spare); a displacement within
//! ±[`X_MAX`] (the distance between any two positions); a velocity within
//! ±[`U_MAX`] (2²⁴ a frame). Every public entry point clamps its argument into
//! the domain, and the step clamps its result into it, so nothing outside
//! is ever held: [`Motion::value`] is always within ±`POS_MAX` (a motion that
//! reaches the edge stops there, still). The matrix is private, built only by [`Spring::new`], and its
//! entries lie within ±[`M_MAX`] (2³², four in Q30; the real springs' are
//! within 1.1). Inside the domain the step cannot overflow or narrow: each
//! product is at most 2³²·2²⁵ = 2⁵⁷, their sum 2⁵⁸, and the result 2²⁸
//! (`steps_at_the_domain_corners_are_exact`).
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
/// The largest position, sub-pixels (65 536 px).
pub const POS_MAX: i64 = 1 << 24;
/// The largest displacement: between any two positions.
pub const X_MAX: i64 = 2 * POS_MAX;
/// The largest velocity, sub-pixels a frame.
pub const U_MAX: i64 = 1 << 24;
/// The largest matrix entry, Q30 (4.0).
pub const M_MAX: i64 = 1 << 32;
/// A spring's duration is clamped to this range, milliseconds.
pub const DURATION_MS: (u32, u32) = (16, 10_000);
/// One frame, seconds (60 Hz, `motion::FRAME_NS`).
const DT: f64 = 1.0 / 60.0;
const Q: u32 = 30;

/// A spring's perceptual description (Flutter's and SwiftUI's).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpringSpec {
    /// About the time to settle; for a bouncy spring, its period. Clamped to
    /// [`DURATION_MS`].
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
    /// Private: only [`Spring::new`] builds one, so every entry is within
    /// ±[`M_MAX`].
    m: [i64; 4],
}

impl Spring {
    pub fn new(spec: SpringSpec) -> Self {
        let [x1, x2, v1, v2] = unit_responses(spec, DT);
        // Velocity per frame, u = v·dt: x' = x1·x + (x2/dt)·u, u' = (v1·dt)·x + v2·u.
        Self::from_q30([q30(x1), q30(x2 / DT), q30(v1 * DT), q30(v2)])
    }

    /// A matrix from Q30 entries, each clamped to ±[`M_MAX`]. For the tests'
    /// oracle matrices; [`Spring::new`]'s entries are within the bound by
    /// test (`every_spec_in_the_domain_has_a_bounded_matrix`), so the clamp
    /// never changes them.
    pub(crate) fn from_q30(m: [i64; 4]) -> Self {
        Self {
            m: m.map(|e| e.clamp(-M_MAX, M_MAX)),
        }
    }

    pub fn matrix(&self) -> [i64; 4] {
        self.m
    }

    /// One frame from `(x, u)`, both clamped into the domain first, and the
    /// result clamped into it after.
    pub fn step(&self, x: i64, u: i64) -> (i64, i64) {
        let (x2, u2) = self.step_exact(x.clamp(-X_MAX, X_MAX), u.clamp(-U_MAX, U_MAX));
        (x2.clamp(-X_MAX, X_MAX), u2.clamp(-U_MAX, U_MAX))
    }

    /// The rounded products for an `(x, u)` inside the domain: no overflow,
    /// and a result that fits in i64 without narrowing (module docs).
    pub(crate) fn step_exact(&self, x: i64, u: i64) -> (i64, i64) {
        debug_assert!(x.abs() <= X_MAX && u.abs() <= U_MAX);
        let half = 1i128 << (Q - 1);
        let row = |a: i64, b: i64| {
            let r = (i128::from(a) * i128::from(x) + i128::from(b) * i128::from(u) + half) >> Q;
            // Never reached inside the domain (|r| <= 2^28, tested); kept
            // as a saturation so the WM can't fault on it.
            debug_assert!(r.abs() <= 1 << 28, "{r}");
            r.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
        };
        (row(self.m[0], self.m[1]), row(self.m[2], self.m[3]))
    }
}

fn q30(v: f64) -> i64 {
    // A non-finite or huge float saturates in `as`; `from_q30` bounds it.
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
    let t = f64::from(spec.duration_ms.clamp(DURATION_MS.0, DURATION_MS.1)) / 1000.0;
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
    /// `at` is clamped to ±[`POS_MAX`].
    pub fn at_rest(spring: Spring, at: i64) -> Self {
        Self {
            spring,
            target: at.clamp(-POS_MAX, POS_MAX),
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
    ///
    /// `target` is clamped to ±[`POS_MAX`]. The value is kept exactly unless it
    /// lies outside ±`POS_MAX` (an overshoot past the domain's edge); then it
    /// is clamped to the edge first.
    pub fn retarget(&mut self, target: i64) {
        let at = self.value().clamp(-POS_MAX, POS_MAX);
        let target = target.clamp(-POS_MAX, POS_MAX);
        self.target = target;
        self.x = at - target;
        self.frames = 0;
    }

    /// Add velocity (a fling's release), sub-pixels per frame. The sum is
    /// clamped to ±[`U_MAX`] (the argument first, so the sum can't overflow).
    pub fn fling(&mut self, u: i64) {
        self.u = (self.u + u.clamp(-U_MAX, U_MAX)).clamp(-U_MAX, U_MAX);
        self.frames = 0;
    }

    /// Reduce Motion, or any cut: there at once, still. `target` is clamped to
    /// ±[`POS_MAX`].
    pub fn jump(&mut self, target: i64) {
        *self = Self::at_rest(self.spring, target);
    }

    /// One frame; returns the new value, always within ±[`POS_MAX`] (a
    /// motion that reaches the edge stops there, its velocity zeroed).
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
            // Relay 932: the value stays within ±POS_MAX. A motion that
            // would carry it past the edge stops at the edge, still.
            let lo = -POS_MAX - self.target;
            let hi = POS_MAX - self.target;
            if x < lo || x > hi {
                self.x = x.clamp(lo, hi);
                self.u = 0;
            } else {
                self.x = x;
                self.u = u;
            }
        }
        self.value()
    }
}

/// OT-127 I4b: the Lens's openness in a bloom's scale: 0 closed, 256 open.
pub const OPEN: i64 = 256 * SUB;
/// OT-127 I4b: the most frames one spring motion of the Lens may take to
/// rest (the scenario's bound, relay 930): `BLOOM` rests in 38 from closed
/// and in at most 39 when it turns back mid-bloom.
pub const BLOOM_FRAME_BOUND: u32 = 60;

/// OT-127 I4b: a Lens bloom in flight (`docs/THINK-2026-12-13-interface-i4b-lens-spring.md`
/// §3.2). Every request is a retarget from where it is, at the speed it has.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bloom {
    motion: Motion,
    /// Frames since the last retarget (one motion's count).
    frames: u32,
}

impl Bloom {
    /// The Lens opening from closed.
    pub fn opening(spring: Spring) -> Self {
        let mut motion = Motion::at_rest(spring, 0);
        motion.retarget(OPEN);
        Self { motion, frames: 0 }
    }

    /// The Lens closing from open.
    pub fn closing(spring: Spring) -> Self {
        let mut motion = Motion::at_rest(spring, OPEN);
        motion.retarget(0);
        Self { motion, frames: 0 }
    }

    /// A request for the Lens shown (`true`) or hidden. The same as the
    /// current target is a no-op (`false`); a change retargets from the
    /// current scale and velocity, and starts a new motion's frame count.
    pub fn request(&mut self, shown: bool) -> bool {
        let target = if shown { OPEN } else { 0 };
        if self.motion.target() == target {
            return false;
        }
        self.motion.retarget(target);
        self.frames = 0;
        true
    }

    /// One frame; returns the weight (`0..=256`).
    pub fn step(&mut self) -> u32 {
        self.motion.step();
        self.frames += 1;
        self.weight()
    }

    /// The weight now: the scale, clamped to `0..=256` (an overshoot past
    /// open is open).
    pub fn weight(&self) -> u32 {
        (self.motion.value() / SUB).clamp(0, 256) as u32
    }

    /// Whether it is at rest at its target.
    pub fn at_rest(&self) -> bool {
        self.motion.at_rest_now()
    }

    /// Whether it is going to (or resting at) open.
    pub fn opening_now(&self) -> bool {
        self.motion.target() == OPEN
    }

    /// Frames since the last retarget.
    pub fn frames(&self) -> u32 {
        self.frames
    }
}

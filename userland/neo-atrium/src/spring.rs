// SPDX-License-Identifier: MPL-2.0
//! OT-127 I4: an interruptible spring for motion you can grab mid-flight
//! (`docs/THINK-2026-12-04-interface-gap-and-ladder.md` §2 I4).
//!
//! A critically damped spring (no overshoot) of angular frequency
//! [`OMEGA_MILLI`]/1000 radians per frame. For an offset `x` from the target
//! and a velocity `v`, the closed form after `t` frames is
//!
//! ```text
//! x(t) = e^{-ωt} · ((1 + ωt)·x₀ + t·v₀)
//! v(t) = e^{-ωt} · (−ω²t·x₀ + (1 − ωt)·v₀)
//! ```
//!
//! One frame (`t = 1`) is therefore a fixed 2×2 matrix, held here as Q16
//! integers ([`A11`]…[`A22`]), so every host steps the same frames. The KATs
//! recompute the matrix from the closed form and follow the exact curve
//! (the independent oracle, as `motion.rs` has one).
//!
//! **Interruptible.** [`Spring::set_target`] keeps the position and the
//! velocity, so retargeting mid-flight (a grab, a new destination) bends the
//! motion without a jump. **Reduce Motion** is [`Spring::jump`]: straight to
//! the target, no frames.
//!
//! **Range.** Positions and targets are clamped to ±[`MAX_POS`] pixels (far
//! past any screen, and inside i32). The offset and velocity are kept within
//! ±[`MAX_Q`] after every change, so each Q16 product stays below 2⁵⁴ and
//! nothing can reach `i64::MIN`. Over the whole range a move settles within
//! [`MAX_SETTLE_FRAMES`] frames (a KAT sweeps it).

/// ω = 0.3 rad per frame: about 20 frames (a third of a second at 60 Hz) to
/// settle from a full-screen move.
pub const OMEGA_MILLI: u32 = 300;
/// One frame of the spring, Q16: `[x', v'] = [[A11, A12], [A21, A22]]·[x, v]`.
pub const A11: i64 = 63_115;
pub const A12: i64 = 48_550;
pub const A21: i64 = -4_370;
pub const A22: i64 = 33_985;
const ONE: i64 = 1 << 16;
/// Settled when both the offset and the speed are under half a pixel.
const HALF_PX: i64 = ONE / 2;
/// The largest position or target, in pixels, either way.
pub const MAX_POS: i64 = 1 << 20;
/// The largest offset or velocity, Q16: the widest move in the range.
pub const MAX_Q: i64 = 2 * MAX_POS * ONE;
/// The most frames any move in the range takes to settle.
pub const MAX_SETTLE_FRAMES: u32 = 64;

fn clamp_pos(p: i64) -> i64 {
    p.clamp(-MAX_POS, MAX_POS)
}

fn clamp_q(q: i64) -> i64 {
    q.clamp(-MAX_Q, MAX_Q)
}

/// One axis of a spring-driven position, in pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Spring {
    target: i64,
    /// Offset from the target, Q16 pixels.
    x: i64,
    /// Velocity, Q16 pixels per frame.
    v: i64,
}

/// `(a·b + ½) >> 16`, rounding to nearest (ties away from zero).
const fn mul_q16(a: i64, b: i64) -> i64 {
    let p = a * b;
    if p >= 0 {
        (p + ONE / 2) >> 16
    } else {
        -((-p + ONE / 2) >> 16)
    }
}

impl Spring {
    /// At rest at `pos` (clamped to ±[`MAX_POS`]).
    pub fn at(pos: i64) -> Self {
        Self {
            target: clamp_pos(pos),
            x: 0,
            v: 0,
        }
    }

    /// Head for `target` (clamped to ±[`MAX_POS`]) from wherever it is now,
    /// keeping its velocity.
    pub fn set_target(&mut self, target: i64) {
        let target = clamp_pos(target);
        let pos = self.target * ONE + self.x;
        self.target = target;
        self.x = clamp_q(pos - target * ONE);
    }

    /// Reduce Motion: be at the target now.
    pub fn jump(&mut self) {
        self.x = 0;
        self.v = 0;
    }

    /// Advance one frame; the position to draw.
    pub fn step(&mut self) -> i64 {
        let (x, v) = (self.x, self.v);
        self.x = clamp_q(mul_q16(A11, x) + mul_q16(A12, v));
        self.v = clamp_q(mul_q16(A21, x) + mul_q16(A22, v));
        if self.x.abs() < HALF_PX && self.v.abs() < HALF_PX {
            self.x = 0;
            self.v = 0;
        }
        self.position()
    }

    /// The position to draw, rounded to the nearest pixel.
    pub fn position(&self) -> i64 {
        self.target + mul_q16(self.x, 1)
    }

    pub fn target(&self) -> i64 {
        self.target
    }

    /// Velocity, Q16 pixels per frame.
    pub fn velocity_q16(&self) -> i64 {
        self.v
    }

    pub fn settled(&self) -> bool {
        self.x == 0 && self.v == 0
    }
}

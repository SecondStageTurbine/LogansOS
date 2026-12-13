// SPDX-License-Identifier: MPL-2.0
//! OT-127 I3: Arthur's presence as the room's light
//! (`docs/THINK-2026-12-04-interface-gap-and-ladder.md` §2 I3; J.c.'s Q3: the
//! room's own light gathers where Arthur works, with a thread of light to
//! what he is touching).
//!
//! Honest liveness: the light follows only a **measured** channel the WM
//! receives from Arthur ([`Sample`]: tokens per second from the model, a
//! device wait, a capability check). With no sample it decays to rest; it
//! never rises on a timer. One light, one meaning: it is Arthur's and only
//! Arthur's (the interface THINK §6a keeps system and network state out of it).
//!
//! Brightening follows the design note of §6b: the light shifts from Electric
//! Blue toward cyan as it rises, and every step keeps primary text over it
//! legible ([`legible_at`]).
//!
//! The light is an additive layer over the room, outside the glass regions
//! the caller passes, so cached blurs are never recomputed. [`paint`] is a
//! pure function of the room's pixels and the level.

use crate::layout::Rect;
use crate::material::ELECTRIC_BLUE;

/// The full level.
pub const FULL: u32 = 255;
/// Tokens per second that reach the full level. A starting value, to be
/// tuned against Arthur's measured rate on the target hardware.
pub const TOKENS_FULL: u32 = 32;
/// Per frame, the light rises at most this much toward its target, and falls
/// at most this much toward rest. Rising is quicker than falling, so a burst
/// reads at once and a pause doesn't flicker.
pub const ATTACK: u32 = 32;
pub const DECAY: u32 = 8;
/// The cyan the light shifts toward as it brightens.
pub const CYAN: u32 = 0x0040_E0FF;
/// The light's peak added brightness, in 8-bit units, at the full level.
pub const PEAK: u32 = 70;
/// The thread's peak, added on top of the pool so it reads as a line of
/// light even where it crosses the pool. It runs above the windows, never
/// over text.
pub const THREAD_PEAK: u32 = 150;
/// The largest coordinate and radius the geometry takes, in pixels: far past
/// any screen. Larger values are clamped to it, so the squared distances
/// below stay well inside their integers (2·MAX² < 2³², and the thread's
/// cross terms are taken in i128).
pub const MAX_COORD: usize = 1 << 15;

/// What Arthur reported since the last frame (`None`: nothing).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sample {
    /// The model produced tokens at this rate.
    Tokens { per_s: u32 },
    /// Arthur is waiting on a device or a capability check: a low, steady
    /// light, so a wait reads as work, not as rest.
    Waiting,
}

/// The light's target for a sample: tokens map to the level by square root
/// (a slow answer still shows; a fast one doesn't saturate at once), a wait
/// to a quarter.
pub fn target(sample: Option<Sample>) -> u32 {
    match sample {
        None => 0,
        Some(Sample::Waiting) => FULL / 4,
        Some(Sample::Tokens { per_s }) => {
            let r = per_s.min(TOKENS_FULL);
            // isqrt(r / TOKENS_FULL) * FULL, in integers.
            let mut lo = 0u32;
            let mut hi = FULL;
            let want = r * FULL * FULL / TOKENS_FULL;
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if mid * mid <= want {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            lo
        }
    }
}

/// The light's state from frame to frame.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Presence {
    pub level: u32,
}

impl Presence {
    /// One frame: move toward this frame's target, no faster than
    /// [`ATTACK`] up or [`DECAY`] down.
    pub fn step(&mut self, sample: Option<Sample>) -> u32 {
        let t = target(sample);
        // A level set past FULL by hand counts as FULL.
        self.level = self.level.min(FULL);
        self.level = if t > self.level {
            (self.level + ATTACK).min(t)
        } else {
            self.level.saturating_sub(DECAY).max(t)
        };
        self.level
    }

    pub fn at_rest(&self) -> bool {
        self.level == 0
    }
}

/// The light's colour at `level`: Electric Blue at the bottom, shifting
/// toward cyan as it rises.
pub fn color(level: u32) -> u32 {
    let l = level.min(FULL);
    let ch = |shift: u32| {
        let a = (ELECTRIC_BLUE >> shift) & 0xFF;
        let b = (CYAN >> shift) & 0xFF;
        (a * (FULL - l) + b * l + FULL / 2) / FULL
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// Does primary text (`text`) stay legible over `room` with the light at
/// `level` added at full coverage? WCAG's 4.5:1 for body text.
pub fn legible_at(text: u32, room: u32, level: u32) -> bool {
    let level = level.min(FULL);
    let lit = add(room, color(level), level * PEAK / FULL);
    crate::contrast::ratio(text, lit) >= 4.5
}

/// `base` with `light` added at `amount` (8-bit units of each channel's
/// share), clamped.
fn add(base: u32, light: u32, amount: u32) -> u32 {
    let ch = |shift: u32| {
        let b = (base >> shift) & 0xFF;
        let l = (light >> shift) & 0xFF;
        (b + l * amount / 255).min(255)
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// Where the light gathers and what it reaches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Shape {
    /// The light's centre: where Arthur is working (his window's centre).
    pub centre: (usize, usize),
    /// Its radius.
    pub radius: usize,
    /// The thread to the surface Arthur is touching, if any.
    pub thread: Option<Thread>,
}

/// The thread of light, routed above the windows as I0's tethers are, so it
/// never runs under glass: up from the top edge of Arthur's window, across
/// at `over_y`, and down to the top edge of what he touches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Thread {
    /// The top-centre of Arthur's window.
    pub from: (usize, usize),
    /// The top-centre of the surface he touches.
    pub to: (usize, usize),
    /// The row the thread crosses at, above both tops.
    pub over_y: usize,
}

impl Thread {
    /// The thread's three segments.
    /// The thread's three segments, with every coordinate clamped to
    /// [`MAX_COORD`].
    pub fn segments(&self) -> [((i64, i64), (i64, i64)); 3] {
        let (fx, fy) = (coord(self.from.0), coord(self.from.1));
        let (tx, ty) = (coord(self.to.0), coord(self.to.1));
        let oy = coord(self.over_y);
        [
            ((fx, fy), (fx, oy)),
            ((fx, oy), (tx, oy)),
            ((tx, oy), (tx, ty)),
        ]
    }
}

/// `v` clamped to [`MAX_COORD`], as a signed coordinate.
fn coord(v: usize) -> i64 {
    v.min(MAX_COORD) as i64
}

/// The squared distance from `(px, py)` to the segment `a`-`b`, in pixels².
/// Every input is at most [`MAX_COORD`] (the callers clamp), so the plain
/// terms stay below 2³²; the cross terms, up to 2⁹³, are taken in i128.
fn dist2_to_segment(px: i64, py: i64, a: (i64, i64), b: (i64, i64)) -> i64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 == 0 {
        return (px - a.0).pow(2) + (py - a.1).pow(2);
    }
    let t = ((px - a.0) * dx + (py - a.1) * dy).clamp(0, len2);
    // The nearest point is a + t/len2 · (b - a); compare in len2 units.
    let (len2, t) = (len2 as i128, t as i128);
    let ex = (px - a.0) as i128 * len2 - t * dx as i128;
    let ey = (py - a.1) as i128 * len2 - t * dy as i128;
    ((ex * ex + ey * ey) / (len2 * len2)) as i64
}

/// How much of the light falls on `(x, y)`, 0..=255 at the full level: a
/// soft radial pool, plus a thin thread to what Arthur touches. Coordinates
/// and the radius are clamped to [`MAX_COORD`].
pub fn coverage(shape: &Shape, x: usize, y: usize) -> u32 {
    let (cx, cy) = (coord(shape.centre.0), coord(shape.centre.1));
    let (px, py) = (coord(x), coord(y));
    let d2 = (px - cx).pow(2) + (py - cy).pow(2);
    let r2 = coord(shape.radius).pow(2);
    let c = if r2 > 0 && d2 < r2 {
        let q = ((r2 - d2) * 255 / r2) as u32;
        q * q / 255
    } else {
        0
    };
    c.max(thread_coverage(shape, x, y))
}

/// The thread's own coverage at `(x, y)`: 200 on its line, falling to 0
/// two pixels off it.
pub fn thread_coverage(shape: &Shape, x: usize, y: usize) -> u32 {
    let Some(t) = shape.thread else {
        return 0;
    };
    let (px, py) = (coord(x), coord(y));
    t.segments()
        .iter()
        .map(|&(a, b)| dist2_to_segment(px, py, a, b))
        .min()
        .filter(|&d| d < 4)
        .map_or(0, |d| 200 - d as u32 * 40)
}

/// Add the light at `level` to `dst` over `room`, in `clip` (cut to the
/// whole rows both buffers hold), except inside
/// any of `glass` (the glass regions keep their cached pixels; their own
/// vibrancy shift is the WM's, outside this module).
#[allow(clippy::too_many_arguments)]
pub fn paint(
    dst: &mut [u32],
    stride: usize,
    room: &[u32],
    room_stride: usize,
    shape: &Shape,
    level: u32,
    glass: &[Rect],
    clip: Rect,
) {
    let level = level.min(FULL);
    let light = color(level);
    // Only whole rows both buffers hold: a caller's rect past either buffer
    // is cut to it, never indexed out of bounds.
    let rows = |len: usize, stride: usize| len.checked_div(stride).unwrap_or(0);
    let extent = Rect::new(
        0,
        0,
        stride.min(room_stride),
        rows(dst.len(), stride).min(rows(room.len(), room_stride)),
    );
    let clip = clip.intersect(&extent);
    for y in clip.y..clip.bottom() {
        for x in clip.x..clip.right() {
            let base = room[y * room_stride + x];
            let out = if level == 0 || glass.iter().any(|g| g.contains(x, y)) {
                base
            } else {
                let amount = (coverage(shape, x, y) * level / FULL * PEAK
                    + thread_coverage(shape, x, y) * level / FULL * THREAD_PEAK)
                    / 255;
                if amount == 0 {
                    base
                } else {
                    add(base, light, amount)
                }
            };
            dst[y * stride + x] = out;
        }
    }
}

/// OT-127 I3b-0 (`docs/THINK-2026-12-13-interface-i3b-presence-live.md` §3,
/// §5): what the WM measures of its own state this frame. Nothing here is
/// Arthur's word about himself except where the WM bounds it: `working` is
/// the WM's busy emblem, which Arthur's `OP_BUSY` starts and the WM ends
/// itself at his next commit.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WmInputs {
    /// Arthur is inside a generation: the WM shows his busy emblem.
    pub working: bool,
    /// Home is in front: the window view isn't shown, and nor is the light.
    pub home: bool,
    /// Reduce Motion: the busy emblem stays; there is no light.
    pub reduce_motion: bool,
}

/// I3b-0's sample: the waiting level while Arthur works in the window view,
/// nothing otherwise. Never a token rate (that is I3b-1's kernel counter).
pub fn wm_sample(inputs: WmInputs) -> Option<Sample> {
    (inputs.working && !inputs.home && !inputs.reduce_motion).then_some(Sample::Waiting)
}

/// One WM frame of the light. Home in front, or Reduce Motion, puts it out
/// at once (nothing animates); otherwise it steps toward [`wm_sample`].
pub fn advance(light: &mut Presence, inputs: WmInputs) -> u32 {
    if inputs.home || inputs.reduce_motion {
        light.level = 0;
        return 0;
    }
    light.step(wm_sample(inputs))
}

/// How far the pool reaches past the half-diagonal of Arthur's window.
pub const MARGIN: usize = 160;
/// How far above the higher of the two tops the thread crosses.
pub const THREAD_RISE: usize = 16;

/// Where the light falls: pooled on Arthur's window `frame`, with a thread
/// to `touched` (the turn's newest Workfield member, a stand-in for the
/// surface Arthur touches) when there is one. Returns the shape and every
/// pixel it can change, cut to `screen`: the pool's square and the thread's
/// box, each widened by the thread's two-pixel falloff.
pub fn layout(frame: Rect, touched: Option<Rect>, screen: Rect) -> (Shape, Rect) {
    let centre = (frame.x + frame.w / 2, frame.y + frame.h / 2);
    let (hw, hh) = ((frame.w / 2).min(MAX_COORD), (frame.h / 2).min(MAX_COORD));
    let radius = (isqrt(hw * hw + hh * hh) + MARGIN).min(MAX_COORD);
    let pool = Rect::new(
        centre.0.saturating_sub(radius),
        centre.1.saturating_sub(radius),
        2 * radius + 1,
        2 * radius + 1,
    );
    let thread = touched.map(|t| {
        let from = (frame.x + frame.w / 2, frame.y);
        let to = (t.x + t.w / 2, t.y);
        Thread {
            from,
            to,
            over_y: frame.y.min(t.y).saturating_sub(THREAD_RISE),
        }
    });
    let bounds = match thread {
        Some(t) => {
            let x0 = t.from.0.min(t.to.0).saturating_sub(2);
            let x1 = t.from.0.max(t.to.0) + 3;
            let y0 = t.over_y.saturating_sub(2);
            let y1 = t.from.1.max(t.to.1) + 3;
            pool.union(&Rect::new(x0, y0, x1 - x0, y1 - y0))
        }
        None => pool,
    };
    (
        Shape {
            centre,
            radius,
            thread,
        },
        bounds.intersect(&screen),
    )
}

/// ⌊√n⌋.
fn isqrt(n: usize) -> usize {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// OT-127 I3b-1: the light's target with Arthur's measured token rate:
/// working in the window view, at least the waiting level, brighter as the
/// rate rises; nothing otherwise. `per_s` is the WM's own measurement of the
/// kernel's decode counter ([`RateMeter`]); at 0 this is I3b-0's target.
pub fn wm_target(inputs: WmInputs, per_s: u32) -> u32 {
    match wm_sample(inputs) {
        None => 0,
        Some(waiting) => target(Some(waiting)).max(target(Some(Sample::Tokens { per_s }))),
    }
}

/// OT-127 I3b-1: one WM frame of the light with the measured rate. Home or
/// Reduce Motion puts it out at once, as [`advance`] does.
pub fn advance_rate(light: &mut Presence, inputs: WmInputs, per_s: u32) -> u32 {
    advance_to(light, inputs, wm_target(inputs, per_s))
}

/// One WM frame of the light toward `t` (a target from [`wm_target`],
/// perhaps held by [`hold_target`]). Home or Reduce Motion puts it out at
/// once, as [`advance`] does.
pub fn advance_to(light: &mut Presence, inputs: WmInputs, t: u32) -> u32 {
    if inputs.home || inputs.reduce_motion {
        light.level = 0;
        return 0;
    }
    light.level = light.level.min(FULL);
    light.level = if t > light.level {
        (light.level + ATTACK).min(t)
    } else {
        light.level.saturating_sub(DECAY).max(t)
    };
    light.level
}

/// How long the meter waits between rate measurements. Provisional: to be
/// tuned against the Zenbook's measured rate (relay 890 (8)).
pub const RATE_WINDOW_NS: u64 = 250_000_000;
/// With no new token for this long, the rate is 0: Arthur's activity is
/// lost, not jittering. Provisional: to be tuned against the Zenbook's
/// measured rate (relay 890 (8)).
pub const RATE_STALE_NS: u64 = 1_000_000_000;

/// OT-127 I3b-1: tokens per second, measured by the WM from the kernel's
/// decode counter and its own clock: a count difference over the observer's
/// time, never a rate anyone reports.
///
/// Relay 890 (6): a window with no new token is jitter, not a rate of 0.
/// At a few tokens a second a 250 ms window often holds none, and a meter
/// that read those as 0 flapped the light between two levels. So a
/// measurement is taken only once the counter has moved and a whole window
/// has passed; until then the last rate holds. The rate is 0 only when the
/// counter has not moved for [`RATE_STALE_NS`] (activity lost) or before the
/// first measurement.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RateMeter {
    /// The measurement baseline: the counter and the instant the current
    /// measurement started from.
    last: Option<(u64, u64)>,
    /// The counter at the previous read (relay 905): only a read above it
    /// is movement. Comparing with the baseline instead made every repeat
    /// of a moved count look like movement, and the rate went to 0 late.
    seen: u64,
    /// The instant the counter last moved.
    moved_ns: u64,
    per_s: u32,
}

impl RateMeter {
    /// Read `decoded` at `now_ns`; returns the rate. A counter that went
    /// backwards (another process behind the same handle, or a fault) starts
    /// the meter over at 0.
    pub fn observe(&mut self, decoded: u64, now_ns: u64) -> u32 {
        let Some((d0, t0)) = self.last else {
            self.last = Some((decoded, now_ns));
            self.seen = decoded;
            self.moved_ns = now_ns;
            return 0;
        };
        if decoded < self.seen || now_ns < t0 {
            *self = Self::default();
            return self.observe(decoded, now_ns);
        }
        if decoded > self.seen {
            self.seen = decoded;
            self.moved_ns = now_ns;
        } else if now_ns.saturating_sub(self.moved_ns) >= RATE_STALE_NS {
            // Lost: 0, and the next measurement starts from now, so the
            // idle time never dilutes the rate when tokens resume.
            self.per_s = 0;
            self.last = Some((decoded, now_ns));
            return 0;
        }
        let dt = now_ns - t0;
        if decoded > d0 && dt >= RATE_WINDOW_NS {
            let per_s = (decoded - d0).saturating_mul(1_000_000_000) / dt;
            self.per_s = per_s.min(u64::from(u32::MAX)) as u32;
            self.last = Some((decoded, now_ns));
        }
        self.per_s
    }

    pub fn per_s(&self) -> u32 {
        self.per_s
    }
}

/// How long the light keeps a target before it follows a changed rate.
/// Provisional: to be tuned against the Zenbook's measured rate (relay 890
/// (8)). It replaces r1's level step (`HOLD_STEP`, 24), which could keep the
/// light one rate step above waiting for good (relay 890 (6)).
pub const HOLD_NS: u64 = 1_000_000_000;

/// The light's held target ([`hold_target`]).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Hold {
    pub target: u32,
    /// When `target` was adopted.
    pub since_ns: u64,
}

/// OT-127 I3b-1: the target the light steps toward, held against a rate
/// that changes faster than a person can read. A level change repaints the
/// whole pool, and a target that moved every few frames starved the busy
/// emblem (`desktop_presence_rate_boot`'s first run: 70 presents of 359
/// due). So a changed rate is followed at most once per [`HOLD_NS`].
///
/// Three changes follow at once, never held: going out (`target` 0), coming
/// on (from 0), and lost activity (`per_s` 0, the meter's stale rule), so
/// the light is never left above waiting once the measured rate is 0
/// (relay 890 (6)).
pub fn hold_target(held: &mut Hold, target: u32, per_s: u32, now_ns: u64) -> u32 {
    let at_once = target == 0 || held.target == 0 || per_s == 0;
    let due = now_ns.saturating_sub(held.since_ns) >= HOLD_NS;
    if target != held.target && (at_once || due) {
        *held = Hold {
            target,
            since_ns: now_ns,
        };
    }
    held.target
}

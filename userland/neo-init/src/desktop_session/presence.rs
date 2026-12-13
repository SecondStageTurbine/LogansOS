// SPDX-License-Identifier: MPL-2.0
//! OT-127 I3b-0: Arthur's presence as the room's light, from what the WM
//! measures itself (`docs/THINK-2026-12-13-interface-i3b-presence-live.md`
//! §3, §5). The light's math and geometry are `neo_atrium::presence`; this
//! module feeds it the WM's own state once a frame and keeps the lit room.
//!
//! - **Input:** Arthur is working while the WM shows his busy emblem (his
//!   `OP_BUSY` starts it; the WM ends it itself at his next commit). Home in
//!   front, or Reduce Motion, puts the light out at once. No token rate yet:
//!   that is I3b-1's kernel counter.
//! - **Where:** a pool on Arthur's window, under every window (it lights the
//!   room, never a window's pixels), outside the craft bar, the Spine and the
//!   Workfield's text; with `desktop-workfield`, a thread to the Lens while
//!   the turn's Workfield shows it.
//! - **How:** `lit` is the base plane with the light added, inside `bounds`
//!   only; [`Scene::compose`] lays it over the base as one opaque layer, so
//!   nothing else in the compose changes. Every compose refreshes the lit
//!   pixels it covers from the base first, so a repainted base can't show
//!   through stale light.
//! - **Frames:** once every [`FRAME_NS`] while the level moves (rising or
//!   decaying), none while it holds; the park's deadline includes the next
//!   frame (CP-14: the light never stalls mid-decay).

use super::{Line, Rect, Scene, atrium_rect, monotonic_ns, wm_rect};
use alloc::vec::Vec;
use neo_atrium::presence::{self as light, Presence, WmInputs};

/// The light's frame period: 30 a second.
pub const FRAME_NS: u64 = 33_333_333;
/// A frame line is logged at most once in this many frames (and at every
/// change of the working state, and at rest).
const LOG_EVERY: u64 = 8;

#[derive(Default)]
pub struct State {
    light: Presence,
    /// The base plane with the light added, inside `bounds` (stride: the
    /// screen's width); allocated at the first lit frame.
    pub(super) lit: Vec<u32>,
    /// What the light covers now (empty at rest).
    bounds: Rect,
    /// The next frame's instant while the level moves (`u64::MAX` while
    /// it holds; 0 before the first frame).
    next_ns: u64,
    frames: u64,
    was_working: bool,
    /// OT-127 I3b-1: Arthur's process (the WM's handle, with INSPECT), while
    /// his session lasts; the kernel's decode counter is read through it.
    #[cfg(feature = "desktop-presence-rate")]
    arthur: Option<libneo::ProcessHandle>,
    /// OT-127 I3b-1: his token rate, measured with the WM's clock.
    #[cfg(feature = "desktop-presence-rate")]
    meter: light::RateMeter,
    /// The last v2 read, for the log: `None` before one, `Some(Err)` for a
    /// failed read. The boot test reads these (relay 890 (7)).
    #[cfg(feature = "desktop-presence-rate")]
    read: Option<Result<libneo::ProcessSnapshotV2, i64>>,
    /// The target the light steps toward, held against a rate that changes
    /// faster than a person can read (`presence::hold_target`).
    held: light::Hold,
    /// The last frame's instant, whether the level was still moving after
    /// it, and the longest gap between two frames of a moving level since
    /// the last rest (the boot test's frame-pace witness, CP-14).
    last_frame_ns: u64,
    moving: bool,
    max_gap_ns: u64,
    /// The longest a park overslept its deadline while the level moved:
    /// CP-14's own measure (a park that ignored the light's deadline sleeps
    /// until some other event). A long frame gap with no oversleep is the WM
    /// not being scheduled (other threads on every CPU), not a lost wakeup.
    max_overslept_ns: u64,
}

/// OT-127 I3b-1: while Arthur works, the counter is read this often even
/// when the light holds (a steady light takes no other frames).
#[cfg(feature = "desktop-presence-rate")]
const RATE_READ_NS: u64 = light::RATE_WINDOW_NS;

impl Scene {
    /// OT-127 I3b-1: whose decode counter the light reads: Arthur's process
    /// from his `connect` to his session's end (`None`).
    #[cfg(feature = "desktop-presence-rate")]
    pub(super) fn presence_watch(&mut self, arthur: Option<libneo::ProcessHandle>) {
        self.presence.arthur = arthur;
        self.presence.meter = light::RateMeter::default();
        self.presence.read = None;
    }

    /// OT-127 I3b-1: Arthur's token rate now, read from the kernel's counter
    /// (`SYS_INSPECT` v2) while he works; 0 otherwise, or when the read
    /// fails (no handle, a kernel without `inference-progress` reads 0).
    #[cfg(feature = "desktop-presence-rate")]
    fn presence_rate(&mut self, working: bool, now: u64) -> u32 {
        let read = match (working, self.presence.arthur) {
            (true, Some(h)) => Some(libneo::sys_inspect_v2(h)),
            _ => None,
        };
        if read.is_some() {
            self.presence.read = read;
        }
        match read {
            Some(Ok(snap)) => self.presence.meter.observe(snap.decoded, now),
            _ => {
                self.presence.meter = light::RateMeter::default();
                0
            }
        }
    }

    /// OT-127 I3b-1 (relay 890 (7)): the last v2 read, for the frame line:
    /// whether it succeeded, the counter and phase, whether the v2 tail
    /// (`decoded`, `infer_phase` and the padding) was all zero, and whether
    /// its v1 part equals a v1 read of the same process (`version` aside).
    #[cfg(feature = "desktop-presence-rate")]
    fn presence_read_witness(&self) -> Option<(bool, u64, u32, bool, bool)> {
        let read = self.presence.read?;
        let Ok(snap) = read else {
            return Some((false, 0, 0, false, false));
        };
        let tail0 =
            snap._align == 0 && snap.decoded == 0 && snap.infer_phase == 0 && snap._pad == 0;
        let v1eq = self.presence.arthur.is_some_and(|h| {
            libneo::sys_inspect(h).is_ok_and(|v1| {
                let mut v2_part = snap.v1;
                v2_part.version = v1.version;
                snap.v1.version == 2 && v1.version == 1 && v2_part == v1
            })
        });
        Some((true, snap.decoded, snap.infer_phase, tail0, v1eq))
    }

    /// This frame's inputs, from the WM's own state.
    fn presence_inputs(&self) -> WmInputs {
        WmInputs {
            working: self.busy.is_some(),
            home: self.home.is_some(),
            reduce_motion: self.presence_reduced(),
        }
    }

    fn presence_reduced(&self) -> bool {
        #[cfg(feature = "desktop-motion")]
        {
            self.motion_profile != neo_atrium::motion::Profile::Full
        }
        #[cfg(not(feature = "desktop-motion"))]
        {
            false
        }
    }

    /// The turn the light belongs to, for the log (0 without I0's turns).
    fn presence_turn(&self) -> u64 {
        #[cfg(feature = "desktop-workfield")]
        {
            u64::from(self.turn.number)
        }
        #[cfg(not(feature = "desktop-workfield"))]
        {
            0
        }
    }

    /// The turn's newest Workfield member other than Arthur, while its
    /// Workfield shows: the Lens (I0's only other member).
    fn presence_touched(&self) -> Option<neo_atrium::Rect> {
        #[cfg(feature = "desktop-workfield")]
        {
            self.chrome.workfield_geometry()?;
            if !self.chrome.lens_shown() {
                return None;
            }
            Some(self.chrome.layout.lens?.frame)
        }
        #[cfg(not(feature = "desktop-workfield"))]
        {
            None
        }
    }

    /// Where the light may not fall: the craft bar, the Spine, Arthur's
    /// frame (title band included), the Lens's frame, and the Workfield's
    /// heading and trail (its text).
    fn presence_glass(&self) -> Vec<neo_atrium::Rect> {
        let l = &self.chrome.layout;
        #[cfg_attr(
            not(any(feature = "desktop-lens", feature = "desktop-workfield")),
            allow(unused_mut)
        )]
        let mut glass = alloc::vec![l.bar, l.spine, l.frame];
        #[cfg(feature = "desktop-lens")]
        if let Some(lens) = l.lens {
            glass.push(lens.frame);
        }
        #[cfg(feature = "desktop-workfield")]
        if let Some(g) = self.chrome.workfield_geometry() {
            glass.push(g.heading);
            glass.push(g.trail);
        }
        glass
    }

    /// The light's next frame, if one is due: while the level is moving, one
    /// every [`FRAME_NS`]; at once when Arthur starts or stops working, or
    /// when the window under a lit pool moves. A steady light (risen to its
    /// waiting level, or at rest) takes no frames, so the WM doesn't wake
    /// for it while Arthur generates. Presents only what changed.
    pub(super) fn presence_tick(&mut self) -> Result<(), i32> {
        let inputs = self.presence_inputs();
        let lit = !self.presence.light.at_rest();
        if !lit && !inputs.working && !self.presence.was_working {
            return Ok(());
        }
        let screen = atrium_rect(self.geo.screen);
        let (_, laid) = light::layout(self.chrome.layout.frame, self.presence_touched(), screen);
        let laid = wm_rect(laid);
        let now = monotonic_ns();
        let due = now >= self.presence.next_ns
            || inputs.working != self.presence.was_working
            || (lit && laid != self.presence.bounds);
        if !due {
            return Ok(());
        }
        let turn = self.presence_turn();
        if self.presence.moving {
            let gap = now.saturating_sub(self.presence.last_frame_ns);
            self.presence.max_gap_ns = self.presence.max_gap_ns.max(gap);
            if gap > 2 * FRAME_NS {
                Line::new()
                    .s(b"PRESENCE late gap_ms=")
                    .n(gap / 1_000_000)
                    .s(b" level=")
                    .n(u64::from(self.presence.light.level))
                    .s(b" working=")
                    .n(u64::from(inputs.working))
                    .s(b"\n")
                    .emit();
            }
        }
        self.presence.last_frame_ns = now;
        let before = self.presence.light.level;
        #[cfg(feature = "desktop-presence-rate")]
        let per_s = self.presence_rate(inputs.working, now);
        #[cfg(not(feature = "desktop-presence-rate"))]
        let per_s = 0;
        let goal = light::hold_target(
            &mut self.presence.held,
            light::wm_target(inputs, per_s),
            per_s,
            now,
        );
        let level = light::advance_to(&mut self.presence.light, inputs, goal);
        let bounds = if level == 0 { Rect::default() } else { laid };
        let damage = if level == before && bounds == self.presence.bounds {
            Rect::default()
        } else {
            self.presence.bounds.union(&bounds)
        };
        self.presence.bounds = bounds;
        self.presence.frames += 1;
        let changed = inputs.working != self.presence.was_working;
        self.presence.was_working = inputs.working;
        let goal = if inputs.home || inputs.reduce_motion {
            0
        } else {
            goal
        };
        self.presence.moving = level != goal;
        self.presence.next_ns = if level != goal {
            now.saturating_add(FRAME_NS)
        } else {
            u64::MAX
        };
        // OT-127 I3b-1: while Arthur works, the counter is read even when the
        // light holds, so a change of rate moves it.
        #[cfg(feature = "desktop-presence-rate")]
        if inputs.working && self.presence.arthur.is_some() {
            self.presence.next_ns = self.presence.next_ns.min(now.saturating_add(RATE_READ_NS));
        }
        if !damage.is_empty() && self.home.is_none() {
            self.present(true, damage).map_err(|code| 130 + code)?;
        }
        if level == 0 && before > 0 {
            Line::new()
                .s(b"PRESENCE rest turn=")
                .n(turn)
                .s(b" max_gap_ms=")
                .n(core::mem::take(&mut self.presence.max_gap_ns) / 1_000_000)
                .s(b" max_overslept_ms=")
                .n(core::mem::take(&mut self.presence.max_overslept_ns) / 1_000_000)
                .s(b"\n")
                .emit();
        } else if level > 0
            && (changed
                || (level == goal && level != before)
                || self.presence.frames.is_multiple_of(LOG_EVERY))
        {
            let line = Line::new()
                .s(b"PRESENCE frame turn=")
                .n(turn)
                .s(b" working=")
                .n(u64::from(inputs.working))
                .s(b" level=")
                .n(u64::from(level))
                .s(b" lit_px=")
                .n(self.presence_lit_px());
            #[cfg(feature = "desktop-presence-rate")]
            let line = match self.presence_read_witness() {
                Some((ok, decoded, phase, tail0, v1eq)) => line
                    .s(if ok { b" v2=ok" } else { b" v2=err" })
                    .s(b" decoded=")
                    .n(decoded)
                    .s(b" phase=")
                    .n(u64::from(phase))
                    .s(b" tail0=")
                    .n(u64::from(tail0))
                    .s(b" v1eq=")
                    .n(u64::from(v1eq))
                    .s(b" per_s=")
                    .n(u64::from(per_s)),
                None => line.s(b" v2=none per_s=").n(u64::from(per_s)),
            };
            // The pixel witness: one point of the room the light falls on,
            // its base and its lit value (the boot test reads the same point
            // of the mid-answer capture). A frame line carries it only when
            // that point exists: the light lit, and the point (16 px left of
            // Arthur's focus glow, at his window's middle height) on the
            // screen, inside the light's bounds and outside its glass. With
            // Arthur's window near the screen's left edge a line has none;
            // `desktop_presence_boot`'s layout always has one, and its check
            // requires it on every lit line.
            let line = match self.presence_probe() {
                Some((x, y, base, lit)) => line
                    .s(b" probe=")
                    .n(x as u64)
                    .s(b",")
                    .n(y as u64)
                    .s(b" base=")
                    .n(u64::from(base))
                    .s(b" lit=")
                    .n(u64::from(lit)),
                None => line,
            };
            line.s(b"\n").emit();
        }
        Ok(())
    }

    /// Put the light out now (Home takes the screen): level 0, no frames
    /// due; returns what it lit, for the caller to recompose.
    pub(super) fn presence_out(&mut self) -> Rect {
        let lit = core::mem::take(&mut self.presence.bounds);
        let was_lit = !self.presence.light.at_rest();
        self.presence.light.level = 0;
        self.presence.next_ns = u64::MAX;
        self.presence.was_working = false;
        self.presence.moving = false;
        if was_lit {
            Line::new()
                .s(b"PRESENCE rest turn=")
                .n(self.presence_turn())
                .s(b" max_gap_ms=")
                .n(core::mem::take(&mut self.presence.max_gap_ns) / 1_000_000)
                .s(b" max_overslept_ms=")
                .n(core::mem::take(&mut self.presence.max_overslept_ns) / 1_000_000)
                .s(b" by=home\n")
                .emit();
        }
        lit
    }

    /// After a park that began at `start`: while the level moved, how far
    /// past the light's own frame instant the WM woke (CP-14's witness). It
    /// is measured against the light's due time, not the deadline the park
    /// was handed, so a deadline the light failed to pass on is caught too;
    /// a moving level with no frame due counts the whole park.
    #[cfg_attr(not(feature = "desktop-park"), allow(dead_code))]
    pub(super) fn presence_parked(&mut self, start: u64) {
        if !self.presence.moving {
            return;
        }
        let now = monotonic_ns();
        let due = match self.presence.next_ns {
            u64::MAX => start,
            due => due.max(start),
        };
        let over = now.saturating_sub(due);
        self.presence.max_overslept_ns = self.presence.max_overslept_ns.max(over);
    }

    /// The instant of the light's next frame (`u64::MAX`: none due; a
    /// change of input wakes the loop by itself: the emblem starts and ends
    /// on Arthur's messages).
    #[cfg_attr(not(feature = "desktop-park"), allow(dead_code))]
    pub(super) fn presence_deadline(&self) -> u64 {
        self.presence.next_ns
    }

    /// Refresh the lit room inside `damage` from the base plane, so the
    /// compose that follows lays fresh light over it. At rest, nothing.
    pub(super) fn presence_refresh(&mut self, damage: Rect) {
        let clip = self.presence.bounds.intersect(&damage);
        if self.presence.light.at_rest() || clip.is_empty() {
            return;
        }
        let screen = self.geo.screen;
        let need = screen.w * screen.h;
        if self.presence.lit.len() != need {
            self.presence.lit = alloc::vec![0; need];
        }
        let (shape, _) = light::layout(
            self.chrome.layout.frame,
            self.presence_touched(),
            atrium_rect(screen),
        );
        let glass = self.presence_glass();
        light::paint(
            &mut self.presence.lit,
            screen.w,
            self.base.slice(),
            screen.w,
            &shape,
            self.presence.light.level,
            &glass,
            atrium_rect(clip),
        );
    }

    /// The lit room's layer: its rect and where its pixels start in `lit`
    /// (stride: the screen's width). At rest, or with Home in front, none.
    /// The compose slices `self.presence.lit` itself, so it borrows only
    /// that field.
    pub(super) fn presence_layer(&self) -> Option<(Rect, usize)> {
        let s = &self.presence;
        if s.light.at_rest() || s.bounds.is_empty() || self.home.is_some() {
            return None;
        }
        let b = s.bounds;
        Some((b, b.y * self.geo.screen.w + b.x))
    }

    /// The boot test's pixel witness: a point of the room left of Arthur's
    /// focus glow (so no other layer covers it), at his window's middle
    /// height, inside the light's bounds and outside its glass; with its
    /// base and lit values. `None` at rest or when no such point is on the
    /// screen.
    fn presence_probe(&self) -> Option<(usize, usize, u32, u32)> {
        let s = &self.presence;
        if s.light.at_rest() || s.lit.is_empty() {
            return None;
        }
        let l = &self.chrome.layout;
        let x = l.glow.x.checked_sub(16)?;
        let y = l.frame.y + l.frame.h / 2;
        if !s.bounds.contains(x, y) || self.presence_glass().iter().any(|g| g.contains(x, y)) {
            return None;
        }
        let i = y * self.geo.screen.w + x;
        Some((x, y, self.base.slice()[i], s.lit[i]))
    }

    /// The boot test's witness that the light is drawn: how many pixels of
    /// the lit room differ from the base plane now.
    fn presence_lit_px(&self) -> u64 {
        let s = &self.presence;
        let w = self.geo.screen.w;
        if s.lit.is_empty() {
            return 0;
        }
        let base = self.base.slice();
        let mut n = 0;
        for y in s.bounds.y..s.bounds.y + s.bounds.h {
            for x in s.bounds.x..s.bounds.x + s.bounds.w {
                n += u64::from(s.lit[y * w + x] != base[y * w + x]);
            }
        }
        n
    }
}

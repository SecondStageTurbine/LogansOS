// SPDX-License-Identifier: MPL-2.0
//! OT-127 I4b: the Lens bloom on a spring (`desktop-lens-spring`;
//! `docs/THINK-2026-12-13-interface-i4b-lens-spring.md`, cleared at
//! `5b4e7aa08`).
//!
//! DM-1 blooms the Lens in a blocking loop of 12 frames. Here a bloom is
//! state: the Lens's openness on an I4a spring (`neo_atrium::spring::Bloom`),
//! stepped one frame at a time by whichever loop is serving the scene
//! ([`Scene::lens_spring_tick`], called from `Scene::park`,
//! `Scene::pointer_tick` and `serve_wait`). A request while it moves
//! retargets it from where it is (§3.2).
//!
//! **Pixels.** F (`motion_from`) holds the Lens-off picture of the Lens's
//! rects, T (`motion_to`) the Lens-on picture, for the motion's whole life.
//! While a spring moves, `compose` draws the Lens's rects from F and T at the
//! spring's weight ([`Scene::spring_overlay`]), so every present over them
//! (the sprite, a client, the Workfield) shows the bloom as it is (§3.3).
//! The spring's own frames are ordinary composes of its rects.
//!
//! **Cuts.** A write to the base or glow plane under a moving spring would
//! leave F or T stale, so every such write is preceded by `spring_guard!`
//! (the xtask source scan holds every site to it): a cut jumps to the logical
//! state, drops the spring and presents that state (§3.3). The lock, the SAK
//! and a view change cut too (§3.5).

use super::motion::copy_rect;
use super::{Line, Rect, Scene, atrium_rect as na, monotonic_ns, wm_rect};
use neo_atrium::motion::{self, FRAME_NS, Shape};
use neo_atrium::spring::{BLOOM, Bloom, Spring};

/// A bloom in flight.
pub struct LensSpring {
    bloom: Bloom,
    rects: [Rect; 2],
    anchor: Rect,
    bounds: Rect,
    /// The next frame's instant.
    next_ns: u64,
    /// This motion's start and its weight then (a retarget starts a new one).
    start_ns: u64,
    from: u32,
    presented: u64,
    /// The longest a park overslept this spring's next frame (CP-14).
    overslept_ns: u64,
    /// Test only: frozen at a frame until released (§6's hold).
    #[cfg(feature = "desktop-spring-boot-test")]
    held: Option<Option<(i32, i32)>>,
    #[cfg(feature = "desktop-spring-boot-test")]
    hold_done: bool,
}

impl LensSpring {
    fn new(bloom: Bloom, rects: [Rect; 2], now: u64) -> Self {
        let anchor = rects[0];
        let bounds = rects[0].union(&rects[1]);
        Self {
            from: bloom.weight(),
            bloom,
            rects,
            anchor,
            bounds,
            next_ns: now,
            start_ns: now,
            presented: 0,
            overslept_ns: 0,
            #[cfg(feature = "desktop-spring-boot-test")]
            held: None,
            #[cfg(feature = "desktop-spring-boot-test")]
            hold_done: false,
        }
    }

    fn kind(&self) -> &'static [u8] {
        if self.bloom.opening_now() {
            b"bloom"
        } else {
            b"unbloom"
        }
    }
}

/// The frame the boot test holds a bloom at (§6).
#[cfg(feature = "desktop-spring-boot-test")]
pub const HOLD_FRAME: u32 = 4;

impl Scene {
    /// Whether a Lens change takes the spring path: profile Full, the window
    /// view, and either a spring already moving or a real change.
    pub(super) fn lens_spring_takes(&self, on: bool) -> bool {
        self.motion_profile == neo_atrium::motion::Profile::Full
            && self.home.is_none()
            && (self.lens_spring.is_some() || self.chrome.lens_shown() != on)
    }

    fn lens_spring_rects(&self) -> [Rect; 2] {
        let mut rects = [Rect::default(); 2];
        for (slot, r) in rects.iter_mut().zip(self.chrome.layout.lens_regions()) {
            *slot = wm_rect(r);
        }
        rects
    }

    /// Compose `rects` with neither the sprite nor the drag outline and no
    /// spring, and keep the pixels in F (`to == false`) or T.
    fn spring_capture(&mut self, to: bool, rects: &[Rect]) -> Result<(), i32> {
        let sprite = self.sprite_at.take();
        let outline = self.outline.take();
        let extra = core::mem::take(&mut self.extra_damage);
        let spring = self.lens_spring.take();
        let stride = self.geo.screen.w;
        let mut result = Ok(());
        for &r in rects {
            if let Err(code) = self.compose(true, r) {
                result = Err(100 + code);
                break;
            }
            let plane = if to {
                &mut self.motion_to
            } else {
                &mut self.motion_from
            };
            copy_rect(plane.slice_mut(), self.out.slice(), stride, r);
        }
        self.lens_spring = spring;
        self.sprite_at = sprite;
        self.outline = outline;
        self.extra_damage = self.extra_damage.union(&extra);
        result
    }

    /// The spring path of `show_lens` (§3.2). The logical change is made as
    /// `show_lens` makes it; the pixels follow the spring.
    pub(super) fn show_lens_spring(&mut self, on: bool) -> Result<(), i32> {
        let rects = self.lens_spring_rects();
        let starting = self.lens_spring.is_none();
        // Before the change: the picture it leaves (Lens off for a bloom).
        if starting {
            self.spring_capture(!on, &rects)?;
        }
        self.spring_own = true;
        let changed = self.lens_logical(on, &rects);
        self.spring_own = false;
        changed?;
        let now = monotonic_ns();
        if starting {
            self.spring_capture(on, &rects)?;
            let spring = Spring::new(BLOOM);
            let bloom = if on {
                Bloom::opening(spring)
            } else {
                Bloom::closing(spring)
            };
            let s = LensSpring::new(bloom, rects, now);
            Line::new()
                .s(b"DESKTOP spring start kind=")
                .s(s.kind())
                .s(b" from=")
                .n(u64::from(s.from))
                .s(b"\n")
                .emit();
            self.lens_spring = Some(s);
        } else {
            // A new Lens session has new pixels: T again.
            if on {
                self.spring_capture(true, &rects)?;
            }
            let Some(s) = self.lens_spring.as_mut() else {
                return Ok(());
            };
            let frames = s.bloom.frames();
            if s.bloom.request(on) {
                Line::new()
                    .s(b"DESKTOP spring retarget kind=")
                    .s(if on { b"bloom" } else { b"unbloom" })
                    .s(b" at=")
                    .n(u64::from(s.bloom.weight()))
                    .s(b" after_frames=")
                    .n(u64::from(frames))
                    .s(b"\n")
                    .emit();
                s.from = s.bloom.weight();
                s.start_ns = now;
                s.next_ns = now;
                s.presented = 0;
                s.overslept_ns = 0;
                #[cfg(feature = "desktop-spring-boot-test")]
                {
                    s.held = None;
                }
            }
        }
        Ok(())
    }

    /// `show_lens`'s logical half: the chrome's Lens state and the base under
    /// its regions (the spring's own writes, exempt from the guard).
    fn lens_logical(&mut self, on: bool, rects: &[Rect; 2]) -> Result<(), i32> {
        let shown_ok = super::count_move_blurs(|| self.chrome.set_lens(on));
        if !shown_ok {
            return Err(119);
        }
        let stride = self.geo.screen.w;
        // spring: own (the spring's start or retarget; `spring_own` exempts
        // these writes from the guard, and `rects` are these regions).
        debug_assert!(self.spring_own && *rects == self.lens_spring_rects());
        for r in self.chrome.layout.lens_regions() {
            self.chrome
                .paint_rect(self.base.slice_mut(), stride, self.focused, r);
        }
        #[cfg(feature = "desktop-workfield")]
        super::workfield::sync(self)?;
        Ok(())
    }

    /// One frame of a moving spring, when it is due (§3.1). Called by every
    /// loop that serves the scene (§3.4); a no-op at rest.
    pub(super) fn lens_spring_tick(&mut self) -> Result<(), i32> {
        if let Some(code) = self.spring_fault.take() {
            return Err(code);
        }
        if self.lens_spring.is_none() {
            return Ok(());
        }
        // §3.5: nothing the lock would cover is drawn once it is engaged or
        // asked for (Super+L latched, or the idle lock due).
        #[cfg(feature = "login")]
        if super::lock::requested_or_locked() {
            return self.spring_cut(b"lock");
        }
        let now = monotonic_ns();
        #[cfg(feature = "desktop-spring-boot-test")]
        if self.spring_held(now) {
            return Ok(());
        }
        let Some(s) = self.lens_spring.as_mut() else {
            return Ok(());
        };
        if now < s.next_ns {
            return Ok(());
        }
        let weight = s.bloom.step();
        s.next_ns = now.saturating_add(FRAME_NS);
        let rects = s.rects;
        let frames = s.bloom.frames();
        let mut written = [Rect::default(); 2];
        for (slot, r) in written.iter_mut().zip(rects) {
            *slot = self.compose(true, r).map_err(|c| 100 + c)?;
        }
        self.commit_present_rects(&written).map_err(|c| 100 + c)?;
        let Some(s) = self.lens_spring.as_mut() else {
            return Ok(());
        };
        s.presented += written.iter().filter(|r| !r.is_empty()).count() as u64;
        #[cfg(feature = "desktop-spring-boot-test")]
        {
            Line::new()
                .s(b"DESKTOP spring frame kind=")
                .s(s.kind())
                .s(b" n=")
                .n(u64::from(frames))
                .s(b" weight=")
                .n(u64::from(weight))
                .s(b"\n")
                .emit();
            if !s.hold_done && s.bloom.opening_now() && frames == HOLD_FRAME {
                s.hold_done = true;
                s.held = Some(self.sprite_at);
                Line::new()
                    .s(b"DESKTOP spring hold kind=bloom frame=")
                    .n(u64::from(HOLD_FRAME))
                    .s(b" weight=")
                    .n(u64::from(weight))
                    .s(b"\n")
                    .emit();
            }
        }
        #[cfg(not(feature = "desktop-spring-boot-test"))]
        let _ = (weight, frames);
        let Some(s) = self.lens_spring.as_ref() else {
            return Ok(());
        };
        if s.bloom.at_rest() {
            self.spring_finish()?;
        }
        Ok(())
    }

    /// Test only: a held spring stays frozen until the pointer moves (the
    /// harness's release, after its capture); with
    /// `desktop-spring-kill-test` the release then kills the Lens.
    #[cfg(feature = "desktop-spring-boot-test")]
    fn spring_held(&mut self, now: u64) -> bool {
        let sprite = self.sprite_at;
        let Some(s) = self.lens_spring.as_mut() else {
            return false;
        };
        let Some(at) = s.held else {
            return false;
        };
        if sprite == at {
            return true;
        }
        s.held = None;
        s.next_ns = now;
        Line::new()
            .s(b"DESKTOP spring released by=pointer\n")
            .emit();
        #[cfg(feature = "desktop-spring-kill-test")]
        {
            self.spring_kill = true;
        }
        false
    }

    /// The spring came to rest: the ordinary present of its rects, and its
    /// line. `end_mismatch` compares what the last frame showed (F closed,
    /// T open) with a fresh composition of the logical state.
    fn spring_finish(&mut self) -> Result<(), i32> {
        let Some(s) = self.lens_spring.take() else {
            return Ok(());
        };
        let open = s.bloom.weight() == 256;
        let stride = self.geo.screen.w;
        let sprite = self.sprite_at.take();
        let outline = self.outline.take();
        let extra = core::mem::take(&mut self.extra_damage);
        let mut mismatch = 0u64;
        let mut fault = None;
        for &r in &s.rects {
            if let Err(code) = self.compose(true, r) {
                fault = Some(100 + code);
                break;
            }
            let (out, want) = (
                self.out.slice(),
                if open {
                    self.motion_to.slice()
                } else {
                    self.motion_from.slice()
                },
            );
            for y in r.y..r.y + r.h {
                let row = y * stride;
                for i in row + r.x..row + r.x + r.w {
                    if out[i] != want[i] {
                        mismatch += 1;
                    }
                }
            }
        }
        self.sprite_at = sprite;
        self.outline = outline;
        self.extra_damage = self.extra_damage.union(&extra);
        if let Some(code) = fault {
            return Err(code);
        }
        for &r in &s.rects {
            self.present(true, r).map_err(|c| 100 + c)?;
        }
        let frames = s.bloom.frames();
        let now = monotonic_ns();
        Line::new()
            .s(b"DESKTOP spring kind=")
            .s(s.kind())
            .s(b" from=")
            .n(u64::from(s.from))
            .s(b" frames=")
            .n(u64::from(frames))
            .s(b" rects=2 presented=")
            .n(s.presented)
            .s(b" elapsed_ms=")
            .n(now.saturating_sub(s.start_ns) / 1_000_000)
            .s(b" paced_ms=")
            .n(u64::from(frames.saturating_sub(1)) * FRAME_NS / 1_000_000)
            .s(b" early=0 overslept_ms=")
            .n(s.overslept_ns / 1_000_000)
            .s(b" end_mismatch=")
            .n(mismatch)
            .s(b"\n")
            .emit();
        Ok(())
    }

    /// Cut a moving spring (§3.3): jump to the logical state, drop it, and
    /// present that state.
    pub(super) fn spring_cut(&mut self, why: &[u8]) -> Result<(), i32> {
        let Some(s) = self.lens_spring.take() else {
            return Ok(());
        };
        let line = Line::new()
            .s(b"DESKTOP spring cut reason=")
            .s(why)
            .s(b" kind=")
            .s(s.kind())
            .s(b" at=")
            .n(u64::from(s.bloom.weight()))
            .s(b" frames=")
            .n(u64::from(s.bloom.frames()))
            .s(b"\n");
        line.emit();
        for &r in &s.rects {
            self.present(true, r).map_err(|c| 100 + c)?;
        }
        Ok(())
    }

    /// The guard before a write to the base or glow plane over `rect`
    /// (`spring_guard!`): cut a moving spring whose rects it meets. A failed
    /// present is kept for the next tick, which returns it.
    pub(super) fn spring_guard(&mut self, rect: Rect, why: &'static [u8]) {
        if self.spring_own {
            return;
        }
        let Some(s) = self.lens_spring.as_ref() else {
            return;
        };
        if rect.intersect(&s.bounds).is_empty() {
            return;
        }
        if let Err(code) = self.spring_cut(why) {
            self.spring_fault.get_or_insert(code);
        }
    }

    /// §3.3: while a spring moves, `compose` takes the Lens's rects from F
    /// and T at the spring's weight (before the sprite is drawn over them).
    pub(super) fn spring_overlay(&mut self, written: Rect) {
        let Some(s) = self.lens_spring.as_ref() else {
            return;
        };
        let (rects, anchor, bounds, a) = (s.rects, s.anchor, s.bounds, s.bloom.weight());
        let stride = self.geo.screen.w;
        let iris = motion::iris_weighted(Shape::Grow, na(anchor), na(bounds), a);
        for r in rects {
            let part = r.intersect(&written);
            if part.is_empty() {
                continue;
            }
            motion::frame_weighted(
                self.out.slice_mut(),
                self.motion_from.slice(),
                self.motion_to.slice(),
                stride,
                na(part),
                Shape::Grow,
                iris,
                a,
            );
        }
    }

    /// The park deadline a moving spring sets: its next frame (§3.4).
    pub(super) fn lens_spring_deadline(&self) -> u64 {
        match self.lens_spring.as_ref() {
            #[cfg(feature = "desktop-spring-boot-test")]
            Some(s) if s.held.is_some() => u64::MAX,
            Some(s) => s.next_ns,
            None => u64::MAX,
        }
    }

    /// After a park: how far it overslept a moving spring's frame (CP-14).
    pub(super) fn lens_spring_parked(&mut self, park_start: u64) {
        let now = monotonic_ns();
        if let Some(s) = self.lens_spring.as_mut() {
            let due = s.next_ns.max(park_start);
            s.overslept_ns = s.overslept_ns.max(now.saturating_sub(due));
        }
    }

    /// Test only (`desktop-spring-kill-test`): the hold was released; the
    /// session loop kills the Lens once.
    #[cfg(feature = "desktop-spring-kill-test")]
    pub(super) fn take_spring_kill(&mut self) -> bool {
        core::mem::take(&mut self.spring_kill)
    }
}

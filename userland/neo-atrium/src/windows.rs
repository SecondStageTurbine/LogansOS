// SPDX-License-Identifier: MPL-2.0
//! OT-88 A1b: the window set, several windows on screen
//! (`docs/THINK-2026-12-06-a1b-n-windows.md` §2.1).
//!
//! The WM's decisions about windows, with no drawing and no syscalls: which
//! windows there are, where, in what stacking order, which one has the focus
//! (the top shown one), what a press lands on, and which rects each change
//! must repaint. Every operation returns the damage it causes, taken before
//! the change where the window leaves the screen (the THINK's §3.1 table;
//! survey pitfall 2: damage taken after a window has left the list leaves a
//! ghost).
//!
//! - A window is named by its client's table index and that client's
//!   generation ([`Id`]), never by the index alone. A grab or a pending
//!   raise that names `(client, gen)` can't reach a later client in the
//!   same slot (CP-12): [`Windows::is_live`] says whether it still can.
//! - The stack holds at most [`MAX`] windows, so a hit test is at most
//!   [`MAX`] rect tests and a visible-region walk at most [`MAX`]
//!   subtractions (CP-54).
//! - While a trusted view or the lock is up the set is frozen (§5): no
//!   raise, minimise, restore, move or focus change.
//!
//! Damage is at most two rects per change, kept apart: two far-apart frames
//! would union to most of the screen.

use crate::layout::{GLOW, PAD, Rect, TITLE_H};

/// The client table's size (neo-init's `MAX_CLIENTS`): Arthur, the Lens,
/// terminal, files, settings and the editor.
pub const MAX: usize = 6;

/// How far each new window opens right and down from the last one.
pub const CASCADE: usize = 32;

/// A window's name: its client's index in the WM's client table and that
/// client's generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id {
    pub client: usize,
    pub generation: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// On screen, in the stacking order.
    Shown,
    /// Off screen; the client keeps running and its commits are kept, not
    /// presented. It keeps its frame and its place in the order.
    Minimised,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: Id,
    /// The frame: the title band, the side and bottom borders and the
    /// client inside them.
    pub frame: Rect,
    pub state: State,
}

/// What a point on a window is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The title band (a press there moves the window).
    Title,
    /// The client's surface.
    Client,
    /// The side and bottom borders.
    Border,
}

/// Why an operation changed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// A trusted view or the lock is up.
    Frozen,
    /// No such window, or it names an older generation.
    Unknown,
    /// Every slot is taken (open), or the client already has a window.
    Taken,
    /// The frame doesn't fit inside the work area with its focus light.
    NoRoom,
    /// The operation doesn't apply in the window's state (raise a minimised
    /// window, restore a shown one).
    State,
}

/// The rects a change repaints: at most two, apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Damage {
    rects: [Rect; 2],
    len: usize,
}

impl Damage {
    pub fn rects(&self) -> &[Rect] {
        &self.rects[..self.len]
    }

    /// Adds `r` unless it is empty or already inside one held.
    fn add(&mut self, r: Rect) {
        if r.is_empty() || self.rects().iter().any(|h| contains(h, &r)) {
            return;
        }
        if let Some(i) = self.rects().iter().position(|h| contains(&r, h)) {
            self.rects[i] = r;
            return;
        }
        debug_assert!(self.len < 2, "a change damages at most two rects");
        if self.len < 2 {
            self.rects[self.len] = r;
            self.len += 1;
        } else {
            self.rects[1] = self.rects[1].union(&r);
        }
    }
}

/// A list of disjoint rects: what is left of a rect once the client rects
/// above it are taken away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    rects: [Rect; REGION_MAX],
    len: usize,
}

/// A rect minus up to five others fits in far fewer in practice; past this
/// the region gives up and holds its whole bounding rect, which is never
/// wrong (compose paints the layers above over it) but repaints more.
pub const REGION_MAX: usize = 16;

impl Region {
    fn of(r: Rect) -> Self {
        let mut rects = [Rect::default(); REGION_MAX];
        let len = usize::from(!r.is_empty());
        rects[0] = r;
        Region { rects, len }
    }

    pub fn rects(&self) -> &[Rect] {
        &self.rects[..self.len]
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Takes `cut` away from every rect. On overflow the region becomes its
    /// bounding rect before the cut, unchanged by it.
    fn subtract(&mut self, cut: &Rect) {
        let mut out = [Rect::default(); REGION_MAX];
        let mut n = 0;
        for r in self.rects() {
            for piece in minus(r, cut).iter().filter(|p| !p.is_empty()) {
                if n == REGION_MAX {
                    let bound = self.rects().iter().fold(Rect::default(), |a, r| a.union(r));
                    *self = Region::of(bound);
                    return;
                }
                out[n] = *piece;
                n += 1;
            }
        }
        self.rects = out;
        self.len = n;
    }
}

/// `r` minus `cut`: up to four rects (above, below, left, right of the cut).
pub fn minus(r: &Rect, cut: &Rect) -> [Rect; 4] {
    let i = r.intersect(cut);
    if i.is_empty() {
        return [*r, Rect::default(), Rect::default(), Rect::default()];
    }
    [
        Rect::new(r.x, r.y, r.w, i.y - r.y),
        Rect::new(r.x, i.bottom(), r.w, r.bottom() - i.bottom()),
        Rect::new(r.x, i.y, i.x - r.x, i.h),
        Rect::new(i.right(), i.y, r.right() - i.right(), i.h),
    ]
}

fn contains(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

/// The frame around a `client_w` x `client_h` client (layout's
/// `frame_size`). `None` when the frame's size can't be represented
/// (Janus, relay 629: an unchecked add wrapped `usize::MAX` to a 15 px
/// frame).
pub const fn frame_size(client_w: usize, client_h: usize) -> Option<(usize, usize)> {
    match (
        client_w.checked_add(2 * PAD),
        client_h.checked_add(TITLE_H + PAD),
    ) {
        (Some(w), Some(h)) => Some((w, h)),
        _ => None,
    }
}

/// The client's rect inside `frame`.
pub const fn client_rect(frame: &Rect) -> Rect {
    Rect::new(
        frame.x + PAD,
        frame.y + TITLE_H,
        frame.w - 2 * PAD,
        frame.h - TITLE_H - PAD,
    )
}

/// The title band of `frame`.
pub const fn title_band(frame: &Rect) -> Rect {
    Rect::new(frame.x, frame.y, frame.w, TITLE_H)
}

/// The frame with its focus light: what a window's change repaints.
pub const fn glow_rect(frame: &Rect) -> Rect {
    frame.grow(GLOW)
}

/// The windows, and their stacking order.
#[derive(Clone, Debug)]
pub struct Windows {
    /// The work area every frame and its focus light stay inside.
    area: Rect,
    /// By client index.
    slots: [Option<Window>; MAX],
    /// Client indices, bottom to top.
    order: [usize; MAX],
    len: usize,
    /// Where the last window opened (the cascade's origin).
    last_open: Option<(usize, usize)>,
    frozen: bool,
}

impl Windows {
    pub fn new(area: Rect) -> Self {
        Windows {
            area,
            slots: [None; MAX],
            order: [0; MAX],
            len: 0,
            last_open: None,
            frozen: false,
        }
    }

    /// The stacking order, bottom to top.
    pub fn order(&self) -> impl DoubleEndedIterator<Item = &Window> + '_ {
        self.order[..self.len]
            .iter()
            .filter_map(|&c| self.slots[c].as_ref())
    }

    /// The shown windows, bottom to top.
    pub fn shown(&self) -> impl DoubleEndedIterator<Item = &Window> + '_ {
        self.order().filter(|w| w.state == State::Shown)
    }

    pub fn get(&self, id: Id) -> Option<&Window> {
        self.slots
            .get(id.client)?
            .as_ref()
            .filter(|w| w.id.generation == id.generation)
    }

    /// Whether `id` still names a window (CP-12: a grab or a pending raise
    /// on an ended client, or on an older generation in a reused slot,
    /// names nothing).
    pub fn is_live(&self, id: Id) -> bool {
        self.get(id).is_some()
    }

    /// The focused window: the top shown one.
    pub fn focused(&self) -> Option<Id> {
        self.shown().next_back().map(|w| w.id)
    }

    pub fn frozen(&self) -> bool {
        self.frozen
    }

    /// A trusted view or the lock came up: nothing moves until [`thaw`].
    ///
    /// [`thaw`]: Self::thaw
    pub fn freeze(&mut self) {
        self.frozen = true;
    }

    /// The view or the lock came down. The WM repaints the whole screen and
    /// hands the keyboard back to [`focused`](Self::focused).
    pub fn thaw(&mut self) {
        self.frozen = false;
    }

    /// Where a new `frame_w` x `frame_h` frame opens: the first centred in
    /// the work area, each later one [`CASCADE`] px right and down from the
    /// last, back to the area's top-left corner (inside the focus light's
    /// reach) when it would leave the area. `None` if the frame and its
    /// light can't fit at all.
    pub fn cascade(&self, frame_w: usize, frame_h: usize) -> Option<(usize, usize)> {
        let (lo_x, lo_y) = (self.area.x + GLOW, self.area.y + GLOW);
        let hi_x = self.area.right().checked_sub(frame_w.checked_add(GLOW)?)?;
        let hi_y = self.area.bottom().checked_sub(frame_h.checked_add(GLOW)?)?;
        if hi_x < lo_x || hi_y < lo_y {
            return None;
        }
        Some(match self.last_open {
            None => (lo_x + (hi_x - lo_x) / 2, lo_y + (hi_y - lo_y) / 2),
            Some((x, y)) => {
                let (nx, ny) = (x + CASCADE, y + CASCADE);
                if nx > hi_x || ny > hi_y {
                    (lo_x, lo_y)
                } else {
                    (nx.max(lo_x), ny.max(lo_y))
                }
            }
        })
    }

    /// Opens `id`'s window around a `client_w` x `client_h` client at the
    /// cascade's next place, on top, focused. Damage: its frame and light,
    /// and the old focused window's light.
    pub fn open(&mut self, id: Id, client_w: usize, client_h: usize) -> Result<Damage, Refused> {
        if self.frozen {
            return Err(Refused::Frozen);
        }
        if id.client >= MAX || self.slots[id.client].is_some() {
            return Err(Refused::Taken);
        }
        let (fw, fh) = frame_size(client_w, client_h).ok_or(Refused::NoRoom)?;
        let (x, y) = self.cascade(fw, fh).ok_or(Refused::NoRoom)?;
        let old = self.focused();
        let frame = Rect::new(x, y, fw, fh);
        self.slots[id.client] = Some(Window {
            id,
            frame,
            state: State::Shown,
        });
        self.order[self.len] = id.client;
        self.len += 1;
        self.last_open = Some((x, y));
        let mut d = Damage::default();
        d.add(glow_rect(&frame));
        self.add_light(&mut d, old);
        Ok(d)
    }

    /// Opens `id`'s window at `frame`, as given (a window whose place the WM
    /// already keeps: Arthur's, from his layout), on top and focused. The
    /// frame must lie inside the work area with its light. The cascade goes
    /// on from it, so the next window opens 32 px right and down of it, not
    /// on top of it. Damage as [`open`](Self::open).
    pub fn open_at(&mut self, id: Id, frame: Rect) -> Result<Damage, Refused> {
        if self.frozen {
            return Err(Refused::Frozen);
        }
        if id.client >= MAX || self.slots[id.client].is_some() {
            return Err(Refused::Taken);
        }
        if !self.fits(&frame) {
            return Err(Refused::NoRoom);
        }
        let old = self.focused();
        self.slots[id.client] = Some(Window {
            id,
            frame,
            state: State::Shown,
        });
        self.order[self.len] = id.client;
        self.len += 1;
        self.last_open = Some((frame.x, frame.y));
        let mut d = Damage::default();
        d.add(glow_rect(&frame));
        self.add_light(&mut d, old);
        Ok(d)
    }

    /// Replaces a window's frame, size and all (Arthur's own move or resize,
    /// which his layout already clamped). Order and focus are unchanged.
    /// Damage: the old and the new frame and light, apart. Refused while
    /// frozen, and for a frame outside the area.
    pub fn set_frame(&mut self, id: Id, frame: Rect) -> Result<Damage, Refused> {
        let w = self.live(id)?;
        if !self.fits(&frame) {
            return Err(Refused::NoRoom);
        }
        let mut d = Damage::default();
        if frame != w.frame && w.state == State::Shown {
            d.add(glow_rect(&w.frame));
            d.add(glow_rect(&frame));
        }
        if let Some(s) = self.slots[id.client].as_mut() {
            s.frame = frame;
        }
        Ok(d)
    }

    /// Whether `frame` and its light lie inside the work area.
    fn fits(&self, frame: &Rect) -> bool {
        frame.x >= self.area.x + GLOW
            && frame.y >= self.area.y + GLOW
            && frame
                .right()
                .checked_add(GLOW)
                .is_some_and(|r| r <= self.area.right())
            && frame
                .bottom()
                .checked_add(GLOW)
                .is_some_and(|b| b <= self.area.bottom())
            && !frame.is_empty()
    }

    /// Raises a shown window to the top, which focuses it. Damage: its
    /// frame and light (the parts that were covered are inside it) and the
    /// old focused window's light. Already on top: nothing.
    pub fn raise(&mut self, id: Id) -> Result<Damage, Refused> {
        let w = self.live(id)?;
        if w.state != State::Shown {
            return Err(Refused::State);
        }
        let old = self.focused();
        if old == Some(id) {
            return Ok(Damage::default());
        }
        self.put_on_top(id.client);
        let mut d = Damage::default();
        d.add(glow_rect(&w.frame));
        self.add_light(&mut d, old);
        Ok(d)
    }

    /// Minimises a shown window. Damage, taken before the change: its frame
    /// and light; and if it had the focus, the new focused window's light.
    pub fn minimise(&mut self, id: Id) -> Result<Damage, Refused> {
        let w = self.live(id)?;
        if w.state != State::Shown {
            return Err(Refused::State);
        }
        let had_focus = self.focused() == Some(id);
        let mut d = Damage::default();
        d.add(glow_rect(&w.frame));
        self.set_state(id.client, State::Minimised);
        if had_focus {
            self.add_light(&mut d, self.focused());
        }
        Ok(d)
    }

    /// Restores a minimised window, on top and focused. Damage: its frame
    /// and light, and the old focused window's light.
    pub fn restore(&mut self, id: Id) -> Result<Damage, Refused> {
        let w = self.live(id)?;
        if w.state != State::Minimised {
            return Err(Refused::State);
        }
        let old = self.focused();
        self.set_state(id.client, State::Shown);
        self.put_on_top(id.client);
        let mut d = Damage::default();
        d.add(glow_rect(&w.frame));
        self.add_light(&mut d, old);
        Ok(d)
    }

    /// The client ended: its window goes, frozen or not (an ended client
    /// can't stay on screen). Damage, taken before the change: its frame
    /// and light if it was shown; and if it had the focus, the new focused
    /// window's light. Any grab or pending raise naming `id` is now dead
    /// ([`is_live`](Self::is_live)).
    pub fn remove(&mut self, id: Id) -> Result<Damage, Refused> {
        let w = *self.get(id).ok_or(Refused::Unknown)?;
        let had_focus = self.focused() == Some(id);
        let mut d = Damage::default();
        if w.state == State::Shown {
            d.add(glow_rect(&w.frame));
        }
        self.slots[id.client] = None;
        let at = self.order[..self.len]
            .iter()
            .position(|&c| c == id.client)
            .expect("a live window is in the order");
        self.order.copy_within(at + 1..self.len, at);
        self.len -= 1;
        if had_focus {
            self.add_light(&mut d, self.focused());
        }
        Ok(d)
    }

    /// Moves a window's frame to `(x, y)`, kept inside the work area with
    /// its light (the title-band drag, §3.5). Damage: the old and the new
    /// frame and light (survey pitfall 1), apart. Returns where it landed.
    pub fn move_to(&mut self, id: Id, x: usize, y: usize) -> Result<(Damage, Rect), Refused> {
        let w = self.live(id)?;
        let (lo_x, lo_y) = (self.area.x + GLOW, self.area.y + GLOW);
        let hi_x = self
            .area
            .right()
            .checked_sub(GLOW + w.frame.w)
            .filter(|&h| h >= lo_x)
            .ok_or(Refused::NoRoom)?;
        let hi_y = self
            .area
            .bottom()
            .checked_sub(GLOW + w.frame.h)
            .filter(|&h| h >= lo_y)
            .ok_or(Refused::NoRoom)?;
        let frame = Rect::new(
            x.clamp(lo_x, hi_x),
            y.clamp(lo_y, hi_y),
            w.frame.w,
            w.frame.h,
        );
        let mut d = Damage::default();
        if frame != w.frame && w.state == State::Shown {
            d.add(glow_rect(&w.frame));
            d.add(glow_rect(&frame));
        }
        if let Some(s) = self.slots[id.client].as_mut() {
            s.frame = frame;
        }
        Ok((d, frame))
    }

    /// Super+Tab: the window to focus and raise next, the bottom shown one
    /// (raising it each time walks the whole stack). `None` with fewer than
    /// two shown windows, or frozen.
    pub fn next_in_order(&self) -> Option<Id> {
        if self.frozen {
            return None;
        }
        let mut shown = self.shown();
        let bottom = shown.next()?;
        shown.next_back()?;
        Some(bottom.id)
    }

    /// What `(x, y)` lands on: the top shown window whose frame holds it,
    /// and which part. At most [`MAX`] rect tests.
    pub fn hit(&self, x: usize, y: usize) -> Option<(Id, Part)> {
        let w = self.shown().rev().find(|w| w.frame.contains(x, y))?;
        let part = if title_band(&w.frame).contains(x, y) {
            Part::Title
        } else if client_rect(&w.frame).contains(x, y) {
            Part::Client
        } else {
            Part::Border
        };
        Some((w.id, part))
    }

    /// What is left of `r` once the client rects of the shown windows above
    /// `id` are taken away (they are opaque; frames and lights are not, so
    /// they hide nothing). Empty for a window that isn't shown.
    pub fn uncovered(&self, id: Id, r: Rect) -> Region {
        let Some(w) = self.get(id).filter(|w| w.state == State::Shown) else {
            return Region::of(Rect::default());
        };
        let mut region = Region::of(r.intersect(&glow_rect(&w.frame)));
        for above in self.shown().skip_while(|o| o.id != id).skip(1) {
            region.subtract(&client_rect(&above.frame));
        }
        region
    }

    /// The screen rects a commit by `id` repaints: its damage, given in the
    /// client's own coordinates, moved onto the screen, kept inside the
    /// client rect and [`uncovered`](Self::uncovered). Empty for a covered
    /// or minimised window: its pixels are kept, nothing is presented.
    /// Empty for every window while the set is frozen (§5 item 2): each
    /// commit is still copied, and the thaw repaints the whole screen.
    pub fn commit_damage(&self, id: Id, damage: Rect) -> Region {
        let Some(w) = self.get(id).filter(|_| !self.frozen) else {
            return Region::of(Rect::default());
        };
        let client = client_rect(&w.frame);
        let on_screen = Rect::new(client.x + damage.x, client.y + damage.y, damage.w, damage.h);
        self.uncovered(id, on_screen.intersect(&client))
    }

    /// Compose's occlusion skip (§2.2): the position in [`shown`] of the
    /// highest shown window whose client rect holds all of `r`. Every layer
    /// of the windows below it, and the base, is hidden there. `None`: start
    /// from the base.
    ///
    /// [`shown`]: Self::shown
    pub fn first_visible(&self, r: &Rect) -> Option<usize> {
        let n = self.shown().count();
        self.shown()
            .rev()
            .position(|w| contains(&client_rect(&w.frame), r))
            .map(|from_top| n - 1 - from_top)
    }

    /// The layers to compose over `r`, bottom to top, each cut to `r` and to
    /// its own rect (§2.2). The base, then for each shown window: its light
    /// (the focused one only), its frost (the frame), its title strip and
    /// its client. Where a window's client holds all of `r`, nothing under
    /// that client shows there, so the plan starts at it
    /// ([`first_visible`](Self::first_visible)); the window's own light,
    /// frost and title lie under its client, so they go too. Empty pieces
    /// are left out. At most [`PLAN_MAX`] entries.
    ///
    /// `r` is first cut to `screen` (Janus, relay 640: an uncut rect at the
    /// screen's edge sent the compositor past it), so every entry lies on
    /// the screen. An empty `r`, or one wholly off the screen, gives an empty
    /// plan: nothing to compose.
    pub fn plan(&self, r: Rect, screen: Rect) -> Plan {
        let mut plan = Plan::default();
        let r = r.intersect(&screen);
        if r.is_empty() {
            return plan;
        }
        let focused = self.focused();
        let start = self.first_visible(&r);
        if start.is_none() {
            plan.push(Plane::Base, r);
        }
        for (pos, w) in self.shown().enumerate() {
            match start {
                Some(s) if pos < s => continue,
                Some(s) if pos == s => {
                    plan.push(Plane::Client(w.id), r);
                    continue;
                }
                _ => {}
            }
            if focused == Some(w.id) {
                plan.push(Plane::Light(w.id), r.intersect(&glow_rect(&w.frame)));
            }
            plan.push(Plane::Frost(w.id), r.intersect(&w.frame));
            plan.push(Plane::Title(w.id), r.intersect(&title_band(&w.frame)));
            plan.push(Plane::Client(w.id), r.intersect(&client_rect(&w.frame)));
        }
        plan
    }

    fn live(&self, id: Id) -> Result<Window, Refused> {
        if self.frozen {
            return Err(Refused::Frozen);
        }
        self.get(id).copied().ok_or(Refused::Unknown)
    }

    fn put_on_top(&mut self, client: usize) {
        if let Some(at) = self.order[..self.len].iter().position(|&c| c == client) {
            self.order[at..self.len].rotate_left(1);
        }
    }

    fn set_state(&mut self, client: usize, state: State) {
        if let Some(w) = self.slots[client].as_mut() {
            w.state = state;
        }
    }

    /// The focus light moved off `old` (or onto it): its light repaints.
    fn add_light(&self, d: &mut Damage, old: Option<Id>) {
        if let Some(w) = old.and_then(|id| self.get(id))
            && w.state == State::Shown
        {
            d.add(glow_rect(&w.frame));
        }
    }
}

/// One layer of the composed screen (§2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plane {
    /// The backdrop and the desktop chrome (no window in it).
    Base,
    /// A window's focus light (alpha), only the focused window's.
    Light(Id),
    /// A window's frost: the frame's glass, cut from the screen frost.
    Frost(Id),
    /// A window's title strip, over its frost.
    Title(Id),
    /// A window's client copy (opaque).
    Client(Id),
}

/// The most entries a [`Plan`] holds: the base and four per window.
pub const PLAN_MAX: usize = 1 + 4 * MAX;

/// [`Windows::plan`]'s answer: the layers to compose over one rect, bottom
/// to top, each with the part of the rect it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    items: [(Plane, Rect); PLAN_MAX],
    len: usize,
}

impl Default for Plan {
    fn default() -> Self {
        Plan {
            items: [(Plane::Base, Rect::default()); PLAN_MAX],
            len: 0,
        }
    }
}

impl Plan {
    pub fn items(&self) -> &[(Plane, Rect)] {
        &self.items[..self.len]
    }

    fn push(&mut self, plane: Plane, r: Rect) {
        if !r.is_empty() && self.len < PLAN_MAX {
            self.items[self.len] = (plane, r);
            self.len += 1;
        }
    }
}

/// The frost for every window (§3.3): the backdrop blurred once, over the
/// whole screen. A window's frost at `(x, y)` is this plane's `at(x, y)`.
///
/// It equals the per-frame blur the scene makes today (`blur_region` over
/// the frame), pixel for pixel: that blur sources [`BLUR_MARGIN`] = 3 ×
/// [`BLUR_RADIUS`] pixels around its box, which is exactly the reach of
/// three box passes of [`BLUR_RADIUS`] per axis, and both clamp at the
/// screen's edge. So a window's frost is the same wherever it is cut from,
/// and a move needs no blur. The KAT
/// `the_screen_frost_equals_the_per_frame_blur_everywhere` holds this.
///
/// [`BLUR_MARGIN`]: crate::blur::BLUR_MARGIN
/// [`BLUR_RADIUS`]: crate::blur::BLUR_RADIUS
pub fn screen_frost(
    source: impl Fn(usize, usize) -> [u32; 3],
    screen_w: usize,
    screen_h: usize,
) -> crate::blur::Blurred {
    crate::blur::blur_region(source, screen_w, screen_h, (0, 0, screen_w, screen_h))
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;

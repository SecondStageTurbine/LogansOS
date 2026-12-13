// SPDX-License-Identifier: MPL-2.0
//! The desktop session: `neo-init` resident as the compositor / window manager.
//!
//! `neo-init` stays resident as the trusted userland WM on Atrium G1
//! (desktop-UX synthesis points 1, 5, 6, 8): it owns one full-screen output
//! buffer, paints the chrome itself, lays its clients' ADR-073 surfaces out
//! (a client never learns its position), and composes the WHOLE scene into
//! that buffer before every present. Only the damaged rectangle is recomposed
//! and pushed, but the WM's base layer covers every pixel, so nothing an
//! earlier owner drew (the splash, a scenario's indicator, a stale client
//! rectangle) can survive the first frame. The WM keeps its own copy of each
//! client's committed pixels (S1-F2) and composites only that copy.
//!
//! **Input** is ADR-074 kernel routing. A client's keys reach only the focus
//! it holds; the WM holds Arthur's and the Lens's focus handles
//! ACTIVATE-only and never reads their keys (the anti-keylogger property).
//! Since DS-1 the WM has a focus of its own, which Home (the intent field,
//! the Spine chips) reads only while Home has the keyboard; every change of
//! owner is a `HANDOFF`: the route moves first, the new owner's queue is
//! emptied, and only then is the view presented. With `desktop-pointer` the
//! WM also claims the pointer route and forwards clicks in a client's area.
//!
//! **Layers.** Each feature adds one layer; each off is the layer below, bit
//! for bit (the kill-switches, held by the desktop scenarios):
//! - `desktop-session` (S1): flat chrome, Arthur as the one client;
//! - `desktop-glass` (S3): the `neo-atrium` scene — the Threshold backdrop,
//!   cached frosted glass, Cap-Halo chrome, Plex labels — or its
//!   Reduce-Transparency floor (`reduce-transparency`, or the preference
//!   file);
//! - `desktop-home` (DS-1a/b): Home and its intent field, Arthur held and
//!   resumed (`OP_YIELD_FOCUS`), the LaunchCap broker (`OP_LAUNCH`);
//! - `desktop-pointer` (DI-1a/b): the sprite, click-to-focus, the SAK, and
//!   moving the window by its title band;
//! - `desktop-lens` (DS-1c): the read-only Lens bloomed from Arthur's
//!   `list /`, switched to by its Spine chip;
//! - `desktop-resize` (DI-1b): edge and corner resizes through the client's
//!   configure mailbox;
//! - `desktop-full` (DL-1): all of the above, the Lens docked to the window;
//! - `desktop-motion` (DM-1): every view, Lens and focus change a short
//!   transition ending on its unchanged present (Reduce Motion:
//!   `reduce-motion`, or the preference file).
//!
//! Design: `docs/THINK-2026-07-23-desktop-ux-SYNTHESIS.md`, then per layer
//! the THINKs `atrium-glass-frost-amendment` (S3), `ds1-home-spine-shell`
//! (DS-1), `desktop-di1-pointer-decision` (DI-1), `dl1-docked-lens` and
//! `dm1-motion`; the scene's normative spec is `neo_atrium`'s crate doc.

/// OT-127 I4b: before a write to the base or glow plane over `rect`, cut a
/// moving Lens spring whose rects it meets (`desktop-lens-spring`, the
/// design's §3.3). Without the feature it expands to nothing.
macro_rules! spring_guard {
    ($scene:expr, $rect:expr, $why:expr) => {
        #[cfg(feature = "desktop-lens-spring")]
        $scene.spring_guard($rect, $why);
    };
}

#[cfg(feature = "desktop-lens-spring")]
mod lens_spring;
#[cfg(all(feature = "desktop-lens-spring", feature = "atrium-windows"))]
compile_error!(
    "desktop-lens-spring draws in the single-window compose; the window set has its own"
);

#[cfg(not(feature = "desktop-glass"))]
use libneo::atrium_desktop::{self, DesktopLayout};
use libneo::atrium_protocol::{
    Header, OP_COMMIT, OP_COMMIT_DAMAGE, OP_CREATE_SURFACE, OP_DESTROY_SURFACE, OP_FOCUS_REQUEST,
    OP_IMPORT_ATTACH_BUFFER, REPLY_LEN, ROLE_TEXT, Reply, Request, SurfaceRegistry, decode_request,
    encode_reply,
};
use libneo::atrium_wm::{Blend, Layer, Rect, SharedPixels, compose_layers_xrgb8888};
use libneo::{
    ATRIUM_FOCUS_ACTIVATE, ATRIUM_MAP_READ, ATRIUM_PRESENT, ATRIUM_QUERY, BUFFER_DESC_V1_LEN,
    CapRights, EPERM, FORMAT_XRGB8888_LE, FULL_CHANNEL_RIGHTS, FileRights, Handle,
    INPUT_EVENT_V1_LEN, OPEN_ROOT_TEMPORARY, PRESENT_RESULT_V1_LEN, encode_buffer_desc,
    encode_damage_rect, meta_rights, sys_buffer_commit_damage, sys_buffer_create, sys_buffer_map,
    sys_buffer_query, sys_chan_create, sys_close, sys_fb_output_query, sys_fb_present, sys_grant,
    sys_input_focus_recv, sys_open, sys_present_fence_wait, sys_recv, sys_recv_grant, sys_send,
    sys_wait, sys_write,
};
#[cfg(feature = "desktop-home")]
use neo_atrium::motion::Kind;

/// The surface namespace Arthur's client names in `OP_CREATE_SURFACE`
/// (`neo-arthur` `showcase_surface::NAMESPACE_ID`).
const NS: u64 = 0x4152_5448_5552_0001;
const SURFACE_CAP_PROVENANCE: u64 = 0x5355_5246_4445_0001;
/// Arthur's buffer provenance is fixed by its client (`showcase_surface`).
const BUFFER_CAP_PROVENANCE: u64 = 0x4255_4646_4152_0001;
/// Arthur's TEXT surface geometry (`neo-arthur` `showcase_logic`).
const CLIENT_W: usize = 640;
const CLIENT_H: usize = 400;
/// Arthur's footer rule, this far above the client's bottom edge
/// (`neo-arthur` `showcase_text`): below it is only the footer line.
#[cfg(feature = "desktop-session-boot-test")]
const ARTHUR_FOOTER_RULE_FROM_BOTTOM: usize = 36;
/// The buffer Arthur shares: exactly its surface, or (DI-1b resize) one
/// sized for the largest client a resize can configure, created 640x400.
#[cfg(not(feature = "desktop-resize"))]
const BUFFER_W: usize = CLIENT_W;
#[cfg(not(feature = "desktop-resize"))]
const BUFFER_H: usize = CLIENT_H;
#[cfg(feature = "desktop-resize")]
const BUFFER_W: usize = neo_atrium::layout::MAX_CLIENT_W;
#[cfg(feature = "desktop-resize")]
const BUFFER_H: usize = neo_atrium::layout::MAX_CLIENT_H;
const BUFFER_STRIDE: usize = BUFFER_W * 4;
/// `desktop_home_cycle`'s silent rounds: past the test's pin cap of 8.
#[cfg(feature = "desktop-home-cycle-test")]
const DESKTOP_HOME_CYCLE_ROUNDS: u32 = 10;
const BUFFER_BYTES: u64 = (BUFFER_STRIDE * BUFFER_H) as u64;
/// DI-1b resize: the focus-light plane, sized for the largest frame.
#[cfg(feature = "desktop-resize")]
const GLOW_PLANE_W: usize = BUFFER_W + 2 * neo_atrium::layout::PAD + 2 * neo_atrium::layout::GLOW;
#[cfg(feature = "desktop-resize")]
const GLOW_PLANE_H: usize =
    BUFFER_H + neo_atrium::layout::TITLE_H + neo_atrium::layout::PAD + 2 * neo_atrium::layout::GLOW;
#[cfg(feature = "desktop-session-boot-test")]
const ANSWER_SERIAL: u64 = 0x4152_5448_5552_0001;
const MEMORY_DIR: &str = "/neofs/.arthur/memory";

/// OT-88 A1 (`docs/THINK-2026-10-29-ot88-app-model.md` §2.3): the WM's client
/// table. Arthur is entry 0, and until the app rungs the only one; his
/// control bytes (`B/G/M/K/D/I`) stay his, in [`arthur_session`]. N = 6:
/// Arthur, the Lens, terminal, files, settings and the editor.
const MAX_CLIENTS: usize = 6;
const ARTHUR: usize = 0;

/// What the WM holds for one connected client: its channels, process,
/// buffer, ACTIVATE-only focus handle, and its surface registry. Everything
/// [`connect`] proves in the handshake, and nothing particular to Arthur.
struct Client {
    session: Handle,
    /// PR #15 re-check (new finding): the WM's copy of the client's session
    /// end. Spawn hands the client its own copy and leaves this one with the
    /// WM; it is closed only once the client is gone (closing it closes that
    /// side for the client too), never left behind per launch.
    session_peer: Handle,
    surface: Handle,
    /// The WM's copy of the client's surface end (granted to it). Closed only
    /// once the client is gone: closing a side's handle closes that side.
    surface_peer: Handle,
    process: libneo::ProcessHandle,
    buffer: Handle,
    activator: Handle,
    registry: SurfaceRegistry,
    identity: libneo::atrium_protocol::Identity,
    /// The client's pixels, mapped read-only (S1-F2: read only through
    /// `SharedPixels`).
    pixels: SharedPixels,
    /// A1b (§2.3's third guard): the generation its window was opened with,
    /// fixed at its open; a commit names its window by `(slot, generation)`.
    #[cfg_attr(not(feature = "atrium-windows"), allow(dead_code))]
    generation: u32,
    /// Chad #177 item 4: unmaps `pixels` when the client is dropped, on every
    /// path, so its pin (and charge) don't outlive it in this long-lived WM.
    /// Declared after `pixels`, so `pixels` (the only view of the pages)
    /// drops first.
    _mapping: BufferMapping,
}

/// The table: a slot per client, empty while it is not running, and the
/// output size every client's surface registry is bounded by.
struct Clients {
    width: usize,
    height: usize,
    slots: [Option<Client>; MAX_CLIENTS],
}

impl Clients {
    const fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            slots: [const { None }; MAX_CLIENTS],
        }
    }
}

/// A WM-owned pixel store: a G1 buffer the WM maps RW and never presents.
struct Plane {
    pixels: *mut u32,
    len: usize,
}

impl Plane {
    fn create(width: usize, height: usize) -> Result<(Handle, Self), i32> {
        let stride = width.checked_mul(4).ok_or(1)?;
        let bytes = stride.checked_mul(height).ok_or(1)?;
        let desc = encode_buffer_desc(
            width as u32,
            height as u32,
            stride as u32,
            FORMAT_XRGB8888_LE,
            bytes as u64,
        );
        let handle = sys_buffer_create(&desc).map_err(|_| 2)?;
        let pixels = sys_buffer_map(handle, 0).map_err(|_| 3)? as *mut u32;
        Ok((
            handle,
            Self {
                pixels,
                len: width * height,
            },
        ))
    }

    fn slice(&self) -> &[u32] {
        // SAFETY: the client-role mapping covers exactly `len` u32 pixels
        // (immutable descriptor, tightly packed) for the life of the process.
        unsafe { core::slice::from_raw_parts(self.pixels, self.len) }
    }

    fn slice_mut(&mut self) -> &mut [u32] {
        // SAFETY: as `slice`; the WM is the only writer of its own planes.
        unsafe { core::slice::from_raw_parts_mut(self.pixels, self.len) }
    }
}

/// DI-1b: frame re-blurs done by completed window moves and resizes (one
/// each, Glass; DL-1: two with the Lens docked, and the one a Lens shown
/// after a move costs).
#[cfg(feature = "desktop-pointer")]
static MOVE_BLURS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// DI-1b / DL-1: run a frame change, counting the blurs it costs as move
/// blurs (never a re-blur during typing).
#[cfg(feature = "desktop-pointer")]
fn count_move_blurs<T>(change: impl FnOnce() -> T) -> T {
    let before = neo_atrium::blur::blur_calls();
    let out = change();
    let spent = neo_atrium::blur::blur_calls() - before;
    MOVE_BLURS.fetch_add(spent, core::sync::atomic::Ordering::Relaxed);
    out
}

#[cfg(feature = "desktop-glass")]
fn move_blurs() -> u32 {
    #[cfg(feature = "desktop-pointer")]
    return MOVE_BLURS.load(core::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "desktop-pointer"))]
    0
}

/// What the session loop needs to know about the scene, whatever paints it.
#[derive(Clone, Copy)]
struct Geometry {
    screen: Rect,
    client: Rect,
    glow: Rect,
    /// Repainted (and re-presented) when focus changes.
    focus_damage: Rect,
}

/// The chrome painter: S1's flat chrome, or S3's glass (kill-switch).
#[cfg(not(feature = "desktop-glass"))]
type Chrome = DesktopLayout;
#[cfg(feature = "desktop-glass")]
type Chrome = neo_atrium::BaseScene;

#[cfg(not(feature = "desktop-glass"))]
fn geometry(layout: &DesktopLayout) -> Geometry {
    Geometry {
        screen: layout.screen,
        client: layout.client,
        glow: layout.glow,
        focus_damage: layout.glow.union(&layout.frame).union(&layout.spine),
    }
}

/// A neo-atrium layout rect as the WM's damage rect (the same four fields).
#[cfg(feature = "desktop-glass")]
fn wm_rect(r: neo_atrium::Rect) -> Rect {
    Rect::new(r.x, r.y, r.w, r.h)
}

/// The WM's damage rect as a neo-atrium layout rect.
#[cfg(feature = "desktop-glass")]
fn atrium_rect(r: Rect) -> neo_atrium::Rect {
    neo_atrium::Rect::new(r.x, r.y, r.w, r.h)
}

#[cfg(feature = "desktop-glass")]
fn geometry(scene: &neo_atrium::BaseScene) -> Geometry {
    let r = wm_rect;
    let l = &scene.layout;
    Geometry {
        screen: r(l.screen),
        client: r(l.client),
        glow: r(l.glow),
        focus_damage: r(l.focus_damage()),
    }
}

struct Scene {
    output: Handle,
    out: Plane,
    base: Plane,
    /// The WM's own copy of the client's committed pixels (S1-F2): the only
    /// client pixels a layer ever points at. Filled from the client's shared
    /// mapping by [`SharedPixels::snapshot`], one committed rect at a time.
    client_copy: Plane,
    glow: Option<Plane>,
    /// The focus-light plane's stride (its own width).
    glow_stride: usize,
    chrome: Chrome,
    geo: Geometry,
    focused: bool,
    /// DS-1: `Some` while the base shows the Home view.
    #[cfg(feature = "desktop-home")]
    home: Option<home::HomeState>,
    /// DI-1a: the WM's pointer (`None`: no route, ADR-074 mouse).
    #[cfg(feature = "desktop-pointer")]
    pointer: Option<pointer::Pointer>,
    /// Where the sprite is drawn on the output (window view only), and
    /// which one.
    #[cfg(feature = "desktop-pointer")]
    sprite_at: Option<(i32, i32)>,
    #[cfg(feature = "desktop-pointer")]
    sprite_shape: pointer::Shape,
    /// DI-1b: the drag outline (where a title-band drag would drop the
    /// frame), drawn over the composite like the sprite.
    #[cfg(feature = "desktop-pointer")]
    outline: Option<Rect>,
    /// Pixels the next present must recompose (a sprite being erased).
    #[cfg(feature = "desktop-pointer")]
    extra_damage: Rect,
    /// DI-1b resize: this session's configure mailbox and the configure it
    /// waits on (`None` until a client is up).
    #[cfg(feature = "desktop-resize")]
    configure: Option<resize::Configure>,
    /// DS-1c: the WM's copy of the Lens's committed pixels (copied through
    /// `SharedPixels`, as for Arthur: S1-F2), composited while the Lens is
    /// shown. Chad DS-1c F1: with the buffer the WM lends every Lens, made
    /// once at the first bloom and kept — a bloom, failed or not, maps and
    /// keeps nothing new.
    #[cfg(feature = "desktop-lens")]
    lens: Option<lens::LensStore>,
    /// DM-1: the transition's two ends, `F` (what was on screen) and `T`
    /// (the state change composed), output-sized, made once at boot.
    #[cfg(feature = "desktop-motion")]
    motion_from: Plane,
    #[cfg(feature = "desktop-motion")]
    motion_to: Plane,
    #[cfg(feature = "desktop-motion")]
    motion_profile: neo_atrium::motion::Profile,
    /// OT-127 I4b: the Lens's bloom in flight, its own writes exempt from the
    /// guard (`spring_own`), a guard's failed present for the next tick, and
    /// (test) the hold's release asking the loop to kill the Lens.
    #[cfg(feature = "desktop-lens-spring")]
    lens_spring: Option<lens_spring::LensSpring>,
    #[cfg(feature = "desktop-lens-spring")]
    spring_own: bool,
    #[cfg(feature = "desktop-lens-spring")]
    spring_fault: Option<i32>,
    #[cfg(feature = "desktop-spring-kill-test")]
    spring_kill: bool,
    /// Boot test: the Home focus the next Home ↔ window transition holds on,
    /// at its mid frame, until a key arrives (the scenario's capture).
    #[cfg(feature = "desktop-motion-boot-test")]
    motion_hold: Option<Handle>,
    /// `desktop-intro`: which card Home shows, and whether NeoFS persists.
    #[cfg(feature = "desktop-intro")]
    intro: intro::State,
    /// `desktop-clock` (OT-85): the readout's minute and the next refresh.
    #[cfg(feature = "desktop-clock")]
    clock: clock::State,
    /// A9-D: the busy emblem Arthur asked for (`OP_BUSY`), until its next
    /// commit.
    #[cfg(feature = "desktop-busy")]
    busy: Option<busy::State>,
    /// OT-66 L2: the lock screen (its plane, field and backoff).
    #[cfg(feature = "login")]
    lock: lock::Screen,
    /// OT-88 A1a: a Super+Tab across clients the pointer tick took, for the
    /// session loop's next turn (`apps::turns`) to act on.
    #[cfg(feature = "atrium-apps")]
    next_client: Option<&'static [u8]>,
    /// A2: a Spine chip the window view's pointer tick took a click on
    /// ([`apps::CHIP_ARTHUR`] or an app chip), for `apps::turns` to act on.
    #[cfg(feature = "atrium-apps")]
    chip_click: Option<usize>,
    /// OT-127 I0: the turn the WM last handed Arthur, and what it saw of it.
    #[cfg(feature = "desktop-workfield")]
    turn: workfield::Turn,
    /// OT-88 A1b: every shown window, its frame and its copy.
    #[cfg(feature = "atrium-windows")]
    wins: alloc::boxed::Box<wins::Wins>,
    /// A1b: a window the pointer tick took a press on, for `apps::turns` to
    /// raise and focus.
    #[cfg(feature = "atrium-windows")]
    window_click: Option<usize>,
}

impl Scene {
    fn new(chrome: Chrome) -> Result<Self, i32> {
        let geo = geometry(&chrome);
        #[cfg(feature = "atrium-windows")]
        let geo_workfield = chrome.layout.workfield;
        let (output, out) = Plane::create(geo.screen.w, geo.screen.h).map_err(|c| 10 + c)?;
        let (_base_handle, base) = Plane::create(geo.screen.w, geo.screen.h).map_err(|c| 20 + c)?;
        let (_copy_handle, client_copy) = Plane::create(BUFFER_W, BUFFER_H).map_err(|c| 50 + c)?;
        // DI-1b resize: one plane for the largest frame's focus light.
        #[cfg(feature = "desktop-resize")]
        let (glow_w, glow_h) = (GLOW_PLANE_W, GLOW_PLANE_H);
        #[cfg(not(feature = "desktop-resize"))]
        let (glow_w, glow_h) = (geo.glow.w, geo.glow.h);
        let glow = if geo.glow.is_empty() {
            None
        } else {
            Some(Plane::create(glow_w, glow_h).map_err(|c| 30 + c)?.1)
        };
        let mut scene = Self {
            output,
            out,
            base,
            client_copy,
            glow,
            glow_stride: glow_w,
            chrome,
            geo,
            focused: false,
            #[cfg(feature = "desktop-home")]
            home: None,
            #[cfg(feature = "desktop-pointer")]
            pointer: None,
            #[cfg(feature = "desktop-pointer")]
            sprite_at: None,
            #[cfg(feature = "desktop-pointer")]
            sprite_shape: pointer::Shape::Arrow,
            #[cfg(feature = "desktop-pointer")]
            outline: None,
            #[cfg(feature = "desktop-pointer")]
            extra_damage: Rect::default(),
            #[cfg(feature = "desktop-resize")]
            configure: None,
            #[cfg(feature = "desktop-lens")]
            lens: Some(lens::LensStore::new()?),
            #[cfg(feature = "desktop-motion")]
            motion_from: Plane::create(geo.screen.w, geo.screen.h)
                .map_err(|c| 60 + c)?
                .1,
            #[cfg(feature = "desktop-motion")]
            motion_to: Plane::create(geo.screen.w, geo.screen.h)
                .map_err(|c| 64 + c)?
                .1,
            #[cfg(feature = "desktop-motion")]
            motion_profile: motion::profile(),
            #[cfg(feature = "desktop-lens-spring")]
            lens_spring: None,
            #[cfg(feature = "desktop-lens-spring")]
            spring_own: false,
            #[cfg(feature = "desktop-lens-spring")]
            spring_fault: None,
            #[cfg(feature = "desktop-spring-kill-test")]
            spring_kill: false,
            #[cfg(feature = "desktop-motion-boot-test")]
            motion_hold: None,
            #[cfg(feature = "desktop-intro")]
            intro: intro::State::default(),
            #[cfg(feature = "desktop-clock")]
            clock: clock::State::default(),
            #[cfg(feature = "desktop-busy")]
            busy: None,
            #[cfg(feature = "login")]
            lock: lock::Screen::default(),
            #[cfg(feature = "atrium-apps")]
            next_client: None,
            #[cfg(feature = "atrium-apps")]
            chip_click: None,
            #[cfg(feature = "desktop-workfield")]
            turn: workfield::Turn::default(),
            #[cfg(feature = "atrium-windows")]
            wins: alloc::boxed::Box::new(wins::Wins::new(geo_workfield)),
            #[cfg(feature = "atrium-windows")]
            window_click: None,
        };
        // A2: the app chips are on the Spine wherever the client table is.
        #[cfg(feature = "atrium-apps")]
        scene.chrome.set_app_chips(true);
        // A1b: the base holds no window; each window is its own layer.
        #[cfg(feature = "atrium-windows")]
        scene.chrome.set_bare(true);
        scene.repaint_chrome(geo.screen);
        Ok(scene)
    }

    /// DI-1a: drain the pointer route in the Home view (no sprite there:
    /// Home is keyboard-driven). Every record is still consumed once.
    #[cfg(feature = "desktop-pointer")]
    fn pointer_idle(&mut self) {
        let Some(pointer) = self.pointer.as_mut() else {
            return;
        };
        let _ = pointer.poll(&pointer::Ctx::default());
        let _ = pointer::take_sak(false);
    }

    /// OT-22: instead of one spin iteration, park until one of `extra`
    /// (channels or input leaves), the pointer route, or the SAK latch is
    /// ready, or `deadline_ns` (absolute monotonic) passes. The caller then
    /// polls exactly as before (the wait is level-triggered, its mask
    /// unused). A failed wait (EAGAIN: no park slot) costs one spin.
    #[cfg(feature = "desktop-park")]
    fn park(&mut self, extra: &[libneo::WaitItem], deadline_ns: u64) -> i64 {
        use libneo::{WAIT_ITEMS_MAX, WAIT_KIND_INPUT, WAIT_KIND_SAK, WaitItem};
        let mut items = [WaitItem::default(); WAIT_ITEMS_MAX];
        let mut n = 0;
        for item in extra.iter().take(WAIT_ITEMS_MAX - 2) {
            items[n] = *item;
            n += 1;
        }
        if let Some(pointer) = self.pointer.as_ref() {
            items[n] = WaitItem {
                handle: pointer.route().0,
                kind: WAIT_KIND_INPUT,
            };
            items[n + 1] = WaitItem {
                handle: 0,
                kind: WAIT_KIND_SAK,
            };
            n += 2;
        }
        // A3p: the idle lock is a time, not an item; a signed-in session
        // never sleeps past it (and, locked, the lock screen gets its tick).
        #[cfg(feature = "login")]
        let deadline_ns = deadline_ns.min(lock::park_deadline_ns());
        // OT-127 I4b (§3.4): a due spring frame is drawn now, and the park
        // never sleeps past the next one. A failed frame is kept for the
        // next tick (the park has no error path).
        #[cfg(feature = "desktop-lens-spring")]
        let deadline_ns = {
            if let Err(code) = self.lens_spring_tick() {
                self.spring_fault.get_or_insert(code);
            }
            deadline_ns.min(self.lens_spring_deadline())
        };
        #[cfg(feature = "desktop-lens-spring")]
        let park_start = monotonic_ns();
        // A1b step 6 (test only): the tick pacing is a time too, every
        // 500 ms (`apps::tick_others`).
        #[cfg(feature = "windows-tick-test")]
        let deadline_ns = deadline_ns.min(monotonic_ns().saturating_add(500_000_000));
        // Work the session loop has latched for its next turn (Super+Tab, a
        // chip or window click) is checked by that loop, before its own park
        // (`park_rule`): this park is shared with Home, the Lens view and
        // the launch-proof wait, which must not spin on a latch it left
        // (audit H1).
        let rc = libneo::sys_wait_any(&items[..n], deadline_ns);
        #[cfg(feature = "desktop-lens-spring")]
        self.lens_spring_parked(park_start);
        // Test only: every park is counted, so `park-latch-test` can show
        // whether Home's loop sleeps or spins.
        #[cfg(feature = "park-latch-test")]
        park_latch_test::PARKS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        // A3p: the first park says the loop parks (rc >= 0: an item was
        // ready; ETIMEDOUT: the deadline), or why it can't (ENOSYS: a kernel
        // without `wait-multiplex`), once.
        #[cfg(feature = "desktop-session-boot-test")]
        {
            use core::sync::atomic::{AtomicBool, Ordering};
            static LOGGED: AtomicBool = AtomicBool::new(false);
            if !LOGGED.swap(true, Ordering::Relaxed) {
                Line::new()
                    .s(b"DESKTOP loop parked rc=")
                    .s(if rc < 0 { b"-" as &[u8] } else { b"" })
                    .n(rc.unsigned_abs())
                    .s(b"\n")
                    .emit();
            }
        }
        if rc == libneo::EAGAIN {
            core::hint::spin_loop();
        }
        rc
    }

    /// DI-1a: hide the sprite; the next present recomposes where it was.
    #[cfg(feature = "desktop-pointer")]
    fn hide_sprite(&mut self) {
        if let Some(at) = self.sprite_at.take() {
            self.extra_damage = pointer::sprite_rect(at, self.sprite_shape, self.geo.screen);
        }
        if let Some(outline) = self.outline.take() {
            self.extra_damage = self.extra_damage.union(&outline);
        }
    }

    /// DI-1a, window view: one pointer/SAK tick. Moves the sprite (damage =
    /// old rect ∪ new rect) and applies a press's or chord's action.
    #[cfg(feature = "desktop-pointer")]
    fn pointer_tick(
        &mut self,
        arthur: Handle,
        wm_focus: &home::HomeFocus,
        escaped: &mut bool,
    ) -> Result<(), i32> {
        // OT-66 L2: locked (or locking now), the lock screen has the turn.
        #[cfg(feature = "login")]
        if lock::service(self)? {
            return Ok(());
        }
        // OT-127 I4b (§3.4): every spinning wait steps the spring here.
        #[cfg(feature = "desktop-lens-spring")]
        self.lens_spring_tick()?;
        let Some(pointer_state) = self.pointer.as_mut() else {
            return Ok(());
        };
        let layout = self.chrome.layout;
        let r = wm_rect;
        // DL-1 (`desktop-full`): a shown Lens is docked to the frame and
        // moves and resizes with it (`Layout::clamp_frame` / `resized` keep
        // the group inside), so the title band and the handles stay live.
        // Kill-switch: without resize (`desktop-lens-pointer` alone) the
        // window stays put while a Lens is up, exactly as DS-1c x DI-1b.
        let window_fixed = cfg!(all(
            feature = "desktop-lens",
            not(feature = "desktop-resize")
        )) && self.chrome.lens_shown();
        // A1b: the window in front is the focused (top) one, wherever it is;
        // another client's window has no title-band move or resize yet (A1c
        // and step 3).
        #[cfg(feature = "atrium-windows")]
        let (front_client, front_frame, front_is_arthur, others, others_len) =
            self.wins.ctx(self.geo.client);
        #[cfg(not(feature = "atrium-windows"))]
        let (front_client, front_frame, front_is_arthur) = (self.geo.client, r(layout.frame), true);
        let ctx = pointer::Ctx {
            client: front_client,
            frame: front_frame,
            spine: r(layout.spine),
            title: if window_fixed {
                Rect::default()
            } else if front_is_arthur {
                r(layout.title_band())
            } else {
                // A1b step 3: any focused window moves by its title band.
                Rect::new(
                    front_frame.x,
                    front_frame.y,
                    front_frame.w,
                    neo_atrium::layout::TITLE_H,
                )
            },
            arthur_focused: !*escaped,
            activator: (!*escaped).then_some(arthur),
            #[cfg(feature = "desktop-resize")]
            resize: (front_is_arthur
                && !window_fixed
                && self.configure.as_ref().is_none_or(|c| c.pending.is_none()))
            .then_some(layout),
            #[cfg(feature = "desktop-lens")]
            chip: r(layout.chip),
            #[cfg(feature = "desktop-lens")]
            lens_chip: if self.chrome.lens_shown() && !self.chrome.lens_selected() {
                r(layout.chip2)
            } else {
                Rect::default()
            },
            #[cfg(feature = "desktop-intro")]
            home: false,
            #[cfg(feature = "atrium-apps")]
            app_chips: {
                let apps = layout.app_chip;
                [
                    if self.chrome.arthur_background() {
                        r(layout.chip)
                    } else {
                        Rect::default()
                    },
                    r(apps[0]),
                    r(apps[1]),
                    r(apps[2]),
                ]
            },
            #[cfg(feature = "atrium-windows")]
            others,
            #[cfg(feature = "atrium-windows")]
            others_len,
        };
        let (moved, press) = pointer_state.poll(&ctx);
        let at = pointer_state.position();
        let shape = pointer_state.shape(&ctx);
        // DI-1b: the outline follows a held drag (where the frame would
        // land); a release keeps it until the move itself repaints (no
        // erase-then-move flicker), or (resize) until the client acks.
        #[cfg(feature = "desktop-resize")]
        let keep = matches!(
            press,
            Some(pointer::Action::Move(..) | pointer::Action::Resize(..))
        ) || self.configure.as_ref().is_some_and(|c| c.pending.is_some());
        #[cfg(not(feature = "desktop-resize"))]
        let keep = matches!(press, Some(pointer::Action::Move(..)));
        let outline = match pointer_state.drag() {
            _ if keep => self.outline,
            Some(pointer::Drag::Move(dx, dy)) if (dx, dy) != (0, 0) && front_is_arthur => {
                let f = layout.frame;
                let (x, y) = layout.clamp_frame(f.x as i64 + dx as i64, f.y as i64 + dy as i64);
                Some(Rect::new(x, y, f.w, f.h))
            }
            // A1b step 3: another client's window, clamped as the window set
            // clamps its move (the frame and its light in the work area).
            #[cfg(feature = "atrium-windows")]
            Some(pointer::Drag::Move(dx, dy)) if (dx, dy) != (0, 0) => {
                Some(self.wins.moved_frame(front_frame, dx, dy))
            }
            #[cfg(feature = "desktop-resize")]
            Some(pointer::Drag::Resize(edges, dx, dy)) if (dx, dy) != (0, 0) => {
                let (x, y, cw, ch) = layout.resized(edges, dx as i64, dy as i64);
                let (fw, fh) = (
                    cw + 2 * neo_atrium::layout::PAD,
                    ch + neo_atrium::layout::TITLE_H + neo_atrium::layout::PAD,
                );
                Some(Rect::new(x, y, fw, fh))
            }
            _ => None,
        };
        let screen = self.geo.screen;
        let mut damage = Rect::default();
        if moved || shape != self.sprite_shape || self.sprite_at.is_none() {
            damage = pointer::sprite_rect(at, shape, screen);
            if let Some(old) = self.sprite_at {
                damage = damage.union(&pointer::sprite_rect(old, self.sprite_shape, screen));
            }
            self.sprite_at = Some(at);
            self.sprite_shape = shape;
        }
        // PR #58 re-check: what a drag frame needs presented is the sprite's
        // rect and the old and the new outline's edges; anything else it
        // presents is over-presented (the control's box).
        #[cfg(feature = "desktop-session-boot-test")]
        let sprite_damage = damage;
        // F7 (drag smoothness): a drag frame recomposes only the old and
        // the new outline's edges, each presented on its own, not the
        // bounding box of the two frames (two whole windows' area per
        // pointer report). Control (`drag-union-damage-control`): the old
        // bounding-box damage.
        let mut edges = [Rect::default(); 8];
        let drag_frame = outline != self.outline;
        #[cfg(feature = "desktop-session-boot-test")]
        let outline_before = self.outline;
        if drag_frame {
            if cfg!(feature = "drag-union-damage-control") {
                for frame in [self.outline, outline].into_iter().flatten() {
                    damage = damage.union(&frame);
                }
            } else {
                for (i, frame) in [self.outline, outline].into_iter().enumerate() {
                    if let Some(frame) = frame {
                        edges[i * 4..i * 4 + 4].copy_from_slice(&pointer::outline_edges(frame));
                    }
                }
            }
            self.outline = outline;
        }
        #[cfg(feature = "desktop-session-boot-test")]
        let started = drag_perf::now();
        let mut presented = 0u64;
        // The sprite's and each edge's rect are composed, then each is
        // committed and presented exactly as itself (PR #58 review: no box
        // around them, so nothing unchanged is presented), with one fence
        // wait for the frame, on the last present.
        let mut written = [Rect::default(); 9];
        for (slot, rect) in written
            .iter_mut()
            .zip(core::iter::once(damage).chain(edges))
        {
            let rect = rect.intersect(&screen);
            if !rect.is_empty() {
                presented += rect.w as u64 * rect.h as u64;
                *slot = self.compose(true, rect).map_err(|c| 100 + c)?;
            }
        }
        self.commit_present_rects(&written).map_err(|c| 100 + c)?;
        #[cfg(feature = "desktop-session-boot-test")]
        if drag_frame {
            let ended = drag_perf::now();
            let mut needed = [Rect::default(); 9];
            needed[0] = sprite_damage;
            for (frame, slot) in [self.outline, outline_before]
                .into_iter()
                .zip(needed[1..].chunks_mut(4))
            {
                if let Some(frame) = frame {
                    slot.copy_from_slice(&pointer::outline_edges(frame));
                }
            }
            drag_perf::frame(
                started,
                ended,
                presented,
                drag_perf::outside(&written, &needed),
            );
        }
        #[cfg(not(feature = "desktop-session-boot-test"))]
        let _ = presented;
        let action = press.or_else(|| pointer::take_sak(!*escaped)).or_else(|| {
            if *escaped {
                pointer::escaped_keys(wm_focus.events)
            } else {
                None
            }
        });
        if let Some(action) = action {
            pointer::apply(self, action, arthur, wm_focus, escaped)?;
        }
        Ok(())
    }

    /// DI-1b: move the window by a title-band drag of `(dx, dy)` (clamped
    /// to the workfield). The client is not told: its surface and pixels are
    /// window-relative, the coordinates it receives are window-relative and
    /// clamped to its surface (so even a grab dragged off-window cannot reveal
    /// where the window is), and nothing else it is sent carries a position.
    /// Repaints the place the frame left and the
    /// place it lands from the base (one blur, in `move_frame`) and presents
    /// both with the drag outline erased.
    #[cfg(feature = "desktop-pointer")]
    fn move_window(&mut self, dx: i32, dy: i32) -> Result<(), i32> {
        // A1b step 3: the focused window moves, whichever it is.
        #[cfg(feature = "atrium-windows")]
        if !self.win_focused_is_arthur() {
            let outline = self.outline.take().unwrap_or_default();
            return self.win_move_focused(dx, dy, outline);
        }
        #[cfg(feature = "desktop-session-boot-test")]
        let started = drag_perf::now();
        let l = self.chrome.layout;
        let (x, y) = l.clamp_frame(l.frame.x as i64 + dx as i64, l.frame.y as i64 + dy as i64);
        let old = self.reach();
        let mut damage = self.outline.take().unwrap_or_default();
        let moved = count_move_blurs(|| self.chrome.move_frame(x, y));
        if moved {
            self.geo = geometry(&self.chrome);
            damage = damage.union(&self.repaint_reframed(old));
        }
        // A1b: Arthur's window in the set follows his layout's frame; the old
        // and the new place are presented apart.
        #[cfg(feature = "atrium-windows")]
        if moved {
            if !damage.is_empty() {
                self.present(true, damage).map_err(|c| 100 + c)?;
            }
            damage = Rect::default();
            self.win_arthur_reframed().map_err(|c| 100 + c)?;
        }
        if !damage.is_empty() {
            self.present(true, damage).map_err(|c| 100 + c)?;
        }
        // OT-127 I0: the Workfield followed the window.
        #[cfg(feature = "desktop-workfield")]
        workfield::sync(self)?;
        #[cfg(feature = "desktop-session-boot-test")]
        drag_perf::released(started);
        // After the present: the witness reads what was shown.
        if moved {
            glass::log_move(self, (l.frame.x, l.frame.y), old);
            #[cfg(feature = "drag-cross-witness")]
            drag_perf::witness(self).map_err(|c| 100 + c)?;
        }
        Ok(())
    }

    /// DI-1b resize: a drag of the frame's `edges` released `(dx, dy)`
    /// from its press. The WM decides the size (bounded, see
    /// [`neo_atrium::Layout::resized`]) and publishes it in the client's
    /// configure mailbox; the outline stays until the client acks
    /// ([`Self::apply_configure`]). Nothing the client is told carries a
    /// position. A drag that changes nothing just erases the outline.
    #[cfg(feature = "desktop-resize")]
    fn request_resize(&mut self, edges: u8, dx: i32, dy: i32) -> Result<(), i32> {
        let l = self.chrome.layout;
        let (x, y, w, h) = l.resized(edges, dx as i64, dy as i64);
        let unchanged = (x, y, w, h) == (l.frame.x, l.frame.y, l.client.w, l.client.h);
        match self.configure.as_mut() {
            Some(configure) if !unchanged && configure.pending.is_none() => {
                configure.publish(x, y, w, h);
                resize::log_request(edges, w, h, configure.pending.map_or(0, |p| p.serial));
                Ok(())
            }
            _ => {
                let damage = self.outline.take().unwrap_or_default();
                if damage.is_empty() {
                    return Ok(());
                }
                self.present(true, damage).map(|_| ()).map_err(|c| 100 + c)
            }
        }
    }

    /// DI-1b resize: the client acked a configure (`OP_CONFIGURE` on its own
    /// surface channel): its buffer now holds that size's picture. Honoured
    /// only if it is exactly the outstanding configure (serial and size — a
    /// client cannot size itself); then the registry bounds its damage by the
    /// new size, the frame takes it (one region blur, as a move), the base is
    /// repainted where the frame was and is, the new picture is copied and
    /// everything is presented with the outline erased.
    #[cfg(feature = "desktop-resize")]
    fn apply_configure(
        &mut self,
        ack: libneo::atrium_protocol::ConfigureSurface,
        registry: &mut SurfaceRegistry,
        identity: libneo::atrium_protocol::Identity,
        client: &SharedPixels,
    ) -> Result<(), Fault> {
        use libneo::atrium_protocol::ProtocolError;
        // An ack with nothing published, or not of what was published, is
        // the client's error: refused, the configure still pending. Past
        // the acks check every failure is the WM's own.
        let pending = self
            .configure
            .as_ref()
            .and_then(|c| c.pending)
            .ok_or(Fault::Client(ProtocolError::BadState.status()))?;
        let published = libneo::atrium_configure::Published {
            serial: pending.serial,
            width: pending.w as u32,
            height: pending.h as u32,
        };
        if ack.identity != identity {
            return Err(Fault::Client(ProtocolError::CapRequired.status()));
        }
        if !libneo::atrium_configure::acks(published, ack.width, ack.height, ack.configure_serial) {
            return Err(Fault::Client(ProtocolError::BadField.status()));
        }
        if let Some(configure) = self.configure.as_mut() {
            configure.pending = None;
        }
        let from = (self.geo.client.w, self.geo.client.h);
        let old = self.reach();
        let mut damage = self.outline.take().unwrap_or_default();
        // The frame first, then the registry's damage bound, so they never
        // disagree (a size the frame cannot take is refused, not half-applied).
        // DL-1 AAG: a configure published before a Lens bloomed (its origin
        // computed with no Lens docked, and maybe before the bloom's slide)
        // is placed where the docked group fits at the acked size; the size
        // is the client's, the place is only ever the WM's.
        let (x, y) = if self.chrome.lens_shown() {
            self.chrome.layout.clamp_frame_for(
                pending.w,
                pending.h,
                pending.x as i64,
                pending.y as i64,
            )
        } else {
            (pending.x, pending.y)
        };
        // DL1-X1 fix-forward: a refit to the docked maximum can be exactly the
        // frame as it is (Arthur already at that size, at the clamp); the ack
        // then changes nothing to place, where `place_frame` would refuse.
        let l = self.chrome.layout;
        let unchanged = (x, y) == (l.frame.x, l.frame.y) && (pending.w, pending.h) == from;
        if !unchanged && !count_move_blurs(|| self.chrome.place_frame(x, y, pending.w, pending.h)) {
            return Err(Fault::Wm(92));
        }
        registry
            .configure_on_channel(ack, identity.surface_cap_provenance)
            .map_err(|_| Fault::Wm(92))?;
        self.geo = geometry(&self.chrome);
        damage = damage.union(&self.repaint_reframed(old));
        spring_guard!(self, self.geo.glow, b"layout");
        if let Some(glow) = self.glow.as_mut() {
            self.chrome
                .fill_glow_strided(glow.slice_mut(), self.glow_stride, self.focused);
        }
        let c = self.geo.client;
        damage = damage.union(&self.take_client(client, Rect::new(0, 0, c.w, c.h)));
        self.present(true, damage).map_err(|c| Fault::Wm(100 + c))?;
        // A1b: Arthur's window in the set takes the resized frame.
        #[cfg(feature = "atrium-windows")]
        self.win_arthur_reframed().map_err(Fault::Wm)?;
        #[cfg(feature = "desktop-workfield")]
        workfield::sync(self).map_err(Fault::Wm)?;
        resize::log_applied(self, from, pending.serial, old, client);
        Ok(())
    }

    /// DI-1b resize: a new client is created at CLIENT_W x CLIENT_H, so a
    /// window resized in an earlier session goes back to that size (same
    /// place) before the client's first commit. In the Home view only the
    /// geometry changes (the view switch repaints the window's regions).
    #[cfg(feature = "desktop-resize")]
    fn reset_client_size(&mut self) -> Result<(), i32> {
        self.configure = None;
        let l = self.chrome.layout;
        let old = self.reach();
        if !count_move_blurs(|| {
            self.chrome
                .place_frame(l.frame.x, l.frame.y, CLIENT_W, CLIENT_H)
        }) {
            return Ok(());
        }
        self.geo = geometry(&self.chrome);
        if self.home.is_some() {
            return Ok(());
        }
        let damage = self.repaint_reframed(old);
        spring_guard!(self, self.geo.glow, b"layout");
        if let Some(glow) = self.glow.as_mut() {
            self.chrome
                .fill_glow_strided(glow.slice_mut(), self.glow_stride, self.focused);
        }
        self.present(false, damage).map_err(|c| 100 + c)?;
        #[cfg(feature = "desktop-workfield")]
        workfield::sync(self)?;
        Ok(())
    }

    /// DI-1b / DL-1: what a frame change repaints, captured before it: the
    /// focus light's reach and (docked) the Lens halo's.
    #[cfg(feature = "desktop-pointer")]
    fn reach(&self) -> [Rect; 2] {
        [self.geo.glow, wm_rect(self.chrome.layout.docked_reach())]
    }

    /// Repaint the base where the frame (and a docked Lens) was and is, in
    /// the window view (never while Home shows: moves, resizes and slides
    /// happen only in the window view); returns the union to present.
    #[cfg(feature = "desktop-pointer")]
    fn repaint_reframed(&mut self, old: [Rect; 2]) -> Rect {
        debug_assert!(self.home.is_none(), "a frame change painted over Home");
        let stride = self.geo.screen.w;
        let mut damage = Rect::default();
        // F7 (drag smoothness): each pixel is painted once. The new reach
        // first, then whatever of the old reach (and of the new reach's
        // second rect) lies outside what is already painted; a short move's
        // old and new frames overlap almost entirely. Painting is per pixel
        // and deterministic, so the base is the same as painting all four.
        let mut painted: alloc::vec::Vec<Rect> = alloc::vec::Vec::new();
        for region in self.reach().into_iter().chain(old) {
            if region.is_empty() {
                continue;
            }
            let mut pieces = alloc::vec![region];
            for done in &painted {
                pieces = pieces
                    .iter()
                    .flat_map(|piece| piece.minus(done))
                    .filter(|piece| !piece.is_empty())
                    .collect();
            }
            for piece in &pieces {
                spring_guard!(self, *piece, b"layout");
                self.chrome.paint_rect(
                    self.base.slice_mut(),
                    stride,
                    self.focused,
                    atrium_rect(*piece),
                );
            }
            painted.push(region);
            damage = damage.union(&region);
        }
        damage
    }

    /// DL-1: before a bloom, slide the window (one move) to where the Lens
    /// fits beside it, if it does not where it is. `Ok` either way: no room
    /// at all is the bloom's own refusal.
    #[cfg(all(feature = "desktop-lens", feature = "desktop-resize"))]
    fn slide_for_lens(&mut self) -> Result<(), i32> {
        let l = self.chrome.layout;
        if l.lens.is_some() {
            return Ok(());
        }
        let Some((x, y)) = l.bloom_origin() else {
            return Ok(());
        };
        self.move_window(x as i32 - l.frame.x as i32, y as i32 - l.frame.y as i32)?;
        lens::log_slide((l.frame.x, l.frame.y), &self.chrome.layout);
        Ok(())
    }

    /// DL-1 fix-forward (Janus DL1-X1): after a bloom, a configure published
    /// while the Lens proof was polled was sized with no Lens docked; a size
    /// the docked group cannot hold is re-published at the docked maximum
    /// (a new serial). Arthur is still parked on its `OP_LAUNCH` reply, so it
    /// reads only the refit, and [`Self::apply_configure`] can always place
    /// the ack inside the group (the DL-1 THINK's stale-configure closure).
    #[cfg(all(feature = "desktop-lens", feature = "desktop-resize"))]
    fn refit_pending_for_dock(&mut self) {
        let (max_w, max_h) = self.chrome.layout.docked_max_client();
        let Some(configure) = self.configure.as_mut() else {
            return;
        };
        let Some(p) = configure.pending else {
            return;
        };
        if p.w <= max_w && p.h <= max_h {
            return;
        }
        let (w, h) = (p.w.min(max_w), p.h.min(max_h));
        configure.publish(p.x, p.y, w, h);
        let serial = configure.pending.map_or(0, |n| n.serial);
        resize::log_refit((p.w, p.h), (w, h), serial);
    }

    /// DM-1: make a state change's present(s) — `finals`, exactly as
    /// without motion — the end frame of a transition over `rects` (what the
    /// change repainted; each is one frame's damage, never the screen).
    /// `anchor`: the iris's centre for Grow / Shrink. Motion off (the
    /// kill-switch): the presents alone. Errors are mapped like the
    /// callers' (`100 +` a present's code).
    #[cfg(feature = "desktop-home")]
    fn transition(
        &mut self,
        kind: neo_atrium::motion::Kind,
        anchor: Rect,
        rects: &[Rect],
        client: bool,
        finals: &[Rect],
    ) -> Result<(), i32> {
        #[cfg(feature = "desktop-motion")]
        let run = self.animate(kind, anchor, rects, client)?;
        #[cfg(not(feature = "desktop-motion"))]
        let _ = (kind, anchor, rects);
        for &f in finals {
            self.present(client, f).map_err(|c| 100 + c)?;
        }
        #[cfg(all(feature = "desktop-motion", feature = "desktop-session-boot-test"))]
        if let Some(run) = run {
            self.log_motion(&run, finals);
        }
        #[cfg(all(feature = "desktop-motion", not(feature = "desktop-session-boot-test")))]
        let _ = run;
        Ok(())
    }

    fn set_focused(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            self.repaint_chrome(self.geo.focus_damage);
        }
    }

    /// S1 repaints its whole (cheap, flat) base on any change.
    #[cfg(not(feature = "desktop-glass"))]
    fn repaint_chrome(&mut self, _damage: Rect) {
        spring_guard!(self, self.geo.screen, b"repaint");
        let layout = self.chrome;
        atrium_desktop::paint_base(
            self.base.slice_mut(),
            layout.screen.w,
            &layout,
            self.focused,
        );
        if let Some(glow) = self.glow.as_mut() {
            atrium_desktop::fill_glow(glow.slice_mut(), &layout, self.focused);
        }
    }

    /// S3 repaints only `damage` of the base, from the cached blurs (no blur
    /// runs here — a scene's blurs are made when it is built, or when a move,
    /// resize or docked Lens changes what lies under its glass).
    #[cfg(feature = "desktop-glass")]
    fn repaint_chrome(&mut self, damage: Rect) {
        // The glow below is the whole plane: a repaint touches it everywhere.
        spring_guard!(self, damage.union(&self.geo.glow), b"repaint");
        let stride = self.geo.screen.w;
        let damage = atrium_rect(damage);
        // DS-1: the Home view is repainted exactly where asked (its callers
        // pass the intent field or the view-switch regions, never a box).
        #[cfg(feature = "desktop-home")]
        if let Some(home) = &self.home {
            // OT-66 L1: a password field paints a dot per byte.
            #[cfg(feature = "login")]
            if home.masked {
                let dots = "\u{2022}".repeat(home.line.as_bytes().len());
                self.chrome.paint_home_view(
                    self.base.slice_mut(),
                    stride,
                    home.view(),
                    &dots,
                    damage,
                );
                return;
            }
            self.chrome.paint_home_view(
                self.base.slice_mut(),
                stride,
                home.view(),
                home.line.as_str(),
                damage,
            );
            return;
        }
        // A focus change touches only disjoint regions whose bounding box
        // spans most of the screen; repaint those, not the box.
        let regions = self.chrome.layout.focus_regions();
        let full = [self.chrome.layout.screen];
        let regions: &[neo_atrium::Rect] = if damage == full[0] { &full } else { &regions };
        for region in regions {
            let part = region.intersect(&damage);
            if !part.is_empty() {
                self.chrome
                    .paint_rect(self.base.slice_mut(), stride, self.focused, part);
            }
        }
        if let Some(glow) = self.glow.as_mut() {
            self.chrome
                .fill_glow_strided(glow.slice_mut(), self.glow_stride, self.focused);
        }
    }

    /// Copy `rect` (client coordinates) of the client's committed pixels
    /// into the WM's own copy; returns it in output coordinates (clipped).
    fn take_client(&mut self, client: &SharedPixels, rect: Rect) -> Rect {
        let r = client.snapshot(rect, self.client_copy.slice_mut());
        Rect::new(self.geo.client.x + r.x, self.geo.client.y + r.y, r.w, r.h)
    }

    /// Recompose `damage` from base + focus light + (optionally) the WM's
    /// copy of the client, then commit exactly that rectangle and present
    /// the full-screen output. Returns the rectangle actually written.
    fn present(&mut self, client: bool, damage: Rect) -> Result<Rect, i32> {
        let written = self.compose(client, damage)?;
        if written.is_empty() {
            return Ok(written);
        }
        self.commit_present(written)?;
        Ok(written)
    }

    /// The composing half of [`Self::present`]: recompose `damage` (and a
    /// pending sprite erase) into the output plane, the drag outline and the
    /// sprite on top. Nothing reaches the screen until [`Self::commit_present`].
    fn compose(&mut self, client: bool, damage: Rect) -> Result<Rect, i32> {
        // OT-66 L2: while locked only the lock's own frame is composed.
        #[cfg(feature = "login")]
        if lock::locked() && !self.lock.painting {
            return Ok(Rect::default());
        }
        let l = self.geo;
        #[cfg(feature = "desktop-pointer")]
        let damage = if self.extra_damage.is_empty() {
            damage
        } else {
            damage.union(&core::mem::take(&mut self.extra_damage))
        };
        // A1b: the window view is every shown window, stacked (§2.2).
        #[cfg(feature = "atrium-windows")]
        if client && self.home.is_none() {
            let written = self.compose_windows(damage)?;
            return Ok(self.overlay(written));
        }
        let mut layers = [Layer {
            pixels: self.base.slice(),
            width: l.screen.w,
            height: l.screen.h,
            stride: l.screen.w,
            x: 0,
            y: 0,
            blend: Blend::Opaque,
        }; 5];
        let mut count = 1;
        if let Some(glow) = self.glow.as_ref() {
            layers[count] = Layer {
                pixels: glow.slice(),
                width: l.glow.w,
                height: l.glow.h,
                stride: self.glow_stride,
                x: l.glow.x,
                y: l.glow.y,
                blend: Blend::Alpha,
            };
            count += 1;
        }
        if client {
            layers[count] = Layer {
                pixels: self.client_copy.slice(),
                width: l.client.w,
                height: l.client.h,
                stride: BUFFER_W,
                x: l.client.x,
                y: l.client.y,
                blend: Blend::Opaque,
            };
            count += 1;
        }
        // A9-D: the busy emblem, over the client it belongs to.
        #[cfg(feature = "desktop-busy")]
        if client && let Some((dest, pixels)) = self.busy_layer() {
            layers[count] = Layer {
                pixels,
                width: dest.w,
                height: dest.h,
                stride: neo_atrium::busy::SIDE,
                x: dest.x,
                y: dest.y,
                blend: Blend::Alpha,
            };
            count += 1;
        }
        // DS-1c: the Lens shows in the window view only.
        #[cfg(feature = "desktop-lens")]
        if let (Some(store), None, Some(lens), true) = (
            self.lens.as_ref(),
            &self.home,
            self.chrome.layout.lens,
            self.chrome.lens_shown(),
        ) {
            layers[count] = Layer {
                pixels: store.copy.slice(),
                width: lens.client.w,
                height: lens.client.h,
                stride: lens.client.w,
                x: lens.client.x,
                y: lens.client.y,
                blend: Blend::Opaque,
            };
            count += 1;
        }
        let written = compose_layers_xrgb8888(
            self.out.slice_mut(),
            l.screen.w,
            l.screen.h,
            l.screen.w,
            &layers[..count],
            damage,
        )
        .map_err(|_| 40)?;
        // OT-127 I4b: a moving spring's frame over the Lens's rects.
        #[cfg(feature = "desktop-lens-spring")]
        self.spring_overlay(written);
        Ok(self.overlay(written))
    }

    /// The drag outline and the sprite over what a compose just wrote.
    fn overlay(&mut self, written: Rect) -> Rect {
        if written.is_empty() {
            return written;
        }
        let l = self.geo;
        // DI-1b: the drag outline, then (DI-1a) the sprite, ride on top,
        // only where this present recomposed.
        #[cfg(feature = "desktop-pointer")]
        if let Some(frame) = self.outline {
            pointer::draw_outline(self.out.slice_mut(), l.screen.w, frame, written);
        }
        #[cfg(feature = "desktop-pointer")]
        if let Some(at) = self.sprite_at {
            pointer::draw(
                self.out.slice_mut(),
                l.screen.w,
                at,
                self.sprite_shape,
                written,
            );
        }
        #[cfg(not(feature = "desktop-pointer"))]
        let _ = l;
        written
    }

    /// Commit exactly `written` of the output plane and present it; wait
    /// for the present's fence.
    fn commit_present(&self, written: Rect) -> Result<(), i32> {
        self.commit_present_rects(&[written])
    }

    /// [`Self::commit_present`] for several rects: each committed and
    /// presented exactly as itself (no box around them), then one fence wait,
    /// on the last present. Presents complete in order and a fence is
    /// satisfied by its own epoch or a later one (`fence_satisfied`), so the
    /// last epoch's fence covers every rect before it (F7: a drag frame's
    /// strips, one fence per frame).
    fn commit_present_rects(&self, rects: &[Rect]) -> Result<(), i32> {
        // OT-66 L2: and only the lock's own frame reaches the screen.
        #[cfg(feature = "login")]
        if lock::locked() && !self.lock.painting {
            return Ok(());
        }
        let mut last = None;
        for written in rects.iter().filter(|r| !r.is_empty()) {
            let rect = encode_damage_rect(
                written.x as u16,
                written.y as u16,
                written.w as u16,
                written.h as u16,
            );
            if sys_buffer_commit_damage(self.output, &rect) != 0 {
                return Err(41);
            }
            let epoch = sys_fb_present(self.output, 0, 0);
            if epoch < 1 {
                return Err(42);
            }
            last = Some(epoch);
        }
        let Some(epoch) = last else {
            return Ok(());
        };
        let mut result = [0u8; PRESENT_RESULT_V1_LEN];
        if sys_present_fence_wait(self.output, epoch as u64, &mut result, 1000) != 0
            || u32::from_le_bytes([result[8], result[9], result[10], result[11]]) != 1
        {
            return Err(43);
        }
        Ok(())
    }
}

pub fn run() -> i32 {
    log(b"DESKTOP session boot compositor=neo-init policy=userland-wm\n");
    let (width, height) = match sys_fb_output_query() {
        Ok(size) => size,
        Err(_) => return 1,
    };
    // Damage rectangles travel as u16 on the wire (DAMAGE_RECT_V1).
    if width > u16::MAX as usize || height > u16::MAX as usize {
        return 2;
    }
    #[cfg(not(feature = "desktop-glass"))]
    let Some(chrome) = atrium_desktop::layout(width, height, CLIENT_W, CLIENT_H) else {
        log(b"DESKTOP output too small for the Arthur surface\n");
        return 3;
    };
    // OT-88 S1: the settings, before the scene that shows them.
    #[cfg(feature = "atrium-settings-store")]
    settings::load();
    #[cfg(feature = "desktop-glass")]
    let build_start = perf::now();
    #[cfg(feature = "desktop-glass")]
    let Some(chrome) = glass::build(width, height) else {
        log(b"DESKTOP output too small for the Arthur surface\n");
        return 3;
    };
    #[cfg(not(feature = "desktop-glass"))]
    let layout = chrome;
    let mut scene = match Scene::new(chrome) {
        Ok(scene) => scene,
        Err(code) => return code,
    };
    let geo = scene.geo;
    #[cfg(feature = "desktop-pointer")]
    {
        scene.pointer = pointer::Pointer::claim(geo.screen);
    }
    #[cfg(feature = "desktop-home")]
    let home_focus = match home::claim_focus() {
        Ok(focus) => focus,
        Err(code) => return code,
    };
    // OT-85: the readout (and the intro's time-aware greeting) only when the
    // kernel has a wall-clock epoch.
    #[cfg(feature = "desktop-clock")]
    clock::start(&mut scene);
    // F11 S1: the setup menu, after the clock is read and before sign-in
    // (setup-menu THINK §2.1).
    // S2 (`setup-store`): an installed system runs it until its store holds
    // a record; a Try session (nothing persists) every boot.
    #[cfg(feature = "setup-menu")]
    if (!cfg!(feature = "setup-store") || setup_menu_due())
        && let Err(code) = setup::run(&mut scene, &home_focus)
    {
        return code;
    }
    // OT-66 L1: sign-in comes first (it shows Home with its own card).
    #[cfg(feature = "login")]
    if let Err(code) = login::gate(&mut scene, &home_focus) {
        return code;
    }
    #[cfg(feature = "arthur-actions-test")]
    permission::seed();
    #[cfg(feature = "desktop-intro")]
    intro::start(&mut scene);
    // OT-87 R4.4b: the Install chip, where this boot shows it.
    #[cfg(all(feature = "installer", feature = "desktop-intro"))]
    installer_view::start(&mut scene);
    #[cfg(feature = "desktop-home")]
    scene.show_home(true, false);
    // First frame: the whole output, before any client exists.
    #[cfg(feature = "desktop-glass")]
    let frame_start = perf::now();
    if let Err(code) = scene.present(false, geo.screen) {
        return 100 + code;
    }
    #[cfg(not(feature = "desktop-glass"))]
    log_layout(&layout);
    #[cfg(feature = "desktop-glass")]
    glass::log_scene(
        &scene.chrome,
        frame_start.wrapping_sub(build_start),
        perf::now().wrapping_sub(frame_start),
    );
    #[cfg(feature = "desktop-glass")]
    let mut frames = perf::FrameStats::default();
    let mut clients = Clients::new(width, height);
    // DS-1b: the session broker's LaunchCap table (ADVISORY — the kernel
    // still lets any process spawn by name; OT-66 gates it later).
    #[cfg(feature = "desktop-home")]
    let mut broker = libneo::atrium_launch::LaunchBroker::new();
    // Chad #177 item 4 (`desktop_home_cycle`): Home -> Arthur -> Home rounds
    // before the scripted one, each mapping a new Arthur buffer into this
    // long-lived WM (an Arthur built for the test ends its session after
    // answering the intent "cycle"). The kernel's borrowed-pin cap is cut to
    // 8 for it, so a mapping kept past its round fails a later one.
    #[cfg(feature = "desktop-home-cycle-test")]
    for round in 0..DESKTOP_HOME_CYCLE_ROUNDS {
        let code = arthur_session(
            &mut scene,
            &mut clients,
            #[cfg(feature = "desktop-glass")]
            &mut frames,
            b"cycle",
            &home_focus,
            &mut broker,
        );
        if code != 0 {
            log(b"DESKTOP home cycle round failed\n");
            let _ = round;
            return code;
        }
        if let Err(code) = home::return_home(&mut scene, &home_focus) {
            return code;
        }
    }
    #[cfg(feature = "desktop-home-cycle-test")]
    log(b"DESKTOP home cycle rounds=10 ok\n");
    // Logged only once Home is on screen: typing may start from here.
    #[cfg(feature = "desktop-home")]
    log(b"DESKTOP home ready focus=wm-home input=adr074-own field=intent\n");
    // OT-66 L1's boot tests end once sign-in has started the session (Home,
    // the WM's own focus); DS-1's own scenarios cover what follows.
    #[cfg(feature = "login-record-guard-test")]
    login::record_guard_test();
    #[cfg(feature = "login")]
    if cfg!(all(
        feature = "login-boot-test",
        not(feature = "lock-boot-test")
    )) {
        log(b"LOGIN session started view=home\n");
        return 0;
    }
    // OT-66 L2: the lock scenarios go on into the session.
    #[cfg(feature = "lock-boot-test")]
    log(b"LOGIN session started view=home\n");
    #[cfg(feature = "desktop-intro")]
    intro::log_start(&scene);

    #[cfg(not(feature = "desktop-home"))]
    return arthur_session(
        &mut scene,
        &mut clients,
        #[cfg(feature = "desktop-glass")]
        &mut frames,
        &[],
    );

    // DS-1: Home holds the keyboard until the user names an intent; Enter
    // launches Arthur with it, and Arthur's exit hands the keyboard back.
    // (The boot test runs one Home -> Arthur -> Home round, then ends.)
    #[cfg(feature = "desktop-home")]
    #[cfg_attr(
        all(
            feature = "desktop-session-boot-test",
            not(any(feature = "arthur-actions-test", feature = "arthur-stall-test"))
        ),
        allow(clippy::never_loop)
    )]
    loop {
        let intent = match home::read_intent(&mut scene, &home_focus) {
            Ok(intent) => intent,
            Err(code) => return code,
        };
        // Chad DS-1ab F1 (re-check): Home stays on screen — and its route
        // live — while Arthur is spawned and handshaken; the window view is
        // presented only inside the launch's `HANDOFF`, after the route moved
        // to Arthur and Arthur discarded its queue. A key typed once the
        // window shows is Arthur's; one typed while Home still shows is Home's
        // (and Home's next turn discards it), never lost between the two.
        let code = arthur_session(
            &mut scene,
            &mut clients,
            &mut frames,
            intent.as_bytes(),
            &home_focus,
            &mut broker,
        );
        if code != 0 {
            return code;
        }
        if let Err(code) = home::return_home(&mut scene, &home_focus) {
            return code;
        }
        // OT-133 (Depak 4): Arthur was ended; Home says so on screen.
        #[cfg(all(
            not(feature = "atrium-apps"),
            feature = "arthur-contained",
            feature = "desktop-intro"
        ))]
        if ARTHUR_FAILED.swap(false, core::sync::atomic::Ordering::Relaxed)
            && let Err(code) = intro::show_notice(&mut scene)
        {
            return code;
        }
        // #138 re-check 4: the permission boots go on to a new Arthur after
        // his exit; they end at their last unlock (`lock::test::UNLOCKS`).
        #[cfg(all(
            feature = "desktop-session-boot-test",
            not(any(feature = "arthur-actions-test", feature = "arthur-stall-test"))
        ))]
        return 0;
    }
}

/// Chad #177 item 4: a compositor-role buffer mapping, unmapped (its pin
/// and charge released) when this drops.
struct BufferMapping(*const u8);

impl Drop for BufferMapping {
    fn drop(&mut self) {
        let _ = libneo::sys_buffer_unmap(self.0);
    }
}

/// The module the WM launches Arthur from.
const ARTHUR_MODULE: &str = "arthur";

/// OT-88 A1: connect one client. Spawn it with `spawn` over a new session
/// channel, then the ADR-073 surface handshake: its `ROLE_TEXT` surface,
/// the read-only buffer import, its first whole-surface commit, its focus
/// request, and its ACTIVATE-only activator (proved unable to receive).
/// Nothing here is particular to Arthur but the `B` control byte and the
/// surface size, which every client meets today. Codes 4-20 as before.
/// A client's surface namespace and the buffer provenance its import must
/// carry (Arthur's are [`NS`] and [`BUFFER_CAP_PROVENANCE`]).
#[derive(Clone, Copy)]
struct ClientIds {
    namespace: u64,
    buffer_provenance: u64,
}

const ARTHUR_IDS: ClientIds = ClientIds {
    namespace: NS,
    buffer_provenance: BUFFER_CAP_PROVENANCE,
};

/// How a handshake talks to its client (OT-88 A1a, app-model THINK §2.3
/// item 7). Arthur's waits as it always has. Every other client's steps are
/// tries (`SYS_TRY_RECV` and A0k's `SYS_TRY_SEND` / `SYS_TRY_GRANT` /
/// `SYS_TRY_RECV_GRANT`) against one deadline, so a client that stalls at any
/// step costs the WM at most that long and then fails its own connect.
#[derive(Clone, Copy)]
enum Link {
    Blocking,
    // Built in every configuration, so the `Blocking` checks stay refutable;
    // only the client table (`atrium-apps`) makes one.
    #[cfg_attr(not(feature = "atrium-apps"), allow(dead_code))]
    Bounded {
        /// `CLOCK_MONOTONIC` ns.
        deadline: u64,
    },
    /// OT-133 (`arthur-contained`): Arthur's in image A. Bounded, and between
    /// tries the WM serves the lock and the pointer, so no wait on him can
    /// hold off the lock.
    #[cfg(feature = "arthur-contained")]
    Served {
        /// `CLOCK_MONOTONIC` ns.
        deadline: u64,
    },
}

/// What a link runs between its tries: nothing (`None`: a yield), or
/// (OT-133, [`Link::Served`]) the scene, whose lock and pointer are served.
type Serve<'a> = Option<&'a mut Scene>;

/// OT-133: a WM failure while a served link served the lock (its code), taken
/// by the link's caller so it is reported as the WM's, never as the client's.
#[cfg(feature = "arthur-contained")]
static WM_FAULT: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);

/// The WM failure a served link recorded, if any (and clear it).
#[cfg(feature = "arthur-contained")]
fn take_wm_fault() -> Option<i32> {
    match WM_FAULT.swap(0, core::sync::atomic::Ordering::Relaxed) {
        0 => None,
        code => Some(code),
    }
}

impl Link {
    /// A bounded link that expires `ns` from now.
    #[cfg(feature = "atrium-apps")]
    fn within(ns: u64) -> Self {
        Link::Bounded {
            deadline: monotonic_ns().saturating_add(ns),
        }
    }

    /// OT-133: a served link that expires `ns` from now.
    #[cfg(feature = "arthur-contained")]
    fn served(ns: u64) -> Self {
        Link::Served {
            deadline: monotonic_ns().saturating_add(ns),
        }
    }

    /// Bounded: run the try `op` until it stops answering `EAGAIN`, or the
    /// deadline passes (then `EAGAIN` itself). Every caller has already taken
    /// `Blocking` to its own blocking call, so there it is never reached.
    /// Served: the same, with `serve`'s lock and pointer served between tries;
    /// a WM failure there ends the wait (`EIO`, its code in [`WM_FAULT`]).
    fn retry(self, serve: Serve<'_>, mut op: impl FnMut() -> i64) -> i64 {
        #[cfg(not(feature = "arthur-contained"))]
        let _ = serve;
        match self {
            Link::Blocking => libneo::EAGAIN,
            Link::Bounded { deadline } => loop {
                let r = op();
                if r != libneo::EAGAIN || monotonic_ns() >= deadline {
                    return r;
                }
                libneo::sys_sched_yield();
            },
            #[cfg(feature = "arthur-contained")]
            Link::Served { deadline } => {
                let mut serve = serve;
                loop {
                    let r = op();
                    if r != libneo::EAGAIN || monotonic_ns() >= deadline {
                        return r;
                    }
                    match serve.as_deref_mut() {
                        Some(scene) => {
                            if let Err(code) = serve_wait(scene) {
                                WM_FAULT.store(code, core::sync::atomic::Ordering::Relaxed);
                                return libneo::EIO;
                            }
                        }
                        None => libneo::sys_sched_yield(),
                    }
                }
            }
        }
    }

    fn recv_request(self, serve: Serve<'_>, channel: Handle) -> Result<(Header, Request), i64> {
        if let Link::Blocking = self {
            return recv_request(channel);
        }
        let mut bytes = [0u8; libneo::atrium_protocol::MAX_MESSAGE_LEN];
        let len = self.retry(serve, || libneo::sys_try_recv(channel, &mut bytes));
        if len <= 0 {
            return Err(len);
        }
        decode_request(&bytes[..len as usize]).map_err(|_| libneo::EINVAL)
    }

    fn send(self, serve: Serve<'_>, channel: Handle, bytes: &[u8]) -> bool {
        if let Link::Blocking = self {
            return sys_send(channel, bytes) == bytes.len() as i64;
        }
        self.retry(serve, || libneo::sys_try_send(channel, bytes)) == bytes.len() as i64
    }

    fn recv_control(self, serve: Serve<'_>, channel: Handle, expected: u8) -> bool {
        if let Link::Blocking = self {
            return recv_control(channel, expected);
        }
        let mut byte = [0u8; 1];
        self.retry(serve, || libneo::sys_try_recv(channel, &mut byte)) == 1 && byte[0] == expected
    }

    fn recv_grant(
        self,
        serve: Serve<'_>,
        channel: Handle,
        rights: CapRights,
    ) -> Result<Handle, i64> {
        if let Link::Blocking = self {
            return sys_recv_grant(channel, rights);
        }
        let mut got = Err(libneo::EAGAIN);
        let r = self.retry(serve, || {
            got = libneo::sys_try_recv_grant(channel, rights);
            match got {
                Ok(_) => 0,
                Err(e) => e,
            }
        });
        // A served wait the WM ended (`EIO`) is no grant.
        if r == libneo::EIO && got.is_err() {
            return Err(libneo::EIO);
        }
        got
    }

    fn send_reply(
        self,
        serve: Serve<'_>,
        channel: Handle,
        opcode: u16,
        request_id: u64,
        identity: libneo::atrium_protocol::Identity,
    ) -> bool {
        if let Link::Blocking = self {
            return send_reply(channel, opcode, request_id, identity);
        }
        let bytes = encode_reply(Reply {
            opcode,
            request_id,
            status: 0,
            identity,
        });
        self.send(serve, channel, &bytes)
    }

    /// [`grant_over`] on this link: `O`, the peer's `R`, the grant, `A`.
    fn grant_over(
        self,
        mut serve: Serve<'_>,
        channel: Handle,
        handle: Handle,
        rights: CapRights,
    ) -> bool {
        if let Link::Blocking = self {
            return grant_over(channel, handle, rights);
        }
        self.send(serve.as_deref_mut(), channel, b"O")
            && self.recv_control(serve.as_deref_mut(), channel, b'R')
            && self.retry(serve.as_deref_mut(), || {
                libneo::sys_try_grant(channel, handle, rights)
            }) == 0
            && self.recv_control(serve, channel, b'A')
    }
}

/// A3p x #138: how often a parked image-A WM retries a reply owed to Arthur
/// (the client table's `apps::PARK_TICK_NS`).
#[cfg(all(feature = "desktop-park", not(feature = "atrium-apps")))]
const ARTHUR_REPLY_TICK_NS: u64 = 10_000_000;

/// A reply to Arthur is never a wait: with the client table (PR #15 review
/// item 3), and in image A without it (#138 re-check 3, Chad). While his
/// session is armed, a reply on his surface channel is a try; if he isn't
/// parked in his receive, it is owed, and the session loop retries it each
/// pass and takes no request of his meanwhile, while it keeps serving the lock
/// and the input. One implementation; the builds differ only in the bound
/// [`flush`] is given.
mod arthur_reply {
    use super::monotonic_ns;
    use core::cell::UnsafeCell;
    use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use libneo::atrium_protocol::REPLY_LEN;
    use libneo::{EAGAIN, ENOSYS, Handle};

    #[derive(Clone, Copy)]
    struct Pending {
        bytes: [u8; REPLY_LEN],
        since: u64,
    }

    /// The reply owed to Arthur. Only the session loop's thread touches it;
    /// the flag makes that a checked claim rather than an assumption.
    struct ArthurOwed {
        busy: AtomicBool,
        reply: UnsafeCell<Option<Pending>>,
    }

    // SAFETY: `reply` is only reached through `with`, which holds `busy`.
    unsafe impl Sync for ArthurOwed {}

    impl ArthurOwed {
        fn with<R>(&self, f: impl FnOnce(&mut Option<Pending>) -> R) -> R {
            while self.busy.swap(true, Ordering::Acquire) {
                core::hint::spin_loop();
            }
            // SAFETY: `busy` is held: no other reference to `reply` exists.
            let r = f(unsafe { &mut *self.reply.get() });
            self.busy.store(false, Ordering::Release);
            r
        }
    }

    static ARTHUR_OWED: ArthurOwed = ArthurOwed {
        busy: AtomicBool::new(false),
        reply: UnsafeCell::new(None),
    };
    /// Arthur's surface channel while his replies are tries (`u32::MAX`: off).
    static ARTHUR_SURFACE: AtomicU32 = AtomicU32::new(u32::MAX);

    /// Arthur's replies on `surface` become tries from here on.
    pub fn arm(surface: Handle) {
        ARTHUR_OWED.with(|owed| *owed = None);
        ARTHUR_SURFACE.store(surface.0, Ordering::Relaxed);
    }

    /// Arthur's session ended: his replies (and any owed one) are gone.
    pub fn disarm() {
        ARTHUR_SURFACE.store(u32::MAX, Ordering::Relaxed);
        ARTHUR_OWED.with(|owed| *owed = None);
    }

    /// Image A: armed for one Arthur session, disarmed when it ends.
    #[cfg(all(not(feature = "atrium-apps"), feature = "desktop-pointer"))]
    pub struct Armed;

    #[cfg(all(not(feature = "atrium-apps"), feature = "desktop-pointer"))]
    impl Armed {
        pub fn new(surface: Handle) -> Self {
            arm(surface);
            Armed
        }
    }

    #[cfg(all(not(feature = "atrium-apps"), feature = "desktop-pointer"))]
    impl Drop for Armed {
        fn drop(&mut self) {
            disarm();
        }
    }

    /// `super::reply_send` for Arthur's surface channel: `None` for any other
    /// channel, or a kernel without the try-send (the blocking send, as
    /// before). A try that finds him parked delivers it; `EAGAIN` makes it
    /// owed (true: the loop retries it); anything else is his channel
    /// failing (false).
    pub fn defer(channel: Handle, bytes: &[u8; REPLY_LEN]) -> Option<bool> {
        if ARTHUR_SURFACE.load(Ordering::Relaxed) != channel.0 {
            return None;
        }
        // One request in flight: the loop takes no request of his while a
        // reply is owed, so there is never a second one to queue.
        if ARTHUR_OWED.with(|owed| owed.is_some()) {
            return Some(false);
        }
        match libneo::sys_try_send(channel, bytes) {
            r if r == REPLY_LEN as i64 => Some(true),
            ENOSYS => None,
            EAGAIN => {
                ARTHUR_OWED.with(|owed| {
                    *owed = Some(Pending {
                        bytes: *bytes,
                        since: monotonic_ns(),
                    })
                });
                Some(true)
            }
            _ => Some(false),
        }
    }

    /// Whether a reply to Arthur is still owed (his next request waits).
    pub fn owed() -> bool {
        ARTHUR_OWED.with(|owed| owed.is_some())
    }

    /// Proof that nothing is owed to Arthur (#138 re-check 4, Dexter 515).
    /// A step that leaves his session loop and can wait on him (Home's
    /// resume, the wait for his exit) takes one, so it can't start with his
    /// reply still owed: only [`settle`] makes it.
    pub struct Settled(());

    /// The image-A bound on an owed reply before a step that leaves the loop:
    /// past it, Arthur is hung (his failure).
    #[cfg(not(feature = "atrium-apps"))]
    pub const SETTLE_NS: u64 = 5_000_000_000;

    /// Deliver the reply owed to Arthur, if any, before a step that leaves
    /// his session loop. Between tries it runs `between`, which serves the
    /// lock and the input. `Ok(Err(why))`: owed past `bound` ("hung") or his
    /// channel gone ("gone"); the reply is dropped and the caller ends his
    /// session. `Err(code)`: `between` failed (the WM's own failure).
    pub fn settle(
        bound: u64,
        mut between: impl FnMut() -> Result<(), i32>,
    ) -> Result<Result<Settled, &'static [u8]>, i32> {
        loop {
            if let Err(why) = flush(Some(bound)) {
                ARTHUR_OWED.with(|owed| *owed = None);
                return Ok(Err(why));
            }
            if !owed() {
                return Ok(Ok(Settled(())));
            }
            between()?;
        }
    }

    /// Retry the reply owed to Arthur: delivered, still owed, or his channel
    /// gone (`Err`). `bound`: with the client table, owed past it is Arthur
    /// hung, his failure, contained. Image A has no bound (`None`): an Arthur
    /// that never takes his reply stalls only his own requests, never the WM,
    /// whose loop keeps serving the lock and the input.
    pub fn flush(bound: Option<u64>) -> Result<(), &'static [u8]> {
        let surface = Handle(ARTHUR_SURFACE.load(Ordering::Relaxed));
        ARTHUR_OWED.with(|owed| {
            let Some(pending) = *owed else {
                return Ok(());
            };
            match libneo::sys_try_send(surface, &pending.bytes) {
                r if r == REPLY_LEN as i64 => {
                    *owed = None;
                    Ok(())
                }
                EAGAIN
                    if bound.is_none_or(|ns| monotonic_ns().saturating_sub(pending.since) < ns) =>
                {
                    Ok(())
                }
                EAGAIN => Err(&b"hung"[..]),
                _ => Err(&b"gone"[..]),
            }
        })
    }
}

/// `CLOCK_MONOTONIC` in ns (`u64::MAX` if the clock fails: every deadline
/// then reads as passed, fail closed).
fn monotonic_ns() -> u64 {
    libneo::sys_clock_gettime(libneo::CLOCK_MONOTONIC).unwrap_or(u64::MAX)
}

fn connect(
    scene: &mut Scene,
    (width, height): (usize, usize),
    ids: ClientIds,
    spawn: fn(Handle) -> Result<libneo::ProcessHandle, i32>,
    shown: bool,
    link: Link,
    spawned: &mut Option<libneo::ProcessHandle>,
) -> Result<Client, i32> {
    let (session, client_end) = match sys_chan_create() {
        Ok(pair) => pair,
        Err(_) => return Err(4),
    };
    let process = match spawn(client_end) {
        Ok(process) => process,
        Err(code) => {
            let _ = libneo::sys_channel_close(session);
            let _ = libneo::sys_channel_close(client_end);
            return Err(code);
        }
    };
    *spawned = Some(process);
    // OT-88 A1a: a client whose handshake fails is ended, never left
    // half-connected: its session channel closed and its process killed.
    // Arthur's is reaped here as before; any other client's reap is the
    // table's, without waiting on it (`apps::Dying`).
    // The client is killed before the session's ends are closed: closing
    // them is then only the WM's release, never a signal to a live client.
    handshake(
        scene,
        (width, height),
        ids,
        (session, client_end),
        process,
        shown,
        link,
    )
    .inspect_err(|_| {
        let _ = libneo::sys_kill(process);
        let _ = libneo::sys_channel_close(session);
        let _ = libneo::sys_channel_close(client_end);
        if let Link::Blocking = link {
            let _ = sys_wait(process, 0);
        }
    })
    // OT-133: image A's Arthur is reaped without blocking on him (a killed
    // process isn't reaped at once), the lock served meanwhile.
    .inspect_err(|_| {
        #[cfg(feature = "arthur-contained")]
        if let Link::Served { .. } = link {
            let _ = reap_served(scene, process, ARTHUR_STEP_NS);
        }
    })
}

/// PR #15 review item 3 (input C): the handles a handshake has made or been
/// granted so far. A failed handshake closes them all when this drops; a
/// successful one hands them to the `Client` ([`HandshakeHeld::keep`]).
/// Declared before the buffer mapping, so a failure unmaps first and closes
/// the buffer handle after.
struct HandshakeHeld([Option<Handle>; 4]);

impl HandshakeHeld {
    fn hold(&mut self, handle: Handle) -> Handle {
        if let Some(slot) = self.0.iter_mut().find(|h| h.is_none()) {
            *slot = Some(handle);
        }
        handle
    }

    fn keep(mut self) {
        self.0 = [None; 4];
    }
}

impl Drop for HandshakeHeld {
    fn drop(&mut self) {
        for handle in self.0.into_iter().flatten() {
            let _ = libneo::sys_channel_close(handle);
        }
    }
}

/// [`connect`]'s handshake on a spawned client's `session`.
fn handshake(
    scene: &mut Scene,
    (width, height): (usize, usize),
    ids: ClientIds,
    (session, session_peer): (Handle, Handle),
    process: libneo::ProcessHandle,
    shown: bool,
    link: Link,
) -> Result<Client, i32> {
    let mut registry = SurfaceRegistry::new(ids.namespace, width as u32, height as u32);
    let mut held = HandshakeHeld([None; 4]);
    let (create_header, create) = match link.recv_request(Some(&mut *scene), session) {
        // The surface must be exactly the buffer it will attach: the
        // registry bounds a damage rect by the size declared here.
        Ok((header, Request::Create(create)))
            if create.role == ROLE_TEXT
                && create.width == CLIENT_W as u32
                && create.height == CLIENT_H as u32 =>
        {
            (header, create)
        }
        _ => return Err(5),
    };
    let (surface, surface_client) = match sys_chan_create() {
        Ok((surface, peer)) => (held.hold(surface), held.hold(peer)),
        Err(_) => return Err(6),
    };
    let identity = match registry.create(create, SURFACE_CAP_PROVENANCE) {
        Ok(identity) => identity,
        Err(_) => return Err(7),
    };
    // F11 S5: Arthur decodes his own keys, so his create reply carries the
    // session's keyboard layout (the other clients type no text and decode
    // the plain reply).
    #[cfg(feature = "keyboard-layouts")]
    let replied = if ids.namespace == NS {
        let bytes = libneo::atrium_protocol::encode_create_reply(
            Reply {
                opcode: OP_CREATE_SURFACE,
                request_id: create_header.request_id,
                status: 0,
                identity,
            },
            u32::from(neo_atrium::keys::layout()),
        );
        match link {
            Link::Blocking => reply_send(session, &bytes),
            _ => link.send(Some(&mut *scene), session, &bytes),
        }
    } else {
        link.send_reply(
            Some(&mut *scene),
            session,
            OP_CREATE_SURFACE,
            create_header.request_id,
            identity,
        )
    };
    #[cfg(not(feature = "keyboard-layouts"))]
    let replied = link.send_reply(
        Some(&mut *scene),
        session,
        OP_CREATE_SURFACE,
        create_header.request_id,
        identity,
    );
    if !replied
        || !link.grant_over(
            Some(&mut *scene),
            session,
            surface_client,
            FULL_CHANNEL_RIGHTS,
        )
    {
        return Err(8);
    }
    // Arthur proves its own scanout bypass is refused before attaching.
    if !link.recv_control(Some(&mut *scene), session, b'B') {
        return Err(9);
    }

    let (import_header, import) = match link.recv_request(Some(&mut *scene), surface) {
        Ok((header, Request::ImportAttach(import))) => (header, import),
        _ => return Err(10),
    };
    if !link.send(Some(&mut *scene), surface, b"R") {
        return Err(11);
    }
    let read_only = CapRights::new(
        meta_rights::USE,
        ATRIUM_MAP_READ | ATRIUM_QUERY | ATRIUM_PRESENT,
    );
    let buffer = match link.recv_grant(Some(&mut *scene), surface, read_only) {
        Ok(buffer) => held.hold(buffer),
        Err(_) => return Err(12),
    };
    let mut desc = [0u8; BUFFER_DESC_V1_LEN];
    let expected = encode_buffer_desc(
        BUFFER_W as u32,
        BUFFER_H as u32,
        BUFFER_STRIDE as u32,
        FORMAT_XRGB8888_LE,
        BUFFER_BYTES,
    );
    if sys_buffer_query(buffer, &mut desc) != 0 || desc != expected {
        return Err(13);
    }
    // The compositor role may only map Arthur's pixels read-only.
    if sys_buffer_map(buffer, 0).is_ok() {
        return Err(14);
    }
    let client_pixels = match sys_buffer_map(buffer, 1) {
        Ok(ptr) => ptr as *const u32,
        Err(_) => return Err(15),
    };
    // Chad #177 item 4: unmapped when the handshake fails or, once it is
    // the `Client`'s, when the client is dropped. Declared before `client`,
    // so on a failed handshake `client` (the only view of the pages) drops
    // first.
    let mapping = BufferMapping(client_pixels as *const u8);
    // SAFETY: the RO compositor mapping covers the validated descriptor
    // (exactly BUFFER_W * BUFFER_H tightly packed pixels) and stays mapped
    // until `mapping` drops: here, after `client`, or as the `Client`'s
    // `_mapping`, after its `pixels`. Arthur keeps writing
    // those pages, so the WM never forms a reference over them: it reads them
    // only through `SharedPixels` (S1-F2).
    let client = unsafe { SharedPixels::new(client_pixels, BUFFER_W, BUFFER_H) };
    if registry
        .import_attach_on_channel(
            import,
            identity.surface_cap_provenance,
            ids.buffer_provenance,
        )
        .is_err()
        || !link.send_reply(
            Some(&mut *scene),
            surface,
            OP_IMPORT_ATTACH_BUFFER,
            import_header.request_id,
            identity,
        )
    {
        return Err(16);
    }

    // Arthur's first commit. Its damage must cover the whole client (Arthur
    // paints its chrome first): the WM's copy starts as zeroed pages, so a
    // smaller first rect would show zeros in Arthur's own window only.
    handle_commit(
        surface,
        &mut registry,
        identity,
        scene,
        &client,
        shown,
        link,
    )?;

    let (focus_header, focus) = match link.recv_request(Some(&mut *scene), surface) {
        Ok((header, Request::Focus(focus))) => (header, focus),
        _ => return Err(17),
    };
    if registry.focus_request_on_channel(
        focus,
        identity.surface_cap_provenance,
        |surface_id, role| surface_id == identity.surface_id && role == ROLE_TEXT,
    ) != Ok(true)
        || !link.send_reply(
            Some(&mut *scene),
            surface,
            OP_FOCUS_REQUEST,
            focus_header.request_id,
            identity,
        )
    {
        return Err(18);
    }
    let activator = match link.recv_grant(
        Some(&mut *scene),
        session,
        CapRights::new(meta_rights::USE, ATRIUM_FOCUS_ACTIVATE),
    ) {
        Ok(activator) => held.hold(activator),
        Err(_) => return Err(19),
    };
    // The WM's handle can only ACTIVATE: it can never read a keystroke.
    let mut poison = [0xA5; INPUT_EVENT_V1_LEN];
    if sys_input_focus_recv(activator, &mut poison) != EPERM || poison != [0xA5; INPUT_EVENT_V1_LEN]
    {
        return Err(20);
    }
    held.keep();
    Ok(Client {
        session,
        session_peer,
        surface,
        surface_peer: surface_client,
        process,
        buffer,
        activator,
        registry,
        identity,
        pixels: client,
        generation: 0,
        _mapping: mapping,
    })
}

/// One Arthur session: [`connect`] (spawn, the ADR-073 surface handshake,
/// ACTIVATE-only focus) into entry 0 of the client table, then commits until
/// Arthur destroys its surface and exits, and the entry is cleared. `intent`
/// (DS-1) is handed to Arthur after the handshake as its first input line.
fn arthur_session(
    scene: &mut Scene,
    clients: &mut Clients,
    #[cfg(feature = "desktop-glass")] frames: &mut perf::FrameStats,
    intent: &[u8],
    #[cfg(feature = "desktop-home")] home_focus: &home::HomeFocus,
    #[cfg(feature = "desktop-home")] broker: &mut libneo::atrium_launch::LaunchBroker,
) -> i32 {
    let mut serving = false;
    let code = arthur_session_turns(
        scene,
        clients,
        #[cfg(feature = "desktop-glass")]
        frames,
        intent,
        #[cfg(feature = "desktop-home")]
        home_focus,
        #[cfg(feature = "desktop-home")]
        broker,
        &mut serving,
    );
    #[cfg(not(any(feature = "atrium-apps", feature = "arthur-contained")))]
    let _ = serving;
    // PR #15 review item 3: a session that ended early (his channel failing,
    // his reply never taken) ends Arthur the way any client ends: his session
    // closed, killed, reaped without waiting past the grace, his handles
    // released. (The other clients went with `apps::Session`.)
    // OT-133 (`arthur-contained`): image A ends him the same way.
    #[cfg(any(feature = "atrium-apps", feature = "arthur-contained"))]
    if let Some(arthur) = clients.slots[ARTHUR].as_ref() {
        let _ = libneo::sys_channel_close(arthur.session);
        let _ = libneo::sys_kill(arthur.process);
        #[cfg(feature = "atrium-apps")]
        let _ = apps::reap_bounded(arthur.process);
        #[cfg(not(feature = "atrium-apps"))]
        let _ = reap_served(scene, arthur.process, ARTHUR_STEP_NS);
        for handle in [
            arthur.surface,
            arthur.surface_peer,
            arthur.buffer,
            arthur.activator,
            arthur.session_peer,
            Handle(arthur.process.0),
        ] {
            let _ = libneo::sys_channel_close(handle);
        }
        #[cfg(feature = "atrium-apps")]
        log(b"DESKTOP apps arthur ended early\n");
        #[cfg(not(feature = "atrium-apps"))]
        log(b"DESKTOP arthur ended early\n");
    }
    // Chad #177 item 4: Arthur's entry (and with it his buffer mapping, so
    // its pin and charge) is cleared on every path, an early error included.
    clients.slots[ARTHUR] = None;
    // PR #15 re-check item 3: before his session serves (no other client
    // exists yet), a failure of his own (his handshake, his `G`/`M`, his
    // launch handoff's discard) ends him alone too (`connect` or the block
    // above ended him): the WM goes back to Home rather than ending the
    // desktop. (Failures once his session serves are contained in it.)
    #[cfg(all(not(feature = "atrium-apps"), feature = "arthur-contained"))]
    if !serving && arthur_failed_starting(code) {
        log_arthur_failed(code);
        return 0;
    }
    #[cfg(feature = "atrium-apps")]
    if !serving && arthur_failed_starting(code) {
        Line::new()
            .s(b"DESKTOP apps arthur failed code=")
            .n(code as u64)
            .s(b" others=0\n")
            .emit();
        return 0;
    }
    code
}

/// Image A's [`arthur_reply::settle`] (#138 re-check 4, Dexter 515): the
/// reply owed to Arthur is delivered before a step that leaves his session
/// loop, and between tries the lock and the pointer are served as the loop
/// serves them. `Ok(None)`: owed past [`arthur_reply::SETTLE_NS`], or his
/// channel gone (logged; his failure).
#[cfg(not(feature = "atrium-apps"))]
#[inline(never)]
fn settle_arthur_a(
    scene: &mut Scene,
    #[cfg(feature = "desktop-pointer")] input: (Handle, &home::HomeFocus, &mut bool),
) -> Result<Option<arthur_reply::Settled>, i32> {
    #[cfg(feature = "desktop-pointer")]
    let (activator, home_focus, escaped) = input;
    match arthur_reply::settle(arthur_reply::SETTLE_NS, || {
        #[cfg(feature = "login")]
        lock::service(scene)?;
        #[cfg(feature = "desktop-pointer")]
        scene.pointer_tick(activator, home_focus, escaped)?;
        #[cfg(not(any(feature = "login", feature = "desktop-pointer")))]
        let _ = &scene;
        libneo::sys_sched_yield();
        Ok(())
    })? {
        Ok(settled) => Ok(Some(settled)),
        Err(why) => {
            Line::new()
                .s(b"DESKTOP arthur reply ")
                .s(why)
                .s(b" before leaving his session\n")
                .emit();
            Ok(None)
        }
    }
}

/// OT-133: Arthur's whole surface handshake, served and bounded (generous:
/// the lock is served throughout, so this only decides when he is dead).
#[cfg(feature = "arthur-contained")]
const ARTHUR_HANDSHAKE_NS: u64 = 10_000_000_000;
/// OT-133: each later exchange with him outside his session loop (his
/// handoff, the mailbox grant, Home's resume), served and bounded.
#[cfg(feature = "arthur-contained")]
const ARTHUR_STEP_NS: u64 = 5_000_000_000;
/// OT-133: the floor of the model-load bound; the boot tests' stall legs
/// use a short one so a stalled `M` doesn't wait two minutes.
#[cfg(all(feature = "arthur-contained", not(feature = "arthur-stall-test")))]
const LOAD_FLOOR_NS: u64 = libneo::arthur_ready::FLOOR_NS;
#[cfg(all(feature = "arthur-contained", feature = "arthur-stall-test"))]
const LOAD_FLOOR_NS: u64 = 6_000_000_000;

/// OT-133: Arthur's `G` (and the size of the model he loads), then his `M`
/// once loaded, each bounded and with the lock served. `Err`: his code (21)
/// or the WM's own.
#[cfg(feature = "arthur-contained")]
#[inline(never)]
fn arthur_ready(scene: &mut Scene, session: Handle) -> Result<(), i32> {
    let mut g = [0u8; libneo::arthur_ready::READY_SIZED_LEN];
    let n = Link::served(ARTHUR_HANDSHAKE_NS)
        .retry(Some(&mut *scene), || libneo::sys_try_recv(session, &mut g));
    if let Some(code) = take_wm_fault() {
        return Err(code);
    }
    let Some(reported) = usize::try_from(n)
        .ok()
        .and_then(|n| g.get(..n))
        .and_then(libneo::arthur_ready::decode_ready)
    else {
        return Err(21);
    };
    let bound = libneo::arthur_ready::ready_bound_ns(reported)
        .saturating_sub(libneo::arthur_ready::FLOOR_NS)
        .saturating_add(LOAD_FLOOR_NS);
    Line::new()
        .s(b"DESKTOP arthur ready model_bytes=")
        .n(reported.unwrap_or(u64::MAX))
        .s(b" load_bound_ms=")
        .n(bound / 1_000_000)
        .s(b"\n")
        .emit();
    if Link::served(bound).recv_control(Some(&mut *scene), session, b'M') {
        return Ok(());
    }
    Err(take_wm_fault().unwrap_or(21))
}

/// OT-133 (Jarvis §1, the exit row): reap `process` without blocking on
/// it. Polled for `grace`, the lock and the pointer served between polls;
/// past it the WM gives up waiting (`EAGAIN`, logged), leaving the reap to
/// the kernel. A kill doesn't mean the reap has completed: a killed process
/// stays DYING until its last kernel thread is reaped. A WM failure in the
/// service is recorded ([`WM_FAULT`]) and ends the wait (`EIO`).
#[cfg(feature = "arthur-contained")]
#[inline(never)]
fn reap_served(scene: &mut Scene, process: libneo::ProcessHandle, grace: u64) -> Result<i32, i64> {
    let deadline = monotonic_ns().saturating_add(grace);
    loop {
        match sys_wait(process, libneo::WAIT_FLAG_WNOHANG) {
            Err(libneo::EAGAIN) if monotonic_ns() < deadline => {
                if let Err(code) = serve_wait(scene) {
                    WM_FAULT.store(code, core::sync::atomic::Ordering::Relaxed);
                    return Err(libneo::EIO);
                }
                libneo::sys_sched_yield();
            }
            Err(libneo::EAGAIN) => {
                log(b"DESKTOP arthur reap pending reason=grace\n");
                return Err(libneo::EAGAIN);
            }
            other => return other,
        }
    }
}

/// OT-133: end a failed Arthur in image A: killed, then reaped (the wait
/// after a kill returns).
#[cfg(all(not(feature = "atrium-apps"), feature = "arthur-contained"))]
#[inline(never)]
fn end_arthur(scene: &mut Scene, process: libneo::ProcessHandle) -> Result<i32, i64> {
    let _ = libneo::sys_kill(process);
    reap_served(scene, process, ARTHUR_STEP_NS)
}

/// OT-133 (Depak 4): Arthur was ended since Home last showed; Home says so.
#[cfg(all(not(feature = "atrium-apps"), feature = "arthur-contained"))]
static ARTHUR_FAILED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// OT-133: Arthur failed and was ended; the WM goes on (back to Home).
#[cfg(all(not(feature = "atrium-apps"), feature = "arthur-contained"))]
#[inline(never)]
fn log_arthur_failed(code: i32) {
    ARTHUR_FAILED.store(true, core::sync::atomic::Ordering::Relaxed);
    Line::new()
        .s(b"DESKTOP arthur failed code=")
        .n(code as u64)
        .s(b" contained=1\n")
        .emit();
}

/// Image A: the wait for Arthur's exit, which can't start with his reply
/// owed (he waits on it before he exits). Unbounded as before; OT-133
/// bounds it.
// Out of line: the log's buffer stays off the session's own frame.
#[cfg(not(feature = "atrium-apps"))]
#[inline(never)]
fn wait_arthur(
    process: libneo::ProcessHandle,
    _settled: arthur_reply::Settled,
    #[cfg(feature = "arthur-contained")] scene: &mut Scene,
) -> Result<i32, i64> {
    #[cfg(not(feature = "arthur-contained"))]
    let exit = sys_wait(process, 0);
    // OT-133: within a grace, the lock served while he exits; past it he is
    // killed (an Arthur that asked to be destroyed and stays alive can't hold
    // off the lock or the session's end).
    #[cfg(feature = "arthur-contained")]
    let exit = {
        let deadline = monotonic_ns().saturating_add(ARTHUR_STEP_NS);
        loop {
            match sys_wait(process, libneo::WAIT_FLAG_WNOHANG) {
                Err(libneo::EAGAIN) if monotonic_ns() < deadline => {
                    if let Err(code) = serve_wait(scene) {
                        WM_FAULT.store(code, core::sync::atomic::Ordering::Relaxed);
                        let _ = libneo::sys_kill(process);
                        break Err(libneo::EIO);
                    }
                    libneo::sys_sched_yield();
                }
                Err(libneo::EAGAIN) => {
                    let _ = libneo::sys_kill(process);
                    log(b"DESKTOP arthur killed reason=exit-grace\n");
                    break reap_served(scene, process, ARTHUR_STEP_NS);
                }
                other => break other,
            }
        }
    };
    #[cfg(feature = "arthur-actions-test")]
    Line::new()
        .s(b"DESKTOP arthur exited code=")
        .n(match exit {
            Ok(code) => code as u64,
            Err(_) => u64::MAX,
        })
        .s(b"\n")
        .emit();
    exit
}

/// PR #15 re-check item 3: the codes of a session's start that are Arthur's
/// failure, not the WM's: his handshake (but its channel creation `6` and the
/// mapping checks `14`/`15`), its first commit (`50`-`52`), his `G`/`M`
/// (`21`), and his launch handoff's intent and discard (`23`, `31`, `35`).
#[cfg(any(feature = "atrium-apps", feature = "arthur-contained"))]
fn arthur_failed_starting(code: i32) -> bool {
    matches!(code, 5 | 7..=13 | 16..=21 | 23 | 31 | 35 | 50..=52)
        // OT-133: image A's LaunchCap and mailbox grants are served, so his
        // failing them is his.
        || (cfg!(feature = "arthur-contained") && matches!(code, 82 | 94))
}

/// [`arthur_session`]'s body, which may return with Arthur's entry still set.
fn arthur_session_turns(
    scene: &mut Scene,
    clients: &mut Clients,
    #[cfg(feature = "desktop-glass")] frames: &mut perf::FrameStats,
    intent: &[u8],
    #[cfg(feature = "desktop-home")] home_focus: &home::HomeFocus,
    #[cfg(feature = "desktop-home")] broker: &mut libneo::atrium_launch::LaunchBroker,
    serving: &mut bool,
) -> i32 {
    // DI-1b resize: a new client starts at its created size.
    #[cfg(feature = "desktop-resize")]
    if let Err(code) = scene.reset_client_size() {
        return code;
    }
    let output = (clients.width, clients.height);
    let (head, _others) = clients.slots.split_at_mut(ARTHUR + 1);
    // OT-133: in image A his handshake is served and bounded.
    #[cfg(feature = "arthur-contained")]
    let link = Link::served(ARTHUR_HANDSHAKE_NS);
    #[cfg(not(feature = "arthur-contained"))]
    let link = Link::Blocking;
    let arthur = match connect(
        scene,
        output,
        ARTHUR_IDS,
        spawn_arthur,
        true,
        link,
        &mut None,
    ) {
        Ok(client) => head[ARTHUR].insert(client),
        #[cfg(feature = "arthur-contained")]
        Err(code) => return take_wm_fault().unwrap_or(code),
        #[cfg(not(feature = "arthur-contained"))]
        Err(code) => return code,
    };
    // OT-88 A1a: the clients beside Arthur, and which one is in front.
    // PR #15 review item 3: every exit from this session, an error return
    // included, ends and reaps the other clients (`apps::Session`'s drop).
    #[cfg(feature = "atrium-apps")]
    let mut apps = apps::Session(apps::Apps {
        others: _others,
        front: ARTHUR,
        output,
        pending: [None; MAX_CLIENTS - 1],
        dying: [None; MAX_CLIENTS - 1],
        start: 0,
        generation: [0; MAX_CLIENTS - 1],
        arthur_gone: false,
        #[cfg(all(
            feature = "atrium-open-with",
            feature = "atrium-windows",
            feature = "login"
        ))]
        held_open_with: None,
    });
    let Client {
        session,
        surface,
        process,
        activator,
        ref mut registry,
        identity,
        pixels: ref client,
        ..
    } = *arthur;
    // OT-88 S1 (§5.3, the PM's #222 bounce): whether this client may send
    // `OP_SETTING`, by the module the WM launched it from.
    #[cfg(feature = "atrium-settings-store")]
    let settings_app = settings::is_settings_app(ARTHUR_MODULE);
    // The boot test sets the idle lock (WM-only) to 5 the WM's way, as S2's
    // idle-lock view will.
    #[cfg(feature = "settings-standin-test")]
    let _ = settings::set_wm(scene, settings_core::Key::IdleLockMinutes.id(), 5);
    #[cfg(any(feature = "arthur-actions-test", feature = "grants-owed-test"))]
    permission::note_client(process);
    #[cfg(any(
        feature = "lock-terminal-test",
        feature = "arthur-stall-test",
        feature = "lock-spring-test"
    ))]
    lock::note_arthur(process);
    // Zenbook ask-freeze: between 'G' and 'M' Arthur loads its vocab and
    // model, so the WM polls for 'M' and keeps the pointer live meanwhile.
    #[cfg(not(feature = "arthur-contained"))]
    {
        spring_guard!(scene, scene.geo.screen, b"handoff");
        if !recv_control(session, b'G') {
            return 21;
        }
        match poll_control(session, b'M', scene) {
            Ok(true) => {}
            Ok(false) => return 21,
            Err(code) => return code,
        }
    }
    // OT-133: `G` (with his model's size) within the handshake's bound, then
    // `M` within the load's bound for that size, the lock served throughout.
    #[cfg(feature = "arthur-contained")]
    if let Err(code) = arthur_ready(scene, session) {
        return code;
    }
    // F8: Arthur's `K` carries the user's zone (`[K, lo, hi]`) so he can
    // answer the time in it; a bare `K` without `desktop-clock`.
    #[cfg(feature = "desktop-clock")]
    let k_msg = {
        let z = scene.clock.mode().zone.to_le_bytes();
        [b'K', z[0], z[1]]
    };
    #[cfg(not(feature = "desktop-clock"))]
    let k_msg = [b'K'];
    // OT-127 I0: the intent Arthur is about to get is a turn.
    #[cfg(feature = "desktop-workfield")]
    scene.turn.begin(intent);
    // DS-1 (Chad DS-1a F1, `HANDOFF`): the route moves to Arthur, then
    // Arthur's first turn begins with its intent (it discards anything its
    // queue held before reading a key), then the focus light is shown.
    // OT-133: the discard (his `K`, the intent, his `D`) is served and
    // bounded in image A; it and the present share the scene, one at a time.
    // OT-127 I4b (§3.4): the handoff's waits can't reach the scene; no spring
    // moves through them.
    spring_guard!(scene, scene.geo.screen, b"handoff");
    #[cfg(feature = "desktop-home")]
    let cell = core::cell::RefCell::new(&mut *scene);
    #[cfg(all(
        feature = "arthur-contained",
        not(feature = "arthur-contained-control")
    ))]
    let link = Link::served(ARTHUR_STEP_NS);
    #[cfg(feature = "desktop-home")]
    if let Err(code) = libneo::atrium_handoff::hand_over(
        &mut libneo::atrium_handoff::Steps {
            swap: || home::swap_to(activator, 22),
            #[cfg(any(
                not(feature = "arthur-contained"),
                feature = "arthur-contained-control"
            ))]
            discard: || {
                if sys_send(session, &k_msg) != k_msg.len() as i64 {
                    return Err(23);
                }
                if !home::send_intent(session, intent) {
                    return Err(31);
                }
                // Arthur has discarded its queue (AAG: ordered before the
                // present, not left to the scheduler).
                if !recv_control(session, b'D') {
                    return Err(35);
                }
                Ok(())
            },
            #[cfg(all(
                feature = "arthur-contained",
                not(feature = "arthur-contained-control")
            ))]
            discard: || {
                let mut scene = cell.borrow_mut();
                let failed = |code| Err(take_wm_fault().unwrap_or(code));
                if !link.send(Some(&mut **scene), session, &k_msg) {
                    return failed(23);
                }
                if !home::send_intent_on(link, &mut scene, session, intent) {
                    return failed(31);
                }
                if !link.recv_control(Some(&mut **scene), session, b'D') {
                    return failed(35);
                }
                Ok(())
            },
            present: || {
                let mut scene = cell.borrow_mut();
                let scene = &mut **scene;
                // The whole switch (the field is wider than the window, so
                // the client's own damage would leave slivers of it), then
                // the focus light.
                scene.show_window();
                scene.view_transition(Kind::Open, true)?;
                #[cfg(feature = "desktop-session-boot-test")]
                {
                    home::log_stale_outside(scene, b"window", &[scene.geo.client]);
                    home::log_residue(
                        scene,
                        neo_atrium::View::Window { focused: false },
                        b"window",
                    );
                }
                scene.set_focused(true);
                scene.focus_transition(true)
            },
        },
        &libneo::atrium_handoff::HANDOFF,
    ) {
        return code;
    }
    #[cfg(not(feature = "desktop-home"))]
    {
        if libneo::sys_input_focus_activate(activator) != 0 {
            return 22;
        }
        scene.set_focused(true);
        if let Err(code) = scene.present(true, scene.geo.focus_damage) {
            return 100 + code;
        }
        if sys_send(session, &k_msg) != k_msg.len() as i64 {
            return 23;
        }
    }
    // DS-1b: Arthur's LaunchCap — allowlisted to the probe module (DS-1c: and
    // the Lens).
    #[cfg(feature = "desktop-home")]
    let (mut launch_cap, launch_cap_client) = match launch::mint(
        broker,
        session,
        identity.surface_cap_provenance,
        #[cfg(feature = "arthur-contained")]
        scene,
    ) {
        Ok((cap, client)) => (Some(cap), client),
        Err(code) => return code,
    };
    #[cfg(feature = "desktop-lens")]
    let mut lens = lens::Slot::default();
    #[cfg(not(feature = "desktop-home"))]
    let _ = intent;
    // DI-1b resize: the client's configure mailbox (read-only to it).
    #[cfg(feature = "desktop-resize")]
    let mailbox = match resize::mint(
        session,
        #[cfg(feature = "arthur-contained")]
        scene,
    ) {
        Ok((configure, handle)) => {
            scene.configure = Some(configure);
            handle
        }
        Err(code) => {
            // OT-133 (Jarvis F4): an early end gives back what was acquired
            // after his connect (the LaunchCap, its broker slot), so a run of
            // contained failures can't use up the broker's slots.
            #[cfg(all(feature = "arthur-contained", feature = "desktop-home"))]
            {
                broker.revoke(identity.surface_cap_provenance);
                if let Some(cap) = launch_cap.take() {
                    let _ = libneo::sys_channel_close(cap);
                }
                let _ = libneo::sys_channel_close(launch_cap_client);
            }
            return code;
        }
    };
    #[cfg(feature = "atrium-apps")]
    apps::arm_arthur(surface);
    // #138 re-check 3 (Chad): image A's replies to Arthur are tries too.
    #[cfg(all(not(feature = "atrium-apps"), feature = "desktop-pointer"))]
    let _arthur_replies = arthur_reply::Armed::new(surface);
    log(b"DESKTOP session ready focus=arthur input=adr074-live wm_event_bytes=0\n");
    #[cfg(feature = "desktop-session-boot-test")]
    let mut damage_logged = false;
    #[cfg(feature = "desktop-session-boot-test")]
    let mut footer_logged = false;

    // DI-1a: Super+Escape (or a click on the Spine) moved the keyboard to
    // the WM's own focus; Arthur's window stays, unfocused.
    #[cfg(feature = "desktop-pointer")]
    let mut escaped = false;
    // L1.3a: this session's prompts, denials and lent caps.
    #[cfg(feature = "arthur-actions")]
    let mut permissions = permission::Session::default();
    #[cfg(feature = "desktop-idle-boot-test")]
    let mut idle_window = idle_witness::Window::start();
    *serving = true;
    let fault = 'serve: loop {
        // Jarvis #133 re-check (2): without the pointer's poll, a dead Lens
        // is noticed once per request of Arthur's.
        #[cfg(all(feature = "desktop-lens", not(feature = "desktop-pointer")))]
        if let Err(code) = lens::watch(scene, &mut lens) {
            return code;
        }
        // OT-66 L2 (AAG F2): the lock is served every turn, not only when
        // Arthur's channel is empty: a client flooding requests can't keep
        // it from engaging.
        #[cfg(feature = "login")]
        if let Err(code) = lock::service(scene) {
            return code;
        }
        // #138 review (Chad 5): nothing lent outlives the lock engaging.
        #[cfg(feature = "arthur-actions")]
        permission::revoke_if_locked(&mut permissions);
        // OT-88 A1a: Arthur's commits are presented only while he is in front.
        #[cfg(feature = "atrium-apps")]
        let arthur_shown = apps.front == ARTHUR;
        #[cfg(not(feature = "atrium-apps"))]
        let arthur_shown = true;
        // DI-1a: poll instead of parking, so the pointer and the SAK latch
        // stay live while Arthur is quiet.
        #[cfg(feature = "desktop-pointer")]
        let incoming = loop {
            // #138 review (Chad 5): the lock engages, and is served until the
            // unlock, from inside this loop (a tick below), so the check runs
            // every pass, while the screen is still locked.
            #[cfg(feature = "arthur-actions")]
            permission::revoke_if_locked(&mut permissions);
            // OT-88 A1a: each other client's turn, then the keyboard and the
            // pointer go to whichever client is in front. PR #15 review item
            // 3: all of that comes before Arthur's request, every time, so a
            // stream of his requests can't starve them; and his owed reply is
            // retried like theirs, his next request waiting until it's taken.
            // Jarvis #133 re-check (2): a Lens that died is noticed while
            // the WM polls, not at the session's end.
            #[cfg(feature = "desktop-spring-kill-test")]
            if scene.take_spring_kill() {
                lens::kill_for_test(&lens);
            }
            #[cfg(feature = "desktop-lens")]
            match lens::watch(scene, &mut lens) {
                // `desktop-workfield-death-test`: then Arthur fails too.
                #[cfg(feature = "desktop-workfield-death-test")]
                Ok(true) => break 'serve Some(DEATH_TEST_FAULT),
                Ok(_) => {}
                Err(code) => return code,
            }
            #[cfg(feature = "atrium-apps")]
            {
                if let Err(why) = apps::flush_arthur() {
                    apps::log_arthur(why);
                    break 'serve Some(24);
                }
                if let Err(code) = apps::turns(scene, &mut apps, activator, client) {
                    return code;
                }
                let front_activator = apps.front_activator(activator);
                #[cfg(not(all(feature = "atrium-terminal", feature = "login")))]
                if let Err(code) = scene.pointer_tick(front_activator, home_focus, &mut escaped) {
                    return code;
                }
                // L1a.3: the lock is served here, not from inside
                // `pointer_tick` (whose 10 KB frame would sit under the
                // password check, its repaint and the font parse): with the
                // client table in this loop, that path overflowed the WM's
                // 64 KiB stack at a wrong password (`login_terminal_lock`).
                // Locked, the pointer tick is skipped, as `pointer_tick`
                // itself returns at once; unlocked, its own call finds
                // nothing due.
                #[cfg(all(feature = "atrium-terminal", feature = "login"))]
                match lock::service(scene) {
                    Ok(true) => {}
                    Ok(false) => {
                        if let Err(code) =
                            scene.pointer_tick(front_activator, home_focus, &mut escaped)
                        {
                            return code;
                        }
                    }
                    Err(code) => return code,
                }
            }
            #[cfg(feature = "atrium-apps")]
            let arthur_turn = !apps::arthur_owed();
            // #138 re-check 3 (Chad): a reply he hasn't taken is retried
            // here, and his next request waits for it; the lock and the input
            // are served meanwhile, every pass.
            #[cfg(not(feature = "atrium-apps"))]
            let arthur_turn = match arthur_reply::flush(None) {
                Ok(()) => !arthur_reply::owed(),
                Err(_) => break 'serve Some(24),
            };
            // OT-127 I1a: Super+G, served only with nothing owed to Arthur.
            // The view itself is the next rung (#185's panel); until then the
            // request is taken and reported.
            #[cfg(feature = "sak-grants")]
            if !arthur_turn {
                grants_request::hold_for_owed();
            } else if grants_request::take() {
                grants_request::report_served();
                // I1a: the view itself, modal in the WM's focus; the route
                // goes back to whoever had it.
                #[cfg(feature = "desktop-caps")]
                {
                    #[cfg(feature = "desktop-pointer")]
                    let owner = if escaped {
                        home_focus.activator
                    } else {
                        activator
                    };
                    #[cfg(not(feature = "desktop-pointer"))]
                    let owner = activator;
                    if let Err(code) = grants_view::open(scene, home_focus, owner) {
                        return code;
                    }
                }
            }
            if arthur_turn {
                match try_recv_request(surface) {
                    Ok(Some(incoming)) => break incoming,
                    Ok(None) => {}
                    Err(_) => break 'serve Some(24),
                }
            }
            #[cfg(not(feature = "atrium-apps"))]
            if let Err(code) = scene.pointer_tick(activator, home_focus, &mut escaped) {
                return code;
            }
            // A9-D: the emblem turns on the WM's clock while Arthur is
            // blocked in a generation.
            #[cfg(feature = "desktop-busy")]
            if let Err(code) = scene.busy_tick() {
                return code;
            }
            // OT-22: park on Arthur's surface channel, the route, the SAK
            // latch, and (escaped) the WM's own focus.
            // A3p (OT-88 THINK §2.3 item 9): and on every other live
            // client's session and surface channels, so the loop parks with
            // apps open too (`apps::wait_items`). The wait is built afresh
            // from the table after this turn's `turns`, so it never names a
            // handle an ended client gave back (CP-61). A reply owed (the
            // client's receive fires no wait) or a client being reaped (its
            // exit fires none) bounds the park to a tick (`apps::needs_tick`):
            // the retry still runs every tick, as the poll did, without
            // spinning between.
            #[cfg(feature = "desktop-park")]
            {
                use libneo::{WAIT_ITEMS_MAX, WAIT_KIND_CHANNEL, WAIT_KIND_INPUT, WaitItem};
                let mut items = [WaitItem::default(); WAIT_ITEMS_MAX];
                let mut n = 0;
                // While a reply to Arthur is owed his surface isn't read
                // (his next request waits for it), so it isn't watched: the
                // tick retries the reply instead (`apps::needs_tick`).
                #[cfg(feature = "atrium-apps")]
                let watch_arthur = !apps::arthur_owed();
                // #138 x A3p (the rebase onto #138): image A owes replies
                // too, so the same rule holds there.
                #[cfg(not(feature = "atrium-apps"))]
                let watch_arthur = !arthur_reply::owed();
                if watch_arthur {
                    items[n] = WaitItem {
                        handle: surface.0,
                        kind: WAIT_KIND_CHANNEL,
                    };
                    n += 1;
                }
                if escaped {
                    items[n] = WaitItem {
                        handle: home_focus.events.0,
                        kind: WAIT_KIND_INPUT,
                    };
                    n += 1;
                }
                // `Scene::park` adds the route and the SAK latch.
                #[cfg(feature = "desktop-park-witness")]
                let first_client = n;
                #[cfg(feature = "atrium-apps")]
                {
                    n += apps::wait_items(&apps, &mut items[n..WAIT_ITEMS_MAX - 2]);
                }
                #[cfg(feature = "desktop-busy")]
                let deadline = scene.busy_deadline();
                #[cfg(not(feature = "desktop-busy"))]
                let deadline = u64::MAX;
                #[cfg(feature = "atrium-apps")]
                let deadline = if apps::needs_tick(&apps) {
                    deadline.min(monotonic_ns().saturating_add(apps::PARK_TICK_NS))
                } else {
                    deadline
                };
                // Image A: a reply owed to Arthur is retried every tick (his
                // receive fires no wait), as the client table's is.
                #[cfg(not(feature = "atrium-apps"))]
                let deadline = if arthur_reply::owed() {
                    deadline.min(monotonic_ns().saturating_add(ARTHUR_REPLY_TICK_NS))
                } else {
                    deadline
                };
                // The park rule (`neo_atrium::park`): the session loop never
                // parks with work it has already read (Super+Tab, a chip or
                // window click latched by the pointer tick just before this
                // park, ...), which its next turn does; nothing else would
                // wake it to.
                #[cfg(feature = "atrium-apps")]
                let pending = park_rule::pending_work(scene, &apps);
                #[cfg(not(feature = "atrium-apps"))]
                let pending = park_rule::pending_work(scene);
                let deadline = park_rule::deadline(pending, deadline);
                #[cfg(feature = "desktop-park-witness")]
                let parked_at = {
                    apps::witness_set(&apps);
                    monotonic_ns()
                };
                let _rc = scene.park(&items[..n], deadline);
                #[cfg(feature = "desktop-park-witness")]
                apps::witness_wake(
                    &apps,
                    &items[first_client..n],
                    first_client,
                    _rc,
                    monotonic_ns().saturating_sub(parked_at),
                );
            }
            #[cfg(not(feature = "desktop-park"))]
            core::hint::spin_loop();
        };
        #[cfg(feature = "desktop-idle-boot-test")]
        idle_window.note_request();
        #[cfg(not(feature = "desktop-pointer"))]
        let incoming = match recv_incoming(surface) {
            Ok(incoming) => incoming,
            Err(_) => break 'serve Some(24),
        };
        // Bytes that do not decode are the client's error: refused in a
        // reply when the header names the request, dropped when it does not.
        let (header, request) = match incoming {
            Incoming::Request(header, request) => (header, request),
            Incoming::Undecodable {
                target,
                status,
                len,
            } => {
                match target {
                    Some((opcode, request_id)) => {
                        if !refuse(surface, opcode, request_id, identity, status) {
                            break 'serve Some(24);
                        }
                    }
                    None => log_dropped(len),
                }
                continue;
            }
        };
        match request {
            Request::Commit(_) | Request::CommitDamage(_) => {
                #[cfg(feature = "desktop-glass")]
                let frame_start = perf::now();
                let (serial, opcode, damage) = match commit(
                    &request,
                    registry,
                    identity,
                    scene,
                    client,
                    arthur_shown,
                    ARTHUR,
                    0,
                ) {
                    Ok(v) => v,
                    Err(Fault::Wm(code)) => return code,
                    Err(Fault::Client(status)) => {
                        if !refuse(surface, header.opcode, header.request_id, identity, status) {
                            break 'serve Some(26);
                        }
                        continue;
                    }
                };
                #[cfg(feature = "desktop-glass")]
                frames.record(perf::now().wrapping_sub(frame_start));
                // Logged before the reply: Arthur logs (in several writes)
                // only once it has the reply, so the two processes' lines can
                // never interleave on the serial console.
                // S2-F2 witness: a keystroke's commit presents only the band
                // Arthur redrew, translated to output coordinates.
                // Arthur's footer naming its model is committed on its own,
                // before any keystroke; it is witnessed separately so `first`
                // stays the first keystroke's band.
                #[cfg(feature = "desktop-session-boot-test")]
                if opcode == OP_COMMIT_DAMAGE && is_footer_band(damage, scene.geo.client) {
                    if !footer_logged {
                        footer_logged = true;
                        log_footer_damage(damage, scene.geo.client);
                    }
                } else if !damage_logged && opcode == OP_COMMIT_DAMAGE {
                    damage_logged = true;
                    log_damage(damage, scene.geo.client);
                }
                #[cfg(not(feature = "desktop-session-boot-test"))]
                let _ = damage;
                #[cfg(feature = "desktop-session-boot-test")]
                if serial == ANSWER_SERIAL {
                    log(b"DESKTOP answer composited surface=arthur full_scene=wm_owned\n");
                }
                if !send_reply(surface, opcode, header.request_id, identity) {
                    break 'serve Some(26);
                }
                #[cfg(not(feature = "desktop-session-boot-test"))]
                let _ = serial;
            }
            // A9-D: Arthur is about to block in a generation; the WM shows
            // the emblem in the rect it reserved until its next commit. A
            // request the registry refuses (a rect outside the surface, or
            // one named on another surface's channel) is the client's error:
            // its reply carries the protocol status, the scene is left as it
            // was, and the session goes on (Janus #96). Only the WM's own
            // present failing is fatal.
            #[cfg(feature = "desktop-busy")]
            Request::Busy(request) => {
                let status =
                    match registry.busy_on_channel(request, identity.surface_cap_provenance) {
                        Ok(busy) => {
                            if let Err(code) = scene.start_busy(busy) {
                                return code;
                            }
                            0
                        }
                        Err(refused) => refused.status(),
                    };
                #[cfg(feature = "desktop-session-boot-test")]
                if status != 0 {
                    Line::new()
                        .s(b"DESKTOP busy refused status=")
                        .n(u64::from(status))
                        .s(b" scene=unchanged\n")
                        .emit();
                }
                if !send_reply_status(
                    surface,
                    libneo::atrium_protocol::OP_BUSY,
                    header.request_id,
                    identity,
                    status,
                ) {
                    break 'serve Some(121);
                }
            }
            // DI-1b resize: the client laid itself out at the published size.
            #[cfg(feature = "desktop-resize")]
            Request::Configure(ack) => {
                match scene.apply_configure(ack, registry, identity, client) {
                    Ok(()) => {}
                    Err(Fault::Wm(code)) => return code,
                    Err(Fault::Client(status)) => {
                        if !refuse(
                            surface,
                            libneo::atrium_protocol::OP_CONFIGURE,
                            header.request_id,
                            identity,
                            status,
                        ) {
                            break 'serve Some(95);
                        }
                        continue;
                    }
                }
                if !send_reply(
                    surface,
                    libneo::atrium_protocol::OP_CONFIGURE,
                    header.request_id,
                    identity,
                ) {
                    break 'serve Some(95);
                }
            }
            Request::Destroy(destroy) => {
                if let Err(refused) =
                    registry.destroy_on_channel(destroy, identity.surface_cap_provenance)
                {
                    if !refuse(
                        surface,
                        OP_DESTROY_SURFACE,
                        header.request_id,
                        identity,
                        refused.status(),
                    ) {
                        break 'serve Some(28);
                    }
                    continue;
                }
                // The channel names one surface: destroyed is gone.
                if registry.is_alive(identity) {
                    return 27;
                }
                // DI-1b resize: an outstanding configure dies with the client,
                // and its outline is erased with the window.
                #[cfg(feature = "desktop-resize")]
                {
                    scene.configure = None;
                    if let Some(outline) = scene.outline.take() {
                        scene.extra_damage = scene.extra_damage.union(&outline);
                    }
                }
                // The client's pixels are no longer the WM's to show: repaint
                // the client rect from the base with focus withdrawn.
                scene.set_focused(false);
                let focus_damage = scene.geo.focus_damage;
                // DM-1: the light and the client's last picture fade out.
                #[cfg(feature = "desktop-home")]
                {
                    let mut rects = [Rect::default(); 7];
                    rects[..6].copy_from_slice(&scene.focus_rects());
                    rects[6] = scene.geo.client;
                    let glow = scene.geo.glow;
                    if let Err(code) =
                        scene.transition(Kind::Focus, glow, &rects, false, &[focus_damage])
                    {
                        return code;
                    }
                }
                #[cfg(not(feature = "desktop-home"))]
                if let Err(code) = scene.present(false, focus_damage) {
                    return 100 + code;
                }
                #[cfg(feature = "desktop-glass")]
                frames.log();
                log(b"DESKTOP surface destroyed client=arthur registry_alive=false\n");
                if !send_reply(surface, OP_DESTROY_SURFACE, header.request_id, identity) {
                    break 'serve Some(28);
                }
                // His reply is delivered before he is reaped.
                #[cfg(feature = "atrium-apps")]
                match apps::settle_arthur(
                    scene,
                    &mut apps,
                    activator,
                    client,
                    apps::Input {
                        home_focus,
                        escaped: &mut escaped,
                    },
                ) {
                    Ok(Some(_)) => {}
                    Ok(None) => break 'serve Some(24),
                    Err(code) => return code,
                }
                break 'serve None;
            }
            // L1.3a: Arthur asks for one action on one path. The WM answers
            // from its record or its own prompt, then lends the cap.
            #[cfg(feature = "arthur-actions")]
            Request::Permission(request) => {
                #[cfg(not(feature = "desktop-pointer"))]
                let mut escaped = false;
                let answer = match permission::serve(
                    scene,
                    &mut permissions,
                    request,
                    home_focus,
                    permission::Client {
                        surface,
                        activator,
                        escaped: &mut escaped,
                        ours: request.identity == identity,
                    },
                ) {
                    Ok(answer) => answer,
                    Err(code) => return code,
                };
                #[cfg(feature = "atrium-apps")]
                if !send_reply_status(
                    surface,
                    libneo::atrium_protocol::OP_PERMISSION,
                    header.request_id,
                    identity,
                    answer.status,
                ) {
                    break 'serve Some(35);
                }
                // The lent cap follows the reply on his channel. PR #15
                // re-check item 3 (input B): with the client table, every
                // step of it is a try, and the other clients keep their turns
                // meanwhile.
                #[cfg(feature = "atrium-apps")]
                match apps::settle_arthur(
                    scene,
                    &mut apps,
                    activator,
                    client,
                    apps::Input {
                        home_focus,
                        escaped: &mut escaped,
                    },
                ) {
                    Ok(Some(_)) => {}
                    Ok(None) => break 'serve Some(24),
                    Err(code) => return code,
                }
                // A0a: the path lent (the owner's pick) goes first.
                #[cfg(feature = "atrium-apps")]
                match apps::send_picked_arthur(
                    scene,
                    &mut apps,
                    activator,
                    client,
                    surface,
                    answer.picked(),
                    apps::Input {
                        home_focus,
                        escaped: &mut escaped,
                    },
                ) {
                    Ok(true) => {}
                    Ok(false) => break 'serve Some(35),
                    Err(code) => return code,
                }
                #[cfg(feature = "atrium-apps")]
                match apps::lend_arthur(
                    scene,
                    &mut apps,
                    activator,
                    client,
                    surface,
                    permission::lent(&answer),
                    apps::Input {
                        home_focus,
                        escaped: &mut escaped,
                    },
                ) {
                    Ok(true) => {}
                    Ok(false) => break 'serve Some(35),
                    Err(code) => return code,
                }
                // #138 re-check 2 (Chad 4/5, Dexter D2): without the client
                // table (image A), the reply, the path and the lend are each a
                // bounded try, with the lock (and the pointer's SAK chords)
                // served between: a stalled or closed Arthur ends this request,
                // as a refusal with its record, never the session, and never
                // holds the lock off.
                #[cfg(not(feature = "atrium-apps"))]
                {
                    let reply = encode_reply(Reply {
                        opcode: libneo::atrium_protocol::OP_PERMISSION,
                        request_id: header.request_id,
                        status: answer.status,
                        identity,
                    });
                    let mut between = || -> Result<(), i32> {
                        #[cfg(feature = "login")]
                        lock::service(scene)?;
                        #[cfg(feature = "desktop-pointer")]
                        scene.pointer_tick(activator, home_focus, &mut escaped)?;
                        libneo::sys_sched_yield();
                        Ok(())
                    };
                    let mut deliver = || -> Result<bool, i32> {
                        use permission_lend::Lent;
                        if !permission_lend::send(surface, &reply, &mut between)? {
                            return Ok(false);
                        }
                        if let Some(picked) = answer.picked()
                            && !permission_lend::send(surface, picked.as_bytes(), &mut between)?
                        {
                            return Ok(false);
                        }
                        Ok(match permission::lent(&answer) {
                            Some((cap, rights)) => matches!(
                                permission_lend::lend(surface, cap, rights, &mut between)?,
                                Lent::Granted | Lent::Refused
                            ),
                            None => true,
                        })
                    };
                    match deliver() {
                        Ok(true) => {}
                        Ok(false) => permission::undelivered(&mut permissions),
                        Err(code) => return code,
                    }
                }
            }
            #[cfg(feature = "arthur-actions")]
            Request::PermissionDone(done) => {
                // It must name this channel's own surface (Dexter 203 note).
                let status = if done.identity == identity {
                    permission::done(&mut permissions, done.outcome);
                    0
                } else {
                    log(b"PERMISSION done refused reason=identity\n");
                    permission::refuse_done_identity();
                    libneo::atrium_protocol::ProtocolError::CapRequired.status()
                };
                if !send_reply_status(
                    surface,
                    libneo::atrium_protocol::OP_PERMISSION_DONE,
                    header.request_id,
                    identity,
                    status,
                ) {
                    break 'serve Some(36);
                }
            }
            // DS-1: Arthur hands the keyboard back (Esc). Home takes over
            // while Arthur stays alive, blocked on its session channel; the
            // next intent (or Enter on its chip) resumes this same Arthur.
            #[cfg(feature = "desktop-home")]
            Request::Launch(request) => {
                // While the broker waits for the proof, the WM keeps serving
                // the SAK and the pointer (Janus DS-1b).
                #[cfg(feature = "desktop-pointer")]
                let mut idle =
                    |scene: &mut Scene| scene.pointer_tick(activator, home_focus, &mut escaped);
                #[cfg(not(feature = "desktop-pointer"))]
                let mut idle = |_: &mut Scene| Ok(());
                let status = match launch::serve(
                    broker,
                    &mut launch_cap,
                    request,
                    identity,
                    scene,
                    #[cfg(feature = "desktop-lens")]
                    &mut lens,
                    &mut idle,
                    #[cfg(feature = "atrium-apps")]
                    (&mut apps, activator, client),
                ) {
                    Ok(status) => status,
                    Err(code) => return code,
                };
                if !send_status(surface, header.request_id, identity, status) {
                    break 'serve Some(34);
                }
            }
            #[cfg(feature = "desktop-home")]
            Request::Yield(yielded) => {
                if let Err(refused) =
                    registry.yield_focus_on_channel(yielded, identity.surface_cap_provenance)
                {
                    if !refuse(
                        surface,
                        libneo::atrium_protocol::OP_YIELD_FOCUS,
                        header.request_id,
                        identity,
                        refused.status(),
                    ) {
                        break 'serve Some(32);
                    }
                    continue;
                }
                if !send_reply(
                    surface,
                    libneo::atrium_protocol::OP_YIELD_FOCUS,
                    header.request_id,
                    identity,
                ) {
                    break 'serve Some(32);
                }
                // Home's loop doesn't retry his reply, and its resume
                // follows the reply on his session: deliver it first, in
                // both builds (#138 re-check 4, Dexter 515: image A left it
                // owed and blocked in the resume). The resume takes the proof.
                #[cfg(feature = "atrium-apps")]
                let settled = match apps::settle_arthur(
                    scene,
                    &mut apps,
                    activator,
                    client,
                    apps::Input {
                        home_focus,
                        escaped: &mut escaped,
                    },
                ) {
                    Ok(Some(settled)) => settled,
                    Ok(None) => break 'serve Some(24),
                    Err(code) => return code,
                };
                #[cfg(not(feature = "atrium-apps"))]
                let settled = match settle_arthur_a(
                    scene,
                    #[cfg(feature = "desktop-pointer")]
                    (activator, home_focus, &mut escaped),
                ) {
                    Ok(Some(settled)) => settled,
                    Ok(None) => break 'serve Some(24),
                    Err(code) => return code,
                };
                // Test only: a Terminal chip click read in the same pass as
                // this Yield (the race the scenario can't time by keys).
                #[cfg(feature = "park-latch-test")]
                park_latch_test::latch(scene);
                #[cfg(any(feature = "desktop-park", feature = "atrium-apps"))]
                #[cfg(feature = "atrium-apps")]
                park_rule::drop_pending(scene, &mut apps, b"yield");
                #[cfg(all(feature = "desktop-park", not(feature = "atrium-apps")))]
                park_rule::drop_pending(scene, b"yield");
                if let Err(code) = home::hold(scene, home_focus) {
                    return code;
                }
                // DS-1c: Home's choice may be the Lens's chip: the WM shows
                // the Lens selected until the keyboard goes back to Arthur
                // (the empty intent) or to Home.
                #[cfg(feature = "desktop-lens")]
                let intent = match lens::choose(scene, home_focus) {
                    Ok(intent) => intent,
                    Err(code) => return code,
                };
                #[cfg(not(feature = "desktop-lens"))]
                let intent = match home::read_intent(scene, home_focus) {
                    Ok(intent) => intent,
                    Err(code) => return code,
                };
                #[cfg(feature = "park-latch-test")]
                park_latch_test::report();
                // OT-127 I0: a named intent is a new turn (an empty one only
                // brings Arthur back).
                #[cfg(feature = "desktop-workfield")]
                scene.turn.begin(intent.as_bytes());
                match home::resume(scene, activator, session, intent.as_bytes(), settled) {
                    Ok(()) => {}
                    // His intent send, or his discard ack: his failure.
                    Err(code @ (33 | 36)) => break 'serve Some(code),
                    Err(code) => return code,
                }
                #[cfg(feature = "desktop-pointer")]
                {
                    escaped = false;
                }
            }
            // OT-88 S1: a client asks to set one setting. Only the settings
            // app may, and only a client-writable key; the WM checks it,
            // writes the store and applies it live. A refusal is in the
            // reply's status, and the session goes on. It must name this
            // channel's own surface.
            #[cfg(feature = "atrium-settings-store")]
            Request::Setting(request) => {
                let status = if request.identity == identity {
                    settings::request(scene, settings_app, request.key, request.value)
                } else {
                    libneo::atrium_protocol::ProtocolError::CapRequired.status()
                };
                if !send_reply_status(
                    surface,
                    libneo::atrium_protocol::OP_SETTING,
                    header.request_id,
                    identity,
                    status,
                ) {
                    break 'serve Some(122);
                }
            }
            // A request the protocol knows but this session does not take
            // here (a second create, an attach, a focus request).
            _ => {
                if !refuse(
                    surface,
                    header.opcode,
                    header.request_id,
                    identity,
                    libneo::atrium_protocol::ProtocolError::BadState.status(),
                ) {
                    break 'serve Some(29);
                }
            }
        }
    };

    // Without the client table, a failure of Arthur's ends the session as
    // it always has (the kill-switch: no change off `atrium-apps`).
    // #138 re-check 4 (Dexter 515): his destroy's reply is delivered before
    // the wait for his exit, which takes the proof; he waits on that reply
    // before he exits.
    // OT-133 (`arthur-contained`): a failure of Arthur's ends him alone (he
    // is killed below, his session released as on any end, and the WM goes
    // back to Home); without it, it ends the WM's session as before.
    #[cfg(not(feature = "atrium-apps"))]
    let ended: Result<arthur_reply::Settled, i32> = match fault {
        #[cfg(not(feature = "arthur-contained"))]
        Some(code) => return code,
        #[cfg(feature = "arthur-contained")]
        Some(code) => Err(code),
        None => match settle_arthur_a(
            scene,
            #[cfg(feature = "desktop-pointer")]
            (activator, home_focus, &mut escaped),
        ) {
            Ok(Some(settled)) => Ok(settled),
            #[cfg(not(feature = "arthur-contained"))]
            Ok(None) => return 24,
            #[cfg(feature = "arthur-contained")]
            Ok(None) => Err(24),
            Err(code) => return code,
        },
    };
    // PR #15 re-check item 3: a failure of Arthur's is his alone. He is
    // ended; the other clients keep running and are served here until each
    // has exited (or failed), and then the session ends as his destroy would
    // have ended it, back to Home; the WM never ends with him.
    #[cfg(feature = "atrium-apps")]
    if let Some(code) = fault {
        if let Err(code) = apps::contain_arthur(scene, &mut apps, process, activator, client, code)
        {
            return code;
        }
        while apps.live() {
            if let Err(code) = apps::turns(scene, &mut apps, activator, client) {
                return code;
            }
            if let Err(code) = apps::serve_input(scene, &apps, activator, home_focus, &mut escaped)
            {
                return code;
            }
            libneo::sys_sched_yield();
        }
        scene.set_focused(false);
    }

    #[cfg(feature = "park-latch-test")]
    park_latch_test::at_end(scene);
    // OT-88 A1a: the other clients end with Arthur's session in A1a.
    #[cfg(feature = "atrium-apps")]
    apps::end_all(&mut apps);
    #[cfg(any(feature = "desktop-park", feature = "atrium-apps"))]
    #[cfg(feature = "atrium-apps")]
    park_rule::drop_pending(scene, &mut apps, b"session-end");
    #[cfg(all(feature = "desktop-park", not(feature = "atrium-apps")))]
    park_rule::drop_pending(scene, b"session-end");
    // A1b (review item 5): the session's windows leave the set with it; their
    // places are repainted when Home returns.
    #[cfg(feature = "atrium-windows")]
    scene.win_end_session();
    // PR #15 review item 3: Arthur is reaped like the others, without
    // waiting on him: killed if he hasn't exited within the grace. (Already
    // reaped when he failed.)
    #[cfg(feature = "atrium-apps")]
    let exit = match fault {
        Some(_) => Ok(0),
        None => apps::reap_bounded(process),
    };
    #[cfg(not(feature = "atrium-apps"))]
    let (exit, failed) = match ended {
        Ok(settled) => (
            wait_arthur(
                process,
                settled,
                #[cfg(feature = "arthur-contained")]
                scene,
            ),
            None,
        ),
        #[cfg(feature = "arthur-contained")]
        Err(code) => (end_arthur(scene, process), Some(code)),
        // (Only built with `arthur-contained`: a failure returned above.)
        #[cfg(not(feature = "arthur-contained"))]
        Err(code) => return code,
    };
    // A WM failure while it served the lock in his exit wait is the WM's.
    #[cfg(feature = "arthur-contained")]
    if let Some(code) = take_wm_fault() {
        return code;
    }
    // OT-127 I0: Arthur's client is gone: it leaves its Workfield.
    #[cfg(feature = "desktop-workfield")]
    if let Err(code) = workfield::released(
        scene,
        neo_atrium::workfield::Surface::client(ARTHUR as u8, 0),
    ) {
        return code;
    }
    #[cfg(feature = "desktop-home")]
    {
        // DS-1c: the Lens belongs to this session's intent; it ends with it.
        #[cfg(feature = "desktop-lens")]
        if let Some(session) = lens.session.take()
            && let Err(code) = lens::end(scene, session)
        {
            return code;
        }
        broker.revoke(identity.surface_cap_provenance);
        // (Already closed if a late proof revoked it.)
        if let Some(cap) = launch_cap {
            let _ = libneo::sys_channel_close(cap);
        }
        let _ = libneo::sys_channel_close(launch_cap_client);
    }
    // DS-1: Home relaunches Arthur, so each round releases its handles
    // (the session and surface channels, the buffer, the dead client's focus
    // activator and the process). The read-only client mapping has no unmap
    // syscall yet; it is one 1 MiB view per round (4 MiB under
    // `desktop-resize`, plus the configure mailbox's page).
    // L1.3a: every cap lent this session is revoked with it.
    #[cfg(feature = "arthur-actions")]
    permission::end(&mut permissions);
    #[cfg(feature = "desktop-home")]
    for handle in [
        session,
        surface,
        arthur.buffer,
        activator,
        Handle(process.0),
    ] {
        let _ = libneo::sys_channel_close(handle);
    }
    // PR #15 review item 2: the WM's copy of his surface end too (closable
    // only now that he's gone), and (re-check) of his session end.
    #[cfg(feature = "atrium-apps")]
    {
        let _ = libneo::sys_channel_close(arthur.surface_peer);
        let _ = libneo::sys_channel_close(arthur.session_peer);
    }
    #[cfg(feature = "desktop-resize")]
    {
        scene.configure = None;
        let _ = libneo::sys_channel_close(mailbox);
    }
    // (The table's drop ends nothing more here: `end_all` above ran.)
    #[cfg(feature = "atrium-apps")]
    drop(apps);
    clients.slots[ARTHUR] = None;
    // OT-133: his failure was his alone; the WM goes back to Home.
    #[cfg(all(not(feature = "atrium-apps"), feature = "arthur-contained"))]
    if let Some(code) = failed {
        log_arthur_failed(code);
        return 0;
    }
    #[cfg(all(not(feature = "atrium-apps"), not(feature = "arthur-contained")))]
    let _: Option<i32> = failed;
    #[cfg(feature = "atrium-apps")]
    if let Some(code) = fault {
        Line::new()
            .s(b"DESKTOP session end client=arthur contained=")
            .n(code as u64)
            .s(b"\n")
            .emit();
        return 0;
    }
    match exit {
        Ok(0) => {
            log(b"DESKTOP session end client=arthur exit=0\n");
            0
        }
        // OT-133: an Arthur that ended badly (killed past his exit grace, or
        // an exit code) is his failure, contained.
        #[cfg(all(not(feature = "atrium-apps"), feature = "arthur-contained"))]
        _ => {
            log_arthur_failed(30);
            0
        }
        #[cfg(not(all(not(feature = "atrium-apps"), feature = "arthur-contained")))]
        _ => 30,
    }
}

/// `desktop-workfield-death-test`: the fault Arthur is contained with once
/// the killed Lens is noticed.
#[cfg(feature = "desktop-workfield-death-test")]
const DEATH_TEST_FAULT: i32 = 140;

fn handle_commit(
    surface: Handle,
    registry: &mut SurfaceRegistry,
    identity: libneo::atrium_protocol::Identity,
    scene: &mut Scene,
    client: &SharedPixels,
    shown: bool,
    link: Link,
) -> Result<(), i32> {
    // OT-133 (Jarvis F2): the served link serves the lock here too.
    let (header, request) = link
        .recv_request(Some(&mut *scene), surface)
        .map_err(|_| 50)?;
    // Review item 1 (relay 655): only Arthur's handshake has a window to
    // commit into; another client's first commit is checked, and its pixels
    // wait for its own window (`win_open` takes them).
    let index = if shown { ARTHUR } else { HANDSHAKE };
    let (_, opcode, _) = commit(&request, registry, identity, scene, client, shown, index, 0)
        .map_err(|fault| match fault {
            Fault::Wm(code) => code,
            Fault::Client(_) => 51,
        })?;
    if !link.send_reply(Some(scene), surface, opcode, header.request_id, identity) {
        return Err(52);
    }
    Ok(())
}

/// A1b review item 1: the `index` an app's handshake commit is made under.
/// It names no window, so nothing is copied or presented.
const HANDSHAKE: usize = usize::MAX;

/// `DESKTOP client damage first=WxH at=X,Y band=yes|no`: what the present of
/// the first damage commit actually wrote; `band=yes` when it lies inside the
/// client and is shorter than it. (xtask also bounds its height: one text
/// line for a keystroke in S1/S3.)
#[cfg(feature = "desktop-session-boot-test")]
fn log_damage(damage: Rect, client: Rect) {
    let band = client.covers(&damage) && damage.h < client.h;
    Line::new()
        .s(b"DESKTOP client damage first=")
        .n(damage.w as u64)
        .s(b"x")
        .n(damage.h as u64)
        .s(b" at=")
        .n(damage.x as u64)
        .s(b",")
        .n(damage.y as u64)
        .s(if band { b" band=yes\n" } else { b" band=no\n" })
        .emit();
}

/// A damage commit that lies wholly below Arthur's footer rule: the footer
/// line alone, not the transcript.
#[cfg(feature = "desktop-session-boot-test")]
fn is_footer_band(damage: Rect, client: Rect) -> bool {
    let rule = client
        .bottom()
        .saturating_sub(ARTHUR_FOOTER_RULE_FROM_BOTTOM);
    !damage.is_empty() && damage.y > rule && client.covers(&damage)
}

/// `DESKTOP client footer damage=WxH at=X,Y band=yes|no`: the present of
/// Arthur's footer commit, which must also be a band.
#[cfg(feature = "desktop-session-boot-test")]
fn log_footer_damage(damage: Rect, client: Rect) {
    let band = client.covers(&damage) && damage.h < client.h;
    Line::new()
        .s(b"DESKTOP client footer damage=")
        .n(damage.w as u64)
        .s(b"x")
        .n(damage.h as u64)
        .s(b" at=")
        .n(damage.x as u64)
        .s(b",")
        .n(damage.y as u64)
        .s(if band { b" band=yes\n" } else { b" band=no\n" })
        .emit();
}

/// Accept a client commit (`OP_COMMIT`: the whole surface; S2-F2's
/// `OP_COMMIT_DAMAGE`: the rect it names, validated against the surface),
/// copy exactly that rect of its pixels into the WM's copy (S1-F2) and
/// present it. Returns the serial, the reply opcode and the rect the present
/// actually wrote (output coordinates). A commit the registry refuses (a
/// stale serial, damage outside the surface, another channel's identity)
/// is the client's error and changes nothing; anything else is not a
/// commit (`Wm(50)`).
/// `shown` is false for a client not in front (OT-88 A1a): its commit is
/// accepted and its surface's state kept, and nothing is presented.
#[allow(clippy::too_many_arguments)]
fn commit(
    request: &Request,
    registry: &mut SurfaceRegistry,
    identity: libneo::atrium_protocol::Identity,
    scene: &mut Scene,
    client: &SharedPixels,
    shown: bool,
    #[cfg_attr(not(feature = "atrium-windows"), allow(unused_variables))] index: usize,
    #[cfg_attr(not(feature = "atrium-windows"), allow(unused_variables))] generation: u32,
) -> Result<(u64, u16, Rect), Fault> {
    let provenance = identity.surface_cap_provenance;
    let refused = |e: libneo::atrium_protocol::ProtocolError| Fault::Client(e.status());
    let (serial, opcode, rect) = match *request {
        Request::Commit(commit) => {
            let serial = registry
                .commit_on_channel(commit, provenance)
                .map_err(refused)?;
            #[cfg(not(feature = "atrium-windows"))]
            let c = scene.geo.client;
            #[cfg(feature = "atrium-windows")]
            let c = {
                let (w, h) = scene.win_client_size(index);
                Rect::new(0, 0, w, h)
            };
            (serial, OP_COMMIT, Rect::new(0, 0, c.w, c.h))
        }
        Request::CommitDamage(commit) => {
            let (serial, d) = registry
                .commit_damage_on_channel(commit, provenance)
                .map_err(refused)?;
            let rect = Rect::new(
                usize::from(d.x),
                usize::from(d.y),
                usize::from(d.width),
                usize::from(d.height),
            );
            (serial, OP_COMMIT_DAMAGE, rect)
        }
        _ => return Err(Fault::Wm(50)),
    };
    // A1b (§2.3): every window's commit is taken into its own copy, and
    // presented where its window shows, focused or not. Arthur's window opens
    // with his first commit.
    #[cfg(feature = "atrium-windows")]
    {
        let _ = shown;
        // An app's handshake commit: valid, and nothing copied or presented.
        if index == HANDSHAKE {
            Line::new()
                .s(b"DESKTOP windows handshake commit held\n")
                .emit();
            return Ok((serial, opcode, Rect::default()));
        }
        if index == ARTHUR && scene.wins.id(ARTHUR).is_none() {
            scene.win_open(ARTHUR, 0, client).map_err(Fault::Wm)?;
        }
        let region = scene.win_take(index, generation, client, rect);
        // A1b step 6 (test only): the presented-rect log the minimise leg
        // reads (none while its window is minimised).
        #[cfg(feature = "windows-tick-test")]
        if index != ARTHUR {
            Line::new()
                .s(b"DESKTOP windows commit client=")
                .n(index as u64)
                .s(b" rects=")
                .n(region.rects().len() as u64)
                .s(b"\n")
                .emit();
        }
        #[cfg(feature = "desktop-busy")]
        let busy = if index == ARTHUR {
            scene.end_busy()
        } else {
            Rect::default()
        };
        if scene.home.is_some() {
            return Ok((serial, opcode, Rect::default()));
        }
        let mut written = Rect::default();
        for r in region.rects() {
            let w = scene
                .present(true, wm_rect(*r))
                .map_err(|code| Fault::Wm(100 + code))?;
            written = written.union(&w);
        }
        #[cfg(feature = "desktop-busy")]
        if !busy.is_empty() {
            scene
                .present(true, busy)
                .map_err(|code| Fault::Wm(100 + code))?;
        }
        return Ok((serial, opcode, written));
    }
    #[cfg_attr(feature = "atrium-windows", allow(unreachable_code))]
    if !shown {
        return Ok((serial, opcode, Rect::default()));
    }
    let damage = scene.take_client(client, rect);
    // A9-D: a commit ends the busy emblem; its pixels go back to the client's.
    #[cfg(feature = "desktop-busy")]
    let damage = damage.union(&scene.end_busy());
    // DS-1: while Home is shown (Arthur launching, or held) a commit only
    // updates the WM's copy; the window view presents it when it is shown.
    #[cfg(feature = "desktop-home")]
    if scene.home.is_some() {
        return Ok((serial, opcode, Rect::default()));
    }
    let written = scene
        .present(true, damage)
        .map_err(|code| Fault::Wm(100 + code))?;
    Ok((serial, opcode, written))
}

/// How a session request fails: the client's error, refused in its reply
/// with this protocol status while the session goes on, or the WM's own
/// failure (the session's exit code).
enum Fault {
    Client(u32),
    Wm(i32),
}

/// Refuse a client's request: its reply carries `status`, nothing in the
/// scene or the registry changed, and the session goes on. False if the
/// reply could not be sent.
fn refuse(
    channel: Handle,
    opcode: u16,
    request_id: u64,
    identity: libneo::atrium_protocol::Identity,
    status: u32,
) -> bool {
    #[cfg(feature = "desktop-session-boot-test")]
    Line::new()
        .s(b"DESKTOP request refused op=")
        .n(u64::from(opcode))
        .s(b" status=")
        .n(u64::from(status))
        .s(b"\n")
        .emit();
    send_reply_status(channel, opcode, request_id, identity, status)
}

/// A message too short for a header, or not this protocol's: there is no
/// request to reply to, so it is dropped.
fn log_dropped(len: usize) {
    Line::new()
        .s(b"DESKTOP request dropped len=")
        .n(len as u64)
        .s(b" reason=no-header\n")
        .emit();
}

/// Spawn Arthur with its session channel, plus its NeoFS memory directory
/// when one is provisioned (ephemeral otherwise — exactly the showcase rule).
/// OT-66 K1b: with `cap-rooted-open`, his caps are `ARTHUR_SCOPES` (his own
/// state and the boot modules), not a RootDirCap for all of `/`.
/// OT-133's boot test: the point each launch's Arthur stalls at, in order:
/// his handshake, his first commit, `G`, the load (`M`), the handoff, the
/// LaunchCap, the mailbox (five times), Home's resume, his exit; then a
/// healthy Arthur (`.`).
#[cfg(feature = "arthur-stall-test")]
mod stall_plan {
    use core::sync::atomic::{AtomicUsize, Ordering};

    // `login_arthur_contained`: the handshake, his first commit, `G`, the
    // load, the handoff, the LaunchCap grant.
    #[cfg(not(feature = "arthur-stall-test-mailbox"))]
    const PLAN: &[u8] = b"hcgmdl";
    // `login_arthur_contained_mailbox`: five mailbox failures in a row
    // (Jarvis F4: the broker has four LaunchCap slots, so a leak would fail
    // the fifth launch), then Home's resume and his exit.
    #[cfg(feature = "arthur-stall-test-mailbox")]
    const PLAN: &[u8] = b"rrrrryx";
    static ROUND: AtomicUsize = AtomicUsize::new(0);

    pub fn next() {
        let round = ROUND.fetch_add(1, Ordering::Relaxed);
        let point = PLAN.get(round).copied().unwrap_or(b'.');
        let written = super::login::write_whole("/neofs/.arthur/memory/stall", &[point]);
        super::Line::new()
            .s(b"DESKTOP arthur stall plan round=")
            .n(round as u64)
            .s(b" point=")
            .s(&[point])
            .s(if written {
                b" written=1\n"
            } else {
                b" written=0\n"
            })
            .emit();
    }
}

fn spawn_arthur(session_client: Handle) -> Result<libneo::ProcessHandle, i32> {
    #[cfg(feature = "arthur-stall-test")]
    stall_plan::next();
    match sys_open(
        MEMORY_DIR,
        OPEN_ROOT_TEMPORARY,
        FileRights::LOOKUP.union(FileRights::READDIR),
    ) {
        Ok(memory) => {
            #[cfg(feature = "arthur-actions")]
            let memory = plain_dir(memory);
            let slots = (sys_chan_create(), sys_chan_create());
            let (Ok((_p1, slot1)), Ok((_p2, slot2))) = slots else {
                let _ = sys_close(memory);
                return Err(60);
            };
            let inherited = [session_client, slot1, slot2, Handle(memory.0)];
            // The `.arthur` gate (THINK §1.2): Arthur also gets an
            // ArthurStore bound to his tree (his memory folder and his
            // `.arthur` scope name one tree), through its own syscall.
            #[cfg(feature = "arthur-store")]
            let spawned = libneo::sys_spawn_arthur_store_scoped(
                ARTHUR_MODULE,
                &inherited,
                libneo::ARTHUR_SCOPES,
            );
            #[cfg(not(feature = "arthur-store"))]
            let spawned =
                libneo::sys_spawn_scoped(ARTHUR_MODULE, &inherited, libneo::ARTHUR_SCOPES);
            let _ = sys_close(memory);
            spawned.map(|(_pid, process)| process).map_err(|_| 61)
        }
        Err(_) => {
            log(b"DESKTOP arthur memory=ephemeral reason=no-neofs-arthur-memory\n");
            libneo::sys_spawn_scoped(ARTHUR_MODULE, &[session_client], libneo::ARTHUR_SCOPES)
                .map(|(_pid, process)| process)
                .map_err(|_| 61)
        }
    }
}

/// L1.3a: under `file-caps` (the WM's lent caps) a fresh open also carries
/// the owner's meta bits, and spawn passes on only a plain LOOKUP|READDIR
/// directory without `cap-rooted-open`. So Arthur is handed a derived child
/// with exactly those rights. A kernel without `file-caps` refuses the derive,
/// and the open is passed as before.
#[cfg(feature = "arthur-actions")]
fn plain_dir(dir: libneo::FileHandle) -> libneo::FileHandle {
    let rights = FileRights::LOOKUP.union(FileRights::READDIR);
    match libneo::sys_derive(
        Handle(dir.0),
        libneo::CapRights::new(libneo::meta_rights::USE, rights.bits() as u8),
    ) {
        Ok(child) => {
            let _ = sys_close(dir);
            libneo::FileHandle(child.0)
        }
        Err(_) => dir,
    }
}

#[cfg(not(feature = "desktop-glass"))]
fn log_layout(layout: &DesktopLayout) {
    let tier: &[u8] = match layout.tier {
        atrium_desktop::Tier::Full => b" tier=full client_at=",
        atrium_desktop::Tier::Framed => b" tier=framed client_at=",
        atrium_desktop::Tier::Bare => b" tier=bare client_at=",
    };
    Line::new()
        .s(b"DESKTOP scene full_screen=")
        .n(layout.screen.w as u64)
        .s(b"x")
        .n(layout.screen.h as u64)
        .s(tier)
        .n(layout.client.x as u64)
        .s(b",")
        .n(layout.client.y as u64)
        .s(b" owner=wm stale_pixels=0\n")
        .emit();
}

fn write_dec(out: &mut [u8], mut value: usize) -> usize {
    let mut digits = [0u8; 20];
    let mut len = 0;
    loop {
        digits[len] = b'0' + (value % 10) as u8;
        len += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    for i in 0..len {
        out[i] = digits[len - 1 - i];
    }
    len
}

fn recv_request(channel: Handle) -> Result<(Header, Request), i64> {
    let mut bytes = [0u8; libneo::atrium_protocol::MAX_MESSAGE_LEN];
    let len = sys_recv(channel, &mut bytes);
    if len <= 0 {
        return Err(len);
    }
    decode_request(&bytes[..len as usize]).map_err(|_| libneo::EINVAL)
}

/// A message on the session's surface channel: a request, or bytes that do
/// not decode. For those, `target` is the opcode and request id the header
/// names (`None`: too short for a header, or not this protocol's), and
/// `status` why they were refused.
enum Incoming {
    Request(Header, Request),
    Undecodable {
        target: Option<(u16, u64)>,
        status: u32,
        len: usize,
    },
}

fn incoming(bytes: &[u8]) -> Incoming {
    match decode_request(bytes) {
        Ok((header, request)) => Incoming::Request(header, request),
        Err(error) => Incoming::Undecodable {
            target: libneo::atrium_protocol::request_target(bytes),
            status: error.status(),
            len: bytes.len(),
        },
    }
}

/// The session loop's blocking receive: `Err` only when the channel itself
/// fails (the client is gone).
#[cfg(not(feature = "desktop-pointer"))]
fn recv_incoming(channel: Handle) -> Result<Incoming, i64> {
    let mut bytes = [0u8; libneo::atrium_protocol::MAX_MESSAGE_LEN];
    let len = sys_recv(channel, &mut bytes);
    if len <= 0 {
        return Err(len);
    }
    Ok(incoming(&bytes[..len as usize]))
}

/// DI-1a: `recv_incoming` without parking: `Ok(None)` when nothing waits.
#[cfg(feature = "desktop-pointer")]
fn try_recv_request(channel: Handle) -> Result<Option<Incoming>, i64> {
    let mut bytes = [0u8; libneo::atrium_protocol::MAX_MESSAGE_LEN];
    let len = libneo::sys_try_recv(channel, &mut bytes);
    if len == libneo::EAGAIN {
        return Ok(None);
    }
    if len <= 0 {
        return Err(len);
    }
    Ok(Some(incoming(&bytes[..len as usize])))
}

fn send_reply(
    channel: Handle,
    opcode: u16,
    request_id: u64,
    identity: libneo::atrium_protocol::Identity,
) -> bool {
    let bytes = encode_reply(Reply {
        opcode,
        request_id,
        status: 0,
        identity,
    });
    bytes.len() == REPLY_LEN && reply_send(channel, &bytes)
}

/// A reply to `opcode` carrying a protocol status (0: accepted).
fn send_reply_status(
    channel: Handle,
    opcode: u16,
    request_id: u64,
    identity: libneo::atrium_protocol::Identity,
    status: u32,
) -> bool {
    let bytes = encode_reply(Reply {
        opcode,
        request_id,
        status,
        identity,
    });
    reply_send(channel, &bytes)
}

/// A reply carrying a protocol status (DS-1b launch refusals).
#[cfg(feature = "desktop-home")]
fn send_status(
    channel: Handle,
    request_id: u64,
    identity: libneo::atrium_protocol::Identity,
    status: u32,
) -> bool {
    let bytes = encode_reply(Reply {
        opcode: libneo::atrium_protocol::OP_LAUNCH,
        request_id,
        status,
        identity,
    });
    reply_send(channel, &bytes)
}

/// Send one reply. PR #15 review item 3: while Arthur's session runs beside
/// other clients (`atrium-apps`), a reply on his surface channel is a try
/// (`SYS_TRY_SEND`); if he isn't parked in his receive yet, it is owed and
/// the session loop retries it ([`apps::flush_arthur`]), so the WM is never
/// parked in a send to him. Any other channel, and every other build, sends
/// as before.
fn reply_send(channel: Handle, bytes: &[u8; REPLY_LEN]) -> bool {
    if let Some(sent) = arthur_reply::defer(channel, bytes) {
        return sent;
    }
    sys_send(channel, bytes) == REPLY_LEN as i64
}

/// OT-22 idle witness: the first quiet gap of at least `MIN_GAP_TICKS`
/// between two of Arthur's requests is the idle window; the BSP's idle ticks
/// across it are logged once. The parked build must idle most of it, the
/// spinning control almost none (the pair is the evidence).
#[cfg(feature = "desktop-idle-boot-test")]
mod idle_witness {
    use libneo::{CLOCK_MONOTONIC, sys_clock_gettime, sys_test_idle_ticks};

    const MIN_GAP_TICKS: u64 = 200;
    const NS_PER_TICK: u64 = 10_000_000;

    pub struct Window {
        at: (u64, u64),
        logged: bool,
    }

    fn sample() -> (u64, u64) {
        let ticks = sys_clock_gettime(CLOCK_MONOTONIC).unwrap_or(0) / NS_PER_TICK;
        (ticks, sys_test_idle_ticks().max(0) as u64)
    }

    impl Window {
        pub fn start() -> Self {
            Self {
                at: sample(),
                logged: false,
            }
        }

        /// A request arrived: close the window if the gap before it was long.
        pub fn note_request(&mut self) {
            let now = sample();
            let (ticks, idle) = (now.0 - self.at.0, now.1 - self.at.1);
            if !self.logged && ticks >= MIN_GAP_TICKS {
                self.logged = true;
                let mut line = [0u8; 96];
                let mut n = 0;
                for (label, value) in [
                    (&b"DESKTOP idle window ticks="[..], ticks),
                    (b" idle=", idle),
                    (b" pct=", idle * 100 / ticks),
                ] {
                    line[n..n + label.len()].copy_from_slice(label);
                    n += label.len();
                    n += super::write_dec(&mut line[n..], value as usize);
                }
                line[n] = b'\n';
                super::log(&line[..n + 1]);
            }
            self.at = now;
        }
    }
}

/// The park rule's feed (`neo_atrium::park`): every kind of work the session
/// loop has read and its next turn does, in the builds that have it. Shared
/// by both builds (image A has none of A1a's latches on main; OT-127's Super+G
/// is fed here in either).
#[cfg(any(feature = "desktop-park", feature = "atrium-apps"))]
mod park_rule {
    use super::Scene;
    #[cfg(feature = "desktop-park")]
    use neo_atrium::park::Pending;

    /// Each variant of [`neo_atrium::park::PendingWork`] is fed here.
    #[cfg(feature = "desktop-park")]
    pub fn pending_work(
        scene: &Scene,
        #[cfg(feature = "atrium-apps")] apps: &super::apps::Apps,
    ) -> Pending {
        #[cfg(feature = "atrium-apps")]
        use neo_atrium::park::PendingWork;
        let _ = scene;
        let pending = Pending::NONE;
        #[cfg(feature = "atrium-apps")]
        let pending = pending
            .note(PendingWork::NextClient, scene.next_client.is_some())
            .note(PendingWork::ChipClick, scene.chip_click.is_some());
        #[cfg(feature = "atrium-windows")]
        let pending = pending.note(PendingWork::WindowClick, scene.window_click.is_some());
        #[cfg(all(
            feature = "atrium-open-with",
            feature = "atrium-windows",
            feature = "login"
        ))]
        let pending = pending.note(
            PendingWork::OpenWithReleasable,
            apps.held_open_with.is_some() && !super::lock::locking(),
        );
        // OT-127 I1a: Super+G, and SAK bits carried from an unlock.
        #[cfg(feature = "sak-grants")]
        let pending = pending
            .note(
                neo_atrium::park::PendingWork::GrantsRequested,
                super::grants_request::pending() && !super::arthur_reply::owed(),
            )
            .note(
                neo_atrium::park::PendingWork::SakCarried,
                super::grants_request::carried(),
            );
        #[cfg(feature = "atrium-apps")]
        let _ = apps;
        pending
    }

    /// The session loop's park deadline under the rule. The boot test logs
    /// the first pending work each time it changes (a loop that doesn't
    /// sleep logs once, not every pass).
    #[cfg(feature = "desktop-park")]
    pub fn deadline(pending: Pending, deadline_ns: u64) -> u64 {
        #[cfg(feature = "desktop-session-boot-test")]
        {
            use super::Line;
            use core::sync::atomic::{AtomicU32, Ordering};
            static LAST: AtomicU32 = AtomicU32::new(u32::MAX);
            let first = pending.first();
            let code = first.map_or(u32::MAX - 1, |w| w as u32);
            if LAST.swap(code, Ordering::Relaxed) != code
                && let Some(work) = first
            {
                Line::new()
                    .s(b"DESKTOP park held work=")
                    .s(work.label().as_bytes())
                    .s(b"\n")
                    .emit();
            }
        }
        neo_atrium::park::park_deadline(pending, deadline_ns)
    }

    /// Audit H1: the session loop hands the screen to Home (Arthur yielded)
    /// or ends, so the work it read and didn't do yet is dropped, not left
    /// for Home's loop to spin on or for a later turn to run stale. Every
    /// build calls it (OT-127's Super+G request is dropped here too).
    pub fn drop_pending(
        scene: &mut Scene,
        #[cfg(feature = "atrium-apps")] apps: &mut super::apps::Apps,
        why: &[u8],
    ) {
        // Relay 739: a held "open with" is answered too, not left for a turn
        // that won't come until Arthur is back (`apps::refuse_held_open_with`).
        #[cfg(all(
            feature = "atrium-open-with",
            feature = "atrium-windows",
            feature = "login"
        ))]
        super::apps::refuse_held_open_with(apps, why);
        #[cfg(feature = "atrium-apps")]
        let _ = &apps;
        let dropped = false;
        #[cfg(feature = "atrium-apps")]
        let dropped =
            dropped | scene.next_client.take().is_some() | scene.chip_click.take().is_some();
        #[cfg(feature = "atrium-windows")]
        let dropped = dropped | scene.window_click.take().is_some();
        if dropped {
            super::Line::new()
                .s(b"DESKTOP apps latched dropped why=")
                .s(why)
                .s(b"\n")
                .emit();
        }
        // OT-127 I1a: a Super+G not yet served is Arthur's session's; it
        // isn't carried past a Yield or the session's end (CARRY is: the next
        // take anywhere sees those bits).
        #[cfg(feature = "sak-grants")]
        super::grants_request::drop(why);
        let _ = (scene, why);
    }
}

/// OT-88 A1a (`docs/THINK-2026-10-29-ot88-app-model.md` §2.3): the clients
/// beside Arthur. Each gets its own turn in Arthur's session loop; one is in
/// front at a time (the keyboard, the pointer and the window's pixels), and a
/// fault or exit ends that client only. Arthur stays entry 0, and the others
/// end with his session. A1b puts several windows on screen.
#[cfg(feature = "atrium-apps")]
mod apps {
    use super::{
        ARTHUR, Client, Fault, Incoming, Line, Link, MAX_CLIENTS, Rect, Request, Scene,
        SharedPixels, connect, home, log_dropped, monotonic_ns, try_recv_request,
    };
    use core::sync::atomic::{AtomicBool, Ordering};
    use libneo::atrium_handoff::{HANDOFF, Steps, hand_over};
    use libneo::atrium_launch::{MODULE_PROBE_APP, STATUS_SPAWN_FAILED};
    use libneo::atrium_protocol::ProtocolError;
    use libneo::atrium_protocol::{REPLY_LEN, Reply, encode_reply};
    use libneo::{EAGAIN, Handle, ProcessHandle, WAIT_FLAG_WNOHANG, sys_wait};

    /// Requests served per client per turn (THINK §2.3 item 9): one, so a
    /// busy client can't starve the others or the pointer (CP-54), and the
    /// protocol's one request in flight per client holds on the WM's side.
    const TURN_REQUESTS: usize = 1;
    /// A client's whole handshake, from its spawn (THINK §2.3 item 7).
    const HANDSHAKE_NS: u64 = 2_000_000_000;
    /// A reply the client hasn't received this long after its request marks
    /// it hung, and it is ended (A2's Spine chip shows it before then).
    const REPLY_NS: u64 = 5_000_000_000;
    /// The route handoff's discard step (`K`, then the client's `D`; for
    /// Arthur's resume from Home, his intent and his `D`).
    pub const DISCARD_NS: u64 = 1_000_000_000;
    /// An ended client that hasn't exited this long after its session
    /// channel closed is killed.
    const EXIT_NS: u64 = 1_000_000_000;

    /// A reply the WM owes a client and hasn't been able to hand over: the
    /// client isn't parked in its receive yet (A0k's `SYS_TRY_SEND`).
    #[derive(Clone, Copy)]
    pub struct Pending {
        bytes: [u8; REPLY_LEN],
        since: u64,
        /// The slot's generation the reply was owed in (PR #15 review item
        /// 2): a reply owed to an ended client never reaches the slot's next.
        generation: u32,
    }

    /// The reply owed to Arthur is the root's [`super::arthur_reply`] (one
    /// implementation, with or without the client table); here it is bounded
    /// by [`REPLY_NS`], Arthur's failure past it, contained.
    pub fn arm_arthur(surface: Handle) {
        super::arthur_reply::arm(surface);
    }

    /// Arthur's session ended: his replies (and any owed one) are gone.
    pub fn disarm_arthur() {
        super::arthur_reply::disarm();
    }

    /// A3p: the parked session loop's longest park while it must retry on
    /// its own (a tick: 10 ms).
    #[cfg(feature = "desktop-park")]
    pub const PARK_TICK_NS: u64 = 10_000_000;

    /// A3p (THINK §2.3 item 9): the other clients' part of the parked loop's
    /// wait set: each live client's surface channel (its requests, which
    /// [`turns`] serves; left out while a reply to it is owed) and session
    /// channel (closed when it ends), written
    /// into `out` in slot order; returns how many. Five clients are ten
    /// items; with Arthur's surface, Home's focus, the route and the SAK latch
    /// the set is at most 14 of the kernel's 16. `turns` has already ended and
    /// removed any client whose channel failed this turn, so every handle
    /// named here is a live client's (CP-61).
    ///
    /// A client that sends on its session unprompted breaks the protocol;
    /// `turns` drops the message, whatever its length (logged
    /// `session-dropped`), so the wait parks again.
    #[cfg(feature = "desktop-park")]
    pub fn wait_items(apps: &Apps, out: &mut [libneo::WaitItem]) -> usize {
        use libneo::{WAIT_KIND_CHANNEL, WaitItem};
        let mut n = 0;
        for (client, owed) in apps.clients() {
            // An owed reply's client isn't read this turn (`turns`): its
            // surface stays out, and the tick retries the reply.
            let surface = (!owed).then_some(client.surface);
            for handle in surface.into_iter().chain([client.session]) {
                if n == out.len() {
                    return n;
                }
                out[n] = WaitItem {
                    handle: handle.0,
                    kind: WAIT_KIND_CHANNEL,
                };
                n += 1;
            }
        }
        n
    }

    /// A3p CP-61 witness (`desktop-park-witness`, test only): when the
    /// clients the session loop's park watches change (a slot taken or
    /// emptied, a new generation, new handles), log the set once:
    /// `DESKTOP park set c<slot>g<generation> f=<surface> s=<session>`, one
    /// group per live client, or `clients=none`. The scenario's oracle reads
    /// the numeric handles from it (a slot reused with the same handles).
    #[cfg(feature = "desktop-park-witness")]
    pub fn witness_set(apps: &Apps) {
        use core::sync::atomic::AtomicU64;
        #[allow(clippy::declare_interior_mutable_const)]
        const NONE: AtomicU64 = AtomicU64::new(0);
        static LAST: [AtomicU64; MAX_CLIENTS - 1] = [NONE; MAX_CLIENTS - 1];
        static LOGGED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        let key = |slot: usize| {
            apps.others[slot].as_ref().map_or(0, |c| {
                (u64::from(apps.generation[slot]) << 48)
                    | (u64::from(c.surface.0) << 24)
                    | u64::from(c.session.0)
            })
        };
        let mut changed = !LOGGED.swap(true, Ordering::Relaxed);
        for (slot, last) in LAST.iter().enumerate() {
            changed |= last.swap(key(slot), Ordering::Relaxed) != key(slot);
        }
        if !changed {
            return;
        }
        let mut line = Line::new().s(b"DESKTOP park set");
        let mut any = false;
        for (slot, client) in apps.others.iter().enumerate() {
            let Some(client) = client else { continue };
            any = true;
            line = line
                .s(b" c")
                .n(slot as u64 + 1)
                .s(b"g")
                .n(u64::from(apps.generation[slot]))
                .s(b" f=")
                .n(u64::from(client.surface.0))
                .s(b" s=")
                .n(u64::from(client.session.0));
        }
        if !any {
            line = line.s(b" clients=none");
        }
        line.s(b"\n").emit();
    }

    /// A3p CP-61 witness: after the session loop's park, when the wait
    /// returned a client's item ready, log which, and how long it was parked:
    /// `DESKTOP park woke ms=<ms> ready=c<slot>g<generation><f|s>...`.
    /// `items` are the clients' part of the wait (from `wait_items`), at bit
    /// `first` of the mask on. The table is the one the wait was built from:
    /// `turns` hasn't run since.
    #[cfg(feature = "desktop-park-witness")]
    pub fn witness_wake(
        apps: &Apps,
        items: &[libneo::WaitItem],
        first: usize,
        rc: i64,
        elapsed_ns: u64,
    ) {
        if rc <= 0 {
            return;
        }
        let mut line = Line::new()
            .s(b"DESKTOP park woke ms=")
            .n(elapsed_ns / 1_000_000)
            .s(b" ready=");
        let mut any = false;
        for (k, item) in items.iter().enumerate() {
            if rc & (1i64 << (first + k)) == 0 {
                continue;
            }
            for (slot, client) in apps.others.iter().enumerate() {
                let Some(client) = client else { continue };
                let kind: &[u8] = if item.handle == client.surface.0 {
                    b"f"
                } else if item.handle == client.session.0 {
                    b"s"
                } else {
                    continue;
                };
                any = true;
                line = line
                    .s(b"c")
                    .n(slot as u64 + 1)
                    .s(b"g")
                    .n(u64::from(apps.generation[slot]))
                    .s(kind)
                    .s(b",");
            }
        }
        if any {
            line.s(b"\n").emit();
        }
    }

    /// A3p: the parked loop must come back on its own within a tick: a reply
    /// is owed (to Arthur or another client: the client's receive fires no
    /// wait), or an ended client is being reaped (its exit fires none).
    #[cfg(feature = "desktop-park")]
    pub fn needs_tick(apps: &Apps) -> bool {
        arthur_owed()
            || apps.pending.iter().any(Option::is_some)
            || apps.dying.iter().any(Option::is_some)
    }

    /// Whether a reply to Arthur is still owed (his next request waits).
    pub fn arthur_owed() -> bool {
        super::arthur_reply::owed()
    }

    /// Retry the reply owed to Arthur, as [`turns`] does for every other
    /// client: delivered, still within [`REPLY_NS`], or Arthur is hung or
    /// gone (`Err`, his session's failure, never the WM parked).
    pub fn flush_arthur() -> Result<(), &'static [u8]> {
        super::arthur_reply::flush(Some(REPLY_NS))
    }

    /// Deliver the reply owed to Arthur before a step that must follow it on
    /// his channel (his destroy's exit, a permission's lent cap). The other
    /// clients keep their turns meanwhile; bounded by [`REPLY_NS`]. `Ok(None)`:
    /// Arthur is hung or gone (his failure, contained by the caller); `Err` is
    /// the WM's own.
    pub fn settle_arthur(
        scene: &mut Scene,
        apps: &mut Apps,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
        input: Input,
    ) -> Result<Option<super::arthur_reply::Settled>, i32> {
        let Input {
            home_focus,
            escaped,
        } = input;
        match super::arthur_reply::settle(REPLY_NS, || {
            turns(scene, apps, arthur_activator, arthur_pixels)?;
            serve_input(scene, apps, arthur_activator, home_focus, escaped)?;
            libneo::sys_sched_yield();
            Ok(())
        })? {
            Ok(settled) => Ok(Some(settled)),
            Err(why) => {
                log_client(why, ARTHUR, 0);
                Ok(None)
            }
        }
    }

    /// The WM's own input, for a wait that spans loop turns: the lock and
    /// the pointer (with the SAK chords) for the client in front.
    pub struct Input<'a> {
        pub home_focus: &'a home::HomeFocus,
        pub escaped: &'a mut bool,
    }

    /// PR #15 re-check 2: one pass of the WM's own input service, as the
    /// session loop runs it every turn: the lock (Super+L, the idle lock),
    /// then the pointer and the SAK latch for the client in front. Waits
    /// that retry a client (a settle, a lend, the others' session after
    /// Arthur failed) run it between retries, so no wait on a client pauses
    /// the pointer or the lock.
    pub fn serve_input(
        scene: &mut Scene,
        apps: &Apps,
        arthur_activator: Handle,
        home_focus: &home::HomeFocus,
        escaped: &mut bool,
    ) -> Result<(), i32> {
        #[cfg(feature = "login")]
        super::lock::service(scene)?;
        scene.pointer_tick(apps.front_activator(arthur_activator), home_focus, escaped)
    }

    /// The lend of a permission's cap on Arthur's `surface` channel (PR #15
    /// re-check item 3, input B). Every step is a try
    /// ([`libneo::atrium_lend`]); while Arthur isn't ready for one, the other
    /// clients keep their turns. Not taken within [`REPLY_NS`], or answered
    /// wrong: `Ok(false)`, Arthur's failure (contained by the caller), the WM
    /// never parked on him.
    #[cfg(feature = "arthur-actions")]
    pub fn lend_arthur(
        scene: &mut Scene,
        apps: &mut Apps,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
        surface: Handle,
        lent: Option<(Handle, libneo::CapRights)>,
        input: Input,
    ) -> Result<bool, i32> {
        let Input {
            home_focus,
            escaped,
        } = input;
        let Some((cap, rights)) = lent else {
            return Ok(true);
        };
        use super::permission_lend::{self, Lent};
        match permission_lend::lend(surface, cap, rights, || -> Result<(), i32> {
            turns(scene, apps, arthur_activator, arthur_pixels)?;
            serve_input(scene, apps, arthur_activator, home_focus, escaped)?;
            libneo::sys_sched_yield();
            Ok(())
        })? {
            Lent::Granted | Lent::Refused => Ok(true),
            Lent::TimedOut(step) => {
                log_lend(b"hung", step);
                Ok(false)
            }
            Lent::Failed(step) => {
                log_lend(b"failed", step);
                Ok(false)
            }
        }
    }

    /// A0a: the path a permission lends (the owner's pick), sent to Arthur
    /// after his reply and before the cap, as one raw message. Like
    /// [`lend_arthur`], every try lets the other clients take their turns,
    /// bounded by [`REPLY_NS`]; `Ok(false)`: Arthur didn't take it (his
    /// failure, contained by the caller).
    #[cfg(feature = "arthur-actions")]
    pub fn send_picked_arthur(
        scene: &mut Scene,
        apps: &mut Apps,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
        surface: Handle,
        picked: Option<&str>,
        input: Input,
    ) -> Result<bool, i32> {
        let Input {
            home_focus,
            escaped,
        } = input;
        let Some(picked) = picked else {
            return Ok(true);
        };
        let deadline = monotonic_ns().saturating_add(REPLY_NS);
        loop {
            match libneo::sys_try_send(surface, picked.as_bytes()) {
                r if r == picked.len() as i64 => return Ok(true),
                EAGAIN if monotonic_ns() < deadline => {
                    turns(scene, apps, arthur_activator, arthur_pixels)?;
                    serve_input(scene, apps, arthur_activator, home_focus, escaped)?;
                    libneo::sys_sched_yield();
                }
                EAGAIN => {
                    log_client(b"picked hung", ARTHUR, 0);
                    return Ok(false);
                }
                _ => {
                    log_client(b"picked failed", ARTHUR, 0);
                    return Ok(false);
                }
            }
        }
    }

    #[cfg(feature = "arthur-actions")]
    fn log_lend(what: &[u8], step: libneo::atrium_lend::Step) {
        use libneo::atrium_lend::Step;
        Line::new()
            .s(b"DESKTOP apps arthur lend ")
            .s(what)
            .s(match step {
                Step::Offer => b" step=offer\n",
                Step::Ready => b" step=ready\n",
                Step::Grant => b" step=grant\n",
                Step::Ack => b" step=ack\n",
            })
            .emit();
    }

    /// PR #15 re-check item 3 (input A): Arthur failed (`code`: his channel,
    /// his protocol, or a reply or lend he never took). He alone is ended:
    /// killed and reaped without waiting past [`EXIT_NS`], his replies no
    /// longer tries; the other clients stay, and if he was in front the next
    /// live one takes it. His handles are the session's teardown's to close
    /// (once). Then the session serves the others until none is left.
    pub fn contain_arthur(
        scene: &mut Scene,
        apps: &mut Apps,
        process: ProcessHandle,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
        code: i32,
    ) -> Result<(), i32> {
        disarm_arthur();
        apps.arthur_gone = true;
        let _ = libneo::sys_kill(process);
        let exit = reap_bounded(process);
        // Jarvis #133 re-check (1): Arthur is gone now, not when the last
        // other client ends: he leaves his Workfield, with his tether.
        #[cfg(feature = "desktop-workfield")]
        super::workfield::released(
            scene,
            neo_atrium::workfield::Surface::client(ARTHUR as u8, 0),
        )?;
        let others = apps.others.iter().filter(|c| c.is_some()).count();
        // The wait's own result: his exit code, or an errno when the kill
        // already reaped him (it completes at his last reap).
        Line::new()
            .s(b"DESKTOP apps arthur failed code=")
            .n(code as u64)
            .s(b" wait=")
            .i(match exit {
                Ok(code) => i64::from(code),
                Err(e) => e,
            })
            .s(b" others=")
            .n(others as u64)
            .s(b"\n")
            .emit();
        // A1b (review item 5): his window goes, and if he was in front the
        // window the set focused next takes it.
        #[cfg(feature = "atrium-windows")]
        {
            scene.win_remove(ARTHUR)?;
            if apps.front == ARTHUR {
                fall_back(
                    scene,
                    apps,
                    arthur_activator,
                    arthur_pixels,
                    b"arthur-failed",
                )?;
            }
            Ok(())
        }
        #[cfg(not(feature = "atrium-windows"))]
        {
            if apps.front == ARTHUR
                && let Some(next) = next_other(apps)
            {
                switch(
                    scene,
                    apps,
                    next,
                    arthur_activator,
                    arthur_pixels,
                    b"arthur-failed",
                )?;
            }
            Ok(())
        }
    }

    /// An ended client the WM is reaping without waiting on it.
    #[derive(Clone, Copy)]
    pub struct Dying {
        process: ProcessHandle,
        /// The WM's surface (both ends), buffer, activator and session-peer
        /// handles, when it got them.
        handles: [Option<Handle>; 5],
        since: u64,
        killed: bool,
    }

    /// Whether Super+Tab moves between clients (another one is live). Read by
    /// the SAK latch's decoder, which has no view of the table.
    static CYCLE: AtomicBool = AtomicBool::new(false);

    pub fn cycle_enabled() -> bool {
        CYCLE.load(Ordering::Relaxed)
    }

    pub struct Apps<'a> {
        /// The table's slots after Arthur's: slot `i` is client `i + 1`.
        pub others: &'a mut [Option<Client>],
        /// The client in front (`ARTHUR`, or a slot's index + 1).
        pub front: usize,
        pub output: (usize, usize),
        /// Per slot: the reply owed to that client, if it isn't received yet.
        pub pending: [Option<Pending>; MAX_CLIENTS - 1],
        /// Per slot: an ended client still being reaped.
        pub dying: [Option<Dying>; MAX_CLIENTS - 1],
        /// The slot served first this turn; it moves by one each turn
        /// (fairness, THINK §2.3 item 9).
        pub start: usize,
        /// Per slot: bumped each time a client takes the slot (PR #15 review
        /// item 2), so whatever named the slot's previous client (an owed
        /// reply) no longer matches it.
        pub generation: [u32; MAX_CLIENTS - 1],
        /// PR #15 re-check item 3: Arthur failed and was ended alone
        /// ([`contain_arthur`]); the front never goes back to him.
        pub arthur_gone: bool,
        /// A1b (relay 668 item 3): an "open with" Files asked for as the
        /// session locked, held until unlock: Files' slot, its client's
        /// generation, the request id and what was taken. Files waits in its
        /// receive for the reply, so holding it costs Files nothing.
        #[cfg(all(
            feature = "atrium-open-with",
            feature = "atrium-windows",
            feature = "login"
        ))]
        pub held_open_with: Option<HeldOpenWith>,
    }

    /// A1b (relay 668 item 3): see [`Apps::held_open_with`].
    #[cfg(all(
        feature = "atrium-open-with",
        feature = "atrium-windows",
        feature = "login"
    ))]
    pub struct HeldOpenWith {
        slot: usize,
        generation: u32,
        request_id: u64,
        taken: open_with::Taken,
    }

    impl Apps<'_> {
        pub fn live(&self) -> bool {
            self.others.iter().any(Option::is_some)
        }

        /// A3p: the live clients with whether a reply to each is owed, in
        /// slot order (at most `MAX_CLIENTS - 1`).
        #[cfg(feature = "desktop-park")]
        fn clients(&self) -> impl Iterator<Item = (&Client, bool)> {
            self.others
                .iter()
                .zip(self.pending.iter())
                .filter_map(|(c, p)| c.as_ref().map(|c| (c, p.is_some())))
        }

        /// The activator of the client in front.
        pub fn front_activator(&self, arthur: Handle) -> Handle {
            match self
                .front
                .checked_sub(1)
                .and_then(|i| self.others[i].as_ref())
            {
                Some(client) => client.activator,
                None => arthur,
            }
        }
    }

    /// PR #15 review item 3: Arthur's session's client table. However the
    /// session ends (his destroy, his channel failing, the WM's error), the
    /// other clients are ended and reaped and his replies stop being tries.
    pub struct Session<'a>(pub Apps<'a>);

    impl<'a> core::ops::Deref for Session<'a> {
        type Target = Apps<'a>;
        fn deref(&self) -> &Apps<'a> {
            &self.0
        }
    }

    impl<'a> core::ops::DerefMut for Session<'a> {
        fn deref_mut(&mut self) -> &mut Apps<'a> {
            &mut self.0
        }
    }

    impl Drop for Session<'_> {
        fn drop(&mut self) {
            end_all(&mut self.0);
            disarm_arthur();
        }
    }

    /// Arthur's owed reply failed (`hung`: not taken within [`REPLY_NS`]).
    pub fn log_arthur(why: &[u8]) {
        log_client(why, ARTHUR, 0);
    }

    /// Reap `process` without waiting on it past [`EXIT_NS`]: then it is
    /// killed, and the wait after a kill returns.
    pub fn reap_bounded(process: ProcessHandle) -> Result<i32, i64> {
        let since = monotonic_ns();
        loop {
            match sys_wait(process, WAIT_FLAG_WNOHANG) {
                Err(EAGAIN) if monotonic_ns().saturating_sub(since) < EXIT_NS => {
                    libneo::sys_sched_yield();
                }
                Err(EAGAIN) => {
                    let _ = libneo::sys_kill(process);
                    log_client(b"killed", ARTHUR, 0);
                    return sys_wait(process, 0);
                }
                other => return other,
            }
        }
    }

    /// Whether `module` is an app the client table connects (not the Lens or
    /// the DS-1b probe, which the broker serves itself).
    pub fn is_app(module: u32) -> bool {
        index_of(module).is_some()
    }

    /// The table index a module's client takes (one instance per app).
    fn index_of(module: u32) -> Option<usize> {
        match module {
            MODULE_PROBE_APP => Some(1),
            // OT-61 L5: the browser.
            #[cfg(feature = "atrium-apps-browser")]
            libneo::atrium_launch::MODULE_BROWSER => Some(2),
            // L1a.3: the terminal (THINK-2026-10-31-l1a §2). A2: a slot of
            // its own, so one image can run it and the browser (each app has
            // one slot: the browser 2, the terminal 3, the editor 4; Files
            // will take 5, which fills MAX_CLIENTS, and Settings needs it
            // raised).
            #[cfg(feature = "atrium-terminal")]
            libneo::atrium_launch::MODULE_TERMINAL => Some(3),
            // OT-67 E2: the editor (THINK-2026-10-29-ot67 §7).
            #[cfg(feature = "atrium-editor")]
            libneo::atrium_launch::MODULE_EDITOR => Some(4),
            // OT-88 F1b: Files, the last slot (MAX_CLIENTS - 1).
            #[cfg(feature = "atrium-files")]
            libneo::atrium_launch::MODULE_FILES => Some(5),
            _ => None,
        }
    }

    /// OT-67 E2: the editor's launches this session (the test table's index).
    #[cfg(feature = "atrium-editor")]
    static EDITOR_LAUNCHES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    /// OT-67 E2: the file the editor just spawned is to be lent, once its
    /// handshake is done: `handle << 32 | rights`, or `u64::MAX` for none.
    #[cfg(feature = "atrium-editor")]
    static EDITOR_FILE: core::sync::atomic::AtomicU64 =
        core::sync::atomic::AtomicU64::new(u64::MAX);
    /// F1b (relay 462 P2): whether the last launch's file reached the editor
    /// (`lend_editor_file`'s outcome; false with no file to lend).
    #[cfg(feature = "atrium-editor")]
    static EDITOR_LENT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    /// OT-67 E2: the name note prepared for the next editor spawn:
    /// `note << 32 | note_full`, or `u64::MAX` for none.
    #[cfg(feature = "atrium-editor")]
    static EDITOR_NOTE: core::sync::atomic::AtomicU64 =
        core::sync::atomic::AtomicU64::new(u64::MAX);

    /// #121 item 2: the Reduce Motion state the running editor last got
    /// (0 full, 1 reduced), or [`MOTION_UNSENT`] before its first note.
    #[cfg(feature = "atrium-editor")]
    static EDITOR_MOTION_SENT: core::sync::atomic::AtomicU8 =
        core::sync::atomic::AtomicU8::new(MOTION_UNSENT);
    #[cfg(feature = "atrium-editor")]
    const MOTION_UNSENT: u8 = 2;

    /// #121 item 2: whether Reduce Motion is on now, as the WM itself applies
    /// it: the motion engine's profile (the build feature, the boot
    /// preference, or the settings store, which `settings::apply` keeps it
    /// in step with), else the settings store's value. Reduced and Off both
    /// hold the caret steady. A WM with neither has no setting: off.
    #[cfg(feature = "atrium-editor")]
    fn reduce_motion_now(scene: &Scene) -> bool {
        #[cfg(feature = "desktop-motion")]
        {
            scene.motion_profile != neo_atrium::motion::Profile::Full
        }
        #[cfg(all(not(feature = "desktop-motion"), feature = "atrium-settings-store"))]
        {
            let _ = scene;
            super::settings::current().reduce_motion != settings_core::Motion::Full
        }
        #[cfg(not(any(feature = "desktop-motion", feature = "atrium-settings-store")))]
        {
            let _ = scene;
            false
        }
    }

    /// #121 item 2: tell the running editor Reduce Motion's state when it
    /// hasn't had it yet, or the setting changed since (`motion_note_due`).
    /// Try-only, like the WM's other sends to a client: a channel is a
    /// rendezvous, so the note meets an editor parked in its `recv` (out of
    /// front, where it is whenever another client, Settings or Arthur, has
    /// the keyboard to change the setting); otherwise it stays owed and a
    /// later pass of [`turns`] sends it. Returns whether nothing is owed.
    /// Only the editor gets the note; a settings note to every client is the
    /// seam (libneo `atrium_launch::MOTION_REDUCED`).
    #[cfg(feature = "atrium-editor")]
    fn sync_editor_motion(scene: &Scene, session: Handle) -> bool {
        let sent = match EDITOR_MOTION_SENT.load(Ordering::Relaxed) {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        };
        let now = reduce_motion_now(scene);
        let Some(note) = libneo::atrium_launch::motion_note_due(sent, now) else {
            return true;
        };
        if libneo::sys_try_send(session, &[note]) != 1 {
            return false;
        }
        EDITOR_MOTION_SENT.store(u8::from(now), Ordering::Relaxed);
        Line::new()
            .s(b"DESKTOP apps editor motion reduce=")
            .n(u64::from(now))
            .s(b"\n")
            .emit();
        true
    }

    /// #121 item 2: a new editor's first note, before the handoff's `K` (in
    /// front, it never parks on its session channel). Tried until the editor
    /// is back in its `recv` after the lend, bounded like the lend
    /// ([`DISCARD_NS`]); missed, it stays owed for [`turns`].
    #[cfg(feature = "atrium-editor")]
    fn first_editor_motion(scene: &Scene, session: Handle) {
        EDITOR_MOTION_SENT.store(MOTION_UNSENT, Ordering::Relaxed);
        let deadline = monotonic_ns().saturating_add(DISCARD_NS);
        while !sync_editor_motion(scene, session) && monotonic_ns() < deadline {
            libneo::sys_sched_yield();
        }
    }

    /// OT-67 E2: this launch's file and name note, made *before* the
    /// handshake's deadline starts (`open` calls it ahead of `connect`): the
    /// WM's own work (the open, the note, the boot tests' read-back) must not
    /// spend the new client's [`HANDSHAKE_NS`]. Leaves them in [`EDITOR_FILE`]
    /// and [`EDITOR_NOTE`] for [`spawn_editor`].
    #[cfg(feature = "atrium-editor")]
    fn prepare_editor() {
        use super::editor_launch;
        let n = EDITOR_LAUNCHES.fetch_add(1, Ordering::Relaxed) as usize;
        let launch = editor_launch::for_launch(n);
        #[cfg(any(feature = "editor-boot-test", feature = "editor-refusals-test"))]
        if let Some(launch) = &launch {
            editor_launch::log_file(n, launch);
        }
        let opened = launch.and_then(|launch| match editor_launch::open(&launch) {
            Ok(opened) => Some((opened, launch.rights)),
            Err(errno) => {
                Line::new()
                    .s(b"DESKTOP apps editor file open errno=")
                    .i(errno)
                    .s(b"\n")
                    .emit();
                None
            }
        });
        Line::new()
            .s(b"DESKTOP apps editor prepared n=")
            .n(n as u64)
            .s(if opened.is_some() {
                b" file=yes\n"
            } else {
                b" file=no\n"
            })
            .emit();
        if let Some((opened, rights)) = opened {
            EDITOR_FILE.store(
                u64::from(opened.file.0) << 32 | u64::from(rights.bits()),
                Ordering::Relaxed,
            );
            if let (Some(note), Some(full)) = (opened.note, opened.note_full) {
                EDITOR_NOTE.store(
                    u64::from(note.0) << 32 | u64::from(full.0),
                    Ordering::Relaxed,
                );
            }
        }
    }

    /// Close the prepared name note's handles (the spawn has its own copy,
    /// or there was no spawn).
    #[cfg(feature = "atrium-editor")]
    fn close_editor_note() {
        let packed = EDITOR_NOTE.swap(u64::MAX, Ordering::Relaxed);
        if packed != u64::MAX {
            for h in [(packed >> 32) as u32, packed as u32] {
                let _ = libneo::sys_close(libneo::FileHandle(h));
            }
        }
    }

    /// Close a prepared file the editor never took.
    #[cfg(feature = "atrium-editor")]
    fn close_editor_file() {
        let packed = EDITOR_FILE.swap(u64::MAX, Ordering::Relaxed);
        if packed != u64::MAX {
            let _ = libneo::sys_close(libneo::FileHandle((packed >> 32) as u32));
        }
    }

    /// OT-67 E2: the editor, `neo-worker` built with `editor-app`, spawned
    /// with its session channel and, when this launch has a file, a
    /// read-only note with the file's name ([`prepare_editor`] made both;
    /// `editor_launch` is the seam Files' "open with" and the Spine chip
    /// replace in E2b). The file itself is lent after the handshake
    /// ([`lend_editor_file`]): a spawn inherits no plain file handle. Never a
    /// directory cap: plain `sys_spawn`, not `sys_spawn_client`, so under K1b
    /// it gets no RootDirCap and its root-form opens reach nothing (app-model
    /// THINK §2.4).
    #[cfg(feature = "atrium-editor")]
    fn spawn_editor(session_client: Handle) -> Result<libneo::ProcessHandle, i32> {
        let note = EDITOR_NOTE.load(Ordering::Relaxed);
        let spawned = if note == u64::MAX {
            libneo::sys_spawn("worker", &[session_client])
        } else {
            libneo::sys_spawn("worker", &[session_client, Handle((note >> 32) as u32)])
        };
        let file = EDITOR_FILE.load(Ordering::Relaxed) != u64::MAX;
        let line = Line::new().s(b"DESKTOP apps editor spawn n=").n(u64::from(
            EDITOR_LAUNCHES.load(Ordering::Relaxed).saturating_sub(1),
        ));
        let line = line.s(if file { b" file=yes" } else { b" file=no" });
        match spawned {
            Ok(_) => line.s(b"\n").emit(),
            Err(errno) => line.s(b" errno=").i(errno).s(b"\n").emit(),
        }
        close_editor_note();
        if spawned.is_err() {
            close_editor_file();
        }
        spawned.map(|(_pid, process)| process).map_err(|_| 61)
    }

    /// OT-67 E2: lend the just-connected editor its file over its session
    /// channel (`atrium_lend`, every step a try, bounded by [`DISCARD_NS`]),
    /// with the launch's rights (D6: without WRITE, a read-only view). The
    /// editor, out of front, is parked in its session receive and takes the
    /// offer before the handoff's `K`. A lend it doesn't take leaves it with
    /// no file (its window says so); the WM's copy is closed either way.
    #[cfg(feature = "atrium-editor")]
    fn lend_editor_file(session: Handle) {
        use libneo::atrium_lend::{LendIo, Try, lend};
        let packed = EDITOR_FILE.swap(u64::MAX, Ordering::Relaxed);
        EDITOR_LENT.store(false, Ordering::Relaxed);
        if packed == u64::MAX {
            return;
        }
        let file = Handle((packed >> 32) as u32);
        let rights = libneo::CapRights::new(libneo::meta_rights::USE, packed as u8);
        struct Io {
            channel: Handle,
            cap: Handle,
            rights: libneo::CapRights,
        }
        fn tried(r: i64, done: i64) -> Try {
            match r {
                r if r == done => Try::Done,
                EAGAIN => Try::NotReady,
                _ => Try::Failed,
            }
        }
        impl LendIo for Io {
            fn try_offer(&mut self) -> Try {
                tried(libneo::sys_try_send(self.channel, b"O"), 1)
            }
            fn try_control(&mut self, expected: u8) -> Try {
                let mut byte = [0u8; 1];
                match tried(libneo::sys_try_recv(self.channel, &mut byte), 1) {
                    Try::Done if byte[0] != expected => Try::Failed,
                    other => other,
                }
            }
            fn try_grant(&mut self) -> Try {
                tried(
                    libneo::sys_try_grant(self.channel, self.cap, self.rights),
                    0,
                )
            }
        }
        let mut io = Io {
            channel: session,
            cap: file,
            rights,
        };
        let deadline = monotonic_ns().saturating_add(DISCARD_NS);
        let lent = lend(&mut io, deadline, monotonic_ns, || {
            libneo::sys_sched_yield();
            Ok::<(), ()>(())
        });
        let _ = libneo::sys_close(libneo::FileHandle(file.0));
        EDITOR_LENT.store(lent.is_ok(), Ordering::Relaxed);
        Line::new()
            .s(match lent {
                Ok(()) => b"DESKTOP apps editor file lent rights=".as_slice(),
                Err(_) => b"DESKTOP apps editor file not lent rights=".as_slice(),
            })
            .n(u64::from(packed as u8))
            .s(b"\n")
            .emit();
    }

    /// OT-88 F1b: Files, `neo-worker` built with `files-app`, spawned with
    /// its session channel, a placeholder at 1 (file I/O reserves index 1 for
    /// stdout) and its manifest's one directory cap at 2: a K1b scope on
    /// `FILES_ROOT` with `FILES_ROOT_RIGHTS` (READ, WRITE, LOOKUP, READDIR),
    /// so its root-form opens reach that subtree only (app-model THINK §2.4).
    /// Plain `sys_spawn`: no RootDirCap. The WM keeps no copy of either.
    #[cfg(feature = "atrium-files")]
    fn spawn_files(session_client: Handle) -> Result<libneo::ProcessHandle, i32> {
        use libneo::atrium_launch::{FILES_ROOT, FILES_ROOT_RIGHTS};
        make_files_root();
        #[cfg(any(feature = "files-boot-test", feature = "files-open-with-boot-test"))]
        seed_files_root();
        #[cfg(feature = "lock-open-with-test")]
        seed_lock_notes();
        let root = libneo::sys_open(
            FILES_ROOT,
            libneo::OPEN_SCOPE_DIR,
            libneo::FileRights(u32::from(FILES_ROOT_RIGHTS)),
        )
        .map_err(|errno| {
            Line::new()
                .s(b"DESKTOP apps files root errno=")
                .i(errno)
                .s(b"\n")
                .emit();
            61
        })?;
        let Ok((slot_peer, slot)) = libneo::sys_chan_create() else {
            let _ = libneo::sys_close(root);
            return Err(61);
        };
        let spawned = libneo::sys_spawn("worker", &[session_client, slot, Handle(root.0)]);
        let _ = libneo::sys_close(root);
        let _ = libneo::sys_channel_close(slot_peer);
        let _ = libneo::sys_channel_close(slot);
        let line = Line::new().s(b"DESKTOP apps files spawn root=");
        match spawned {
            Ok(_) => line.s(FILES_ROOT.as_bytes()).s(b"\n").emit(),
            Err(errno) => line.s(b"none errno=").i(errno).s(b"\n").emit(),
        }
        spawned.map(|(_pid, process)| process).map_err(|_| 61)
    }

    /// `login_windows_open_with_lock` (A1b relay 668 item 3): the login VM's
    /// volume has no files of its own, so `notes.txt` is written into Files'
    /// root (once; a later boot keeps it) for Files to open with the editor.
    #[cfg(feature = "lock-open-with-test")]
    fn seed_lock_notes() {
        let ret = match libneo::sys_open(
            "/neofs/Documents/notes.txt",
            libneo::OPEN_CREATE_REGULAR,
            libneo::FileRights::READ.union(libneo::FileRights::WRITE),
        ) {
            Ok(file) => {
                let ret = libneo::sys_file_replace(file, b"Hello\nworld\n");
                let _ = libneo::sys_close(file);
                ret
            }
            Err(errno) => errno,
        };
        Line::new()
            .s(b"DESKTOP files lock seed ret=")
            .i(ret)
            .s(b"\n")
            .emit();
    }

    /// Files' root (`FILES_ROOT`, interim: `/neofs/Documents`) is made in the
    /// volume's root if it is missing; an existing one is kept.
    #[cfg(feature = "atrium-files")]
    fn make_files_root() {
        let Ok(volume) = libneo::sys_open(
            "/neofs",
            libneo::OPEN_SCOPE_DIR,
            libneo::FileRights::LOOKUP.union(libneo::FileRights::WRITE),
        ) else {
            return;
        };
        let made = libneo::sys_mkdir_at(volume, libneo::atrium_launch::FILES_ROOT_NAME);
        let _ = libneo::sys_close(volume);
        if made != 0 && made != libneo::EEXIST {
            Line::new()
                .s(b"DESKTOP apps files root mkdir errno=")
                .i(made)
                .s(b"\n")
                .emit();
        }
    }

    /// Test only (the Files scenarios): the fixture volume's entries move
    /// into Files' root once (`neofs-mkfs` lays extra files at the top level
    /// only), beside a new empty `subdir`, and a file is put in Arthur's
    /// private tree for Files' probe to be refused. `moved` counts all three.
    #[cfg(any(feature = "files-boot-test", feature = "files-open-with-boot-test"))]
    fn seed_files_root() {
        static DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        if DONE.swap(true, Ordering::Relaxed) {
            return;
        }
        let rights = libneo::FileRights::LOOKUP.union(libneo::FileRights::WRITE);
        let (Ok(volume), Ok(docs)) = (
            libneo::sys_open("/neofs", libneo::OPEN_SCOPE_DIR, rights),
            libneo::sys_open(
                libneo::atrium_launch::FILES_ROOT,
                libneo::OPEN_SCOPE_DIR,
                rights,
            ),
        ) else {
            Line::new().s(b"DESKTOP files seed open failed\n").emit();
            return;
        };
        let mut moved = 0u64;
        // (`hello.txt` and `model.neom` stay: the session holds them open;
        // `subdir` stays because `neofs-mkfs verify` requires it at the top,
        // so Documents gets an empty `subdir` of its own.)
        if libneo::sys_mkdir_at(docs, b"subdir") == 0 {
            moved += 1;
        }
        for name in [&b"blob.bin"[..], b"notes.txt"] {
            let ret = libneo::sys_rename_at(volume, name, docs, name);
            if ret == 0 {
                moved += 1;
            } else {
                Line::new()
                    .s(b"DESKTOP files seed name=")
                    .s(name)
                    .s(b" ret=")
                    .i(ret)
                    .s(b"\n")
                    .emit();
            }
        }
        let arthur = libneo::sys_mkdir_at(volume, b".arthur");
        let _ = libneo::sys_close(docs);
        let _ = libneo::sys_close(volume);
        // `memory`, as Arthur's tree has it (and `neofs-mkfs verify` wants).
        let memory = match libneo::sys_open("/neofs/.arthur", libneo::OPEN_SCOPE_DIR, rights) {
            Ok(dir) => {
                let ret = libneo::sys_mkdir_at(dir, b"memory");
                let _ = libneo::sys_close(dir);
                ret
            }
            Err(errno) => errno,
        };
        let probe = match libneo::sys_open(
            "/neofs/.arthur/memory/files-probe.txt",
            libneo::OPEN_CREATE_REGULAR,
            libneo::FileRights::READ.union(libneo::FileRights::WRITE),
        ) {
            Ok(h) => {
                let _ = libneo::sys_close(h);
                0
            }
            Err(errno) => errno,
        };
        Line::new()
            .s(b"DESKTOP files seed moved=")
            .n(moved)
            .s(b" arthur_mkdir=")
            .i(if arthur == libneo::EEXIST { 0 } else { arthur })
            .s(b" memory_mkdir=")
            .i(if memory == libneo::EEXIST { 0 } else { memory })
            .s(b" probe_file=")
            .i(probe)
            .s(b"\n")
            .emit();
    }

    fn spawn_probe_app(session_client: Handle) -> Result<libneo::ProcessHandle, i32> {
        libneo::sys_spawn_client("worker", &[session_client])
            .map(|(_pid, process)| process)
            .map_err(|_| 61)
    }

    /// OT-61 L5: the browser (`/modules/neo-browser`), spawned like the probe
    /// app with its session channel, plus thread authority: real std and
    /// WebRender start threads, and `SYS_THREAD_CREATE` needs a
    /// `BrowserRuntime` handle. It gets a copy of the session root's, derived
    /// to `USE | GRANT` and `THREAD_SPAWN`. GRANT is what spawn needs to
    /// inherit a non-file handle (`sys_spawn_impl`: `EPERM` without it, the
    /// second on-target run's code 61). There is no DERIVE, and the browser
    /// holds no channel but the WM's session, so it can't widen or pass on
    /// more than this one right. Our copy of the derived handle is closed
    /// after the spawn.
    #[cfg(feature = "atrium-apps-browser")]
    fn spawn_browser(session_client: Handle) -> Result<libneo::ProcessHandle, i32> {
        use libneo::handle_info::HandleKind;
        let root = (0..256u32)
            .find(|&idx| {
                libneo::sys_handle_info(idx).is_ok_and(|i| i.kind == HandleKind::BrowserRuntime)
            })
            .ok_or(62)?;
        const THREAD_SPAWN: u8 = 1 << 0;
        let runtime = libneo::sys_derive(
            Handle(root),
            libneo::CapRights::new(
                libneo::meta_rights::USE | libneo::meta_rights::GRANT,
                THREAD_SPAWN,
            ),
        )
        .map_err(|_| 63)?;
        // The browser gets its own frame account of BROWSER_BUDGET, nested
        // under ours (OT-61 C2.2, `mem-quota`): WebRender, Stylo and their
        // threads can't take more than that, and an allocation past it
        // aborts the browser alone (exit 134), which the WM sees as the
        // client's death (ADR-073), not the session's.
        const BROWSER_BUDGET: u64 = 256 * 1024 * 1024;
        let spawned =
            libneo::sys_spawn_budgeted("browser", &[session_client, runtime], BROWSER_BUDGET);
        let _ = libneo::sys_close(libneo::FileHandle(runtime.0));
        if spawned.is_ok() {
            Line::new()
                .s(b"DESKTOP apps browser budget=")
                .n(BROWSER_BUDGET)
                .s(b"\n")
                .emit();
        }
        spawned.map(|(_pid, process)| process).map_err(|errno| {
            Line::new()
                .s(b"DESKTOP apps browser spawn errno=")
                .n(errno.unsigned_abs())
                .s(b"\n")
                .emit();
            61
        })
    }

    /// A module's surface namespace, buffer provenance and spawn.
    #[allow(clippy::type_complexity)]
    fn client_of(
        module: u32,
    ) -> Option<(
        super::ClientIds,
        fn(Handle) -> Result<libneo::ProcessHandle, i32>,
    )> {
        match module {
            MODULE_PROBE_APP => Some((
                super::ClientIds {
                    namespace: libneo::atrium_launch::PROBE_APP_NAMESPACE,
                    buffer_provenance: libneo::atrium_launch::PROBE_APP_BUFFER_PROVENANCE,
                },
                spawn_probe_app,
            )),
            #[cfg(feature = "atrium-apps-browser")]
            libneo::atrium_launch::MODULE_BROWSER => Some((
                super::ClientIds {
                    namespace: libneo::atrium_launch::BROWSER_NAMESPACE,
                    buffer_provenance: libneo::atrium_launch::BROWSER_BUFFER_PROVENANCE,
                },
                spawn_browser,
            )),
            #[cfg(feature = "atrium-terminal")]
            libneo::atrium_launch::MODULE_TERMINAL => Some((
                super::ClientIds {
                    namespace: libneo::atrium_launch::TERMINAL_NAMESPACE,
                    buffer_provenance: libneo::atrium_launch::TERMINAL_BUFFER_PROVENANCE,
                },
                // L1a.3: the same `neo-worker` binary built with
                // `terminal-app`, spawned with its session channel only, as
                // the probe app is; it makes its child's pipes and term page
                // itself.
                spawn_probe_app,
            )),
            #[cfg(feature = "atrium-editor")]
            libneo::atrium_launch::MODULE_EDITOR => Some((
                super::ClientIds {
                    namespace: libneo::atrium_launch::EDITOR_NAMESPACE,
                    buffer_provenance: libneo::atrium_launch::EDITOR_BUFFER_PROVENANCE,
                },
                spawn_editor,
            )),
            #[cfg(feature = "atrium-files")]
            libneo::atrium_launch::MODULE_FILES => Some((
                super::ClientIds {
                    namespace: libneo::atrium_launch::FILES_NAMESPACE,
                    buffer_provenance: libneo::atrium_launch::FILES_BUFFER_PROVENANCE,
                },
                spawn_files,
            )),
            _ => None,
        }
    }

    /// A1b (relay 668 item 3): the "open with" to launch this turn, if any.
    /// One taken while `locking` is held (Files waits for its reply); a held
    /// one is let go once the session is unlocked, or dropped (its file
    /// closed, no reply) if Files ended meanwhile.
    #[cfg(all(
        feature = "atrium-open-with",
        feature = "atrium-windows",
        feature = "login"
    ))]
    fn hold_open_with(
        apps: &mut Apps,
        taken: Option<(usize, u64, open_with::Taken)>,
        locking: bool,
    ) -> Option<(usize, u64, open_with::Taken)> {
        if let Some((slot, request_id, taken)) = taken {
            Line::new().s(b"DESKTOP apps open-with held lock\n").emit();
            apps.held_open_with = Some(HeldOpenWith {
                slot,
                generation: apps.generation[slot],
                request_id,
                taken,
            });
        }
        if locking {
            return None;
        }
        let held = apps.held_open_with.take()?;
        if apps.others[held.slot].is_none() || apps.generation[held.slot] != held.generation {
            held.taken.drop_file();
            Line::new()
                .s(b"DESKTOP apps open-with dropped reason=files-ended\n")
                .emit();
            return None;
        }
        Line::new().s(b"DESKTOP apps open-with released\n").emit();
        Some((held.slot, held.request_id, held.taken))
    }

    /// Relay 739: the session loop leaves its pass for Home (Arthur yielded)
    /// or ends with an "open with" still held. It is answered now, with the
    /// launch refusal, and its file closed:
    /// - Launching it here would launch behind Home: the editor would take
    ///   the front and the input route as Home takes the screen, which is
    ///   what nothing behind Home may do, and Home's resume puts Arthur back
    ///   without reconciling another front.
    /// - Held, Files would wait in its receive for the reply until Arthur is
    ///   back, however long the user stays in Home.
    /// - Refused, Files tells the user at once ("couldn't be opened... Try
    ///   again"), as a chip click read with the Yield is dropped, not run.
    #[cfg(all(
        feature = "atrium-open-with",
        feature = "atrium-windows",
        feature = "login"
    ))]
    pub fn refuse_held_open_with(apps: &mut Apps, why: &[u8]) {
        let Some(held) = apps.held_open_with.take() else {
            return;
        };
        held.taken.drop_file();
        let live = apps.generation[held.slot] == held.generation;
        if let Some(client) = apps.others[held.slot].as_ref().filter(|_| live) {
            // `reply` sends at once (Files waits in its receive for exactly
            // this), else leaves it owed for the next turn.
            reply(
                &mut apps.pending[held.slot],
                apps.generation[held.slot],
                client,
                libneo::atrium_protocol::OP_OPEN_WITH,
                held.request_id,
                libneo::atrium_protocol::STATUS_OPEN_WITH_LAUNCH,
            );
        }
        Line::new()
            .s(b"DESKTOP apps open-with refused why=")
            .s(why)
            .s(if live {
                b" files=live\n" as &[u8]
            } else {
                b" files=gone\n"
            })
            .emit();
    }

    /// Launch (or, if it is running, bring forward) `module`'s app (the
    /// probe app, under `atrium-apps-browser` the browser, or under
    /// `atrium-terminal` (L1a.3) the terminal). Returns the
    /// status for the launching client's reply: a failed spawn or handshake
    /// ends the new client only.
    pub fn open(
        scene: &mut Scene,
        apps: &mut Apps,
        module: u32,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
    ) -> Result<u32, i32> {
        let index = index_of(module).ok_or(140)?;
        let (ids, spawn) = client_of(module).ok_or(140)?;
        // A1b (relay 668 item 3): no launch while the session is locked or
        // locking, as no switch is (A2): the window set is frozen, and a new
        // window would change its stacking and focus under the lock screen.
        // Arthur's launch is refused; Files' "open with" is held before it
        // gets here ([`hold_open_with`]).
        #[cfg(all(feature = "atrium-windows", feature = "login"))]
        if super::lock::locking() {
            Line::new()
                .s(b"DESKTOP apps launch dropped lock module=")
                .n(u64::from(module))
                .s(b"\n")
                .emit();
            return Ok(STATUS_SPAWN_FAILED);
        }
        if apps.others[index - 1].is_some() || apps.dying[index - 1].is_some() {
            if apps.others[index - 1].is_none() {
                // Still being reaped: one instance per app.
                return Ok(STATUS_SPAWN_FAILED);
            }
            switch(
                scene,
                apps,
                index,
                arthur_activator,
                arthur_pixels,
                b"launch",
            )?;
            return Ok(0);
        }
        // The editor's file and name note, before the deadline starts: the
        // ones Files' "open with" handed over (F1b), or else the launch's own
        // (`editor_launch`: the boot tests' table, or no file).
        #[cfg(feature = "atrium-editor")]
        if module == libneo::atrium_launch::MODULE_EDITOR
            && EDITOR_FILE.load(Ordering::Relaxed) == u64::MAX
        {
            prepare_editor();
        }
        let mut spawned = None;
        match connect(
            scene,
            apps.output,
            ids,
            spawn,
            false,
            Link::within(HANDSHAKE_NS),
            &mut spawned,
        ) {
            Ok(client) => {
                #[cfg(feature = "atrium-editor")]
                if module == libneo::atrium_launch::MODULE_EDITOR {
                    lend_editor_file(client.session);
                    // #121 item 2: Reduce Motion's state, before the
                    // handoff's `K` (a new editor has had none).
                    first_editor_motion(scene, client.session);
                }
                apps.pending[index - 1] = None;
                apps.generation[index - 1] = apps.generation[index - 1].wrapping_add(1);
                let mut client = client;
                client.generation = apps.generation[index - 1];
                // A1b: the new client's window, at the cascade's next place,
                // its copy taken from its own surface before anything shows
                // (review item 6: never its slot's predecessor's pixels).
                #[cfg(feature = "atrium-windows")]
                scene.win_open(index, client.generation, &client.pixels)?;
                apps.others[index - 1] = Some(client);
                CYCLE.store(true, Ordering::Relaxed);
                log_client(b"connected", index, u64::from(apps.generation[index - 1]));
                switch(
                    scene,
                    apps,
                    index,
                    arthur_activator,
                    arthur_pixels,
                    b"launch",
                )?;
                Ok(0)
            }
            Err(code) => {
                // A file the failed editor never took: closed, not kept.
                #[cfg(feature = "atrium-editor")]
                if module == libneo::atrium_launch::MODULE_EDITOR {
                    close_editor_note();
                    close_editor_file();
                }
                log_client(b"failed", index, code as u64);
                // `connect` has closed its session and killed it; it is
                // reaped like any ended client, without waiting on it.
                if let Some(process) = spawned {
                    apps.dying[index - 1] = Some(Dying {
                        process,
                        handles: [None; 5],
                        since: monotonic_ns(),
                        killed: true,
                    });
                    reap_dying(apps);
                }
                Ok(STATUS_SPAWN_FAILED)
            }
        }
    }

    /// Each other client's turn, starting one slot further on each turn.
    /// First its owed reply, if any: retried, and a client that hasn't taken
    /// it within [`REPLY_NS`] is hung and ended. Only then up to
    /// [`TURN_REQUESTS`] requests. Commits are presented only for the client
    /// in front; anything else a client sends is refused (`BadState`) in A1a.
    /// Every failure of a client's channel or protocol ends that client
    /// (THINK §2.3 item 8); only `Fault::Wm` is the WM's. Then the reaping,
    /// and a pending Super+Tab.
    pub fn turns(
        scene: &mut Scene,
        apps: &mut Apps,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
    ) -> Result<(), i32> {
        // A1b step 5 (§5 item 4): the window set is frozen while the session
        // is locked or locking, and thawed (the screen repainted from the
        // set) once it is unlocked, before the unlock's route goes back.
        // Test only (`open-with-yield-test`, relay 739): no client turn for a
        // second after an unlock, so Arthur's Yield, sent with it, is read
        // before the turn that would release a held "open with".
        #[cfg(feature = "open-with-yield-test")]
        if super::lock::unlocked_within(1_000_000_000) {
            use core::sync::atomic::{AtomicBool, Ordering};
            static LOGGED: AtomicBool = AtomicBool::new(false);
            if !LOGGED.swap(true, Ordering::Relaxed) {
                Line::new()
                    .s(b"DESKTOP apps turns held test=after-unlock\n")
                    .emit();
            }
            return Ok(());
        }
        #[cfg(all(feature = "atrium-windows", feature = "login"))]
        let locking = super::lock::locking();
        #[cfg(all(feature = "atrium-windows", feature = "login"))]
        scene.win_hold(locking)?;
        #[cfg(feature = "windows-tick-test")]
        tick_others(apps);
        #[cfg(all(feature = "atrium-terminal", feature = "login"))]
        if super::lock::take_resumed() && apps.front != ARTHUR {
            // A1b (relay 668 item 3): Files with an "open with" held over
            // the lock waits in its receive for that reply, not for a `K`;
            // the release below answers it (and the launch moves the front).
            #[cfg(all(feature = "atrium-open-with", feature = "atrium-windows"))]
            let held = apps
                .held_open_with
                .as_ref()
                .is_some_and(|held| held.slot + 1 == apps.front);
            #[cfg(not(all(feature = "atrium-open-with", feature = "atrium-windows")))]
            let held = false;
            if held {
                Line::new()
                    .s(b"DESKTOP apps client resume skipped reason=open-with client=")
                    .n(apps.front as u64)
                    .s(b"\n")
                    .emit();
            } else {
                resume_front(scene, apps, arthur_activator, arthur_pixels)?;
            }
        }
        // #121 item 2: a Reduce Motion change reaches the running editor.
        #[cfg(feature = "atrium-editor")]
        if let Some(Some(editor)) = index_of(libneo::atrium_launch::MODULE_EDITOR)
            .and_then(|index| apps.others.get(index - 1))
        {
            let _ = sync_editor_motion(scene, editor.session);
        }
        // OT-88 F1b: an "open with" taken this turn (Files' slot, its
        // request id, the handle), launched after every client's turn; and
        // whether the editor is running already (one instance per app).
        #[cfg(feature = "atrium-open-with")]
        let mut open_with_taken: Option<(usize, u64, open_with::Taken)> = None;
        #[cfg(feature = "atrium-open-with")]
        let editor_busy = index_of(libneo::atrium_launch::MODULE_EDITOR)
            .is_some_and(|i| apps.others[i - 1].is_some() || apps.dying[i - 1].is_some());
        let n = apps.others.len();
        apps.start = (apps.start + 1) % n.max(1);
        for k in 0..n {
            let slot = (apps.start + k) % n;
            let index = slot + 1;
            let shown = apps.front == index;
            let Some(client) = apps.others[slot].as_mut() else {
                continue;
            };
            let mut ended = None;
            // An owed reply from the slot's previous client is dropped.
            if apps.pending[slot].is_some_and(|p| p.generation != apps.generation[slot]) {
                apps.pending[slot] = None;
                log_client(b"stale-reply-dropped", index, 0);
            }
            if let Some(pending) = apps.pending[slot] {
                match libneo::sys_try_send(client.surface, &pending.bytes) {
                    r if r == REPLY_LEN as i64 => apps.pending[slot] = None,
                    EAGAIN if monotonic_ns().saturating_sub(pending.since) < REPLY_NS => {}
                    EAGAIN => ended = Some(&b"hung"[..]),
                    _ => ended = Some(&b"gone"[..]),
                }
            }
            for _ in 0..TURN_REQUESTS {
                if ended.is_some() || apps.pending[slot].is_some() {
                    break;
                }
                let (opcode, request_id, status) = match try_recv_request(client.surface) {
                    Ok(None) => break,
                    Ok(Some(Incoming::Request(header, request))) => {
                        let status = match request {
                            Request::Commit(_) | Request::CommitDamage(_) => {
                                match super::commit(
                                    &request,
                                    &mut client.registry,
                                    client.identity,
                                    scene,
                                    &client.pixels,
                                    shown,
                                    index,
                                    client.generation,
                                ) {
                                    Ok((_, opcode, _)) => {
                                        reply(
                                            &mut apps.pending[slot],
                                            apps.generation[slot],
                                            client,
                                            opcode,
                                            header.request_id,
                                            0,
                                        );
                                        continue;
                                    }
                                    Err(Fault::Wm(code)) => return Err(code),
                                    Err(Fault::Client(status)) => status,
                                }
                            }
                            // OT-88 F1b: only Files' own surface may ask.
                            #[cfg(feature = "atrium-open-with")]
                            Request::OpenWith(ask)
                                if Some(index) == index_of(libneo::atrium_launch::MODULE_FILES) =>
                            {
                                match open_with::take(client.surface, ask, editor_busy) {
                                    Ok(taken) => {
                                        // Its reply comes after the launch.
                                        open_with_taken = Some((slot, header.request_id, taken));
                                        break;
                                    }
                                    Err(status) => status,
                                }
                            }
                            #[cfg(feature = "atrium-open-with")]
                            Request::OpenWith(_) => {
                                open_with::log_refused(ProtocolError::CapRequired.status());
                                ProtocolError::CapRequired.status()
                            }
                            _ => ProtocolError::BadState.status(),
                        };
                        (header.opcode, header.request_id, status)
                    }
                    Ok(Some(Incoming::Undecodable {
                        target,
                        status,
                        len,
                    })) => match target {
                        Some((opcode, request_id)) => (opcode, request_id, status),
                        None => {
                            log_dropped(len);
                            continue;
                        }
                    },
                    Err(_) => {
                        ended = Some(&b"gone"[..]);
                        break;
                    }
                };
                #[cfg(feature = "desktop-session-boot-test")]
                Line::new()
                    .s(b"DESKTOP request refused op=")
                    .n(u64::from(opcode))
                    .s(b" status=")
                    .n(u64::from(status))
                    .s(b"\n")
                    .emit();
                reply(
                    &mut apps.pending[slot],
                    apps.generation[slot],
                    client,
                    opcode,
                    request_id,
                    status,
                );
            }
            // A3p: the session too. It closes when the client ends, and the
            // kernel may close it before the surface (the thread's exit, then
            // the process's teardown). Unchecked, a closed session keeps the
            // parked loop's wait ready and the WM spins until the surface
            // closes as well (the full tier's `desktop_apps_reuse_boot`). A
            // client never sends on it unprompted (the WM sends, and receives
            // only in a handshake it runs itself), so a message here breaks
            // the protocol: it is dropped and logged, and the wait stays
            // parked.
            #[cfg(feature = "desktop-park")]
            if ended.is_none() {
                let mut note = [0u8; 16];
                match libneo::sys_try_recv(client.session, &mut note) {
                    libneo::EAGAIN => {}
                    libneo::EPIPE => ended = Some(&b"gone"[..]),
                    r => log_client(b"session-dropped", index, r as u64),
                }
            }
            if let Some(why) = ended {
                log_client(why, index, 0);
                end(scene, apps, index, arthur_activator, arthur_pixels)?;
            }
        }
        reap_dying(apps);
        // OT-88 F1b: launch the editor with the file Files handed over, then
        // answer Files (which waits in its receive for exactly this reply).
        // A1b (relay 668 item 3): not while the set is frozen. Taken as the
        // session locks, it is held, and launched on the first turn after
        // unlock (once the thaw has repainted the set).
        #[cfg(all(
            feature = "atrium-open-with",
            feature = "atrium-windows",
            feature = "login"
        ))]
        let open_with_taken = hold_open_with(apps, open_with_taken, locking);
        #[cfg(feature = "atrium-open-with")]
        if let Some((slot, request_id, taken)) = open_with_taken {
            let status = open_with::launch(scene, apps, taken, arthur_activator, arthur_pixels)?;
            if let Some(client) = apps.others[slot].as_ref() {
                reply(
                    &mut apps.pending[slot],
                    apps.generation[slot],
                    client,
                    libneo::atrium_protocol::OP_OPEN_WITH,
                    request_id,
                    status,
                );
            }
        }
        // A2 (Muse, #98): no client is signalled while the session is locked,
        // or as it locks. A Super+Tab taken with Super+L (the lock asked for
        // and not yet engaged: this turn runs before the `lock::service` that
        // engages it) is dropped, not run after unlock: the user's last act
        // was the lock, and unlock gives the front back to the client that
        // had it.
        #[cfg(feature = "login")]
        if super::lock::locking()
            && let Some(via) = scene.next_client.take()
        {
            Line::new()
                .s(b"DESKTOP apps switch dropped lock via=")
                .s(via)
                .s(b"\n")
                .emit();
        }
        if let Some(via) = scene.next_client.take() {
            // A1b (§2.4): the next shown window in stacking order; a
            // minimised one is skipped, and with one window shown there is
            // nothing to switch to.
            #[cfg(feature = "atrium-windows")]
            let next = scene.win_next().unwrap_or(apps.front);
            #[cfg(not(feature = "atrium-windows"))]
            let next = next_live(apps);
            if next != apps.front {
                switch(scene, apps, next, arthur_activator, arthur_pixels, via)?;
            } else {
                // A1b: nothing to switch to (one window shown, say).
                #[cfg(feature = "atrium-windows")]
                Line::new()
                    .s(b"DESKTOP apps switch none via=")
                    .s(via)
                    .s(b"\n")
                    .emit();
            }
        }
        // A2: a Spine chip clicked in the window view (dropped while locked,
        // as a due switch is).
        if let Some(chip) = scene.chip_click.take() {
            #[cfg(feature = "login")]
            let locked = super::lock::locking();
            #[cfg(not(feature = "login"))]
            let locked = false;
            if locked {
                log_chip(b"DESKTOP apps chip dropped lock chip=", chip);
            } else {
                chip_clicked(scene, apps, chip, arthur_activator, arthur_pixels)?;
            }
        }
        // A1b: a window clicked in the window view (dropped while locked).
        #[cfg(feature = "atrium-windows")]
        if let Some(index) = scene.window_click.take() {
            #[cfg(feature = "login")]
            let locked = super::lock::locking();
            #[cfg(not(feature = "login"))]
            let locked = false;
            let live = index == ARTHUR && !apps.arthur_gone
                || apps
                    .others
                    .get(index.wrapping_sub(1))
                    .is_some_and(Option::is_some);
            if !locked && live && index != apps.front {
                Line::new()
                    .s(b"DESKTOP windows click client=")
                    .n(index as u64)
                    .s(b"\n")
                    .emit();
                switch(
                    scene,
                    apps,
                    index,
                    arthur_activator,
                    arthur_pixels,
                    b"click",
                )?;
            }
        }
        refresh_chips(scene, apps).map_err(|c| 100 + c)?;
        Ok(())
    }

    /// A2: the Spine chips' indices (the pointer's `Ctx::app_chips`).
    pub const CHIP_ARTHUR: usize = 0;
    pub const CHIP_APPS: usize = 1;
    /// The app chips' names, in `neo_atrium::layout::APP_CHIPS` order.
    const CHIP_NAMES: [&[u8]; 3] = [b"terminal", b"files", b"settings"];

    /// A2: the module behind app chip `app`, or `None` for an app with no
    /// module yet (Files until F1, Settings until S1: the one switch each
    /// rung flips is its entry here).
    fn chip_module(app: usize) -> Option<u32> {
        match app {
            #[cfg(feature = "atrium-terminal")]
            0 => Some(libneo::atrium_launch::MODULE_TERMINAL),
            // OT-88 F1b: Files' chip launches Files.
            #[cfg(feature = "atrium-files")]
            1 => Some(libneo::atrium_launch::MODULE_FILES),
            // A1b step 6 (test only): Files' chip is the probe app's, so a
            // chip can minimise it.
            #[cfg(all(feature = "windows-tick-test", not(feature = "atrium-files")))]
            1 => Some(MODULE_PROBE_APP),
            _ => None,
        }
    }

    fn log_chip(what: &[u8], chip: usize) {
        Line::new().s(what).n(chip as u64).s(b"\n").emit();
    }

    /// A2: a click on a Spine chip. Arthur's (shown clickable only while
    /// another client is in front) brings him to the front. An app chip
    /// launches its app, or switches to it if it is running (`open`); one
    /// with no module says "Not yet" on its chip and launches nothing.
    fn chip_clicked(
        scene: &mut Scene,
        apps: &mut Apps,
        chip: usize,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
    ) -> Result<(), i32> {
        for app in 0..CHIP_NAMES.len() {
            scene.chrome.set_app_note(app, false);
        }
        if chip == CHIP_ARTHUR {
            if apps.front != ARTHUR && !apps.arthur_gone {
                switch(
                    scene,
                    apps,
                    ARTHUR,
                    arthur_activator,
                    arthur_pixels,
                    b"chip",
                )?;
            }
        } else if let Some(app) = chip
            .checked_sub(CHIP_APPS)
            .filter(|&a| a < CHIP_NAMES.len())
        {
            // A1b step 4: the focused app's chip minimises its window, and
            // the keys go to the window the focus fell to.
            #[cfg(feature = "atrium-windows")]
            if let Some(index) = chip_module(app).and_then(index_of)
                && apps.front == index
                && apps.others[index - 1].is_some()
                && scene.win_shown(index)
            {
                if let Some(next) = scene.win_minimise(index)? {
                    switch(
                        scene,
                        apps,
                        next,
                        arthur_activator,
                        arthur_pixels,
                        b"minimise",
                    )?;
                }
                let spine = super::wm_rect(scene.chrome.layout.spine);
                scene.repaint_chrome(spine);
                scene.present(false, spine).map_err(|c| 100 + c)?;
                return Ok(());
            }
            match chip_module(app) {
                Some(module) => {
                    let status = open(scene, apps, module, arthur_activator, arthur_pixels)?;
                    Line::new()
                        .s(b"DESKTOP apps chip app=")
                        .s(CHIP_NAMES[app])
                        .s(b" status=")
                        .n(u64::from(status))
                        .s(b"\n")
                        .emit();
                }
                None => {
                    Line::new()
                        .s(b"DESKTOP apps chip unavailable app=")
                        .s(CHIP_NAMES[app])
                        .s(b"\n")
                        .emit();
                    scene.chrome.set_app_note(app, true);
                }
            }
        }
        let spine = super::wm_rect(scene.chrome.layout.spine);
        scene.repaint_chrome(spine);
        scene.present(false, spine).map_err(|c| 100 + c)?;
        Ok(())
    }

    /// A2: each chip's look follows the client table: an app in front, in
    /// the background, or not running; Arthur's grey dot while another
    /// client is in front. The Spine is repainted only when a look changed.
    fn refresh_chips(scene: &mut Scene, apps: &Apps) -> Result<(), i32> {
        use neo_atrium::ChipLook;
        let mut changed = false;
        for (app, name) in CHIP_NAMES.iter().enumerate() {
            let look = match chip_module(app).and_then(index_of) {
                Some(index) if apps.others[index - 1].is_some() => {
                    if apps.front == index {
                        ChipLook::Front
                    } else {
                        ChipLook::Background
                    }
                }
                _ => ChipLook::NotRunning,
            };
            if scene.chrome.app_look(app) != look {
                scene.chrome.set_app_look(app, look);
                Line::new()
                    .s(b"DESKTOP apps chip look app=")
                    .s(name)
                    .s(match look {
                        ChipLook::NotRunning => b" look=not-running\n",
                        ChipLook::Front => b" look=front\n",
                        ChipLook::Background => b" look=background\n",
                    })
                    .emit();
                changed = true;
            }
        }
        let behind = apps.front != ARTHUR && !apps.arthur_gone;
        if scene.chrome.arthur_background() != behind {
            scene.chrome.set_arthur_background(behind);
            changed = true;
        }
        if changed {
            let spine = super::wm_rect(scene.chrome.layout.spine);
            scene.repaint_chrome(spine);
            scene.present(false, spine)?;
        }
        Ok(())
    }

    /// Owe client `slot` a reply, and hand it over now if the client is
    /// already parked in its receive; otherwise the next turns retry it.
    fn reply(
        pending: &mut Option<Pending>,
        generation: u32,
        client: &Client,
        opcode: u16,
        request_id: u64,
        status: u32,
    ) {
        let bytes = encode_reply(Reply {
            opcode,
            request_id,
            status,
            identity: client.identity,
        });
        if libneo::sys_try_send(client.surface, &bytes) != REPLY_LEN as i64 {
            *pending = Some(Pending {
                bytes,
                since: monotonic_ns(),
                generation,
            });
        }
    }

    /// A1b step 6 (test only): every 500 ms, a `T` to each client not in
    /// front, a try that lands only on one parked in its session receive (a
    /// busy client misses that tick). `probe-app-tick` commits on it.
    #[cfg(feature = "windows-tick-test")]
    fn tick_others(apps: &Apps) {
        use core::sync::atomic::AtomicU64;
        static LAST: AtomicU64 = AtomicU64::new(0);
        let now = monotonic_ns();
        if now.saturating_sub(LAST.load(Ordering::Relaxed)) < 500_000_000 {
            return;
        }
        LAST.store(now, Ordering::Relaxed);
        for (slot, client) in apps.others.iter().enumerate() {
            if let Some(client) = client
                && slot + 1 != apps.front
            {
                let _ = libneo::sys_try_send(client.session, b"T");
            }
        }
    }

    /// The live client after the one in front, wrapping to Arthur (to the
    /// one in front itself, once Arthur is gone and no other is live).
    fn next_live(apps: &Apps) -> usize {
        if apps.arthur_gone {
            return next_other(apps).unwrap_or(apps.front);
        }
        let n = apps.others.len() + 1;
        (1..n)
            .map(|step| (apps.front + step) % n)
            .find(|&index| index == ARTHUR || apps.others[index - 1].is_some())
            .unwrap_or(ARTHUR)
    }

    /// The live client other than Arthur after the one in front, if any.
    fn next_other(apps: &Apps) -> Option<usize> {
        let n = apps.others.len() + 1;
        (1..=n)
            .map(|step| (apps.front + step) % n)
            .find(|&index| index != ARTHUR && apps.others[index - 1].is_some())
    }

    /// OT-127: the title band's name and trust cue for client `index` (the
    /// table's slots: 1 the probe app, 2 the browser, 3 the terminal, 4 the
    /// editor). The cue says what the client holds, as far as the WM lent
    /// it: the editor one file by grant, the browser a page from the web.
    pub fn title_for(index: usize) -> (&'static str, &'static str) {
        match index {
            ARTHUR => neo_atrium::scene::ARTHUR_TITLE,
            2 => ("Browser", "\u{b7} web content"),
            3 => ("Terminal", "\u{b7} owned"),
            4 => ("Editor", "\u{b7} one file, lent"),
            _ => ("App", "\u{b7} owned"),
        }
    }

    /// Put client `index`'s title in the title band and present it (no-op if
    /// it is already there). Home hides the title band, so nothing is
    /// presented while Home shows; the base is repainted either way.
    #[cfg_attr(not(feature = "desktop-workfield"), allow(unused_variables))]
    fn retitle(scene: &mut Scene, apps: &Apps, index: usize) -> Result<(), i32> {
        // OT-127 I0: only a member client is tethered; a directly launched
        // app in front is not.
        #[cfg(feature = "desktop-workfield")]
        {
            scene.chrome.set_front(index as u8, generation(apps, index));
            super::workfield::sync(scene)?;
        }
        let (name, cue) = title_for(index);
        let Some(label) = scene.chrome.set_title(name, cue) else {
            return Ok(());
        };
        let damage = super::wm_rect(label);
        scene.repaint_chrome(damage);
        if scene.home.is_none() {
            scene.present(true, damage).map_err(|code| 100 + code)?;
        }
        Ok(())
    }

    /// The front after client `index` ended or failed its handoff: Arthur,
    /// or once he is gone the next live client (none: the session's
    /// `serve_others` ends and Home takes the route back).
    fn fall_back(
        scene: &mut Scene,
        apps: &mut Apps,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
        via: &[u8],
    ) -> Result<(), i32> {
        // A1b (review item 4): the window the set focused once the ended one
        // left (the next shown window down), if its client is live.
        #[cfg(feature = "atrium-windows")]
        if let Some(next) = scene.win_focused_client().filter(|&next| {
            if next == ARTHUR {
                !apps.arthur_gone
            } else {
                apps.others.get(next - 1).is_some_and(Option::is_some)
            }
        }) {
            return switch(scene, apps, next, arthur_activator, arthur_pixels, via);
        }
        if !apps.arthur_gone {
            return switch(scene, apps, ARTHUR, arthur_activator, arthur_pixels, via);
        }
        match next_other(apps) {
            Some(next) => switch(scene, apps, next, arthur_activator, arthur_pixels, via),
            None => {
                apps.front = ARTHUR;
                Ok(())
            }
        }
    }

    /// Bring client `index` to the front by the ordered handoff (swap the
    /// route, the client discards its queue and answers, then present its
    /// whole surface). Arthur's own turn protocol is his session's: he never
    /// left his loop, and no key reached his queue while another client held
    /// the route, so he is given the route and shown.
    fn switch(
        scene: &mut Scene,
        apps: &mut Apps,
        index: usize,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
        via: &[u8],
    ) -> Result<(), i32> {
        // Test only (F1a's item 6 on the real volume): Files leaving the
        // front is when another process moves its folder.
        #[cfg(feature = "files-stale-test")]
        if Some(apps.front) == index_of(libneo::atrium_launch::MODULE_FILES) && index != apps.front
        {
            open_with::rename_stale();
        }
        // A1b (§2.4, review item 2): the window is raised and presented
        // first, then the handoff (swap, discard, present) as before.
        #[cfg(feature = "atrium-windows")]
        scene.win_raise(index)?;
        if index == ARTHUR {
            home::swap_to(arthur_activator, 141)?;
            show(scene, ARTHUR, arthur_pixels)?;
        } else {
            let client = apps.others[index - 1].as_ref().ok_or(142)?;
            let link = Link::within(DISCARD_NS);
            let handed = hand_over(
                &mut Steps {
                    swap: || home::swap_to(client.activator, 143),
                    // The client's own step: bounded, and its failure is
                    // the client's (THINK §2.3 items 7, 8).
                    discard: || {
                        if !link.send(None, client.session, b"K")
                            || !link.recv_control(None, client.session, b'D')
                        {
                            return Err(DISCARD_FAILED);
                        }
                        Ok(())
                    },
                    present: || show(scene, index, &client.pixels),
                },
                &HANDOFF,
            );
            match handed {
                Ok(()) => {}
                Err(DISCARD_FAILED) => {
                    log_client(b"discard-failed", index, 0);
                    end(scene, apps, index, arthur_activator, arthur_pixels)?;
                    // PR #15 review item 2: the swap already gave the route
                    // to the failed client, whatever `front` still says. The
                    // route and the front go back to Arthur on every failed
                    // handoff, not only when the failed client was in front
                    // (re-check item 3: or to the next live client, Arthur
                    // gone).
                    return fall_back(
                        scene,
                        apps,
                        arthur_activator,
                        arthur_pixels,
                        b"handoff-failed",
                    );
                }
                Err(code) => return Err(code),
            }
        }
        apps.front = index;
        Line::new()
            .s(b"DESKTOP apps front client=")
            .n(index as u64)
            .s(b" via=")
            .s(via)
            .s(b"\n")
            .emit();
        #[cfg(feature = "lock-switch-test")]
        if index != ARTHUR && via == b"launch" {
            super::pointer::hold_sak();
        }
        // OT-127: the title band names the client now in front (it said
        // "Arthur · owned" whatever was in front). Last: the client already
        // has the route, and this present must not delay anything the
        // switch's witnesses order on.
        retitle(scene, apps, index)
    }

    /// The generation of the client in slot `index`: how many clients the
    /// slot has held (Arthur's slot holds one per session, generation 0).
    /// OT-127 I0 keys a Workfield member by slot and generation, so a slot's
    /// new client is never its old client's member.
    #[cfg(feature = "desktop-workfield")]
    pub fn generation(apps: &Apps, index: usize) -> u32 {
        if index == ARTHUR {
            0
        } else {
            apps.generation[index - 1]
        }
    }

    /// L1a.3: an unlock gave the route back to the client in front
    /// ([`super::lock::take_resumed`]). Its receive failed while locked, so it
    /// parked for a turn's `K`; this is that turn's discard step, without the
    /// swap (the unlock made it the route). What its queue held is discarded
    /// by the client, as on any turn: nothing typed while locked reaches it
    /// (THINK-2026-10-31-l1a §6). A client that doesn't answer is ended, as a
    /// failed switch is.
    #[cfg(all(feature = "atrium-terminal", feature = "login"))]
    fn resume_front(
        scene: &mut Scene,
        apps: &mut Apps,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
    ) -> Result<(), i32> {
        let index = apps.front;
        let Some(client) = apps
            .others
            .get(index.wrapping_sub(1))
            .and_then(Option::as_ref)
        else {
            return Ok(());
        };
        let link = Link::within(DISCARD_NS);
        if link.send(None, client.session, b"K") && link.recv_control(None, client.session, b'D') {
            log_client(b"resumed", index, 0);
            return Ok(());
        }
        log_client(b"discard-failed", index, 0);
        end(scene, apps, index, arthur_activator, arthur_pixels)?;
        fall_back(
            scene,
            apps,
            arthur_activator,
            arthur_pixels,
            b"resume-failed",
        )
    }

    /// [`switch`]'s discard step failed: the client's fault, not the WM's.
    const DISCARD_FAILED: i32 = 144;

    /// Present a client's whole surface in the window (A1b: in its own
    /// window, which [`switch`] raised before the handoff).
    #[cfg_attr(not(feature = "atrium-windows"), allow(unused_variables))]
    fn show(scene: &mut Scene, index: usize, pixels: &SharedPixels) -> Result<(), i32> {
        #[cfg(feature = "atrium-windows")]
        {
            return scene.win_show(index, pixels);
        }
        #[cfg_attr(feature = "atrium-windows", allow(unreachable_code))]
        let c = scene.geo.client;
        let damage = scene.take_client(pixels, Rect::new(0, 0, c.w, c.h));
        scene
            .present(true, damage)
            .map(|_| ())
            .map_err(|code| 100 + code)
    }

    /// End client `index`: close its session channel (a well-behaved
    /// client exits on `EPIPE`) and hand it to the reaping
    /// ([`reap_dying`]), which never waits on it; then, if it was in front,
    /// give the front back to Arthur.
    fn end(
        scene: &mut Scene,
        apps: &mut Apps,
        index: usize,
        arthur_activator: Handle,
        arthur_pixels: &SharedPixels,
    ) -> Result<(), i32> {
        let Some(client) = apps.others[index - 1].take() else {
            return Ok(());
        };
        apps.pending[index - 1] = None;
        // OT-127 I0: an ended client leaves its Workfield, with its tether.
        #[cfg(feature = "desktop-workfield")]
        super::workfield::released(
            scene,
            neo_atrium::workfield::Surface::client(index as u8, generation(apps, index)),
        )?;
        let _ = libneo::sys_channel_close(client.session);
        apps.dying[index - 1] = Some(Dying {
            process: client.process,
            handles: [
                Some(client.surface),
                Some(client.surface_peer),
                Some(client.buffer),
                Some(client.activator),
                Some(client.session_peer),
            ],
            since: monotonic_ns(),
            killed: false,
        });
        CYCLE.store(apps.live(), Ordering::Relaxed);
        // A1b: its window goes, and what it covered is repainted.
        #[cfg(feature = "atrium-windows")]
        scene.win_remove(index)?;
        if apps.front == index {
            fall_back(
                scene,
                apps,
                arthur_activator,
                arthur_pixels,
                b"client-ended",
            )?;
        }
        reap_dying(apps);
        Ok(())
    }

    /// Reap what has exited, without waiting (`WNOHANG`). A client still
    /// running [`EXIT_NS`] after its channel closed is killed, once.
    fn reap_dying(apps: &mut Apps) {
        for slot in 0..apps.dying.len() {
            let Some(dying) = apps.dying[slot].as_mut() else {
                continue;
            };
            match sys_wait(dying.process, WAIT_FLAG_WNOHANG) {
                Ok(exit) => {
                    let dying = apps.dying[slot].take().expect("checked above");
                    release(slot, &dying);
                    log_client(b"ended", slot + 1, exit as u32 as u64);
                }
                Err(EAGAIN) => {
                    if !dying.killed && monotonic_ns().saturating_sub(dying.since) >= EXIT_NS {
                        let _ = libneo::sys_kill(dying.process);
                        dying.killed = true;
                        log_client(b"killed", slot + 1, 0);
                    }
                }
                Err(_) => {
                    // No exit code to claim (already reaped, or gone):
                    // release what the WM held.
                    let dying = apps.dying[slot].take().expect("checked above");
                    release(slot, &dying);
                    log_client(b"ended", slot + 1, u64::MAX);
                }
            }
        }
    }

    /// Close what the WM held of a reaped client, its process handle last.
    /// PR #15 review item 2: with the kernel's `close-object-handles`,
    /// `SYS_CLOSE` releases every kind held here (channels, the buffer, the
    /// focus activator, the process), and each result is checked: a handle
    /// that didn't close is counted in the log line, never ignored.
    fn release(slot: usize, dying: &Dying) {
        let mut failed = 0u64;
        let mut closed = 0u64;
        for handle in dying
            .handles
            .into_iter()
            .flatten()
            .chain(core::iter::once(Handle(dying.process.0)))
        {
            if libneo::sys_channel_close(handle) == 0 {
                closed += 1;
            } else {
                failed += 1;
            }
        }
        Line::new()
            .s(b"DESKTOP apps released client=")
            .n(slot as u64 + 1)
            .s(b" closed=")
            .n(closed)
            .s(b" failed=")
            .n(failed)
            .s(b"\n")
            .emit();
        // Boot-test discriminator: the ended client's activator is stale now;
        // giving it the route must be refused (nothing reopened its number
        // in between: the WM makes no handle while releasing).
        #[cfg(feature = "desktop-session-boot-test")]
        if let Some(activator) = dying.handles[3] {
            let refused = libneo::sys_input_focus_activate(activator) != 0;
            Line::new()
                .s(b"DESKTOP apps stale activator client=")
                .n(slot as u64 + 1)
                .s(if refused {
                    b" refused=yes\n"
                } else {
                    b" refused=no\n"
                })
                .emit();
        }
    }

    /// End every other client (Arthur's session is ending), and reap them.
    /// Each is killed if it hasn't exited [`EXIT_NS`] after its close, so this
    /// takes at most that long plus the kill, whatever the clients do.
    pub fn end_all(apps: &mut Apps) {
        for slot in 0..apps.others.len() {
            if let Some(client) = apps.others[slot].take() {
                apps.pending[slot] = None;
                let _ = libneo::sys_channel_close(client.session);
                apps.dying[slot] = Some(Dying {
                    process: client.process,
                    handles: [
                        Some(client.surface),
                        Some(client.surface_peer),
                        Some(client.buffer),
                        Some(client.activator),
                        Some(client.session_peer),
                    ],
                    since: monotonic_ns(),
                    killed: false,
                });
            }
        }
        apps.front = ARTHUR;
        CYCLE.store(false, Ordering::Relaxed);
        // Bounded too: past twice the kill grace, what is left is reported
        // and its handles stay held (the session's teardown releases them).
        let give_up = monotonic_ns().saturating_add(2 * EXIT_NS);
        while apps.dying.iter().any(Option::is_some) && monotonic_ns() < give_up {
            reap_dying(apps);
            libneo::sys_sched_yield();
        }
        for slot in 0..apps.dying.len() {
            if apps.dying[slot].take().is_some() {
                log_client(b"unreaped", slot + 1, 0);
            }
        }
    }

    fn log_client(what: &[u8], index: usize, value: u64) {
        Line::new()
            .s(b"DESKTOP apps client ")
            .s(what)
            .s(b" client=")
            .n(index as u64)
            .s(b" value=")
            .n(value)
            .s(b"\n")
            .emit();
    }

    /// OT-88 F1b (app-model THINK §4.3, E2b): the broker's half of Files'
    /// "open with". Files sends `OP_OPEN_WITH {module, name_len, rights}`
    /// and then the name, on its surface channel. The broker:
    /// 1. takes the name (always, refusing or not: IPC is a rendezvous, and
    ///    Files' send of it would otherwise wait on a WM that never reads);
    /// 2. judges the module and the rights against the manifest
    ///    (`judge_open_with`), and refuses a second editor;
    /// 3. sends `R` and takes the grant of the one file, with no more rights
    ///    than it judged (the kernel's receive ceiling), and checks the
    ///    handle is a file with exactly those rights;
    /// 4. after every client's turn, launches the editor with that handle in
    ///    place of `editor_launch`'s, and replies.
    ///
    /// Every step is a try with a deadline (THINK §2.3 item 7: the WM never
    /// waits on a client): the name, the `R` and the grant share one
    /// `DISCARD_NS`; the lend to the editor has its own `DISCARD_NS`; the
    /// editor's handshake has `HANDSHAKE_NS`; the reply to Files goes through
    /// the pending-reply retry, bounded by `REPLY_NS`. A refusal drops
    /// whatever was taken; the broker never holds a directory, and never
    /// lends Files anything back.
    #[cfg(feature = "atrium-files")]
    mod open_with {
        #[cfg(feature = "atrium-open-with")]
        use super::super::{Line, Link, Scene, SharedPixels};
        #[cfg(feature = "atrium-open-with")]
        use super::{Apps, DISCARD_NS, EDITOR_FILE, EDITOR_LAUNCHES, EDITOR_NOTE};
        #[cfg(feature = "atrium-open-with")]
        use core::sync::atomic::Ordering;
        #[cfg(feature = "atrium-open-with")]
        use libneo::Handle;
        #[cfg(feature = "atrium-open-with")]
        use libneo::atrium_protocol::{
            OPEN_WITH_NAME_MAX, OPEN_WITH_READY, OpenWith, STATUS_OPEN_WITH_HANDLE,
            STATUS_OPEN_WITH_RUNNING,
        };

        /// What the broker took from Files: the one file, its rights, and
        /// the name for the editor's title (not authority).
        #[cfg(feature = "atrium-open-with")]
        pub struct Taken {
            file: Handle,
            rights: u8,
            name: [u8; OPEN_WITH_NAME_MAX],
            name_len: usize,
        }

        /// A1b (relay 668 item 3): a held "open with" let go without a
        /// launch: the file Files granted is closed.
        #[cfg(all(
            feature = "atrium-open-with",
            feature = "atrium-windows",
            feature = "login"
        ))]
        impl Taken {
            pub fn drop_file(self) {
                let _ = libneo::sys_close(libneo::FileHandle(self.file.0));
            }
        }

        /// Steps 1-3. `Err` is the reply's status; nothing is kept.
        #[cfg(feature = "atrium-open-with")]
        pub fn take(surface: Handle, ask: OpenWith, editor_busy: bool) -> Result<Taken, u32> {
            let link = Link::within(DISCARD_NS);
            let mut name = [0u8; OPEN_WITH_NAME_MAX];
            let mut buf = [0u8; OPEN_WITH_NAME_MAX + 1];
            let got = link.retry(None, || libneo::sys_try_recv(surface, &mut buf));
            let name_len = usize::from(ask.name_len);
            if got != ask.name_len as i64 {
                return Err(refused(STATUS_OPEN_WITH_HANDLE));
            }
            name[..name_len].copy_from_slice(&buf[..name_len]);
            // Logged escaped, whatever it holds (relay 463 item 4): the log
            // is line-structured, and the name is Files' bytes.
            let line = Line::new()
                .s(b"DESKTOP apps open-with ask module=")
                .n(u64::from(ask.module_id))
                .s(b" rights=")
                .n(u64::from(ask.rights))
                .s(b" name=");
            escaped(line, &name[..name_len]).s(b"\n").emit();
            let shown = core::str::from_utf8(&name[..name_len])
                .is_ok_and(libneo::atrium_launch::open_with_name_ok);
            if !shown {
                return Err(refused(STATUS_OPEN_WITH_HANDLE));
            }
            let rights =
                libneo::atrium_launch::judge_open_with(u32::from(ask.module_id), ask.rights)
                    .map_err(refused)?;
            if editor_busy {
                return Err(refused(STATUS_OPEN_WITH_RUNNING));
            }
            if !link.send(None, surface, &[OPEN_WITH_READY]) {
                return Err(refused(STATUS_OPEN_WITH_HANDLE));
            }
            // The ceiling: GRANT (to lend it on) and the judged rights only.
            let ceiling = libneo::CapRights::new(
                libneo::meta_rights::USE | libneo::meta_rights::GRANT,
                rights,
            );
            let file = link.recv_grant(None, surface, ceiling).map_err(|errno| {
                Line::new()
                    .s(b"DESKTOP apps open-with grant errno=")
                    .i(errno)
                    .s(b"\n")
                    .emit();
                refused(STATUS_OPEN_WITH_HANDLE)
            })?;
            let info = libneo::sys_handle_info(file.0);
            // Is it a directory? `OpenFile::readdir_one`
            // (kernel/src/fs/mod.rs:742-758) checks the handle is current
            // (ESTALE), then the inode's kind (ENOTDIR for anything but a
            // directory), and only then the rights (EACCES): a directory or a
            // K1b scope never answers ENOTDIR, however its handle was
            // narrowed. The cursor is ours, so no file offset moves (relay
            // 463 items 3, 5). Residual, accepted: a NeoFS model inode is a
            // non-directory too; it is READ-only, so only a READ ask could
            // pass one, and Files can read it anyway.
            let mut probe_buf = [0u8; 64];
            let mut probe_cursor = 0u64;
            let dir_probe = libneo::sys_readdir(
                libneo::FileHandle(file.0),
                &mut probe_buf,
                &mut probe_cursor,
            );
            let matches = info.is_ok_and(|info| {
                libneo::atrium_launch::granted_matches(
                    info.kind == libneo::handle_info::HandleKind::File,
                    dir_probe,
                    info.file_rights,
                    rights,
                ) && info.cap_meta & libneo::meta_rights::GRANT != 0
            });
            if !matches {
                if let Ok(info) = info {
                    Line::new()
                        .s(b"DESKTOP apps open-with handle file_rights=")
                        .n(u64::from(info.file_rights))
                        .s(b" meta=")
                        .n(u64::from(info.cap_meta))
                        .s(b" dir_probe=")
                        .i(dir_probe)
                        .s(b"\n")
                        .emit();
                }
                let _ = libneo::sys_close(libneo::FileHandle(file.0));
                return Err(refused(STATUS_OPEN_WITH_HANDLE));
            }
            Line::new()
                .s(b"DESKTOP apps open-with granted rights=")
                .n(u64::from(rights))
                .s(b"\n")
                .emit();
            Ok(Taken {
                file,
                rights,
                name,
                name_len,
            })
        }

        /// Step 4: the editor, launched with the handle and a name note; its
        /// status is Files' reply. Whatever the launch didn't take (a failed
        /// spawn, a slot still being reaped) is closed here, not kept.
        #[cfg(feature = "atrium-open-with")]
        pub fn launch(
            scene: &mut Scene,
            apps: &mut Apps,
            taken: Taken,
            arthur_activator: Handle,
            arthur_pixels: &SharedPixels,
        ) -> Result<u32, i32> {
            let name = core::str::from_utf8(&taken.name[..taken.name_len]).unwrap_or_default();
            let n = EDITOR_LAUNCHES.fetch_add(1, Ordering::Relaxed);
            EDITOR_FILE.store(
                u64::from(taken.file.0) << 32 | u64::from(taken.rights),
                Ordering::Relaxed,
            );
            if let Some((note, full)) = super::super::editor_launch::name_note(name) {
                EDITOR_NOTE.store(
                    u64::from(note.0) << 32 | u64::from(full.0),
                    Ordering::Relaxed,
                );
            }
            Line::new()
                .s(b"DESKTOP apps editor prepared n=")
                .n(u64::from(n))
                .s(b" file=yes from=files\n")
                .emit();
            let opened = super::open(
                scene,
                apps,
                libneo::atrium_launch::MODULE_EDITOR,
                arthur_activator,
                arthur_pixels,
            );
            // Taken by the spawn and the lend, or never: closed either way.
            super::close_editor_note();
            super::close_editor_file();
            // Success only if the file reached the editor and the editor is
            // in front (relay 462 P2): a lend past its deadline, or a handoff
            // that failed and fell back, is a failed launch to Files.
            let opened = opened? == 0;
            let lent = super::EDITOR_LENT.load(Ordering::Relaxed);
            let in_front = super::index_of(libneo::atrium_launch::MODULE_EDITOR)
                .is_some_and(|editor| apps.front == editor && apps.others[editor - 1].is_some());
            let status = libneo::atrium_launch::open_with_outcome(opened, lent, in_front);
            Line::new()
                .s(b"DESKTOP apps open-with status=")
                .n(u64::from(status))
                .s(b"\n")
                .emit();
            Ok(status)
        }

        /// `bytes` into `line`, printable ASCII as it is and every other byte
        /// as `\xNN` (a backslash too), so a name can't break a log line.
        #[cfg(feature = "atrium-open-with")]
        fn escaped(mut line: Line, bytes: &[u8]) -> Line {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            for &b in bytes {
                line = if (0x20..0x7f).contains(&b) && b != b'\\' {
                    line.s(&[b])
                } else {
                    line.s(&[
                        b'\\',
                        b'x',
                        HEX[usize::from(b >> 4)],
                        HEX[usize::from(b & 15)],
                    ])
                };
            }
            line
        }

        /// Log a refusal; returns its status.
        #[cfg(feature = "atrium-open-with")]
        pub fn refused(status: u32) -> u32 {
            log_refused(status);
            status
        }

        #[cfg(feature = "atrium-open-with")]
        pub fn log_refused(status: u32) {
            Line::new()
                .s(b"DESKTOP apps open-with refused status=")
                .n(u64::from(status))
                .s(b"\n")
                .emit();
        }

        /// Test only: the WM, another process than Files, moves
        /// `/neofs/stale` to `/neofs/moved` (F1a's item 6, the folder Files
        /// is in renamed away from it).
        #[cfg(feature = "files-stale-test")]
        pub fn rename_stale() {
            // The first time Files leaves the front, its folder moves away
            // (`stale` to `moved`); the second time, the folder it then has
            // open (`moved`) moves away too (to `gone`) and a different
            // folder is made at its path, holding `other.txt` (relay 462
            // P1). Never again after that.
            static LEAVES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
            let leave = LEAVES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            if leave > 1 {
                return;
            }
            // A scope: only a scope's handle carries the WRITE F0 checks.
            let dir = match libneo::sys_open(
                libneo::atrium_launch::FILES_ROOT,
                libneo::OPEN_SCOPE_DIR,
                libneo::FileRights::LOOKUP.union(libneo::FileRights::WRITE),
            ) {
                Ok(dir) => dir,
                Err(errno) => {
                    super::super::Line::new()
                        .s(b"DESKTOP files stale open errno=")
                        .i(errno)
                        .s(b"\n")
                        .emit();
                    return;
                }
            };
            if leave == 0 {
                let ret = libneo::sys_rename_at(dir, b"stale", dir, b"moved");
                let _ = libneo::sys_close(dir);
                super::super::Line::new()
                    .s(b"DESKTOP files stale rename ret=")
                    .i(ret)
                    .s(b"\n")
                    .emit();
                return;
            }
            let ret = libneo::sys_rename_at(dir, b"moved", dir, b"gone");
            let made = libneo::sys_mkdir_at(dir, b"moved");
            let _ = libneo::sys_close(dir);
            let created = match libneo::sys_open(
                "/neofs/Documents/moved/other.txt",
                libneo::OPEN_CREATE_REGULAR,
                libneo::FileRights::READ.union(libneo::FileRights::WRITE),
            ) {
                Ok(h) => {
                    let _ = libneo::sys_close(h);
                    0
                }
                Err(errno) => errno,
            };
            super::super::Line::new()
                .s(b"DESKTOP files stale replace rename=")
                .i(ret)
                .s(b" mkdir=")
                .i(made)
                .s(b" create=")
                .i(created)
                .s(b"\n")
                .emit();
        }
    }
}

/// DS-1b: the session broker. The WM mints each client a LaunchCap (a
/// channel endpoint + an allowlist); `OP_LAUNCH` carries a token that the
/// client must also send on that endpoint (rendezvous IPC: the broker
/// receives it on its own end). ADVISORY: `sys_spawn` is still ungated in
/// the kernel (OT-66), which the boot test pins.
#[cfg(feature = "desktop-home")]
mod launch {
    #[cfg(not(feature = "arthur-contained"))]
    use super::grant_surface;
    #[cfg(feature = "desktop-lens")]
    use super::lens;
    use super::{Scene, log};
    #[cfg(feature = "desktop-lens")]
    use libneo::atrium_launch::MODULE_LENS;
    use libneo::atrium_launch::{LaunchBroker, MODULE_PROBE, STATUS_SPAWN_FAILED, allow};
    use libneo::atrium_protocol::{Identity, LaunchRequest};
    use libneo::{Handle, sys_chan_create, sys_spawn, sys_wait};

    /// How long the broker waits for a client's proof before refusing it
    /// (status 7, as for no proof). Janus DS-1b: with the pointer (DI-1a's
    /// SAK and `SYS_TRY_RECV`) the wait is polled, so the WM keeps serving
    /// the SAK and the pointer meanwhile.
    #[cfg(feature = "desktop-pointer")]
    pub const PROOF_DEADLINE_NS: u64 = 3_000_000_000;

    /// Mint the client's LaunchCap and grant the client end over the
    /// session channel. Returns the broker's end and the WM's copy of the
    /// client end.
    pub fn mint(
        broker: &mut LaunchBroker,
        session: Handle,
        surface_cap: u64,
        #[cfg(feature = "arthur-contained")] scene: &mut Scene,
    ) -> Result<(Handle, Handle), i32> {
        let (broker_end, client_end) = sys_chan_create().map_err(|_| 80)?;
        // DS-1c widens the allowlist to the Lens.
        #[cfg(feature = "desktop-lens")]
        let allowed = allow(MODULE_PROBE) | allow(MODULE_LENS);
        #[cfg(not(feature = "desktop-lens"))]
        let allowed = allow(MODULE_PROBE);
        // OT-88 A1a: and to the probe app.
        #[cfg(feature = "atrium-apps")]
        let allowed = allowed | allow(libneo::atrium_launch::MODULE_PROBE_APP);
        // OT-61 L5: and to the browser.
        #[cfg(feature = "atrium-apps-browser")]
        let allowed = allowed | allow(libneo::atrium_launch::MODULE_BROWSER);
        // L1a.3: and to the terminal (off, its id is never allowed: §7).
        #[cfg(feature = "atrium-terminal")]
        let allowed = allowed | allow(libneo::atrium_launch::MODULE_TERMINAL);
        // OT-67 E2: and to the editor (off, its id is never allowed).
        #[cfg(feature = "atrium-editor")]
        let allowed = allowed | allow(libneo::atrium_launch::MODULE_EDITOR);
        // OT-88 F1b: and to Files (Home's `files` intent, through Arthur).
        #[cfg(feature = "atrium-files")]
        let allowed = allowed | allow(libneo::atrium_launch::MODULE_FILES);
        if !broker.mint(surface_cap, allowed) {
            return Err(81);
        }
        // OT-133 (Jarvis F1, Depak 1): served and bounded in image A; his
        // failing it is his (82, contained), and the slot just minted is
        // given back with both ends.
        #[cfg(not(feature = "arthur-contained"))]
        let granted = grant_surface(session, client_end);
        #[cfg(feature = "arthur-contained")]
        let granted = super::Link::served(super::ARTHUR_STEP_NS).grant_over(
            Some(scene),
            session,
            client_end,
            libneo::FULL_CHANNEL_RIGHTS,
        );
        if !granted {
            #[cfg(feature = "arthur-contained")]
            {
                broker.revoke(surface_cap);
                let _ = libneo::sys_channel_close(broker_end);
                let _ = libneo::sys_channel_close(client_end);
                if let Some(code) = super::take_wm_fault() {
                    return Err(code);
                }
            }
            return Err(82);
        }
        // The WM keeps its copy of the client end until the session ends:
        // closing a channel handle closes that endpoint side for every
        // holder (`close_peer`), so closing it here would cut Arthur's cap.
        #[cfg(feature = "desktop-lens")]
        log(b"DESKTOP launchcap minted client=arthur allow=probe,lens advisory=true\n");
        #[cfg(not(feature = "desktop-lens"))]
        log(b"DESKTOP launchcap minted client=arthur allow=probe advisory=true\n");
        Ok((broker_end, client_end))
    }

    /// Judge one `OP_LAUNCH`: receive the client's proof on the broker's
    /// own end of its LaunchCap, then check binding, token and allowlist.
    /// Returns the reply status. With the pointer the proof is polled, never
    /// awaited: `idle` runs between polls (the WM's SAK / pointer service;
    /// its error is fatal, as in the main loop), and a proof not presented
    /// within `PROOF_DEADLINE_NS` counts as none. Without it (no SAK, no
    /// `SYS_TRY_RECV`) the WM already blocks on the client's surface channel
    /// — the recorded DS-1a focus trap — and the proof is awaited the same
    /// way.
    #[cfg_attr(
        all(feature = "desktop-lens", feature = "atrium-apps"),
        allow(clippy::too_many_arguments)
    )]
    pub fn serve(
        broker: &mut LaunchBroker,
        broker_end: &mut Option<Handle>,
        request: LaunchRequest,
        identity: Identity,
        scene: &mut Scene,
        #[cfg(feature = "desktop-lens")] lens: &mut lens::Slot,
        idle: &mut dyn FnMut(&mut Scene) -> Result<(), i32>,
        #[cfg(feature = "atrium-apps")] (apps, arthur_activator, arthur_pixels): (
            &mut super::apps::Apps,
            Handle,
            &super::SharedPixels,
        ),
    ) -> Result<u32, i32> {
        let presented = match broker_end.as_ref() {
            Some(&end) => match recv_proof(end, request.module_id, scene, idle)? {
                Proof::Presented(proof) => Some(proof),
                Proof::Absent => None,
                // A proof that missed the deadline costs the client its
                // LaunchCap for this session: the broker's end is closed, so a
                // late send on it fails (EPIPE) instead of blocking the client
                // short of receiving this refusal, which would leave the WM
                // parked in the reply's rendezvous (AAG, Janus DS-1b).
                Proof::Late => {
                    let _ = libneo::sys_channel_close(end);
                    *broker_end = None;
                    broker.revoke(identity.surface_cap_provenance);
                    log_launch(b"revoked", request.module_id, 0);
                    None
                }
            },
            None => None,
        };
        let judged = broker.judge(request, identity.surface_cap_provenance, presented);
        // OT-88 A1a: the probe app is a client of its own, connected into its
        // slot of the table and brought to the front before Arthur's reply.
        #[cfg(feature = "atrium-apps")]
        if judged.is_ok() && super::apps::is_app(request.module_id) {
            return super::apps::open(
                scene,
                apps,
                request.module_id,
                arthur_activator,
                arthur_pixels,
            );
        }
        // DS-1c: the Lens is served here, inside Arthur's request (Arthur
        // is blocked on the reply): one Lens per session, and (Chad DS-1c
        // F1) at most `MAX_LENS_ATTEMPTS` blooms tried, a failed one spending
        // its attempt.
        #[cfg(feature = "desktop-lens")]
        if judged.is_ok() && request.module_id == MODULE_LENS {
            use libneo::atrium_launch::{LensAttempt, STATUS_ATTEMPTS_SPENT};
            let attempt = match lens.attempts.begin() {
                LensAttempt::Bloom(n) => n,
                LensAttempt::AlreadyShown => {
                    log_launch(b"spawn-failed", request.module_id, 1);
                    return Ok(STATUS_SPAWN_FAILED);
                }
                LensAttempt::Spent => {
                    log_launch(
                        b"attempts-spent",
                        request.module_id,
                        u64::from(lens.attempts.used()),
                    );
                    return Ok(STATUS_ATTEMPTS_SPENT);
                }
            };
            #[cfg(feature = "desktop-resize")]
            scene.slide_for_lens()?;
            return Ok(match lens::bloom(scene, attempt) {
                Ok(session) => {
                    #[cfg(feature = "desktop-resize")]
                    scene.refit_pending_for_dock();
                    lens.session = Some(session);
                    lens.attempts.shown();
                    // OT-127 I0: the turn opened the Lens: its Workfield.
                    #[cfg(feature = "desktop-workfield")]
                    super::workfield::opened(scene, b"opened Lens")?;
                    #[cfg(feature = "desktop-workfield-death-test")]
                    lens::kill_for_test(lens);
                    log_launch(b"granted", request.module_id, 0);
                    0
                }
                Err(code) => {
                    log_launch(b"spawn-failed", request.module_id, code as u64);
                    STATUS_SPAWN_FAILED
                }
            });
        }
        Ok(match judged {
            Ok(name) => match sys_spawn(name, &[]) {
                Ok((_pid, process)) => {
                    // The probe ends at once; waiting keeps the boot test
                    // deterministic. (A launched app would not be waited on.)
                    let exit = if request.module_id == MODULE_PROBE {
                        sys_wait(process, 0).unwrap_or(-1)
                    } else {
                        0
                    };
                    log_launch(b"granted", request.module_id, exit as u64);
                    0
                }
                Err(_) => {
                    log_launch(b"spawn-failed", request.module_id, 0);
                    STATUS_SPAWN_FAILED
                }
            },
            Err(refusal) => {
                log_launch(b"refused", request.module_id, refusal.status() as u64);
                refusal.status()
            }
        })
    }

    enum Proof {
        Presented(u64),
        /// The client closed its cap (or sent something else).
        Absent,
        /// Nothing within the deadline.
        Late,
    }

    /// Poll the broker's end for the 8-byte proof until it arrives, the
    /// client closes its cap (`EPIPE`: no proof), or the deadline passes.
    #[cfg(feature = "desktop-pointer")]
    fn recv_proof(
        broker_end: Handle,
        module: u32,
        scene: &mut Scene,
        idle: &mut dyn FnMut(&mut Scene) -> Result<(), i32>,
    ) -> Result<Proof, i32> {
        use libneo::{CLOCK_MONOTONIC, EAGAIN, sys_clock_gettime, sys_try_recv};
        let now = || sys_clock_gettime(CLOCK_MONOTONIC).unwrap_or(u64::MAX);
        let deadline = now().saturating_add(PROOF_DEADLINE_NS);
        let mut waited = false;
        loop {
            let mut proof = [0u8; 8];
            match sys_try_recv(broker_end, &mut proof) {
                8 => return Ok(Proof::Presented(u64::from_le_bytes(proof))),
                EAGAIN => {}
                _ => return Ok(Proof::Absent),
            }
            if !waited {
                waited = true;
                // Boot-test witness: the broker is now polling for a proof.
                #[cfg(feature = "desktop-session-boot-test")]
                log_launch(b"awaiting-proof", module, 0);
            }
            if now() >= deadline {
                log_launch(b"proof-timeout", module, PROOF_DEADLINE_NS / 1_000_000);
                return Ok(Proof::Late);
            }
            idle(scene)?;
            // OT-22: park on the broker's end (the proof, or the client
            // closing its cap), the route and the SAK latch, until the
            // deadline. The client runs while this thread is parked.
            #[cfg(feature = "desktop-park")]
            scene.park(
                &[libneo::WaitItem {
                    handle: broker_end.0,
                    kind: libneo::WAIT_KIND_CHANNEL,
                }],
                deadline,
            );
            // Yield, not spin: receiving `OP_LAUNCH` woke the client on this
            // CPU (`wake_thread_on_current_cpu`), and the proof can only come
            // once it runs.
            #[cfg(not(feature = "desktop-park"))]
            libneo::sys_sched_yield();
        }
    }

    /// Without the pointer: await the proof (a closed cap is no proof).
    #[cfg(not(feature = "desktop-pointer"))]
    fn recv_proof(
        broker_end: Handle,
        _module: u32,
        _scene: &mut Scene,
        _idle: &mut dyn FnMut(&mut Scene) -> Result<(), i32>,
    ) -> Result<Proof, i32> {
        let mut proof = [0u8; 8];
        Ok(if libneo::sys_recv(broker_end, &mut proof) == 8 {
            Proof::Presented(u64::from_le_bytes(proof))
        } else {
            Proof::Absent
        })
    }

    fn log_launch(verdict: &[u8], module: u32, value: u64) {
        super::Line::new()
            .s(b"DESKTOP launchcap ")
            .s(verdict)
            .s(b" module=")
            .n(u64::from(module))
            .s(b" value=")
            .n(value)
            .s(b"\n")
            .emit();
    }
}

fn grant_surface(session: Handle, client_endpoint: Handle) -> bool {
    grant_over(session, client_endpoint, FULL_CHANNEL_RIGHTS)
}

/// Lend `handle` with `rights` over `chan`: offer `O`, the peer's ready
/// `R`, the grant, its ack `A` (each step only after the one before).
fn grant_over(chan: Handle, handle: Handle, rights: CapRights) -> bool {
    sys_send(chan, b"O") == 1
        && recv_control(chan, b'R')
        && sys_grant(chan, handle, rights) == 0
        && recv_control(chan, b'A')
}

/// A permission's delivery to Arthur: its reply, the path picked, and the
/// lend of its cap, each step a try bounded by [`permission_lend::STEP_NS`],
/// with the WM's input (the lock first) served between tries (#138 re-check
/// 2, Chad 4/5 and Dexter D2). The one implementation, with or without the
/// client table: a stalled or closed Arthur ends the request, never holds the
/// lock off, and never ends the session.
#[cfg(feature = "arthur-actions")]
mod permission_lend {
    use super::monotonic_ns;
    use libneo::atrium_lend::{DecidedGrantIo, Decision, LendError, LendIo, Step, Try};
    use libneo::{CapRights, EAGAIN, Handle};

    /// Each step's bound: the reply, the path, the whole lend.
    pub const STEP_NS: u64 = 5_000_000_000;

    fn tried(r: i64, done: i64) -> Try {
        match r {
            r if r == done => Try::Done,
            EAGAIN => Try::NotReady,
            _ => Try::Failed,
        }
    }

    /// `bytes` sent as one message, tried until Arthur takes it or
    /// [`STEP_NS`] passes, `between` run between tries. `Ok(false)`: not
    /// taken (stalled or closed).
    pub fn send<E>(
        channel: Handle,
        bytes: &[u8],
        mut between: impl FnMut() -> Result<(), E>,
    ) -> Result<bool, E> {
        let deadline = monotonic_ns().saturating_add(STEP_NS);
        loop {
            match tried(libneo::sys_try_send(channel, bytes), bytes.len() as i64) {
                Try::Done => return Ok(true),
                Try::NotReady if monotonic_ns() < deadline => between()?,
                _ => return Ok(false),
            }
        }
    }

    struct Chan {
        channel: Handle,
        cap: Handle,
        rights: CapRights,
    }

    struct Io {
        chan: Chan,
        decision: Decision,
    }

    // #138 re-check (Chad 3): the lock may engage at any retry since the
    // owner's answer (each one serves it), and its transition revokes this
    // cap; the grant step decides after it (`Decision`).
    impl DecidedGrantIo for Chan {
        fn may(&mut self) -> bool {
            super::permission::may_grant(self.cap)
        }
        fn try_send(&mut self, byte: u8) -> Try {
            tried(libneo::sys_try_send(self.channel, &[byte]), 1)
        }
        fn grant(&mut self) -> Try {
            // `G` is out: Arthur is about to take the grant. Waited for here,
            // bounded, with nothing between that serves the lock.
            let deadline = monotonic_ns().saturating_add(STEP_NS);
            loop {
                match libneo::sys_try_grant(self.channel, self.cap, self.rights) {
                    0 => return Try::Done,
                    EAGAIN if monotonic_ns() < deadline => libneo::sys_sched_yield(),
                    _ => return Try::Failed,
                }
            }
        }
    }

    impl LendIo for Io {
        fn try_offer(&mut self) -> Try {
            tried(libneo::sys_try_send(self.chan.channel, b"O"), 1)
        }
        fn try_control(&mut self, expected: u8) -> Try {
            let mut byte = [0u8; 1];
            match tried(libneo::sys_try_recv(self.chan.channel, &mut byte), 1) {
                Try::Done if byte[0] != expected => Try::Failed,
                other => other,
            }
        }
        fn try_grant(&mut self) -> Try {
            self.decision.try_grant(&mut self.chan)
        }
    }

    /// How a lend ended.
    pub enum Lent {
        Granted,
        /// `N`: the lock engaged meanwhile; nothing granted (logged here).
        Refused,
        /// Arthur didn't take a step in the bound.
        TimedOut(Step),
        /// Arthur's channel failed, or he answered wrong.
        Failed(Step),
    }

    /// The lend of `cap` over `channel` (`O`, `R`, the decision, the grant,
    /// `A`), bounded by [`STEP_NS`] as a whole, `between` run between tries.
    pub fn lend<E>(
        channel: Handle,
        cap: Handle,
        rights: CapRights,
        between: impl FnMut() -> Result<(), E>,
    ) -> Result<Lent, E> {
        let mut io = Io {
            chan: Chan {
                channel,
                cap,
                rights,
            },
            decision: Decision::default(),
        };
        let deadline = monotonic_ns().saturating_add(STEP_NS);
        match libneo::atrium_lend::lend(&mut io, deadline, monotonic_ns, between) {
            Ok(()) => Ok(Lent::Granted),
            Err(LendError::Between(e)) => Err(e),
            Err(LendError::Failed(_)) if io.decision.refused() => {
                super::Line::new()
                    .s(b"PERMISSION lend refused reason=locked\n")
                    .emit();
                Ok(Lent::Refused)
            }
            Err(LendError::TimedOut(step)) => Ok(Lent::TimedOut(step)),
            Err(LendError::Failed(step)) => Ok(Lent::Failed(step)),
        }
    }
}

#[cfg(not(feature = "login"))]
fn recv_control(session: Handle, expected: u8) -> bool {
    let mut byte = [0u8; 1];
    sys_recv(session, &mut byte) == 1 && byte[0] == expected
}

/// OT-66 L2 (AAG F3): polled, so a client that never answers can't keep the
/// lock from locking the input meanwhile (`lock::guard_input`; these waits
/// can't reach the scene, so the lock screen is painted after them). A kernel
/// without `SYS_TRY_RECV` waits as before.
#[cfg(feature = "login")]
fn recv_control(session: Handle, expected: u8) -> bool {
    let mut byte = [0u8; 1];
    loop {
        match libneo::sys_try_recv(session, &mut byte) {
            1 => return byte[0] == expected,
            libneo::EAGAIN => {
                lock::guard_input();
                core::hint::spin_loop();
            }
            libneo::ENOSYS => return sys_recv(session, &mut byte) == 1 && byte[0] == expected,
            _ => return false,
        }
    }
}

/// One pass of the WM's own service while it waits on a client with no
/// focus of its own: the lock (OT-66 L2, AAG F3: a client slow to answer
/// can't keep the lock from engaging) and the pointer.
#[cfg(feature = "desktop-pointer")]
fn serve_wait(scene: &mut Scene) -> Result<(), i32> {
    #[cfg(feature = "login")]
    lock::service(scene)?;
    // OT-127 I4b (§3.4): the waits on a client step the spring too.
    #[cfg(feature = "desktop-lens-spring")]
    scene.lens_spring_tick()?;
    #[cfg(not(feature = "desktop-intro"))]
    scene.pointer_idle();
    #[cfg(feature = "desktop-intro")]
    intro::pointer_tick(scene)?;
    // OT-87 R4.4b: a press on the Install chip is not taken here (no focus).
    #[cfg(all(feature = "installer", feature = "desktop-intro"))]
    {
        scene.intro.install_press = false;
    }
    Ok(())
}

/// `recv_control` that never parks: Home's pointer ticks while the peer is
/// slow to answer (a child still starting up). Without the pointer it is
/// `recv_control`.
fn poll_control(session: Handle, expected: u8, scene: &mut Scene) -> Result<bool, i32> {
    #[cfg(not(feature = "desktop-pointer"))]
    {
        let _ = scene;
        Ok(recv_control(session, expected))
    }
    #[cfg(feature = "desktop-pointer")]
    loop {
        let mut byte = [0u8; 1];
        match libneo::sys_try_recv(session, &mut byte) {
            1 => return Ok(byte[0] == expected),
            libneo::EAGAIN => {
                serve_wait(scene)?;
                core::hint::spin_loop();
            }
            _ => return Ok(false),
        }
    }
}

fn log(message: &[u8]) {
    let _ = sys_write(1, message.as_ptr(), message.len());
}

/// One log line from byte fragments and decimal numbers.
struct Line {
    buf: [u8; 256],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 256],
            len: 0,
        }
    }

    fn s(mut self, text: &[u8]) -> Self {
        let n = text.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&text[..n]);
        self.len += n;
        self
    }

    fn n(mut self, value: u64) -> Self {
        if self.buf.len() - self.len >= 20 {
            self.len += write_dec(&mut self.buf[self.len..], value as usize);
        }
        self
    }

    /// A signed decimal (`-` then the magnitude).
    fn i(self, value: i64) -> Self {
        let line = if value < 0 { self.s(b"-") } else { self };
        line.n(value.unsigned_abs())
    }

    fn emit(self) {
        log(&self.buf[..self.len]);
    }
}

/// Desktop S3: choosing the material and building the glass chrome.
#[cfg(feature = "desktop-glass")]
mod glass {
    use super::{CLIENT_H, CLIENT_W, Line};
    use libneo::{FileRights, OPEN_ROOT_TEMPORARY, sys_close, sys_open};
    use neo_atrium::{BaseScene, Mode};

    /// The persistent accessibility preference: present ⇒ Reduce
    /// Transparency at every boot. A sticky user choice, deliberately distinct
    /// from any automatic (GPU/perf) degrade (ADR-024 Amendment 2026-07-19 §3).
    pub const RT_PREFERENCE: &str = "/neofs/atrium-reduce-transparency";

    pub(super) fn material() -> (Mode, &'static [u8]) {
        if cfg!(feature = "reduce-transparency") {
            return (Mode::ReduceTransparency, b"build-feature");
        }
        #[cfg(feature = "atrium-settings-store")]
        return if super::settings::current().reduce_transparency {
            (Mode::ReduceTransparency, b"settings")
        } else {
            (Mode::Glass, b"settings")
        };
        #[cfg_attr(feature = "atrium-settings-store", allow(unreachable_code))]
        match sys_open(RT_PREFERENCE, OPEN_ROOT_TEMPORARY, FileRights::READ) {
            Ok(handle) => {
                let _ = sys_close(handle);
                (Mode::ReduceTransparency, b"user-preference")
            }
            Err(_) => (Mode::Glass, b"default"),
        }
    }

    pub fn build(width: usize, height: usize) -> Option<BaseScene> {
        let (mode, cause) = material();
        let name: &[u8] = match mode {
            Mode::Glass => b"glass",
            Mode::ReduceTransparency => b"reduce-transparency",
        };
        Line::new()
            .s(b"DESKTOP material=")
            .s(name)
            .s(b" cause=")
            .s(cause)
            .s(b"\n")
            .emit();
        #[cfg(feature = "desktop-lens")]
        return BaseScene::with_lens(width, height, CLIENT_W, CLIENT_H, mode);
        #[cfg(all(feature = "desktop-home", not(feature = "desktop-lens")))]
        return BaseScene::with_home(width, height, CLIENT_W, CLIENT_H, mode);
        #[cfg(not(feature = "desktop-home"))]
        BaseScene::new(width, height, CLIENT_W, CLIENT_H, mode)
    }

    /// DI-1b: `DESKTOP pointer move from=X,Y to=X,Y client_at=X,Y
    /// blur_regions_total=N residue_pixels=R` (DL-1, a docked Lens:
    /// ` lens_at=X,Y lens_mismatch=M`). Boot-test only (production does not
    /// log where windows go). The residue witness: every base pixel of the
    /// vacated and the new focus-light rects (and docked, Lens halos; the new
    /// label boxes aside) equals the window view recomputed from the scene
    /// definition.
    #[cfg(feature = "desktop-pointer")]
    pub fn log_move(scene: &super::Scene, from: (usize, usize), old: [super::Rect; 2]) {
        #[cfg(feature = "desktop-session-boot-test")]
        {
            let l = &scene.chrome.layout;
            let line = super::Line::new()
                .s(b"DESKTOP pointer move from=")
                .n(from.0 as u64)
                .s(b",")
                .n(from.1 as u64)
                .s(b" to=")
                .n(l.frame.x as u64)
                .s(b",")
                .n(l.frame.y as u64)
                .s(b" client_at=")
                .n(l.client.x as u64)
                .s(b",")
                .n(l.client.y as u64)
                .s(b" blur_regions_total=")
                .n(u64::from(neo_atrium::blur::blur_calls()))
                .s(b" residue_pixels=")
                .n(reframe_residue(scene, old) as u64);
            docked_suffix(scene, line).s(b"\n").emit();
        }
        #[cfg(not(feature = "desktop-session-boot-test"))]
        let _ = (scene, from, old);
    }

    /// DI-1b / DL-1 boot-test witness: base pixels, where the frame (and a
    /// docked Lens's halo) was and is, that differ from the window view
    /// recomputed from the scene (the label boxes, drawn over it, aside).
    #[cfg(all(feature = "desktop-pointer", feature = "desktop-session-boot-test"))]
    pub fn reframe_residue(scene: &super::Scene, old: [super::Rect; 2]) -> usize {
        let l = &scene.chrome.layout;
        let view = neo_atrium::View::Window {
            focused: scene.focused,
        };
        let mut labels = [neo_atrium::Rect::default(); 4];
        labels[..3].copy_from_slice(&l.label_boxes());
        if let Some(lens) = l.lens.filter(|_| l.lens_docked) {
            labels[3] = lens.title_label;
        }
        let stride = l.screen.w;
        let base = scene.base.slice();
        let mut residue = 0usize;
        for r in old.into_iter().chain(scene.reach()) {
            for y in r.y..r.y + r.h {
                for x in r.x..r.x + r.w {
                    if labels.iter().any(|b| b.contains(x, y)) {
                        continue;
                    }
                    let want = neo_atrium::wide::dither(scene.chrome.view_pixel(x, y, view), x, y);
                    residue += usize::from(base[y * stride + x] != want);
                }
            }
        }
        residue
    }

    /// DL-1 boot-test witness: ` lens_at=X,Y lens_mismatch=M` with the Lens
    /// docked — where its frame went and how many presented pixels of its
    /// client differ from the WM's copy of its picture (sprite aside).
    #[cfg(all(feature = "desktop-pointer", feature = "desktop-session-boot-test"))]
    pub fn docked_suffix(scene: &super::Scene, line: super::Line) -> super::Line {
        #[cfg(feature = "desktop-lens")]
        if let (Some(lens), true, Some(copy)) = (
            scene.chrome.layout.lens,
            scene.chrome.layout.lens_docked,
            scene.lens.as_ref(),
        ) {
            let c = lens.client;
            let stride = scene.geo.screen.w;
            let sprite = scene
                .sprite_at
                .map(|at| super::pointer::sprite_rect(at, scene.sprite_shape, scene.geo.screen))
                .unwrap_or_default();
            let (out, picture) = (scene.out.slice(), copy.copy.slice());
            let mut mismatch = 0usize;
            for y in 0..c.h {
                for x in 0..c.w {
                    if sprite.contains(c.x + x, c.y + y) {
                        continue;
                    }
                    let shown = out[(c.y + y) * stride + c.x + x] & 0x00FF_FFFF;
                    mismatch += usize::from(shown != picture[y * c.w + x] & 0x00FF_FFFF);
                }
            }
            return line
                .s(b" lens_at=")
                .n(lens.frame.x as u64)
                .s(b",")
                .n(lens.frame.y as u64)
                .s(b" lens_mismatch=")
                .n(mismatch as u64);
        }
        #[cfg(not(feature = "desktop-lens"))]
        let _ = scene;
        line
    }

    pub fn log_scene(scene: &BaseScene, build_cycles: u64, first_frame_cycles: u64) {
        let l = &scene.layout;
        Line::new()
            .s(b"DESKTOP scene full_screen=")
            .n(l.screen.w as u64)
            .s(b"x")
            .n(l.screen.h as u64)
            .s(b" s3=atrium client_at=")
            .n(l.client.x as u64)
            .s(b",")
            .n(l.client.y as u64)
            .s(b" blur_regions=")
            .n(neo_atrium::blur::blur_calls() as u64)
            .s(b" owner=wm stale_pixels=0\n")
            .emit();
        Line::new()
            .s(b"DESKTOP perf build_cycles=")
            .n(build_cycles)
            .s(b" full_frame_cycles=")
            .n(first_frame_cycles)
            .s(b" (1 full-screen compose+present)\n")
            .emit();
    }
}

/// DI-1b resize: the WM side of the configure mailbox
/// (`libneo::atrium_configure`). IPC is a synchronous rendezvous, so the WM
/// never sends a configure (it would park until the client received, and
/// deadlock against a client parked in its own commit): it publishes one,
/// and the client acks with an `OP_CONFIGURE` request.
#[cfg(feature = "desktop-resize")]
mod resize {
    use super::{Plane, Rect, Scene, log};
    use core::sync::atomic::AtomicU32;
    use libneo::atrium_configure::{MAILBOX_WORDS, Published, publish, words};
    use libneo::{ATRIUM_MAP_READ, ATRIUM_QUERY, CapRights, Handle, meta_rights};

    /// What the WM has published and waits on.
    #[derive(Clone, Copy)]
    pub struct Pending {
        pub serial: u32,
        pub x: usize,
        pub y: usize,
        pub w: usize,
        pub h: usize,
    }

    pub struct Configure {
        words: &'static [AtomicU32; MAILBOX_WORDS],
        next: u32,
        pub pending: Option<Pending>,
    }

    impl Configure {
        /// Publish the client size `w` x `h` (the frame's new origin `(x, y)`
        /// stays the WM's: it is never published).
        pub fn publish(&mut self, x: usize, y: usize, w: usize, h: usize) {
            let serial = self.next;
            // #53 nit: wraps to 1 past SERIAL_MAX (never 0, never pinned).
            self.next = libneo::atrium_configure::next_serial(self.next);
            publish(
                self.words,
                Published {
                    serial,
                    width: w as u32,
                    height: h as u32,
                },
            );
            self.pending = Some(Pending { serial, x, y, w, h });
        }
    }

    /// Create this session's mailbox and grant it to the client read-only
    /// over the session channel (offer / ready / grant / ack). Returns it and
    /// its handle (closed with the session).
    ///
    /// OT-133 (`arthur-contained`): the exchange is served and bounded, with
    /// `scene`'s lock served between tries; Arthur failing it is code 94,
    /// his failure (contained).
    pub fn mint(
        session: Handle,
        #[cfg(feature = "arthur-contained")] scene: &mut Scene,
    ) -> Result<(Configure, Handle), i32> {
        // A 4x1 XRGB8888 buffer is exactly the 16-byte mailbox layout.
        let (handle, plane) = Plane::create(4, 1).map_err(|_| 93)?;
        let read_only = CapRights::new(meta_rights::USE, ATRIUM_MAP_READ | ATRIUM_QUERY);
        #[cfg(not(feature = "arthur-contained"))]
        let granted = super::grant_over(session, handle, read_only);
        #[cfg(feature = "arthur-contained")]
        let granted = super::Link::served(super::ARTHUR_STEP_NS).grant_over(
            Some(scene),
            session,
            handle,
            read_only,
        );
        if !granted {
            // OT-133 (Jarvis F4): the buffer isn't kept; its handle goes.
            #[cfg(feature = "arthur-contained")]
            {
                let _ = libneo::sys_channel_close(handle);
                if let Some(code) = super::take_wm_fault() {
                    return Err(code);
                }
            }
            return Err(94);
        }
        // SAFETY: the WM's RW mapping of its own 16-byte buffer, page
        // aligned and never unmapped (one page per session: no unmap yet);
        // the client reads it, every access is atomic.
        let words = unsafe { words(plane.pixels as *const u8) };
        log(b"DESKTOP configure mailbox granted client=arthur rights=read-only\n");
        Ok((
            Configure {
                words,
                next: 1,
                pending: None,
            },
            handle,
        ))
    }

    pub fn log_request(edges: u8, w: usize, h: usize, serial: u32) {
        let mut line = super::Line::new().s(b"DESKTOP pointer resize request edges=");
        for (bit, name) in [(1u8, b'L'), (2, b'R'), (4, b'T'), (8, b'B')] {
            if edges & bit != 0 {
                line = line.s(&[name]);
            }
        }
        line.s(b" size=")
            .n(w as u64)
            .s(b"x")
            .n(h as u64)
            .s(b" serial=")
            .n(u64::from(serial))
            .s(b" published=mailbox\n")
            .emit();
    }

    /// DL-1 fix-forward: `DESKTOP pointer resize refit from=WxH to=WxH
    /// serial=N docked=lens`: a pending size the docked group cannot hold,
    /// re-published at the docked maximum.
    pub fn log_refit(from: (usize, usize), to: (usize, usize), serial: u32) {
        super::Line::new()
            .s(b"DESKTOP pointer resize refit from=")
            .n(from.0 as u64)
            .s(b"x")
            .n(from.1 as u64)
            .s(b" to=")
            .n(to.0 as u64)
            .s(b"x")
            .n(to.1 as u64)
            .s(b" serial=")
            .n(u64::from(serial))
            .s(b" docked=lens\n")
            .emit();
    }

    /// `DESKTOP pointer resize from=WxH to=WxH frame_at=X,Y serial=N
    /// blur_regions_total=B residue_pixels=R client_mismatch=M
    /// footer_rule=yes|no` (boot test): the base equals the scene's own
    /// pixels where the frame was and is (R), the presented client rect is
    /// exactly the client's new picture (M, sprite excluded), and that
    /// picture is laid out at the new size (its footer rule, an independent
    /// layout rule: row h - 36, from x = 64 to w - 24, `structure-inactive`).
    pub fn log_applied(
        scene: &Scene,
        from: (usize, usize),
        serial: u32,
        old: [Rect; 2],
        client: &super::SharedPixels,
    ) {
        #[cfg(feature = "desktop-session-boot-test")]
        {
            const STRUCTURE_INACTIVE: u32 = 0x001E_3558;
            let l = &scene.chrome.layout;
            let residue = super::glass::reframe_residue(scene, old);
            let stride = l.screen.w;
            let c = scene.geo.client;
            let sprite = scene
                .sprite_at
                .map(|at| super::pointer::sprite_rect(at, scene.sprite_shape, scene.geo.screen))
                .unwrap_or_default();
            // Against the client's own buffer, read now (it is parked for the
            // reply, so it holds the acked picture), never the WM's copy: a WM
            // that skipped the copy would show the old picture and still match
            // its copy.
            let out = scene.out.slice();
            let mut mismatch = 0usize;
            let mut footer = true;
            let rule = c.h - 36;
            for y in 0..c.h {
                for x in 0..c.w {
                    let (sx, sy) = (c.x + x, c.y + y);
                    if sprite.contains(sx, sy) {
                        continue;
                    }
                    let shown = out[sy * stride + sx] & 0x00FF_FFFF;
                    let live = client.load(x, y).map(|p| p & 0x00FF_FFFF);
                    mismatch += usize::from(live != Some(shown));
                    if y == rule && (64..c.w - 24).contains(&x) && shown != STRUCTURE_INACTIVE {
                        footer = false;
                    }
                }
            }
            let line = super::Line::new()
                .s(b"DESKTOP pointer resize from=")
                .n(from.0 as u64)
                .s(b"x")
                .n(from.1 as u64)
                .s(b" to=")
                .n(c.w as u64)
                .s(b"x")
                .n(c.h as u64)
                .s(b" frame_at=")
                .n(l.frame.x as u64)
                .s(b",")
                .n(l.frame.y as u64)
                .s(b" serial=")
                .n(u64::from(serial))
                .s(b" blur_regions_total=")
                .n(u64::from(neo_atrium::blur::blur_calls()))
                .s(b" residue_pixels=")
                .n(residue as u64)
                .s(b" client_mismatch=")
                .n(mismatch as u64)
                .s(if footer {
                    b" footer_rule=yes"
                } else {
                    b" footer_rule=no"
                });
            super::glass::docked_suffix(scene, line).s(b"\n").emit();
        }
        #[cfg(not(feature = "desktop-session-boot-test"))]
        let _ = (scene, from, serial, old, client);
    }
}

/// Desktop S3: cycle counts for the frame budget, and the re-blur witness.
#[cfg(feature = "desktop-glass")]
mod perf {
    use super::Line;

    pub fn now() -> u64 {
        // SAFETY: RDTSC is unprivileged (CR4.TSD is clear) and has no side
        // effects; it is only used for reporting.
        unsafe { core::arch::x86_64::_rdtsc() }
    }

    /// Damage frames (Arthur commits — typing) since the scene was built.
    pub struct FrameStats {
        count: u64,
        min: u64,
        max: u64,
        total: u64,
        blurs_at_start: u32,
        moves_at_start: u32,
    }

    impl Default for FrameStats {
        fn default() -> Self {
            Self {
                count: 0,
                min: u64::MAX,
                max: 0,
                total: 0,
                blurs_at_start: neo_atrium::blur::blur_calls(),
                moves_at_start: super::move_blurs(),
            }
        }
    }

    impl FrameStats {
        pub fn record(&mut self, cycles: u64) {
            self.count += 1;
            self.min = self.min.min(cycles);
            self.max = self.max.max(cycles);
            self.total += cycles;
            // A resident session never ends; report once it has some history.
            if self.count == 32 {
                self.log();
            }
        }

        pub fn log(&self) {
            // DI-1b: a completed window move re-blurs the frame exactly once;
            // those are counted apart, and anything else is a re-blur.
            let moves = super::move_blurs() - self.moves_at_start;
            let reblurs = neo_atrium::blur::blur_calls() - self.blurs_at_start - moves;
            Line::new()
                .s(b"DESKTOP perf damage_frames=")
                .n(self.count)
                .s(b" damage_frame_cycles_min=")
                .n(if self.count == 0 { 0 } else { self.min })
                .s(b" max=")
                .n(self.max)
                .s(b" mean=")
                .n(self.total.checked_div(self.count).unwrap_or(0))
                .s(b" reblurs_during_typing=")
                .n(reblurs as u64)
                .s(b" move_blurs=")
                .n(moves as u64)
                .s(b"\n")
                .emit();
        }
    }
}

/// F7 (drag smoothness) measurement, boot tests only: per title-band drag,
/// how many drag frames the WM presented, how long each took (the outline's
/// recompose and present, from the pointer report's poll), how many pixels
/// each recomposed, and how long the release's move took. One line per
/// completed drag, at its release.
#[cfg(all(feature = "desktop-pointer", feature = "desktop-session-boot-test"))]
mod drag_perf {
    use super::{Line, Rect};
    use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

    static FRAMES: AtomicU64 = AtomicU64::new(0);
    static TOTAL_NS: AtomicU64 = AtomicU64::new(0);
    static MAX_NS: AtomicU64 = AtomicU64::new(0);
    static PIXELS: AtomicU64 = AtomicU64::new(0);

    pub fn now() -> u64 {
        libneo::sys_clock_gettime(libneo::CLOCK_MONOTONIC).unwrap_or(0)
    }

    static OUTSIDE: AtomicU64 = AtomicU64::new(0);

    /// One drag frame, from `started` to `ended`, recomposed and presented
    /// `pixels`, `outside` of them where nothing changed (see [`outside`]).
    pub fn frame(started: u64, ended: u64, pixels: u64, outside: u64) {
        let ns = ended.saturating_sub(started);
        FRAMES.fetch_add(1, Relaxed);
        TOTAL_NS.fetch_add(ns, Relaxed);
        MAX_NS.fetch_max(ns, Relaxed);
        PIXELS.fetch_add(pixels, Relaxed);
        OUTSIDE.fetch_add(outside, Relaxed);
    }

    /// PR #58 re-check: the pixels of the `presented` rects outside every
    /// `needed` rect (a drag frame needs the sprite's rect and the old and the
    /// new outline's edges: nothing else on screen changes while the button
    /// is held), a rect presented twice counting twice.
    pub fn outside(presented: &[Rect], needed: &[Rect]) -> u64 {
        presented.iter().map(|r| r.uncovered_px(needed)).sum()
    }

    /// Row bands of [`witness`]'s digest (each `h / BANDS` rows, the last
    /// to the bottom), so a mismatch says where it is.
    #[cfg(feature = "drag-cross-witness")]
    const BANDS: usize = 8;

    /// PR #58 re-check, the capture oracle's other half: once the release's
    /// move is presented, recompose the whole screen from the scene (no
    /// damage tracking involved) and log its digest, `DESKTOP drag cross
    /// witness w=W h=H bands=8 fnv=H0,H1,..`: per band of rows, FNV-1a over
    /// each pixel's `0x00RRGGBB` as four little-endian bytes (the oracles'
    /// `masked_fnv`, nothing masked). The harness captures the screen at this
    /// line and digests the capture the same way: a pixel the drag or the
    /// move left stale on screen differs. Nothing is presented here, and a
    /// pending sprite erase is kept for the next present.
    #[cfg(feature = "drag-cross-witness")]
    pub fn witness(scene: &mut super::Scene) -> Result<(), i32> {
        let screen = scene.geo.screen;
        let pending = core::mem::take(&mut scene.extra_damage);
        let composed = scene.compose(true, screen);
        scene.extra_damage = pending;
        if composed? != screen {
            return Err(180);
        }
        let (w, h) = (screen.w, screen.h);
        let out = scene.out.slice();
        let mut line = Line::new()
            .s(b"DESKTOP drag cross witness w=")
            .n(w as u64)
            .s(b" h=")
            .n(h as u64)
            .s(b" bands=")
            .n(BANDS as u64)
            .s(b" fnv=");
        for band in 0..BANDS {
            let (y0, y1) = (
                band * (h / BANDS),
                if band + 1 == BANDS {
                    h
                } else {
                    (band + 1) * (h / BANDS)
                },
            );
            let mut hash = 0xcbf2_9ce4_8422_2325u64;
            for &px in &out[y0 * w..y1 * w] {
                for b in (px & 0x00FF_FFFF).to_le_bytes() {
                    hash ^= u64::from(b);
                    hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
            let mut hex = [0u8; 17];
            for (i, d) in hex[..16].iter_mut().enumerate() {
                let nibble = (hash >> (60 - 4 * i)) & 0xF;
                *d = b"0123456789abcdef"[nibble as usize];
            }
            hex[16] = if band + 1 == BANDS { b'\n' } else { b',' };
            line = line.s(&hex);
        }
        line.emit();
        Ok(())
    }

    /// The drag ended in a move that started at `started`: log and reset.
    pub fn released(started: u64) {
        let move_ns = now().saturating_sub(started);
        let frames = FRAMES.swap(0, Relaxed);
        let total = TOTAL_NS.swap(0, Relaxed);
        let max = MAX_NS.swap(0, Relaxed);
        let pixels = PIXELS.swap(0, Relaxed);
        let outside = OUTSIDE.swap(0, Relaxed);
        Line::new()
            .s(b"DESKTOP drag perf frames=")
            .n(frames)
            .s(b" frame_us_mean=")
            .n(total.checked_div(frames).unwrap_or(0) / 1000)
            .s(b" frame_us_max=")
            .n(max / 1000)
            .s(b" frame_px_mean=")
            .n(pixels.checked_div(frames).unwrap_or(0))
            .s(b" release_move_us=")
            .n(move_ns / 1000)
            .s(b" outside_px=")
            .n(outside)
            .s(if cfg!(feature = "drag-union-damage-control") {
                b" damage=union\n"
            } else {
                b" damage=edges\n"
            })
            .emit();
    }
}

/// DM-1 motion: every view, Lens and focus-light change of the window
/// manager plays as a short transition over its own damage rects
/// (`neo_atrium::motion`, spec v1.7), ending on the change's ordinary
/// present. Off (feature `desktop-motion` off) = the presents alone.
#[cfg(feature = "desktop-motion")]
mod motion {
    use super::{Line, Rect, Scene};
    use libneo::{
        CLOCK_MONOTONIC, FileRights, OPEN_ROOT_TEMPORARY, sys_clock_gettime, sys_close, sys_open,
    };
    use neo_atrium::motion::{self, FRAME_NS, Kind, Profile};

    /// The persistent accessibility preference: present ⇒ Reduce Motion at
    /// every boot (like Reduce Transparency's).
    pub const RM_PREFERENCE: &str = "/neofs/atrium-reduce-motion";

    /// The most rects one transition carries (the view switch's five, the
    /// focus light's six, seven at Arthur's exit with its client).
    const MAX_RECTS: usize = 8;

    /// The boot test's mid-transition frame (the oracle's `HOLD_MID_*_FRAME`).
    #[cfg(feature = "desktop-motion-boot-test")]
    pub const HOLD_FRAME: u32 = 3;

    pub fn profile() -> Profile {
        let (profile, cause): (Profile, &[u8]) = if cfg!(feature = "reduce-motion") {
            (Profile::Reduced, b"build-feature")
        } else if cfg!(feature = "atrium-settings-store") {
            #[cfg(feature = "atrium-settings-store")]
            let profile = super::settings::profile(super::settings::current().reduce_motion);
            #[cfg(not(feature = "atrium-settings-store"))]
            let profile = Profile::Full;
            (profile, b"settings")
        } else {
            match sys_open(RM_PREFERENCE, OPEN_ROOT_TEMPORARY, FileRights::READ) {
                Ok(handle) => {
                    let _ = sys_close(handle);
                    (Profile::Reduced, b"user-preference")
                }
                Err(_) => (Profile::Full, b"default"),
            }
        };
        Line::new()
            .s(b"DESKTOP motion profile=")
            .s(name(profile))
            .s(b" cause=")
            .s(cause)
            .s(b"\n")
            .emit();
        profile
    }

    pub fn name(profile: Profile) -> &'static [u8] {
        match profile {
            Profile::Full => b"full",
            Profile::Reduced => b"reduced",
            Profile::Off => b"off",
        }
    }

    use super::atrium_rect as na;

    /// The monotonic clock (10 ms resolution); `None` if the kernel has
    /// none, and then nothing is paced (the boot test's witness shows it:
    /// `elapsed_ms` below `paced_ms` fails the scenario, never a hang).
    fn now() -> Option<u64> {
        sys_clock_gettime(CLOCK_MONOTONIC).ok()
    }

    /// The most yields one frame waits (AAG: a clock that stops advancing
    /// must not hang the WM inside a handoff; far more than a 16.7 ms
    /// period takes anywhere it ticks).
    const MAX_YIELDS: u32 = 100_000;

    /// Yield until the monotonic clock reaches `deadline`.
    fn wait_until(deadline: u64) {
        let mut yields = 0;
        while yields < MAX_YIELDS && now().is_some_and(|t| t < deadline) {
            libneo::sys_sched_yield();
            yields += 1;
        }
    }

    /// What one transition did (the boot test's witness line).
    pub struct Run {
        kind: Kind,
        frames: u32,
        rects: [Rect; MAX_RECTS],
        count: usize,
        start: u64,
        presented: u32,
        early: u32,
    }

    impl Scene {
        /// Play frames `1..N` of `kind` over `rects` (frame `N` is the
        /// caller's present). `None`: nothing to animate (one frame).
        pub(super) fn animate(
            &mut self,
            kind: Kind,
            anchor: Rect,
            rects: &[Rect],
            client: bool,
        ) -> Result<Option<Run>, i32> {
            // OT-127 I4b: DM-1's frames reuse the spring's F and T planes,
            // and a view or focus change invalidates them: cut first.
            #[cfg(feature = "desktop-lens-spring")]
            self.spring_cut(if kind == Kind::Focus {
                b"mode"
            } else {
                b"view"
            })?;
            let plan = motion::plan(self.motion_profile, kind);
            let screen = self.geo.screen;
            let mut set = [Rect::default(); MAX_RECTS];
            let mut count = 0;
            for r in rects {
                let r = r.intersect(&screen);
                if r.is_empty() {
                    continue;
                }
                // More rects than a transition carries: no motion at all
                // (the presents alone), never a partial one (AAG).
                if count == MAX_RECTS {
                    return Ok(None);
                }
                set[count] = r;
                count += 1;
            }
            if plan.frames <= 1 || count == 0 {
                return Ok(None);
            }
            // A sprite erase rides on the end frame, not on these — and is
            // kept for it whatever happens to them (AAG).
            #[cfg(feature = "desktop-pointer")]
            let erase = core::mem::take(&mut self.extra_damage);
            let run = self.play(kind, anchor, &set[..count], client, plan);
            #[cfg(feature = "desktop-pointer")]
            {
                self.extra_damage = self.extra_damage.union(&erase);
            }
            run.map(Some)
        }

        /// Frames `1..N` of `plan` over `set` (see [`Self::animate`]).
        fn play(
            &mut self,
            kind: Kind,
            anchor: Rect,
            set: &[Rect],
            client: bool,
            plan: motion::Plan,
        ) -> Result<Run, i32> {
            let count = set.len();
            let stride = self.geo.screen.w;
            // F: what is on screen. T: the change, composed, not presented.
            for &r in set {
                copy_rect(self.motion_from.slice_mut(), self.out.slice(), stride, r);
            }
            for &r in set {
                self.compose(client, r).map_err(|c| 100 + c)?;
                copy_rect(self.motion_to.slice_mut(), self.out.slice(), stride, r);
            }
            let bounds = set.iter().fold(Rect::default(), |b, r| b.union(r));
            let n = plan.frames;
            let start = now().unwrap_or(0);
            // Witnesses: rect presents made, and frames shown before their
            // own deadline (each frame is paced, not only the total).
            let (mut presented, mut early) = (0u32, 0u32);
            for k in 1..n {
                let deadline = start + u64::from(k - 1) * FRAME_NS;
                wait_until(deadline);
                if now().is_none_or(|t| t < deadline) {
                    early += 1;
                }
                let iris = motion::iris(plan.shape, na(anchor), na(bounds), k, n);
                for &r in set {
                    motion::frame(
                        self.out.slice_mut(),
                        self.motion_from.slice(),
                        self.motion_to.slice(),
                        stride,
                        na(r),
                        plan.shape,
                        iris,
                        k,
                        n,
                    );
                    self.commit_present(r).map_err(|c| 100 + c)?;
                    presented += 1;
                }
                #[cfg(feature = "desktop-motion-boot-test")]
                self.hold_point(kind, k, n);
            }
            let last = start + u64::from(n - 1) * FRAME_NS;
            wait_until(last);
            if now().is_none_or(|t| t < last) {
                early += 1;
            }
            let mut rects = [Rect::default(); MAX_RECTS];
            rects[..count].copy_from_slice(set);
            Ok(Run {
                kind,
                frames: n,
                rects,
                count,
                start,
                presented,
                early,
            })
        }

        /// Boot test: hold the first Home ↔ window transition armed by
        /// [`Scene::arm_motion_hold`] at frame [`HOLD_FRAME`] until a key
        /// reaches the WM's own focus (consumed: it is the scenario's
        /// "captured" signal, never Home's input).
        #[cfg(feature = "desktop-motion-boot-test")]
        fn hold_point(&mut self, kind: Kind, k: u32, n: u32) {
            if kind != Kind::View || k != HOLD_FRAME {
                return;
            }
            let Some(events) = self.motion_hold.take() else {
                return;
            };
            Line::new()
                .s(b"DESKTOP motion hold kind=view profile=")
                .s(name(self.motion_profile))
                .s(b" frame=")
                .n(u64::from(k))
                .s(b"/")
                .n(u64::from(n))
                .s(b"\n")
                .emit();
            loop {
                let mut event = [0u8; libneo::INPUT_EVENT_V1_LEN];
                match libneo::sys_input_focus_recv(events, &mut event) {
                    0 if neo_atrium::keys::decode(event).is_some() => break,
                    0 => {}
                    libneo::EAGAIN => core::hint::spin_loop(),
                    _ => break,
                }
            }
        }

        /// Boot test: hold the next Home ↔ window transition (see
        /// [`Self::hold_point`]) on `events`.
        #[cfg(feature = "desktop-motion-boot-test")]
        pub(super) fn arm_motion_hold(&mut self, events: libneo::Handle) {
            self.motion_hold = Some(events);
        }

        /// Boot test: `DESKTOP motion kind=K profile=P frames=N rects=R
        /// presented=Q frame_px=X screen_px=S elapsed_ms=E paced_ms=M early=0
        /// uncovered=0 end_mismatch=0`.
        /// * `presented`: rect presents made (`(N − 1)·R`: no frame skipped);
        /// * `frame_px`: the pixels each frame recomposes and presents (the
        ///   rects; bounded damage, never the screen);
        /// * `paced_ms`: the least the pacing allows, `(N − 1)·P`; `early`:
        ///   frames shown before their own deadline;
        /// * `uncovered`: animated rects not inside one of the end frame's
        ///   presents — a blended frame the end frame would leave on screen;
        /// * `end_mismatch`: end-frame pixels differing from the change
        ///   composed before the first frame (state drift during the frames).
        #[cfg(feature = "desktop-session-boot-test")]
        pub(super) fn log_motion(&self, run: &Run, finals: &[Rect]) {
            let elapsed = now().unwrap_or(0).saturating_sub(run.start);
            let stride = self.geo.screen.w;
            let (out, to) = (self.out.slice(), self.motion_to.slice());
            let mut frame_px = 0u64;
            let mut mismatch = 0u64;
            for r in &run.rects[..run.count] {
                frame_px += (r.w * r.h) as u64;
                for y in r.y..r.y + r.h {
                    let row = y * stride;
                    for i in row + r.x..row + r.x + r.w {
                        if out[i] != to[i] {
                            mismatch += 1;
                        }
                    }
                }
            }
            let screen = self.geo.screen;
            let inside = |r: &Rect, f: &Rect| {
                r.x >= f.x && r.y >= f.y && r.x + r.w <= f.x + f.w && r.y + r.h <= f.y + f.h
            };
            let uncovered = run.rects[..run.count]
                .iter()
                .filter(|r| !finals.iter().any(|f| inside(r, &f.intersect(&screen))))
                .count();
            Line::new()
                .s(b"DESKTOP motion kind=")
                .s(run.kind.name())
                .s(b" profile=")
                .s(name(self.motion_profile))
                .s(b" frames=")
                .n(u64::from(run.frames))
                .s(b" rects=")
                .n(run.count as u64)
                .s(b" presented=")
                .n(u64::from(run.presented))
                .s(b" frame_px=")
                .n(frame_px)
                .s(b" screen_px=")
                .n((screen.w * screen.h) as u64)
                .s(b" elapsed_ms=")
                .n(elapsed / 1_000_000)
                .s(b" paced_ms=")
                .n(u64::from(run.frames - 1) * FRAME_NS / 1_000_000)
                .s(b" early=")
                .n(u64::from(run.early))
                .s(b" uncovered=")
                .n(uncovered as u64)
                .s(b" end_mismatch=")
                .n(mismatch)
                .s(b"\n")
                .emit();
        }
    }

    pub(super) fn copy_rect(dst: &mut [u32], src: &[u32], stride: usize, r: Rect) {
        for y in r.y..r.y + r.h {
            let row = y * stride + r.x;
            dst[row..row + r.w].copy_from_slice(&src[row..row + r.w]);
        }
    }
}

/// OT-66 L1: sign-in, before Home.
#[cfg(feature = "login")]
mod login;

/// F11 S1: the first-boot setup menu, before sign-in.
#[cfg(feature = "setup-menu")]
mod setup;

/// F11 S2: whether the setup menu runs this boot ([`settings::setup_due`]).
#[cfg(feature = "setup-store")]
fn setup_menu_due() -> bool {
    let due = settings::setup_due();
    if !due {
        log(b"DESKTOP setup skipped reason=stored\n");
    }
    due
}

#[cfg(all(feature = "setup-menu", not(feature = "setup-store")))]
fn setup_menu_due() -> bool {
    true
}

/// OT-66 L2: lock and unlock, in a signed-in session.
#[cfg(feature = "login")]
mod lock;

/// The WM's only reads of the kernel's SAK latch (OT-127 I1a; Chad, relay
/// 612): every take notes its bits to every reader of them, the lock (Super+L
/// and the activity bit) and, with `sak-grants`, the grants request, so no
/// take path can swallow a chord the others need. xtask's
/// `neo_init_sak_latch_reads_only_in_sak_latch` fails on a direct read
/// anywhere else in `neo-init`.
mod sak_latch {
    /// Take the latch's bits (and any carried from an unlock) and note them.
    /// Negative: the take's errno, nothing noted.
    pub fn take() -> i64 {
        let taken = libneo::sys_input_sak_take();
        #[cfg(feature = "sak-grants")]
        let taken = super::grants_request::with_carry(taken);
        if taken > 0 {
            note(taken as u8);
        }
        taken
    }

    /// Bits the latch handed over another way (the lock route's register op
    /// on a kernel without the route takes the latch instead).
    pub fn note(bits: u8) {
        #[cfg(feature = "login")]
        super::lock::note_sak(bits);
        // After the lock, so a lock in the same take wins.
        #[cfg(feature = "sak-grants")]
        super::grants_request::note_sak(bits);
        #[cfg(not(any(feature = "login", feature = "sak-grants")))]
        let _ = bits;
    }

    /// Home's last take, as it leaves the front: Super+G is dropped, the
    /// other bits carried to the next [`take`].
    #[cfg(feature = "sak-grants")]
    pub fn drain_leaving_home() {
        let bits = libneo::sys_input_sak_take();
        if bits > 0 {
            super::grants_request::defer_leaving_home(bits as u8);
        }
    }

    /// The unlock's take, while the lock is still up: Super+G is dropped,
    /// the other bits carried to the next [`take`].
    #[cfg(all(feature = "login", feature = "sak-grants"))]
    pub fn drain_at_unlock() {
        let bits = libneo::sys_input_sak_take();
        if bits > 0 {
            super::grants_request::defer_at_unlock(bits as u8);
        }
    }
}

/// OT-127 I1a: Super+G asks for *What Arthur holds*
/// (`docs/THINK-2026-12-04-interface-i1-capabilities.md` §1), the kernel's
/// `sak-grants` chord. The latch is read by every take of the SAK bits,
/// whoever takes them, so a take that drops its action (a wait, Home's
/// drain, the installer) can't drop the request with it; it's served by the
/// session loop at its next turn with nothing owed to Arthur. The lock wins:
/// a request taken while the lock is asked for or up is dropped, never
/// carried past an unlock. Off = today's WM exactly (the kernel's chord bit
/// is then never set, and nothing reads it).
#[cfg(feature = "sak-grants")]
mod grants_request {
    use super::log;
    use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

    static REQUESTED: AtomicBool = AtomicBool::new(false);
    /// The request was held at least one turn for a reply owed to Arthur
    /// (reported with the serve, so a boot test can tell it waited).
    static WAITED: AtomicBool = AtomicBool::new(false);
    /// SAK bits taken at an unlock, other than Super+G, handed to the next
    /// take unchanged.
    static CARRY: AtomicU8 = AtomicU8::new(0);
    /// Home is in front (inside [`HomeFront`]): Super+G is dropped.
    static HOME: AtomicBool = AtomicBool::new(false);

    /// Home is in front while this lives ([`super::home::read_intent`]).
    /// Leaving it, the latch is drained while Home still counts as in front:
    /// a Super+G typed over Home but not yet taken is dropped, the other
    /// bits carried to the next take, which notes them as they were.
    pub struct HomeFront(());

    impl HomeFront {
        pub fn enter() -> Self {
            HOME.store(true, Ordering::Release);
            HomeFront(())
        }
    }

    impl Drop for HomeFront {
        fn drop(&mut self) {
            super::sak_latch::drain_leaving_home();
            HOME.store(false, Ordering::Release);
        }
    }

    /// [`super::sak_latch::drain_leaving_home`]'s bits: Super+G dropped,
    /// the rest carried.
    pub fn defer_leaving_home(bits: u8) {
        if bits & libneo::SAK_GRANTS != 0 {
            log(b"GRANTS request dropped reason=home\n");
        }
        CARRY.fetch_or(bits & !libneo::SAK_GRANTS, Ordering::AcqRel);
    }

    /// The lock is asked for or up.
    fn locking() -> bool {
        #[cfg(feature = "login")]
        {
            super::lock::locking()
        }
        #[cfg(not(feature = "login"))]
        {
            false
        }
    }

    /// From `pointer::take_sak`, after the lock has seen the same bits (so
    /// Super+L and Super+G in one take lock, and drop the request).
    pub fn note_sak(bits: u8) {
        if bits & libneo::SAK_GRANTS == 0 {
            return;
        }
        if locking() {
            log(b"GRANTS request dropped reason=lock\n");
            return;
        }
        // Home in front: nothing the user sees or grants is queued behind
        // Home, so a view never opens on Arthur's next turn for a key typed
        // over another screen.
        if HOME.load(Ordering::Acquire) {
            log(b"GRANTS request dropped reason=home\n");
            return;
        }
        if !REQUESTED.swap(true, Ordering::AcqRel) {
            log(b"GRANTS requested\n");
        }
    }

    /// [`super::sak_latch::drain_at_unlock`]'s bits, taken before the lock
    /// comes down. The lock screen reads no SAK bits, so a Super+G typed at
    /// it is still latched: dropped here, never served after the unlock. The
    /// other bits are carried, unnoted, to the next take, which notes them
    /// as they were.
    #[cfg(feature = "login")]
    pub fn defer_at_unlock(bits: u8) {
        if bits & libneo::SAK_GRANTS != 0 {
            log(b"GRANTS request dropped reason=lock\n");
        }
        CARRY.fetch_or(bits & !libneo::SAK_GRANTS, Ordering::AcqRel);
    }

    /// [`super::sak_latch::take`]'s take with the bits carried from an
    /// unlock.
    pub fn with_carry(taken: i64) -> i64 {
        let carry = CARRY.swap(0, Ordering::AcqRel);
        match (taken, carry) {
            (_, 0) => taken,
            (t, c) if t <= 0 => i64::from(c),
            (t, c) => t | i64::from(c),
        }
    }

    /// Whether a request waits to be served: the session loop's park must
    /// not sleep on it (nothing else wakes the loop once the latch is taken).
    pub fn pending() -> bool {
        REQUESTED.load(Ordering::Acquire)
    }

    /// The session loop hands the screen to Home or ends: a request not yet
    /// served is dropped with it, never served on Arthur's return.
    pub fn drop(why: &[u8]) {
        WAITED.store(false, Ordering::Release);
        if REQUESTED.swap(false, Ordering::AcqRel) {
            super::Line::new()
                .s(b"GRANTS request dropped reason=")
                .s(why)
                .s(b"\n")
                .emit();
        }
    }

    /// Whether SAK bits taken at an unlock wait in [`CARRY`] for the next
    /// take: the kernel's latch is already empty, so the park must not sleep
    /// on them either.
    pub fn carried() -> bool {
        CARRY.load(Ordering::Acquire) != 0
    }

    /// The session loop's turn, called only with nothing owed to Arthur
    /// (the view holds the client, so a request made while a reply is owed
    /// waits for it): whether to open the view now. A request is dropped if
    /// the lock came up meanwhile.
    pub fn take() -> bool {
        if !REQUESTED.load(Ordering::Acquire) {
            return false;
        }
        if locking() {
            REQUESTED.store(false, Ordering::Release);
            log(b"GRANTS request dropped reason=lock\n");
            return false;
        }
        REQUESTED.swap(false, Ordering::AcqRel)
    }

    /// The session loop's turn with a reply owed to Arthur: a pending
    /// request waits, and is marked as having waited.
    pub fn hold_for_owed() {
        if REQUESTED.load(Ordering::Acquire) {
            WAITED.store(true, Ordering::Release);
        }
    }

    /// Report a served request: `waited=1` if it was held for an owed
    /// reply.
    pub fn report_served() {
        log(if WAITED.swap(false, Ordering::AcqRel) {
            b"GRANTS served view=pending waited=1\n"
        } else {
            b"GRANTS served view=pending waited=0\n"
        });
    }
}

/// OT-127 I1a: *What Arthur holds*, opened by Super+G.
#[cfg(feature = "desktop-caps")]
mod grants_view;
/// L1.3a: Arthur's actions behind the WM's permission prompt.
#[cfg(feature = "arthur-actions")]
mod permission;
/// OT-88 S1: the settings store, the WM its only writer.
#[cfg(feature = "atrium-settings-store")]
mod settings;

/// L2.1: the WM's hash-chained action log.
#[cfg(feature = "arthur-action-log")]
mod action_log;
/// OT-67 E2: the file the editor is launched with (the E2b seam).
#[cfg(feature = "atrium-editor")]
mod editor_launch;

/// DS-1 Home: the intent field. The WM holds its OWN input focus while Home
/// is shown and reads only those keys — never a client's (the WM-blind
/// property is unchanged: Arthur's focus handle stays ACTIVATE-only here).
#[cfg(feature = "desktop-home")]
mod home {
    use super::{Rect, Scene, log};
    use libneo::atrium_handoff::{HANDOFF, Steps, hand_over};
    use libneo::{
        EAGAIN, Handle, INPUT_EVENT_V1_LEN, sys_input_focus_activate, sys_input_focus_create,
        sys_input_focus_mint_activator, sys_input_focus_recv, sys_send,
    };
    use neo_atrium::keys::{self, Key, Line};
    use neo_atrium::motion::Kind;

    /// The longest intent the field holds (one Arthur input line fits it).
    pub const MAX_INTENT: usize = 120;

    /// Boot test (DM-1): only the session's first hold stops mid-frame.
    #[cfg(feature = "desktop-motion-boot-test")]
    static MOTION_HELD: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    pub struct HomeState {
        pub focused: bool,
        /// Arthur yielded and is held (blocked on its session channel).
        pub held: bool,
        /// The keyboard is on the Spine chip (Tab), not the field.
        pub chip_selected: bool,
        pub line: Line<MAX_INTENT>,
        /// OT-66 L1: the field holds a password; it paints a dot per byte.
        #[cfg(feature = "login")]
        pub masked: bool,
    }

    impl HomeState {
        pub fn view(&self) -> neo_atrium::View {
            neo_atrium::View::Home {
                focused: self.focused,
                held: self.held,
                chip_selected: self.chip_selected,
            }
        }
    }

    /// The WM's own focus object (read side) and its activator.
    pub struct HomeFocus {
        pub(super) events: Handle,
        pub(super) activator: Handle,
    }

    pub fn claim_focus() -> Result<HomeFocus, i32> {
        let events = sys_input_focus_create().map_err(|_| 70)?;
        let activator = sys_input_focus_mint_activator(events).map_err(|_| 71)?;
        if sys_input_focus_activate(activator) != 0 {
            return Err(72);
        }
        Ok(HomeFocus { events, activator })
    }

    use super::wm_rect as rect;

    impl Scene {
        pub fn view_damage(&self) -> Rect {
            self.view_rects()
                .iter()
                .fold(Rect::default(), |acc, r| acc.union(r))
        }

        /// DM-1: the view switch's regions, each a transition's damage.
        #[cfg(not(feature = "desktop-workfield"))]
        pub fn view_rects(&self) -> [Rect; 7] {
            self.chrome.layout.view_regions().map(rect)
        }

        /// DM-1: the view switch's regions, each a transition's damage;
        /// OT-127 I0: and the shown Workfield's three (the window view draws
        /// it, Home does not), empty when none is shown.
        #[cfg(feature = "desktop-workfield")]
        pub fn view_rects(&self) -> [Rect; 10] {
            let v = self.chrome.layout.view_regions();
            let w = self.workfield_rects();
            [
                rect(v[0]),
                rect(v[1]),
                rect(v[2]),
                rect(v[3]),
                rect(v[4]),
                rect(v[5]),
                rect(v[6]),
                w[0],
                w[1],
                w[2],
            ]
        }

        /// OT-127 I0: the shown Workfield's regions (empty when none).
        #[cfg(feature = "desktop-workfield")]
        pub fn workfield_rects(&self) -> [Rect; 3] {
            self.chrome
                .workfield_geometry()
                .map_or([Rect::default(); 3], |g| g.regions().map(rect))
        }

        /// DM-1: the focus light's regions (the four strips around the
        /// client, the Spine, the bar label).
        pub fn focus_rects(&self) -> [Rect; 6] {
            self.chrome.layout.focus_regions().map(rect)
        }

        /// The view switch just repainted, presented as a `kind` transition
        /// over its regions (anchored on the window), ending on the one
        /// present of their union.
        pub fn view_transition(&mut self, kind: Kind, client: bool) -> Result<(), i32> {
            let (damage, rects, glow) = (self.view_damage(), self.view_rects(), self.geo.glow);
            self.transition(kind, glow, &rects, client, &[damage])
        }

        /// The focus-light change just repainted, as a `Focus` transition
        /// over its strips, ending on the one present of `focus_damage`.
        pub fn focus_transition(&mut self, client: bool) -> Result<(), i32> {
            let (damage, rects, glow) = (self.geo.focus_damage, self.focus_rects(), self.geo.glow);
            self.transition(Kind::Focus, glow, &rects, client, &[damage])
        }

        /// Switch the base to the Home view, the WM holding the keyboard;
        /// `held`: Arthur yielded and stays alive behind Home.
        pub fn show_home(&mut self, focused: bool, held: bool) {
            spring_guard!(self, self.geo.screen, b"view");
            // DS-1c: Home starts with the selection on Arthur's chip (a
            // pointer selection made in the window view never carries over).
            #[cfg(feature = "desktop-lens")]
            self.chrome.set_lens_selected(false);
            #[cfg(feature = "desktop-pointer")]
            self.hide_sprite();
            self.set_focused(false);
            self.home = Some(HomeState {
                focused,
                held,
                chip_selected: false,
                line: Line::default(),
                #[cfg(feature = "login")]
                masked: false,
            });
            // OT-85: Home comes back showing the current minute (the
            // repaint below covers the readout's box).
            #[cfg(feature = "desktop-clock")]
            super::clock::refresh(self);
            for r in self.chrome.layout.view_regions() {
                self.repaint_chrome(rect(r));
            }
            // OT-127 I0: the Workfield's regions go back to Home's pixels.
            #[cfg(feature = "desktop-workfield")]
            for r in self.workfield_rects() {
                self.repaint_chrome(r);
            }
        }

        /// Switch the base to the window view (unfocused until the client's
        /// own focus is activated).
        pub fn show_window(&mut self) {
            spring_guard!(self, self.geo.screen, b"view");
            self.home = None;
            // Painted whole, not through `repaint_chrome`: that clips window
            // repaints to the focus regions, and the field's glow reaches
            // past them (its slivers would stay in the base).
            let stride = self.geo.screen.w;
            for r in self.chrome.layout.view_regions() {
                self.chrome
                    .paint_rect(self.base.slice_mut(), stride, self.focused, r);
            }
            // OT-127 I0: and the Workfield drawn around the window again.
            #[cfg(feature = "desktop-workfield")]
            for r in self.workfield_rects() {
                self.chrome.paint_rect(
                    self.base.slice_mut(),
                    stride,
                    self.focused,
                    super::atrium_rect(r),
                );
            }
        }
    }

    /// Edit the intent field until Enter on a non-empty line, or Enter on
    /// the Spine chip (Tab moves the keyboard between field and chip, Esc
    /// returns it to the field). Returns the intent; empty means "the chip":
    /// resume the held Arthur, or launch one with no intent.
    pub fn read_intent(scene: &mut Scene, focus: &HomeFocus) -> Result<Line<MAX_INTENT>, i32> {
        // OT-127 I1a: Super+G over Home is dropped, never served later.
        #[cfg(feature = "sak-grants")]
        let _front = super::grants_request::HomeFront::enter();
        let field = rect(scene.chrome.layout.field);
        let field_glow = rect(scene.chrome.layout.field_glow);
        let spine = rect(scene.chrome.layout.spine);
        loop {
            // OT-66 L2: locked, the WM's focus is the lock screen's.
            #[cfg(feature = "login")]
            if super::lock::service(scene)? {
                #[cfg(feature = "lock-spawn-test")]
                if super::lock::spawn_under_lock() {
                    return Ok(Line::default());
                }
                continue;
            }
            let mut event = [0u8; INPUT_EVENT_V1_LEN];
            match sys_input_focus_recv(focus.events, &mut event) {
                0 => {}
                EAGAIN => {
                    #[cfg(all(feature = "desktop-pointer", not(feature = "desktop-intro")))]
                    scene.pointer_idle();
                    #[cfg(feature = "desktop-intro")]
                    super::intro::pointer_tick(scene)?;
                    // OT-87 R4.4b: a click on the Install chip opens the
                    // installer.
                    #[cfg(all(feature = "installer", feature = "desktop-intro"))]
                    if core::mem::take(&mut scene.intro.install_press) {
                        super::installer_view::run(scene, focus.events)?;
                    }
                    // A2: a click on an app chip is that app's intent.
                    #[cfg(all(feature = "atrium-apps", feature = "desktop-intro"))]
                    if let Some(word) = scene.intro.app_press.take() {
                        let mut intent = Line::default();
                        for &b in word {
                            intent.edit(Key::Char(b));
                        }
                        return Ok(intent);
                    }
                    // OT-85: a new minute repaints the readout's box (and the
                    // intro card's time row) and nothing else.
                    #[cfg(feature = "desktop-clock")]
                    super::clock::tick(scene)?;
                    // OT-22: park on the WM's focus, the route and SAK; with
                    // the clock, until the next minute boundary at the latest.
                    #[cfg(feature = "desktop-park")]
                    scene.park(
                        &[libneo::WaitItem {
                            handle: focus.events.0,
                            kind: libneo::WAIT_KIND_INPUT,
                        }],
                        #[cfg(feature = "desktop-clock")]
                        scene.clock.deadline(),
                        #[cfg(not(feature = "desktop-clock"))]
                        u64::MAX,
                    );
                    #[cfg(not(feature = "desktop-park"))]
                    core::hint::spin_loop();
                    continue;
                }
                _ => return Err(73),
            }
            let Some(key) = keys::decode(event) else {
                continue;
            };
            // `desktop-intro`: any key ends a card, then acts; Esc only ends it.
            #[cfg(feature = "desktop-intro")]
            if scene.intro.card != super::intro::Card::None {
                let esc = key == Key::Escape;
                super::intro::close(scene, if esc { b"esc" } else { b"key" })?;
                if esc {
                    continue;
                }
            }
            let Some(home) = scene.home.as_mut() else {
                return Err(74);
            };
            if home.chip_selected {
                match key {
                    // An empty intent means "the chip": the caller resumes
                    // Arthur, or (DS-1c) switches to the Lens when the
                    // selection is on the Lens's chip.
                    Key::Enter => {
                        // OT-87 R4.4b: the Install chip opens the installer.
                        #[cfg(all(feature = "installer", feature = "desktop-intro"))]
                        if scene.chrome.install_selected() {
                            log(b"DESKTOP home chip activated target=install\n");
                            super::installer_view::run(scene, focus.events)?;
                            continue;
                        }
                        #[cfg(all(
                            feature = "desktop-session-boot-test",
                            feature = "desktop-lens"
                        ))]
                        if scene.chrome.lens_selected() {
                            log(b"DESKTOP home chip activated target=lens\n");
                            return Ok(Line::default());
                        }
                        #[cfg(feature = "desktop-session-boot-test")]
                        log(b"DESKTOP home chip activated target=arthur\n");
                        return Ok(Line::default());
                    }
                    // DS-1c: Tab moves on from Arthur's chip to the Lens's
                    // (while one is shown), then back to the field.
                    #[cfg(all(
                        feature = "desktop-lens",
                        not(all(feature = "installer", feature = "desktop-intro"))
                    ))]
                    Key::Tab if scene.chrome.lens_shown() && !scene.chrome.lens_selected() => {
                        scene.select_lens(true);
                        scene.transition(Kind::Focus, spine, &[spine], false, &[spine])?;
                        #[cfg(feature = "desktop-session-boot-test")]
                        log(b"DESKTOP home chip selected=2\n");
                    }
                    // OT-87 R4.4b: not from the Install chip.
                    #[cfg(all(
                        feature = "desktop-lens",
                        feature = "installer",
                        feature = "desktop-intro"
                    ))]
                    Key::Tab
                        if scene.chrome.lens_shown()
                            && !scene.chrome.lens_selected()
                            && !scene.chrome.install_selected() =>
                    {
                        scene.select_lens(true);
                        scene.transition(Kind::Focus, spine, &[spine], false, &[spine])?;
                        #[cfg(feature = "desktop-session-boot-test")]
                        log(b"DESKTOP home chip selected=2\n");
                    }
                    // OT-87 R4.4b: then to the Install chip, while it shows.
                    #[cfg(all(feature = "installer", feature = "desktop-intro"))]
                    Key::Tab
                        if scene.chrome.install_shown() && !scene.chrome.install_selected() =>
                    {
                        #[cfg(feature = "desktop-lens")]
                        scene.select_lens(false);
                        scene.select_install(true);
                        scene.transition(Kind::Focus, spine, &[spine], false, &[spine])?;
                        #[cfg(feature = "desktop-session-boot-test")]
                        log(b"DESKTOP home chip selected=3\n");
                    }
                    Key::Tab | Key::Escape => {
                        home.chip_selected = false;
                        #[cfg(feature = "desktop-lens")]
                        scene.select_lens(false);
                        #[cfg(all(feature = "installer", feature = "desktop-intro"))]
                        scene.select_install(false);
                        move_selection(scene, spine, field_glow)?;
                        #[cfg(feature = "desktop-session-boot-test")]
                        log(b"DESKTOP home chip selected=0\n");
                    }
                    _ => {}
                }
                continue;
            }
            if key == Key::Tab {
                home.chip_selected = true;
                move_selection(scene, spine, field_glow)?;
                #[cfg(feature = "desktop-session-boot-test")]
                log(b"DESKTOP home chip selected=1\n");
                continue;
            }
            // OT-87 R4.4: `install` is the WM's too: the installer card.
            #[cfg(all(feature = "installer", feature = "desktop-intro"))]
            if key == Key::Enter && home.line.as_bytes().trim_ascii() == b"install" {
                home.line.clear();
                scene.repaint_chrome(field);
                scene.present(false, field).map_err(|c| 100 + c)?;
                super::installer_view::run(scene, focus.events)?;
                continue;
            }
            // OT-90 P5: `shut down` and `restart` are the WM's too.
            #[cfg(feature = "power-menu")]
            if key == Key::Enter
                && let Some(cmd) = neo_atrium::power::power_command(home.line.as_bytes())
            {
                home.line.clear();
                scene.repaint_chrome(field);
                scene.present(false, field).map_err(|c| 100 + c)?;
                super::power_view::run(scene, focus.events, cmd)?;
                continue;
            }
            // THINK-2026-11-02-time-zones §2.5: `timezone` and `rtc` are the
            // WM's (it owns the settings store), never Arthur's.
            #[cfg(all(feature = "desktop-clock", feature = "desktop-intro"))]
            if key == Key::Enter && libneo::tz::parse_verb(home.line.as_bytes()).is_some() {
                let line = home.line.clone();
                home.line.clear();
                scene.repaint_chrome(field);
                scene.present(false, field).map_err(|c| 100 + c)?;
                super::zone_verb::run(scene, line.as_bytes())?;
                continue;
            }
            // `desktop-intro`: `help` is the WM's, never Arthur's.
            #[cfg(feature = "desktop-intro")]
            if key == Key::Enter && neo_atrium::intro::is_help(home.line.as_bytes()) {
                home.line.clear();
                scene.repaint_chrome(field);
                scene.present(false, field).map_err(|c| 100 + c)?;
                super::intro::show_help(scene, b"typed")?;
                continue;
            }
            if key == Key::Enter && !home.line.is_empty() {
                let line = home.line.clone();
                #[cfg(feature = "desktop-session-boot-test")]
                log(b"DESKTOP home intent submitted target=arthur\n");
                return Ok(line);
            }
            if home.line.edit(key) {
                #[cfg(feature = "desktop-session-boot-test")]
                let typed_len = home.line.as_bytes().len() as u64;
                scene.repaint_chrome(field);
                scene.present(false, field).map_err(|c| 100 + c)?;
                // Logged once the keystroke is on screen (boot-test only: in
                // production the WM never logs what the user types).
                #[cfg(feature = "desktop-session-boot-test")]
                match key {
                    Key::Char(c) => log_key(c),
                    // F10: a held Backspace's repeats, one per byte removed.
                    Key::Backspace => super::Line::new()
                        .s(b"DESKTOP home keystroke backspace len=")
                        .n(typed_len)
                        .s(b"\n")
                        .emit(),
                    _ => {}
                }
            }
        }
    }

    /// Hand Arthur an intent: `b"I"` + up to [`MAX_INTENT`] printable bytes
    /// (possibly none) on the session channel.
    pub fn send_intent(session: Handle, intent: &[u8]) -> bool {
        let (message, len) = intent_message(intent);
        sys_send(session, &message[..len]) == len as i64
    }

    /// OT-133: [`send_intent`] on a served link (image A's Arthur).
    #[cfg(feature = "arthur-contained")]
    pub fn send_intent_on(
        link: super::Link,
        scene: &mut Scene,
        session: Handle,
        intent: &[u8],
    ) -> bool {
        let (message, len) = intent_message(intent);
        link.send(Some(scene), session, &message[..len])
    }

    /// `I` and the intent (at most [`MAX_INTENT`] bytes), and its length.
    fn intent_message(intent: &[u8]) -> ([u8; 1 + MAX_INTENT], usize) {
        let mut message = [0u8; 1 + MAX_INTENT];
        message[0] = b'I';
        let len = intent.len().min(MAX_INTENT);
        message[1..1 + len].copy_from_slice(&intent[..len]);
        (message, 1 + len)
    }

    /// Back from Home to the held Arthur (Chad DS-1a F1: `HANDOFF`): its own
    /// ACTIVATE-only focus first; then the intent, on receipt of which Arthur
    /// discards whatever its queue kept from before the hold; then the window
    /// view, its focus light and its last frame.
    pub fn resume(
        scene: &mut Scene,
        activator: Handle,
        session: Handle,
        intent: &[u8],
        // Nothing is owed to Arthur: his reply can't be stranded behind the
        // intent this sends (#138 re-check 4).
        _settled: super::arthur_reply::Settled,
    ) -> Result<(), i32> {
        // OT-133: the discard is served in image A; it and the present share
        // the scene, one at a time.
        let cell = core::cell::RefCell::new(scene);
        hand_over(
            &mut Steps {
                swap: || swap_to(activator, 77),
                discard: || {
                    // Logged before the send: the held Arthur cannot act (or
                    // log) until the intent arrives.
                    log_resume(intent.len());
                    // PR #15 re-check item 6: with the client table, the
                    // intent and his `D` are tries against one deadline, as a
                    // client's handoff is; a held Arthur that stopped taking
                    // them is his failure (33/36, contained), never the WM
                    // parked.
                    #[cfg(feature = "atrium-apps")]
                    {
                        let link = super::Link::within(super::apps::DISCARD_NS);
                        let (message, len) = intent_message(intent);
                        if !link.send(None, session, &message[..len]) {
                            return Err(33);
                        }
                        if !link.recv_control(None, session, b'D') {
                            return Err(36);
                        }
                    }
                    // OT-133: image A's Arthur, served and bounded too; a held
                    // Arthur that stopped taking them is his failure,
                    // contained, never the WM parked.
                    #[cfg(feature = "arthur-contained")]
                    {
                        let mut scene = cell.borrow_mut();
                        let link = super::Link::served(super::ARTHUR_STEP_NS);
                        let failed = |code| Err(super::take_wm_fault().unwrap_or(code));
                        if !send_intent_on(link, &mut scene, session, intent) {
                            return failed(33);
                        }
                        if !link.recv_control(Some(&mut **scene), session, b'D') {
                            return failed(36);
                        }
                    }
                    #[cfg(not(any(feature = "atrium-apps", feature = "arthur-contained")))]
                    {
                        if !send_intent(session, intent) {
                            return Err(33);
                        }
                        // Arthur has discarded its queue: only then the view.
                        if !super::recv_control(session, b'D') {
                            return Err(36);
                        }
                    }
                    Ok(())
                },
                present: || {
                    let mut scene = cell.borrow_mut();
                    let scene = &mut **scene;
                    scene.show_window();
                    scene.set_focused(true);
                    #[cfg(feature = "desktop-session-boot-test")]
                    log_residue(scene, neo_atrium::View::Window { focused: true }, b"resume");
                    scene.view_transition(Kind::View, true)
                },
            },
            &HANDOFF,
        )
    }

    /// Chad DS-1a F1: make `activator` the keyboard route (the swap step).
    pub fn swap_to(activator: Handle, code: i32) -> Result<(), i32> {
        // OT-66 L2: while locked the WM's own focus keeps the route; the
        // owner asked for is the one unlock restores.
        #[cfg(feature = "login")]
        if super::lock::defer_route(activator) {
            return Ok(());
        }
        if sys_input_focus_activate(activator) != 0 {
            return Err(code);
        }
        #[cfg(feature = "login")]
        super::lock::note_route(activator);
        Ok(())
    }

    /// Chad DS-1a F1, the discard step for the WM's own focus (it must be the
    /// route): drop whatever Home's queue held — keys left from an earlier
    /// Home turn, or typed in the instant of the swap. Bounded: a focus
    /// queue holds at most 64 events.
    pub fn discard_queued(focus: &HomeFocus, via: &[u8]) {
        let mut stale = [0u8; INPUT_EVENT_V1_LEN];
        let mut discarded = 0usize;
        while discarded < 256 && sys_input_focus_recv(focus.events, &mut stale) == 0 {
            discarded += 1;
        }
        #[cfg(feature = "desktop-session-boot-test")]
        super::Line::new()
            .s(b"DESKTOP handoff to=home via=")
            .s(via)
            .s(b" discarded=")
            .n(discarded as u64)
            .s(b"\n")
            .emit();
        #[cfg(not(feature = "desktop-session-boot-test"))]
        let _ = via;
    }

    pub fn log_resume(intent_bytes: usize) {
        let mut line = *b"DESKTOP home resume client=arthur intent_bytes=000\n";
        let at = line.len() - 4;
        line[at] = b'0' + (intent_bytes / 100 % 10) as u8;
        line[at + 1] = b'0' + (intent_bytes / 10 % 10) as u8;
        line[at + 2] = b'0' + (intent_bytes % 10) as u8;
        log(&line);
    }

    /// The keyboard moved between the field and the chip: both relight.
    fn move_selection(scene: &mut Scene, spine: Rect, field_glow: Rect) -> Result<(), i32> {
        let both = [spine, field_glow];
        for r in both {
            scene.repaint_chrome(r);
        }
        scene.transition(Kind::Focus, spine, &both, false, &both)
    }

    /// Arthur yielded (`OP_YIELD_FOCUS`): Home takes the view and the
    /// keyboard while Arthur stays alive, held, blocked on its session
    /// channel until [`resume`].
    /// (Chad DS-1a F1: the keyboard moves to Home before Home is shown, and
    /// Home's queue is emptied of anything older.)
    pub fn hold(scene: &mut Scene, focus: &HomeFocus) -> Result<(), i32> {
        hand_over(
            &mut Steps {
                swap: || swap_to(focus.activator, 76),
                discard: || {
                    discard_queued(focus, b"hold");
                    Ok(())
                },
                present: || {
                    scene.show_home(true, true);
                    // Boot test: the first hold stops at its mid frame for
                    // the scenario's capture (the WM has the keyboard).
                    #[cfg(feature = "desktop-motion-boot-test")]
                    if !MOTION_HELD.swap(true, core::sync::atomic::Ordering::Relaxed) {
                        scene.arm_motion_hold(focus.events);
                    }
                    scene.view_transition(Kind::View, false)?;
                    // A hold with no frame 3 never leaves the arm for a
                    // later transition.
                    #[cfg(feature = "desktop-motion-boot-test")]
                    {
                        scene.motion_hold = None;
                    }
                    #[cfg(feature = "desktop-session-boot-test")]
                    log_stale(scene, b"hold");
                    #[cfg(feature = "desktop-session-boot-test")]
                    if let Some(home) = &scene.home {
                        log_residue(scene, home.view(), b"hold");
                    }
                    Ok(())
                },
            },
            &HANDOFF,
        )?;
        log(b"DESKTOP home hold client=arthur focus=wm-home\n");
        Ok(())
    }

    /// Arthur has exited: Home takes the view and the keyboard back.
    /// (Chad DS-1a F1: keys typed after Enter but before Arthur's focus went
    /// live landed on Home's queue; they belonged to the launch and are
    /// discarded here, before Home is shown — not replayed into the field.)
    pub fn return_home(scene: &mut Scene, focus: &HomeFocus) -> Result<(), i32> {
        hand_over(
            &mut Steps {
                swap: || swap_to(focus.activator, 75),
                discard: || {
                    discard_queued(focus, b"return");
                    Ok(())
                },
                present: || {
                    // A2: the session's clients are gone; its chips' looks
                    // with them (repainted with the view).
                    #[cfg(feature = "atrium-apps")]
                    scene.chrome.reset_app_chips();
                    // A1b: the session's windows are gone; each one's place
                    // (wherever it was moved) is repainted with Home, not
                    // only the regions Home itself repaints.
                    #[cfg(feature = "atrium-windows")]
                    let gone = scene.win_clear_all();
                    scene.show_home(true, false);
                    scene.view_transition(Kind::Close, false)?;
                    #[cfg(feature = "atrium-windows")]
                    for r in gone.iter().filter(|r| !r.is_empty()) {
                        scene.present(false, *r).map_err(|c| 100 + c)?;
                    }
                    #[cfg(feature = "desktop-session-boot-test")]
                    log_stale(scene, b"home");
                    #[cfg(feature = "desktop-session-boot-test")]
                    log_residue(scene, neo_atrium::View::home(true), b"home");
                    Ok(())
                },
            },
            &HANDOFF,
        )?;
        // Whole-session witness: Home typing, the launch, Arthur's frames and
        // both view switches ran no blur beyond those built at boot (five,
        // and the Lens frame's: six; DI-1b/DL-1 add each frame change's).
        super::Line::new()
            .s(b"DESKTOP home return client=arthur exit=0 focus=wm-home blur_regions_total=")
            .n(u64::from(neo_atrium::blur::blur_calls()))
            .s(b"\n")
            .emit();
        Ok(())
    }

    /// Boot-test witness for a view switch's repaint: every base pixel of the
    /// switch regions (label boxes aside) must equal the target view
    /// recomputed from the scene definition. Catches a region the switch
    /// forgot to repaint, which `log_stale` (presented vs base) cannot.
    #[cfg(feature = "desktop-session-boot-test")]
    pub fn log_residue(scene: &Scene, view: neo_atrium::View, name: &[u8]) {
        let l = &scene.chrome.layout;
        let three = match view {
            neo_atrium::View::Home { .. } => l.home_label_boxes(),
            neo_atrium::View::Window { .. } => l.label_boxes(),
        };
        // DS-1c: the second chip's and the Lens's labels are masked too.
        #[cfg(feature = "desktop-lens")]
        let labels = {
            let lens_title = l.lens.map(|lens| lens.title_label).unwrap_or_default();
            // `desktop-intro`: the hint's or the card's text, in Home.
            #[cfg(feature = "desktop-intro")]
            let intro_text = match view {
                neo_atrium::View::Home { .. } => super::intro::text_box(scene),
                neo_atrium::View::Window { .. } => neo_atrium::Rect::default(),
            };
            #[cfg(not(feature = "desktop-intro"))]
            let intro_text = neo_atrium::Rect::default();
            // OT-85 `desktop-clock`: the readout's box, in Home.
            #[cfg(feature = "desktop-clock")]
            let clock_text = match view {
                neo_atrium::View::Home { .. } => super::clock::text_box(scene),
                neo_atrium::View::Window { .. } => neo_atrium::Rect::default(),
            };
            #[cfg(not(feature = "desktop-clock"))]
            let clock_text = neo_atrium::Rect::default();
            [
                three[0],
                three[1],
                three[2],
                l.chip2_label,
                lens_title,
                intro_text,
                clock_text,
            ]
        };
        #[cfg(not(feature = "desktop-lens"))]
        let labels = three;
        // OT-87 R4.4b: the Install chip's label, while it shows.
        #[cfg(all(feature = "installer", feature = "desktop-intro"))]
        let chip3_label = if scene.chrome.install_shown() {
            l.chip3_label
        } else {
            neo_atrium::Rect::default()
        };
        let stride = l.screen.w;
        let base = scene.base.slice();
        let mut residue = 0usize;
        for r in l.view_regions() {
            for y in r.y..r.bottom() {
                for x in r.x..r.right() {
                    if labels.iter().any(|b| b.contains(x, y)) {
                        continue;
                    }
                    #[cfg(all(feature = "installer", feature = "desktop-intro"))]
                    if chip3_label.contains(x, y) {
                        continue;
                    }
                    // A2: the app chips' labels (icon and name), drawn over
                    // the view as the other chips' are.
                    #[cfg(feature = "atrium-apps")]
                    if l.app_label.iter().any(|b| b.contains(x, y)) {
                        continue;
                    }
                    let want = neo_atrium::wide::dither(scene.chrome.view_pixel(x, y, view), x, y);
                    residue += usize::from(base[y * stride + x] != want);
                }
            }
        }
        log_count(b"DESKTOP view switch=", name, b" residue_pixels=", residue);
    }

    #[cfg(feature = "desktop-session-boot-test")]
    fn log_count(a: &[u8], b: &[u8], c: &[u8], value: usize) {
        super::Line::new()
            .s(a)
            .s(b)
            .s(c)
            .n(value as u64)
            .s(b"\n")
            .emit();
    }

    /// Boot-test witness for a view switch: with no client attached and the
    /// focus light off, every presented pixel must equal the base (a stale
    /// pixel is one the switch repainted but never presented).
    #[cfg(feature = "desktop-session-boot-test")]
    pub fn log_stale(scene: &Scene, view: &[u8]) {
        log_stale_outside(scene, view, &[]);
    }

    /// As [`log_stale`], not counting the client areas in `clients` (where
    /// the presented frame shows a client, not the base).
    #[cfg(feature = "desktop-session-boot-test")]
    pub fn log_stale_outside(scene: &Scene, view: &[u8], clients: &[Rect]) {
        let stride = scene.geo.screen.w;
        let stale = scene
            .out
            .slice()
            .iter()
            .zip(scene.base.slice())
            .enumerate()
            .filter(|(i, (o, b))| {
                o != b && !clients.iter().any(|c| c.contains(i % stride, i / stride))
            })
            .count();
        super::Line::new()
            .s(b"DESKTOP view switch=")
            .s(view)
            .s(b" stale_pixels=")
            .n(stale as u64)
            .s(b"\n")
            .emit();
    }

    #[cfg(feature = "desktop-session-boot-test")]
    fn log_key(c: u8) {
        super::Line::new()
            .s(b"DESKTOP home keystroke ascii=")
            .n(u64::from(c))
            .s(b"\n")
            .emit();
    }
}

#[cfg(all(feature = "installer", feature = "desktop-intro"))]
#[path = "installer_view.rs"]
mod installer_view;

/// OT-90 P5: Shut down and Restart, behind a confirm.
#[cfg(feature = "power-menu")]
#[path = "power_view.rs"]
mod power_view;

/// Arthur's first-boot introduction and the help card (`desktop-intro`,
/// NOTE-2026-10-20 as the PL approved it). The words and the show rule are
/// `neo_atrium::intro`'s (host-KAT'd); this is when they show and go:
///
/// * Session start: Home gets its card slot. The intro shows on a machine
///   that keeps nothing (no NeoFS memory directory: every session, with the
///   USB-only line) and, where NeoFS persists, until [`FLAG`] says it was
///   seen. It never takes the keyboard: the field has it as always.
/// * Any key ends a card and then does what it does; Esc ends it and is
///   consumed. A click elsewhere on Home ends it too.
/// * `help` + Enter in the field, or a click on the hint, shows the help
///   card. The WM answers: the line never reaches Arthur or the model.
/// * Model state: the WM cannot know it before Arthur loads the model (the
///   kernel checks the module at `sys_model_load`), so the card shows the
///   model-ready intro; Arthur's first reply carries B1b's state sentence,
///   the same words the no-model variants use.
#[cfg(feature = "desktop-intro")]
mod intro {
    use super::{Line, MEMORY_DIR, Rect, Scene, wm_rect};
    use libneo::{
        FileRights, OPEN_CREATE_REGULAR, OPEN_ROOT_TEMPORARY, sys_close, sys_fsync, sys_open,
    };
    use neo_atrium::intro::{self as words, ModelState};

    /// Present once the intro has been seen where NeoFS persists (beside
    /// the Reduce-Transparency preference).
    pub const FLAG: &str = "/neofs/atrium-introduced";

    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    pub enum Card {
        #[default]
        None,
        Intro,
        Help,
        /// The `timezone` / `rtc` verbs' card.
        Zone,
        /// OT-133 (Depak 4): Arthur failed and was ended.
        #[cfg(feature = "arthur-contained")]
        Notice,
    }

    #[derive(Default)]
    pub struct State {
        pub card: Card,
        /// NeoFS persists here: ending the intro writes [`FLAG`].
        persistent: bool,
        /// The intro shows this session (for the start line).
        shown: bool,
        /// OT-87 R4.4b: a press on the Install chip, for Home's loop.
        #[cfg(feature = "installer")]
        pub install_press: bool,
        /// A2: a press on an app chip in Home: its app's intent word, which
        /// Home's loop sends as the intent (Arthur launches it, or says it
        /// isn't available yet).
        #[cfg(feature = "atrium-apps")]
        pub app_press: Option<&'static [u8]>,
        /// L7.1 (`boot-time`): the boot summary, read once as Home first
        /// shows, so the minute's re-wording keeps it.
        #[cfg(feature = "boot-time")]
        boot_row: Option<alloc::string::String>,
    }

    /// L7.1: the boot summary for Home, logged as `BOOT-TIME`.
    #[cfg(feature = "boot-time")]
    fn boot_row() -> Option<alloc::string::String> {
        let line = libneo::boot_summary_line("Home")?;
        Line::new()
            .s(b"BOOT-TIME ")
            .s(line.as_bytes())
            .s(b"\n")
            .emit();
        Some(line)
    }

    /// Before Home is first shown: the slot, and the intro when it is due.
    pub fn start(scene: &mut Scene) {
        #[cfg(feature = "boot-time")]
        {
            scene.intro.boot_row = boot_row();
        }
        scene.chrome.set_intro(true);
        let persistent = match sys_open(
            MEMORY_DIR,
            OPEN_ROOT_TEMPORARY,
            FileRights::LOOKUP.union(FileRights::READDIR),
        ) {
            Ok(dir) => {
                let _ = sys_close(dir);
                true
            }
            Err(_) => false,
        };
        let introduced = persistent
            && match sys_open(FLAG, OPEN_ROOT_TEMPORARY, FileRights::READ) {
                Ok(flag) => {
                    let _ = sys_close(flag);
                    true
                }
                Err(_) => false,
            };
        let shown = words::show_intro(persistent, introduced);
        if shown {
            let rows = intro_rows(scene, !persistent);
            #[cfg(feature = "desktop-clock-boot-test")]
            log_clock_row(&rows);
            scene.chrome.set_card(rows);
        }
        scene.intro = State {
            card: if shown { Card::Intro } else { Card::None },
            persistent,
            shown,
            #[cfg(feature = "installer")]
            install_press: false,
            #[cfg(feature = "atrium-apps")]
            app_press: None,
            #[cfg(feature = "boot-time")]
            boot_row: scene.intro.boot_row.take(),
        };
    }

    /// The model-ready intro's rows: OT-85, with the wall clock the greeting
    /// follows the hour and carries the date and time (`desktop-clock`, when
    /// the kernel has an epoch); else NOTE-2026-10-20's "Good day".
    fn intro_rows(scene: &Scene, usb_only: bool) -> alloc::vec::Vec<alloc::string::String> {
        #[cfg(feature = "desktop-clock")]
        let rows = match scene.clock.now_words() {
            Some(now) => words::intro_lines_now(ModelState::Ready, usb_only, &now.as_now()),
            None => words::intro_lines(ModelState::Ready, usb_only),
        };
        #[cfg(not(feature = "desktop-clock"))]
        let rows = words::intro_lines(ModelState::Ready, usb_only);
        #[cfg(feature = "boot-time")]
        let rows = with_boot_row(rows, scene.intro.boot_row.as_deref());
        let _ = scene;
        rows
    }

    /// L7.1 (the `--boot-time` evidence image): the boot summary as the
    /// card's second row. The card holds `CARD_MAX_ROWS`, so the rows before
    /// the last (the way out) give way to it.
    #[cfg(feature = "boot-time")]
    fn with_boot_row(
        mut rows: alloc::vec::Vec<alloc::string::String>,
        boot: Option<&str>,
    ) -> alloc::vec::Vec<alloc::string::String> {
        let Some(boot) = boot else {
            return rows;
        };
        rows.insert(rows.len().min(1), alloc::string::String::from(boot));
        while rows.len() > neo_atrium::layout::CARD_MAX_ROWS && rows.len() >= 2 {
            rows.remove(rows.len() - 2);
        }
        rows
    }

    /// OT-85: a new minute re-words the intro while it shows (the greeting
    /// row carries the time); the slot is repainted and presented.
    #[cfg(feature = "desktop-clock")]
    pub fn refresh_clock(scene: &mut Scene) -> Result<(), i32> {
        if scene.intro.card != Card::Intro {
            return Ok(());
        }
        let rows = intro_rows(scene, !scene.intro.persistent);
        #[cfg(feature = "desktop-clock-boot-test")]
        log_clock_row(&rows);
        scene.chrome.set_card(rows);
        present_slot(scene)
    }

    /// Boot test (OT-85): the card's first row, for the host's check of the
    /// greeting word against the hour.
    #[cfg(feature = "desktop-clock-boot-test")]
    fn log_clock_row(rows: &[alloc::string::String]) {
        if let Some(row) = rows.first() {
            Line::new()
                .s(b"DESKTOP intro clock row=\"")
                .s(row.as_bytes())
                .s(b"\"\n")
                .emit();
        }
    }

    /// Once Home (and the card) is on screen.
    pub fn log_start(scene: &Scene) {
        let s = &scene.intro;
        let line = Line::new().s(b"DESKTOP intro ");
        let line = if s.shown {
            line.s(b"shown variant=ready usb=")
                .n(u64::from(!s.persistent))
                .s(b" rows=")
                .n(scene.chrome.card_rows() as u64)
        } else {
            line.s(b"skipped reason=introduced")
        };
        line.s(b" persistent=")
            .n(u64::from(s.persistent))
            .s(b"\n")
            .emit();
    }

    fn slot(scene: &Scene) -> Rect {
        wm_rect(scene.chrome.layout.card_slot())
    }

    /// Repaint and present the slot (Home only; the client is not shown).
    fn present_slot(scene: &mut Scene) -> Result<(), i32> {
        let r = slot(scene);
        scene.repaint_chrome(r);
        scene.present(false, r).map(|_| ()).map_err(|c| 100 + c)
    }

    /// End the card shown (`via`: key, esc, click). Ending the intro where
    /// NeoFS persists records it was seen.
    pub fn close(scene: &mut Scene, via: &[u8]) -> Result<(), i32> {
        let was = scene.intro.card;
        if was == Card::None {
            return Ok(());
        }
        scene.intro.card = Card::None;
        scene.chrome.set_card(alloc::vec::Vec::new());
        present_slot(scene)?;
        let name: &[u8] = match was {
            Card::Intro => b"intro",
            Card::Zone => b"zone",
            #[cfg(feature = "arthur-contained")]
            Card::Notice => b"notice",
            _ => b"help",
        };
        Line::new()
            .s(b"DESKTOP ")
            .s(name)
            .s(b" closed via=")
            .s(via)
            .s(b"\n")
            .emit();
        if was == Card::Intro && scene.intro.persistent {
            record_seen();
        }
        Ok(())
    }

    /// Show the help card (`via`: typed, click).
    pub fn show_help(scene: &mut Scene, via: &[u8]) -> Result<(), i32> {
        if scene.intro.card == Card::Intro {
            close(scene, via)?;
        }
        scene.intro.card = Card::Help;
        scene.chrome.set_card(words::help_lines());
        present_slot(scene)?;
        Line::new()
            .s(b"DESKTOP help shown via=")
            .s(via)
            .s(b" rows=")
            .n(scene.chrome.card_rows() as u64)
            .s(b"\n")
            .emit();
        Ok(())
    }

    /// OT-133 (Depak 4): say on Home that Arthur failed and was ended, so
    /// the owner sees it, not only the serial log. A key or a click closes
    /// it, as every card.
    #[cfg(feature = "arthur-contained")]
    pub fn show_notice(scene: &mut Scene) -> Result<(), i32> {
        if scene.intro.card == Card::Intro {
            close(scene, b"notice")?;
        }
        scene.intro.card = Card::Notice;
        scene.chrome.set_card(alloc::vec![
            alloc::string::String::from("Arthur stopped responding, so I closed him."),
            alloc::string::String::from("Type to start him again."),
        ]);
        present_slot(scene)?;
        Line::new()
            .s(b"DESKTOP notice shown arthur=failed rows=")
            .n(scene.chrome.card_rows() as u64)
            .s(b"\n")
            .emit();
        Ok(())
    }

    /// Show the clock verbs' card (`timezone`, `rtc`).
    #[cfg(feature = "desktop-clock")]
    pub fn show_zone(
        scene: &mut Scene,
        rows: alloc::vec::Vec<alloc::string::String>,
    ) -> Result<(), i32> {
        if scene.intro.card == Card::Intro {
            close(scene, b"typed")?;
        }
        scene.intro.card = Card::Zone;
        scene.chrome.set_card(rows);
        present_slot(scene)?;
        Line::new()
            .s(b"DESKTOP zone card shown rows=")
            .n(scene.chrome.card_rows() as u64)
            .s(b"\n")
            .emit();
        Ok(())
    }

    fn record_seen() {
        let Ok(flag) = sys_open(
            FLAG,
            OPEN_CREATE_REGULAR,
            FileRights::READ.union(FileRights::WRITE),
        ) else {
            Line::new().s(b"DESKTOP intro flag write=failed\n").emit();
            return;
        };
        let synced = sys_fsync(flag) == 0;
        let _ = sys_close(flag);
        Line::new()
            .s(b"DESKTOP intro flag write=")
            .s(if synced { b"ok" } else { b"unsynced" })
            .s(b"\n")
            .emit();
    }

    /// Home's pointer (`desktop-intro` gives Home a sprite, shown once the
    /// mouse moves): a press on the hint shows the help card; one anywhere
    /// else on Home but the card ends the card shown.
    /// OT-87 R4.4b: a press on the Install chip is left in
    /// [`State::install_press`] for the caller, which opens the installer.
    pub fn pointer_tick(scene: &mut Scene) -> Result<(), i32> {
        use super::pointer::{self, Action, Ctx, Shape};
        let Some(p) = scene.pointer.as_mut() else {
            return Ok(());
        };
        let (moved, press) = p.poll(&Ctx {
            home: true,
            ..Ctx::default()
        });
        let at = p.position();
        let _ = pointer::take_sak(false);
        if moved {
            let screen = scene.geo.screen;
            let mut damage = pointer::sprite_rect(at, Shape::Arrow, screen);
            if let Some(old) = scene.sprite_at {
                damage = damage.union(&pointer::sprite_rect(old, scene.sprite_shape, screen));
            }
            scene.sprite_at = Some(at);
            scene.sprite_shape = Shape::Arrow;
            scene.present(false, damage).map_err(|c| 100 + c)?;
        }
        let Some(Action::HomePress(x, y)) = press else {
            return Ok(());
        };
        let l = &scene.chrome.layout;
        let card = l.card(scene.chrome.card_rows());
        // OT-87 R4.4b: the Install chip (a card shown ends first: the
        // installer draws its own in the same slot).
        #[cfg(feature = "installer")]
        if scene.chrome.install_shown() && l.chip3.contains(x, y) {
            log_install_press(x, y);
            if scene.intro.card != Card::None {
                close(scene, b"click")?;
            }
            scene.intro.install_press = true;
            return Ok(());
        }
        // A2: an app chip: its app's intent, which Home's loop sends.
        #[cfg(feature = "atrium-apps")]
        if let Some(app) = l.app_chip.iter().position(|r| r.contains(x, y)) {
            const WORDS: [&[u8]; 3] = [b"terminal", b"files", b"settings"];
            Line::new()
                .s(b"DESKTOP home chip activated target=")
                .s(WORDS[app])
                .s(b" via=click\n")
                .emit();
            scene.intro.app_press = Some(WORDS[app]);
            return Ok(());
        }
        if scene.intro.card == Card::None && l.hint().contains(x, y) {
            return show_help(scene, b"click");
        }
        if scene.intro.card != Card::None && !card.contains(x, y) {
            return close(scene, b"click");
        }
        Ok(())
    }

    #[cfg(feature = "installer")]
    fn log_install_press(x: usize, y: usize) {
        #[cfg(feature = "desktop-session-boot-test")]
        Line::new()
            .s(b"DESKTOP home chip activated target=install via=click at=")
            .n(x as u64)
            .s(b",")
            .n(y as u64)
            .s(b"\n")
            .emit();
        #[cfg(not(feature = "desktop-session-boot-test"))]
        let _ = (x, y);
    }

    /// Boot-test residue witness: the intro's text box is masked like the
    /// label boxes.
    pub fn text_box(scene: &Scene) -> neo_atrium::Rect {
        scene.chrome.intro_text_box()
    }
}

/// DI-1a B-ref (THINK §8): the WM's pointer. The kernel mints a record per
/// mouse report into this route; the WM integrates the cursor, draws the
/// sprite, decides what each press means (its policy), and forwards or drops
/// every record exactly once. The WM stays single-threaded: its loops poll
/// the route, the SAK latch and (`SYS_TRY_RECV`) the surface channel.
#[cfg(feature = "desktop-pointer")]
mod pointer {
    use super::{Rect, Scene, home, log};
    use libneo::atrium_handoff::{HANDOFF, Steps, hand_over};
    use libneo::{
        EAGAIN, Handle, INPUT_EVENT_POINTER_REC, INPUT_EVENT_V1_LEN, POINTER_RESYNC,
        POINTER_ROUTE_EXPIRED, SAK_ESCAPE, SAK_SPACE, SAK_TAB, sys_input_focus_recv,
        sys_input_pointer_claim, sys_input_pointer_forward, sys_revoke,
    };

    // The WM's record decision and the kernel's record format agree.
    const _: () = assert!(neo_atrium::pointer_grab::RESYNC == POINTER_RESYNC);

    /// The arrow: `#` fill (text-primary), `.` outline (ground), ` ` clear.
    /// Hotspot: its top-left pixel.
    const ARROW: [&[u8; 12]; 18] = [
        b".           ",
        b"..          ",
        b".#.         ",
        b".##.        ",
        b".###.       ",
        b".####.      ",
        b".#####.     ",
        b".######.    ",
        b".#######.   ",
        b".########.  ",
        b".#########. ",
        b".######.....",
        b".###.##.    ",
        b".##. .##.   ",
        b".#.  .##.   ",
        b"..    .##.  ",
        b".     .##.  ",
        b"       ..   ",
    ];
    /// DI-1b: the four-way move cursor, over the title band and while a
    /// window is dragged. Hotspot: its centre.
    const MOVE: [&[u8; 19]; 19] = [
        b"        ...        ",
        b"       ..#..       ",
        b"      ..###..      ",
        b"     ..#####..     ",
        b"     .#######.     ",
        b"   ......#......   ",
        b"  ..#.  .#.  .#..  ",
        b" ..##.  .#.  .##.. ",
        b"..###....#....###..",
        b".#################.",
        b"..###....#....###..",
        b" ..##.  .#.  .##.. ",
        b"  ..#.  .#.  .#..  ",
        b"   ......#......   ",
        b"     .#######.     ",
        b"     ..#####..     ",
        b"      ..###..      ",
        b"       ..#..       ",
        b"        ...        ",
    ];
    /// DI-1b resize: the horizontal double arrow (the vertical one is its
    /// transpose). Hotspot: its centre. `#` fill, `.` the fill's
    /// 8-neighbour ring.
    #[cfg(feature = "desktop-resize")]
    const RESIZE_H: [&[u8; 21]; 11] = [
        b"                     ",
        b"   ...         ...   ",
        b"  ..#.         .#..  ",
        b" ..##.         .##.. ",
        b"..###...........###..",
        b".###################.",
        b"..###...........###..",
        b" ..##.         .##.. ",
        b"  ..#.         .#..  ",
        b"   ...         ...   ",
        b"                     ",
    ];
    /// DI-1b resize: the NW-SE double arrow (NE-SW is its mirror). Point
    /// symmetric about its centre, the hotspot.
    #[cfg(feature = "desktop-resize")]
    const RESIZE_D: [&[u8; 17]; 17] = [
        b".......          ",
        b".#####.          ",
        b".####..          ",
        b".###...          ",
        b".##.##..         ",
        b".#..###..        ",
        b".....###..       ",
        b"    ..###..      ",
        b"     ..###..     ",
        b"      ..###..    ",
        b"       ..###.....",
        b"        ..###..#.",
        b"         ..##.##.",
        b"          ...###.",
        b"          ..####.",
        b"          .#####.",
        b"          .......",
    ];
    const FILL: u32 = 0xFFF4_F4F6;
    const OUTLINE: u32 = 0xFF0E_0F14;
    /// The drag outline (DI-1b): Electric Blue, two pixels.
    const DRAG_OUTLINE: u32 = 0xFF00_0000 | neo_atrium::material::ELECTRIC_BLUE;
    const DRAG_OUTLINE_W: usize = 2;

    /// Which sprite the WM draws.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Shape {
        Arrow,
        Move,
        /// DI-1b resize: over (or dragging) a side edge, the top or bottom
        /// edge, and the two diagonals' corners.
        #[cfg(feature = "desktop-resize")]
        ResizeH,
        #[cfg(feature = "desktop-resize")]
        ResizeV,
        #[cfg(feature = "desktop-resize")]
        ResizeNwse,
        #[cfg(feature = "desktop-resize")]
        ResizeNesw,
    }

    impl Shape {
        /// Size and hotspot.
        fn geometry(self) -> (usize, usize, i32, i32) {
            match self {
                Shape::Arrow => (12, 18, 0, 0),
                Shape::Move => (19, 19, 9, 9),
                #[cfg(feature = "desktop-resize")]
                Shape::ResizeH => (21, 11, 10, 5),
                #[cfg(feature = "desktop-resize")]
                Shape::ResizeV => (11, 21, 5, 10),
                #[cfg(feature = "desktop-resize")]
                Shape::ResizeNwse | Shape::ResizeNesw => (17, 17, 8, 8),
            }
        }

        fn cell(self, col: usize, row: usize) -> u8 {
            match self {
                Shape::Arrow => ARROW[row][col],
                Shape::Move => MOVE[row][col],
                #[cfg(feature = "desktop-resize")]
                Shape::ResizeH => RESIZE_H[row][col],
                #[cfg(feature = "desktop-resize")]
                Shape::ResizeV => RESIZE_H[col][row],
                #[cfg(feature = "desktop-resize")]
                Shape::ResizeNwse => RESIZE_D[row][col],
                #[cfg(feature = "desktop-resize")]
                Shape::ResizeNesw => RESIZE_D[row][16 - col],
            }
        }

        /// DI-1b resize: the cursor for a drag of `edges`.
        #[cfg(feature = "desktop-resize")]
        fn for_edges(edges: u8) -> Self {
            use neo_atrium::layout::edge::{BOTTOM, LEFT, RIGHT, TOP};
            let horizontal = edges & (LEFT | RIGHT) != 0;
            let vertical = edges & (TOP | BOTTOM) != 0;
            match (horizontal, vertical) {
                (true, false) => Shape::ResizeH,
                (false, true) => Shape::ResizeV,
                _ if edges & (LEFT | TOP) == LEFT | TOP
                    || edges & (RIGHT | BOTTOM) == RIGHT | BOTTOM =>
                {
                    Shape::ResizeNwse
                }
                _ => Shape::ResizeNesw,
            }
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Grab {
        None,
        /// Pinned at press time (Jarvis F6, THINK §8.3): the client's origin
        /// and the target then. A focus change mid-press (Super+Escape) does
        /// not retarget or drop the rest of the press: the release still
        /// reaches the client that saw the press.
        Client {
            ox: i32,
            oy: i32,
            /// The client's size at the press (the clamp for its coordinates).
            cw: i32,
            ch: i32,
            target: Handle,
        },
        /// The press was the WM's (focus change, chrome): drop until up.
        Consumed,
        /// DI-1b: a press on the title band, at `(px, py)`: the window
        /// follows (as an outline) until the release moves it.
        Move {
            px: i32,
            py: i32,
            /// A1b (relay 668 item 5): the front at the press. The release
            /// moves the focused window, so a drag whose window lost the
            /// front (its client ended, say) is dropped, not applied to the
            /// window that has it now.
            #[cfg(feature = "atrium-windows")]
            of: Option<Handle>,
        },
        /// DI-1b resize: a press on the frame's `edges`, at `(px, py)`: the
        /// outline follows until the release asks the client for the size.
        #[cfg(feature = "desktop-resize")]
        Resize {
            edges: u8,
            px: i32,
            py: i32,
        },
    }

    pub struct Pointer {
        route: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        buttons: u8,
        grab: Grab,
    }

    pub enum Action {
        Escape(&'static [u8]),
        FocusWindow(&'static [u8]),
        /// DS-1c: a click on the Lens's Spine chip switches to the Lens.
        #[cfg(feature = "desktop-lens")]
        SelectLens(&'static [u8]),
        /// DI-1b: a title-band drag released `(dx, dy)` from its press.
        Move(i32, i32),
        /// DI-1b resize: a drag of the frame's `edges` released `(dx, dy)`
        /// from its press.
        #[cfg(feature = "desktop-resize")]
        Resize(u8, i32, i32),
        /// `desktop-intro`: a press on Home at `(x, y)` (Home's ctx only).
        #[cfg(feature = "desktop-intro")]
        HomePress(usize, usize),
        /// OT-88 A1a: Super+Tab with another client live: the next client
        /// comes to the front (the session loop's `apps::turns` does it).
        #[cfg(feature = "atrium-apps")]
        NextClient(&'static [u8]),
        /// A2: a click on Spine chip `n` (`apps::CHIP_ARTHUR` or an app
        /// chip's `apps::CHIP_APPS + i`); `apps::turns` launches or switches.
        #[cfg(feature = "atrium-apps")]
        Chip(usize),
        /// OT-88 A1b: a press on client `n`'s window, not the focused one:
        /// it is raised and focused (`apps::turns`); the press is consumed.
        #[cfg(feature = "atrium-windows")]
        Raise(usize),
    }

    /// DI-1b: what a held drag is doing, and how far it has gone.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Drag {
        Move(i32, i32),
        #[cfg(feature = "desktop-resize")]
        Resize(u8, i32, i32),
    }

    /// What the current view offers a press (`default()`: nothing — Home).
    #[derive(Default)]
    pub struct Ctx {
        pub client: Rect,
        pub frame: Rect,
        pub spine: Rect,
        /// DI-1b: the title band (a press there drags the window).
        pub title: Rect,
        pub arthur_focused: bool,
        pub activator: Option<Handle>,
        /// DI-1b resize: the window's layout (its resize handles), `None`
        /// while a configure is outstanding (one resize at a time) or when no
        /// window is shown. Moves wait for it too: a move would invalidate
        /// the outstanding size's origin.
        #[cfg(feature = "desktop-resize")]
        pub resize: Option<neo_atrium::Layout>,
        /// DS-1c: Arthur's chip, and the Lens's chip while a Lens is shown
        /// and not already selected (empty otherwise).
        #[cfg(feature = "desktop-lens")]
        pub chip: Rect,
        #[cfg(feature = "desktop-lens")]
        pub lens_chip: Rect,
        /// `desktop-intro`: Home's own press (the hint, the card): every
        /// fresh press is reported as [`Action::HomePress`].
        #[cfg(feature = "desktop-intro")]
        pub home: bool,
        /// A2: the Spine chips a click acts on, by `apps::CHIP_*` index:
        /// Arthur's (only while another client is in front) and the app
        /// chips. Empty in Home's ctx.
        #[cfg(feature = "atrium-apps")]
        pub app_chips: [Rect; 4],
        /// OT-88 A1b: the other shown windows' frames, top first, with their
        /// client index. A press on one (outside the focused window) raises
        /// it and is consumed (THINK §2.4).
        #[cfg(feature = "atrium-windows")]
        pub others: [(Rect, usize); 5],
        #[cfg(feature = "atrium-windows")]
        pub others_len: usize,
    }

    impl Pointer {
        /// OT-22: the route leaf, for a SYS_WAIT_ANY input item.
        #[cfg(feature = "desktop-park")]
        pub fn route(&self) -> Handle {
            self.route
        }

        /// Claim the pointer route; `None` (the ADR-074 route stays) when the
        /// kernel has no `atrium-pointer-forward` or this is not the session
        /// root.
        pub fn claim(screen: Rect) -> Option<Self> {
            match sys_input_pointer_claim(false) {
                Ok(route) => {
                    log(b"DESKTOP pointer route claimed authority=input-system policy=wm\n");
                    Some(Self {
                        route,
                        x: (screen.w / 2) as i32,
                        y: (screen.h / 2) as i32,
                        w: screen.w as i32,
                        h: screen.h as i32,
                        buttons: 0,
                        grab: Grab::None,
                    })
                }
                Err(_) => {
                    log(b"DESKTOP pointer route unavailable route=adr074\n");
                    None
                }
            }
        }

        pub fn position(&self) -> (i32, i32) {
            (self.x, self.y)
        }

        /// OT-66 L2: the screen locked. A press in progress is consumed
        /// until all buttons are up: the rest of it reaches no client.
        #[cfg(feature = "login")]
        pub fn consume_grab(&mut self) {
            if self.grab != Grab::None {
                self.grab = Grab::Consumed;
            }
        }

        /// Replace a spent route. A press in progress is consumed until all
        /// buttons are up (its records died with the old route).
        fn reclaim(&mut self, buttons: u8) {
            match sys_input_pointer_claim(true) {
                Ok(route) => {
                    let old = core::mem::replace(&mut self.route, route);
                    let _ = sys_revoke(old);
                    self.grab = if buttons == 0 {
                        Grab::None
                    } else {
                        Grab::Consumed
                    };
                    log(b"DESKTOP pointer route reclaimed reason=expired\n");
                }
                Err(_) => log(b"DESKTOP pointer route reclaim failed\n"),
            }
        }

        /// DI-1b: while a title-band (or, resize, an edge) drag is held,
        /// which, and how far the pointer is from the press.
        pub fn drag(&self) -> Option<Drag> {
            match self.grab {
                Grab::Move { px, py, .. } => Some(Drag::Move(self.x - px, self.y - py)),
                #[cfg(feature = "desktop-resize")]
                Grab::Resize { edges, px, py } => {
                    Some(Drag::Resize(edges, self.x - px, self.y - py))
                }
                _ => None,
            }
        }

        /// DI-1b: the move cursor over the title band and while dragging it;
        /// (resize) the edge's cursor over a handle and while dragging one.
        pub fn shape(&self, ctx: &Ctx) -> Shape {
            let (x, y) = (self.x as usize, self.y as usize);
            #[cfg(feature = "desktop-resize")]
            {
                if let Some(Drag::Resize(edges, ..)) = self.drag() {
                    return Shape::for_edges(edges);
                }
                let edges = ctx.resize.map_or(0, |l| l.resize_edges(x, y));
                if edges != 0 && self.grab == Grab::None {
                    return Shape::for_edges(edges);
                }
            }
            let over_title = ctx.title.contains(x, y);
            if matches!(self.drag(), Some(Drag::Move(..)))
                || (over_title && self.grab == Grab::None)
            {
                Shape::Move
            } else {
                Shape::Arrow
            }
        }

        /// Drain the route: integrate motion and handle every record exactly
        /// once. Returns whether the cursor moved, and the press's action.
        pub fn poll(&mut self, ctx: &Ctx) -> (bool, Option<Action>) {
            let mut moved = false;
            let mut action = None;
            let mut event = [0u8; INPUT_EVENT_V1_LEN];
            while sys_input_focus_recv(self.route, &mut event) == 0 {
                if event[0] != INPUT_EVENT_POINTER_REC {
                    continue;
                }
                let flags = event[1];
                // The route is spent (Jarvis, #46 RETURN F1): take a fresh one
                // (new handle, new ring) and release the old. Its tag is never
                // valid, so there is nothing to forward or drop.
                if flags & POINTER_ROUTE_EXPIRED != 0 {
                    self.reclaim(flags & 0x1f);
                    continue;
                }
                // A9-C2: a wheel record goes to the window under the pointer
                // (hover, as Wayland's wl_pointer.axis), whatever the grab:
                // Arthur's client gets it at the pointer's local position;
                // anywhere else it is dropped. It moves nothing and changes
                // no button, so it never reaches the press decision below.
                #[cfg(feature = "desktop-wheel")]
                if flags & libneo::POINTER_WHEEL != 0 {
                    let tag = u16::from_le_bytes([event[2], event[3]]);
                    let (x, y) = (self.x as usize, self.y as usize);
                    let target = ctx.activator.filter(|_| ctx.client.contains(x, y));
                    let (lx, ly) = match target {
                        Some(_) => (self.x - ctx.client.x as i32, self.y - ctx.client.y as i32),
                        None => (0, 0),
                    };
                    let r = sys_input_pointer_forward(self.route, tag, target, lx, ly);
                    #[cfg(feature = "desktop-session-boot-test")]
                    log_wheel(
                        i16::from_le_bytes([event[4], event[5]]),
                        target.is_some() && r == 0,
                    );
                    let _ = r;
                    continue;
                }
                // Without the feature a wheel record is still never motion
                // (its `x` is the wheel): drop it, whatever kernel minted it.
                #[cfg(not(feature = "desktop-wheel"))]
                if flags & libneo::POINTER_WHEEL != 0 {
                    let tag = u16::from_le_bytes([event[2], event[3]]);
                    let _ = sys_input_pointer_forward(self.route, tag, None, 0, 0);
                    continue;
                }
                let tag = u16::from_le_bytes([event[2], event[3]]);
                let dx = i16::from_le_bytes([event[4], event[5]]) as i32;
                let dy = i16::from_le_bytes([event[6], event[7]]) as i32;
                if dx != 0 || dy != 0 {
                    self.x = (self.x + dx).clamp(0, self.w - 1);
                    self.y = (self.y + dy).clamp(0, self.h - 1);
                    moved = true;
                }
                let buttons = flags & 0x1f;
                // The press / RESYNC decision (`neo_atrium::pointer_grab`,
                // host-KAT'd): a RESYNC record is never a fresh press, and
                // with a button held it cancels the grab a lost transition
                // left behind (Jarvis, #46 RETURN F2).
                let decision =
                    neo_atrium::pointer_grab::decide(flags, self.buttons, self.grab != Grab::None);
                let pressed = decision.pressed;
                self.buttons = buttons;
                if decision.cancel_grab {
                    self.grab = Grab::Consumed;
                }
                if self.grab == Grab::None && pressed {
                    let (x, y) = (self.x as usize, self.y as usize);
                    // DS-1c boot-test discriminator: where each fresh press
                    // landed (a click that switched nothing is then
                    // self-explaining).
                    #[cfg(all(feature = "desktop-lens", feature = "desktop-session-boot-test"))]
                    log_press(x, y);
                    self.grab = Grab::Consumed;
                    // DI-1b resize: the handles first (the title band's top
                    // rows are the top edge), and nothing — not a move
                    // either — while a configure is outstanding.
                    #[cfg(feature = "desktop-resize")]
                    let (edges, window_free) = match ctx.resize {
                        Some(l) => (l.resize_edges(x, y), true),
                        None => (0, false),
                    };
                    #[cfg(not(feature = "desktop-resize"))]
                    let (edges, window_free) = (0u8, true);
                    if edges != 0 {
                        #[cfg(feature = "desktop-resize")]
                        {
                            self.grab = Grab::Resize {
                                edges,
                                px: self.x,
                                py: self.y,
                            };
                        }
                    } else if ctx.title.contains(x, y) {
                        if window_free {
                            self.grab = Grab::Move {
                                px: self.x,
                                py: self.y,
                                #[cfg(feature = "atrium-windows")]
                                of: ctx.activator,
                            };
                        }
                    } else if let (true, true, true, Some(target)) = (
                        window_free,
                        ctx.client.contains(x, y),
                        ctx.arthur_focused,
                        ctx.activator,
                    ) {
                        // (Resize AAG: not while a configure is outstanding:
                        // the size and origin pinned here would go stale when
                        // the ack lands mid-press.)
                        self.grab = Grab::Client {
                            ox: ctx.client.x as i32,
                            oy: ctx.client.y as i32,
                            cw: ctx.client.w as i32,
                            ch: ctx.client.h as i32,
                            target,
                        };
                    } else if let Some(chip) = chip_action(ctx, x, y) {
                        action = Some(chip);
                    } else if let Some(index) = other_window_at(ctx, x, y) {
                        // A1b: the focusing click goes to no client (§2.4).
                        action = raise(index);
                        self.grab = Grab::Consumed;
                    } else if ctx.frame.contains(x, y) && !ctx.arthur_focused {
                        action = Some(Action::FocusWindow(b"click"));
                    } else if ctx.spine.contains(x, y) && ctx.arthur_focused {
                        action = Some(Action::Escape(b"click"));
                    }
                    // Home's ctx holds no window, chips or Spine: nothing
                    // above matched, and the press is Home's.
                    #[cfg(feature = "desktop-intro")]
                    if ctx.home {
                        action = Some(Action::HomePress(x, y));
                    }
                }
                // PR #15 review item 4: a client grab routes only to the
                // client in front now. If the front changed under it (a
                // switch, or its client ended), the rest of the press is
                // consumed: it reaches no client, the old one least of all.
                // (Escaped, the keyboard is the WM's: no client is in front.)
                #[cfg(feature = "atrium-apps")]
                if let Grab::Client { target, .. } = self.grab
                    && ctx.activator != Some(target)
                {
                    self.grab = Grab::Consumed;
                    #[cfg(feature = "desktop-session-boot-test")]
                    log(b"DESKTOP pointer grab consumed reason=front-changed\n");
                }
                // A1b (relay 668 item 5): the same for a title-band drag.
                #[cfg(feature = "atrium-windows")]
                if let Grab::Move { of, .. } = self.grab
                    && ctx.activator != of
                {
                    self.grab = Grab::Consumed;
                    #[cfg(feature = "desktop-session-boot-test")]
                    log(b"DESKTOP pointer grab reset kind=move reason=front-changed\n");
                }
                match self.grab {
                    Grab::Client {
                        ox,
                        oy,
                        cw,
                        ch,
                        target,
                    } => {
                        // Clamped to the client surface: a grab dragged off
                        // the window must not hand the client its screen
                        // position (`-client.x` at the screen edge) now that
                        // the user chooses where the window is (DI-1b AAG).
                        let lx = (self.x - ox).clamp(0, cw - 1);
                        let ly = (self.y - oy).clamp(0, ch - 1);
                        let r = sys_input_pointer_forward(self.route, tag, Some(target), lx, ly);
                        #[cfg(feature = "desktop-session-boot-test")]
                        if r == 0 && pressed {
                            log_forward(lx, ly);
                        }
                        let _ = r;
                    }
                    _ => {
                        let _ = sys_input_pointer_forward(self.route, tag, None, 0, 0);
                    }
                }
                // All buttons up (a plain or a RESYNC record) ends the grab;
                // a title-band drag ends by moving the window (or, held
                // still on an unfocused window, by focusing it).
                if decision.release {
                    let released = match self.drag() {
                        Some(Drag::Move(dx, dy)) if (dx, dy) != (0, 0) => {
                            Some(Action::Move(dx, dy))
                        }
                        #[cfg(feature = "desktop-resize")]
                        Some(Drag::Resize(edges, dx, dy)) if (dx, dy) != (0, 0) => {
                            Some(Action::Resize(edges, dx, dy))
                        }
                        Some(_) if !ctx.arthur_focused => Some(Action::FocusWindow(b"click")),
                        _ => None,
                    };
                    action = released.or(action);
                    self.grab = Grab::None;
                }
                // A move changes every rectangle `ctx` holds: leave the rest
                // of the queue for the next tick, which hit-tests it against
                // the moved window (DI-1b AAG). A resize request does too
                // (the next tick sees the outstanding configure).
                #[cfg(feature = "desktop-resize")]
                let changes_window = matches!(action, Some(Action::Move(..) | Action::Resize(..)));
                #[cfg(not(feature = "desktop-resize"))]
                let changes_window = matches!(action, Some(Action::Move(..)));
                if changes_window {
                    break;
                }
            }
            (moved, action)
        }
    }

    /// A1b: the window a press lands on, if it is another shown window than
    /// the focused one: the top frame holding `(x, y)`, outside the focused
    /// window's own frame (which is on top of every other).
    #[cfg(feature = "atrium-windows")]
    fn other_window_at(ctx: &Ctx, x: usize, y: usize) -> Option<usize> {
        if ctx.frame.contains(x, y) {
            return None;
        }
        ctx.others[..ctx.others_len]
            .iter()
            .find(|(frame, _)| frame.contains(x, y))
            .map(|&(_, index)| index)
    }

    #[cfg(not(feature = "atrium-windows"))]
    fn other_window_at(_ctx: &Ctx, _x: usize, _y: usize) -> Option<core::convert::Infallible> {
        None
    }

    #[cfg(feature = "atrium-windows")]
    fn raise(index: usize) -> Option<Action> {
        Some(Action::Raise(index))
    }

    #[cfg(not(feature = "atrium-windows"))]
    fn raise(never: core::convert::Infallible) -> Option<Action> {
        match never {}
    }

    /// DS-1c: a press on a Spine chip switches: the Lens's chip to the Lens,
    /// Arthur's chip (while it does not hold the keyboard) back to Arthur.
    #[cfg(feature = "desktop-lens")]
    fn chip_action(ctx: &Ctx, x: usize, y: usize) -> Option<Action> {
        #[cfg(feature = "atrium-apps")]
        if let Some(chip) = app_chip_at(ctx, x, y) {
            return Some(chip);
        }
        if ctx.lens_chip.contains(x, y) {
            return Some(Action::SelectLens(b"click"));
        }
        if ctx.chip.contains(x, y) && !ctx.arthur_focused {
            return Some(Action::FocusWindow(b"click"));
        }
        None
    }

    #[cfg(not(feature = "desktop-lens"))]
    fn chip_action(_ctx: &Ctx, _x: usize, _y: usize) -> Option<Action> {
        #[cfg(feature = "atrium-apps")]
        if let Some(chip) = app_chip_at(_ctx, _x, _y) {
            return Some(chip);
        }
        None
    }

    /// A2: a press on Arthur's chip while another client is in front, or on
    /// an app chip (empty rects in Home's ctx).
    #[cfg(feature = "atrium-apps")]
    fn app_chip_at(ctx: &Ctx, x: usize, y: usize) -> Option<Action> {
        ctx.app_chips
            .iter()
            .position(|r| r.contains(x, y))
            .map(Action::Chip)
    }

    /// A2 (`login_switch_lock`): the SAK latch is left untaken until this
    /// time, so Super+Tab and Super+L typed in it come out of one take, the
    /// case where a switch would be due in the turn the lock engages.
    #[cfg(feature = "lock-switch-test")]
    static SAK_HOLD_UNTIL: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    #[cfg(feature = "lock-switch-test")]
    const SAK_HOLD_NS: u64 = 2_000_000_000;

    /// The first launch to the front starts the hold (once).
    #[cfg(feature = "lock-switch-test")]
    pub fn hold_sak() {
        use core::sync::atomic::Ordering;
        let until = super::monotonic_ns().saturating_add(SAK_HOLD_NS);
        if SAK_HOLD_UNTIL
            .compare_exchange(0, until, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            super::Line::new()
                .s(b"DESKTOP apps sak hold ms=")
                .n(SAK_HOLD_NS / 1_000_000)
                .s(b"\n")
                .emit();
        }
    }

    #[cfg(feature = "lock-switch-test")]
    fn sak_held() -> bool {
        let until = SAK_HOLD_UNTIL.load(core::sync::atomic::Ordering::Acquire);
        until != 0 && super::monotonic_ns() < until
    }

    /// The SAK latch: Super+Escape / Super+Space escape to the Spine;
    /// Super+Tab toggles.
    pub fn take_sak(arthur_focused: bool) -> Option<Action> {
        #[cfg(feature = "lock-switch-test")]
        if sak_held() {
            return None;
        }
        // OT-66 L2 and OT-127 I1a: the take notes Super+L, the activity bit
        // (the idle time) and Super+G.
        let pending = super::sak_latch::take();
        if pending <= 0 {
            return None;
        }
        let pending = pending as u8;
        if arthur_focused && pending & (SAK_ESCAPE | SAK_SPACE) != 0 {
            return Some(Action::Escape(b"sak"));
        }
        #[cfg(feature = "atrium-apps")]
        if arthur_focused && pending & SAK_TAB != 0 && super::apps::cycle_enabled() {
            return Some(Action::NextClient(b"sak-tab"));
        }
        if pending & SAK_TAB != 0 {
            return Some(if arthur_focused {
                Action::Escape(b"sak-tab")
            } else {
                Action::FocusWindow(b"sak-tab")
            });
        }
        None
    }

    /// The sprite's rectangle with its hotspot at `at`, clipped to the
    /// screen.
    pub fn sprite_rect(at: (i32, i32), shape: Shape, screen: Rect) -> Rect {
        let (w, h, hx, hy) = shape.geometry();
        let (x0, y0) = (at.0 - hx, at.1 - hy);
        let (x1, y1) = (x0 + w as i32, y0 + h as i32);
        let (x0, y0) = (x0.max(0) as usize, y0.max(0) as usize);
        let (x1, y1) = (x1.max(0) as usize, y1.max(0) as usize);
        if x1 <= x0 || y1 <= y0 {
            return Rect::default();
        }
        Rect::new(x0, y0, x1 - x0, y1 - y0).intersect(&screen)
    }

    /// Overlay `shape` with its hotspot at `at`, only inside `clip` (the
    /// region just recomposed and about to be committed).
    pub fn draw(out: &mut [u32], stride: usize, at: (i32, i32), shape: Shape, clip: Rect) {
        let (w, h, hx, hy) = shape.geometry();
        for row in 0..h {
            for col in 0..w {
                let (x, y) = (at.0 - hx + col as i32, at.1 - hy + row as i32);
                if x < 0 || y < 0 || !clip.contains(x as usize, y as usize) {
                    continue;
                }
                let px = match shape.cell(col, row) {
                    b'#' => FILL,
                    b'.' => OUTLINE,
                    _ => continue,
                };
                out[y as usize * stride + x as usize] = px;
            }
        }
    }

    /// DI-1b: the drag outline (where the frame would land), only inside
    /// `clip`.
    pub fn draw_outline(out: &mut [u32], stride: usize, frame: Rect, clip: Rect) {
        for edge in outline_edges(frame) {
            let r = edge.intersect(&clip);
            for y in r.y..r.y + r.h {
                for x in r.x..r.x + r.w {
                    out[y * stride + x] = DRAG_OUTLINE;
                }
            }
        }
    }

    /// The outline's four edges (top, bottom, left, right): the only pixels
    /// it covers, so the only ones a drag frame must recompose (F7).
    pub fn outline_edges(frame: Rect) -> [Rect; 4] {
        [
            Rect::new(frame.x, frame.y, frame.w, DRAG_OUTLINE_W),
            Rect::new(
                frame.x,
                frame.y + frame.h - DRAG_OUTLINE_W,
                frame.w,
                DRAG_OUTLINE_W,
            ),
            Rect::new(frame.x, frame.y, DRAG_OUTLINE_W, frame.h),
            Rect::new(
                frame.x + frame.w - DRAG_OUTLINE_W,
                frame.y,
                DRAG_OUTLINE_W,
                frame.h,
            ),
        ]
    }

    /// Apply an escape or refocus: the keyboard moves between Arthur and
    /// the WM's own focus (the Spine), and the window's focus light follows.
    /// Both run `HANDOFF` (Chad DS-1a F1). The escape discards what Home's
    /// queue held. The refocus discards nothing: an escape is not a turn
    /// boundary for Arthur, whose window and session stay; keys typed to it
    /// before the SAK are its own, and keys typed while escaped went to the
    /// WM's focus, never to Arthur.
    pub fn apply(
        scene: &mut Scene,
        action: Action,
        arthur: Handle,
        wm_focus: &home::HomeFocus,
        escaped: &mut bool,
    ) -> Result<(), i32> {
        // DS-1c: selecting the Lens is an escape (the keyboard goes to the
        // WM's own focus; the Lens holds none) that also lights its chip.
        // Every escape and refocus sets the selection, so none can leave a
        // stale one behind.
        let (activator, code, to_window, lens_sel, prefix, via): (_, _, _, _, &[u8], _) =
            match action {
                Action::Move(dx, dy) => return scene.move_window(dx, dy),
                #[cfg(feature = "desktop-resize")]
                Action::Resize(edges, dx, dy) => return scene.request_resize(edges, dx, dy),
                Action::Escape(via) => (
                    wm_focus.activator,
                    80,
                    false,
                    false,
                    b"DESKTOP pointer escape focus=spine via=",
                    via,
                ),
                Action::FocusWindow(via) => (
                    arthur,
                    81,
                    true,
                    false,
                    b"DESKTOP pointer focus client=arthur via=",
                    via,
                ),
                #[cfg(feature = "desktop-lens")]
                Action::SelectLens(via) => (wm_focus.activator, 82, false, true, b"", via),
                // Only Home's ctx reports these (`intro::pointer_tick`).
                #[cfg(feature = "desktop-intro")]
                Action::HomePress(..) => return Ok(()),
                #[cfg(feature = "atrium-apps")]
                Action::NextClient(via) => {
                    scene.next_client = Some(via);
                    return Ok(());
                }
                #[cfg(feature = "atrium-apps")]
                Action::Chip(chip) => {
                    scene.chip_click = Some(chip);
                    return Ok(());
                }
                #[cfg(feature = "atrium-windows")]
                Action::Raise(index) => {
                    scene.window_click = Some(index);
                    return Ok(());
                }
            };
        hand_over(
            &mut Steps {
                swap: || home::swap_to(activator, code),
                discard: || {
                    if !to_window {
                        home::discard_queued(wm_focus, b"escape");
                    }
                    Ok(())
                },
                present: || {
                    *escaped = !to_window;
                    #[cfg(feature = "desktop-lens")]
                    scene.select_lens(lens_sel);
                    scene.set_focused(to_window);
                    if !lens_sel {
                        log_action(prefix, via);
                    }
                    scene.focus_transition(true)?;
                    // Logged once on screen: the switch is what was presented.
                    #[cfg(feature = "desktop-lens")]
                    if lens_sel {
                        let at = scene.pointer.as_ref().map_or((0, 0), |p| p.position());
                        log_select(via, at);
                    }
                    Ok(())
                },
            },
            &HANDOFF,
        )
    }

    /// While escaped, the WM's own focus holds the keyboard: Enter gives it
    /// back to the window; every other key is the WM's to ignore.
    pub fn escaped_keys(wm_events: Handle) -> Option<Action> {
        let mut event = [0u8; INPUT_EVENT_V1_LEN];
        loop {
            match sys_input_focus_recv(wm_events, &mut event) {
                0 => {
                    if neo_atrium::keys::decode(event) == Some(neo_atrium::keys::Key::Enter) {
                        return Some(Action::FocusWindow(b"enter"));
                    }
                }
                EAGAIN => return None,
                _ => return None,
            }
        }
    }

    #[cfg(all(feature = "desktop-lens", feature = "desktop-session-boot-test"))]
    fn log_press(x: usize, y: usize) {
        super::Line::new()
            .s(b"DESKTOP pointer press at=")
            .n(x as u64)
            .s(b",")
            .n(y as u64)
            .s(b"\n")
            .emit();
    }

    #[cfg(feature = "desktop-lens")]
    fn log_select(via: &[u8], at: (i32, i32)) {
        super::Line::new()
            .s(b"DESKTOP pointer select target=lens via=")
            .s(via)
            .s(b" at=")
            .n(at.0.max(0) as u64)
            .s(b",")
            .n(at.1.max(0) as u64)
            .s(b"\n")
            .emit();
    }

    fn log_action(prefix: &[u8], via: &[u8]) {
        super::Line::new().s(prefix).s(via).s(b"\n").emit();
    }

    /// A9-C2 boot-test witness: each wheel record, and whether it reached
    /// Arthur (the pointer over its client) or was dropped.
    #[cfg(all(feature = "desktop-wheel", feature = "desktop-session-boot-test"))]
    fn log_wheel(wheel: i16, to_arthur: bool) {
        super::Line::new()
            .s(b"DESKTOP pointer wheel=")
            .i(i64::from(wheel))
            .s(if to_arthur {
                b" to=arthur\n"
            } else {
                b" to=none\n"
            })
            .emit();
    }

    /// Boot-test only: production never logs where the user clicks.
    #[cfg(feature = "desktop-session-boot-test")]
    fn log_forward(x: i32, y: i32) {
        super::Line::new()
            .s(b"DESKTOP pointer forward client=arthur phase=down local=")
            .n(x.max(0) as u64)
            .s(b",")
            .n(y.max(0) as u64)
            .s(b"\n")
            .emit();
    }
}

/// DS-1c: the Lens — a read-only directory instrument bloomed from Arthur's
/// `ListDir` action, served by the broker inside Arthur's `OP_LAUNCH` (Arthur
/// is blocked on the reply, so strict alternation holds). Its authority is
/// what it is spawned with: its session channel and one directory handle
/// opened `LOOKUP | READDIR`. It commits once and then waits, static, until
/// the session ends; the WM composites that frame beside Arthur's window.
#[cfg(feature = "desktop-lens")]
mod lens {
    use super::{
        Plane, Rect, Scene, SharedPixels, grant_surface, home, log, recv_request, send_reply,
    };
    use libneo::atrium_launch::{LENS_HEIGHT, LENS_NAMESPACE, LENS_WIDTH};
    use libneo::atrium_protocol::{
        OP_COMMIT, OP_CREATE_SURFACE, OP_IMPORT_ATTACH_BUFFER, ROLE_TEXT, Request, SurfaceRegistry,
    };
    use libneo::{
        ATRIUM_COMMIT, ATRIUM_MAP_WRITE, ATRIUM_QUERY, CapRights, FORMAT_XRGB8888_LE, FileRights,
        Handle, OPEN_ROOT_TEMPORARY, ProcessHandle, encode_buffer_desc, meta_rights,
        sys_buffer_create, sys_buffer_map, sys_chan_create, sys_channel_close, sys_close, sys_kill,
        sys_open, sys_spawn, sys_wait,
    };
    use libneo::{EAGAIN, INPUT_EVENT_V1_LEN, sys_input_focus_recv};
    use neo_atrium::keys::Key;
    use neo_atrium::motion::Kind;

    const W: usize = LENS_WIDTH as usize;
    const H: usize = LENS_HEIGHT as usize;
    const SURFACE_CAP_PROVENANCE: u64 = 0x4C45_4E53_5355_0001;
    /// The Lens's buffer provenance (`neo-worker` `lens.rs`).
    const BUFFER_CAP_PROVENANCE: u64 = 0x4C45_4E53_4255_0001;
    /// The directory the Lens is lent (DS-1c: the temporary root).
    const PATH: &str = "/";
    // The scene lays the Lens out at the size its client draws.
    const _: () = assert!(W == neo_atrium::layout::LENS_W && H == super::CLIENT_H);

    /// The WM's handles on a live Lens, released by [`end`].
    pub struct LensSession {
        session: Handle,
        session_client: Handle,
        surface: Handle,
        surface_client: Handle,
        process: ProcessHandle,
    }

    impl LensSession {
        /// Close everything but `session`, which the caller closes first
        /// (that is what wakes a live Lens with `EPIPE`). Chad DS-1c F1: the
        /// process handle is a capability, not a channel (`SYS_CLOSE` refuses
        /// it): revoked, it leaves the WM's table. A slot never filled
        /// (`u32::MAX`) is skipped.
        fn release(&self) {
            for handle in [self.session_client, self.surface, self.surface_client] {
                if handle.0 != u32::MAX {
                    let _ = sys_channel_close(handle);
                }
            }
            let _ = libneo::sys_revoke(Handle(self.process.0));
        }
    }

    /// Chad DS-1c F1 discriminator (boot test): the first
    /// [`FAILED_ATTEMPTS`](leak_check::FAILED_ATTEMPTS) blooms fail late, and
    /// before the next one the WM's handle table and mappings must be exactly
    /// where they were before the first: a probe channel pair lands in the
    /// same (first-free) slots, and a probe mapping lands exactly one probe
    /// stride past the baseline's (the mmap cursor never reuses an address,
    /// so any mapping made in between would push it further).
    #[cfg(feature = "desktop-lens-fault-test")]
    pub mod leak_check {
        use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
        use libneo::{
            FORMAT_XRGB8888_LE, Handle, encode_buffer_desc, sys_buffer_create, sys_buffer_map,
            sys_chan_create, sys_channel_close,
        };

        pub const FAILED_ATTEMPTS: u32 = 2;
        static PROBE: AtomicU32 = AtomicU32::new(u32::MAX);
        static SLOTS: AtomicU64 = AtomicU64::new(0);
        static VA: AtomicU64 = AtomicU64::new(0);
        static STRIDE: AtomicU64 = AtomicU64::new(0);

        /// The first `2 * PAIRS` free handle slots (FNV-1a over their
        /// indices). A bloom holds ~8 handles at once, so a handle it leaked
        /// sits among these lowest free slots once the rest are closed —
        /// first-free allocation would hand that slot to a probe otherwise.
        fn slots() -> u64 {
            const PAIRS: usize = 16;
            let mut pairs = [(Handle(u32::MAX), Handle(u32::MAX)); PAIRS];
            let mut hash = 0xcbf2_9ce4_8422_2325u64;
            for pair in pairs.iter_mut() {
                let Ok((a, b)) = sys_chan_create() else {
                    hash = u64::MAX;
                    break;
                };
                *pair = (a, b);
                for index in [a.0, b.0] {
                    hash = (hash ^ u64::from(index)).wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
            for (a, b) in pairs {
                if a.0 != u32::MAX {
                    let _ = sys_channel_close(a);
                    let _ = sys_channel_close(b);
                }
            }
            hash
        }

        fn map_probe() -> u64 {
            sys_buffer_map(Handle(PROBE.load(Relaxed)), 1).map_or(0, |va| va as u64)
        }

        pub fn at_attempt(attempt: u32) {
            if attempt == 1 {
                let desc = encode_buffer_desc(32, 32, 128, FORMAT_XRGB8888_LE, 4096);
                if let Ok(probe) = sys_buffer_create(&desc) {
                    PROBE.store(probe.0, Relaxed);
                }
                SLOTS.store(slots(), Relaxed);
                let first = map_probe();
                let second = map_probe();
                STRIDE.store(second.wrapping_sub(first), Relaxed);
                VA.store(second, Relaxed);
            } else if attempt == FAILED_ATTEMPTS + 1 {
                let handles_leaked = u64::from(slots() != SLOTS.load(Relaxed));
                let va = map_probe();
                let stride = STRIDE.load(Relaxed).max(1);
                let maps_leaked = va
                    .wrapping_sub(VA.load(Relaxed))
                    .checked_div(stride)
                    .map_or(u64::MAX, |n| n.wrapping_sub(1));
                super::super::Line::new()
                    .s(b"DESKTOP lens leak-check failed_blooms=")
                    .n(u64::from(FAILED_ATTEMPTS))
                    .s(b" handles_leaked=")
                    .n(handles_leaked)
                    .s(b" maps_leaked=")
                    .n(maps_leaked)
                    .s(b"\n")
                    .emit();
            }
        }
    }

    /// One client session's Lens: the live one, and its attempt budget.
    #[derive(Default)]
    pub struct Slot {
        pub session: Option<LensSession>,
        pub attempts: libneo::atrium_launch::LensAttempts,
    }

    /// Chad DS-1c F1: what the WM keeps for every Lens, made at the first
    /// bloom and never again: the buffer it lends each Lens (it keeps the
    /// handle; each Lens's derived handle and mapping go with its process),
    /// its one read-only mapping, and the WM's copy plane.
    pub struct LensStore {
        buffer: Handle,
        shared: SharedPixels,
        pub copy: Plane,
        poisoned: bool,
    }

    impl LensStore {
        /// Made once, with the WM's other planes (AAG: never retried, so a
        /// failure here cannot leak a mapping per attempt).
        pub fn new() -> Result<Self, i32> {
            let desc = encode_buffer_desc(
                LENS_WIDTH,
                LENS_HEIGHT,
                LENS_WIDTH * 4,
                FORMAT_XRGB8888_LE,
                (W * H * 4) as u64,
            );
            let buffer = sys_buffer_create(&desc).map_err(|_| 108)?;
            // Read-only: the WM never writes the pixels it lends.
            let pixels = sys_buffer_map(buffer, 1).map_err(|_| 109)? as *const u32;
            // SAFETY: the RO mapping covers the descriptor just created
            // (exactly W * H tightly packed pixels) and is kept for the life
            // of the WM. A Lens writes the pages while it lives, so they are
            // read only through `SharedPixels` (S1-F2).
            let shared = unsafe { SharedPixels::new(pixels, W, H) };
            let (_copy_handle, copy) = Plane::create(W, H).map_err(|c| 120 + c)?;
            Ok(Self {
                buffer,
                shared,
                copy,
                poisoned: false,
            })
        }
    }

    fn store(scene: &mut Scene) -> Result<&LensStore, i32> {
        match scene.lens.as_ref() {
            Some(store) if !store.poisoned => Ok(store),
            _ => Err(108),
        }
    }

    /// AAG: a Lens the WM could not reap may still hold the lent buffer
    /// writable; no later Lens is lent it (every later bloom is refused).
    /// `ESRCH` is reaped: a killed process leaves the table at once (with
    /// no exit code to collect).
    fn reaped(scene: &mut Scene, exit: Result<i32, i64>) -> i64 {
        if matches!(exit, Err(e) if e != libneo::ESRCH)
            && let Some(store) = scene.lens.as_mut()
        {
            store.poisoned = true;
        }
        exit.map_or(-1, i64::from)
    }

    /// Spawn the Lens, serve its create → import → first commit, and show
    /// it. On any failure the Lens is killed and nothing is shown.
    pub fn bloom(scene: &mut Scene, attempt: u32) -> Result<LensSession, i32> {
        if scene.chrome.layout.lens.is_none() {
            return Err(90);
        }
        store(scene)?;
        #[cfg(feature = "desktop-lens-fault-test")]
        leak_check::at_attempt(attempt);
        let (session, session_client) = sys_chan_create().map_err(|_| 91)?;
        let dir = match sys_open(
            PATH,
            OPEN_ROOT_TEMPORARY,
            FileRights::LOOKUP.union(FileRights::READDIR),
        ) {
            Ok(dir) => dir,
            Err(_) => {
                let _ = sys_channel_close(session);
                let _ = sys_channel_close(session_client);
                return Err(92);
            }
        };
        // File I/O reserves fd 1 (stdout) for file caps, so the directory
        // goes at index 2 behind a placeholder channel, closed once spawned.
        let Ok((slot_peer, slot)) = sys_chan_create() else {
            let _ = sys_close(dir);
            let _ = sys_channel_close(session);
            let _ = sys_channel_close(session_client);
            return Err(92);
        };
        let spawned = sys_spawn("worker", &[session_client, slot, Handle(dir.0)]);
        // The Lens holds its own copy; the WM keeps none.
        let _ = sys_close(dir);
        let _ = sys_channel_close(slot_peer);
        let _ = sys_channel_close(slot);
        let process = match spawned {
            Ok((_pid, process)) => process,
            Err(_) => {
                let _ = sys_channel_close(session);
                let _ = sys_channel_close(session_client);
                return Err(93);
            }
        };
        let mut lens = LensSession {
            session,
            session_client,
            surface: Handle(u32::MAX),
            surface_client: Handle(u32::MAX),
            process,
        };
        match serve(scene, &mut lens, attempt) {
            Ok(()) => {
                log(b"DESKTOP lens bloomed path=/ rights=lookup,readdir focus=none\n");
                Ok(lens)
            }
            Err(code) => {
                // The Lens may already have exited (its own failure code, the
                // discriminator for a failed bloom); else it is killed.
                let _ = sys_kill(lens.process);
                let exit = reaped(scene, sys_wait(lens.process, 0));
                let _ = sys_channel_close(lens.session);
                lens.release();
                log_failure(code, exit);
                Err(code)
            }
        }
    }

    /// DL-1: `DESKTOP lens slide from=X,Y to=X,Y lens_at=X,Y` (boot test):
    /// the window was moved so the Lens fits beside it.
    #[cfg(feature = "desktop-resize")]
    pub fn log_slide(from: (usize, usize), layout: &neo_atrium::Layout) {
        #[cfg(feature = "desktop-session-boot-test")]
        {
            let at = layout.lens.map_or((0, 0), |l| (l.frame.x, l.frame.y));
            super::Line::new()
                .s(b"DESKTOP lens slide from=")
                .n(from.0 as u64)
                .s(b",")
                .n(from.1 as u64)
                .s(b" to=")
                .n(layout.frame.x as u64)
                .s(b",")
                .n(layout.frame.y as u64)
                .s(b" lens_at=")
                .n(at.0 as u64)
                .s(b",")
                .n(at.1 as u64)
                .s(b"\n")
                .emit();
        }
        #[cfg(not(feature = "desktop-session-boot-test"))]
        let _ = (from, layout);
    }

    fn log_failure(stage: i32, exit: i64) {
        super::Line::new()
            .s(b"DESKTOP lens failed stage=")
            .i(i64::from(stage))
            .s(b" lens_exit=")
            .i(exit)
            .s(b"\n")
            .emit();
    }

    fn serve(scene: &mut Scene, lens: &mut LensSession, attempt: u32) -> Result<(), i32> {
        let screen = scene.chrome.layout.screen;
        let mut registry = SurfaceRegistry::new(LENS_NAMESPACE, screen.w as u32, screen.h as u32);
        let (create_header, create) = match recv_request(lens.session) {
            Ok((header, Request::Create(create)))
                if create.role == ROLE_TEXT
                    && create.width == LENS_WIDTH
                    && create.height == LENS_HEIGHT =>
            {
                (header, create)
            }
            _ => return Err(94),
        };
        let (surface, surface_client) = sys_chan_create().map_err(|_| 95)?;
        lens.surface = surface;
        lens.surface_client = surface_client;
        let identity = registry
            .create(create, SURFACE_CAP_PROVENANCE)
            .map_err(|_| 96)?;
        if !send_reply(
            lens.session,
            OP_CREATE_SURFACE,
            create_header.request_id,
            identity,
        ) || !grant_surface(lens.session, surface_client)
        {
            return Err(97);
        }
        // Chad DS-1c F1: lend the WM's own Lens buffer (O / R / grant / A on
        // the surface channel): write, query and commit, never grant onward.
        let buffer = store(scene)?.buffer;
        let lent = CapRights::new(
            meta_rights::USE,
            ATRIUM_MAP_WRITE | ATRIUM_QUERY | ATRIUM_COMMIT,
        );
        if !super::grant_over(surface, buffer, lent) {
            return Err(99);
        }
        let (import_header, import) = match recv_request(surface) {
            Ok((header, Request::ImportAttach(import))) => (header, import),
            _ => return Err(98),
        };
        if registry
            .import_attach_on_channel(
                import,
                identity.surface_cap_provenance,
                BUFFER_CAP_PROVENANCE,
            )
            .is_err()
            || !send_reply(
                surface,
                OP_IMPORT_ATTACH_BUFFER,
                import_header.request_id,
                identity,
            )
        {
            return Err(114);
        }
        let (commit_header, commit) = match recv_request(surface) {
            Ok((header, Request::Commit(commit))) => (header, commit),
            _ => return Err(115),
        };
        registry
            .commit_on_channel(commit, identity.surface_cap_provenance)
            .map_err(|_| 116)?;
        // Boot test (Chad DS-1c F1 discriminator): the first attempts fail
        // here, as late as a bloom can — the Lens has drawn and committed.
        #[cfg(feature = "desktop-lens-fault-test")]
        if attempt <= leak_check::FAILED_ATTEMPTS {
            return Err(130);
        }
        #[cfg(not(feature = "desktop-lens-fault-test"))]
        let _ = attempt;
        let store = scene.lens.as_mut().ok_or(108)?;
        store
            .shared
            .snapshot(Rect::new(0, 0, W, H), store.copy.slice_mut());
        scene.show_lens(true)?;
        if !send_reply(surface, OP_COMMIT, commit_header.request_id, identity) {
            scene.show_lens(false)?;
            return Err(117);
        }
        Ok(())
    }

    /// End the Lens with its session: hide it, close its session channel
    /// (it sees `EPIPE` and exits) and reap it. A Lens that had already
    /// failed is logged, never fatal: an instrument's fault must not take
    /// the shell down. Only a failed present (fatal everywhere) is an error.
    pub fn end(scene: &mut Scene, lens: LensSession) -> Result<(), i32> {
        // OT-127 I0: the Lens's Workfield ends with it.
        #[cfg(feature = "desktop-workfield")]
        super::workfield::closed(scene)?;
        scene.show_lens(false)?;
        let _ = sys_channel_close(lens.session);
        let exit = reaped(scene, sys_wait(lens.process, 0));
        lens.release();
        match exit {
            0 => log(b"DESKTOP lens ended exit=0\n"),
            other => log_failure(118, other),
        }
        Ok(())
    }

    /// Jarvis #133 re-check (2): a Lens that died on its own (killed, or it
    /// failed after its bloom) is noticed here, polled without waiting: it
    /// leaves its Workfield (Arthur keeps his, with his tether), it is
    /// hidden, and what the WM held of it is released, as [`end`] does for
    /// a Lens ended with its session. Returns whether it died.
    pub fn watch(scene: &mut Scene, slot: &mut Slot) -> Result<bool, i32> {
        let Some(live) = slot.session.as_ref() else {
            return Ok(false);
        };
        let exit = match sys_wait(live.process, libneo::WAIT_FLAG_WNOHANG) {
            Err(libneo::EAGAIN) => return Ok(false),
            exit => exit,
        };
        let lens = slot.session.take().expect("checked above");
        let code = reaped(scene, exit);
        #[cfg(feature = "desktop-workfield")]
        super::workfield::released(scene, neo_atrium::workfield::Surface::Lens)?;
        scene.show_lens(false)?;
        let _ = sys_channel_close(lens.session);
        lens.release();
        super::Line::new()
            .s(b"DESKTOP lens died exit=")
            .i(code)
            .s(b" wait=")
            .i(match exit {
                Ok(code) => i64::from(code),
                Err(e) => e,
            })
            .s(b"\n")
            .emit();
        Ok(true)
    }

    /// `desktop-workfield-death-test`: kill the Lens just shown, as a fault
    /// of its own would end it; [`watch`] must notice.
    #[cfg(any(
        feature = "desktop-workfield-death-test",
        feature = "desktop-spring-kill-test"
    ))]
    pub fn kill_for_test(slot: &Slot) {
        if let Some(live) = slot.session.as_ref() {
            let _ = sys_kill(live.process);
            log(b"DESKTOP lens killed by=test\n");
        }
    }

    /// Read Home's choice while Arthur is held. When it is the Lens's chip,
    /// switch to the Lens: the window view with Arthur unfocused (still
    /// held) and the Lens's chip lit, the keyboard on the WM's own focus.
    /// Tab or Enter switches to Arthur (returns the empty intent: resume);
    /// Esc goes back to Home.
    pub fn choose(
        scene: &mut Scene,
        focus: &home::HomeFocus,
    ) -> Result<neo_atrium::keys::Line<{ home::MAX_INTENT }>, i32> {
        loop {
            let intent = home::read_intent(scene, focus)?;
            // Only Enter on the Lens's chip (the empty intent) switches to the
            // Lens; a typed intent always goes to Arthur (AAG: never lose it
            // to a stale selection).
            if !intent.is_empty() || !scene.chrome.lens_selected() {
                return Ok(intent);
            }
            if view(scene, focus)? {
                return Ok(neo_atrium::keys::Line::default());
            }
            home::hold(scene, focus)?;
        }
    }

    /// The Lens view; `Ok(true)`: on to Arthur, `Ok(false)`: back to Home.
    fn view(scene: &mut Scene, focus: &home::HomeFocus) -> Result<bool, i32> {
        scene.show_window();
        scene.view_transition(Kind::View, true)?;
        #[cfg(feature = "desktop-session-boot-test")]
        {
            let clients = [
                scene.geo.client,
                scene
                    .chrome
                    .layout
                    .lens
                    .map(|l| super::wm_rect(l.client))
                    .unwrap_or_default(),
            ];
            home::log_stale_outside(scene, b"lens", &clients);
            home::log_residue(scene, neo_atrium::View::Window { focused: false }, b"lens");
        }
        log(b"DESKTOP lens view shown selected=lens via=chip focus=wm-home\n");
        loop {
            // OT-66 L2: locked, the WM's focus is the lock screen's.
            #[cfg(feature = "login")]
            if super::lock::service(scene)? {
                continue;
            }
            let mut event = [0u8; INPUT_EVENT_V1_LEN];
            match sys_input_focus_recv(focus.events, &mut event) {
                0 => {}
                EAGAIN => {
                    #[cfg(feature = "desktop-pointer")]
                    scene.pointer_idle();
                    // OT-22: park on the WM's focus, the route and SAK.
                    #[cfg(feature = "desktop-park")]
                    scene.park(
                        &[libneo::WaitItem {
                            handle: focus.events.0,
                            kind: libneo::WAIT_KIND_INPUT,
                        }],
                        u64::MAX,
                    );
                    #[cfg(not(feature = "desktop-park"))]
                    core::hint::spin_loop();
                    continue;
                }
                _ => return Err(78),
            }
            let to_arthur: &[u8] = match neo_atrium::keys::decode(event) {
                Some(Key::Tab) => b"tab",
                Some(Key::Enter) => b"enter",
                Some(Key::Escape) => {
                    scene.select_lens(false);
                    log(b"DESKTOP lens view left to=home via=esc\n");
                    return Ok(false);
                }
                _ => continue,
            };
            scene.select_lens(false);
            super::Line::new()
                .s(b"DESKTOP lens view left to=arthur via=")
                .s(to_arthur)
                .s(b"\n")
                .emit();
            return Ok(true);
        }
    }

    impl Scene {
        /// Put the selection on the Lens (`true`) or back: its chip wears the
        /// focus light. Both chips and their lights are inside the Spine,
        /// which is repainted (the caller presents it).
        pub fn select_lens(&mut self, on: bool) {
            if self.chrome.lens_selected() != on && self.chrome.set_lens_selected(on) {
                self.repaint_chrome(super::wm_rect(self.chrome.layout.spine));
            }
        }

        /// OT-87 R4.4b: put the selection on the Install chip (`true`) or
        /// off it: its chip wears the focus light. Inside the Spine, which is
        /// repainted (the caller presents it).
        #[cfg(all(feature = "installer", feature = "desktop-intro"))]
        pub fn select_install(&mut self, on: bool) {
            if self.chrome.install_selected() != on && self.chrome.set_install_selected(on) {
                self.repaint_chrome(super::wm_rect(self.chrome.layout.spine));
            }
        }

        /// Show (the WM's copy of the Lens's pixels) or hide the Lens:
        /// repaint its regions of the base (the frame and halo, the second
        /// chip) and present each one. Each is presented on its own: their
        /// bounding box would span Arthur's client, which this present does
        /// not carry.
        pub fn show_lens(&mut self, on: bool) -> Result<(), i32> {
            // OT-127 I4b: profile Full in the window view, on a spring.
            #[cfg(feature = "desktop-lens-spring")]
            if self.lens_spring_takes(on) {
                let shown = self.show_lens_spring(on);
                if shown.is_err() && on {
                    // A bloom that failed is refused, as below.
                    self.chrome.set_lens(false);
                    let _ = self.spring_cut(b"failed");
                }
                return shown;
            }
            // DL-1: a Lens shown after the window moved re-blurs its glass:
            // a move's blur, not a re-blur during typing.
            #[cfg(feature = "desktop-pointer")]
            let shown_ok = super::count_move_blurs(|| self.chrome.set_lens(on));
            #[cfg(not(feature = "desktop-pointer"))]
            let shown_ok = self.chrome.set_lens(on);
            if !shown_ok {
                return Err(119);
            }
            let shown = self.repaint_lens(if on { Kind::Bloom } else { Kind::Unbloom });
            // OT-127 I0: a hidden Lens left its Workfield (`set_lens`).
            #[cfg(feature = "desktop-workfield")]
            let shown = shown.and_then(|()| super::workfield::sync(self));
            if shown.is_err() && on {
                // A bloom whose present failed is refused: leave no Lens in
                // the scene (the base keeps none either once repainted).
                self.chrome.set_lens(false);
                let _ = self.repaint_lens(Kind::Unbloom);
            }
            shown
        }

        /// Repaint the Lens's regions (the frame and halo, the second chip)
        /// and present each one — DM-1: as one bloom / close transition
        /// around the halo.
        fn repaint_lens(&mut self, kind: Kind) -> Result<(), i32> {
            let stride = self.geo.screen.w;
            let mut rects = [Rect::default(); 2];
            for (slot, r) in rects.iter_mut().zip(self.chrome.layout.lens_regions()) {
                *slot = super::wm_rect(r);
                spring_guard!(self, *slot, b"repaint");
                if self.home.is_some() {
                    self.repaint_chrome(*slot);
                } else {
                    self.chrome
                        .paint_rect(self.base.slice_mut(), stride, self.focused, r);
                }
            }
            // The window view carries Arthur's client, which these regions
            // never cover (a no-op layer, but never base over it).
            self.transition(kind, rects[0], &rects, self.home.is_none(), &rects)
        }
    }
}

/// OT-127 I0: the Workfield (`docs/THINK-2026-12-04-interface-gap-and-ladder.md`
/// §2, J.c.'s Q1: ordinary windows tethered to the intent). The WM numbers
/// each named intent it hands Arthur (a turn) and keeps the steps it performs
/// for it; when the turn opens a window (I0: the Lens), the Workfield is drawn
/// around Arthur's window and the Lens: the intent, a tether to each, and the
/// trail. Its records are the WM's own until Seat L's view model lands (THINK
/// §4.1); nothing here reads or writes the action log. Off
/// (`desktop-workfield` not built), none of this exists.
#[cfg(feature = "desktop-workfield")]
mod workfield {
    use super::{Line, Scene, wm_rect};
    use alloc::string::String;
    use alloc::vec::Vec;
    use neo_atrium::workfield::Surface;

    /// The longest intent the heading shows (longer ones are cut, marked …).
    const MAX_HEADING: usize = 60;

    #[derive(Default)]
    pub struct Turn {
        /// 0 until the first named intent; then the session's turn count.
        pub number: u32,
        pub intent: String,
        pub trail: Vec<String>,
    }

    impl Turn {
        /// A named intent is handed to Arthur: a new turn, "asked". An empty
        /// intent (Arthur brought back) is no turn.
        pub fn begin(&mut self, intent: &[u8]) {
            if intent.is_empty() {
                return;
            }
            self.number += 1;
            self.intent = heading(intent);
            self.trail.clear();
            self.trail.push(String::from("asked"));
            Line::new()
                .s(b"DESKTOP workfield turn=")
                .n(u64::from(self.number))
                .s(b" asked len=")
                .n(intent.len() as u64)
                .s(b"\n")
                .emit();
        }
    }

    /// The intent as the heading shows it: printable ASCII as typed (the
    /// field only takes printable bytes), cut at [`MAX_HEADING`].
    fn heading(intent: &[u8]) -> String {
        let mut s: String = intent
            .iter()
            .take(MAX_HEADING)
            .map(|&b| {
                if (0x20..0x7f).contains(&b) {
                    b as char
                } else {
                    '?'
                }
            })
            .collect();
        if intent.len() > MAX_HEADING {
            s.push('\u{2026}');
        }
        s
    }

    /// The Workfield's window closed (I0: the Lens ended): its Workfield
    /// ends; its regions are repainted and presented.
    pub fn closed(scene: &mut Scene) -> Result<(), i32> {
        let shown = scene.chrome.workfield().is_some();
        scene.chrome.end_workfield(scene.turn.number);
        sync(scene)?;
        if shown {
            Line::new()
                .s(b"DESKTOP workfield turn=")
                .n(u64::from(scene.turn.number))
                .s(b" shown=0 reason=closed\n")
                .emit();
        }
        Ok(())
    }

    /// `surface` is gone (its client ended or died): it leaves its
    /// Workfield, with its tether.
    pub fn released(scene: &mut Scene, surface: Surface) -> Result<(), i32> {
        if scene.chrome.room().holder(surface).is_none() {
            return Ok(());
        }
        scene.chrome.release_surface(surface);
        sync(scene)?;
        Line::new()
            .s(b"DESKTOP workfield released member=")
            .s(match surface {
                Surface::Lens => b"lens".as_slice(),
                Surface::Client { .. } => b"client".as_slice(),
            })
            .s(b" tethers=")
            .n(scene
                .chrome
                .workfield_geometry()
                .map_or(0, |g| g.ends.len() as u64))
            .s(b"\n")
            .emit();
        Ok(())
    }

    /// Repaint the regions a Workfield change left (its old place and its
    /// new: after a move, a resize, a Lens shown or hidden, a client
    /// switch, a member gone) and, in the window view, present them.
    pub fn sync(scene: &mut Scene) -> Result<(), i32> {
        let damage = scene.chrome.take_workfield_damage();
        if damage.is_empty() {
            return Ok(());
        }
        let stride = scene.geo.screen.w;
        for r in &damage {
            spring_guard!(scene, wm_rect(*r), b"repaint");
            if scene.home.is_some() {
                scene.repaint_chrome(wm_rect(*r));
            } else {
                scene
                    .chrome
                    .paint_rect(scene.base.slice_mut(), stride, scene.focused, *r);
            }
        }
        if scene.home.is_none() {
            for r in &damage {
                scene
                    .present(false, wm_rect(*r))
                    .map_err(|code| 100 + code)?;
            }
        }
        Ok(())
    }

    /// The current turn performed `step` and opened a window: show (or
    /// update) its Workfield around the window and the Lens, and present it.
    /// A turn the WM never numbered, or no room on this output, shows none
    /// (logged, never a failure of the bloom).
    pub fn opened(scene: &mut Scene, step: &[u8]) -> Result<(), i32> {
        if scene.turn.number == 0 {
            return Ok(());
        }
        scene
            .turn
            .trail
            .push(String::from_utf8_lossy(step).into_owned());
        let wf = neo_atrium::workfield::Workfield {
            turn: scene.turn.number,
            intent: scene.turn.intent.clone(),
            trail: scene.turn.trail.clone(),
            undo_note: String::from("nothing to undo: read-only"),
            // The turn's surfaces by identity: Arthur's client and the Lens.
            members: alloc::vec![Surface::client(super::ARTHUR as u8, 0), Surface::Lens],
        };
        let shown = scene.chrome.open_workfield(wf);
        sync(scene)?;
        if !shown {
            Line::new()
                .s(b"DESKTOP workfield turn=")
                .n(u64::from(scene.turn.number))
                .s(b" shown=0 reason=no-room\n")
                .emit();
            return Ok(());
        }
        let members = scene
            .chrome
            .workfield_geometry()
            .map_or(0, |g| g.ends.len());
        Line::new()
            .s(b"DESKTOP workfield turn=")
            .n(u64::from(scene.turn.number))
            .s(b" shown=1 members=")
            .n(members as u64)
            .s(b" trail=")
            .n(scene.turn.trail.len() as u64)
            .s(b"\n")
            .emit();
        Ok(())
    }
}

/// A9-D: the busy emblem. Arthur reserves a rect of its surface (`OP_BUSY`)
/// before it blocks in a generation; the WM blends `neo_atrium::busy`'s
/// frames into it, one every `FRAME_NS` by its own monotonic clock, from the
/// session loop (which spins, or parks until the next frame with
/// `desktop-park`). Arthur's next commit ends it and repaints the rect from
/// Arthur's pixels. Nothing is drawn while Home shows, and the emblem only
/// ever covers Arthur's own client area.
#[cfg(feature = "desktop-busy")]
mod busy {
    use super::{Rect, Scene, atrium_rect, wm_rect};
    use libneo::{CLOCK_MONOTONIC, sys_clock_gettime};
    use neo_atrium::busy::{FRAME_NS, frame, frame_at, place};

    pub struct State {
        /// The reserved rect, in Arthur's surface coordinates.
        area: Rect,
        start_ns: u64,
        /// The frame on screen.
        shown: usize,
        /// Presents made for the emblem (its first one included).
        #[cfg_attr(not(feature = "desktop-session-boot-test"), allow(dead_code))]
        presents: u64,
    }

    fn now() -> u64 {
        sys_clock_gettime(CLOCK_MONOTONIC).unwrap_or(0)
    }

    impl Scene {
        /// Where the emblem is on the output now, or nothing.
        fn busy_dest(&self) -> Option<(Rect, usize)> {
            #[cfg(feature = "desktop-home")]
            if self.home.is_some() {
                return None;
            }
            let b = self.busy.as_ref()?;
            let c = self.geo.client;
            let area = Rect::new(c.x + b.area.x, c.y + b.area.y, b.area.w, b.area.h);
            place(atrium_rect(area), atrium_rect(c)).map(|(dest, offset)| (wm_rect(dest), offset))
        }

        /// The emblem's layer: its rect and the shown frame's pixels from
        /// that rect's top-left (stride `SIDE`).
        pub(super) fn busy_layer(&self) -> Option<(Rect, &'static [u32])> {
            let (dest, offset) = self.busy_dest()?;
            let shown = self.busy.as_ref()?.shown;
            Some((dest, &frame(shown)[offset..]))
        }

        pub(super) fn start_busy(
            &mut self,
            request: libneo::atrium_protocol::Busy,
        ) -> Result<(), i32> {
            let area = Rect::new(
                usize::from(request.x),
                usize::from(request.y),
                usize::from(request.width),
                usize::from(request.height),
            );
            // A second request replaces the first; repaint where it was.
            let old = self.end_busy();
            self.busy = Some(State {
                area,
                start_ns: now(),
                shown: 0,
                presents: 0,
            });
            let damage = self
                .busy_dest()
                .map(|(d, _)| d)
                .unwrap_or_default()
                .union(&old);
            self.present_busy(damage)
        }

        /// End the emblem; returns the output rect it covered (to repaint).
        pub(super) fn end_busy(&mut self) -> Rect {
            let dest = self.busy_dest().map(|(d, _)| d).unwrap_or_default();
            if let Some(_b) = self.busy.take() {
                #[cfg(feature = "desktop-session-boot-test")]
                log_busy_end(&_b);
            }
            dest
        }

        /// Show the next frame if its time has come.
        pub(super) fn busy_tick(&mut self) -> Result<(), i32> {
            let Some(b) = self.busy.as_ref() else {
                return Ok(());
            };
            let next = frame_at(now().saturating_sub(b.start_ns));
            if next == b.shown {
                return Ok(());
            }
            if let Some(b) = self.busy.as_mut() {
                b.shown = next;
            }
            let damage = self.busy_dest().map(|(d, _)| d).unwrap_or_default();
            self.present_busy(damage)
        }

        /// The monotonic instant of the next frame (`u64::MAX`: none due).
        #[cfg_attr(not(feature = "desktop-park"), allow(dead_code))]
        pub(super) fn busy_deadline(&self) -> u64 {
            match self.busy.as_ref() {
                Some(b) => {
                    let elapsed = now().saturating_sub(b.start_ns);
                    b.start_ns + (elapsed / FRAME_NS + 1) * FRAME_NS
                }
                None => u64::MAX,
            }
        }

        fn present_busy(&mut self, damage: Rect) -> Result<(), i32> {
            if damage.is_empty() {
                return Ok(());
            }
            self.present(true, damage).map_err(|code| 122 + code)?;
            if let Some(b) = self.busy.as_mut() {
                b.presents += 1;
            }
            Ok(())
        }
    }

    /// Boot-test witness: how long the emblem showed, and how many frames
    /// the WM presented for it, on its own clock, while Arthur was blocked.
    #[cfg(feature = "desktop-session-boot-test")]
    fn log_busy_end(b: &State) {
        super::Line::new()
            .s(b"DESKTOP busy emblem ended ms=")
            .n(now().saturating_sub(b.start_ns) / 1_000_000)
            .s(b" presents=")
            .n(b.presents)
            .s(b" last_frame=")
            .n(b.shown as u64)
            .s(b"\n")
            .emit();
    }
}

/// THINK-2026-11-02-time-zones §2.5: Home's `timezone` and `rtc` verbs,
/// answered with a card (the help card's slot), never by Arthur.
#[cfg(all(feature = "desktop-clock", feature = "desktop-intro"))]
mod zone_verb {
    use super::clock::Basis;
    use super::{Line, Scene};
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;
    use i18n_core::Msg;
    use libneo::tz::{self, ClockVerb, ZoneId};

    fn zone_name(id: ZoneId) -> &'static str {
        tz::zone(id).map_or("Etc/UTC", |z| z.name)
    }

    /// "EST, UTC-05:00" for the zone now. Only for confirmed UTC: before
    /// that, realtime isn't a UTC instant to convert.
    fn now_label(id: ZoneId) -> String {
        let now = libneo::sys_clock_gettime(libneo::CLOCK_REALTIME).unwrap_or(0) / 1_000_000_000;
        let (_, o) = tz::utc_to_local(now as i64, id);
        let sign = if o.seconds < 0 { '-' } else { '+' };
        let m = o.seconds.unsigned_abs() / 60;
        format!("{}, UTC{}{:02}:{:02}", o.abbr, sign, m / 60, m % 60)
    }

    /// S6b: `msg` in the session's language.
    fn t(msg: Msg) -> String {
        String::from(i18n_core::text(neo_atrium::lang::get(), msg))
    }

    /// S6b: `msg` in the session's language, with its arguments.
    fn f(msg: Msg, args: &[&str]) -> String {
        i18n_core::format(neo_atrium::lang::get(), msg, args)
    }

    fn status_rows(scene: &Scene, head: String) -> Vec<String> {
        let mode = scene.clock.mode();
        let mut rows = Vec::new();
        rows.push(head);
        rows.push(if mode.zone == tz::UTC && mode.rtc_local {
            t(Msg::ZoneRowNotSet)
        } else if mode.basis == Basis::Utc {
            f(
                Msg::ZoneRowNow,
                &[zone_name(mode.zone), &now_label(mode.zone)],
            )
        } else {
            f(Msg::ZoneRow, &[zone_name(mode.zone)])
        });
        rows.push(t(if mode.rtc_local {
            Msg::ClockKeepsLocal
        } else {
            Msg::ClockKeepsUtc
        }));
        match mode.basis {
            // The kill-switch kernel: the readout is the clock as read.
            Basis::Legacy => {
                rows.push(t(Msg::ClockLegacy1));
                rows.push(t(Msg::ClockLegacy2));
                return rows;
            }
            Basis::Rtc => rows.push(t(Msg::ClockSetZone)),
            Basis::Utc => rows.push(t(Msg::ClockChangeZone)),
        }
        if mode.restart {
            rows.push(t(Msg::ClockRestart));
        }
        rows.push(t(if mode.rtc_local {
            Msg::ClockOffUtc
        } else {
            Msg::ClockOffLocal
        }));
        rows
    }

    pub fn run(scene: &mut Scene, line: &[u8]) -> Result<(), i32> {
        let Some(verb) = tz::parse_verb(line) else {
            return Ok(());
        };
        let mode = scene.clock.mode();
        let (zone, rtc_local) = (mode.zone, mode.rtc_local);
        let rows = match verb {
            ClockVerb::Show => status_rows(scene, t(Msg::ClockTitle)),
            ClockVerb::Zone(typed) => match tz::find_zone(typed) {
                Ok(id) => {
                    super::clock::set_mode(scene, id, rtc_local)?;
                    Line::new()
                        .s(b"DESKTOP zone set name=")
                        .s(zone_name(id).as_bytes())
                        .s(b" id=")
                        .n(u64::from(id))
                        .s(b" restart=")
                        .n(u64::from(scene.clock.mode().restart))
                        .s(b"\n")
                        .emit();
                    status_rows(scene, f(Msg::ClockZoneSet, &[zone_name(id)]))
                }
                Err(near) => {
                    let typed = core::str::from_utf8(typed).unwrap_or("?");
                    let mut rows = Vec::new();
                    rows.push(f(Msg::ClockNoZone, &[typed]));
                    let names: Vec<&str> = near.iter().flatten().map(|&i| zone_name(i)).collect();
                    if names.is_empty() {
                        rows.push(t(Msg::ClockTypeZone));
                        rows.push(t(Msg::ClockTypeZoneExamples));
                    } else {
                        rows.push(t(Msg::ClockDidYouMean));
                        for n in names {
                            // The command as typed (not translated).
                            rows.push(format!("  timezone {n}"));
                        }
                    }
                    Line::new().s(b"DESKTOP zone unknown\n").emit();
                    rows
                }
            },
            ClockVerb::Rtc(local) => {
                super::clock::set_mode(scene, zone, local)?;
                Line::new()
                    .s(b"DESKTOP zone rtc=")
                    .s(if local { b"local" } else { b"utc" })
                    .s(b" restart=")
                    .n(u64::from(scene.clock.mode().restart))
                    .s(b"\n")
                    .emit();
                status_rows(
                    scene,
                    t(if local {
                        Msg::ClockSavedLocal
                    } else {
                        Msg::ClockSavedUtc
                    }),
                )
            }
        };
        super::intro::show_zone(scene, rows)
    }
}

/// OT-85 (`desktop-clock`): the Home readout and the wall-clock words.
///
/// * The time is `CLOCK_REALTIME`, which the kernel (`rtc-epoch`) seeded from
///   the RTC as read, formatted with `libneo::civil` (the probe's formatter).
///   THINK-2026-11-02-time-zones: once the settings make the RTC's UTC
///   instant known, the WM confirms realtime as UTC (`rtc-offset`,
///   write-once) and from then on only the display applies the zone
///   (`tz::shown`). Unconfirmed, the reading shows as it is, marked "zone
///   not set"; on a kernel without `rtc-offset`, exactly as before.
/// * Only a real epoch is shown: realtime - monotonic read inside one tick is
///   0 when the kernel has none (no `rtc-epoch`, or its fallback), and then
///   there is no readout and the intro keeps "Good day" (never a 1970 date).
/// * Refresh at minute granularity: `deadline` is the monotonic instant of
///   the next minute boundary, Home's park deadline (`desktop-park`), so the
///   WM wakes once a minute at most for the clock; `tick` then repaints the
///   readout's box (and the intro card, while it shows) only if the minute
///   changed. No thread, no timer, nothing per second. Without
///   `desktop-park` the Home loop already spins; `tick` costs it one
///   monotonic read per turn and reads realtime only past the deadline.
#[cfg(feature = "desktop-clock")]
mod clock {
    use super::{Line, Scene, wm_rect};
    use alloc::string::String;
    use libneo::civil::{self, Civil, DateText, TimeText};
    pub use libneo::tz::Basis;
    use libneo::tz::{self, Shown, ZoneId};
    use libneo::{CLOCK_MONOTONIC, CLOCK_REALTIME, sys_clock_gettime};

    const NS_PER_MINUTE: u64 = 60 * civil::NS_PER_SECOND;
    const NS: i64 = civil::NS_PER_SECOND as i64;

    pub struct State {
        /// The minute the readout shows; `None`: no epoch, no readout.
        shown: Option<Civil>,
        /// Monotonic ns of the next minute boundary (`u64::MAX`: never).
        next_ns: u64,
        /// The zone and the RTC mode in force (the settings store's, or the
        /// defaults: no zone, an RTC that holds local time).
        zone: ZoneId,
        rtc_local: bool,
        /// What realtime holds (`SYS_CLOCK_REALTIME_STATUS`). Once it is
        /// [`Basis::Utc`] the WM never re-interprets it: a later zone only
        /// changes the display, a later RTC mode waits for a restart.
        basis: Basis,
        /// The RTC reading this WM confirmed from, and the offset it
        /// confirmed, for the restart hint (`tz::needs_restart`). `None`:
        /// not confirmed by this WM.
        confirmed: Option<(i64, i64)>,
    }

    impl Default for State {
        fn default() -> Self {
            Self {
                shown: None,
                next_ns: u64::MAX,
                zone: tz::UTC,
                rtc_local: true,
                basis: Basis::Legacy,
                confirmed: None,
            }
        }
    }

    /// What the `timezone` card says about the clock.
    pub struct Mode {
        pub zone: ZoneId,
        pub rtc_local: bool,
        pub basis: Basis,
        /// The settings in force would read the computer's clock differently
        /// from the confirmed reading: only a restart applies them.
        pub restart: bool,
    }

    impl State {
        /// Home's park deadline: the next minute boundary, or never.
        pub fn deadline(&self) -> u64 {
            if self.shown.is_some() {
                self.next_ns
            } else {
                u64::MAX
            }
        }

        /// The words of the minute shown, for the intro's greeting row.
        pub fn now_words(&self) -> Option<Words> {
            self.shown.map(Words::of)
        }

        /// The zone, the RTC mode and the clock's state, for the card.
        pub fn mode(&self) -> Mode {
            let restart = match (self.basis, self.confirmed) {
                (Basis::Utc, Some((wall, offset))) => {
                    tz::needs_restart(wall, offset, self.zone, self.rtc_local)
                }
                _ => false,
            };
            Mode {
                zone: self.zone,
                rtc_local: self.rtc_local,
                basis: self.basis,
                restart,
            }
        }
    }

    /// One minute's texts (fixed buffers, no allocation).
    pub struct Words {
        hour: u8,
        time: TimeText,
        date: DateText,
    }

    impl Words {
        /// S6b: in the session's language.
        fn of(c: Civil) -> Self {
            let lang = neo_atrium::lang::get();
            Self {
                hour: c.hour,
                time: c.time_text_in(lang),
                date: c.date_text_in(lang),
            }
        }

        pub fn as_now(&self) -> neo_atrium::clock::Now<'_> {
            neo_atrium::clock::Now {
                hour: self.hour,
                time: self.time.as_str(),
                date: self.date.as_str(),
            }
        }
    }

    /// Realtime and monotonic read inside one tick (two equal monotonic
    /// reads bracket the realtime one), or `None`.
    fn sample() -> Option<(u64, u64)> {
        for _ in 0..64 {
            let m0 = sys_clock_gettime(CLOCK_MONOTONIC).ok()?;
            let r = sys_clock_gettime(CLOCK_REALTIME).ok()?;
            let m1 = sys_clock_gettime(CLOCK_MONOTONIC).ok()?;
            if m0 == m1 {
                return Some((r, m0));
            }
        }
        None
    }

    /// The wall time (ns) to show for `realtime` and its label
    /// (`tz::shown`: only confirmed UTC is converted to the zone).
    fn local(st: &State, realtime: u64) -> (u64, Shown) {
        let r = realtime as i64;
        let (wall_s, label) = tz::shown(r.div_euclid(NS), st.basis, st.zone);
        let wall = wall_s
            .saturating_mul(NS)
            .saturating_add(r.rem_euclid(NS))
            .max(0) as u64;
        (wall, label)
    }

    /// Set the readout to the minute of `realtime` (read at `mono`).
    fn set(scene: &mut Scene, realtime: u64, mono: u64) {
        let (wall, label) = local(&scene.clock, realtime);
        let c = civil::from_realtime_ns(wall);
        let w = Words::of(c);
        let mut time = String::from(w.time.as_str());
        match label {
            // The kill-switch: today's readout, no label.
            Shown::Plain => {}
            Shown::NotSet => time.push_str(i18n_core::text(
                neo_atrium::lang::get(),
                i18n_core::Msg::ClockReadoutZoneNotSet,
            )),
            Shown::Zone(abbr) => {
                time.push(' ');
                time.push_str(abbr);
            }
        }
        scene
            .chrome
            .set_clock(Some((time.as_str(), w.date.as_str())));
        scene.clock.shown = Some(c);
        scene.clock.next_ns = mono.saturating_add(NS_PER_MINUTE - wall % NS_PER_MINUTE);
    }

    fn log_shown(scene: &Scene, why: &[u8], realtime: u64) {
        let (wall, label) = local(&scene.clock, realtime);
        let c = civil::from_realtime_ns(wall);
        let line = Line::new()
            .s(b"DESKTOP clock ")
            .s(why)
            .s(b" date=\"")
            .s(c.date_text().as_bytes())
            .s(b"\" time=\"")
            .s(c.time_text().as_bytes())
            .s(b"\"");
        let line = match label {
            Shown::Plain => line,
            Shown::NotSet => line.s(b" zone=\"zone not set\""),
            Shown::Zone(abbr) => line.s(b" zone=\"").s(abbr.as_bytes()).s(b"\""),
        };
        let line = line.s(b" realtime_s=").n(realtime / civil::NS_PER_SECOND);
        let line = if scene.clock.basis == Basis::Utc {
            line.s(b" utc_s=").n(realtime / civil::NS_PER_SECOND)
        } else {
            line
        };
        line.s(b"\n").emit();
    }

    /// Read the clock's state and, while realtime is the unconfirmed RTC
    /// reading, confirm it as UTC once the settings make its UTC instant
    /// known (THINK-2026-11-02 §2.1; `rtc-offset`, write-once). Once
    /// confirmed (by this WM or an earlier one) nothing is re-interpreted.
    fn resolve(st: &mut State, realtime: u64) {
        st.basis = Basis::of(libneo::sys_clock_realtime_status());
        if st.basis != Basis::Rtc {
            log_mode(
                st,
                if st.basis == Basis::Utc {
                    b"kept"
                } else {
                    b"legacy"
                },
                None,
            );
            return;
        }
        let wall_s = (realtime / civil::NS_PER_SECOND) as i64;
        let Some(offset) = tz::confirm_offset(wall_s, st.zone, st.rtc_local) else {
            log_mode(st, b"unknown", None);
            return;
        };
        match libneo::sys_clock_confirm_realtime(offset) {
            Ok(()) => {
                st.basis = Basis::Utc;
                st.confirmed = Some((wall_s, offset));
                log_mode(st, b"confirmed", Some(offset));
            }
            Err(e) => {
                Line::new()
                    .s(b"DESKTOP clock confirm refused errno=")
                    .n(e.unsigned_abs())
                    .s(b"\n")
                    .emit();
                // Another confirm won the race: it stands.
                st.basis = Basis::of(libneo::sys_clock_realtime_status());
                log_mode(st, b"unconfirmed", None);
            }
        }
    }

    fn log_mode(st: &State, how: &[u8], offset_s: Option<i64>) {
        let name = tz::zone(st.zone).map_or("Etc/UTC", |z| z.name);
        let line = Line::new()
            .s(b"DESKTOP clock utc=")
            .s(how)
            .s(b" zone=")
            .s(name.as_bytes())
            .s(b" rtc=")
            .s(if st.rtc_local { b"local" } else { b"utc" });
        let line = match offset_s {
            Some(o) => line
                .s(if o < 0 { b" offset_s=-" } else { b" offset_s=" })
                .n(o.unsigned_abs()),
            None => line,
        };
        line.s(b"\n").emit();
    }

    /// The zone and RTC mode from the settings store (defaults without it).
    fn load_mode(st: &mut State) {
        #[cfg(feature = "atrium-settings-store")]
        {
            let s = super::settings::current();
            st.zone = s.time_zone;
            st.rtc_local = s.rtc_local;
        }
        #[cfg(not(feature = "atrium-settings-store"))]
        let _ = st;
    }

    /// At session start, before Home is first shown.
    pub fn start(scene: &mut Scene) {
        match sample() {
            Some((r, m)) if r != m => {
                load_mode(&mut scene.clock);
                resolve(&mut scene.clock, r);
                // `resolve` may have moved realtime (the kernel's confirm).
                let (r, m) = sample().unwrap_or((r, m));
                set(scene, r, m);
                // The boot instant, the probe's view of the same epoch.
                #[cfg(feature = "desktop-clock-boot-test")]
                {
                    let boot = civil::from_realtime_ns(r - m);
                    Line::new()
                        .s(b"DESKTOP clock boot date=\"")
                        .s(boot.date_text().as_bytes())
                        .s(b"\" time=\"")
                        .s(boot.time_text().as_bytes())
                        .s(b"\" base_s=")
                        .n((r - m) / civil::NS_PER_SECOND)
                        .s(b"\n")
                        .emit();
                }
                log_shown(scene, b"shown", r);
            }
            _ => {
                scene.chrome.set_clock(None);
                Line::new()
                    .s(b"DESKTOP clock off reason=boot-relative\n")
                    .emit();
            }
        }
    }

    /// The `timezone` / `rtc` verbs. The settings store keeps the new zone or
    /// RTC mode when the WM has one. While realtime is unconfirmed it may now
    /// be confirmed; once confirmed, a zone changes only the display and an
    /// RTC mode waits for a restart ([`Mode::restart`]).
    pub fn set_mode(scene: &mut Scene, zone: ZoneId, rtc_local: bool) -> Result<(), i32> {
        #[cfg(feature = "atrium-settings-store")]
        {
            use settings_core::Key;
            let _ = super::settings::set_wm(scene, Key::TimeZone.id(), u32::from(zone));
            let _ = super::settings::set_wm(scene, Key::RtcLocal.id(), u32::from(rtc_local));
        }
        scene.clock.zone = zone;
        scene.clock.rtc_local = rtc_local;
        if scene.clock.shown.is_none() {
            return Ok(());
        }
        let Some((r, m)) = sample() else {
            return Ok(());
        };
        if scene.clock.basis == Basis::Rtc {
            resolve(&mut scene.clock, r);
        } else {
            let how: &[u8] = if scene.clock.basis == Basis::Utc {
                b"kept"
            } else {
                b"legacy"
            };
            log_mode(&scene.clock, how, None);
        }
        let (r, m) = sample().unwrap_or((r, m));
        set(scene, r, m);
        let b = wm_rect(scene.chrome.layout.clock_slot());
        scene.repaint_chrome(b);
        scene.present(false, b).map_err(|c| 140 + c)?;
        log_shown(scene, b"zone", r);
        Ok(())
    }

    /// F11 S3: what [`confirm_zone`] left in force.
    #[cfg(feature = "setup-tz")]
    pub enum Confirmed {
        /// The kernel accepted, and the zone is stored and shown.
        Yes,
        /// It didn't: the zone and RTC mode in force are what the store
        /// holds (re-read), and the clock is resolved from them as a boot
        /// would resolve it. `confirmed`: the clock is now confirmed UTC.
        Reconciled { zone: ZoneId, confirmed: bool },
        /// It didn't, and the store couldn't be re-read (Chad, relay 379):
        /// what the next boot selects is unknown, so the live clock stays
        /// exactly as it was and no stored zone is claimed.
        Unresolved,
    }

    /// F11 S3 (Chad, #92 relays 369, 373 and 377): the setup menu's one
    /// confirm. The kernel's confirm is write-once and can't be undone, so the
    /// store goes first:
    /// 1. the zone and RTC mode are written together, in one record, read
    ///    back (`settings::store_zone`); if that fails the kernel isn't asked;
    /// 2. the kernel confirms; a refusal writes the previous record back
    ///    (`settings::restore`);
    /// 3. on success the zone and mode are made the clock's and shown.
    ///
    /// **On any failure the durable record is the truth** (the PM's rule): the
    /// store is re-read and exactly what it holds is put in force for the
    /// zone, the RTC mode and the clock, resolved as a boot would ([`resolve`]
    /// confirms if that record places the reading). The live state then
    /// always matches what the next boot builds, whatever landed: a write
    /// that reported failure after its bytes landed, or a rollback that
    /// failed after a refusal.
    #[cfg(feature = "setup-tz")]
    pub fn confirm_zone(
        scene: &mut Scene,
        zone: ZoneId,
        rtc_local: bool,
    ) -> Result<Confirmed, i32> {
        let Some((r, _)) = sample().filter(|_| scene.clock.shown.is_some()) else {
            return reconcile(scene);
        };
        scene.clock.basis = Basis::of(libneo::sys_clock_realtime_status());
        if scene.clock.basis != Basis::Rtc {
            return reconcile(scene);
        }
        let wall_s = (r / civil::NS_PER_SECOND) as i64;
        let Some(offset) = tz::confirm_offset(wall_s, zone, rtc_local) else {
            return reconcile(scene);
        };
        #[cfg(feature = "atrium-settings-store")]
        let Ok(previous) = super::settings::store_zone(zone, rtc_local) else {
            Line::new()
                .s(b"DESKTOP clock confirm skipped reason=store\n")
                .emit();
            return reconcile(scene);
        };
        // The refused-confirm control: the kernel's answer when another
        // confirm already won.
        let answer = if cfg!(feature = "setup-tz-refuse-test") {
            Err(libneo::EALREADY)
        } else {
            libneo::sys_clock_confirm_realtime(offset)
        };
        if let Err(e) = answer {
            Line::new()
                .s(b"DESKTOP clock confirm refused errno=")
                .n(e.unsigned_abs())
                .s(b"\n")
                .emit();
            #[cfg(feature = "atrium-settings-store")]
            super::settings::restore(&previous);
            return reconcile(scene);
        }
        scene.clock.zone = zone;
        scene.clock.rtc_local = rtc_local;
        scene.clock.basis = Basis::Utc;
        scene.clock.confirmed = Some((wall_s, offset));
        log_mode(&scene.clock, b"confirmed", Some(offset));
        let (r, m) = sample().unwrap_or((r, 0));
        set(scene, r, m);
        let b = wm_rect(scene.chrome.layout.clock_slot());
        scene.repaint_chrome(b);
        scene.present(false, b).map_err(|c| 140 + c)?;
        log_shown(scene, b"zone", r);
        Ok(Confirmed::Yes)
    }

    /// The store's record put in force for the clock (see [`confirm_zone`]):
    /// its zone and RTC mode, then the clock resolved from them as at boot,
    /// and the readout redrawn.
    #[cfg(feature = "setup-tz")]
    fn reconcile(scene: &mut Scene) -> Result<Confirmed, i32> {
        #[cfg(feature = "atrium-settings-store")]
        match super::settings::reread() {
            super::settings::Reread::Held(s) => {
                scene.clock.zone = s.time_zone;
                scene.clock.rtc_local = s.rtc_local;
            }
            super::settings::Reread::Unresolved => {
                log_mode(&scene.clock, b"unresolved", None);
                return Ok(Confirmed::Unresolved);
            }
        }
        if let Some((r, m)) = sample() {
            if Basis::of(libneo::sys_clock_realtime_status()) == Basis::Rtc {
                resolve(&mut scene.clock, r);
            } else {
                scene.clock.basis = Basis::of(libneo::sys_clock_realtime_status());
            }
            if scene.clock.shown.is_some() {
                let (r, m) = sample().unwrap_or((r, m));
                set(scene, r, m);
                let b = wm_rect(scene.chrome.layout.clock_slot());
                scene.repaint_chrome(b);
                scene.present(false, b).map_err(|c| 140 + c)?;
                log_shown(scene, b"reconciled", r);
            }
        }
        let confirmed = scene.clock.basis == Basis::Utc;
        log_mode(
            &scene.clock,
            if confirmed {
                b"reconciled-utc"
            } else {
                b"reconciled-rtc"
            },
            None,
        );
        Ok(Confirmed::Reconciled {
            zone: scene.clock.zone,
            confirmed,
        })
    }

    /// Home is being shown again (`show_home` repaints the box): the text
    /// only, for the current minute.
    pub fn refresh(scene: &mut Scene) {
        if scene.clock.shown.is_none() {
            return;
        }
        if let Some((r, m)) = sample() {
            let before = scene.clock.shown;
            set(scene, r, m);
            let now = scene.clock.shown;
            if before.zip(now).is_some_and(|(b, n)| !b.same_minute(&n)) {
                log_shown(scene, b"minute", r);
            }
        }
    }

    /// Home's idle turn: past the minute boundary, repaint and present the
    /// readout's box (and re-word the intro while it shows).
    pub fn tick(scene: &mut Scene) -> Result<(), i32> {
        let Some(shown) = scene.clock.shown else {
            return Ok(());
        };
        let Ok(mono) = sys_clock_gettime(CLOCK_MONOTONIC) else {
            return Ok(());
        };
        if mono < scene.clock.next_ns {
            return Ok(());
        }
        let Some((r, m)) = sample() else {
            return Ok(());
        };
        set(scene, r, m);
        if scene.clock.shown.is_some_and(|now| shown.same_minute(&now)) {
            // Early by a tick: nothing to repaint; `set` moved the deadline.
            return Ok(());
        }
        let b = wm_rect(scene.chrome.layout.clock_slot());
        scene.repaint_chrome(b);
        scene.present(false, b).map_err(|c| 140 + c)?;
        #[cfg(feature = "desktop-intro")]
        super::intro::refresh_clock(scene)?;
        log_shown(scene, b"minute", r);
        Ok(())
    }

    /// Boot-test residue witness: the readout's box is masked like the
    /// label boxes.
    #[cfg(feature = "desktop-session-boot-test")]
    pub fn text_box(scene: &Scene) -> neo_atrium::Rect {
        scene.chrome.clock_text_box()
    }
}

/// OT-88 A1b (`docs/THINK-2026-12-06-a1b-n-windows.md`): every shown window on
/// screen at once. The window set (`neo_atrium::windows`) decides the order,
/// the focus (the top shown window), what a change repaints and what a
/// rect's compose needs; this module keeps each window's planes and turns
/// those decisions into presents.
///
/// - Each window has a frame plane (its glass, title and client floor,
///   painted by `BaseScene::paint_window` from the backdrop alone, so it is
///   the same wherever other windows are) and a copy of its client's pixels
///   (Arthur's is the scene's `client_copy`).
/// - The focus light is one plane, the focused window's.
/// - Every reference to a window is its `Id` (client index and
///   generation): a commit, a raise, a removal. A commit from a client whose
///   window is gone, or from an older generation in the slot, presents
///   nothing and copies nothing (§2.3, Janus relay 624 item 2).
/// - `plan` is given the real screen (Janus relay 643): the base reaches past
///   the work area, and nothing reaches past the screen.
#[cfg(feature = "atrium-windows")]
mod wins {
    use super::{
        BUFFER_H, BUFFER_W, Blend, Layer, Line, MAX_CLIENTS, Plane, Rect, Scene, SharedPixels,
        atrium_rect, compose_layers_xrgb8888, wm_rect,
    };
    use neo_atrium::Layout;
    use neo_atrium::windows::{Damage, Id, PLAN_MAX, Plane as Part, State, Windows};

    pub(super) struct Wins {
        pub(super) set: Windows,
        /// The work area the set keeps every frame in.
        area: neo_atrium::Rect,
        /// Each client's window id, while it has one.
        ids: [Option<Id>; MAX_CLIENTS],
        /// Each window's frame plane and the frame it was painted for.
        frames: [Option<(Plane, neo_atrium::Rect)>; MAX_CLIENTS],
        /// Each client's copy of its pixels (Arthur's is `client_copy`).
        copies: [Option<Plane>; MAX_CLIENTS],
        /// Whose light the glow plane holds, and where.
        light: Option<(Id, neo_atrium::Rect)>,
        /// Where the windows of an ended session were (review item 5): their
        /// places, repainted when Home returns.
        cleared: [Rect; MAX_CLIENTS],
    }

    impl Wins {
        pub(super) fn new(area: neo_atrium::Rect) -> Self {
            Wins {
                set: Windows::new(area),
                area,
                ids: [None; MAX_CLIENTS],
                frames: [const { None }; MAX_CLIENTS],
                copies: [const { None }; MAX_CLIENTS],
                light: None,
                cleared: [Rect::default(); MAX_CLIENTS],
            }
        }

        pub(super) fn id(&self, index: usize) -> Option<Id> {
            self.ids.get(index).copied().flatten()
        }
    }

    impl Scene {
        /// Open client `index`'s window (generation `generation`): Arthur's
        /// at his layout's frame, any other at the cascade's next place. Its
        /// frame is painted and its copy made, and the open's damage is
        /// presented: the new window, and the light leaving the window that
        /// had the focus (its client area shows the copy's last pixels, or
        /// none yet, until `win_show` takes them).
        pub(super) fn win_open(
            &mut self,
            index: usize,
            generation: u32,
            pixels: &SharedPixels,
        ) -> Result<(), i32> {
            let id = Id {
                client: index,
                generation,
            };
            if let Some(old) = self.wins.id(index) {
                let _ = self.wins.set.remove(old);
            }
            // No launch reaches here while the set is frozen (relay 668 item
            // 3: `apps::open` refuses one under the lock, and Files' "open
            // with" is held until unlock); the set refuses an open while
            // frozen, so one that did would fail loudly, not slip in on top.
            let opened = if index == super::ARTHUR {
                self.wins.set.open_at(id, self.chrome.layout.frame)
            } else {
                self.wins.set.open(id, super::CLIENT_W, super::CLIENT_H)
            };
            let Ok(damage) = opened else {
                log(index, b"refused", 0);
                return Err(150);
            };
            self.wins.ids[index] = Some(id);
            if index != super::ARTHUR && self.wins.copies[index].is_none() {
                self.wins.copies[index] =
                    Some(Plane::create(BUFFER_W, BUFFER_H).map_err(|c| 151 + c)?.1);
            }
            // Review item 6: the copy is this client's surface before the
            // open is presented, never what the slot's last client (or the
            // last session's Arthur) left in it.
            let (w, h) = self.win_client_size(index);
            let copy = if index == super::ARTHUR {
                Some(&mut self.client_copy)
            } else {
                self.wins.copies[index].as_mut()
            };
            if let Some(copy) = copy {
                pixels.snapshot(Rect::new(0, 0, w, h), copy.slice_mut());
            }
            self.win_paint_frame(index)?;
            self.win_light()?;
            if self.home.is_none() && !self.wins.set.frozen() {
                self.win_present(damage)?;
            }
            let f = self.wins.set.get(id).map(|w| w.frame).unwrap_or_default();
            Line::new()
                .s(b"DESKTOP windows open client=")
                .n(index as u64)
                .s(b" frame=")
                .n(f.x as u64)
                .s(b",")
                .n(f.y as u64)
                .s(b",")
                .n(f.w as u64)
                .s(b",")
                .n(f.h as u64)
                .s(b"\n")
                .emit();
            Ok(())
        }

        /// The client's window ended: its planes go, and what it covered
        /// is repainted.
        pub(super) fn win_remove(&mut self, index: usize) -> Result<(), i32> {
            let Some(id) = self.wins.id(index) else {
                return Ok(());
            };
            self.wins.ids[index] = None;
            let damage = self.wins.set.remove(id).unwrap_or_default();
            self.wins.frames[index] = None;
            log(index, b"removed", 0);
            self.win_light()?;
            // Frozen (§5 item 2): the removal stands, its damage is dropped;
            // the thaw repaints the whole screen.
            if self.wins.set.frozen() {
                return Ok(());
            }
            self.win_present(damage)
        }

        /// Step 5 (§5): hold the window set while a trusted view or the lock
        /// is up (`on`), and release it when it comes down. Frozen, nothing
        /// moves and no commit is presented, though each is copied. The
        /// release repaints the whole screen from the set; the keyboard's
        /// owner never changed while frozen, so the caller's own return of
        /// the route (the unlock's) is the focus restore.
        pub(super) fn win_hold(&mut self, on: bool) -> Result<(), i32> {
            if on == self.wins.set.frozen() {
                return Ok(());
            }
            if on {
                self.wins.set.freeze();
                log(0, b"frozen", self.wins.set.shown().count() as u64);
                return Ok(());
            }
            self.wins.set.thaw();
            self.win_light()?;
            if self.home.is_none() {
                self.present(true, self.geo.screen).map_err(|c| 100 + c)?;
            }
            let focused = self
                .wins
                .set
                .focused()
                .map_or(u64::MAX, |id| id.client as u64);
            log(0, b"thawed", focused);
            Ok(())
        }

        /// Raise client `index`'s window to the top (which focuses it) and
        /// present what changed: before its keyboard handoff, so the window
        /// the keys go to is the one on top. A minimised window is restored
        /// (§2.6: back on top, focused): the keys never go to a window that
        /// isn't on screen.
        pub(super) fn win_raise(&mut self, index: usize) -> Result<(), i32> {
            let Some(id) = self.wins.id(index) else {
                return Ok(());
            };
            let minimised = self
                .wins
                .set
                .get(id)
                .is_some_and(|w| w.state == State::Minimised);
            let changed = if minimised {
                self.wins.set.restore(id)
            } else {
                self.wins.set.raise(id)
            };
            let Ok(damage) = changed else {
                return Ok(());
            };
            self.win_light()?;
            self.win_present(damage)?;
            if minimised {
                log(index, b"restored", 0);
            } else if !damage.rects().is_empty() {
                log(index, b"raised", 0);
            }
            Ok(())
        }

        /// Step 4 (§2.4, PM decision 2): the focused app's chip minimises its
        /// window. Refused while it is the only window shown, so the keys
        /// always have a window on screen. Returns the client the focus went
        /// to (the next shown window down), for the caller's handoff.
        pub(super) fn win_minimise(&mut self, index: usize) -> Result<Option<usize>, i32> {
            let Some(id) = self.wins.id(index) else {
                return Ok(None);
            };
            if self.wins.set.focused() != Some(id) || self.wins.set.shown().count() < 2 {
                log(index, b"minimise refused", 0);
                return Ok(None);
            }
            let Ok(damage) = self.wins.set.minimise(id) else {
                return Ok(None);
            };
            self.win_light()?;
            self.win_present(damage)?;
            log(index, b"minimised", 0);
            Ok(self.wins.set.focused().map(|f| f.client))
        }

        /// Super+Tab (§2.4): the next shown window in stacking order (the
        /// bottom one), if two or more are shown.
        pub(super) fn win_next(&self) -> Option<usize> {
            self.wins.set.next_in_order().map(|id| id.client)
        }

        /// Take `rect` (surface coordinates) of client `index`'s pixels into
        /// its copy, and return the screen rects that show (§2.3): none for a
        /// window covered there, minimised, or gone. A client with no live
        /// window (ended, or an older generation) copies nothing.
        pub(super) fn win_take(
            &mut self,
            index: usize,
            generation: u32,
            pixels: &SharedPixels,
            rect: Rect,
        ) -> neo_atrium::windows::Region {
            // §2.3's third guard (review item 6): the commit names its window
            // by `(slot, generation)`, the generation its client was opened
            // with; a commit for any other generation copies nothing.
            let named = Id {
                client: index,
                generation,
            };
            let Some(id) = self
                .wins
                .id(index)
                .filter(|&id| id == named && self.wins.set.is_live(id))
            else {
                return self.wins.set.commit_damage(
                    Id {
                        client: index,
                        generation: u32::MAX,
                    },
                    atrium_rect(rect),
                );
            };
            let copy = if index == super::ARTHUR {
                Some(&mut self.client_copy)
            } else {
                self.wins.copies[index].as_mut()
            };
            let taken = match copy {
                Some(copy) => pixels.snapshot(rect, copy.slice_mut()),
                None => Rect::default(),
            };
            self.wins.set.commit_damage(id, atrium_rect(taken))
        }

        /// A client's whole surface, taken and presented where it shows.
        pub(super) fn win_show(&mut self, index: usize, pixels: &SharedPixels) -> Result<(), i32> {
            let size = self.win_client_size(index);
            let generation = self.wins.id(index).map_or(u32::MAX, |id| id.generation);
            let region = self.win_take(index, generation, pixels, Rect::new(0, 0, size.0, size.1));
            for r in region.rects() {
                self.present(true, wm_rect(*r))?;
            }
            // The light and the frame, whose state may have changed with it
            // (nothing while frozen: the thaw repaints the screen).
            if let Some(w) = self
                .wins
                .id(index)
                .and_then(|id| self.wins.set.get(id))
                .filter(|_| !self.wins.set.frozen())
            {
                let light = neo_atrium::windows::glow_rect(&w.frame);
                self.present(true, wm_rect(light))?;
            }
            Ok(())
        }

        /// The size of client `index`'s surface: Arthur's from his layout,
        /// any other the fixed 640 x 400.
        pub(super) fn win_client_size(&self, index: usize) -> (usize, usize) {
            if index == super::ARTHUR {
                let c = self.chrome.layout.client;
                (c.w, c.h)
            } else {
                (super::CLIENT_W, super::CLIENT_H)
            }
        }

        /// Present each rect of a window-set change, apart.
        pub(super) fn win_present(&mut self, damage: Damage) -> Result<(), i32> {
            for r in damage.rects() {
                self.present(true, wm_rect(*r))?;
            }
            Ok(())
        }

        /// Paint client `index`'s frame plane for its window's frame (a new
        /// plane when the frame's size changed).
        fn win_paint_frame(&mut self, index: usize) -> Result<(), i32> {
            let Some(w) = self
                .wins
                .id(index)
                .and_then(|id| self.wins.set.get(id))
                .copied()
            else {
                return Ok(());
            };
            let f = w.frame;
            let fresh =
                !matches!(&self.wins.frames[index], Some((_, at)) if at.w == f.w && at.h == f.h);
            if fresh {
                let plane = Plane::create(f.w, f.h).map_err(|c| 155 + c)?.1;
                self.wins.frames[index] = Some((plane, f));
            }
            let (cw, ch) = self.win_client_size(index);
            let screen = self.chrome.layout.screen;
            let Some(layout) = Layout::placed(screen.w, screen.h, cw, ch, f.x, f.y) else {
                return Err(159);
            };
            let title = super::apps::title_for(index);
            if let Some((plane, at)) = self.wins.frames[index].as_mut() {
                self.chrome.paint_window(plane.slice_mut(), &layout, title);
                *at = f;
            }
            Ok(())
        }

        /// Fill the glow plane with the focused window's light (nothing when
        /// no window has the focus, or its light outgrows the plane).
        fn win_light(&mut self) -> Result<(), i32> {
            spring_guard!(self, self.geo.glow, b"mode");
            let focused = self.wins.set.focused();
            let Some(id) = focused else {
                self.wins.light = None;
                return Ok(());
            };
            let Some(w) = self.wins.set.get(id).copied() else {
                return Ok(());
            };
            let (cw, ch) = self.win_client_size(id.client);
            let screen = self.chrome.layout.screen;
            let Some(layout) = Layout::placed(screen.w, screen.h, cw, ch, w.frame.x, w.frame.y)
            else {
                return Err(159);
            };
            let g = layout.glow;
            let stride = self.glow_stride;
            let Some(glow) = self.glow.as_mut() else {
                self.wins.light = None;
                return Ok(());
            };
            if g.w > stride || g.w * g.h > glow.slice().len() {
                self.wins.light = None;
                return Ok(());
            }
            let px = glow.slice_mut();
            for y in 0..g.h {
                for x in 0..g.w {
                    px[y * stride + x] = neo_atrium::glow_pixel(&layout, true, g.x + x, g.y + y);
                }
            }
            self.wins.light = Some((id, g));
            Ok(())
        }

        /// The window view's compose (§2.2): the plan's layers over
        /// `damage`, bottom to top. The base is bare (no window in it); the
        /// light is the focused window's while the window view has the
        /// keyboard.
        pub(super) fn compose_windows(&mut self, damage: Rect) -> Result<Rect, i32> {
            let l = self.geo;
            let plan = self
                .wins
                .set
                .plan(atrium_rect(damage), atrium_rect(l.screen));
            let base = Layer {
                pixels: self.base.slice(),
                width: l.screen.w,
                height: l.screen.h,
                stride: l.screen.w,
                x: 0,
                y: 0,
                blend: Blend::Opaque,
            };
            // The compositor takes the opaque full-screen base first, always;
            // where the plan starts at a covering client, that client's
            // opaque pixels hide the base again, so the skip still saves
            // every other layer under it.
            let mut layers = [base; PLAN_MAX + 1];
            let mut count = 1;
            for &(part, _) in plan.items() {
                let layer = match part {
                    Part::Base => continue,
                    Part::Light(id) => match (&self.wins.light, self.glow.as_ref()) {
                        (Some((lit, g)), Some(glow)) if *lit == id && self.focused => Layer {
                            pixels: glow.slice(),
                            width: g.w,
                            height: g.h,
                            stride: self.glow_stride,
                            x: g.x,
                            y: g.y,
                            blend: Blend::Alpha,
                        },
                        _ => continue,
                    },
                    Part::Frost(id) => match &self.wins.frames[id.client] {
                        Some((plane, f)) => Layer {
                            pixels: plane.slice(),
                            width: f.w,
                            height: f.h,
                            stride: f.w,
                            x: f.x,
                            y: f.y,
                            blend: Blend::Alpha,
                        },
                        None => continue,
                    },
                    // The title is drawn in the frame plane.
                    Part::Title(_) => continue,
                    Part::Client(id) => {
                        let Some(w) = self.wins.set.get(id) else {
                            continue;
                        };
                        let c = neo_atrium::windows::client_rect(&w.frame);
                        let pixels = if id.client == super::ARTHUR {
                            self.client_copy.slice()
                        } else {
                            match self.wins.copies[id.client].as_ref() {
                                Some(copy) => copy.slice(),
                                None => continue,
                            }
                        };
                        Layer {
                            pixels,
                            width: c.w,
                            height: c.h,
                            stride: BUFFER_W,
                            x: c.x,
                            y: c.y,
                            blend: Blend::Opaque,
                        }
                    }
                };
                layers[count] = layer;
                count += 1;
            }
            if plan.items().is_empty() {
                return Ok(Rect::default());
            }
            compose_layers_xrgb8888(
                self.out.slice_mut(),
                l.screen.w,
                l.screen.h,
                l.screen.w,
                &layers[..count],
                damage,
            )
            .map_err(|_| 40)
        }
    }

    impl Wins {
        /// Where a drag of `(dx, dy)` puts `frame`: kept, with its light, in
        /// the work area, as `Windows::move_to` keeps it.
        pub(super) fn moved_frame(&self, frame: Rect, dx: i32, dy: i32) -> Rect {
            let area = self.set_area();
            let g = neo_atrium::layout::GLOW as i64;
            let lo_x = area.x as i64 + g;
            let lo_y = area.y as i64 + g;
            let hi_x = (area.right() as i64 - g - frame.w as i64).max(lo_x);
            let hi_y = (area.bottom() as i64 - g - frame.h as i64).max(lo_y);
            let x = (frame.x as i64 + dx as i64).clamp(lo_x, hi_x) as usize;
            let y = (frame.y as i64 + dy as i64).clamp(lo_y, hi_y) as usize;
            Rect::new(x, y, frame.w, frame.h)
        }

        fn set_area(&self) -> neo_atrium::Rect {
            self.area
        }

        /// The pointer's view of the windows (§2.5): the focused window's
        /// client rect and frame, whether it is Arthur's, and the other shown
        /// windows' frames, top first, with their client index. `fallback`
        /// is the client rect when no window is shown.
        #[allow(clippy::type_complexity)]
        pub(super) fn ctx(&self, fallback: Rect) -> (Rect, Rect, bool, [(Rect, usize); 5], usize) {
            let mut others = [(Rect::default(), 0); 5];
            let mut len = 0;
            let focused = self.set.focused();
            let mut front = (fallback, Rect::default(), true);
            for w in self.set.shown().rev() {
                if Some(w.id) == focused {
                    front = (
                        wm_rect(neo_atrium::windows::client_rect(&w.frame)),
                        wm_rect(w.frame),
                        w.id.client == super::ARTHUR,
                    );
                } else if len < others.len() {
                    others[len] = (wm_rect(w.frame), w.id.client);
                    len += 1;
                }
            }
            (front.0, front.1, front.2, others, len)
        }
    }

    impl Scene {
        /// The session ended: every window leaves the set (frozen or not),
        /// its planes go, and the places they held (with their lights) are
        /// returned for the caller to repaint.
        pub(super) fn win_clear_all(&mut self) -> [Rect; MAX_CLIENTS] {
            self.win_end_session();
            core::mem::take(&mut self.wins.cleared)
        }

        /// Review item 5: the session ended. Every window leaves the set
        /// (frozen or not) and its planes go; where each was (with its
        /// light) is kept for Home's return to repaint
        /// ([`win_clear_all`](Self::win_clear_all)). A new session starts
        /// with an empty set.
        pub(super) fn win_end_session(&mut self) {
            for index in 0..MAX_CLIENTS {
                let Some(id) = self.wins.ids[index].take() else {
                    continue;
                };
                if let Some(w) = self.wins.set.get(id) {
                    let place = wm_rect(neo_atrium::windows::glow_rect(&w.frame));
                    let kept = &mut self.wins.cleared[index];
                    *kept = if kept.is_empty() {
                        place
                    } else {
                        kept.union(&place)
                    };
                }
                let _ = self.wins.set.remove(id);
                self.wins.frames[index] = None;
                log(index, b"removed", 1);
            }
            self.wins.light = None;
        }

        /// The client whose window the set has focused (the top shown one).
        pub(super) fn win_focused_client(&self) -> Option<usize> {
            self.wins.set.focused().map(|id| id.client)
        }

        /// Whether the focused window is Arthur's (or none is focused).
        pub(super) fn win_focused_is_arthur(&self) -> bool {
            self.wins
                .set
                .focused()
                .is_none_or(|id| id.client == super::ARTHUR)
        }

        /// Step 3: the focused (non-Arthur) window's title-band drag released
        /// `(dx, dy)` from its press: moved in the set (clamped there), its
        /// frame repainted at the new place, and the old and the new place
        /// presented apart, with the outline erased.
        pub(super) fn win_move_focused(
            &mut self,
            dx: i32,
            dy: i32,
            outline: Rect,
        ) -> Result<(), i32> {
            let Some(id) = self.wins.set.focused() else {
                return Ok(());
            };
            let Some(w) = self.wins.set.get(id).copied() else {
                return Ok(());
            };
            let x = (w.frame.x as i64 + dx as i64).max(0) as usize;
            let y = (w.frame.y as i64 + dy as i64).max(0) as usize;
            let Ok((damage, frame)) = self.wins.set.move_to(id, x, y) else {
                return Ok(());
            };
            if frame != w.frame {
                self.win_paint_frame(id.client).map_err(|c| 100 + c)?;
                self.win_light().map_err(|c| 100 + c)?;
            }
            if !outline.is_empty() {
                self.present(true, outline).map_err(|c| 100 + c)?;
            }
            self.win_present(damage).map_err(|c| 100 + c)?;
            // After the present: a capture keyed on the line sees the move.
            if frame != w.frame {
                log_moved(id.client, frame);
            }
            Ok(())
        }

        /// Arthur's own move or resize: his window in the set takes his
        /// layout's frame, its plane is repainted, and the change presented.
        pub(super) fn win_arthur_reframed(&mut self) -> Result<(), i32> {
            let Some(id) = self.wins.id(super::ARTHUR) else {
                return Ok(());
            };
            let frame = self.chrome.layout.frame;
            let Ok(damage) = self.wins.set.set_frame(id, frame) else {
                return Ok(());
            };
            self.win_paint_frame(super::ARTHUR)?;
            self.win_light()?;
            self.win_present(damage)?;
            log_moved(super::ARTHUR, frame);
            Ok(())
        }

        /// Whether client `index`'s window is on screen (not minimised, not
        /// gone).
        pub(super) fn win_shown(&self, index: usize) -> bool {
            self.wins
                .id(index)
                .and_then(|id| self.wins.set.get(id))
                .is_some_and(|w| w.state == State::Shown)
        }
    }

    fn log_moved(index: usize, f: neo_atrium::Rect) {
        Line::new()
            .s(b"DESKTOP windows moved client=")
            .n(index as u64)
            .s(b" frame=")
            .n(f.x as u64)
            .s(b",")
            .n(f.y as u64)
            .s(b",")
            .n(f.w as u64)
            .s(b",")
            .n(f.h as u64)
            .s(b"\n")
            .emit();
    }

    fn log(index: usize, what: &[u8], n: u64) {
        Line::new()
            .s(b"DESKTOP windows ")
            .s(what)
            .s(b" client=")
            .n(index as u64)
            .s(b" n=")
            .n(n)
            .s(b"\n")
            .emit();
    }
}

/// Test only (`park-latch-test`, `desktop_park_latch_boot`): audit H1. A Spine
/// chip click latched in the same pass as Arthur's Yield must not make Home's
/// park spin, nor run when Arthur resumes.
#[cfg(feature = "park-latch-test")]
mod park_latch_test {
    use super::{Line, Scene};
    use core::sync::atomic::{AtomicU64, Ordering};

    /// Every `Scene::park` so far.
    pub static PARKS: AtomicU64 = AtomicU64::new(0);
    static AT_LATCH: AtomicU64 = AtomicU64::new(0);

    /// Latch a click on the Terminal chip (the first app chip, after
    /// Arthur's), as the pointer tick would.
    pub fn latch(scene: &mut Scene) {
        scene.chip_click = Some(super::apps::CHIP_APPS);
        AT_LATCH.store(PARKS.load(Ordering::Relaxed), Ordering::Relaxed);
        Line::new()
            .s(b"DESKTOP park test latched chip=terminal\n")
            .emit();
    }

    /// The session ends: is the click latched at the Yield still waiting?
    /// (Arthur's answer ends this boot test before a turn would run it; a
    /// latch left set would run on his next return instead.)
    pub fn at_end(scene: &Scene) {
        Line::new()
            .s(b"DESKTOP park test latch at end=")
            .s(if scene.chip_click.is_some() {
                b"set" as &[u8]
            } else {
                b"clear"
            })
            .s(b"\n")
            .emit();
    }

    /// Home returned: how many times it parked since the latch.
    pub fn report() {
        let parks = PARKS
            .load(Ordering::Relaxed)
            .saturating_sub(AT_LATCH.load(Ordering::Relaxed));
        Line::new()
            .s(b"DESKTOP park test home parks=")
            .n(parks)
            .s(b"\n")
            .emit();
    }
}

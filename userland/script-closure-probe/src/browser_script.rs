// SPDX-License-Identifier: MPL-2.0
//! OT-61 S4a/S4b: the browser app with script, in a LogansOS window
//! (docs/THINK-2026-12-05-ot61-s4-into-the-window.md).
//!
//! With `browser-script` on, xtask stages this as `/modules/neo-browser` in
//! place of L5's `layout-smoke` `browser`; off, it isn't in the image at all.
//! It is an OT-88 client of neo-init's desktop session, on real std, and its
//! session channel is its only channel. In order:
//!
//! 1. **The handshake first**, exactly L5's (`layout-smoke/src/browser.rs`),
//!    because the WM's is bounded (2 s from the spawn) and the engine takes
//!    far longer to start under TCG: the 640 x 400 surface, its channel, the
//!    XRGB buffer filled white and committed, the focus request and the
//!    ACTIVATE-only activator granted to the WM. Then it answers the WM's
//!    first `K` (the launch brings it to the front).
//! 2. **The engine**, S3a's: SpiderMonkey, the host (`host.rs`) playing the
//!    constellation for one pipeline, and S3's page in a 640 x 400 viewport.
//! 3. **The OT-88 loop**: each pass pumps the host for 10 ms, then polls the
//!    session channel without parking: a `K` is answered with `D` (after
//!    draining stale input), and a closed channel ends the app. It runs until
//!    the timer's change has been displayed and the load has completed.
//! 4. **The frames**: F0 (the first display list after the script's `ready`)
//!    and F1 (the first after the timer's log) are drawn with WebRender on
//!    SWGL at 640 x 400 (`render::draw_sized`), flipped into the window's
//!    buffer (SWGL writes bottom row first), checked pixel by pixel against
//!    the hand-derived frame, hashed as L5 hashes (FNV-1a over RGB, top row
//!    first) and committed. The WM presents a shown client's commit before it
//!    replies, so after `ok(..) F1 on screen` the scenario's screendump holds
//!    F1, which xtask checks against its own hand-derived frame.
//! 4b. **The click** (S4b): the scenario moves the pointer onto the
//!    window's (50, 50) and clicks. The real WM forwards the press and the
//!    release to the app's focus as kind-3 events at surface-local points
//!    (its grab), and the app hands each to the script thread as a
//!    compositor would (`send_input`, S3b's). Script fires `click`, `#a`
//!    widens to 200 px, and F2, the first list after the `click` log, is
//!    drawn, checked and committed as F0 and F1 are (`ok(25) F2 on screen`).
//! 5. **Teardown** when the session closes: `ExitScriptThread` (the script
//!    thread joins, then the font service), then exit 0. Each frame's
//!    WebRender instance was already shut down when it was drawn (CP-111).
//!
//! A failure prints `FAIL(n)` and exits `n`.
#![no_main]
#![feature(random)]
#![feature(neoplutarch_ext)]

mod app_end;
mod check7_logic;
mod click_logic;
mod host;
mod render;
mod teardown_logic;

use std::convert::Infallible;
use std::io::ErrorKind;
use std::os::neoplutarch::atrium::{self, BufferDesc, META_USE, Role, rights};
use std::os::neoplutarch::io::RawHandle;
use std::os::neoplutarch::{HandleKind, channel, handles, input};
use std::time::{Duration, Instant};

use app_end::End;
use check7_logic::displayed_after;
use click_logic::{CLICK_AT, Pointer, decode, one_click_at};
use embedder_traits::{
    InputEvent, MouseButton, MouseButtonAction, MouseButtonEvent, MouseMoveEvent, WebViewPoint,
};
use host::Host;
use nmc1_client::{
    FOCUS_REASON_USER_ACTIVATION, Identity, Message, OP_CREATE_SURFACE, OP_FOCUS_REQUEST,
    OP_IMPORT_ATTACH_BUFFER, REPLY_LEN, ROLE_TEXT,
};
use script_traits::MouseButtons;
use teardown_logic::{Teardown, both_ended};

const TAG: &str = "[ browser-script ]";

const W: usize = 640;
const H: usize = 400;
const STRIDE: usize = W * 4;

/// The browser's surface namespace and buffer provenance (libneo's
/// `atrium_launch::BROWSER_*`, which the WM keys its import by), as L5's.
const NAMESPACE: u64 = 0x4252_5753_4150_0001;
const BUFFER_PROVENANCE: u64 = 0x4252_5753_4255_0001;

/// The kernel's channel rights a granted surface channel carries (libneo's
/// `FULL_CHANNEL_RIGHTS`): every meta right, and SEND | RECV | CLOSE.
const CHANNEL_META: u8 = 0x0F;
const CHANNEL_SEMANTIC: u8 = 0x07;

/// How long the engine may take, from the page's spawn, to display the
/// timer's change and complete the load (S3a's bound).
const ENGINE_BOUND: Duration = Duration::from_secs(60);
/// How long the click may take to arrive and be displayed once F1 is on
/// screen (S3b's bound; the scenario moves and clicks right after F1).
const CLICK_BOUND: Duration = Duration::from_secs(60);

/// S3's page (THINK-2026-12-04-ot61-s3-render-loop.md §4): the timer (S4a)
/// and the click (S4b), as S3a's and S3b's probes have them.
const SCRIPT: &str = r#"const a=document.getElementById("a");setTimeout(()=>{a.style.background="rgb(0,0,255)";console.log("timer")},50);a.onclick=()=>{a.style.width="200px";console.log("click")};console.log("ready")"#;

fn page() -> String {
    format!(
        "<!doctype html><html><head><style>html,body{{margin:0;padding:0;background:rgb(255,255,255)}}#a{{position:absolute;left:0;top:0;width:100px;height:100px;background:rgb(255,0,0)}}</style></head><body><div id=a></div><script>{SCRIPT}</script></body></html>"
    )
}

fn check(code: i32, what: &str, ok: bool) {
    host::check(TAG, code, what, ok);
}

fn must<T>(code: i32, what: &str, r: std::io::Result<T>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => {
            println!("{TAG} FAIL({code}) {what}: {e:?}");
            std::process::exit(code);
        }
    }
}

/// The hand-derived frame at CSS (`x`, `y`), as RGB: `#a` (0..`width` x
/// 0..100: 100 before the click, 200 after) in `a`'s colour, white elsewhere.
/// Written from the page's rectangle alone, sharing no code with the renderer.
fn expected(a: [u8; 3], width: usize, x: usize, y: usize) -> [u8; 3] {
    if x < width && y < 100 {
        a
    } else {
        [0xFF, 0xFF, 0xFF]
    }
}
const RED: [u8; 3] = [0xFF, 0x00, 0x00];
const BLUE: [u8; 3] = [0x00, 0x00, 0xFF];

/// FNV-1a 64 over the frame's RGB bytes, top row first (L5's frame hash; the
/// scenario computes the same over its own hand-derived frame).
fn frame_hash(fb: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for y in 0..H {
        for x in 0..W {
            let p = &fb[y * STRIDE + x * 4..][..3];
            for b in [p[2], p[1], p[0]] {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

fn send(chan: RawHandle, m: &Message) -> bool {
    matches!(channel::send(chan, m.as_bytes()), Ok(n) if n == m.len)
}

/// Once the engine runs, a check prints as `check` does but never exits:
/// it returns the [`End`] that the app's one teardown handles.
fn verify(code: i32, what: &str, ok: bool) -> Result<(), End> {
    if ok {
        println!("{TAG} ok({code}) {what}");
    } else {
        println!("{TAG} FAIL({code}) {what}");
    }
    app_end::verify(code, ok)
}

/// The app's channel as [`app_end::Peer`]: the surface channel a commit's
/// send and reply go over.
struct Chan(RawHandle);

impl app_end::Peer for Chan {
    fn send(&mut self, msg: &[u8]) -> std::io::Result<usize> {
        channel::send(self.0, msg)
    }
    fn recv(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        channel::recv(self.0, buf)
    }
}

/// The app's host as [`app_end::Engine`].
struct Engine(Host);

impl app_end::Engine for Engine {
    fn exit(self) -> bool {
        self.0.exit()
    }
}

/// The app's log, for `app_end`'s lines.
fn log(line: &str) {
    println!("{TAG} {line}");
}

/// The WM's reply to request `id` (`opcode`), which must be a success.
fn reply(code: i32, chan: RawHandle, opcode: u16, id: u64) -> Identity {
    let mut b = [0u8; REPLY_LEN];
    let n = must(code, "receive the WM's reply", channel::recv(chan, &mut b));
    match nmc1_client::decode_reply(&b[..n]) {
        Ok(r) if r.opcode == opcode && r.request_id == id && r.status == 0 => r.identity,
        other => {
            println!("{TAG} FAIL({code}) the WM's reply to opcode {opcode}: {other:?}");
            std::process::exit(code);
        }
    }
}

/// The WM grants a channel over `chan`: O, R, the grant, A.
fn recv_channel(code: i32, chan: RawHandle) -> RawHandle {
    let mut b = [0u8; 1];
    let offered = matches!(channel::recv(chan, &mut b), Ok(1)) && b[0] == b'O';
    check(code, "the WM offers the surface channel (O)", offered);
    must(code, "answer R", channel::send(chan, b"R"));
    let got = must(
        code,
        "receive the surface channel",
        channel::recv_grant(chan, CHANNEL_META, CHANNEL_SEMANTIC),
    );
    must(code, "acknowledge A", channel::send(chan, b"A"));
    got
}

/// The window: what the handshake set up.
struct Window {
    session: RawHandle,
    surface: RawHandle,
    buffer: RawHandle,
    identity: Identity,
    focus: RawHandle,
    /// The client mapping of `buffer`, `STRIDE * H` bytes.
    base: *mut u8,
    request: u64,
    serial: u64,
}

impl Window {
    fn next(&mut self) -> u64 {
        self.request += 1;
        self.request
    }

    fn fb(&mut self) -> &mut [u8] {
        // SAFETY: the client mapping covers the buffer's STRIDE * H bytes and
        // is this process's until it exits; only the app's thread touches it.
        unsafe { std::slice::from_raw_parts_mut(self.base, STRIDE * H) }
    }

    /// Commit the whole surface: on the buffer, then `COMMIT_DAMAGE` with the
    /// next serial, and the WM's reply (checks `code` and `code + 1`;
    /// [`app_end::commit`], which a host test drives). A closed session or
    /// surface is [`End::Closed`], never an exit here (Chad's T6): the
    /// caller's teardown runs either way.
    fn commit(&mut self, code: i32) -> Result<(), End> {
        self.serial += 1;
        let id = self.next();
        let buffer = self.buffer;
        app_end::commit(
            &mut Chan(self.surface),
            || atrium::commit_damage(buffer, 0, 0, W as u16, H as u16).map(|_| ()),
            self.identity,
            self.serial,
            id,
            (0, 0, W as u16, H as u16),
            code,
            &mut log,
        )
    }
}

/// 1. Join the session (L5's handshake, in its order). Nothing of the engine
/// runs yet, so a failure here exits at once.
fn handshake() -> Window {
    let session = handles()
        .find(|(_, info)| info.kind == HandleKind::Channel)
        .map(|(h, _)| h);
    let Some(session) = session else {
        check(20, "the launcher handed us a session channel", false);
        unreachable!()
    };
    let unnamed = Identity {
        namespace_id: NAMESPACE,
        surface_id: 0,
        surface_cap_provenance: 0,
    };
    let m = nmc1_client::create_surface(1, unnamed, ROLE_TEXT, W as u32, H as u32, 0x42);
    check(21, "send CREATE_SURFACE", send(session, &m));
    let identity = reply(22, session, OP_CREATE_SURFACE, 1);
    let surface = recv_channel(23, session);
    must(24, "send B", channel::send(session, b"B"));

    let desc = BufferDesc::xrgb(W as u32, H as u32, STRIDE as u32);
    let buffer = must(25, "create the 640x400 XRGB buffer", atrium::create(desc));
    let base = must(26, "map it read-write", atrium::map(buffer, Role::Client));
    let mut window = Window {
        session,
        surface,
        buffer,
        identity,
        focus: 0,
        base,
        request: 1,
        serial: 0,
    };
    window.fb().fill(0xFF);

    let import = window.next();
    let m = nmc1_client::import_attach_buffer(import, identity, 1, BUFFER_PROVENANCE);
    check(27, "send IMPORT_ATTACH_BUFFER", send(surface, &m));
    let mut b = [0u8; 1];
    let ready = matches!(channel::recv(surface, &mut b), Ok(1)) && b[0] == b'R';
    check(28, "the WM is ready for the buffer (R)", ready);
    must(
        29,
        "grant the buffer: USE, MAP_READ | QUERY | PRESENT",
        channel::grant(
            surface,
            buffer,
            META_USE,
            rights::MAP_READ | rights::QUERY | rights::PRESENT,
        ),
    );
    reply(30, surface, OP_IMPORT_ATTACH_BUFFER, import);
    if let Err(end) = window.commit(31) {
        // No engine yet: nothing to tear down.
        println!("{TAG} the first frame's commit ended the app: {end:?}");
        std::process::exit(app_end::exit_code(end, true));
    }
    println!("{TAG} ok(33) the WM took the first (white) frame");

    let focus = must(34, "create an input focus", input::create());
    let activator = must(35, "mint its activator", input::mint_activator(focus));
    let id = window.next();
    let m = nmc1_client::focus_request(id, identity, FOCUS_REASON_USER_ACTIVATION, 1);
    check(36, "send FOCUS_REQUEST", send(surface, &m));
    reply(37, surface, OP_FOCUS_REQUEST, id);
    must(
        38,
        "grant the WM the ACTIVATE-only activator",
        channel::grant(session, activator, META_USE, input::ACTIVATE),
    );
    window.focus = focus;
    println!("{TAG} ready");
    window
}

/// One look at the session: wait for the WM's next `K` (`park`), or poll
/// without parking (OT-88: a client in front polls). A `K` is answered with
/// `D` after dropping what queued before it (L5's turn). A closed session is
/// [`End::Closed`].
fn turn(window: &Window, park: bool) -> Result<(), End> {
    let mut byte = [0u8; 1];
    let got = if park {
        channel::recv(window.session, &mut byte)
    } else {
        channel::try_recv(window.session, &mut byte)
    };
    match got {
        Ok(1) if byte[0] == b'K' => {
            let mut drained = 0;
            while drained < 256 && input::recv(window.focus).is_ok() {
                drained += 1;
            }
            if let Err(e) = channel::send(window.session, b"D") {
                println!("{TAG} answer D: {e:?}");
                return Err(app_end::on_error(e.kind(), 39));
            }
            println!("{TAG} turn: discarded {drained}");
            Ok(())
        }
        Ok(_) => verify(40, "the WM sent only K", false),
        Err(e) if !park && e.kind() == ErrorKind::WouldBlock => Ok(()),
        Err(e) => {
            if e.kind() != ErrorKind::BrokenPipe {
                println!("{TAG} FAIL(41) session receive: {e:?}");
            }
            Err(app_end::on_error(e.kind(), 41))
        }
    }
}

/// The send stamp of the first console message whose text is `text`.
fn logged(host: &Host, text: &str) -> Option<Instant> {
    host.seen
        .console
        .iter()
        .zip(&host.seen.console_stamps)
        .find(|(t, _)| t.as_str() == text)
        .map(|(_, &at)| at)
}

/// Hand one forwarded event to the script thread, as the compositor would
/// (as S3b's probe does, `script_click.rs`).
fn forward(host: &mut Host, event: Pointer) -> bool {
    let point = |x: i16, y: i16| WebViewPoint::Page(euclid::Point2D::new(x as f32, y as f32));
    let (input, x, y, pressed) = match event {
        Pointer::Move { x, y, primary } => (
            InputEvent::MouseMove(MouseMoveEvent::new(point(x, y))),
            x,
            y,
            if primary {
                MouseButtons::Primary
            } else {
                MouseButtons::empty()
            },
        ),
        Pointer::Down { x, y } => (
            InputEvent::MouseButton(MouseButtonEvent::new(
                MouseButtonAction::Down,
                MouseButton::Primary,
                point(x, y),
            )),
            x,
            y,
            MouseButtons::Primary,
        ),
        Pointer::Up { x, y } => (
            InputEvent::MouseButton(MouseButtonEvent::new(
                MouseButtonAction::Up,
                MouseButton::Primary,
                point(x, y),
            )),
            x,
            y,
            MouseButtons::empty(),
        ),
    };
    let sent = host.send_input(input, x as f32, y as f32, pressed);
    println!("{TAG} SendInputEvent {event:?} pressed={pressed:?}: sent={sent}");
    sent
}

/// Draw the first kept list sent after `anchor` into the window, flipped to
/// top row first, check every pixel against the hand-derived frame with `#a`
/// in `colour`, log its hash, and commit it. Returns how its renderer's
/// threads ended. A failed check or a closed session is an [`End`].
fn show(
    host: &Host,
    window: &mut Window,
    frame: &str,
    anchor: Instant,
    colour: [u8; 3],
    width: usize,
    code: i32,
) -> Result<Teardown, End> {
    let list = {
        let mut paint = host.paint.lock().expect("the paint log");
        let i = paint.kept.iter().position(|(sent, ..)| *sent > anchor);
        i.map(|i| paint.kept.remove(i))
    };
    let Some(list) = list else {
        println!("{TAG} {frame}: no display list after its anchor");
        verify(code, &format!("{frame} is drawn"), false)?;
        unreachable!()
    };
    let (gl, teardown) = match render::draw_sized(list, W, H) {
        Ok(drawn) => drawn,
        Err(e) => {
            println!("{TAG} {frame}: {e}");
            verify(code, &format!("{frame} is drawn"), false)?;
            unreachable!()
        }
    };
    println!("{TAG} {frame} renderer teardown: {teardown:?}");
    verify(
        code,
        &format!("{frame} is drawn by WebRender on SWGL at 640x400"),
        gl.len() == STRIDE * H,
    )?;
    let fb = window.fb();
    for y in 0..H {
        let from = (H - 1 - y) * STRIDE;
        fb[y * STRIDE..(y + 1) * STRIDE].copy_from_slice(&gl[from..from + STRIDE]);
    }
    let mut wrong = 0usize;
    let mut first = None;
    for y in 0..H {
        for x in 0..W {
            let p = &fb[y * STRIDE + x * 4..][..3];
            let got = [p[2], p[1], p[0]];
            if got != expected(colour, width, x, y) {
                wrong += 1;
                first.get_or_insert((x, y, got));
            }
        }
    }
    if let Some((x, y, got)) = first {
        println!("{TAG} {frame}: {wrong} wrong pixels; first at ({x},{y}): rgb {got:02x?}");
    }
    verify(
        code + 1,
        &format!("every pixel of {frame} == the hand-derived frame, top row first"),
        wrong == 0,
    )?;
    println!("{TAG} {frame} fnv1a64={:016x}", frame_hash(fb));
    window.commit(code + 2)?;
    Ok(teardown)
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    neo_crt::init();
    println!("{TAG} start: S3's page, with script, in a LogansOS window (640x400)");
    host::run_on_big_stack("browser-script", run)
}

fn run() -> i32 {
    // 1. The handshake, before anything slow.
    let mut window = handshake();
    if let Err(end) = turn(&window, true) {
        // Still no engine: nothing to tear down.
        println!("{TAG} the first turn ended the app: {end:?}");
        return app_end::exit_code(end, true);
    }

    // 2. The engine. From here on, every way out returns an `End` from
    // `serve`, and `finish` tears the engine down before the process exits.
    let _js = script::init();
    let mut host = Host::create(TAG);
    host.paint.lock().expect("the paint log").keep_lists = true;
    let end = match serve(&mut host, &mut window) {
        Err(end) => end,
        Ok(never) => match never {},
    };
    finish(host, end)
}

/// 2-4 and the WM's later turns: the engine runs the page, the frames go into
/// the window, and then the app answers the WM until the session closes.
/// Returns only how it ended.
fn serve(host: &mut Host, window: &mut Window) -> Result<Infallible, End> {
    verify(1, "ScriptThread::create returned", true)?;
    let sent = host.spawn_sized(page(), W as f32, H as f32);
    verify(
        2,
        "SpawnPipeline with S3's page was sent (640x400 viewport)",
        sent,
    )?;

    // 3. The OT-88 loop: pump, then poll the session, until the timer's
    // change has been displayed and the load has completed.
    let engine_done = |seen: &host::Observed, paint: &host::PaintLog| {
        let timer = seen
            .console
            .iter()
            .zip(&seen.console_stamps)
            .find(|(t, _)| t.as_str() == "timer")
            .map(|(_, &at)| at);
        displayed_after(&paint.display_lists, timer) && seen.complete_at.is_some()
    };
    let started = Instant::now();
    let mut polls = 0u64;
    loop {
        host.pump(Duration::from_millis(10), engine_done);
        polls += 1;
        turn(window, false)?;
        let done = engine_done(&host.seen, &host.paint.lock().expect("the paint log"));
        if done || started.elapsed() >= ENGINE_BOUND {
            break;
        }
    }
    println!(
        "{TAG} engine loop: {polls} passes in {:?}, the session polled after each",
        started.elapsed()
    );
    let ready = logged(host, "ready");
    verify(
        3,
        "the page's script ran (console.log \"ready\")",
        ready.is_some(),
    )?;
    host.print_load_log();
    verify(
        4,
        "the load completed (LoadStatus::Complete)",
        host.seen.complete_at.is_some(),
    )?;
    let timer = logged(host, "timer");
    verify(
        5,
        "the setTimeout fired (console.log \"timer\")",
        timer.is_some(),
    )?;

    // 4. The frames, in order, into the window.
    let f0 = show(host, window, "F0", ready.expect("checked"), RED, 100, 6)?;
    println!("{TAG} ok(10) F0 on screen");
    let f1 = show(host, window, "F1", timer.expect("checked"), BLUE, 100, 11)?;
    verify(
        15,
        "both frames' WebRender instances shut down: the scene builder and render backend loops ended, and every worker of the pool ran its exit handler",
        both_ended(&[Some(f0), Some(f1)]),
    )?;
    // The WM presents a shown client's commit before it replies, so F1 is on
    // screen now (the scenario's capture waits for this line).
    println!("{TAG} ok(16) F1 on screen");

    // S4b: the click, through the real WM. The scenario moves the pointer
    // onto the window's (50, 50) and clicks; the WM forwards the press and
    // the release to our focus as kind-3 events at surface-local points
    // (its grab), and each goes to the script thread as the compositor
    // would send it. The loop keeps polling the session (OT-88); a closed
    // session ends it through the one teardown, as everywhere else.
    let f1_shown = Instant::now();
    let mut events = Vec::new();
    let mut all_sent = true;
    let mut refused = 0u64;
    loop {
        host.pump(Duration::from_millis(10), |_, _| false);
        turn(window, false)?;
        loop {
            match input::recv(window.focus) {
                Ok(raw) => {
                    let event = decode(raw);
                    println!("{TAG} input event {raw:02x?}: {event:?}");
                    if let Some(event) = event {
                        events.push(event);
                        all_sent &= forward(host, event);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                    refused += 1;
                    break;
                }
                Err(e) => {
                    println!("{TAG} input::recv: {e:?}");
                    break;
                }
            }
        }
        let clicked = logged(host, "click");
        let drawn = displayed_after(
            &host.paint.lock().expect("the paint log").display_lists,
            clicked,
        );
        if drawn || f1_shown.elapsed() >= CLICK_BOUND {
            break;
        }
    }
    println!(
        "{TAG} pointer events received: {events:?}; polls refused (focus not live): {refused}"
    );
    verify(
        18,
        "the click arrived from the WM as forwarded events: one press and one release, both at (50,50)",
        one_click_at(&events, CLICK_AT),
    )?;
    verify(
        19,
        "every forwarded event was handed to the script thread (SendInputEvent)",
        all_sent && !events.is_empty(),
    )?;
    let clicks = host
        .seen
        .console
        .iter()
        .filter(|t| t.as_str() == "click")
        .count();
    verify(
        20,
        "script fired click on #a, once (console.log \"click\")",
        clicks == 1,
    )?;
    let clicked = logged(host, "click").expect("checked");
    let f2 = show(host, window, "F2", clicked, BLUE, 200, 21)?;
    verify(
        24,
        "F2's WebRender instance shut down: the scene builder and render backend loops ended, and every worker of the pool ran its exit handler",
        f2.all_ended(),
    )?;
    // As F1's: F2 is on screen now (the scenario's capture waits for this).
    println!("{TAG} ok(25) F2 on screen");

    // 5. The WM's later turns, until the session closes.
    loop {
        turn(window, true)?;
    }
}

/// The one teardown (Chad's T6): whatever ended the app, `ExitScriptThread`
/// joins the script thread and then the font service before the process
/// exits ([`app_end::finish`], which a host test drives).
fn finish(host: Host, end: End) -> i32 {
    app_end::finish(Engine(host), end, &mut log)
}

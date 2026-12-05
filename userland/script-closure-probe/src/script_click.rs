// SPDX-License-Identifier: MPL-2.0
//! OT-61 S3b: a real click reaches the page's script through the kernel's
//! input path, and the frame after it is drawn
//! (docs/THINK-2026-12-04-ot61-s3-render-loop.md §3 D1, §4 F2).
//!
//! The host is S1-S3a's (`host.rs`). The page is S3a's with its `onclick`:
//! a click on `#a` widens it from 100 to 200 px. After the timer's change has
//! been drawn (the page's pre-click state), the probe:
//!
//! 1. creates an input focus and checks it refuses input (`input::recv` is
//!    `PermissionDenied`: a content process can't make its own focus live);
//! 2. grants the ACTIVATE-only activator to the stand-in WM over its one
//!    channel, as the browser at L5 grants it to neo-init's WM
//!    (`layout-smoke/src/browser.rs`). The WM (neo-worker's
//!    `script-click-wm` role) holds the input-system capability; this process
//!    never does;
//! 3. plays the compositor: each forwarded pointer event (`input::recv`,
//!    kind 3, surface-local) goes to the script thread as `SendInputEvent`,
//!    its hit test being the viewport point (`host.rs`, `send_input`).
//!
//! QEMU's real usb-mouse makes the click (xtask's HMP script, once the WM
//! logs that its route is live). Script synthesizes `click` from the press
//! and the release, and F2, the first display list after the click's log, is
//! drawn with WebRender on SWGL and checked: THINK §4's probes, then every
//! pixel against the hand-derived frame, then the recorded hash.
#![no_main]
#![feature(random)]
#![feature(neoplutarch_ext)]

mod check7_logic;
mod click_logic;
mod host;
mod render;
mod teardown_logic;

use std::io::ErrorKind;
use std::os::neoplutarch::atrium::META_USE;
use std::os::neoplutarch::io::RawHandle;
use std::os::neoplutarch::{HandleKind, channel, handles, input};
use std::time::{Duration, Instant};

use check7_logic::displayed_after;
use click_logic::{CLICK_AT, F2_HASH, Pointer, decode, f2_frame, first_difference, one_click_at};
use embedder_traits::{
    InputEvent, MouseButton, MouseButtonAction, MouseButtonEvent, MouseMoveEvent, WebViewPoint,
};
use host::Host;
use script_traits::MouseButtons;

const TAG: &str = "[ script-click ]";

/// The page's one script, `S` in THINK §4: S3a's timer, and the click.
const SCRIPT: &str = r#"const a=document.getElementById("a");setTimeout(()=>{a.style.background="rgb(0,0,255)";console.log("timer")},50);a.onclick=()=>{a.style.width="200px";console.log("click")};console.log("ready")"#;

fn page() -> String {
    format!(
        "<!doctype html><html><head><style>html,body{{margin:0;padding:0;background:rgb(255,255,255)}}#a{{position:absolute;left:0;top:0;width:100px;height:100px;background:rgb(255,0,0)}}</style></head><body><div id=a></div><script>{SCRIPT}</script></body></html>"
    )
}

// The expected pixels, as SWGL's bytes in memory order (B, G, R, A), written
// out by hand.
const BLUE: [u8; 4] = [0xFF, 0x00, 0x00, 0xFF];
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

/// THINK §4's F2 probes: `#a` is now 0..200 x 0..100.
const F2_PROBES: &[(usize, usize, [u8; 4])] = &[
    (50, 50, BLUE),
    (150, 50, BLUE),
    (250, 50, WHITE),
    (50, 150, WHITE),
];

/// How long the click may take to arrive and be drawn, from the grant. The
/// HMP script waits for the WM's "route live" line, then sends three monitor
/// commands; under TCG a minute is generous, and a miss is reported.
const CLICK_BOUND: Duration = Duration::from_secs(60);

fn check(code: i32, what: &str, ok: bool) {
    host::check(TAG, code, what, ok);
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

/// The process's one channel: to the stand-in WM.
fn wm_channel() -> Option<RawHandle> {
    handles()
        .find(|(_, info)| info.kind == HandleKind::Channel)
        .map(|(h, _)| h)
}

/// Hand one forwarded event to the script thread, as the compositor would.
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

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    neo_crt::init();
    println!(
        "{TAG} start: a usb-mouse click through the kernel's pointer route to the page's script"
    );
    host::run_on_big_stack("script-click-host", run)
}

fn run() -> i32 {
    // SpiderMonkey for this process, kept alive for the run.
    let _js = script::init();

    let mut host = Host::create(TAG);
    host.paint.lock().expect("the paint log").keep_lists = true;
    check(1, "ScriptThread::create returned", true);
    let sent = host.spawn(page());
    check(2, "SpawnPipeline with the srcdoc page was sent", sent);

    // The pre-click state: the timer's change has been displayed and the
    // load has completed (or 60 s pass).
    host.pump(Duration::from_secs(60), |seen, paint| {
        let timer = seen
            .console
            .iter()
            .zip(&seen.console_stamps)
            .find(|(t, _)| t.as_str() == "timer")
            .map(|(_, &at)| at);
        displayed_after(&paint.display_lists, timer) && seen.complete_at.is_some()
    });
    check(
        3,
        "the page's script ran (console.log \"ready\")",
        logged(&host, "ready").is_some(),
    );
    host.print_load_log();
    check(
        4,
        "the load completed (LoadStatus::Complete)",
        host.seen.complete_at.is_some(),
    );
    let timer = logged(&host, "timer");
    check(
        5,
        "the setTimeout fired and a display list followed it (the page's pre-click state)",
        displayed_after(
            &host.paint.lock().expect("the paint log").display_lists,
            timer,
        ),
    );

    // The focus, and the grant to the stand-in WM.
    let focus = input::create();
    println!("{TAG} input::create: {focus:?}");
    let refused = focus.as_ref().is_ok_and(|&f| {
        input::recv(f).err().map(|e| e.kind()) == Some(ErrorKind::PermissionDenied)
    });
    check(
        6,
        "the probe's own input focus refuses input until the WM makes it live (input::recv: PermissionDenied)",
        refused,
    );
    let focus = focus.expect("checked");
    let wm = wm_channel();
    println!("{TAG} the WM's channel: {wm:?}");
    let granted = wm.is_some_and(|wm| {
        let activator = input::mint_activator(focus);
        println!("{TAG} input::mint_activator: {activator:?}");
        activator.is_ok_and(|a| {
            let r = channel::grant(wm, a, META_USE, input::ACTIVATE);
            println!("{TAG} channel::grant(activator): {r:?}");
            r.is_ok()
        })
    });
    check(
        7,
        "the ACTIVATE-only activator was granted to the stand-in WM over the probe's one channel",
        granted,
    );
    let granted_at = Instant::now();

    // Play the compositor until the click's display list has been sent.
    let mut live = false;
    let mut events = Vec::new();
    let mut all_sent = true;
    let mut wm_gone = false;
    loop {
        host.pump(Duration::from_millis(10), |_, _| false);
        // The WM never sends on the channel; it holds its end until this
        // process exits. A closed end means the WM died, and its pointer
        // route with it (`InputFocus::drop`: the mouse falls back to ADR-074's
        // kind-2 reports, which `decode` ignores). Say so now rather than
        // wait out the click's bound.
        if let Some(wm) = wm {
            match channel::try_recv(wm, &mut [0u8; 1]) {
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) if e.kind() == ErrorKind::BrokenPipe => {
                    println!(
                        "{TAG} the WM's channel closed after {:?}, before the click was drawn: the WM exited and its pointer route is gone (events so far: {events:?})",
                        granted_at.elapsed()
                    );
                    wm_gone = true;
                    break;
                }
                other => println!("{TAG} channel::try_recv(the WM's channel): {other:?}"),
            }
        }
        loop {
            match input::recv(focus) {
                Ok(raw) => {
                    live = true;
                    let event = decode(raw);
                    println!("{TAG} input event {raw:02x?}: {event:?}");
                    if let Some(event) = event {
                        events.push(event);
                        all_sent &= forward(&mut host, event);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    if !live {
                        live = true;
                        println!(
                            "{TAG} focus live after {:?}: the WM activated it",
                            granted_at.elapsed()
                        );
                    }
                    break;
                }
                Err(e) if e.kind() == ErrorKind::PermissionDenied => break,
                Err(e) => {
                    println!("{TAG} input::recv: {e:?}");
                    break;
                }
            }
        }
        let clicked = logged(&host, "click");
        let drawn = displayed_after(
            &host.paint.lock().expect("the paint log").display_lists,
            clicked,
        );
        if drawn || granted_at.elapsed() >= CLICK_BOUND {
            break;
        }
    }
    println!("{TAG} pointer events received: {events:?}");

    check(
        8,
        "the WM made the focus live (input::recv stopped refusing)",
        live,
    );
    check(
        9,
        "the click arrived through the kernel's pointer route as forwarded events: one press and one release, both at (50,50), with the WM up throughout",
        one_click_at(&events, CLICK_AT) && !wm_gone,
    );
    check(
        10,
        "every forwarded event was handed to the script thread (SendInputEvent)",
        all_sent && !events.is_empty(),
    );
    let clicks = host
        .seen
        .console
        .iter()
        .filter(|t| t.as_str() == "click")
        .count();
    check(
        11,
        "script fired click on #a, once (console.log \"click\")",
        clicks == 1,
    );
    let clicked = logged(&host, "click").expect("checked");
    check(
        12,
        "a display list was sent after the click's log",
        displayed_after(
            &host.paint.lock().expect("the paint log").display_lists,
            Some(clicked),
        ),
    );

    // F2: the first kept list sent after the click's log.
    let list = {
        let mut paint = host.paint.lock().expect("the paint log");
        let i = paint.kept.iter().position(|(sent, ..)| *sent > clicked);
        i.map(|i| paint.kept.remove(i))
    };
    let drawn = list.map(render::draw);
    let (fb, teardown) = match drawn {
        Some(Ok(drawn)) => drawn,
        Some(Err(e)) => {
            println!("{TAG} F2: {e}");
            (Vec::new(), Default::default())
        }
        None => {
            println!("{TAG} F2: no display list after the click's log");
            (Vec::new(), Default::default())
        }
    };
    check(
        13,
        "F2, the first display list after the click, is drawn by WebRender on SWGL",
        !fb.is_empty(),
    );
    println!("{TAG} F2 renderer teardown: {teardown:?}");
    let mut probed = true;
    for &(x, y, want) in F2_PROBES {
        let got = render::pixel(&fb, x, y);
        println!("{TAG} F2 ({x},{y}): got {got:02x?} want {want:02x?}");
        probed &= got == want;
    }
    check(
        14,
        "F2's probes == the hand-derived frame (#a blue and 200 px wide, outside white)",
        probed,
    );
    let difference = first_difference(&fb, &f2_frame());
    if let Some(((x, y), n)) = difference {
        println!(
            "{TAG} F2: {n} pixels differ from the hand-derived frame; first at ({x},{y}): {:02x?}",
            render::pixel(&fb, x, y)
        );
    }
    let hash = render::fnv1a(&fb);
    println!("{TAG} F2 hash {hash:016x} (recorded {F2_HASH:016x})");
    check(
        15,
        "every pixel of F2 == the hand-derived frame, and its hash == the recorded value",
        difference.is_none() && hash == F2_HASH,
    );

    // CP-111, as S3a's check 11: the renderer's threads ended (teardown_logic.rs
    // says what that proves, and what it doesn't).
    check(
        16,
        "F2's WebRender instance shut down: the scene builder and render backend loops ended, and every worker of the pool ran its exit handler",
        teardown.all_ended(),
    );

    let joined = host.exit();
    check(
        17,
        "ExitScriptThread: the script thread joined, then the font service exited",
        joined,
    );
    println!("{TAG} done");
    0
}

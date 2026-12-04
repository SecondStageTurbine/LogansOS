// SPDX-License-Identifier: MPL-2.0
//! OT-61 S3a: the script thread's rendering loop draws a post-load change
//! (docs/THINK-2026-12-04-ot61-s3-render-loop.md).
//!
//! The host is S1-S2's (`host.rs`), keeping each display list to draw. The
//! page's script sets a `setTimeout`; when it fires, its callback turns `#a`
//! blue. The first display list (F0, when the page source has loaded) and the
//! first one sent after the timer's log (F1, S2's deferred check) are drawn
//! with WebRender on SWGL (`render.rs`, L3's recipe) and checked with
//! hand-derived pixel probes, 50 px inside every edge.
#![no_main]
#![feature(random)]

mod check7_logic;
mod host;
mod render;
mod teardown_logic;

use std::time::{Duration, Instant};

use check7_logic::displayed_after;
use host::Host;
use teardown_logic::{Teardown, both_ended};

const TAG: &str = "[ script-render ]";

/// The page's one script, `S` in THINK §4 (S3a's part: the timer; the click
/// is S3b's).
const SCRIPT: &str = r#"const a=document.getElementById("a");setTimeout(()=>{a.style.background="rgb(0,0,255)";console.log("timer")},50);console.log("ready")"#;

fn page() -> String {
    format!(
        "<!doctype html><html><head><style>html,body{{margin:0;padding:0;background:rgb(255,255,255)}}#a{{position:absolute;left:0;top:0;width:100px;height:100px;background:rgb(255,0,0)}}</style></head><body><div id=a></div><script>{SCRIPT}</script></body></html>"
    )
}

// The expected pixels, as SWGL's bytes in memory order (B, G, R, A), written
// out by hand so the oracle shares no code with what it checks.
const RED: [u8; 4] = [0x00, 0x00, 0xFF, 0xFF];
const BLUE: [u8; 4] = [0xFF, 0x00, 0x00, 0xFF];
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

/// THINK §4's probes, hand-derived: `#a` is 0..100 x 0..100; every probe is
/// 50 px inside every edge it is near.
const F0_PROBES: &[(usize, usize, [u8; 4])] = &[(50, 50, RED), (150, 50, WHITE), (50, 150, WHITE)];
const F1_PROBES: &[(usize, usize, [u8; 4])] = &[(50, 50, BLUE), (150, 50, WHITE), (50, 150, WHITE)];

/// How long after the timer's log F1 may come. The page asks for a redraw
/// 20 ms after the change; a second is generous, and a miss is reported, not
/// retried (CP-58).
const F1_BOUND: Duration = Duration::from_secs(1);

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

/// Draw the first kept list sent after `anchor`, and check its probes.
/// Prints each probe and, once all pass, the frame's hash. Returns whether it
/// was drawn, whether the probes matched, and how its renderer's threads
/// ended (`None` if no renderer ran to its teardown).
fn draw_and_probe(
    host: &Host,
    frame: &str,
    anchor: Instant,
    probes: &[(usize, usize, [u8; 4])],
) -> (bool, bool, Option<Teardown>) {
    let list = {
        let mut paint = host.paint.lock().expect("the paint log");
        let i = paint.kept.iter().position(|(sent, ..)| *sent > anchor);
        i.map(|i| paint.kept.remove(i))
    };
    let Some(list) = list else {
        println!("{TAG} {frame}: no display list after its anchor");
        return (false, false, None);
    };
    let (fb, teardown) = match render::draw(list) {
        Ok(drawn) => drawn,
        Err(e) => {
            println!("{TAG} {frame}: {e}");
            return (false, false, None);
        }
    };
    println!("{TAG} {frame} renderer teardown: {teardown:?}");
    let mut all = true;
    for &(x, y, want) in probes {
        let got = render::pixel(&fb, x, y);
        println!("{TAG} {frame} ({x},{y}): got {got:02x?} want {want:02x?}");
        all &= got == want;
    }
    if all {
        println!("{TAG} {frame} hash {:016x}", render::fnv1a(&fb));
    }
    (true, all, Some(teardown))
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    neo_crt::init();
    println!("{TAG} start: servo-script 0.8.0's rendering loop, drawn by WebRender 0.70 on SWGL");
    host::run_on_big_stack("script-render-host", run)
}

fn run() -> i32 {
    // SpiderMonkey for this process, kept alive for the run.
    let _js = script::init();

    let mut host = Host::create(TAG);
    host.paint.lock().expect("the paint log").keep_lists = true;
    check(1, "ScriptThread::create returned", true);
    let sent = host.spawn(page());
    check(2, "SpawnPipeline with the srcdoc page was sent", sent);

    // Until the timer's log has come and a display list was sent after it,
    // and the load has completed (or 60 s pass).
    host.pump(Duration::from_secs(60), |seen, paint| {
        let timer = seen
            .console
            .iter()
            .zip(&seen.console_stamps)
            .find(|(t, _)| t.as_str() == "timer")
            .map(|(_, &at)| at);
        displayed_after(&paint.display_lists, timer) && seen.complete_at.is_some()
    });

    let ready = logged(&host, "ready");
    check(
        3,
        "the page's script ran (console.log \"ready\")",
        ready.is_some(),
    );
    host.print_load_log();
    check(
        4,
        "the load completed (LoadStatus::Complete)",
        host.seen.complete_at.is_some(),
    );

    // Every display list's send time, against each anchor.
    {
        let paint = host.paint.lock().expect("the paint log");
        println!("{TAG} paint messages seen: {:?}", paint.kinds);
        let rel = |a: Instant, b: Instant| {
            a.checked_duration_since(b)
                .map(|d| d.as_micros() as i64)
                .unwrap_or_else(|| -(b.duration_since(a).as_micros() as i64))
        };
        for (what, at) in [
            ("ready", ready),
            ("timer", logged(&host, "timer")),
            ("the load's completion", host.seen.complete_at),
        ] {
            if let Some(anchor) = at {
                let us: Vec<i64> = paint
                    .display_lists
                    .iter()
                    .map(|&t| rel(t, anchor))
                    .collect();
                println!("{TAG} display lists: {us:?} us relative to {what}");
            }
        }
    }

    // F0: the first list after the script's "ready" (the page source's load).
    let (drawn, probed, f0_teardown) =
        draw_and_probe(&host, "F0", ready.expect("checked"), F0_PROBES);
    check(
        5,
        "F0, the first display list, is drawn by WebRender on SWGL",
        drawn,
    );
    check(
        6,
        "F0's probes == the hand-derived frame (#a red, outside white)",
        probed,
    );

    let timer = logged(&host, "timer");
    check(
        7,
        "the setTimeout fired (console.log \"timer\")",
        timer.is_some(),
    );
    let timer = timer.expect("checked");

    // S2's deferred check, and CP-58's discriminator. Only the script
    // thread's 20 ms rendering timer, or a TickAllAnimations from the host,
    // sets `needs_rendering_update` (script_thread.rs:1086, :1935). The host
    // never sends TickAllAnimations, and it must have sent the script thread
    // nothing at all between the timer's log and F1: then F1 can only have
    // come from the 20 ms timer, and if that timer stopped there is no F1.
    let f1_at = host
        .paint
        .lock()
        .expect("the paint log")
        .display_lists
        .iter()
        .copied()
        .find(|&t| t > timer);
    let after = displayed_after(
        &host.paint.lock().expect("the paint log").display_lists,
        Some(timer),
    );
    let rescued = f1_at.is_some_and(|f1| {
        host.seen
            .sent_to_script
            .iter()
            .any(|&t| t > timer && t < f1)
    });
    let delay = f1_at.map(|f1| f1.duration_since(timer));
    println!(
        "{TAG} F1 came {delay:?} after the timer's log; host messages to the script thread in between: {}",
        if rescued { "some" } else { "none" }
    );
    check(
        8,
        "a display list was sent after the timer's change, within 1 s, with nothing from the host in between (only the 20 ms rendering timer can have asked for it)",
        after && !rescued && delay.is_some_and(|d| d <= F1_BOUND),
    );

    let (drawn, probed, f1_teardown) = draw_and_probe(&host, "F1", timer, F1_PROBES);
    check(
        9,
        "F1, the first display list after the timer, is drawn",
        drawn,
    );
    check(
        10,
        "F1's probes == the hand-derived frame (#a blue, outside white)",
        probed,
    );

    // CP-111: each frame's WebRender instance was shut down synchronously;
    // its scene builder and render backend loops ended and their threads
    // dropped what they owned, and every worker of its pool ran its exit
    // handler (teardown_logic.rs says what that proves, and what it doesn't).
    check(
        11,
        "both frames' WebRender instances shut down: the scene builder and render backend loops ended, and every worker of the pool ran its exit handler",
        both_ended(&[f0_teardown, f1_teardown]),
    );

    let joined = host.exit();
    check(
        12,
        "ExitScriptThread: the script thread joined, then the font service exited",
        joined,
    );
    println!("{TAG} done");
    0
}

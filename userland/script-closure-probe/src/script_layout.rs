// SPDX-License-Identifier: MPL-2.0
//! OT-61 S2: the page's script changes the DOM, and Servo's layout, running
//! over script's own DOM, lays it out (docs/THINK-2026-12-03-ot61-s2-script-drives-layout.md).
//!
//! The host is S1's (`host.rs`). The page's script moves one box, appends
//! another, and reads four rectangles back with `getBoundingClientRect`, each
//! a synchronous layout query on the script thread. Three are compared
//! exactly with hand-computed CSS arithmetic; the fourth, a run of text, with
//! the sum of Roboto Slab's hmtx advances (THINK §3). After the load event the
//! script thread reflows for display on its own and layout sends a display
//! list to the paint host.
#![no_main]
#![feature(random)]

mod check7_logic;
mod host;

use std::time::Duration;

use host::Host;

const TAG: &str = "[ script-layout ]";

/// The bundled face the page names for `#t` (L1).
const ROBOTO_SLAB: &str = "neo-font:/robotoslab/RobotoSlab-wght.ttf";

/// The page's one script, `S` in THINK §3.
const SCRIPT: &str = r#"const r=e=>{const q=e.getBoundingClientRect();return [q.x,q.y,q.width,q.height].join(",")};const a=document.getElementById("a");a.style.width="200px";const b=document.createElement("div");b.id="b";document.body.appendChild(b);console.log([a,b,document.getElementById("t"),document.getElementById("s")].map(r).join(";"))"#;

fn page() -> String {
    format!(
        "<!doctype html><html><head><style>html,body,p{{margin:0;padding:0}}div{{height:20px}}#a{{width:100px}}#b{{width:50px;margin-left:10px}}#t{{font-family:'Roboto Slab';font-size:16px;line-height:40px;font-kerning:none;font-variant-ligatures:none}}</style></head><body><div id=a></div><p id=t><span id=s>Hello, LogansOS 0</span></p><script>{SCRIPT}</script></body></html>"
    )
}

/// THINK §3's first three rows, `x,y,width,height` each: `#a` after the
/// script's 200px, `#b` after `#a` (20) and `#t` (40) with its 10px margin,
/// and `#t` across the 800 px initial containing block. Hand-computed, not
/// taken from a run.
const EXPECTED_BOXES: &str = "0,0,200,20;10,60,50,20;0,20,800,40";

/// `#s`'s width: "Hello, LogansOS 0" is 17,202 Roboto Slab font units
/// (L4's `GLYPHS`, from the font's `hmtx` by `oracle/font_tables.py`; the
/// per-glyph table is in THINK §3), at 16 px of 2048 units per em.
const S_WIDTH: f64 = 17_202.0 * 16.0 / 2048.0;
/// App-unit rounding moves the sum by at most 17 × 1/120 px.
const S_BAND: f64 = 0.5;

fn check(code: i32, what: &str, ok: bool) {
    host::check(TAG, code, what, ok);
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    neo_crt::init();
    println!(
        "{TAG} start: servo-script 0.8.0's ScriptThread drives servo-layout 0.8.0, one srcdoc page"
    );
    host::run_on_big_stack("script-layout-host", run)
}

fn run() -> i32 {
    // SpiderMonkey for this process, kept alive for the run.
    let _js = script::init();

    let mut host = Host::create(TAG);
    check(1, "ScriptThread::create returned", true);
    let sent = host.spawn(page());
    check(2, "SpawnPipeline with the srcdoc page was sent", sent);

    // Until the console line has arrived, a display list was sent after it
    // (check 7's anchor: the script logs right after its mutation), and the
    // load has completed (or 60 s pass). A list sent before the log doesn't
    // end the wait (Janus's review of #129; the PM's ruling on the anchor).
    host.pump(Duration::from_secs(60), |seen, paint| {
        check7_logic::displayed_after(&paint.display_lists, seen.console_at)
            && seen.complete_at.is_some()
    });

    check(
        3,
        "the page's console.log arrived on the embedder channel",
        !host.seen.console.is_empty(),
    );
    let got = host.seen.console.last().cloned().unwrap_or_default();
    println!("{TAG} rectangles (x,y,width,height; #a;#b;#t;#s): {got}");
    let (boxes, span) = match got.rsplit_once(';') {
        Some((b, s)) => (b.to_string(), s.to_string()),
        None => (got.clone(), String::new()),
    };
    if boxes != EXPECTED_BOXES {
        println!("{TAG} want: {EXPECTED_BOXES}");
        println!("{TAG} got:  {boxes}");
    }
    check(
        4,
        "#a, #b and #t's rectangles == the hand-computed ones (exact)",
        boxes == EXPECTED_BOXES,
    );

    let s: Vec<f64> = span.split(',').filter_map(|v| v.parse().ok()).collect();
    let span_ok = s.len() == 4 && s[0] == 0.0 && (s[2] - S_WIDTH).abs() <= S_BAND;
    println!(
        "{TAG} #s: x {:?}, width {:?}; want x 0, width {S_WIDTH} +/- {S_BAND}",
        s.first(),
        s.get(2)
    );
    check(
        5,
        "#s starts at x 0 and is the run's hmtx advances wide (17,202 units at 16 px, +/- 0.5 px)",
        span_ok,
    );

    host.print_load_log();
    check(
        6,
        "the load completed (LoadStatus::Complete)",
        host.seen.complete_at.is_some(),
    );

    let (after_mutation, fonts_ok, slab_ok) = {
        let paint = host.paint.lock().expect("the paint log");
        println!("{TAG} paint messages seen: {:?}", paint.kinds);
        // Each list's send time against the script's console.log (check 7's
        // anchor) and against the load's completion (a diagnostic): all
        // stamped on the script thread at send; negative means before.
        let rel = |a: std::time::Instant, b: std::time::Instant| {
            a.checked_duration_since(b)
                .map(|d| d.as_micros() as i64)
                .unwrap_or_else(|| -(b.duration_since(a).as_micros() as i64))
        };
        for (what, at) in [
            ("the script's console.log", host.seen.console_at),
            ("the load's completion", host.seen.complete_at),
        ] {
            match at {
                Some(anchor) => {
                    let us: Vec<i64> = paint
                        .display_lists
                        .iter()
                        .map(|&t| rel(t, anchor))
                        .collect();
                    println!(
                        "{TAG} display lists: {}, sent at {us:?} us relative to {what}",
                        paint.display_lists.len()
                    );
                }
                None => println!("{TAG} no stamp for {what}"),
            }
        }
        for f in &paint.fonts {
            println!(
                "{TAG} font added: {:?} {} (bundled: {})",
                f.key,
                f.name.as_deref().unwrap_or("<raw bytes>"),
                f.bundled
            );
        }
        for (font, size) in &paint.instances {
            println!(
                "{TAG} font instance: {size} px of {}",
                paint.font_name(*font).unwrap_or("<unknown key>")
            );
        }
        let fonts_ok = paint.fonts.iter().all(|f| f.bundled);
        // `#s` is the page's only text, so its 16 px instance is the one the
        // run was shaped with.
        let at_16: Vec<_> = paint
            .instances
            .iter()
            .filter(|(_, size)| (*size - 16.0).abs() < 0.01)
            .map(|(font, _)| paint.font_name(*font))
            .collect();
        let slab_ok = !at_16.is_empty() && at_16.iter().all(|n| *n == Some(ROBOTO_SLAB));
        let after_mutation =
            check7_logic::displayed_after(&paint.display_lists, host.seen.console_at);
        (after_mutation, fonts_ok, slab_ok)
    };
    check(
        7,
        "the script thread's own UpdateTheRendering sent a display list to paint after the script's mutation",
        after_mutation,
    );
    check(
        8,
        "every font layout added is bundled, and #s's 16 px instance is Roboto Slab",
        fonts_ok && slab_ok,
    );

    let joined = host.exit();
    check(
        9,
        "ExitScriptThread: the script thread joined, then the font service exited",
        joined,
    );
    println!("{TAG} done");
    0
}

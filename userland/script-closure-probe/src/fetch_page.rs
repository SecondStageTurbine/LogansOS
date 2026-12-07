// SPDX-License-Identifier: MPL-2.0
//! OT-61 N1: a page with script, fetched over HTTPS through the fetch broker
//! (docs/THINK-2026-12-06-ot61-net-pages.md §4).
//!
//! The host is S1-S3's (`host.rs`); the fetch shim (`fetch_shim.rs`) answers
//! its resource channel by sending each fetch to the broker, the one process
//! that holds the dial capability. The kernel scenario `fetch_page_smoke`
//! spawns this probe with three handles, and no dial capability:
//! - the browser runtime;
//! - its channel to the broker (the lower-numbered channel);
//! - a channel from the HTTPS fixture, which says `ready` once it listens.
//!
//! The probe navigates to `https://phase4.test:4433/`. The fixture redirects
//! to `/page.html`, which links `/a.css`; only that stylesheet places and
//! colours `#a`. The page's script logs its URL, `document.cookie`, the
//! history state and length after a `replaceState`, and how a `fetch` of an
//! `http://` URL ended. F0, the first display list after the script's
//! `ready`, is drawn with WebRender on SWGL and checked pixel by pixel against
//! the hand-derived frame, then its hash against the recorded one.
#![no_main]
#![feature(random)]
#![feature(neoplutarch_ext)]

mod fetch_logic;
mod fetch_shim;
mod host;
mod render;
mod teardown_logic;

use std::os::neoplutarch::io::RawHandle;
use std::os::neoplutarch::{HandleKind, channel, handles};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fetch_logic::{CONSOLE, F0_HASH, PAGE_URL, check_fetches, f0_frame, first_difference, fnv1a};
use fetch_shim::{Shim, ShimLog};
use host::Host;

const TAG: &str = "[ fetch-page ]";

/// The load's bound: Servo's start, three TLS handshakes in the broker under
/// TCG, and the page's script.
const LOAD_BOUND: Duration = Duration::from_secs(180);

fn check(code: i32, what: &str, ok: bool) {
    host::check(TAG, code, what, ok);
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    neo_crt::init();
    println!("{TAG} start: a page fetched over HTTPS through the fetch broker");
    host::run_on_big_stack("fetch-page-host", run)
}

/// The probe's handles, by kind, in handle order.
fn handle_table() -> Vec<(RawHandle, HandleKind)> {
    handles().map(|(h, info)| (h, info.kind)).collect()
}

fn run() -> i32 {
    // N-1 (C2): this process can't reach the network itself. It holds no
    // dial capability (the kernel refuses a dial without one: `fetch_broker`'s
    // content process proves that), and std has no network path at all.
    let table = handle_table();
    println!("{TAG} handles: {table:?}");
    let channels: Vec<RawHandle> = table
        .iter()
        .filter(|(_, k)| *k == HandleKind::Channel)
        .map(|&(h, _)| h)
        .collect();
    check(
        1,
        "the probe holds the browser runtime and two channels (the broker, the fixture's ready), and no dial capability",
        table.len() == 3
            && channels.len() == 2
            && table.iter().any(|(_, k)| *k == HandleKind::BrowserRuntime)
            && !table.iter().any(|(_, k)| *k == HandleKind::NetDial),
    );
    let direct = std::net::TcpStream::connect(("::1", fetch_logic::PORT));
    println!("{TAG} std::net::TcpStream::connect([::1]:4433): {direct:?}");
    check(
        2,
        "a direct connection from the probe fails (std has no network path; N-1)",
        direct.is_err(),
    );
    let (broker, ready) = (channels[0], channels[1]);

    // The fixture listens before the broker's first dial.
    let mut word = [0u8; 8];
    let n = channel::recv(ready, &mut word);
    check(
        3,
        "the HTTPS fixture said ready",
        matches!(n, Ok(5)) && &word[..5] == b"ready",
    );

    // SpiderMonkey for this process, kept alive for the run.
    let _js = script::init();
    let mut host = Host::create(TAG);
    host.paint.lock().expect("the paint log").keep_lists = true;
    let shim_log = Arc::new(Mutex::new(ShimLog::default()));
    host.attach(Box::new(Shim::new(TAG, broker, shim_log.clone())));
    check(
        4,
        "ScriptThread::create returned, with the fetch shim on its resource channel",
        true,
    );
    check(
        5,
        "SpawnPipeline with https://phase4.test:4433/ was sent",
        host.spawn_url(PAGE_URL),
    );

    // Until the page's last line, the load's completion and a display list
    // after `ready` (or the bound).
    let started = Instant::now();
    host.pump(LOAD_BOUND, |seen, paint| {
        let ready = seen
            .console
            .iter()
            .zip(&seen.console_stamps)
            .find(|(t, _)| t.as_str() == "ready")
            .map(|(_, &at)| at);
        let last = CONSOLE[CONSOLE.len() - 1];
        ready.is_some_and(|r| paint.display_lists.iter().any(|&t| t > r))
            && seen
                .console
                .iter()
                .any(|t| t == last || t == "http-fetched")
            && seen.complete_at.is_some()
    });
    println!("{TAG} the load took {:?}", started.elapsed());
    host.print_load_log();

    let log = shim_log.lock().expect("the shim log");
    println!("{TAG} fetches sent to the broker:");
    for (i, f) in log.fetches.iter().enumerate() {
        println!("{TAG}   {}: {} -> {:?}", i + 1, f.url, f.outcome);
    }
    println!(
        "{TAG} shim: cookie answers {}, history states stored {}, prefetches dropped {}, unanswered {:?}",
        log.cookie_answers, log.states_stored, log.prefetches_dropped, log.unanswered
    );
    println!("{TAG} console: {:?}", host.seen.console);

    let ready = host
        .seen
        .console
        .iter()
        .zip(&host.seen.console_stamps)
        .find(|(t, _)| t.as_str() == "ready")
        .map(|(_, &at)| at);
    check(
        6,
        "the page's script ran (console.log \"ready\")",
        ready.is_some(),
    );
    check(
        7,
        "the load completed (LoadStatus::Complete)",
        host.seen.complete_at.is_some(),
    );
    let fetches = check_fetches(&log.fetches);
    if let Err(why) = &fetches {
        println!("{TAG} fetch log: {why}");
    }
    check(
        8,
        "exactly three fetches reached the broker: the document (the redirect followed by the broker; final URL /page.html, text/html), /a.css (text/css), and http://phase4.test:4433/refused, refused by policy",
        fetches.is_ok(),
    );
    let missing = fetch_logic::missing_console(&host.seen.console);
    if let Some(line) = missing {
        println!("{TAG} console line missing: {line:?}");
    }
    check(
        9,
        "the page printed its five lines in order: ready, its URL (/page.html), an empty cookie string (N-3), history-state-returned {\"probe\":1} 1 (N-4), http-refused TypeError (N-2)",
        missing.is_none(),
    );
    check(
        10,
        "the shim answered the cookie call and stored the history state",
        log.cookie_answers >= 1 && log.states_stored >= 1,
    );
    drop(log);

    // F0: the first kept list sent after "ready".
    let ready = ready.expect("checked");
    let list = {
        let mut paint = host.paint.lock().expect("the paint log");
        let i = paint.kept.iter().position(|(sent, ..)| *sent > ready);
        i.map(|i| paint.kept.remove(i))
    };
    let drawn = match list.map(render::draw) {
        Some(Ok(drawn)) => Some(drawn),
        Some(Err(e)) => {
            println!("{TAG} F0: {e}");
            None
        }
        None => {
            println!("{TAG} F0: no display list after ready");
            None
        }
    };
    check(
        11,
        "F0, the first display list after ready, is drawn by WebRender on SWGL",
        drawn.is_some(),
    );
    let (fb, teardown) = drawn.expect("checked");
    println!("{TAG} F0 renderer teardown: {teardown:?}");
    let want = f0_frame();
    let diff = first_difference(&fb, &want);
    if let Some(((x, y), count)) = diff {
        println!(
            "{TAG} F0 differs at ({x},{y}): got {:02x?} want {:02x?}; {count} pixels differ",
            render::pixel(&fb, x, y),
            render::pixel(&want, x, y)
        );
    }
    let hash = fnv1a(&fb);
    println!("{TAG} F0 hash {hash:016x}");
    check(
        12,
        "every pixel of F0 == the hand-derived frame (#a red, 100 x 100 at the origin, placed and coloured only by the fetched stylesheet; outside white), and its hash == the recorded value",
        diff.is_none() && hash == F0_HASH,
    );
    check(
        13,
        "F0's WebRender instance shut down: the scene builder and render backend loops ended, and every worker of the pool ran its exit handler",
        teardown.all_ended(),
    );

    let joined = host.exit();
    check(
        14,
        "ExitScriptThread: the script thread joined, then the font service exited",
        joined,
    );
    // Exiting closes the broker's channel, which ends the broker.
    println!("{TAG} done");
    0
}

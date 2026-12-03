// SPDX-License-Identifier: MPL-2.0
//! OT-61 S1: Servo's own `ScriptThread` runs one inline script
//! in our process, with no layout (docs/THINK-2026-12-02-ot61-s1-script-thread.md).
//!
//! The page arrives as `about:srcdoc` inside the one `SpawnPipeline` message
//! (loaded synchronously; nothing is fetched). Every other input of
//! `ScriptThread::create` is answered in process or by a stub that refuses
//! (THINK §3). The host plays the constellation for this one pipeline only:
//! it logs every message the script thread sends, which is the run's
//! discriminator. The oracle is the `console.log` text the page's script sends
//! to the embedder, compared byte for byte with a hand-derived serialization
//! (THINK §4).
#![no_main]
#![feature(random)]

mod host;

use std::time::Duration;

use host::Host;

const TAG: &str = "[ script-page ]";

/// The page's one script, `S` in THINK §4.
const SCRIPT: &str = r#"const p=document.createElement("p");p.id="b";p.textContent="two";document.body.appendChild(p);document.getElementById("a").setAttribute("class","x");console.log(document.documentElement.outerHTML)"#;

fn page() -> String {
    format!(
        "<!doctype html><html><head></head><body><p id=a>one</p><script>{SCRIPT}</script></body></html>"
    )
}

/// THINK §4's expected string, derived by hand from HTML's serialization.
/// One fixed literal, script text spelled out: it shares nothing with
/// `SCRIPT` or `page()`, so an edit to the page can't carry the oracle along.
const EXPECTED: &str = r#"<html><head></head><body><p id="a" class="x">one</p><script>const p=document.createElement("p");p.id="b";p.textContent="two";document.body.appendChild(p);document.getElementById("a").setAttribute("class","x");console.log(document.documentElement.outerHTML)</script><p id="b">two</p></body></html>"#;

/// Whether `n` occurs in `h` at byte `at`, at compile time.
const fn occurs_at(h: &[u8], at: usize, n: &[u8]) -> bool {
    if at + n.len() > h.len() {
        return false;
    }
    let mut j = 0;
    while j < n.len() {
        if h[at + j] != n[j] {
            return false;
        }
        j += 1;
    }
    true
}

/// Whether `hay` contains `<script>`, then `body`, then `</script>`, with
/// nothing between them, at compile time.
const fn contains_script(hay: &str, body: &str) -> bool {
    let (h, b) = (hay.as_bytes(), body.as_bytes());
    let (open, close) = (b"<script>".as_slice(), b"</script>".as_slice());
    let mut i = 0;
    while i < h.len() {
        if occurs_at(h, i, open)
            && occurs_at(h, i + open.len(), b)
            && occurs_at(h, i + open.len() + b.len(), close)
        {
            return true;
        }
        i += 1;
    }
    false
}

// A script edit must fail the build here, not be followed by the oracle:
// whoever changes `SCRIPT` re-derives `EXPECTED` by hand. The script element
// must hold exactly `SCRIPT` (OT-61 S1b: a substring match alone would pass
// with SCRIPT somewhere else in the page).
const _: () = assert!(
    contains_script(EXPECTED, SCRIPT),
    "EXPECTED no longer has <script>SCRIPT</script> verbatim: re-derive it by hand (THINK §4)"
);

fn check(code: i32, what: &str, ok: bool) {
    host::check(TAG, code, what, ok);
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    neo_crt::init();
    println!("{TAG} start: servo-script 0.8.0's ScriptThread, one srcdoc page, no layout");
    host::run_on_big_stack("script-page-host", run)
}

fn run() -> i32 {
    // SpiderMonkey for this process, kept alive for the run (Servo's embedder
    // does the same once).
    let _js = script::init();

    let mut host = Host::create(TAG);
    check(1, "ScriptThread::create returned", true);
    let sent = host.spawn(page());
    check(2, "SpawnPipeline with the srcdoc page was sent", sent);

    // Until the console line and the load's completion arrive (or 60 s pass).
    host.pump(Duration::from_secs(60), |seen, _| {
        !seen.console.is_empty() && seen.complete_at.is_some()
    });
    check(
        3,
        "the page's console.log arrived on the embedder channel",
        !host.seen.console.is_empty(),
    );
    let got = host.seen.console.last().cloned().unwrap_or_default();
    let want = EXPECTED;
    if got != want {
        println!("{TAG} want: {want}");
        println!("{TAG} got:  {got}");
    }
    check(
        4,
        "outerHTML == the hand-derived serialization (byte for byte)",
        got == want,
    );

    host.print_load_log();
    let complete = host.seen.complete_at.is_some();
    check(5, "the load completed (LoadStatus::Complete)", complete);

    let joined = host.exit();
    check(
        6,
        "ExitScriptThread: the script thread joined, then the font service exited",
        joined,
    );
    println!("{TAG} done");
    0
}

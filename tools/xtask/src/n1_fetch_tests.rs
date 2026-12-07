// SPDX-License-Identifier: MPL-2.0
//! OT-61 N1's pure logic (`script-closure-probe`'s `fetch_logic.rs`,
//! `#[path]`-included as `s3b_click_tests` includes S3b's): the fetch log the
//! probe requires, the page's console lines, and the hand-derived frame F0
//! with its recorded hash.

#[path = "../../../userland/script-closure-probe/src/fetch_logic.rs"]
mod fetch_logic;

use fetch_logic::{
    CONSOLE, CSS_URL, F0_HASH, FetchRecord, H, HTTP_URL, Outcome, PAGE_FINAL, PAGE_URL,
    POLICY_REFUSED, PORT, W, check_fetches, content_type, f0_frame, first_difference, fnv1a,
    missing_console,
};

fn body(url: &str, final_url: &str, mime: &str) -> FetchRecord {
    FetchRecord {
        url: url.into(),
        outcome: Outcome::Body {
            status: 200,
            final_url: final_url.into(),
            content_type: Some(mime.into()),
            bytes: 100,
        },
    }
}

fn good_log() -> Vec<FetchRecord> {
    vec![
        body(PAGE_URL, PAGE_FINAL, "text/html; charset=utf-8"),
        body(CSS_URL, CSS_URL, "text/css"),
        FetchRecord {
            url: HTTP_URL.into(),
            outcome: Outcome::Error(POLICY_REFUSED),
        },
    ]
}

#[test]
fn the_expected_fetch_log_passes() {
    assert_eq!(check_fetches(&good_log()), Ok(()));
}

#[test]
fn a_fetch_log_that_differs_fails() {
    // Script followed the redirect itself: a fourth fetch (THINK §5, T2).
    let mut log = good_log();
    log.insert(1, body(PAGE_FINAL, PAGE_FINAL, "text/html; charset=utf-8"));
    assert!(check_fetches(&log).is_err());
    // The stylesheet never fetched.
    let mut log = good_log();
    log.remove(1);
    assert!(check_fetches(&log).is_err());
    // The document's final URL is the root (the redirect not followed).
    let mut log = good_log();
    log[0] = body(PAGE_URL, PAGE_URL, "text/html; charset=utf-8");
    assert!(check_fetches(&log).is_err());
    // The stylesheet without text/css (the loader would drop it, T1).
    let mut log = good_log();
    log[1] = body(CSS_URL, CSS_URL, "text/plain");
    assert!(check_fetches(&log).is_err());
    // The cleartext fetch got through, or failed for another reason.
    let mut log = good_log();
    log[2] = body(HTTP_URL, HTTP_URL, "text/plain");
    assert!(check_fetches(&log).is_err());
    let mut log = good_log();
    log[2].outcome = Outcome::Error(3);
    assert!(check_fetches(&log).is_err());
    // A fetch still in flight.
    let mut log = good_log();
    log[1].outcome = Outcome::Pending;
    assert!(check_fetches(&log).is_err());
    // An empty body.
    let mut log = good_log();
    if let Outcome::Body { bytes, .. } = &mut log[1].outcome {
        *bytes = 0;
    }
    assert!(check_fetches(&log).is_err());
}

#[test]
fn the_console_lines_must_all_come_in_order() {
    let all: Vec<String> = CONSOLE.iter().map(|s| s.to_string()).collect();
    assert_eq!(missing_console(&all), None);
    // Other lines in between are fine.
    let mut more = all.clone();
    more.insert(2, "something else".into());
    assert_eq!(missing_console(&more), None);
    // The history line missing: the page hung on `history.length` (N-4).
    let mut short = all.clone();
    short.remove(3);
    assert_eq!(missing_console(&short), Some(CONSOLE[3]));
    // Out of order.
    let mut swapped = all.clone();
    swapped.swap(0, 1);
    assert!(missing_console(&swapped).is_some());
    // The cleartext fetch succeeded instead of being refused (N-2).
    let mut fetched = all;
    fetched[4] = "http-fetched".into();
    assert_eq!(missing_console(&fetched), Some(CONSOLE[4]));
}

#[test]
fn the_console_lines_are_the_pages_own() {
    // Written out by hand from libneo's fixture page (`FIXTURE_PAGES`), so a
    // change to either shows here.
    assert_eq!(
        CONSOLE,
        &[
            "ready",
            "href https://phase4.test:4433/page.html",
            "cookie []",
            "history-state-returned {\"probe\":1} 1",
            "http-refused TypeError",
        ]
    );
}

#[test]
fn the_urls_are_the_fixtures() {
    // libneo's PHASE4_TEST_HOST and PHASE4_TEST_PORT, and its page table's
    // paths, by hand.
    assert_eq!(PORT, 4433);
    assert_eq!(PAGE_URL, "https://phase4.test:4433/");
    assert_eq!(PAGE_FINAL, "https://phase4.test:4433/page.html");
    assert_eq!(CSS_URL, "https://phase4.test:4433/a.css");
    assert!(HTTP_URL.starts_with("http://phase4.test:4433/"));
}

#[test]
fn content_type_is_found_without_case() {
    let headers = [("Content-Length", "5"), ("content-TYPE", "text/css")];
    assert_eq!(content_type(headers), Some("text/css"));
    assert_eq!(content_type([("Content-Length", "5")]), None);
}

#[test]
fn f0_is_white_with_a_red_square_at_the_origin() {
    let frame = f0_frame();
    assert_eq!(frame.len(), W * H * 4);
    // Rows are stored bottom first: (x, y) from the top left is at row H-1-y.
    let px = |x: usize, y: usize| {
        let i = ((H - 1 - y) * W + x) * 4;
        [frame[i], frame[i + 1], frame[i + 2], frame[i + 3]]
    };
    let red = [0x00, 0x00, 0xFF, 0xFF];
    let white = [0xFF; 4];
    assert_eq!(px(0, 0), red);
    assert_eq!(px(99, 99), red);
    assert_eq!(px(100, 0), white);
    assert_eq!(px(0, 100), white);
    assert_eq!(px(799, 599), white);
    // The recorded hash is this frame's, and not a blank one's.
    assert_eq!(fnv1a(&frame), F0_HASH);
    assert_ne!(fnv1a(&vec![0xFF; W * H * 4]), F0_HASH);
    // A frame without the stylesheet (all white) differs in #a's 10 000
    // pixels; the scan runs in memory order, bottom row first, so the first
    // it meets is #a's lowest row.
    assert_eq!(
        first_difference(&vec![0xFF; W * H * 4], &frame),
        Some(((0, 99), 100 * 100))
    );
    assert_eq!(first_difference(&frame, &frame), None);
}

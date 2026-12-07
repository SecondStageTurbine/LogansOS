// SPDX-License-Identifier: MPL-2.0
//! OT-61 N1's pure logic (`docs/THINK-2026-12-06-ot61-net-pages.md` §4),
//! host-tested by xtask (`n1_fetch_tests.rs`): what the shim's fetch log must
//! hold, the console lines the page must print, and the hand-derived frame F0
//! with its recorded hash.

/// Where the probe navigates. The fixture answers `/` with a 302 to
/// [`PAGE_FINAL`], which the broker follows.
pub const PAGE_URL: &str = "https://phase4.test:4433/";
pub const PAGE_FINAL: &str = "https://phase4.test:4433/page.html";
pub const CSS_URL: &str = "https://phase4.test:4433/a.css";
/// The page script's `fetch` of a cleartext URL (leg N-2).
/// The fixture's port (`libneo::tls::PHASE4_TEST_PORT`), for leg N-1's direct
/// connection.
pub const PORT: u16 = 4433;
pub const HTTP_URL: &str = "http://phase4.test:4433/refused";

/// The broker's `ErrorCode::PolicyRefused` on the wire.
pub const POLICY_REFUSED: u8 = 1;

/// What the page's script must print, in order (each one console message).
pub const CONSOLE: &[&str] = &[
    "ready",
    "href https://phase4.test:4433/page.html",
    // N-3: the shim answers `GetCookieStringForUrl` with no cookies.
    "cookie []",
    // N-4: `history.length` waits on the host's `JointSessionHistoryLength`.
    "history-state-returned {\"probe\":1} 1",
    // N-2: the broker refused the cleartext URL, so the promise rejected.
    "http-refused TypeError",
];

/// How one fetch the shim sent to the broker ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// HEAD, then END: the status, the final URL and the content type.
    Body {
        status: u16,
        final_url: String,
        content_type: Option<String>,
        bytes: usize,
    },
    /// The broker's ERROR, by its wire code.
    Error(u8),
    /// Sent, and no END or ERROR yet.
    Pending,
}

/// One fetch the shim sent to the broker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchRecord {
    pub url: String,
    pub outcome: Outcome,
}

/// The `Content-Type` among the broker's HEAD headers (names compare without
/// case, as HTTP's do).
pub fn content_type<'a>(headers: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<&'a str> {
    headers
        .into_iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value)
}

/// THINK §4's fetch oracle: exactly three fetches reached the broker, in this
/// order. The document (its redirect followed by the broker, so script sent
/// one fetch and saw the final URL), then the stylesheet, which the parser
/// waits for before the page's script runs, then the script's cleartext
/// fetch, refused by policy. The first that differs, or `Ok`.
pub fn check_fetches(log: &[FetchRecord]) -> Result<(), String> {
    if log.len() != 3 {
        return Err(format!("{} fetches reached the broker, not 3", log.len()));
    }
    let body = |i: usize, url: &str, final_url: &str, mime: &str| -> Result<(), String> {
        let r = &log[i];
        let ok = r.url == url
            && matches!(&r.outcome, Outcome::Body { status: 200, final_url: f, content_type: Some(c), bytes }
                if f == final_url && c == mime && *bytes > 0);
        if ok {
            Ok(())
        } else {
            Err(format!("fetch {}: {r:?}", i + 1))
        }
    };
    body(0, PAGE_URL, PAGE_FINAL, "text/html; charset=utf-8")?;
    body(1, CSS_URL, CSS_URL, "text/css")?;
    if log[2]
        != (FetchRecord {
            url: HTTP_URL.into(),
            outcome: Outcome::Error(POLICY_REFUSED),
        })
    {
        return Err(format!("fetch 3: {:?}", log[2]));
    }
    Ok(())
}

/// The console lines the scenario requires, against what the page printed:
/// each must appear, in order. The first missing one, or `None`.
pub fn missing_console<'a>(printed: &[String]) -> Option<&'a str> {
    let mut from = 0;
    for &want in CONSOLE {
        match printed[from..].iter().position(|t| t == want) {
            Some(i) => from += i + 1,
            None => return Some(want),
        }
    }
    None
}

/// The viewport, as S1-S3's.
pub const W: usize = 800;
pub const H: usize = 600;

/// F0 by hand: white, with `#a` red over 0..100 x 0..100 (only the fetched
/// stylesheet can place and colour it). SWGL's bytes in memory order (B, G,
/// R, A), its rows bottom first.
pub fn f0_frame() -> Vec<u8> {
    const RED: [u8; 4] = [0x00, 0x00, 0xFF, 0xFF];
    const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];
    let mut frame = Vec::with_capacity(W * H * 4);
    for row in 0..H {
        let y = H - 1 - row;
        for x in 0..W {
            frame.extend_from_slice(if x < 100 && y < 100 { &RED } else { &WHITE });
        }
    }
    frame
}

/// FNV-1a over [`f0_frame`], recorded once (computed outside the probe from
/// the same rectangle) so a changed frame can't pass by changing its oracle.
pub const F0_HASH: u64 = 0xcb37_4877_fae0_1fc5;

/// FNV-1a 64 over `buf`.
pub fn fnv1a(buf: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in buf {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The first pixel where `got` differs from `want`, as (x, y) from the top
/// left, and how many differ; `None` when they are equal.
pub fn first_difference(got: &[u8], want: &[u8]) -> Option<((usize, usize), usize)> {
    if got.len() != want.len() {
        return Some(((0, 0), W * H));
    }
    let mut first = None;
    let mut count = 0usize;
    for (i, (g, w)) in got.chunks_exact(4).zip(want.chunks_exact(4)).enumerate() {
        if g != w {
            count += 1;
            if first.is_none() {
                first = Some((i % W, H - 1 - i / W));
            }
        }
    }
    first.map(|at| (at, count))
}

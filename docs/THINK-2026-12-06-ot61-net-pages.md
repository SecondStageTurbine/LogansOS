<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-61 networking, a page with script fetched through the broker

**Ladder:** `Plans/DISPATCH-2026-10-30-seat-d-browser.md` rung 5: "the browser gets **no dial capability of its own**
(C2). Fetch goes through a broker that holds the net cap." **Builds on:** the fetch broker R5
(`docs/THINK-2026-10-30-ot61-r5-fetch-broker.md`, built as #29) and the browser with script S1-S4 (S4a/S4b cleared,
waiting to land). This note is design only. Line numbers are at `main` `0ff2e6f0` plus the S3b/S4 branches.

## 1. What this rung has to show

Today every page the browser with script loads is a bundled `about:srcdoc`. S3/S4's host gives Servo's script thread a
resource channel nobody answers. This rung makes a real `https://` page load: the document and its stylesheet come
through the fetch broker, which alone holds the net capability; script runs; layout uses the fetched stylesheet; the
frame is drawn and checked. The content process still holds no dial capability.

## 2. What the code says (read, not assumed)

**Script fetches the document itself.** The constellation is not involved.
- `spawn_pipeline` → `pre_page_load` (`servo-script` 0.8.0 `script_thread.rs:2827`, `:4119`). `about:blank` and
  `about:srcdoc` short-circuit (`:4146-4155`).
- Otherwise `pre_page_load` builds the request and calls `NavigationListener::initiate_fetch` on the core resource
  thread (`:4172-4181`, `navigation.rs:77-89`). The request is `RequestMode::Navigate`, `CredentialsMode::Include`,
  `RedirectMode::Manual` (`navigation.rs:247-262`).
- `fetch_async` (`servo-net-traits` `lib.rs:1100`) hands it to a process-wide FetchThread. That thread sends
  `CoreResourceMsg::Fetch(RequestBuilder, FetchChannels::ResponseMsg(callback))` (`lib.rs:971-1000`), then routes the
  `FetchResponseMsg`s back to the callback by request id.
- The responses: `ProcessResponse(id, Result<FetchMetadata, NetworkError>)`, `ProcessResponseChunk(id, bytes)`,
  `ProcessResponseEOF(id, result, timing)` (`lib.rs:267-275`). `Metadata` carries `final_url`, `location_url`,
  `content_type`, headers and status (`lib.rs:1135`).
- A response with an http(s) `location_url` is treated as a redirect, and script fetches again
  (`navigation.rs:119-136`, `script_thread.rs:4314`).

**Subresources.**
- Stylesheets: `fetch_background` → `GlobalScope::fetch` → `fetch_async` (`document.rs:2149`,
  `globalscope.rs:3054`). The loader requires `text/css` (`stylesheet_loader.rs:393-406`).
- Images ask the ImageCache first and fetch only on `ReadyForRequest` (`htmlimageelement.rs:291-320`, `:399`). S1's
  `NoImages` stub answers `FailedToLoadOrDecode`, so no image is ever fetched.
- The parser's prefetcher sends raw `CoreResourceMsg::Fetch(.., FetchChannels::Prefetch)` for script, image and link
  sources, after the first `</script>` (`prefetch.rs:154-218`).

**Calls that block on an answer**, only when a page uses the feature (corrected after Chad's read, relay 634):
- `document.cookie` sends `GetCookieStringForUrl` on the resource channel and waits (`document.rs:6801`).
- `history.length` sends `JointSessionHistoryLength` on the **constellation** channel and waits
  (`dom/window/history.rs:353-372`). The host plays the constellation and answers nothing of the kind today.
- `GetHistoryState` (`history.rs:115-125`) blocks too, but only in `activate_state`, which runs when the
  constellation sends `UpdateHistoryState` after a traversal (`script_thread.rs:3140-3153`). The host never sends it,
  so N1 can't reach this call.
- `history.replaceState`/`pushState` don't block: they send `SetHistoryState` (resource) and `ReplaceHistoryState`/
  `PushHistoryState` (constellation) and cache the state, which the `history.state` getter returns without a message
  (`history.rs:243-298`, `:344-350`).
- Keep-alive fetches, and the storage threads, whose receivers `host.rs` drops (`:421-424`).

**The host today** (`host.rs`) prints each `CoreResourceMsg` and pushes it to `seen.requests` (`:558-563`); it never
answers. `online: false` (`:452`).

**Servo's `net` crate**, the real resource thread (fetch algorithm, HTTP loader, cookie jar, cache, HSTS, the real
ImageCache and image decoding), **is not vendored**.

**The broker** (`userland/fetch-broker`, wire format in `userland/fetch-proto/src/wire.rs`):
- One message per channel send: FETCH (id, GET/HEAD, URL, headers), then HEAD (status, length, headers,
  `final_url`), BODY chunks of at most 4096 bytes, END, or ERROR with a code (PolicyRefused, Dns, Connect, Tls, Http,
  TooLarge, Timeout, TooManyRedirects, Busy).
- It serves **one request at a time** and ignores CANCEL (`main.rs:16`, `:77-79`). It ignores the request's headers
  (`:75`) and sends a fixed request with `Accept-Encoding: identity` (`:260-264`).
- It **follows up to 20 redirects itself**, re-checking policy on each hop, so the client never sees a 3xx; HEAD
  carries the `final_url` (`:46`, `:158-177`).
- Body ceiling 16 MiB. It strips `Set-Cookie` and keeps no cookie jar (`:387-395`).
- Policy: `https://` only, port 443 by default; private literals, `localhost` and `.local` are refused
  (`policy.rs:91`, `:130`, `:284`). TLS is rustls 0.23 over `rustls-rustcrypto`, with a fixed clock and the fixture's
  roots only (`tls.rs:66-77`, `main.rs:55`).
- The launcher spawns it with handle 0 = its channel to one content process and handle 1 = the root NetDialCap; the
  content process gets only its end (`main.rs:4-7`). Today that launcher is neo-init's `fetch_broker_tests`
  (`neo-init/src/main.rs:8631-8691`). There is no client library: `content.rs:44-78` hand-rolls a blocking fetch.

**The gate's only HTTPS server** is in-guest and hermetic: neo-worker's `fetch-broker-fixture` listens on
`[::1]:4433` and serves one connection, one 200, the fixed body `phase4 https body\n`
(`neo-worker/src/main.rs:2362-2405`, `libneo/src/tls.rs:24-26`, `:194`). The kernel harness injects DNS for
`phase4.test` (`test_harness.rs:6328-6365`). Scenarios `phase4_https_fetch`, `net_dial_public_only`,
`net_dial_cap_kill_switch` and `fetch_broker` all use it. No scenario uses the live internet (CLAUDE.md's
hermeticity rule), and QEMU forwards nothing to the host.

## 3. Decisions for the PL

> **Decided (the PM, 2026-12-06, under the PL's delegation), all as recommended:** **D1 (a)**, the resource shim
> over the broker (C2 kept); **D2 (a)**, `fixture-pages` on the in-guest server, the existing network scenarios
> unchanged; **D3 (a)**, N1 as a probe, then N2 in the app; **D4**, images out of N1, as their own rung with their
> own survey. N1 cuts from `main` after S3b lands.

- **D1: what answers script's fetches.**
  - (a) **A resource shim in the host**: it takes `CoreResourceMsg::Fetch`, sends the broker a FETCH, and turns
    HEAD/BODY/END/ERROR into `ProcessResponse`/`ProcessResponseChunk`/`ProcessResponseEOF`. It answers the blocking
    cookie call with "none", keeps history states (`SetHistoryState` stores, `GetHistoryState` returns,
    `RemoveHistoryStates` drops), drops prefetches, and refuses everything else. The host's constellation side
    answers `JointSessionHistoryLength` with 1 (one page, no traversal).
  - (b) Vendor Servo's `net` and replace its HTTP loader with the broker. `net` brings hyper, the cookie jar, the
    cache and its own socket code, which C2 forbids in the content process, so most of it would be stubbed.
  - **Recommendation: (a).** The broker already does what `net`'s loader does that this rung needs (policy, TLS,
    redirects, size limits). The shim is a protocol translation, and its oracle is the broker's wire format, which
    has its own tests.
- **D2: the fixture.** The gate needs an HTML document and a stylesheet, each with its content type, and a redirect.
  - (a) **A `fixture-pages` feature on the in-guest server**: a small fixed table of paths (a 302 from `/` to
    `/page.html`, the page as `text/html`, `/a.css` as `text/css`), one connection per request, behind its own feature,
    so the four scenarios using today's single body don't change.
  - (b) A new fixture crate.
  - **Recommendation: (a)**: the same TLS server, certificate and DNS the four scenarios already prove.
- **D3: where the first gate runs.**
  - (a) **N1 as a probe** (S1-S3's shape): the kernel scenario spawns the broker with the NetDialCap, the fixture
    worker, and a probe holding only its broker channel and the browser runtime. **N2** then puts it in the app: the
    WM spawns a broker per browser and hands the browser its channel.
  - (b) Straight into the app.
  - **Recommendation: (a)**, as S1-S4 went: the protocol is new, the app's spawn change is separate, and each can
    take several gate cycles.
- **D4: images.** Out of N1: `NoImages` stays, so no image is fetched. Images need a real ImageCache and a decoder
  (in `net`, not vendored), which is its own rung with its own survey (the unfamiliar-feature rule).

## 4. N1, the probe

- **The page.** `https://phase4.test:4433/` redirects to `/page.html`:
  `<link rel=stylesheet href=/a.css>`, then `#a`, styled only by `a.css` (absolutely placed, 100 x 100, red), then a
  script that logs `ready` and `location.href`.
- **The shim.** It runs on the host's pump thread, with no thread of its own:
  - a FIFO of fetches, since the broker takes one at a time;
  - `channel::try_recv` on the broker channel in each pump pass (the call S4's loop already uses);
  - `FetchMetadata::Unfiltered` with `final_url` from the broker's HEAD, no `location_url` (the broker already
    followed the redirect), `content_type` from the `Content-Type` header, the status and headers;
  - one `ProcessResponseChunk` per BODY, then EOF; ERROR maps to `NetworkError` with the broker's code in the message.
- **The oracle.**
  - The fetch log: exactly two FETCHes, the document and `/a.css`. The document's metadata has `final_url` ending
    `/page.html`, and script logs that as `location.href`.
  - F0 (the first display list after `ready`): `#a`'s probes red and white outside, as S3's F0. Only the fetched
    stylesheet can place and colour `#a`, so the pixels prove it arrived.
  - Every pixel against the hand-derived frame, and the hash, as S3.
- **The negative legs.**
  - N-1: the probe dials `[::1]:4433` directly and gets `EPERM`, because it holds no NetDialCap (C2).
  - N-2: a navigation to `http://phase4.test/` ends in a `NetworkError` from the broker's PolicyRefused. The probe
    sees it in the shim's log and in the load's outcome (the page's script never runs), and nothing reaches the
    network.
  - N-3: a script that reads `document.cookie` gets `""` at once rather than hanging (the shim answers the cookie
    call).
  - N-4 (Chad, relay 634): the page's script runs
    `history.replaceState({probe: 1}, "", "#probe"); const state = history.state; const n = history.length;`
    `console.log("history-state-returned " + JSON.stringify(state) + " " + n);`. The scenario requires
    `history-state-returned {"probe":1} 1` within its bound. `history.length` is the blocking call: it waits on the
    host's answer to `JointSessionHistoryLength`, and without it the page hangs. `history.state` returns the cached
    state, and the shim's log shows the `SetHistoryState` it stored. `GetHistoryState` itself is reachable only
    through a traversal, which N1 doesn't do; the shim answers it from its store, and a traversal leg belongs to N2.

## 5. Prior art and traps

| Candidate | What it does | Licence, last release | Fit | Take |
|---|---|---|---|---|
| Servo `net` (`servo-net`) | The real resource thread: fetch algorithm, HTTP loader, cookies, cache, ImageCache | MPL-2.0; 0.8.0, published 2026-11-07 from upstream `servo/servo` commit `4e136d8ef31b7c4748fbfac606ca463f3efd7537` (`components/net`; read from the `.crate`'s `.cargo_vcs_info.json`, fetched raw 2026-12-06; `.crate` SHA-256 `e274e256…e034d`). The release the rest of our closure uses; Servo is active | Opens sockets itself (C2), large closure | The design only: what a `FetchResponseMsg` sequence must look like. No code |
| Our fetch broker (R5) | Policy, TLS, redirects, size limits, over a small wire | Ours (MPL-2.0); last change on `main` `c5545782` (2026-11-10) | Built for exactly this | Used as is |

| Trap | Discriminator |
|---|---|
| T1. The document arrives with a content type script doesn't parse as HTML, or the stylesheet without `text/css` (the loader drops it) | The shim logs every response's content type; F0's probes fail visibly if the stylesheet didn't apply |
| T2. Script sees a `location_url` and fetches again, twice through the broker's redirect | The shim never sets `location_url`; the fetch log must show exactly two FETCHes |
| T3. A second fetch arrives while the broker is busy | The shim queues; the broker would answer Busy, which the log names |
| T4. A cancelled fetch's responses arrive after its callback is gone | The broker ignores CANCEL, so the shim drains the cancelled id's responses and drops them (logged) |
| T5. A blocking cookie or history call hangs script | The shim answers the cookie call (N-3); the host answers `history.length`'s `JointSessionHistoryLength`, and the shim stores and returns history states (N-4, required within the bound). `GetHistoryState` needs a traversal, so N1 can't reach it; N2 gets that leg |
| T6. Prefetch requests reach the broker | The shim drops `FetchChannels::Prefetch` (logged), so the log stays at two FETCHes |
| T7. TLS refuses the fixture | Fixed clock and fixture roots, as `fetch_broker` proves; the broker's ERROR(Tls) is printed |
| T8. The probe dials anyway | N-1 |

## 6. Concurrency (pitfall bank)

| Class | N1 | Discriminator |
|---|---|---|
| CP-14 lost wakeup | Touches: the shim never parks; it polls the broker with `try_recv` on the pump thread | A lost answer is a fetch with no EOF in the log, inside the load's bound |
| CP-53 the holder dies | Touches: the broker exits or dies | `EPIPE` on the broker channel turns every pending fetch into a `NetworkError` EOF, logged |
| CP-85 exit retires only the calling thread | As S4a: the host's teardown (`ExitScriptThread`, then the font service) runs before exit | S4a's `finish` and its host test |
| CP-58, CP-107, CP-111 | As S1-S3 | Their rows |

Servo's FetchThread and its callbacks are its own, as in S1-S3. The shim adds no lock and no thread.

## 7. Kill-switch, invariants

- **Kill-switch:** a new probe and scenario, plus the fixture's new feature. The browser app, image A, the four
  existing network scenarios and today's single fixture body don't change.
- **C2:** the content process holds only its broker channel; N-1 proves it can't dial. **A1:** no JIT. **A2:** the
  probe's memory is under its account. **A4:** the shim uses only calls std already makes (`send`, `recv`,
  `try_recv`).
- **The broker's limits stand:** https only, the 16 MiB ceiling, 20 redirects, no cookies.

## 8. Steps

1. D1-D4: decided (§3).
2. N1 on `claude/ot61-n1-fetch`, cut from `main` once S3b has landed (the host is S3's): the shim, the fixture
   feature, the probe and scenario, legs N-1 to N-3.
3. N2: the app (the WM spawns a broker per browser). N3: images, after their survey.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-61, script in the page (Servo's `script` on our target, after C3c)

**Seat:** D. **Date:** 2026-12-02. **Status:** design; §7 decided by the PL (2026-12-02); S0 next. **Ladder:**
`Plans/DISPATCH-2026-10-30-seat-d-browser.md`, the rung after C3 (SpiderMonkey). **Builds on:** C3c-1 (#107),
C3c-2a/2b (#113, #116, in review), the L0-L5 static page (`docs/THINK-2026-11-01-ot61-first-page-layout.md`,
option A; `docs/THINK-2026-11-08-ot61-first-page-window.md`) and ADR-078 §2.1.

## 1. What this rung has to answer

Today a page reaches the screen with **no script at all**: option A patched `servo-layout` to name a static host DOM
(`userland/neo-layout-dom`), and `servo-script` is an empty stub in `third_party/ot61-browser/stubs/`. C3c proves
SpiderMonkey runs on neo-crt by itself. Nothing yet joins the two.

The first-page THINK said option A "converges on B": once C3 lands, our target names `servo-script`'s DOM bundle
again. This rung is that convergence. ADR-078 §2.1 leaves no other route that keeps Servo's DOM: we may fork
provider seams (net/fs/entropy/process), never the DOM or its bindings, so **writing our own JS bindings over
`neo-layout-dom` is outside the ADR** and is listed in §4 only so it is ruled out on the record.

## 2. Prior art (standing rule, 2026-10-27)

No new engine. The survey for the JS engine is THINK #10 (`docs/THINK-2026-10-31-ot61-c3c-spidermonkey.md` §2:
SpiderMonkey chosen, QuickJS/Boa ruled out because Servo's bindings are SpiderMonkey's). What is new here is
`servo-script` and its closure. Checked 2026-12-02 against the crates.io index (raw JSON) and `git ls-remote`:

| Candidate | What it is | Licence | Latest | Fit | What we take |
|---|---|---|---|---|---|
| `servo-script` **0.7.0** | Servo's DOM, bindings, script thread; pairs with our pinned layout 0.7.0 / Stylo 0.22 | MPL-2.0 | published 2026-10-05 | Our stack's version. But it pins **`mozjs =0.26.4`** (mozjs_sys `=153.3.0-1`); ours is 0.26.14 / 153.6.0-2. It requires `aws-lc-rs` (with `aws-lc-sys`, C) unconditionally | Code |
| `servo-script` **0.8.0** | The same, next release | MPL-2.0 | published 2026-11-07 | Pins **`mozjs =0.26.13`** (mozjs_sys `=153.6.0-1`: our engine version, one packaging revision back). No `aws-lc-rs` among its direct dependencies; a required `servo-script-webcrypto` instead (its closure unmeasured). Needs `servo-layout` 0.8.0, which needs **Stylo 0.23** | Code |
| `servo/servo` main | Upstream head | MPL-2.0 | `456bb74e` (2026-12-02) | Unreleased; we pin published crates | Nothing (reference only) |
| `aws-lc-sys` 0.47.0 | AWS-LC, the C crypto library 0.7.0's script links | `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND …` (all on our list) | 2026-10-28 | A large C build over neo-crt | Only if D1 picks 0.7.0 |

Both script versions request `mozjs` with features **`intl` and `libz-sys`**. Our frozen SpiderMonkey configuration
is no-intl (`third_party/ot61-mozjs/patched/mozjs/Cargo.toml`). That is decision D2.

`servo-script`'s other required edges (`ipc-channel`, `servo-media`, `webdriver`, `resvg`, `tempfile`,
`servo-net-traits`, `servo-timers`, `xml5ever`, `servo-xpath`) are mostly already in L0's closure as types; the
first-page THINK's §2 counted **63 crates reachable only through `servo-script`** at 0.7.0. `webcrypto`, `webgl`,
`webgpu`, `webxr`, `bluetooth`, `gamepad` and `js_jit` are optional features and stay off.

## 3. The rungs

Each rung is its own PR with a falsifiable gate, a kill-switch, the close-gate and a RETURN.

| Rung | What | Gate oracle |
|---|---|---|
| **S0** | **Closure probe.** Un-stub `servo-script` (the D1 version), vendor its closure, turn on what D2 decides, and build it for `x86_64-unknown-neoplutarch` in the closure CI job. The option-A patch stays; layout keeps naming the static DOM. | The build passes, or the RETURN lists every crate that doesn't build and why (L0's method). A partial answer is a result |
| **S1** | **A script thread, no layout.** Start Servo's `ScriptThread` in process over `ipc-channel`'s in-process backend, load a bundled page with one inline `<script>`, and read the DOM back through script's own tree after the load event. No net (a bundled page), no constellation beyond a host stub that answers the messages the load needs. | The serialized DOM after the script ran equals a hand-written expected tree (the script appends two elements and sets one attribute) |
| **S2** | **Script drives layout.** Layout names `servo-script`'s bundle on our target again (the option-A alias flips back; upstream's code path), and the script thread sends the `ReflowRequest`s. | Fragment rectangles of the page after the script's mutation, hand-computed (L2's oracle method) |
| **S3** | **Timers and one event.** `setTimeout` and a `click` delivered through the browser app's input path (#28) change the DOM; reflow, render through WebRender/SWGL. | Hand-derived pixel probes on the frame after the click, then the frame hash |
| **S4** | **Into the window.** The browser app runs S3's page under the OT-88 app model (S4a: the window; S4b: the click through the WM). | S3's page and frames at the window's 640 × 400, read from the screen: every client-rect pixel equals the hand-derived frame, and the app's logged hash equals FNV-1a over it (L5's check). Reworded 2026-12-05 (S4 THINK D2): the WM takes only 640 × 400, so S3's 800 × 600 hash can't be compared |

Network stays out of the whole ladder: pages are bundled. Fetch through the broker (R5) is the networking rung's job,
and the content process still has no dial capability (C2).

**Where the cycles go.** S0 has an unknown number of "doesn't build for us" answers (L0 took several layers). S1 is
the deep one: the script thread assumes a constellation, a resource thread and a timer thread on the other end of its
channels, and the host stub has to answer enough of them for one load without becoming a second constellation. Expect
several gate cycles there.

## 4. Options against ADR-078

| Option | Within ADR-078? | Cost | Verdict |
|---|---|---|---|
| **B. Servo's `script` unchanged on our target** (this THINK) | Yes: nothing forked; the option-A patch goes back to upstream's path | The closure (S0), the script-thread host (S1), D1-D2 | **Recommended** |
| Our own JS bindings over `neo-layout-dom` | **No**: a second DOM and bindings | Smaller closure, but every line is thrown away and every web API is ours to write | Ruled out |
| A non-SpiderMonkey engine | No (THINK #10: Servo binds SpiderMonkey) | — | Ruled out |

## 5. Invariants and the kill-switch

- **A1 (W^X ⊗ JIT) stays reserved.** `js_jit` stays off; the interpreter (PBL) makes no executable pages.
- **A2 (per-content memory quota)** holds as in C3c: GC memory is neo-crt `malloc`, under the C2.2 quota. S1's gate
  adds the C3c-2b check: an OOM in script kills only the content process.
- **No new syscall, no ambient authority.** Anything in the closure that wants a socket, a file outside the sealed
  bundle, or process spawn gets a target-cfg stub that refuses (the `windows-sys` precedent), listed in the RETURN.
- **Kill-switch:** a `browser-script` feature. Off, the browser app is today's L5 static page, bit for bit (the
  option-A alias names the static DOM, `servo-script` stays the stub). The regression is L5's existing frame-hash
  scenario, run with the feature off.

## 6. Concurrency (pitfall bank)

S1 onward is SMP-touching userland: the script thread, layout's threads, SpiderMonkey's helper pool (C3c-2) and the
Stylo pool, inside one process at `NEO_SMP=4`, over neo-crt's pthreads and `parking_lot_core`'s SYS_FUTEX parker.
The kernel isn't changed. S1's PR carries a CP table (the bank, CP-1 onward), with at least CP-14, CP-58, CP-84,
CP-85, CP-107 and CP-111 from C3c-2's table, plus the channel-shutdown order of the script thread (a thread blocked
on a channel whose sender is gone at process exit). It gets a cross-family AAG lens, as C3c-2 does.

## 7. Decisions for the PL

> **Decided (the PL, 2026-12-02), all as recommended:**
> - **D1: (b).** The browser stack moves to Servo **0.8.0** (layout, script, Stylo 0.23). S0 measures 0.8.0's
>   closure first and reports 0.7.0's alongside it.
> - **D2: (a).** `mozjs`'s `intl` goes on (ICU, Unicode-3.0). S0 measures the size cost and lists which `Intl`
>   paths script reaches.
> - *S0's first count (2026-12-02):* in SpiderMonkey 153.6 `intl` is **Rust ICU4X** (`mozjs_icu_*` 153.6.0 and
>   `icu_*` 2.1, Unicode-3.0), not C++ ICU4C, so D2 adds no new C++.
> - **D3: (a).** `neo-layout-dom` stays as the kill-switch's static DOM until S4 is accepted; a consolidation build
>   decides after.

- **D1: which Servo release.** (a) Stay on 0.7.0 and patch `servo-script`'s `mozjs =0.26.4` pin to our 0.26.14
  (engine 153.3 → 153.6 under bindings generated for 153.3), and build `aws-lc-sys` (C) over neo-crt; or (b) move the
  browser stack to **0.8.0** (layout, script, Stylo 0.23): its `mozjs =0.26.13` is our engine version, and its direct
  dependencies drop `aws-lc-rs`, but #4's and L0's vendored closure is re-vendored and their patches re-applied.
  **Recommendation: (b).** Editing an exact pin under generated JSAPI bindings is a semantic patch to the DOM
  bindings, the kind ADR-078 forbids; a version move is upstream's own pairing. S0 measures (b)'s closure first and
  reports (a)'s alongside it, so the choice can be revisited on numbers.
- **D2: Intl.** `servo-script` asks for `mozjs`'s `intl` feature (ICU inside SpiderMonkey; ICU is Unicode-3.0, on
  our list). (a) Turn `intl` on: the generator re-runs, the engine grows by ICU and its data; or (b) patch the
  feature request off and stub what script calls. **Recommendation: (a)**: (b) is a patch to the DOM crate, and which `Intl` paths script reaches is
  not yet measured (S0 lists them). The binary-size cost is measured in S0.
- **D3: the option-A alias after S2.** (a) Keep `neo-layout-dom` as the kill-switch's static DOM, or (b) delete it
  once S2 is green and make `browser-script` the only build. **Recommendation: (a)** until S4's acceptance, then
  a consolidation build decides.

S0 runs on `claude/ot61-s0-script-closure`, cut from `main`; its gate is the closure CI job.

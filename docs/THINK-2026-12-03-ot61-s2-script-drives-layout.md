<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-61 S2, script drives layout

**Seat:** D. **Date:** 2026-12-03. **Status:** plan, for the PM before any build. **Ladder:**
`docs/THINK-2026-12-02-ot61-script-in-the-page.md` §3, rung S2. **Builds on:** S0 (#123), S1 (#126: Servo's
`ScriptThread` runs one inline script), S1b (#128: SpiderMonkey's `intl` on), L1-L4 (the bundled fonts and the
text oracle, `userland/layout-smoke`).

## 1. What S2 has to show

The page's script changes the DOM, and **Servo's layout, running over script's own DOM**, lays out the result: the
boxes' rectangles are the ones a hand-computed oracle says. And after the load event the script thread reflows for
display on its own and sends a display list to paint. Nothing is drawn yet; drawing is S3.

## 2. Where S1 left layout (read from the code, not assumed)

- **The option-A alias is already gone on this graph.** The ladder's S2 row says "the option-A alias flips back". It
  doesn't have to: option A's patch is `servo-layout-0.7.0-neoplutarch.patch`, and S0 moved script's graph to
  **0.8.0**, where `servo-layout` is unpatched (`third_party/ot61-browser/vendor/servo-layout-0.8.0`) and S1's host
  already passes its `LayoutFactoryImpl` to `ScriptThread::create`. S1 just never asks it for a reflow.
  `neo-layout-dom` and the 0.7.0 alias stay, for the L5 browser app and the kill-switch (D3 (a)).
- **A geometry query needs no paint and no rendering tick.** `Element.getBoundingClientRect()` calls
  `Node::border_box` (`servo-script` 0.8.0, `dom/element/element.rs:3401`), which runs `Window::reflow` with
  `ReflowGoal::LayoutQuery` synchronously on the script thread. Query reflows are not held back before the load
  event; only `UpdateTheRendering` is (`dom/window/window.rs:2715`, the layout blocker).
- **The user-agent stylesheets are compiled in.** `servo-layout` 0.8.0 `include_bytes!`s `user-agent.css`,
  `servo.css`, `presentational-hints.css`, `html-mode.css` and `quirks-mode.css` (`layout_impl.rs:126`, `:1854`).
  No resource reader is needed.
- **Fonts are L1's.** `servo-fonts` 0.8.0 carries the L1 `neoplutarch` platform patch (`neo-font-store`, the
  bundled Roboto Slab). S1's host already spawns `SystemFontService` and answers paint's key requests.
- **A display reflow needs a rendering opportunity.** After each event-loop turn the script thread schedules
  `update_the_rendering` on a 20 ms timer in its own `TimerScheduler` (`event_loop/script_thread.rs:1294`). So the
  display leg depends on a timed wait in the script thread's event loop: the same machinery S3's `setTimeout` uses.
  Layout then sends `PaintMessage::SendDisplayList` through `CrossProcessPaintApi` (`servo-paint-api` 0.8.0
  `lib.rs:330`); S1's paint host drops it.

## 3. The oracle

One `about:srcdoc` page, as in S1. Every box has an explicit size, so all but one number is CSS arithmetic. The
viewport is S1's, 800 × 600 at scale 1.

```
page = <!doctype html><html><head><style>html,body,p{margin:0;padding:0}div{height:20px}#a{width:100px}
       #b{width:50px;margin-left:10px}#t{font-family:'Roboto Slab';font-size:16px;line-height:40px;
       font-kerning:none;font-variant-ligatures:none}</style></head><body><div id=a></div><p id=t><span id=s>Hello,
       LogansOS 0</span></p><script>S</script></body></html>
S    = const r=e=>{const q=e.getBoundingClientRect();return [q.x,q.y,q.width,q.height].join(",")};
       const a=document.getElementById("a");a.style.width="200px";const b=document.createElement("div");b.id="b";
       document.body.appendChild(b);console.log([a,b,document.getElementById("t"),document.getElementById("s")]
       .map(r).join(";"))
```

(Wrapped here; one line each in the code, with no whitespace between tags.) The script runs when the parser reaches
`</script>`, so `#b` is appended after the script element. `a.style.width` and the append dirty the layout, and the
first `getBoundingClientRect` forces the query reflow.

**Expected, by hand:**

| Box | x | y | width | height | Why |
|---|---|---|---|---|---|
| `#a` | 0 | 0 | 200 | 20 | First block in `body` (margins 0); its width is the script's 200px, not the sheet's 100px |
| `#b` | 10 | 60 | 50 | 20 | After `#a` (20) and `#t` (40); the `<script>` element is `display: none` (UA sheet); `margin-left: 10px` |
| `#t` | 0 | 20 | 800 | 40 | A block as wide as the 800 px initial containing block; one line at `line-height: 40px` |
| `#s` | 0 | (not checked) | 134.390625 ± 0.5 | (not checked) | An inline box: its width is the run's advances, 17,202 font units × 16 / 2048 (L4's `GLYPHS`, from `oracle/font_tables.py`) |

The first three rows are exact: the host compares them as text, `0,0,200,20;10,60,50,20;0,20,800,40`. The span's
width is the one number that comes from the font. Kerning and ligatures are off in the page's CSS, so it is the sum
of the hmtx advances. Servo rounds each glyph advance to app units (1/60 px), which moves the sum by at most
17 × 1/120 px ≈ 0.14 px; the band is ±0.5 px. Its y and height depend on the font's ascent and descent inside the
40 px line, which this oracle doesn't derive, so they aren't checked.

**The width's derivation** (the PM's condition: from the font file, not a run). The string is `Hello, LogansOS 0`
(17 characters). Each advance is Roboto Slab's `hmtx` value in font units, from L4's `GLYPHS` table
(`userland/layout-smoke/src/main.rs`, read from `RobotoSlab-wght.ttf` by `userland/layout-smoke/oracle/font_tables.py`):

| Char | H | e | l | l | o | , | space | L | o | g | a | n | s | O | S | space | 0 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Units | 1578 | 1059 | 653 | 653 | 1124 | 404 | 509 | 1210 | 1124 | 1157 | 1132 | 1343 | 1022 | 1351 | 1206 | 509 | 1168 |

Sum: 17,202 units. At 16 px with 2048 units per em: 17,202 × 16 / 2048 = 134.390625 px.

The geometry is layout's (Rust); the script only reads it and prints it. So the script doesn't vouch for itself,
which is the same argument as S1's serializer.

**Checks** (a new probe binary; S1's numbering, continued):

| # | Check |
|---|---|
| 1-2 | As S1: the script thread starts; `SpawnPipeline` with the page is accepted |
| 3 | The `console.log` line arrives |
| 4 | Its first three rectangles equal the hand-computed text exactly |
| 5 | `#s`'s x is 0 and its width is within 134.390625 ± 0.5 |
| 6 | The load event is reported |
| 7 | **After the load event, a `SendDisplayList` for the pipeline reaches the paint host** (the script thread's own `UpdateTheRendering` reflow). The host logs how long after the load it came |
| 8 | Every font layout added is a bundled one (an `AddSystemFont` whose name `neo-font-store` has; an `AddFont` of raw bytes or an unbundled name fails), and the face of `#s`'s font instance is Roboto Slab. `#s` is the page's only text, so every font instance layout adds is for it; the host maps each instance's font key to its font's name and logs it. A default-font load beside it (the UA's serif, or Inter) passes; a fallback for `#s` (T4) fails |
| 9 | `ExitScriptThread`: the thread joins, the font service exits, and the process exits 0 with every frame back |

## 4. Prior art and traps

No new code is borrowed: S2 runs Servo's own query and rendering paths. The prior art is Servo's own (`Window::reflow`,
the layout blocker, `update_the_rendering`), WPT's `cssom-view` tests for `getBoundingClientRect` (the semantics),
and our L2/L4 oracles (the method and the font table). Licences are unchanged from S0's closure.

| Trap | Discriminator |
|---|---|
| T1. Display reflows are held back until the load event (the layout blocker) | Checks 4-5 run before the load event through query reflows, which aren't blocked; check 7 is after it. If 7 fails while 4-5 pass, the host's log says whether the load event came (check 6) |
| T2. The display reflow waits on a 20 ms timer in the script thread's event loop: a timed channel wait over neo-crt's clock and `parking_lot_core`'s futex parker | Check 7 logs the delay. No display list within the scenario's budget, with check 6 passed, names the rendering-opportunity timer. A delay far over 20 ms points at the timed wait (CP-58's "a periodic rescuer ends the wait" shape) |
| T3. Paint blocks on replies the host doesn't send (S1's fifth run: dropped `GenerateFontKeys` replies) | The host answers every reply-carrying `PaintMessage` and logs each message kind it sees; a new one that needs a reply shows up as a hang whose last log line names it |
| T4. The font isn't the one the oracle assumes: a family-name mismatch falls back to another font | Check 8 names the face of `#s`'s font instance; a width outside the band with check 8 passing points at shaping, not the font |
| T5. Shaping moves the width: kerning (Roboto Slab has GPOS kerning) or a ligature | The page turns both off. If check 5 fails, the host prints the width; L4's ±1 px kerning allowance isn't used, so a miss is visible |
| T6. UA-sheet defaults: `body`'s 8 px margin, `p`'s 1em margins, `script`'s `display: none` | The page zeroes `html`, `body` and `p` margins; the `#b` row depends on `script` being `display: none`, so a wrong UA sheet fails check 4 with `#b`'s y |
| T7. The query runs mid-parse: `#t` and the script element exist, `</body>` hasn't been seen | `Window::reflow` flushes on a partial tree; the expected rows are for exactly that tree. `#b` is the last box either way |
| T8. Stylo's parallel traversal: style runs on the style thread pool at `NEO_SMP=4` | §6. If checks 4-5 fail intermittently, a variant with one style thread (Servo's `layout_threads` preference, 3 by default in `servo-config` 0.8.0, set to 1) separates a pool race from a layout answer, as `mozjs_smoke_single` does for SpiderMonkey's helpers |

## 5. What changes

1. **S1's host becomes a module.** `userland/script-closure-probe/src/script_page.rs`'s host (the channels, the
   stubs, the paint host, the shutdown order) moves to `src/host.rs`. S1's binary keeps its page and oracle and
   passes the same checks; its scenario doesn't change.
2. **A new binary**, `script-layout-probe` (`src/script_layout.rs`): §3's page and oracle. The paint host records
   `SendDisplayList` and `AddFont` instead of dropping them.
3. **A new QEMU scenario**, `script_layout_smoke`, `NEO_SMP=4`, with its kernel feature and xtask required lines,
   like `script_page_smoke`.
4. Nothing in the browser app, the product image or the default build changes.

## 6. Kill-switch, invariants, concurrency

- **Kill-switch:** S2 is a new scenario on a probe binary; the browser app and image A don't change (the ISO size
  budget's measurement is unchanged). `browser-script` arrives at S4, as the ladder says.
- **A1:** no JIT. **A2:** layout's and Stylo's allocations are neo-crt `malloc` / `servo-allocator` on the
  syscall heap, under the C2.2 quota. **A4:** the probe's syscall-site check carries over. **C2:** no socket, no
  file outside the bundle; fonts come from `neo-font-store`'s bundle.
- **Concurrency (pitfall bank).** New in S2: Stylo's style thread pool runs inside the content process beside the
  script thread, SpiderMonkey's helpers and the font service, at `NEO_SMP=4`; and the script thread's timed wait for
  its rendering opportunity. No kernel change. The PR carries a CP table:

| Class | S2 | Discriminator |
|---|---|---|
| CP-14 lost wakeup | Touches: the style pool's workers park between traversals and the script thread waits for them | Checks 4-5 complete; a lost wakeup is a hang whose last line is the query |
| CP-58 a periodic rescuer hides a missing wake | Touches: the 20 ms rendering timer could mask a missing channel wake | Check 7's logged delay, against the 20 ms the code asks for |
| CP-84 single-thread fallback for per-thread state | Leaves as S1 (TLS on every pool thread is the overlay's, C3c-2) | The A4 check; the style pool's threads run Rust TLS |
| CP-85 exit retires only the calling thread | Touches: process exit with the style pool alive | Check 9 (exit 0, every frame back), C3c-2b's kernel check |
| CP-107 sequence condvar wake order | Touches: the style pool and the script thread wait on neo-crt condvars | As S1: C3c-2's guard; a hang names the wait |
| CP-111 last reference dropped under a lock | Touches: layout's and the font service's drops at `ExitScriptThread` | Check 9; S1's shutdown order (script thread first, then the font service) is kept |
| Channel shutdown order (S1's addition) | Touches: the paint host now keeps two more message kinds | Check 9 |

It gets a cross-family AAG lens, as S1 did.

## 7. Decisions for the PM

- **D1: the text row in S2 or S3?** (a) Keep `#s`'s width (check 5) in S2. It is the first check of Servo's
  shaping under script's DOM, and it costs one font-derived number. (b) Defer all text to S3. **Recommendation:
  (a).** L4 already derived the advances, and the band covers the rounding.
- **D2: the single-style-thread variant.** (a) Add `script_layout_smoke_single` now, or (b) only if T8 shows up.
  **Recommendation: (b).** S1 needed no such variant, and a second scenario is gate time on every full tier.

## 8. Steps

1. The host module (§5.1), with S1's scenario re-run: same checks, same result.
2. The new binary and scenario (§5.2-3), built in the closure job.
3. Iterate on what §4 didn't foresee; expect a few runs, as S1 took.
4. Close-gate, the full tier, a PR with this THINK's oracle, trap list and CP table, and the RETURN.

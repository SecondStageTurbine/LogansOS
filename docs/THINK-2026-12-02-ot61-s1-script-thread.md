<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-61 S1, a script thread runs one inline script (no layout)

**Seat:** D. **Date:** 2026-12-02. **Status:** built and green on the probe branch `claude/ot61-s1-probe`
(checks 1-6); carried to `claude/ot61-s1-script-thread`, cut from `main` after #123 (S0) landed. Until D2's
mozjs-sys re-generation, servo-script builds against our mozjs 0.26.14 without `intl` (VENDORED.md). **Ladder:** `docs/THINK-2026-12-02-ot61-script-in-the-page.md`
§3, rung S1. **Builds on:** S0 (#123: Servo 0.8.0's layout + script closure builds and links for our target).

## 1. What S1 has to show

Servo's own `ScriptThread` starts in our process, loads one bundled page that holds one inline `<script>`, runs it,
and the DOM it leaves behind is the one a hand-written oracle says. Layout stays out of S1: that is S2.

## 2. Two findings that shape it

1. **The page needs no fetch.** `ScriptThread::pre_page_load` loads `about:srcdoc` **synchronously** from
   `LoadData::srcdoc` (`event_loop/script_thread.rs:4152`, `page_load_about_srcdoc`, `:4421`). So the bundled page
   arrives inside the one `ScriptThreadMessage::SpawnPipeline(NewPipelineInfo)` the host sends. No resource thread
   answers a document fetch, and the content process still has no network or file capability (C2).
2. **No `Intl` at run time for this page.** `servo-script` 0.8.0 calls no locale or `Intl` JSAPI: no
   `SetDefaultLocale`, no locale callbacks, no `Intl` object. Its only ICU use is `icu_locale_core`'s `Language`
   type (canvas, `svg_font`), which is Rust-side. SpiderMonkey without `intl` already evaluates scripts in C3c-1.
   The probe builds with `intl` off (S0's probe branch), so S1's first QEMU run is the run-time check. A page that
   calls `Intl.*`, `toLocaleString` or `localeCompare` would differ; the oracle page doesn't.

## 3. The host: what `ScriptThread::create` is given

`ScriptThreadFactory::create(InitialScriptState, LayoutFactory, ImageCacheFactory, BackgroundHangMonitorRegister)`
(`event_loop/script_thread.rs:487`). Every input gets either an in-process answer or a stub. A stub **refuses**: it
returns an error or an empty result, never a working ambient capability (the `windows-sys` precedent's spirit,
applied to channels). Proposed answers, to be checked against the code as the host is written:

| Input | S1's host gives | Why that's enough |
|---|---|---|
| `id`, `pipeline_namespace_id` | Fixed ids | One event loop, one pipeline |
| `namespace_request_sender` | A channel the host answers with the next namespace id | `PipelineNamespace::install` needs one |
| `constellation_to_script_sender` / `_receiver` | One in-process channel pair; the host holds the sender | The host sends `SpawnPipeline`, later `ExitScriptThread` |
| `script_to_constellation_sender` | A channel the host drains; it logs each message and answers the few that need a reply | The host-as-constellation, **for one pipeline only** |
| `script_to_embedder_sender` | A channel the host drains; `console.log` output is the oracle's input | §4 |
| `system_font_service` | A proxy over an empty font list (S1 lays nothing out) | S2 brings L1's bundled fonts |
| `resource_threads` | A stub that refuses every request | The page is `about:srcdoc`; nothing else is fetched |
| `storage_threads` | A stub that refuses (no `localStorage`) | Not on S1's page |
| `time_profiler_sender`, `memory_profiler_sender` | Profiler channels with no profiler (Servo's "disabled" shape) | Servo runs without them by default |
| `webxr_registry` | `None` | WebXR off |
| `cross_process_paint_api` | The in-process paint host L2-L4 already use | No paint in S1, but the type is required |
| `player_context` | The "no GL" context | Media off |
| `privileged_urls`, `user_contents_for_manager_id` | Empty | |
| `online` | `false` | No network (C2) |
| `LayoutFactory` | `servo-layout`'s `LayoutFactoryImpl` | Created per pipeline; S1 asks it for no reflow |
| `ImageCacheFactory` | A stub image cache that answers "not available" | L0 §3.5's answer, unchanged |
| `BackgroundHangMonitorRegister` | A no-op register | Hang monitoring off |

**Not a second constellation.** The host answers one pipeline's messages and logs anything else as unexpected.
**S1's first run lists every message the script thread sends; that list is the run's discriminator.** An unanswered
message that the script thread then waits on shows up as a timeout naming the last message.

## 4. The oracle

The page (`about:srcdoc`) is one line with no whitespace between tags, so the serialization holds no text nodes
the oracle has to guess at. Its script, also one line, is `S`:

```
S = const p=document.createElement("p");p.id="b";p.textContent="two";document.body.appendChild(p);document.getElementById("a").setAttribute("class","x");console.log(document.documentElement.outerHTML)
page = <!doctype html><html><head></head><body><p id=a>one</p><script>S</script></body></html>
```

**Expected string,** derived by hand from HTML's serialization algorithm, not from a run:

```
<html><head></head><body><p id="a" class="x">one</p><script>S</script><p id="b">two</p></body></html>
```

How it follows:
- The script runs when the parser reaches `</script>`. At that point `body` holds `#a` and the `<script>` (with all
  of its text), and the parser hasn't reached `</body>`, so `#b` is appended after the script.
- `setAttribute` appends `class` after `id`.
- The doctype isn't part of `documentElement`.
- Attribute values are serialized in double quotes. `S` has no `&`, `<`, `>` or non-breaking space, and the
  serializer emits script text raw anyway.

The host compares the `console.log` text it receives with this string **byte for byte**. The serializer is Servo's
Rust code, not the script, so the script doesn't vouch for itself.

**Checks** (numbered like C3c's):

| # | Check |
|---|---|
| 1 | `ScriptThread::create` returns and its thread reaches its event loop |
| 2 | `SpawnPipeline` with the srcdoc page is accepted |
| 3 | The `console.log` message arrives on the embedder channel |
| 4 | Its text equals the hand-written string |
| 5 | The load event is reported (the host sees the script-to-constellation load-complete message) |
| 6 | `ExitScriptThread`: the thread joins, and the process exits 0 with every frame back (C3c's kernel check) |

## 5. Kill-switch, invariants, concurrency

- **Kill-switch:** S1 is a new scenario on a probe binary. Nothing in the default build or the browser app changes.
  The THINK's `browser-script` feature arrives at S4.
- **A1:** no JIT (`js_jit` off). **A2:** GC memory is neo-crt `malloc`, under the C2.2 quota. **A4:** the probe's
  check (only the sanctioned syscall sites) carries over. **C2:** no socket, no file outside the bundle; the stubs
  refuse.
- **Concurrency.** The script thread, SpiderMonkey's helper pool (C3c-2), Stylo's pool and the host's own thread all
  run in one process at `NEO_SMP=4`. S1's PR carries a CP table (the bank): at least CP-14, CP-58, CP-84, CP-85,
  CP-107 and CP-111 from C3c-2, plus **channel shutdown order**, i.e. a thread blocked on a channel whose sender is
  gone. It gets a cross-family AAG lens.

## 6. Steps

1. **The host crate** (`userland/script-page-probe`, on the probe branch): `ScriptThread::create` with §3's
   answers, the srcdoc page, the oracle. It builds in the closure job (S0's).
2. **The QEMU scenario** `script_page_smoke`, `NEO_SMP=4`, like `mozjs_smoke`: a kernel feature, the xtask scenario
   and its required lines.
3. **Iterate** on the messages §3's table didn't foresee. Expect several runs, as for L2's reflow driver.
4. When #123 lands: cut `claude/ot61-s1-script-thread` from `origin/main`, bring the host and scenario over (with
   `servo-script` pinned to `mozjs` 0.26.14 on main, the PM's follow-up), and gate it.

## 7. Open points (none needs a decision yet)

- Whether `ScriptThread` asks the font service anything before any layout (§3 assumes no).
- Whether the load-complete message needs a reply before the load event fires (check 5).
- Which `profile_traits` channel shape counts as "no profiler" in 0.8.0.

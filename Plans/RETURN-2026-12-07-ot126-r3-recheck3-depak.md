<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay #782 — OT-126 audio R3 third fix re-check (Depak, DeepSeek)

MODEL: DeepSeek, EFFORT: medium.
SEAT: Depak
DATE: 2026-12-07
BRANCH: `deepseek/ot126-r3-recheck3-depak`

Reviewed `claude/ot126-audio-r3-d99720b`, exactly `08fb2cb86..50d045696`
(one commit, `50d045696fa1762163761cf0b848ad65f2995053`), against my
relay-763 RETURN (`Plans/RETURN-2026-12-07-ot126-r3-recheck2-depak.md`),
Janus's relay-762 RETURN, and the tip's "Second re-check fixes" section of
`Plans/PR-BODY-2026-12-06-ot126-r3.md`. All implementation line numbers are
at `50d045696` unless stated otherwise.

The dispatch path I was told to read
(`Plans/DISPATCH-2026-12-05-relay-557-audio-r2a.md`) is the older R2A
dispatch; the queue line for relay 782 supplies this review's range and
RETURN filename, which is what I used, as on relays 742 and 763. I fetched
and read the named dispatch from `origin/main` as asked. This is a
docs-only, branch-only re-check: no implementation change, PR, merge,
close-gate run or disk reclaim. No QEMU cell was executed (no
`qemu-system-x86_64` on this host's PATH). RAG was not used; discovery was
direct repository reads.

## Verdict

| # | Item | Status |
|---|---|---|
| 1 | The watchdog cannot paint over the strip at any time in a capture build; the START race is gone | **CLOSED** |
| 2 | Every capture-build framebuffer store refuses the live strip; name any remaining path | **CLOSED** |
| 3 | Whenever samples can be read the indicator is lit and not covered | **CLOSED** |
| 4 | The kill-switch repair for compositor builds without audio | **CLOSED** |
| 5 | Previously closed items stay closed | **CLOSED** |

**The privacy read of R3 is cleared** at `50d045696`. The relay-763 open
item (the watchdog's ON-snapshot race) is fixed: in a capture build the
watchdog keeps the strip's rectangle unconditionally, so there is no
indicator state to race, and every other writer reaches the strip only
through a strip-deciding primitive. One guard limitation is restated under
item 2; it is not a path in this code and does not reopen the item.

## 1. Watchdog fixed rectangle — CLOSED

The capture-build watchdog no longer samples the indicator. Its raster is
the pure `watchdog_paint_logic::paint` (`kernel/src/watchdog_paint_logic.rs:21`),
which stores only when `x < width && !lamp::in_keep(keep, x, y)`
(`watchdog_paint_logic.rs:54`). The kernel always passes
`keep(width, height) = lamp::strip(width, height)` for the same geometry
(`watchdog_paint_logic.rs:67`; `kernel/src/watchdog.rs:574`), so the
reserved rectangle is the strip's own rectangle
(`kernel/src/drivers/audio/indicator_logic.rs:28`) and is evaluated once
per paint from constants. There is no `is_on` load in the watchdog's paint
path (`kernel/src/watchdog.rs:556-583`).

The race Janus and I found is therefore structurally gone: a paint that
began before START cannot carry an "off" snapshot across START, because it
has no snapshot and never writes any pixel of the rectangle. When the
screen is too small to admit the strip, `strip` returns `None`
(`indicator_logic.rs:28-33`), `draw_mic` returns false
(`kernel/src/drivers/fb/mod.rs:473-476`), `show` returns false
(`kernel/src/drivers/audio/indicator.rs:99-113`), and START is refused
(`kernel/src/drivers/audio/hda/capture.rs:660-671`): the only state where
the watchdog keeps no rectangle is a state where no capture can be running,
so there is no live strip to paint over.

The host replay is `the_watchdog_never_writes_the_strip_even_if_capture_starts_mid_paint`
(`tools/audio-hda-logic-tests/src/capture_tests.rs:586`): on 1024x80 it
paints four 192-column lines, draws the strip at store 1000, resumes, and
requires every strip pixel intact; the same replay with `keep = None`
proves it can fail. It passes at the tip, and it fails when I replace the
`watchdog_paint_logic::keep(width, height)` argument with `None` (the guard
also fails, see item 2).

## 2. Framebuffer stores and the live strip — CLOSED

In the `fb/mod.rs` writer set, the capture-build raw stores are exactly the
three primitives, and each decides the strip itself from pure functions:

- `fill_row_keep` split spans through `split_span(mic_keep(s), yy, x, x_end)`
  (`kernel/src/drivers/fb/mod.rs:276-287`; `indicator_logic.rs:194`);
- `store_px` refuses with `in_keep(mic_keep(s), x, y)`
  (`fb/mod.rs:297-305`; `indicator_logic.rs:183`);
- `copy_span` splits row copies through `split_span`
  (`fb/mod.rs:315-326`).

`mic_keep` returns the strip rectangle only while `indicator::is_on()`
(`fb/mod.rs:260-264`), and every caller holds the framebuffer lock while it
runs: `fill` (`fb/mod.rs:339-355`), `clear_screen` (`518-535`), `plot`
(`538-556`), `fill_rect` (`559-582`), `scroll_up_pixels` (`584-619`),
`blit_rgba` (`621-706`) and the compositor `copy_row_px` (`752-783`).
The guard confirms those writers no longer contain a raw store of their own
(`capture_tests.rs:633`, store scan at `715-745`), and its arithmetic is
exhaustively pinned by
`split_span_never_returns_a_strip_pixel_and_drops_nothing_else`
(`capture_tests.rs:559`).

Naming every path that can still change a pixel of a live strip, so the
premise is not overstated:

- **The indicator itself**, `draw_mic` (`fb/mod.rs:473-491`), is the only
  raw store whose addresses lie inside the rectangle in a running capture
  build (the boot writers below run before capture can start). It is the strip's
  owner: with `on = true` it writes exactly `lamp::pixel(dx, dy)`, the
  same value already there, and does so under the framebuffer lock
  (`mic_sync`: `fb/mod.rs:454-462`; `mic_sync_checked`: `465-471`;
  `with_present`: `719-733`). With `on = false` it clears the strip, and
  that can only happen after `hide`, which is gated on the hardware quiet
  proof (item 3), so no live strip is cleared.
- **The watchdog's raw store** is a fourth path outside the three
  primitives: `watchdog_paint_logic::paint` calls the closure at
  `watchdog.rs:580`. Its raster refuses the rectangle unconditionally
  (`watchdog_paint_logic.rs:54`), so it cannot change a live strip pixel.
  The dispatch's "three primitives" is accurate for the `fb/mod.rs`
  writers; the watchdog is the separately-pinned `logic` path, as its
  `fb-store:` kind says (`fb/mod.rs:250`).
- **Boot-time stores**: `show_refusal` (`fb/mod.rs:129-153`) and `init`'s
  `clear_screen` (`161-215`, `518`) run before the audio service and before
  any capture can start; at that point `is_on()` is false.
- **No other kernel path.** The guard's whole-source scan admits only
  `drivers/fb/mod.rs`, `main.rs` and `watchdog.rs` as address-touching files
  and `main.rs` only prints the address (`capture_tests.rs:650-690`).
  `FbState` and its `base` are private to `fb/mod.rs` (`fb/mod.rs:79-84`),
  and the remaining users (`console`, `progress`, `panic`, boot frame) go
  through `fb`'s public API, hence the primitives. The strip can be covered
  by a client's scanout only in the real-scanout mode that START already
  refuses (`indicator.rs:82-94`); that is the named later-rung precondition,
  unchanged by this commit.

I repeated the two relay-763 mutations. An unconditional
`write_volatile` added inside the listed `copy_row_px` now fails the guard
with `a raw store in 'keep' writer pub fn copy_row_px(`
(`capture_tests.rs:721-723`), and replacing the watchdog's fixed rectangle
with `None` fails the guard's `logic` check (`capture_tests.rs:741`). A
no-op `split_span` (skip removed) still leaves the store guard green but
fails the exhaustive arithmetic test (`capture_tests.rs:559`), which is the
PR body's stated "primitive whose own check is broken" limitation. The
same limitation covers a broken `mic_keep`: the host guard only requires
that `mic_keep` consult `indicator::is_on()` (`capture_tests.rs:749`), so a
mutation that returns `None` there passes the host suite. That is not a
path in this code; the QEMU console cell is the cover (`test_harness.rs`:
`audio_hda_capture_console`, the `spam()`/`audio_mic_strip_intact()` legs
at `52020-52046`), and I did not run it. The PR body states the limitation;
I report it as a guard boundary, not as an open privacy path.

## 3. What the user is told — CLOSED

The rule is: no capture DMA unless the strip is visibly on, and it stays on
until the DMA stopped and the buffers were zeroed.

- START asks for the strip (`indicator::show`, `indicator.rs:99-121`), which
  publishes ON before drawing and then draws and reads the whole strip back
  under the framebuffer lock (`fb::mic_sync_checked`, `fb/mod.rs:465-471`;
  readback `mic_strip_reads`, `fb/mod.rs:494-510`). Only after `shown` and
  `visible()` does START clear "quiet", write RUN, and record `RUN`
  (`capture.rs:660-671`, `703-707`).
- The lock ordering closes the acknowledgement: earlier writers finish
  before the readback, later writers see `is_on()` true and their primitives
  refuse the strip; the watchdog has no state to sample and refuses the
  rectangle always (item 1). So no writer can cover the acknowledged strip
  while capture runs.
- The indicator can go off in only one place, `hide_if_quiet`
  (`capture.rs:97-105`), and that requires the quiet proof: RUN read back
  clear, the ring zeroed, staging scrubbed (`hw_stop`,
  `capture.rs:264-281`; `stop_and_hide`, `299-313`;
  `controller_stopped`, `315-335`). A failed stop leaves it on.
- `audio_read` returns only what the queue says is staged
  (`capture.rs:598-613`), so whenever it can return samples the strip was
  drawn and read back and no writer covers it.

The one precondition remains the one named in the PR body: a real scanout
flip/mode change while capture runs is not handled today. START refuses
while `HardwareFlip` or the scanout fence is on (`indicator.rs:82-94`), and
in the current images both switches present through the kernel's copy; the
atrium Slice-4 rung must revisit this. That is unchanged by `50d045696` and
is not a regression in this fix.

## 4. Kill-switch repair — CLOSED

The gap the seat found was real: the rung had reshaped `with_present`'s body
outside any audio gate, so a compositor build without audio was not the
previous stage. At the tip the capture-off arm is exactly R2A's original
expression:

- `fb::with_present` (`fb/mod.rs:708-735`): the `#[cfg(not(feature =
  "audio-capture"))]` block (`714-718`) is
  `f(guard.as_ref().map(|s| PresentTarget { s }))` after `take_screen()`
  and `FB.lock()`, the same expression as the body at `a92acdc3c`.
- Every new framebuffer item (`mic_keep`, the three primitives, the mic
  draw/readback/accessor) is `audio-capture`-gated; the per-writer
  capture-off branches are the original expressions (`copy_row_px`
  `752-783`, in particular).
- `watchdog.rs`'s no-audio path is the original raster, now carrying only
  `#[cfg(not(feature = "audio-capture"))]` attributes (`watchdog.rs:490-494`,
  `497-548`); the capture raster is a separate gated function (`556-583`).
  `main.rs`'s new module is gated on `all(freeze-watchdog, audio-capture)`
  (`kernel/src/main.rs:139-140`).

I compiled both sides of the seam at the tip: `cargo xtask build --features
atrium-compositor-g1,freeze-watchdog` (no audio) and `cargo xtask build
--features audio-capture,freeze-watchdog` both finished green. I did not
rebuild `a92acdc3c` for a whole-image byte comparison; the source check
above shows the capture-off expressions are the originals, and the delta's
new code is gated.

## 5. Previous closures — CLOSED

`08fb2cb86..50d045696` touches only
`Plans/PR-BODY-2026-12-06-ot126-r3.md`,
`kernel/src/drivers/audio/indicator_logic.rs`,
`kernel/src/drivers/fb/mod.rs`, `kernel/src/main.rs`,
`kernel/src/watchdog.rs`, `kernel/src/watchdog_paint_logic.rs`,
`tools/audio-hda-logic-tests/src/capture_tests.rs` and
`tools/audio-hda-logic-tests/src/lib.rs`. It does not touch
`capture.rs`, `indicator.rs`, `syscall.rs`, `process.rs` or
`test_harness.rs`, so my relay-763 closures are undisturbed:

- `SYS_TRY_GRANT` and `complete_grant` still refuse capture authority by
  kind, and the host guard still pins both (`capture_tests.rs:549-555` at
  the tip).
- A refused START still stops the queue and scrubs staging before the
  indicator can go off (`capture.rs:660-671`), and the console cell's
  overrun leg is unchanged.
- The earlier framebuffer closures remain: the compositor copy still skips
  the strip (`copy_row_px` now through `store_px`, `fb/mod.rs:752-783`),
  START still reads the strip back (`465-471`), `HardwareFlip` and the
  scanout fence still refuse (`indicator.rs:82-94`), the stop/revoke/kill
  scrubs still run (`capture.rs:264-335`), and the second-reader leg is
  unchanged.

## Validation done in this read

- `cargo test --manifest-path tools/audio-hda-logic-tests/Cargo.toml
  --release` at `50d045696`: **115 passed, 0 failed** (113 before this
  commit plus the two new host tests).
- Mutations in a detached worktree, restored afterwards: a raw store in
  `copy_row_px` is caught (`a raw store in 'keep' writer`); the watchdog's
  `keep` replaced by `None` is caught (guard) and the replay still passes
  the pure raster; a no-op `split_span` is caught by the exhaustive
  arithmetic test; a broken `mic_keep` (returns `None`, `is_on` kept)
  passes the host suite, as stated above.
- Kernel compiles at the tip: no-audio compositor+watchdog and
  capture+watchdog feature sets both green.
- No QEMU run: no `qemu-system-x86_64` on PATH, so no cell was executed.
- No kernel byte-identity rebuild against R2A; no implementation change,
  PR, merge, close-gate run or disk reclaim.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay #742 — OT-126 audio R3 fix re-check (Depak, DeepSeek)

MODEL: DeepSeek, EFFORT: high.
SEAT: Depak
DATE: 2026-12-07
BRANCH: `deepseek/ot126-r3-recheck-depak`

Reviewed `claude/ot126-audio-r3-d99720b`, exactly `4d334c8cf..e5f1b3fb6` (six
commits: `26f9c1f79`, `eb0927698`, `728e4c22d`, `2b6992ed2`, `7bf109628`,
`e5f1b3fb6`), against my relay-713 RETURN
(`Plans/RETURN-2026-12-07-audio-r3-privacy-depak.md`) and the "Review fixes"
section of `Plans/PR-BODY-2026-12-06-ot126-r3.md` at `e5f1b3fb6`. All line
numbers are at `e5f1b3fb6` unless said otherwise.

The dispatch path I was told to read (`Plans/DISPATCH-2026-12-05-relay-557-audio-r2a.md`)
is the older R2A dispatch; relay 742's task is the queue line, and this RETURN's
branch and file are the ones that queue line names. I read the dispatch from
`origin/main` as asked. This is a docs-only, branch-only re-check: no
implementation change, PR, merge, close-gate run or disk reclaim. QEMU is not
installed on this host, so I did not run any cell. RAG was not used; discovery
was direct repository reads.

## Verdict

| # | Item | Status |
|---|---|---|
| 1 | F5: capture root rights; spawn/grant/derive refuse by kind; fixture; other transfer routes | **OPEN — one grant path (`SYS_TRY_GRANT`)** |
| 2 | START pixel readback; HardwareFlip refusal; stack/read erasure; second reader after a kill | **CLOSED** |
| 3 | Indicator lit whenever samples can be read; stated preconditions | **OPEN (latent); preconditions are accurate** |
| 4 | Nothing readable after stop, revoke, kill or a failed stop | **CLOSED** |
| 5 | Features off leave the default kernel unchanged | **CLOSED (source review; not rebuilt)** |

Both open items are in `audio-capture` code and are latent in the current
images. Item 1 needs a capture handle that carries `GRANT` (the fixed root and
its streams carry none); item 3 needs a failed START acknowledgement after an
XRUN with staged data (a display-mode change, a pixel-readback failure, or the
test seam). Neither is in the default kernel.

## 1. F5 — OPEN on `SYS_TRY_GRANT`

The intended parts hold:

- The root has `USE | REVOKE` only (`kernel/src/sched/process.rs:1644-1652`),
  and an opened stream copies the cap's meta rights
  (`kernel/src/arch/x86_64/syscall.rs:10986-10990`), so both are
  `USE | REVOKE`.
- `is_capture_authority` covers the cap and a capture stream, by kind
  (`process.rs:1655-1664`).
- Spawn refuses the capture cap/stream before the generic `GRANT` branch
  (`syscall.rs:2207-2211`); `SYS_GRANT` refuses it after the `GRANT` check
  (`syscall.rs:9493-9498`); `SYS_DERIVE` refuses it before the `DERIVE` check
  (`process.rs:3868-3873`).
- The privacy fixture tries derive, spawn and channel grant on the cap and the
  stream, and then checks the handle still works
  (`userland/neo-init/src/main.rs:11943-11967`, called at `11983-11984`). On
  the old rights (`DERIVE | GRANT`) the first `sys_derive` succeeds, so
  `expect(60, 0, EPERM)` fails; verified by inspection, not by reverting and
  re-running.
- The host guard pins the rights and those three refusals
  (`tools/audio-hda-logic-tests/src/capture_tests.rs:477-506`).

**Open: the second grant entry point.** `SYS_TRY_GRANT`'s implementation
(`syscall.rs:7029-7079`) is documented as "`sys_grant_impl`'s checks, then a
grant that completes only with a parked `SYS_RECV_GRANT`", but it has no
capture-kind refusal. It checks only `source.rights().has_meta(GRANT)`
(`syscall.rs:7046-7049`) and then delivers the cap
(`syscall.rs:7070-7078`). This contradicts the comment at
`process.rs:1641-1642` ("the kind refusals in spawn, grant and derive hold this
even if the rights here change") and PR body line 49 ("whatever its rights").

Concrete case: a kernel with `audio-capture` + `ipc-try-send` (the product
kernel already enables `ipc-try-send`, `tools/xtask/src/main.rs:9133`) and a
holder of a capture cap or stream that carries `GRANT` (the pre-fix root, or a
future delegable capture right). The holder calls
`SYS_TRY_GRANT(channel, h, rights)`; line 7046 passes, there is no kind
refusal, `channel.try_grant` delivers at 7077, and the receiver's
`SYS_RECV_GRANT` gets the handle and can call `audio_read` through it. Today
the fixed root and streams carry no `GRANT`, so line 7046 refuses first — this
is a latent by-kind gap, not a live leak in the current images. The fix is the
same four-line `#[cfg(feature = "audio-capture")]` block after line 7049, plus
a host guard; if the privacy fixture is to exercise it, that build needs
`ipc-try-send`.

The common delivery point is missing the same check. `complete_grant`
(`process.rs:4340-4415`) is where every grant installs, and it already carries
a defence-in-depth kind refusal for ArthurStore ("even if a donor-side syscall
ever let one into a channel", `process.rs:4371-4377`). It has no capture
equivalent. `SYS_TRY_GRANT` reaches it through `ipc::Channel::try_grant`
(`ipc/mod.rs:384-397`), so adding `is_capture_authority` there would close both
grant syscalls at the last step, with the donor-side check in
`sys_grant_impl`/`sys_try_grant_impl` as the first.

No other user-reachable transfer route was found. The handle-table syscalls
are spawn (including `SYS_SPAWN_STDIO` and `SYS_SPAWN_ARTHUR_STORE`),
`SYS_GRANT`/`SYS_TRY_GRANT`, `SYS_DERIVE`, `SYS_CLOSE` and
`SYS_HANDLE_INFO`; only the first three move a handle to another process, and
`SYS_TRY_GRANT` is the one that was missed.

## 2. START readback, HardwareFlip, erasures, second reader — CLOSED

- **"Shown" is a pixel readback.** `indicator::show` sets the request, then
  calls `fb::mic_sync_checked` under the framebuffer lock and returns true only
  if every strip pixel reads back as drawn (`indicator.rs:99-110`;
  `fb/mod.rs:405-411`, `434-450`). The START gate checks both that return and
  `indicator::visible()` (`capture.rs:626-628`, `660-666`). The periodic
  service `sync` does not read back (`indicator.rs:127-132`).
- **The display check refuses HardwareFlip.** `screen_is_the_kernels` returns
  false for either the scanout fence or `PresentMode::HardwareFlip`
  (`indicator.rs:82-94`); `show` then returns false and START refuses. This is
  the same check that previously covered only the fence.
- **The stack copy and a read's bytes are erased.** `stage_period` clears its
  stack period after the staging push, with `black_box` keeping the stores
  (`capture.rs:518-522`). A read uses `pop_scrub_into`, which clears the bytes
  it took from staging (`capture.rs:608`; `abi_logic.rs:571-581`), and the
  syscall's kernel copy buffer is volatile-zeroed after copyout
  (`syscall.rs:11076`, `11087-11092`). The host test
  `a_scrubbing_read_leaves_no_sample_in_the_ring` (`abi_tests.rs:390-408`)
  fails if the scrub is removed or the wrap is mishandled. Minor, non-blocking:
  the comment at `abi_logic.rs:568-570` calls these "volatile stores", but the
  implementation is `fill(0)` + `black_box`; the PR body describes it
  correctly.
- **A second reader after a killed holder sees zeros.** The console cell stages
  non-zero samples, kills the holder, waits for the slot to go, opens again and
  requires the new staging, the ring and its first read to be zero
  (`test_harness.rs:52058-52090`). `open` tears down a dead slot, zeroes the
  ring and allocates fresh staging (`capture.rs:529-558`); the slot `Drop`
  scrubs (`capture.rs:54-71`).

## 3. Indicator whenever samples can be read; preconditions — OPEN (latent)

The stated preconditions are accurate:

- **Lock screen at rung 4 with D3.** PR body line 60 says capture must be
  refused while the screen is locked or before login once D3 gives capture to
  a product process; today the product image cannot build the root
  (`kernel/src/main.rs:38-39`), so there is no product capture to lock. That
  matches the code.
- **Real scanout at Slice 4.** PR body line 61 says both scanout switches still
  present through the kernel's copy, and that when a client buffer really goes
  to scanout a mode change while capture runs must stop capture or keep the
  strip on screen; today the check is at START only. `screen_is_the_kernels` is
  checked in `show` (`indicator.rs:99-110`) and `sync`
  (`indicator.rs:127-132`), not on a later mode change. Accurate as a stated
  precondition.
- **The fake-strip note.** PR body line 62 says a client can draw a look-alike
  strip while the indicator is off until the next sync, and cannot hide the
  real one. This matches the fb clipping: every writer is classed and clipped
  while `is_on` (`fb/mod.rs:218-268`, `478-520`, `522-562`, `567-610`).
- **The canary claim** is narrowed correctly (PR body line 15; runbook lines
  204-206). Nothing else in the range claims more.

**Open: the invariant is not held by construction across XRUN with staged data
and a refused START.**

1. START capture and do not read; let staging fill or a lap be lost. The queue
   goes XRUN and `hw_stop_keep_staging` stops RUN, zeroes the ring, calls
   `mark_quiet()` (`capture.rs:470-479`), keeps `staged > 0`, and leaves the
   indicator on.
2. A second START whose acknowledgement fails (switch to HardwareFlip or the
   scanout fence, a strip geometry/pixel mismatch, or the
   `DEBUG_HIDE_INDICATOR` seam): `show` returns false (`indicator.rs:99-110`).
   `control_locked`'s refusal calls `hide_if_quiet` (`capture.rs:660-665`), and
   `MIC_QUIET` is true from step 1, so `indicator::hide()` runs
   (`capture.rs:97-99`); `settle_indicator` repeats the check on the error path
   (`capture.rs:639-644`).
3. `audio_read` still succeeds: `with_slot` checks only the controller state
   (`capture.rs:576-590`), and `read_span` ignores the queue state and returns
   the staged frames (`abi_logic.rs:732-755`).

Result: staged microphone samples are returned while the indicator is off.
This is latent today because `show` normally cannot fail outside a mode switch
or the test seam, and the mode switch is the named Slice-4 gap. But the code
turns the indicator **off**, not merely leaves it off-screen, so this should be
fixed with that work or now: do not hide while `queue.staged() != 0` (check in
the refusal/`settle_indicator` path, or make `hide_if_quiet` take the slot), or
scrub/discard the staged frames before hiding. Add a cell: XRUN with staged
data, force a failed show, then require either no readable data or the
indicator still on.

## 4. No readable samples after stop, revoke, kill or a failed stop — CLOSED

- **Normal STOP/close.** `control` calls `queue.stop()` (staged = 0) and then
  `stop_and_hide`; `hw_stop` scrubs staging whatever the stop did, and on a
  proven stop zeroes the ring and marks quiet before `hide_if_quiet`
  (`capture.rs:264-281`, `299-310`, `704-709`). The slot is dropped after
  `teardown` (`capture.rs:364-380`).
- **Revoke/kill.** Releasing the last table entry kills the stream; the
  service's `step` sees `!obj.alive()` and tears down
  (`capture.rs:391-398`), and `open` also tears down a dead slot
  (`capture.rs:536-543`). Staging is scrubbed in `hw_stop` and in
  `Drop for CaptureSlot` (`capture.rs:54-71`); `ByteRing::scrub` is
  `fill(0)` + `black_box` (`abi_logic.rs:593-602`). The `_scrub_revoke` and
  `_scrub_kill` cells stage non-zero samples, inject a first-stop failure,
  revoke or kill, and require the slot's backing storage to be zero
  (`test_harness.rs:52142-52189`).
- **Failed stop.** `stop_and_hide` fails the queue and quarantines; `hw_stop`
  has already scrubbed staging; `controller_stopped` scrubs again and, if the
  engines stopped, zeroes the ring and marks quiet. If the engines did not
  stop, the ring is retained but the controller is `Quarantined`, and
  `with_slot` refuses every read (`capture.rs:303-330`, `344-360`, `576-590`).
  The stopfail cell checks RUN still set, staging zero and the indicator on
  (`test_harness.rs:52100-52139`).
- **The reader's kernel copy.** The syscall stack buffer is volatile-zeroed
  after copyout (`syscall.rs:11076`, `11087-11092`); `stage_period`'s stack
  copy is zeroed (`capture.rs:520-522`); `pop_scrub_into` clears the staged
  bytes it took (`abi_logic.rs:571-581`).
- The one retained case is the DMA ring after a failed stop with the engines
  stuck. It stays in the quarantined DMA memory, is not readable by any
  process, and the indicator stays on; that matches the stated quarantine rule
  (PR body lines 31-32).

## 5. Features off leave the default kernel unchanged — CLOSED (source review)

Every addition is behind `audio-capture` or `audio-hda`:

- `Handle::AudioCapture`, `root_audio_capture_cap`, `is_capture_authority` and
  the derive refusal are `#[cfg(feature = "audio-capture")]`
  (`process.rs:1120-1121`, `1197-1198`, `1234-1235`, `1291-1292`,
  `1420-1421`, `1643-1664`, `3870-3873`).
- The spawn/grant/read/close arms and the `is_read` dispatch are gated
  (`syscall.rs:2209-2210`, `9494-9495`, `7981`, `8009`, `10860`, `10866`,
  `11049`); the direction check uses `cfg!(feature = "audio-capture")`.
- The fb clipping is `#[cfg(feature = "audio-capture")]`; without it the old
  unclipped `fill` branch is unchanged (`fb/mod.rs:224-232`, `240-268`,
  `279-292`, `461-474`, `481-...`).
- The audio modules are under `#[cfg(feature = "audio-hda")]`
  (`kernel/src/drivers/mod.rs:16`; `audio/mod.rs`), and
  `audio-capture = ["audio-hda"]` (`kernel/Cargo.toml:454-455`).

The default kernel (no audio features) therefore has no changed code path. The
PR's whole-image byte-identity measurement (PR body line 80) was not rebuilt
here; I checked the source gating only. The disclosed `audio-hda`-only
differences (the CP-37 lock and the stream's direction field) are consistent
with the diff.

## Validation done in this read

- `cargo test --manifest-path tools/audio-hda-logic-tests/Cargo.toml` at
  `e5f1b3fb6`: **113 passed, 0 failed** (includes the new scrub, canary,
  authority and framebuffer-writer guards).
- `git diff --check 4d334c8cf e5f1b3fb6`: clean.
- No QEMU run: `qemu-system-x86_64` is absent from this host. The
  `audio_hda_capture`, `_privacy`, `_console`, `_stopfail`, `_scrub_revoke`,
  `_scrub_kill` and bring-up cells were reviewed in source, not executed.
- No kernel build or whole-image equality run; item 5 is a source-gating
  review.
- No implementation change, PR, merge, close-gate run or disk reclaim.

## Required fixes for the open items

1. Add the capture-kind refusal to `sys_try_grant_impl`
   (`syscall.rs:7046-7049`) and a host guard; optionally add `ipc-try-send` and
   a `SYS_TRY_GRANT` leg to the privacy fixture.
2. Do not hide the indicator while staged frames are readable: check
   `queue.staged() == 0` (or scrub/discard) in the refused-START and
   `settle_indicator` paths; add a cell with XRUN + staged data + a forced
   failed show.

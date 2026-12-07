<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay #763 — OT-126 audio R3 second fix re-check (Depak, DeepSeek)

MODEL: DeepSeek, EFFORT: high.
SEAT: Depak
DATE: 2026-12-07
BRANCH: `deepseek/ot126-r3-recheck2-depak`

Reviewed `claude/ot126-audio-r3-d99720b`, exactly `e5f1b3fb6..08fb2cb86`
(`2242bacff`, `f150c29d6`, `08fb2cb86`), through the full tip
`08fb2cb86edb0e8d4eb3d51daa3a660171e0e86af`, against my relay-742 RETURN
(`Plans/RETURN-2026-12-07-ot126-r3-recheck-depak.md`) and the tip's
"Re-check fixes" section of `Plans/PR-BODY-2026-12-06-ot126-r3.md`. All
implementation line numbers are at `08fb2cb86` unless stated otherwise.

The dispatch path I was told to read
(`Plans/DISPATCH-2026-12-05-relay-557-audio-r2a.md`) is the older R2A
dispatch; the queue line for relay 763 supplies this review's branch and
RETURN filename, which is what I used, as on relay 742. I fetched and read
the named dispatch from `origin/main` as asked. This is a docs-only,
branch-only re-check: no implementation change, PR, merge, close-gate run
or disk reclaim. QEMU is absent on this host, so no cell was executed. RAG
was not used; discovery was direct repository reads.

## Verdict

| # | Item | Status |
|---|---|---|
| 1 | `SYS_TRY_GRANT` and `complete_grant` refuse capture authority by kind; host guard; remaining transfer routes | **CLOSED** |
| 2 | Refused START discards overrun staging before the indicator can go off; cell leg; other readable paths | **CLOSED** |
| 3 | Framebuffer change (compositor copy, watchdog skip, store inventory) is consistent with the indicator claim | **OPEN — watchdog ON-snapshot race; guard does not pin the skip** |
| 4 | Previously closed items stay closed | **CLOSED** |

The privacy read of R3 is **not cleared**: item 3 remains open. It is a
framebuffer-writer race, not a new capture-handle or staged-sample path;
the two open items from relay 742 are fixed.

## 1. `SYS_TRY_GRANT`, `complete_grant`, remaining routes — CLOSED

The missing donor-side refusal is present:

- `sys_try_grant_impl` checks `process::is_capture_authority(&source)` and
  fails the parked receiver with `EPERM` (`kernel/src/arch/x86_64/syscall.rs:7050-7056`).
  The existing missing-`GRANT` check is immediately before it at
  `7046-7049`, so today a cap without `GRANT` is refused by the rights
  check first; the by-kind branch is the one that would fire if the root
  ever carried `GRANT` again. That is the same order as `SYS_GRANT`
  (`9493-9505`).
- The common install point refuses the same kind next to Arthur's store:
  `complete_grant` checks `is_capture_authority(&source)` and returns
  `GrantorMissingGrant` (`kernel/src/sched/process.rs:4378-4383`), directly
  after the ArthurStore arm (`4371-4377`) and before the `GRANT` rights
  check (`4384-4387`). Every grant delivery goes through this function:
  `ipc/mod.rs:394`, `453`, `509` and `572` cover `grant`/`try_grant` and
  their receive sides.
- The host guard pins both new checks
  (`tools/audio-hda-logic-tests/src/capture_tests.rs:517-520`), and the
  privacy fixture now builds `ipc-try-send`
  (`kernel/Cargo.toml:1125`) and calls `sys_try_grant` on both the cap and
  its stream, requiring `EPERM` and continued usability
  (`userland/neo-init/src/main.rs:11958-11960`, called from the two
  `stays_here` legs at `11986-11987`).

Remaining routes by which a capture handle could reach a second process:
none found. The user-reachable handle-table moves are spawn
(`syscall.rs:2207-2211`, including `SYS_SPAWN_STDIO` and
`SYS_SPAWN_ARTHUR_STORE`, which share `sys_spawn_impl`),
`SYS_GRANT` (`9478-9505`), `SYS_TRY_GRANT` (`7029-7056`) and `SYS_DERIVE`
(`process.rs:3868-3873`). `SYS_CLOSE` and `SYS_HANDLE_INFO` do not move a
handle. A capture stream is created only in the caller's own table by
`audio_open` (`syscall.rs:10933-10986`). Kernel installation is the boot
fixture (`main.rs:1292-1296`, `audio-capture-root`) and the test/fixture
paths, not a user syscall. With both grant syscalls refused at the donor
and at `complete_grant`, a capture cap or stream cannot be granted even if
its rights later change.

## 2. Refused START discard and the cell leg — CLOSED

At the refusal, the driver now stops the software queue and scrubs staging
before it may hide the indicator:

- `capture.rs:660-671`: `slot.queue.stop()` sets `staged = 0`
  (`abi_logic.rs:760-770`), `slot.staging.scrub()` erases the backing bytes
  (`abi_logic.rs:593-602`), then `hide_if_quiet()` (`capture.rs:97-105`) is
  the only hide. Since the preceding XRUN's hardware stop proved quiet and
  zeroed the DMA ring (`capture.rs:470-482`), `MIC_QUIET` is true and the
  indicator can go off only after the reader-visible state is empty.
- The failed-program step also scrubs (`capture.rs:675-681`).

The new cell leg is `test_harness.rs:52082-52114`: it fills non-zero
samples, STARTs to an XRUN, requires `debug_staging_is_zero() == Some(false)`,
forces the failed acknowledgement with `debug_hide_indicator()`, requires
START to fail, then requires no returned data and
`debug_staging_is_zero() == Some(true)`. Both halves of the discard are
load-bearing: without `queue.stop()` the read would still return the XRUN's
staged data while the indicator is off; without `staging.scrub()` the count
is zeroed but the storage check at `52111-52114` fails. I verified the
source ordering and the cell's assertions; I did not run QEMU.

Other paths that could leave samples readable while the indicator is not
confirmed lit: none found in the current images. STOP/close/revoke/kill
already zero or fail the queue and scrub staging
(`capture.rs:264-281`, `291-310`, `312-330`, `344-360`, `54-71`); a
controller stop/quarantine calls `controller_stopped`, which fails the
queue and scrubs (`capture.rs:318-330`). The later `!opened || state() !=
Running` START failure (`capture.rs:697-704`) zeroes the staged count via
`queue.fail()` but does not scrub the backing bytes there; it is not
readable (`read_span` returns `Again` with `staged == 0`), and the
controller quarantine goes through `controller_stopped`'s scrub. The
already-running early return (`capture.rs:650-652`) still does not re-check
`shown`, but while running `MIC_QUIET` is false, so `hide_if_quiet` cannot
turn the indicator off; the remaining way it can be off-screen is the
disclosed Slice-4 real-scanout mode change (PR body line 61), not a
default-image path. That named precondition stands unchanged.

## 3. Framebuffer change — OPEN (watchdog transition)

The compositor copy itself is correct. `PresentTarget::copy_row_px`
snapshots `mic_keep` under the batch's framebuffer lock and tests the
**destination** pixel `(dst_x + i, dst_y)` before the store
(`kernel/src/drivers/fb/mod.rs:715`, `723-727`, `734`). Spans entering,
leaving, or wholly inside the strip retain correct source indexing; the
same-lock readback accessor is `fb/mod.rs:701-704`. This writer is not the
problem.

The watchdog skip is not safe across START. `watchdog::paint` samples
`indicator::is_on()` **once** into `keep`
(`kernel/src/watchdog.rs:514-518`) with no framebuffer lock, then uses that
snapshot for every pixel (`543-547`) before its raw
`write_volatile` (`550-553`). `indicator::show` publishes ON and draws plus
reads back the strip under the framebuffer lock (`indicator.rs:99-113`;
`fb/mod.rs:405-411`, `434-450`), which cannot exclude the watchdog's
independent AP writer. Concrete interleaving:

1. Use a capture-enabled image with the freeze watchdog and a framebuffer
   the strip admits, e.g. 416x44. `strip(416, 44)` reserves x=356..411,
   y=4..23 (`indicator_logic.rs:28-33`); four watchdog lines at scale 1
   put `top = 44 - 28 - 4 = 12`, painting rows 12..39, and the basic line
   `WATCHDOG ... matmul jobs=... wait=...` is longer than the 72 glyph
   columns needed to reach x=356.
2. On the drawing AP, enter `paint` while ON is false and load
   `keep = None` at `watchdog.rs:514`; pause it there.
3. On the BSP, START capture. `show()` draws and reads back the whole
   strip and returns true; the capture path sets RUN (`capture.rs:706-708`).
4. Resume the AP. Its cached `None` bypasses the skip and writes yellow
   and black over the strip while capture is live, after the readback that
   acknowledged START.

A subsequent `indicator::sync` may repair the pixels, but the claimed
invariant ("while it is on, every kernel framebuffer writer skips the
strip") has already failed. This is the watchdog's admitted small-screen
case; the absence of a QEMU overlap leg does not close it.

The new inventory guard does not pin this either. It classifies stores by
their **containing function** (`capture_tests.rs:612-616`) and accepts the
mere presence of `mic_keep`/`in_mic_keep`/`indicator::is_on()` in a `keep`
writer (`642-646`), not that a store site is guarded. I checked two
mutations in a detached worktree, restoring the sources afterwards:

- Add an unconditional raw store at the start of the already-listed
  `copy_row_px` (it clears strip pixel (964,4) on a 1024-wide screen
  before the existing clipped loop). The guard **passes**, because
  `copy_row_px` is listed and still contains `in_mic_keep`.
- Replace the watchdog's skip `continue` with `core::hint::spin_loop()`,
  so the condition is evaluated but the store still happens. The guard
  **passes**, because the function still contains `indicator::is_on()`.

So the PR body's "one list of every framebuffer store" and the guard's
ability to hold a future raw store are overclaimed for stores added inside
an already-listed function, and the guard does not establish that the
watchdog's skip is effective across the START transition.

Required: make the watchdog's reservation safe across START — for example
always reserve the strip rectangle in capture-enabled builds regardless of
ON, or take the framebuffer lock / an admission rule that excludes the
interleaving — and add a host test that actually exercises the
off-snapshot/START/resume transition and fails when the skip is removed.
If the one-list wording is kept, the guard needs a per-store discriminator
(or a routed writer interface), not only per-function token presence.
Merely reloading ON immediately before each store still leaves a
check-to-store race.

## 4. Previous closures — CLOSED

- **START readback, HardwareFlip, stack/read erasure, second reader.**
  `indicator.rs` is unchanged in this delta; `show` still reads back
  (`99-113`) and `screen_is_the_kernels` still refuses the fence and
  HardwareFlip (`82-94`). `stage_period` still scrubs its stack period
  after staging (`capture.rs:518-522`), and `pop_scrub_into` remains the
  read path (`capture.rs:608`; `abi_logic.rs:568-581`). The second-reader
  leg is unchanged (`test_harness.rs:52116-52146`).
- **Nothing readable after stop, revoke, kill or failed stop.** The delta
  only adds scrubs on the refused/failed START branches; it removes none.
  `hw_stop` scrubs before the indicator decision (`capture.rs:264-281`),
  `stop_and_hide` fails and quarantines on a failed stop (`291-310`),
  `controller_stopped` fails and scrubs (`312-330`), `with_cap` fails and
  scrubs when the controller has left Running (`344-360`), and
  `Drop for CaptureSlot` scrubs (`54-71`).
- **Features off leave the default kernel unchanged.** All new branches
  are gated: the `SYS_TRY_GRANT` kind check and the `complete_grant` check
  are `#[cfg(feature = "audio-capture")]`; the refused-START scrub is in
  the already-`audio-capture` capture driver; the watchdog `keep` is
  `#[cfg(feature = "audio-capture")]`; the new `mic_strip_shows_on` is
  `neo-test + audio-capture`. No default-kernel path changes.

## Validation done in this read

- `cargo test --manifest-path tools/audio-hda-logic-tests/Cargo.toml
  --release` at `08fb2cb86`: **113 passed, 0 failed**.
- Detached-worktree mutations described in item 3: the unlisted store
  inside `copy_row_px` and the removed watchdog skip both leave the guard
  green; sources restored, worktree clean.
- No QEMU run: `qemu-system-x86_64` is absent. The frame cell and the new
  console leg were reviewed in source, not executed.
- No kernel build or whole-image equality run; item 4's feature-off check
  is the source gating review.
- No implementation change, PR, merge, close-gate run or disk reclaim.

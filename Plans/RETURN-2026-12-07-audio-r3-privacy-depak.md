<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 713 — Depak privacy review of OT-126 audio R3

**Verdict: FAIL / changes required.** I independently confirm relay 712's F1–F4 (three P1 privacy defects and one P2 provenance gap) and add F5: `AudioCapture` is not kept non-inheritable. The CP-37 repair itself passes, and the normal open/close/revoke/staging paths are wired; the failure exits and the non-compositor framebuffer writers are not.

Reviewed `origin/claude/ot126-audio-r3-d99720b`, exactly `a92acdc3c..4d334c8cf`:

- `a92acdc3cdea2e1228d11e6212026681c5a8968a` — base.
- `ad5157cf9f61a49a0942de9286ebdba06afee5ab` — `CTRL` becomes an `IrqSafeMutex` (CP-37).
- `4d334c8cfd3519ffac1c63c6648eceb50d1c4096` — `audio_read`, `AudioCapture`, the capture route/stream/ring and the microphone indicator.

All implementation references are **file:line at `4d334c8cf`**, including unchanged supporting code. I read the branch, the PR body (`Plans/PR-BODY-2026-12-06-ot126-r3.md`), the first reader's banked RETURN (`Plans/RETURN-2026-12-07-audio-r3-janus.md`, relay 712), `docs/concurrency-pitfalls.md` (CP-1/2/3/37/56/117) and the I-14/I-15 entries in `docs/complexity-governance.md`. This is a docs-only, branch-only review: no implementation change, PR, merge, close-gate run or disk reclaim. The RETURN branch starts at fetched `origin/main` `7c3411cd6499bce0817aacb29e4709457716ac49` (which already carries relay 712's RETURN).

RAG was not used for this read; the symbol and file reads were direct repository reads. `qemu-system-x86_64` is absent from this host, so no QEMU cell was rerun.

## Findings

### F1 — P1 (confirm relay 712 F1): a failed START can turn the indicator off after an unproven hardware stop

**Location:** `kernel/src/drivers/audio/hda/capture.rs:519` (`settle_indicator`, especially 525–527), reached from `capture.rs:506`–515.

`settle_indicator` treats `!queue.hardware_running()` as permission to hide. That is only the software queue state (`abi_logic.rs:636`). A failed STOP deliberately changes the queue to `Failed` and quarantines the controller while retaining RUN and the DMA buffers: `capture.rs:201`–212, `capture.rs:217`–233, `hda.rs:737`–747. No RUN-clear or zero proof follows from `Failed`.

Concrete sequence:

1. Open and START capture; the device writes microphone data into the ring.
2. STOP with the capture stream refusing to clear RUN, including the controller-wide quarantine retry (`stop_and_hide` at `capture.rs:201`). `hw_stop` skipped its clear/zero because `stream_stop` did not prove the stop (`capture.rs:183`–197); the queue is `Failed`. If the quarantine retry also fails to stop, `controller_stopped` correctly leaves the indicator on (`capture.rs:224`–232, `hda.rs:734`–747).
3. Call START again on the still-installed handle. `control` calls `indicator::show` and then fails in `with_slot` because the controller is `Quarantined` (`capture.rs:462`–470).
4. The failed-START tail calls `settle_indicator` (`capture.rs:511`). The `Failed` queue reports not running, so it calls `indicator::hide` without another hardware readback or ring zero (`capture.rs:526`–527); `control`'s `sync` then paints the strip off (`capture.rs:514`).

If the quarantine retry also failed, RUN may still be set and capture DMA may still be running. The indicator is then off with no stop/zero proof, exactly the order the rule forbids. The source guard `tools/audio-hda-logic-tests/src/capture_tests.rs:406` asserts this software-state condition instead of checking the failure sequence.

**Required:** retain a hardware-quiescence-and-scrub proof independently of the queue's Running/Failed state. A failed START on a quarantined controller must preserve the indicator (or a visible unresolved warning) until RUN is read back clear and the ring/staging are zeroed. Add a stop-timeout → failed-START discriminator that checks hardware RUN, retained ring contents and the actual indicator state.

### F2 — P1 (confirm relay 712 F2): teardown drops uncleared private staging when the first stop times out

**Location:** `kernel/src/drivers/audio/hda/capture.rs:257`–272 (`teardown`). Supporting ownership boundary: `capture.rs:237`–253 (`with_cap`); conditional scrub: `capture.rs:183`–197 (`hw_stop`).

`with_cap` temporarily takes `ctrl.cap` out (`capture.rs:241`). `teardown` calls `stop_and_hide`; if the first `stream_stop` fails, `stop_and_hide` calls `ctrl.quarantine` (`capture.rs:209`) while `ctrl.cap` is `None`. `controller_stopped` therefore cannot find the detached `cap.staging` (`capture.rs:217`–233). `teardown` then takes the slot and drops it (`capture.rs:262`). The `with_cap` post-call cleanup cannot repair this because `cap.slot` is already `None` (`capture.rs:243`–248). `CaptureSlot`/`ByteRing` have no scrubbing `Drop`; `ByteRing::clear` is a plain array assignment (`abi_logic.rs:555`–575), not a volatile erasure.

Concrete sequence:

1. START capture and leave at least one nonzero microphone period unread in private staging.
2. Close/revoke the last stream handle, or kill its last holder. The service observes `!obj.alive()` and enters `teardown` through `with_cap` (`capture.rs:287`–289).
3. Make the first capture RUN-clear poll time out. It skips `slot.staging.clear()`.
4. Quarantine stops the engines on its second attempt. `ctrl.cap` is `None` during that call, so `controller_stopped` zeros the DMA ring and hides the indicator but misses the detached staging.
5. `cap.slot.take()` drops the `Box` containing the unread samples; the private PCM reaches heap deallocation without the promised zeroing.

The same uncleared-staging result occurs when a controller-wide quarantine with `ctrl.cap` present cannot stop the engines (`capture.rs:217`–233, `engines_stopped=false`), after which the service exits (`hda.rs:1358`).

**Required:** scrub private staging independently of hardware-stop success, and before every slot destruction, including detached slots. Keep the DMA ring retained and the indicator on until the separate DMA-stop proof permits clearing them. Use an erasure mechanism whose stores survive optimization when followed by deallocation (the syscall path already uses volatile stores at `syscall.rs:11080`–11090). Add close, ancestor-revoke and killed-holder tests with nonzero samples and injected stop failure; inspect backing storage, not only queue counters.

### F3 — P1 (confirm relay 712 F3): the indicator is protected only against compositor presents; console writers can erase it during capture

**Location:** `kernel/src/drivers/fb/mod.rs:337`–343 (`mic_sync` explicitly does not take the screen from the progress console), `fb/mod.rs:521`–534 (the indicator overlay exists only in `with_present`), `kernel/src/drivers/fb/progress.rs:228`–235 (a progress row clear fills the entire row), and `kernel/src/drivers/audio/indicator.rs:90`–108 (the Lamp acknowledgement is not invalidated by these writes).

The compositor hook is correctly placed after its copy, under the same FB lock: `fb/mod.rs:521`–534, called from `atrium/buffer.rs:452`. Other supported framebuffer writers bypass it. The shipped `audio-bringup-capture` pulls `fb-progress-console` (`kernel/Cargo.toml:463`, `469`), and `mic_sync` leaves that console active (`fb/mod.rs:337`–343). A progress row clear calls `fb.fill(0, row * h, usize::MAX, h, BG)` (`progress.rs:231`, fill at `fb/mod.rs:221`–238), which fills the whole width including the MIC rectangle at `indicator_logic.rs:16`–18, `28`–33. `Lamp::visible()` (`indicator_logic.rs:109`–111) remains true because it is a generation counter, not a pixel readback.

Concrete sequences:

- In the bring-up image, START capture. `indicator::show` draws the strip and then logs `audio-hda: mic indicator on ...` (`indicator.rs:103`–107); the `capture gen=... running` log is emitted after the RUN write (`capture.rs:584`–587). If the progress cursor is at the last row, the first line wraps to row 0 and clears it, and the second advances to row 1 and clears it; at `scale_for` 1 the strip y=4..23 spans rows 0 and 1 (`fb/progress_logic.rs:24`–29, 41–43; `indicator_logic.rs:16`–18). RUN and `Lamp::visible` are true while the rectangle is erased. The strip returns only at the next service/control `sync` (`hda.rs:1357`; `capture.rs:514`), up to one service tick later. The sequence is repeatable whenever the console wraps through rows 0/1.
- The feature combination `audio-hda` + `framebuffer-console` is accepted by the feature graph; a process writing spaces/newlines to fd 1 reaches `fb::console::write_bytes` (`syscall.rs:7447`, `fb/console.rs:30`), whose `draw_glyph`/`fill_rect`/scroll writes over the strip without the compositor overlay (`fb/mod.rs:401`, `421`). A process can keep covering it between service passes.
- At START itself the log emitted after `show` acknowledges visibility can clear row 0 before RUN is set (`indicator.rs:103`; `capture.rs:545`), and the running log can clear row 1 after RUN (`capture.rs:587`). Periodic redraw does not establish continuous visibility.

The event recorder logs intent/acknowledgements, not these framebuffer erasures, so the QEMU `ordering` check cannot see them.

**Required:** reserve/protect the strip against every active framebuffer writer, or reject capture in unsupported display combinations. Include the progress console used by the actual bring-up image and the per-process `framebuffer-console` path. Test framebuffer pixels after console writes and before RUN, in addition to the event log. Preserve CP-37/CP-56 discipline: do not repair this by blocking on FB under `CTRL`.

**Display-mode note (latent, not today's P1):** `screen_is_the_kernels` checks only `scanout_fence_enabled` (`indicator.rs:79`–85), while `present_backend::set_mode(HardwareFlip)` (`present_backend.rs:112`–124) is a separate test-only switch. In this slice the HardwareFlip path still calls `with_present` (`buffer.rs:448`–490) before deferring the fence (`buffer.rs:523`), so today's test mode still paints the kernel framebuffer. When Slice 4 makes that a real scanout, the check must include `mode()`, and a mode change after START must stop capture or force the indicator; `service_thread` currently discards `sync`'s `None` (`hda.rs:1357`), and `control_locked` only checks at START (`capture.rs:545`).

### F4 — P2 (confirm relay 712 F4): the canary does not prove that every later period was written by the device

**Location:** `kernel/src/drivers/audio/hda/capture.rs:561`–568 (the ring receives `0xA5` only at START), `capture.rs:397` (every staged period is then zeroed in the DMA ring), and the check at `capture.rs:399`–404. First-reader reference: `Plans/RETURN-2026-12-07-audio-r3-janus.md` F4; PR body line 11 and runbook line 205 overstate the provenance.

After the first lap, an unwritten or re-read period can contain CPU-written zeros from the previous `stage_period`, so it passes both `CANARY_LEFT` and the fixture's all-zero comparison (`userland/neo-init/src/main.rs:11791`). The canary detects the initial, never-overwritten START contents, not every later reuse.

My additional blind spots, which also apply to the `_privacy` cell's canary:

- If `stage_period` zeroed the ring before copying it to staging, the canary would be erased and the staged period would be zeros; the canary check and the fixture's all-zero comparison would pass. There is no event or oracle for the copy-before-zero order (`capture.rs:391`–398).
- If the `DEBUG_CANARY` fill at `capture.rs:561`–568 were removed, `CANARY_LEFT` would stay 0 and the cell would pass trivially. No test asserts the canary is in the ring at START.
- `debug_canary_left()` counts periods containing `0xA5`; it is not a per-period provenance or a memory-scrub oracle.

**Required:** narrow the PR/runbook claim to detecting reads of the initial, never-overwritten START contents, or add an independent per-reuse freshness discriminator (a link-position/period proof, or a QEMU input pattern that is not silence). Add a test that a reversed copy/zero order and a removed fill fail, and do not equate silence plus absence of the initial canary with provenance of every read.

### F5 — P2 (new, second-reader addition): `AudioCapture` is spawn-inheritable, derivable and grantable; only its build-feature holder is constrained

**Location:** `kernel/src/sched/process.rs:1640`–1649 (`root_audio_capture_cap`: `USE | DERIVE | GRANT | REVOKE`), `kernel/src/arch/x86_64/syscall.rs:2207`–2215 (generic spawn inheritance for any handle carrying `GRANT`), `kernel/src/sched/process.rs:3833` (`derive_handle`), and `kernel/src/arch/x86_64/syscall.rs:9467`–9520 (`sys_grant_impl`; its kind refusals cover Installer, SystemStore, ArthurStore, MountAuthority and PowerControl, but **not** `AudioCapture`).

The cap is not forgeable: there is no user-mint syscall; it is constructed only by `root_audio_capture_cap` and cloned by the cap graph. Arthur has no product path today; the root is installed only for `audio-capture-root` (`main.rs:1292`–1296), and `main.rs:38`–39 refuses that feature with `product`. Revoke is immediate for authority: a running stream is a descendant of the cap, and the fixture's `sys_revoke(Handle(cap))` removes it and returns `EBADF` at once (`userland/neo-init/src/main.rs:11960`–11970), with the hardware stop following on the service pass.

The "isn't inheritable" requirement is not enforced, however. A holder with `GRANT` can pass the cap to a child through `SYS_SPAWN` by naming its fd (the generic branch at `syscall.rs:2207` clones it with the same rights); a holder with `DERIVE` can duplicate it (`process.rs:3833`); and a holder with `GRANT` can send it over a channel (`syscall.rs:9467`). There is no kind-level refusal for `AudioCapture` at any of those three points. This is not automatic inheritance — the parent must name the fd — but it is spawn inheritance, and the task's "isn't inheritable" is not held by construction. The source guard `tools/audio-hda-logic-tests/src/capture_tests.rs:417`–441 only checks that the build features which pull `audio-capture-root` are the neo-test cells and `audio-bringup-capture`; it does not exercise the handle graph.

**Required:** block `AudioCapture` at the spawn-inheritance point by kind (and decide explicitly whether `SYS_GRANT`/`derive` are the intended route, or remove `GRANT`/`DERIVE` from the root and use a kernel-only transfer). Add a host or QEMU discriminator: a holder with the root tries `SYS_SPAWN` with the cap, and the child must not receive it.

## Requested checks (the six in relay 713)

| # | Result | Evidence and boundary |
|---|---|---|
| 1. Indicator ordering, draw failure, every start/stop/error/revoke/lock/mode/death order | **FAIL** | The draw-failure branch itself refuses: `show` returns false and `control_locked` checks `!shown \|\| !indicator::visible()` (`capture.rs:545`; `indicator.rs:97`). But visibility is a state ack, not pixels, so F3's console cover is invisible to it; F1 hides after an unproven stop; a real `show()==false` is not exercised by a cell (the privacy cell forces `shown=false` after a successful draw, `test_harness.rs:4893`, `capture.rs:541`–544). The display-mode check is incomplete for a future real `HardwareFlip` scanout (note under F3). |
| 2. No client can draw over, move or imitate the indicator | **FAIL (partial)** | The compositor hook is correct: the strip is drawn last under the FB lock after each `with_present` copy (`fb/mod.rs:521`–534; `atrium/buffer.rs:452`), and no client maps the framebuffer directly. But `framebuffer-console` fd-1 writes can cover it (`syscall.rs:7447`, `fb/console.rs:30`), the bring-up progress console can cover it (F3), and a client can paint a fake strip when the indicator is off until the next service `sync` (the kernel does not clear it in `with_present` when `is_on` is false). The privacy-critical direction (hiding the real on-strip) is broken by the first two. |
| 3. Who can obtain `AudioCapture`; not inheritable/forgeable; Arthur only when granted; revoke at once | **FAIL** | Grant/derive paths and no user mint are as above; not forgeable. Revoke is immediate for authority (the fixture checks `state==EBADF` and `read==EBADF`, `userland/neo-init/src/main.rs:11960`–11970); the hardware stop is asynchronous and keeps the indicator on until the service pass. Arthur has no product path; the root is test/bring-up only (`process.rs:1636`–1649; `main.rs:38`–39, `1292`–1296). **Inheritance fails: F5.** |
| 4. Captured samples: ring/staging zeroed each period and on stop; nothing logged or readable by another process; a second reader can't read a previous holder's audio | **FAIL** | The DMA ring is zeroed after each staged period (`capture.rs:397`); staging is cleared on a proven stop (`capture.rs:192`), on `controller_stopped` when engines stopped (`capture.rs:221`), and on `with_cap`'s not-running tail (`capture.rs:243`–248); `ByteRing::clear` zeroes the array (`abi_logic.rs:570`–575). No sample is logged: `teardown` prints gen/stopped/completed only (`capture.rs:264`–271); the bring-up prints measures only (`userland/neo-init/src/main.rs:12500`–12520; `audio_measure` keeps sums, not samples). The normal second-reader path is safe: `open` returns Busy for a live slot and `teardown` + `zero_ring` + fresh staging for a dead one (`capture.rs:417`–439). **F2** leaves unread staging unzeroed on a stop timeout; `capture.rs:383` leaves the `period` stack copy unscrubbed; `abi_logic.rs:555`–567 leaves consumed staging bytes until stop; no QEMU cell exercises a close-then-open second reader or a killed sole holder. |
| 5. Locked screen / before login: capture refused or the rule stated | **PASS (with the caveat that the rule, not code, is the current gate)** | The product image cannot build the capture root: `main.rs:38`–39 `compile_error!`; the `product` list (`kernel/Cargo.toml:168`–178) names no audio/capture feature. The PR body states D3: only neo-test fixtures and the Lenovo bring-up image hold the root, and who may hold it in a product image is J.c.'s decision before the wake-word rung (`Plans/PR-BODY-2026-12-06-ot126-r3.md:13`); the bring-up runbook records the same (`docs/runbook-baremetal-lenovo-80e3.md:197`–202). There is no product capture and no lock screen in the bring-up image, so there is nothing to gate today. If D3 later gives capture to a product process, a lock-screen/login refusal must be added; none exists in this code. |
| 6. The `_privacy` cell's ordering record and canary actually fail when the order is wrong | **PASS for the ordering record; FAIL for the canary** | `indicator_logic::ordering` (`indicator_logic.rs:149`–177) is exercised against wrong sequences in `tools/audio-hda-logic-tests/src/capture_tests.rs:306`–320 (RUN without SHOWN, OFF before RUN-clear, OFF before ZEROED, ZEROED while running, unknown/overflow, end running/on), and the cell checks the real event stream (`test_harness.rs:4903`–4904). The canary is one-sided: it fails when a staged period still holds the initial START canary, but not when a later period is a CPU-zeroed reuse (F4), not when the copy/zero order is reversed, and not when the fill is removed. The cell's first START is an artificial `shown=false` after a successful draw (`test_harness.rs:4893`; `capture.rs:541`–544), not a real draw-failure test. |

## What the QEMU cells do and do not show

- `audio_hda_capture` and `audio_hda_capture_privacy` have no `fb-progress-console`; their indicator is drawn on the kernel framebuffer and checked only through the event log, `shown_count`, `indicator_refusals`, `indicator_on`, `ring_zero` and `canary_left` (`test_harness.rs:4877`–4990). They do not read the framebuffer back.
- `audio_hda_bringup_capture` is the one capture cell with `fb-progress-console` (`kernel/Cargo.toml:463`, `469`), but it also checks only the event log and counts (`test_harness.rs:5001`–5032). It cannot see F3's cover.
- None of the three injects a capture stop timeout, a killed sole holder, or a close-then-open second reader; F1/F2 and the second-reader/exit paths are author-reasoned, not cell-tested. `qemu-system-x86_64` is not installed here, so I did not rerun them.
- QEMU's `hda-duplex` input is digital silence; the cells prove the path and the order, not a real codec, real microphone content, FIFO/cache behavior, physical latency, or visibility on the Lenovo panel. The runbook's tone/quiet measurement is the acceptance evidence and has not been recorded as a successful hardware run.

## Validation done in this read

Executed against the exact review tip (`4d334c8cf`), in a detached worktree:

- `cargo test --manifest-path tools/audio-hda-logic-tests/Cargo.toml`: **109 passed, 0 failed** (including the capture queue/config/indicator/ordering/route source guards).
- `git diff --check a92acdc3c 4d334c8cf`: clean (read from the branch; no writes to it).
- No QEMU run: `qemu-system-x86_64` absent. No kernel build was needed for this docs-only privacy read.

## Required before a clean re-review

1. Fix F1: keep the indicator (or a visible unresolved warning) until a hardware RUN-clear and ring/staging zero proof exists; a failed START on a quarantined controller must not hide it. Add the stop-timeout → failed-START discriminator.
2. Fix F2: scrub private staging before every slot destruction, independently of the DMA-stop proof; make the erasure survive deallocation; add close/ancestor-revoke/killed-holder tests with nonzero samples and an injected stop failure.
3. Fix F3: reserve/protect the MIC rectangle against the progress console and the per-process `framebuffer-console`, or reject capture in those display combinations; add a pixel readback after console writes and before RUN. Keep the compositor hook.
4. Narrow or strengthen F4: do not claim every read was device-written from the initial canary alone. Add a per-reuse freshness discriminator and a test that a reversed copy/zero or a removed fill fails.
5. Fix F5: refuse `AudioCapture` at spawn inheritance by kind (and decide the intended grant/derive route); add the child-does-not-receive-it discriminator.
6. Add the missing failure-path cells (stop timeout, killed sole holder, second reader after close) and run `audio_hda_capture`, `audio_hda_capture_privacy`, `audio_hda_bringup_capture` plus the earlier audio cells at `NEO_SMP=4`.
7. On the Lenovo, photograph the strip at RUN and the `audio-hda: capture gen=... running` lines, including a console-wrap moment; if the strip is covered, the run fails the privacy check even if the measurements pass. Refresh the PR body's stale base/first-commit identifiers (`PR-BODY` lines 4 and 7: the reviewed base is `a92acdc3c`, the first reviewed commit `ad5157cf9`) and the overbroad capture-off equality comment at `kernel/Cargo.toml:452` (the PR body already qualifies it).

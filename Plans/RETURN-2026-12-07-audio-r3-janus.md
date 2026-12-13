<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 712 — Janus code review of OT-126 audio R3

**Verdict: FAIL / changes required.** The CP-37 mutex repair passes. The capture rung has three blocking privacy defects (F1–F3), plus an overstated canary claim (F4).

Reviewed `origin/claude/ot126-audio-r3-d99720b`, exactly `a92acdc3c..4d334c8cf`:

- `ad5157cf9f61a49a0942de9286ebdba06afee5ab` — IRQ-safe controller lock.
- `4d334c8cfd3519ffac1c63c6648eceb50d1c4096` — capture and indicator.

All implementation references below are **file:line at `4d334c8cf`**, including unchanged supporting code. Read the branch's `Plans/PR-BODY-2026-12-06-ot126-r3.md`, CP-37, CP-1/2/3, CP-56 and the interrupt/teardown entries in `docs/concurrency-pitfalls.md`, and I-14 in `docs/complexity-governance.md`.

The requested `git fetch origin` and read of `origin/main:Plans/DISPATCH-2026-12-05-relay-557-audio-r2a.md` were completed. That older dispatch names the R2A review branch/file; Relay 712 explicitly replaces those with `codex/audio-r3-janus` and this RETURN. The RETURN branch starts at fetched `origin/main` (`5cbde0fd4ac39378d3693fa4550fb59bab1e0af2`). This is a docs-only, branch-only review: no implementation changes, PR, merge, close-gate run or disk reclaim. RAG health at `127.0.0.1:8404` returned connection refused; discovery/read-through used repository files directly.

## Findings

### F1 — P1: failed START can extinguish the indicator after an unproven hardware stop

**Location:** `kernel/src/drivers/audio/hda/capture.rs:518` (`settle_indicator`, especially 525–527), reached from `capture.rs:511`.

`settle_indicator` treats `!queue.hardware_running()` as permission to hide. That only describes the software state. A failed hardware stop deliberately changes the queue to Failed and quarantines the controller while retaining the indicator and DMA buffers: `capture.rs:201`, `capture.rs:217`, `hda.rs:734`. No RUN-clear or buffer-zero proof follows from Failed.

Concrete sequence:

1. Open and START capture; let the device write microphone data into the ring.
2. STOP with the capture stream refusing to clear RUN, including the controller-wide quarantine retry. `stop_and_hide` fails the queue and quarantines. RUN has not read back clear; the DMA ring has not been zeroed; the indicator correctly stays on. The stream handle remains installed and alive.
3. Call START again on that handle. `control` calls `indicator::show`, but `with_slot` returns ENODEV because the controller is Quarantined (`capture.rs:464`).
4. The failed-START tail calls `settle_indicator`. The Failed queue reports not running (`abi_logic.rs:636`), so it calls `indicator::hide` without another hardware readback or ring zero. The following `indicator::sync` paints the strip off (`capture.rs:514`).

This violates the explicit quarantine rule even though quarantine also attempts to clear PCI bus mastering: RUN-clear and zeroing were never proven. The source guard at `tools/audio-hda-logic-tests/src/capture_tests.rs:406` asserts this faulty software-state condition rather than checking the failure sequence.

**Required:** retain a hardware-quiescence-and-scrub proof independently of the queue's Running/Failed state. A failed START on a quarantined controller must preserve an unresolved warning. Add a stop-timeout → failed START discriminator that checks hardware RUN, retained ring contents and actual indicator state.

### F2 — P1: teardown drops uncleared private staging when the first stop times out

**Location:** `kernel/src/drivers/audio/hda/capture.rs:261`–262 (`teardown`). Supporting ownership boundary: `capture.rs:241`; conditional scrub: `capture.rs:189`.

The staging clear in `hw_stop` happens only when its first `stream_stop` succeeds. On failure, `stop_and_hide` calls quarantine while `with_cap` has temporarily removed the capture object from `ctrl.cap`. `controller_stopped` therefore cannot find its staging (`capture.rs:218`). `teardown` subsequently takes and drops the slot without clearing it. The post-call cleanup in `with_cap` cannot repair this because the slot is already None (`capture.rs:243`).

Concrete sequence:

1. START capture and leave at least one nonzero microphone period unread in private staging.
2. Close/revoke the last stream handle, or kill its last holder. The service observes `!obj.alive()` and enters `teardown` through `with_cap` (`capture.rs:287`).
3. Make the first capture RUN-clear poll time out. It skips `slot.staging.clear()`.
4. Quarantine stops the engines on its second attempt. `ctrl.cap` is None during this call, so `controller_stopped` zeros the DMA ring and hides the indicator but misses the detached staging.
5. `cap.slot.take()` drops the Box containing the unread samples. Neither `CaptureSlot` nor `ByteRing` has a scrubbing Drop. The private PCM reaches heap deallocation without the promised zeroing.

The defect also exists if the quarantine retry cannot stop the engines: keeping DMA memory quarantined is appropriate, but it does not justify dropping private CPU staging uncleared. A controller-wide quarantine with `ctrl.cap` present and `engines_stopped=false` also leaves staging uncleared (`capture.rs:220`), after which the service exits (`hda.rs:1358`).

**Required:** scrub private staging independently of hardware-stop success, and before every slot destruction, including detached slots. Keep the DMA ring retained and the indicator on until the separate DMA-stop proof permits clearing them. Use an erasure mechanism whose stores survive optimization when followed by deallocation. Add close, ancestor-revoke and killed-holder tests with nonzero samples and injected stop failure; inspect backing storage rather than only queue counters.

### F3 — P1: the indicator is protected only against compositor presents; console writers can erase it during capture

**Location:** `kernel/src/drivers/fb/mod.rs:529` (overlay only in `with_present`), with the visibility acknowledgement at `kernel/src/drivers/audio/indicator.rs:97`.

The compositor hook is correctly placed after its copy, under the same FB lock. Other supported framebuffer writers bypass that hook. In particular, the shipped `audio-bringup-capture` pulls `fb-progress-console` (`kernel/Cargo.toml:463`), and `mic_sync` explicitly leaves that console active (`fb/mod.rs:330`). Progress row clears fill the entire row without reserving or restoring the microphone strip (`fb/progress.rs:228`, `fb/mod.rs:242`). The Lamp acknowledgement is not invalidated by these writes.

Concrete sequences:

- In the bring-up image, START capture, then emit enough kernel log lines for the progress console to wrap through rows 0 and 1. At 1024×800, scale 1, its 37 text rows wrap; clearing rows 0 and 1 erases all of the MIC rectangle at y=4..23. RUN and Lamp::visible remain true. The strip returns only at a subsequent service/control sync. At START itself the log emitted after `show` acknowledges visibility can clear row 0 before RUN is set (`indicator.rs:103`), and the running log can clear row 1 before the control tail redraws it.
- The accepted combination `neo-test-audio-hda-capture,framebuffer-console` lets a process write spaces/newlines to fd 1 while capture runs. `syscall.rs:7447` → `fb/console.rs:30` → `draw_glyph`/`fill_rect`/scroll writes over the strip without the compositor overlay (`fb/mod.rs:401`, `fb/mod.rs:421`). Repeated writes can keep covering it between service passes.

Periodic redraw does not establish the promised continuous visibility or the claim that a process cannot cover the indicator. The event recorder logs intent/acknowledgements, not these framebuffer erasures.

**Required:** reserve/protect the strip against every active framebuffer writer, or reject capture in unsupported display combinations. Include the progress console used by the actual bring-up image. Test framebuffer pixels after console writes and before RUN, in addition to checking the event log. Preserve CP-37/CP-56 discipline: do not repair this by blocking on FB under CTRL.

### F4 — P2: the canary does not prove that every later period was written by the device

**Location:** `Plans/PR-BODY-2026-12-06-ot126-r3.md:11` (also line 44).

The ring receives `0xA5` only at START (`capture.rs:561`). Every staged period is then zeroed in the DMA ring (`capture.rs:397`). After the first lap, an unwritten/re-read period can contain those CPU-written zeros and pass both `CANARY_LEFT` and the fixture's all-zero comparison (`neo-init/src/main.rs:11791`).

Concrete discriminator input: START; allow one complete lap to overwrite the initial canary and be staged; then have a faulty position/completion path announce a reused period without a fresh device write. The source ring period contains zeros from the previous `stage_period`, so that period passes the existing canary and silence checks. This is a limit of the proposed proof, not a claim that the QEMU device normally behaves that way.

**Required:** narrow the PR claim to detecting reads of the initial, never-overwritten START contents, or add an independent per-reuse freshness discriminator. Do not equate silence plus absence of the initial canary with provenance of every read.

## Requested checks

| Check | Result | Evidence and boundary |
|---|---|---|
| 1. IRQ-safe CTRL, waits, I-14(a), hang interleaving | **PASS** | `hda.rs:597`; `sync/irqsafe_mutex.rs:45`; service guard dropped at `hda.rs:1354`; indicator calls outside CTRL at `capture.rs:506`. ISR at `hda.rs:1229` takes no lock, allocates nothing and calls no governance path. See interleaving below. |
| 2. audio_read authority, memory, state, ABI, nonblocking behavior | **PASS** | Rights lookup `syscall.rs:10913`; arithmetic/range/writable checks `syscall.rs:11040`; direction `hda.rs:161`; live stream/controller check `capture.rs:462`; checked copyout `syscall.rs:11073`. Literal config/number oracle `capture_tests.rs:11` and `capture_tests.rs:49`. Details below. |
| 3. Fenced capture DMA and stated no-IOMMU fallback | **PASS** | Arena allocations and whole-span fences `hda.rs:1048`; fence helper `hda.rs:512`; descriptor geometry `hda.rs:1468`; list refence `capture.rs:168`. Existing admission and notice policy applies to both directions: `hda.rs:12`, `complexity-governance.md:280`. |
| 4. Start/stop/revoke/death privacy on every exit | **FAIL** | Normal paths are wired, but F1 and F2 break failure exits; F3 breaks visible-indicator protection. Killed-holder capture is not exercised by these three QEMU fixtures. |
| 5. Feature-off equivalence or explicit differences | **PASS — disclosure/source review** | PR body line 48 and governance line 299 explicitly distinguish audio-hda-off equality from audio-hda-only differences (IRQ-safe lock and stream direction field). The unconditional direction field exists only inside the audio-hda module. Whole-image equality was not independently rebuilt in this review. |
| 6. QEMU limits and claim honesty | **FAIL — provenance claim; real-hardware limits stated correctly** | F4 overstates the canary. PR body line 11 and runbook line 205 correctly reserve microphone content for hardware. Nothing establishes real codec behavior or physical capture latency here. The privacy claim must also be bounded until F1–F3 and their discriminators are repaired. |

**The 1-in-10 hang interleaving, and why commit 1 closes it:** previously the service thread acquired the plain CTRL spinlock at IF=1; a BSP timer tick preempted it; a user thread then entered an audio syscall on that same BSP at IF=0 and spun for CTRL. It could neither release the service's guard nor take the timer needed to schedule that holder again. `IrqSafeMutex::lock` now masks interrupts **before** acquiring the inner lock and releases the inner guard before restoring the prior IF. The service cannot be timer-preempted while holding CTRL; an IF=0 waiter on another CPU has a holder that can continue running. This is the CP-37 fix, rather than a timing workaround.

Audited CTRL acquisitions in `hda.rs` and its capture child, including boot publication, service, open/abandon/control/read/query, reports, stop, and test helpers. There is no scheduler park, tick wait, yield, user-copy, blocking framebuffer acquisition or present while the guard is held. Service naps precede acquisition (`hda.rs:1326`); show/sync run outside it. There **are bounded hardware polls** under CTRL (`hda_logic.rs:1102`, `hda_logic.rs:1157`, verb transactions), using port-0x80 delay loops (`hda.rs:295`), not scheduler waits or interrupt-driven completion. This is not a proof of short physical interrupt latency. Also, the PR's absolute “framebuffer lock is never taken under it” wording is too strong: `serial_println!` can reach the progress console's **nonblocking try_lock** (`fb/mod.rs:243`). That does not recreate the blocking CP-37 cycle, but is relevant to F3.

**Syscall details:** handle index conversion and unused arguments are checked before dispatch (`syscall.rs:10833`); USE and READ are required. Capture and playback caps cannot open the other direction (`syscall.rs:10955`); a playback stream cannot read. `frames*4` uses checked multiplication and the signed-size limit, and the actual transfer is capped at 1,920 bytes. `validate_user_buf` checks the user half and pointer addition overflow (`syscall.rs:1694`); `check_user_writable` checks every affected user page (`syscall.rs:1792`). This is a byte-slice ABI: no additional pointer alignment is specified or needed by the byte copy, and output length stays a whole number of frames. Zero frames do not dereference the pointer but still resolve/check the stream. Stopped/empty returns EAGAIN; staged XRUN data remains readable by design. `hda::read` releases CTRL before fault-tolerant `user_copy`; no blocking read is introduced. The temporary syscall copy is explicitly volatile-zeroed afterward. The writable preflight can race a sibling unmap; the final checked copy still returns EFAULT, although already-consumed staging is not rolled back. The PR's “EFAULT before anything is taken” wording should retain that concurrency qualification.

**DMA details:** capture BDL and PCM are distinct arena allocations, fenced over their complete programmed spans before they can be used. The four PCM intervals derive from the fenced 7,680-byte ring; geometry checks bound the intervals/address width. No userspace address reaches a DMA descriptor. Private staging is ordinary kernel memory, not a DMA target. In no-IOMMU or IOMMU-not-driven mode, the existing machine-wide decision allows arena-only operation with a notice; unreadable/unknown tables or failed driven-IOMMU proof refuse. As explicitly stated at `complexity-governance.md:285`, arena-only checks constrain our programming, **not a misbehaving device's DMA**. R3 does not add another exception.

**Lifetime details:** normal last close, stream/ancestor revoke, natural exit and kill drain the same counted `AudioStream` handles (`process.rs:2132`, `process.rs:2372`, `process.rs:3637`, `process.rs:5231`, `process.rs:6692`). Last release clears authority through `stream.rs:92`; service sees the dead object at `capture.rs:287`, then stops/reads back, mutes and clears staging/ring before hiding. STOP retains a usable stream handle by design; revoke/death remove authority. A legitimately granted stream in another live process can outlive its opener, as the existing ABI documents; that is not a killed sole-holder case. Hardware teardown is asynchronous to table removal, and a starved service delays it (`stream.rs:20`). These normal mechanisms do not repair the failure paths above.

## Validation and remaining gates

Executed successfully against the exact review tip:

- `cargo test --manifest-path tools/audio-hda-logic-tests/Cargo.toml`: **109 passed**, no failures.
- From `kernel/`, `cargo -Zjson-target-spec check --features audio-capture`.
- From `kernel/`, the same check with `neo-test-audio-hda-capture,framebuffer-console`, with `neo-test-audio-hda-capture-privacy`, and with `neo-test-audio-hda-bringup-capture`.
- `git diff --check a92acdc3c 4d334c8cf`: clean.
- A temporary host fault-injection model copied the unchanged bodies of `hw_stop`, `stop_and_hide`, `controller_stopped`, `with_cap`, `teardown` and `settle_indicator` from the reviewed capture source, with mocked registers/controller quarantine and the real `abi_logic` queue. It reproduced F1's indicator-off without a stop/zero proof and F2's nonzero staging at destruction. A geometry model using the real progress Cursor and indicator rectangle reproduced F3's complete strip erasure on console wrap. These are source-body/model checks, **not kernel or QEMU execution**; no harness code is added to the repository.

The initial plain `cargo check` was refused because this toolchain requires `-Zjson-target-spec`; all reported passing kernel checks include that flag. Scenario builds emitted dead-code warnings, not errors.

`qemu-system-x86_64` is not installed/on PATH, so this review did **not** rerun `audio_hda_capture`, `audio_hda_capture_privacy`, `audio_hda_bringup_capture`, the earlier cells, or the claimed 30-run stress sequence. The branch's QEMU claims are author-reported. Existing fixture read-through shows synchronous explicit revoke/STOP paths and final state/event checks (`test_harness.rs:4877`, `neo-init/src/main.rs:11930`, `neo-init/src/main.rs:11939`), not a capture holder killed while running, stop-failure recovery, or live framebuffer overwrite checks. The final ring check does not inspect freed staging, and the event stream's ZEROED marker is not an independent memory oracle.

QEMU digital silence and shape fixtures cannot establish Lenovo codec/pin/amp behavior, that physical microphone content reaches memory, real sound quality, FIFO/cache behavior on the actual controller, physical latency, or visibility on a real panel. The runbook's tone/quiet hardware acceptance remains outstanding; its measurement plan is not a recorded successful hardware run.

Before a clean re-review: repair F1–F3, narrow or strengthen F4, add the failure/death/display discriminators, and run the three QEMU cells plus the affected earlier audio cells at SMP=4. Keep the isolated CP-37 repair. Refresh the draft's stale base/first-commit identifiers (`PR-BODY` lines 4 and 7: the reviewed base is `a92acdc3c`, and the first reviewed commit is `ad5157cf9`) and the overbroad capture-off equality comment at `kernel/Cargo.toml:452` to match the explicit qualification already in the PR body.

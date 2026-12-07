<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 762 — Janus second narrow re-check of OT-126 audio R3

**Verdict: changes required. Item 1 CLOSED; item 2 OPEN (P1); item 3 OPEN; item 4 CLOSED. Relay-741 F3 remains OPEN because the watchdog can overwrite an acknowledged live strip across START.** The compositor-copy counterexample is fixed. Previously closed F1, F2, F4, scrub/code-generation, playback-race and feature-off items remain closed within this delta review.

Reviewed `claude/ot126-audio-r3-d99720b`, exactly `e5f1b3fb6..08fb2cb86`, through full tip `08fb2cb86edb0e8d4eb3d51da3a660171e0e86af`: implementation fix `2242bacff`, PR-body update `f150c29d6`, and store inventory/tree guard/TRY_GRANT fixture update `08fb2cb86`. Read the tip's PR body “Re-check fixes” as the seat's account, checked against source. All implementation file:line references below refer to that tip.

Fetched origin and read `origin/main:Plans/DISPATCH-2026-12-05-relay-557-audio-r2a.md` exactly as requested. That older dispatch names R2A destinations; relay 762's explicit queue line supplies this review's branch `codex/ot126-r3-recheck2-janus` and RETURN filename. RETURN branch starts at fetched `origin/main` (`8ee15d4b2`); implementation inspected/tested in a detached worktree. RAG health at `127.0.0.1:8404` refused connection; used direct reads. Docs-only RETURN; no close-gate run or disk reclaim.

## 1. Compositor copy and in-batch console leg — CLOSED

`kernel/src/drivers/fb/mod.rs:706` clips the row to framebuffer bounds, takes `mic_keep(self.s)` at line 715 and tests **destination** `(dst_x + i, dst_y)` at line 725 before the store at line 734. `in_mic_keep` at line 289 uses the half-open strip rectangle. This handles spans entering, leaving, entirely inside, or entirely outside the strip, with correct source indexing for the pixels after the skipped region. It does not write protected pixels and then repair them. The framebuffer lock serializes this writer with the draw/readback that acknowledges START.

The console cell now includes `atrium-compositor-g1` (`kernel/Cargo.toml:1140`). Its new leg STARTs capture, copies black rows 0..40 and calls `t.mic_strip_shows_on()` **inside the same `with_present` closure** (`kernel/src/test_harness.rs:52065`, `52068`, `52074`). That accessor reads the actual strip through `mic_strip_reads` (`fb/mod.rs:702`, `457`). `with_present` holds FB across the closure (`fb/mod.rs:671`, `673`); its overlay is only afterward at line 681. Thus the read cannot be satisfied by the after-batch repair. If clipping is removed, the black rows erase the red/white strip before this read, selecting `present_copy_covered_the_strip` (`test_harness.rs:52079`).

Independent host check: compiled the extracted, unmodified tip `copy_row_px`, `mic_keep` and `in_mic_keep` against a backing framebuffer, with `audio-capture` enabled. All **3,360 row/span cases** passed (1024x80, all rows, seven destination starts including strip boundaries/interior and screen edge, six lengths including zero and oversized). Every copied row was compared with the expected destination image, including retained protected pixels. Removing the clip made this same executable fail on row 4, x=964. I did not independently run the QEMU cell; its failure conclusion above follows from its source and this exercised copy behavior.

## 2. Watchdog strip protection and host guard — OPEN, P1

The new skip works if the indicator was already on when `paint` sampled it. However, `kernel/src/watchdog.rs:514` snapshots ON just once into `keep`, without FB serialization. Every subsequent pixel uses that snapshot (`watchdog.rs:543`); the raw store remains at line 550. `indicator::show` publishes ON and then draws/reads back under FB (`kernel/src/drivers/audio/indicator.rs:103`, `108`), which cannot exclude the watchdog's independent AP writer.

Concrete sequence, within the admitted geometry:

1. Enable `freeze-watchdog` with a capture test/bring-up image, >=2 CPUs, and a 32-bpp 1024x80 framebuffer. `indicator_logic::strip` admits this (`kernel/src/drivers/audio/indicator_logic.rs:28`), reserving x=964..1019, y=4..23. The four-line watchdog paints y=12..75 (`watchdog.rs:473`, `505`, `509`) and clears blank columns too (`522`).
2. On the drawing AP, enter `paint` while ON is false. At line 514 obtain `keep=None`; pause this AP immediately after the snapshot.
3. On the BSP, START capture. `show()` draws and reads back the complete strip; let control set RUN (`kernel/src/drivers/audio/hda/capture.rs:626`, `706`–`708`) and finish its sync.
4. Resume the AP. Its cached `None` bypasses the skip and writes yellow/black over x=964..1019, y=12..23 while capture is live. A subsequent sync may repair this, but the no-overwrite invariant has already failed.

Independent host reproduction compiled the actual extracted `paint`, actual font and strip/pixel logic against allocated framebuffer memory. A deterministic scheduling seam immediately after the snapshot performed ON publication and strip drawing before resuming the original loops. The already-on case preserved every strip pixel; the off-snapshot/START/resume case damaged the strip. This is an interleaving reproduction, not a newly observed hardware/QEMU run.

The emulator-size limitation explains absence of a QEMU overlap leg; it does not close the admitted small-screen case. **The host guard is insufficient.** At `tools/audio-hda-logic-tests/src/capture_tests.rs:642` it accepts the presence of `indicator::is_on()` anywhere in this function, without proving that the store is skipped or synchronized. Independently replaced the watchdog skip's `continue` with `core::hint::spin_loop()` (preserving the load and condition): the guard still passed. It also passes the actual START race unchanged.

Required: make the watchdog's reservation safe across START, for example by always reserving this rectangle in capture-enabled builds, or by a synchronization/admission rule that excludes the interleaving. Add an exercised overlap/transition host test and demonstrate that removing the actual skip fails it. Merely reloading ON immediately before each store still leaves a check-to-store race.

## 3. Complete framebuffer-store inventory and future raw stores — OPEN

The single inventory is present at `kernel/src/drivers/fb/mod.rs:215` (entries at 226–237). Direct address-use/store review found the listed live writers in FB and the watchdog, plus boot-only initialization/refusal and the indicator's own drawing. I found no additional current unlisted live writer. **The remaining current offending path is `watchdog::paint` across START**, as item 2 describes. Therefore “no kernel path stores over a live strip” is still false.

The tip's guard now walks all Rust files below `kernel/src` (`capture_tests.rs:549`) and rejects extra files containing four literal address markers (`542`, `570`). Within the two writer files it matches store-like strings (`581`) and checks their containing function against the list (`612`). This is useful inventory maintenance, but **does not reliably catch a new raw store added later**: it classifies functions rather than individual store sites, and checks token presence rather than control flow.

Concrete independently checked regression: add the following unconditional store at the start of the already listed `copy_row_px`, leaving its existing clip intact:

```rust
unsafe {
    core::ptr::write_volatile(
        self.s.base.as_ptr().add(4 * (self.s.pitch_bytes / 4) + self.s.width - 60),
        0,
    );
}
```

On a supported 32-bpp 1024-wide framebuffer, START capture then present any row: this new store clears strip pixel (964,4) before the existing clipped loop. The tip's guard **passes** because `copy_row_px` was already listed and still contains `in_mic_keep`. As a positive control, adding a separate unlisted function with a raw `write_volatile` made the guard fail with `unlisted framebuffer store`. These temporary source mutations were restored. The tree-wide marker scan is also a spelling heuristic, not address/data-flow tracking; its `main.rs` check at line 574 only checks a cast prefix, not exclusive logging use.

Required: qualify the inventory guard's claim and provide a discriminator for raw writes added inside existing writers as well as the watchdog transition. The guard currently cannot establish the blanket future-store guarantee asserted by the PR body.

## 4. Other range changes and previous closures — CLOSED for regression review

`SYS_TRY_GRANT` adds the same capture-authority kind rejection with `fail_recv_grant`/EPERM (`kernel/src/arch/x86_64/syscall.rs:7053`); `complete_grant` checks kind under CAP_GRAPH after source lookup and before recipient installation (`kernel/src/sched/process.rs:4381`). Both are gated by `audio-capture`. They add no transferable right or authority installation. The existing missing-GRANT check precedes the TRY_GRANT kind check, so the current runtime cap cannot distinguish which check refused it; the PR body correctly states this limit. The privacy fixture now requests `ipc-try-send` (`kernel/Cargo.toml:1125`) and calls `sys_try_grant` for both root and stream (`userland/neo-init/src/main.rs:11960`); it checks EPERM and continued usability, not just an undispatched ENOSYS. Host source guards pin both new kind refusals (`capture_tests.rs:515`, `520`).

A refused START now stops the software queue and scrubs staging before `hide_if_quiet` (`capture.rs:668`–`670`); failed programming also scrubs (`678`). The running-stream early return remains before this discard (`650`), and neither change bypasses the hardware quiet proof. The new XRUN/refused-ack leg first requires nonzero staging, then checks reads and backing-storage erasure (`test_harness.rs:52095`, `52104`, `52111`). This addresses the staged-data issue without weakening F1 or F2.

Previous closures remain: the only hide call is still quiet-gated (`capture.rs:97`); stop, controller failure, detached-slot cleanup and Drop still scrub (`273`, `320`, `354`, `60`). F4's limited START-canary claim and ordering remain. Scrub implementation and playback-race fix are unchanged in this range; `abi_logic.rs:568` corrects the scrub comment to match the implementation already checked in relay 741. Feature-off clipping/indicator and new authority checks remain cfg-gated; only the named test features acquire compositor/TRY_GRANT dependencies. No newly enabled default audio path was found. This retains prior closures and their original validation limits; it is not a fresh full-rung approval or repeat assembly/image-equality validation.

## Validation boundary

Independently ran the tip's optimized host suite: **113/113 pass** (`cargo test --manifest-path tools/audio-hda-logic-tests/Cargo.toml --release`). Ran the extracted-copy span/clip-removal checks, watchdog transition reproduction, and three inventory-guard mutations above; restored sources and confirmed the guard passes on the clean tip. The implementation worktree is clean. No QEMU, physical microphone, full kernel build or close gate rerun. Seat O's disclosed capture-overrun frequency remains outside this narrow re-check.

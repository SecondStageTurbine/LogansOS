<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 741 — Janus narrow re-check of OT-126 audio R3

**Verdict: changes required. F1 CLOSED; F2 CLOSED; F3 OPEN; F4 CLOSED; item 5 CLOSED (scrub extent/code generation and playback race); item 6 CLOSED (feature-off source behavior).** F3 still permits pixels of a live microphone indicator to be overwritten. This is not approval of the full capture rung.

Reviewed Seat O's `claude/ot126-audio-r3-d99720b`, exactly `4d334c8cf..e5f1b3fb6`, including `7bf1096281c269e2a455441652d2a949d48a850d`, against relay 712's `Plans/RETURN-2026-12-07-audio-r3-janus.md` and the reviewed branch's `Plans/PR-BODY-2026-12-06-ot126-r3.md` “Review fixes.” All implementation file:line references below are at **e5f1b3fb6**.

Fetched origin and read `origin/main:Plans/DISPATCH-2026-12-05-relay-557-audio-r2a.md` as requested. That dispatch names the older R2A branch/RETURN; relay 741's explicit queue line replaces those destinations with `codex/ot126-r3-recheck-janus` and this file. Checked out that RETURN branch from fetched `origin/main` (`e84710787`). Implementation inspection and temporary tests used a detached worktree at the exact review tip. RAG health at `127.0.0.1:8404` refused the connection; used direct repository reads. Docs-only return; no implementation changes, close-gate run or disk reclaim.

## 1. F1 — CLOSED: hardware quiet proof gates the only indicator-off call

`kernel/src/drivers/audio/hda/capture.rs:97` is the sole caller of `indicator::hide()` (line 99). It requires `MIC_QUIET`, independent of the queue's Failed/Running state. The only false-to-true stores are through `mark_quiet` at `capture.rs:91`, called after `zero_ring` in `hw_stop` (`capture.rs:275`), `hw_stop_keep_staging` (`capture.rs:476`), and `controller_stopped` (`capture.rs:322`). The first two require a successful capture stop; the third requires all engines stopped. `kernel/src/drivers/audio/hda_logic.rs:1157` clears RUN and polls its readback; `kernel/src/drivers/audio/hda.rs:708` aggregates the engine-stop results. `capture.rs:700` clears the quiet proof immediately before the RUN write.

The only `ON.store(false, ...)` is the implementation of hide (`kernel/src/drivers/audio/indicator.rs:137`). Neither sync nor show clears it. The failed-START tail now uses the same hardware-proof gate under CTRL (`capture.rs:639`); it cannot extinguish the warning just because quarantine failed the software queue.

The stopfail cell (`kernel/src/test_harness.rs:52100`) starts with nonzero staging, injects capture-stop failure and a controller-wide stuck engine, requires quarantined state, hardware RUN, false quiet proof, indicator on and intact strip, and zero staging. It then attempts START again and checks the warning remains. At `test_harness.rs:52134` it also requires the ordering checker to call the unresolved run unfinished. A first stop failure followed by a successful quarantine retry may correctly turn the indicator off: the retry supplies the missing readback-and-zero proof. Persistent stop failure keeps it on. This closes the relay-712 software-state counterexample; physical strip protection remains separately open under F3.

## 2. F2 — CLOSED: explicit stop/teardown scrubs independently of DMA-stop success

`capture.rs:272` scrubs private staging before branching on the stop result. Controller-wide stop scrubs an attached slot regardless of `engines_stopped` (`capture.rs:318`); `with_cap` scrubs the temporarily detached slot on controller failure (`capture.rs:350`). Teardown takes the slot at `capture.rs:370`; `Drop for CaptureSlot` at `capture.rs:54` unconditionally scrubs the boxed staging before its field is freed. Thus close, ancestor revoke, killed holder, and detached-slot destruction all reach erasure even when the first hardware stop fails. The intentionally readable staging after a successful XRUN/lost-lap stop (`capture.rs:467`) remains part of the capture API; explicit STOP or authority teardown discards it.

The two new cells do inspect storage, rather than relying on queue lengths:

- `test_harness.rs:51945` requires at least one injected `0x5a` period, nonzero backing storage and a still-running stream before either failure leg.
- `test_harness.rs:52149` injects one failed capture stop, drops the extra stream reference, and revokes the cap above the stream (`52157`) or terminates its holder (`52161`). It requires a new slot-drop count, zero dirty-drop count, quarantine (the injected failure was reached), zero DMA ring, quiet proof and indicator off after the successful retry (`52175`).
- `capture.rs:57` checks actual storage around the Drop scrub; `kernel/src/drivers/audio/abi_logic.rs:604` reads bytes volatile. The cells do not require nonzero data *at entry to Drop*, because the explicit stop scrub should already have erased it. Their initial nonzero-storage check supplies that precondition earlier. They exercise the combined stop/Drop protection, not an isolated test of the Drop fallback with the earlier scrub disabled.

The former “volatile writes, then compiler fence” sentence in the PR body (`Plans/PR-BODY-2026-12-06-ot126-r3.md:44`) is stale after commit 7bf109628; see item 5 for the replacement mechanism and its checked boundary.

## 3. F3 — OPEN, P1: two kernel framebuffer writers do not skip the strip

The ordinary pixel primitives are repaired: `kernel/src/drivers/fb/mod.rs:240` splits row fills around the protected rectangle; progress-console `FbState::fill` uses it at `fb/mod.rs:283`. Clear, plot, fill, scroll and blit protect destination pixels at `fb/mod.rs:465`, `485`, `509`, `540`, and `602`. Normal text reaches these primitives. Progress row clear and glyph drawing both use `FbState::fill` (`kernel/src/drivers/fb/progress.rs:232`, `283`). Panic takeover (`progress.rs:137`) does not clear the indicator; panic-console text uses those same fills, and the panic banner uses `fill_rect`/`draw_string` (`kernel/src/panic.rs:69`). Those panic and progress-console paths now preserve the strip.

**Writer A: `PresentTarget::copy_row_px`, `fb/mod.rs:676`, raw store at line 695.** It never consults `mic_keep`. `with_present` restores the strip only after its entire caller-supplied batch returns (`fb/mod.rs:650` then `658`). Holding the framebuffer lock does not stop display scanout from observing the intervening writes.

Concrete sequence:

1. Start capture with the kernel-copy compositor backend; show/readback succeeds and RUN is set.
2. Submit a frame whose top-right rectangle is black. Its present copies row y=4 across the microphone strip through `copy_row_px`; the store at line 695 replaces the live indicator pixels.
3. Remaining frame rows continue copying before `with_present` reaches line 658. During that interval the physical framebuffer holds client pixels in the strip while capture runs; scanout can sample them. A long or preempted batch extends the interval.
4. The final overlay repairs it, but cannot make the prior overwrite a skipped write or guarantee continuous visibility.

A temporary host harness compiled the **unmodified extracted `copy_row_px` method** against a 1024x800 backing framebuffer initialized with the real `indicator_logic::pixel` strip. Copying a black strip row changed its pixels before the outer redraw, as expected. The existing host guard explicitly exempts this writer (`tools/audio-hda-logic-tests/src/capture_tests.rs:530`) and only asserts overlay ordering (`575`), so passing that guard does not close this case. Clip the copy destination around the live strip, including partial row spans.

**Writer B: `watchdog::paint`, `kernel/src/watchdog.rs:494`, volatile store at line 535.** This writer bypasses FB and never reads the indicator state or clips its rectangle. It is outside the host guard's scanned `fb/mod.rs`. Its normal bottom-left placement does not overlap the top-right strip on the Lenovo-sized display, but there is no universal non-overlap guarantee: capture's size gate accepts width >=64 and height >=28 (`kernel/src/drivers/audio/indicator_logic.rs:31`).

Concrete supported-by-source geometry: enable `freeze-watchdog` with capture, use a 32-bpp 1024x80 framebuffer and >=2 CPUs, and start capture. The ordinary four-line watchdog variant (`watchdog.rs:473`) has block height 64, hence top=12 (`watchdog.rs:505`–509). It clears/draws up to the screen width, including x=964..1019 and y=12..23 inside MIC. The next drawing AP tick overwrites that part of the live strip with yellow/black without FB serialization. This is a synthetic admitted geometry, not a claim that Lenovo uses that mode. Reserve the strip here too, or enforce and test an admission restriction that proves this writer cannot overlap it.

The console cell only samples after its spam batch (`test_harness.rs:52041`, `52048`); it does not exercise compositor-copy or watchdog overwrites. The broad “every writer skips” and “no process can cover” claims remain unproven until these paths are handled. Boot-only `init`/`show_refusal` are not live-capture counterexamples.

## 4. F4 — CLOSED: narrowed provenance claim and discriminating host guards

The revised D1 (`Plans/PR-BODY-2026-12-06-ot126-r3.md:15`) explicitly limits the canary to the contents laid at START and says later laps cannot distinguish stalled input from silence after the CPU zeroes a reused slot. It reserves real sound content for Lenovo. That matches the one-time START fill (`capture.rs:677`) and copy-before-zero staging (`capture.rs:501`–506). It no longer claims per-reuse device freshness from silence.

Independently mutation-checked `the_canary_is_laid_before_run_and_read_before_the_zero` (`tools/audio-hda-logic-tests/src/capture_tests.rs:449`):

- Remove the START canary write: test exits 101, `canary fill` at line 457.
- Move the period zero ahead of `copy_nonoverlapping`: test exits 101, ordering assertion at line 467.

Both mutations were temporary and restored. The unmodified release suite passes afterward. These are source-order guards with the stated limited purpose, not a DMA-freshness oracle.

## 5. Commit 7bf109628 — CLOSED for scrub extent/code generation and end-of-play race

**Scrubs:** `abi_logic.rs:571` saves the old head before `pop_into` can reset it, then zeroes `first=min(n,N-start)` bytes at the old head and `n-first` at the front. Those are exactly the old loop's `(start+k)%N` positions, including wrap, empty reads and capacity zero. `scrub` clears all N storage bytes (`abi_logic.rs:593`), and `stage_period` clears all 1,920 stack bytes after staging (`capture.rs:521`). The DMA-ring zero was not removed by this commit.

The replacement is ordinary fill plus `black_box(&storage)`, not volatile writes. I independently compiled the actual ByteRing implementation with the pinned nightly at `-C opt-level=3 -C panic=abort`: a scrub-then-Box-deallocation wrapper retains a 7,680-byte zero `memset` **before** deallocation; the scrubbing read retains both zeroing spans before the black-box barrier. A wrapper for the stack-copy/fill/black-box sequence retains the 1,920-byte zeroing. A temporary optimized differential test exhaustively compared the new ring operation against the old volatile loop for all valid head/length/read-size combinations at capacities 0, 1, 8 and 32; outputs, ring contents and bookkeeping matched, and full scrub zeroed every byte. The release host test `a_scrubbing_read_leaves_no_sample_in_the_ring` also passes (`tools/audio-hda-logic-tests/src/abi_tests.rs:390`). No erased byte was lost in these checks.

This is checked code generation for this compiler, not a language-level promise that `black_box` is a portable secure-erasure primitive. The implementation comments and PR body should describe the actual mechanism consistently; the stale “volatile” wording at `abi_logic.rs:569` and the PR's F2 bullet should be corrected. I found no concrete store-elision counterexample in the reviewed build/toolchain.

**Playback race:** `userland/neo-init/src/main.rs:12298` reads completed frames before state. The new XRUN arm (`12309`) reads completed frames again before attempting START. If the last completion fell between the first two queries, the second count reaches the fixture total and exits to the existing STOP/close. If XRUN still has incomplete frames, it uses the same bounded restart path. XRUN is already stopped, so it cannot acquire a further completion between that second count and START without a new start. Negative second-query results do not satisfy the success comparison. The moved restart-limit check still permits the same number of starts; only exhausted-budget error selection changes from the old catch-all error to 19. PCM generation, submitted frames, completion requirement, STOP/close and playback routing/gain are unchanged. This closes the identified end-of-play false failure without accepting dropped frames or changing the played program.

## 6. Default kernel with features off — CLOSED by source review

`kernel/Cargo.toml:81` does not enable audio. The whole audio module remains gated by `audio-hda` (`kernel/src/drivers/mod.rs:16`); capture/indicator remain additionally gated (`kernel/src/drivers/audio/mod.rs:11`, `kernel/src/drivers/audio/hda.rs:144`). New spawn/grant/derive restrictions are under `audio-capture` (`kernel/src/arch/x86_64/syscall.rs:2209`, `9494`; `kernel/src/sched/process.rs:3870`). All changed framebuffer paths retain their prior non-capture bodies under `cfg(not(feature = "audio-capture"))`, with no default-build indicator state or framebuffer reservation. New cells are individually feature-gated. The play_once edit is inside `#[cfg(feature = "audio-bringup")]` (`userland/neo-init/src/main.rs:12186`). No changed dependency or default feature enables the new path.

This closes the requested behavior/source regression check for the review range. I did not independently rebuild and compare whole loaded kernel images; the pinned-build-ID byte-equality statement at PR-body line 80 remains Seat O's reported build evidence. The already disclosed R2A-to-R3 differences when `audio-hda` alone is enabled are distinct from the no-audio default.

## Validation boundary

Independently ran `cargo test --manifest-path tools/audio-hda-logic-tests/Cargo.toml` and the same command with `--release`: **113/113 pass in each**. Ran the two failing canary mutations, the extracted compositor-copy counterexample, the optimized scrub differential test and the assembly checks described above. Temporary mutations were restored; the implementation worktree is clean. No QEMU cells, hardware microphone run or whole-image equality build were rerun; descriptions of those cells above are source audits, not newly observed QEMU passes. Seat O's unexplained 2/30 capture-overrun report remains disclosed in the PR body and is not resolved by this narrow re-check.

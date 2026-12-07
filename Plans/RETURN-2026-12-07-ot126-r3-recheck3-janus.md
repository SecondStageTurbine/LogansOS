<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 781 — Janus third narrow re-check of OT-126 audio R3

**Items 2, 3, 4 and 5 CLOSED. The code review of R3 is cleared.** Relay 762's two open items are resolved; previously closed items stay closed. This clears the requested code review, with the execution limits below; it does not certify a physical microphone run.

Reviewed `claude/ot126-audio-r3-d99720b`, exactly `08fb2cb86..50d045696` (one commit, no rebase), full tip `50d045696fa1762163761cf0b848ad65f2995053`. Read `Plans/PR-BODY-2026-12-06-ot126-r3.md:76` “Second re-check fixes” as the seat's account and checked it against the code. All implementation file:line references below are at that tip.

Ran the requested fetch and read `origin/main:Plans/DISPATCH-2026-12-05-relay-557-audio-r2a.md`. That older dispatch gives R2A destinations; relay 781's explicit queue line supplies this RETURN filename and branch `codex/ot126-r3-recheck3-janus`. Checked out that branch from fetched `origin/main` (`7437271d4`); inspected and tested implementation in a detached worktree. RAG health at `127.0.0.1:8404` refused connection; used direct reads. Docs-only RETURN, no close-gate run or disk reclaim.

## 2. Watchdog — CLOSED

The capture-build adapter at `kernel/src/watchdog.rs:556` passes `watchdog_paint_logic::keep(width, height)` at line 574. That function returns the geometric strip unconditionally (`kernel/src/watchdog_paint_logic.rs:67`), independent of ON. The pure raster excludes every coordinate inside it before invoking the store callback (`watchdog_paint_logic.rs:55`); the adapter's sole volatile store is inside that callback (`watchdog.rs:580`). No sampled flag can become stale across START. The capture-off raster is separate under `cfg(not(feature = "audio-capture"))` (`watchdog.rs:496`).

Independently ran the actual host test `the_watchdog_never_writes_the_strip_even_if_capture_starts_mid_paint` (`tools/audio-hda-logic-tests/src/capture_tests.rs:586`). On 1024x80, four watchdog lines reach y=12..75 and the strip occupies x=964..1019, y=4..23. It begins with no strip drawn, draws/reads back the strip at the 1,000th callback before that callback's framebuffer write, and resumes the paint. The strip remains intact with `wd::keep`; the same sequence overwrites it with `None` (`capture_tests.rs:627`–629). The test exercises the production raster, not a duplicate loop.

Repeated the skip-to-no-op mutation on the new raster: replaced the `!lamp::in_keep` condition with an ignored evaluation, allowing the store. The transition test now **fails**, exit 101, `the watchdog covered a live strip` at line 627. Independently replacing `keep`'s result with `None` fails the same way. This closes the previous off-snapshot/START/resume counterexample.

## 3. Primitive construction, inventory and mutations — CLOSED

The inventory identifies boot, indicator, watchdog and ordinary writers (`kernel/src/drivers/fb/mod.rs:237`–250). Ordinary capture-build writers now have no raw stores: fills use `fill_row_keep`; plot, blit and compositor copy use `store_px`; scroll uses `copy_span`. Each primitive decides protection itself: `fill_row_keep` calls `split_span(mic_keep(s), ...)` (`fb/mod.rs:278`), `store_px` checks `in_keep(mic_keep(s), ...)` before its store (`298`–304), and `copy_span` splits the destination row (`317`–324). Copy source indices remain aligned with the retained destination spans. The boot-only refusal/initialization, indicator's own drawing and fixed-reservation watchdog are the inventory's explicit exceptions to these three ordinary-writer primitives.

The framebuffer writers still serialize with the indicator's draw/readback under FB (`fb/mod.rs:519`, `540`, `588`, `710`; `kernel/src/drivers/audio/indicator.rs:108`). Thus their ON decision does not introduce the watchdog's old independent-writer race: a START drawing waits for an existing batch before acknowledging visibility and enabling RUN. `in_keep` uses half-open rectangle membership (`kernel/src/drivers/audio/indicator_logic.rs:183`); `split_span` returns only the two outside subranges (`194`–211). The exhaustive small-screen test is at `capture_tests.rs:559`.

Independently compiled the actual extracted, unmodified `mic_keep`, `fill_row_keep`, `store_px` and `copy_span` against allocated framebuffer memory. **171,520 cases passed**, covering indicator on/off, all pixels on 1024x80, boundary/interior/oversized fill spans, scroll source/destination rows, padding in the pitch, and preservation of unrelated pixels. Expected protection used an independent explicit rectangle oracle, rather than `in_keep` itself.

The guard now checks each recognized store site after removing capture-off code (`capture_tests.rs:692`–725), requires a primitive call in each `keep` writer (`735`–739), and requires the strip decision in each primitive (`731`–733). The tree scan still rejects a new framebuffer-address file (`651`–679). Independently exercised these mutations, restoring each afterward:

| Mutation | Observed result |
| --- | --- |
| Prior relay's unconditional `write_volatile` at the start of listed `copy_row_px`, targeting strip pixel (964,4), while retaining its normal clipped copy | Guard FAIL, exit 101: `a raw store in keep writer pub fn copy_row_px(`, line 722. Previously this passed. |
| Raw `write_volatile` in a new unlisted function in fb/mod.rs | Guard FAIL, exit 101: `unlisted framebuffer store`, line 723. |
| New Rust file using `framebuffer.address()` for a raw write | Guard FAIL, exit 101: unexpected address-touching file, line 679. |
| Replace copy_row_px's sole `store_px` call with a no-op | Guard FAIL, exit 101: writer does not store through a primitive, line 735. |
| Remove store_px's own strip decision by passing `None` instead of `mic_keep(s)` | Guard FAIL, exit 101: primitive does not decide the strip, line 731. |
| Replace store_px's protected-pixel `return` with `core::hint::spin_loop()`, preserving the condition | Guard and entire host suite PASS, 115/115. The independent extracted-primitive harness FAILS, exit 101, on (964,4). |

The last result is the explicitly disclosed boundary, not a claim that the guard proves control flow. `Plans/PR-BODY-2026-12-06-ot126-r3.md:84`–89 now qualifies it as a text scan and says it cannot catch a primitive whose own check is broken. Pure arithmetic tests cover the shared arithmetic, **not a no-op inserted into a primitive around correct arithmetic**. The unchanged console cell covers the latter `store_px` mutation by STARTing capture, copying black rows through the compositor, then reading the strip **inside the same batch**, before its overlay (`kernel/src/test_harness.rs:52065`–52079). With the no-op, (964,4) becomes black and that cell selects `present_copy_covered_the_strip`. This QEMU outcome is a source conclusion supported by the host reproduction; I did not execute QEMU here. The guard remains spelling-based, rather than arbitrary pointer/data-flow analysis. Its narrowed claim and the exercised construction resolve the earlier blanket future-store claim.

## 4. Kill-switch repair — CLOSED by source review

`kernel/src/drivers/fb/mod.rs:714`–716 restores the original capture-off tail expression `f(guard.as_ref().map(|s| PresentTarget { s }))`. Only the capture branch stores the result, redraws the indicator, then returns it (`718`–730). Compared with the previous stage's `84da0ea74` framebuffer source; R2A tip `eba97888e` has no framebuffer/watchdog delta from that stage. The prior unconditional result-binding reshaping is gone from the capture-off path.

All new primitive uses retain their original raw-write bodies under the opposite cfg (`fb/mod.rs:544`–553, `595`–602, `664`–670, `683`–692, `765`–782); new pure watchdog compilation is gated by both capture and freeze-watchdog (`kernel/src/main.rs:139`). The capture-off framebuffer behavior/code path is unchanged by these repairs. The seat now reports both default and compositor/console/watchdog no-audio kernel byte equality (`PR-BODY-2026-12-06-ot126-r3.md:90`), correcting the earlier default-only comparison. I independently checked the source restoration; I did not rerun whole-kernel builds or byte comparisons.

## 5. Previous closures — CLOSED, retained

Relay 762 item 1 remains closed: compositor copy now goes through the checked pixel primitive (`fb/mod.rs:776`), and its mid-batch strip read remains before the overlay (`test_harness.rs:52074`; `fb/mod.rs:726`). The independently exercised primitive preserves the protected destination pixels, including partial rows.

No delta in the prior closure-bearing files: `kernel/src/drivers/audio/hda/capture.rs:97` retains the quiet-proof gate on hide and its failure/teardown scrubs; `kernel/src/drivers/audio/indicator.rs:137` retains the sole indicator-off operation; `kernel/src/drivers/audio/abi_logic.rs:571` retains the checked scrubbing implementation; `userland/neo-init/src/main.rs:12309` retains the completion re-read before XRUN restart. Capture authority restrictions (`kernel/src/arch/x86_64/syscall.rs:7053`, `kernel/src/sched/process.rs:4381`) and existing cells are unchanged. F1, F2, F4's limited START-canary claim, scrub/code-generation, playback race and authority/TRY_GRANT closures retain their prior validation limits. The feature-off source closure is strengthened by item 4's repair. No previously closed item is reopened in this range.

## Validation boundary

Clean optimized host suite: **115/115 pass**, both before mutations and after restoration (`cargo test --manifest-path tools/audio-hda-logic-tests/Cargo.toml --release`). Ran the production-raster transition tests, mutation checks and independent primitive harness above. Implementation worktree restored clean; `git diff --check 08fb2cb86 50d045696` passes. No QEMU, physical microphone, whole-image comparison or close-gate rerun. The seat's previously disclosed capture-overrun frequency remains outside this narrow re-check.

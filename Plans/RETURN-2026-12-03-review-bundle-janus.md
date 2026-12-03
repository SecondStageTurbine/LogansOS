<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 421 review bundle — Janus (2026-12-03)

Dispatch: `Plans/DISPATCH-2026-12-03-review-bundle-janus.md`, read from
`origin/main` at `c2223ebce`. Return branch: `codex/review-bundle-2026-12-03-janus`.

**#113 narrow re-check: PASS, all seven items. #124: FAIL, items 1, 2 and 4;
item 3 passes.** #124 can select quick for a core scheduler path when the diff
also contains a non-UTF-8 vendored file. Its passing host suite does not cover
quoted paths.

All source line numbers below refer to the specified review head, not this
RETURN branch. PR bodies were independently read through GitHub's API and their
head SHAs matched the dispatch.

## Part 1 — #113 at `3405fcaff7808c8102ef055fa0b028c5a0241879`

1. **PASS — CP-58 and the real seam discriminator.**
   `userland/neo-crt/src/seqcond.rs:51` preserves the native wait's
   `timed_out()` result; `:115` carries it through the wait and `:121` selects
   `SignalledAfterTimeout` when the sequence changed after a native timeout.
   `userland/neo-crt/src/thread_record.rs:112` increments exactly the selected
   category. `userland/neo-crt/src/pthread.rs:609` records that result and
   `:614` returns success for the late-signal category, so the notification
   still reaches the caller. The real `SeqCond<Condvar>` to real `ThreadRecord`
   test at `tools/neo-crt-logic-tests/src/lib.rs:287` asserts success and
   `(wakes, timeouts, late) == (0, 0, 1)`. It passed. Restoring the pre-fix wait
   body, with only mechanical return-type/adapter compatibility changes, made
   this same test fail: actual `Woken`, expected `SignalledAfterTimeout`.

2. **PASS — explicit race policy and exclusive accounting.**
   The policy is stated at `userland/neo-crt/src/seqcond.rs:87` and
   `userland/neo-crt/src/thread_record.rs:20`. Classification after a changed
   sequence uses the last native wait result, without a post-wake clock test.
   A timely notification followed by delayed mutex reacquisition therefore
   remains `Woken`; the test at `tools/neo-crt-logic-tests/src/lib.rs:310`
   exercises exactly that schedule. No signal gives `TimedOut` (`:327`).
   Spurious returns with an unchanged sequence stay inside the loop
   (`seqcond.rs:104`). For each successfully returned wait belonging to a
   pthread-created thread, `thread_record.rs:112` takes one match arm and
   increments one counter. Non-owned waits are deliberately excluded at
   `:109`; release errors return before recording (`pthread.rs:605`).

3. **PASS — idle wait documented as untimed.**
   `docs/THINK-2026-11-12-ot61-c3c2-helper-threads.md:111` explicitly corrects
   the earlier claim. The actual call is
   `third_party/ot61-mozjs/vendor/mozjs-138c9470/mozjs-sys/mozjs/js/src/vm/InternalThreadPool.cpp:316`,
   `wakeup.wait(lock)`, reaching `pthread_cond_wait` at
   `third_party/ot61-mozjs/vendor/mozjs-138c9470/mozjs-sys/mozjs/mozglue/misc/ConditionVariable_posix.cpp:92`.

4. **PASS — CP-85 evidence assigned to C3c-2b, pending.**
   `docs/THINK-2026-11-12-ot61-c3c2-helper-threads.md:108` says the normal
   smoke joins its helpers before exit, explicitly gives the removed-group-exit
   counterexample, and credits the pending live-helper OOM/crash evidence to
   C3c-2b/#116. The [PR body](https://github.com/SecondStageTurbine/LogansOS/pull/113),
   “After the cross-family review,” item 3, says the same. This re-check does
   not close C3c-2b or credit its unrun scenarios to #113.

5. **PASS — added bank rows and bounded `settled()` claim.**
   `docs/THINK-2026-11-12-ot61-c3c2-helper-threads.md:115` through `:119`
   contain CP-3x, CP-13, CP-83, CP-90 and CP-112. The rows correctly distinguish
   the quiet-period heuristic, independent counter loads, existing TLS and
   quota guards, and creation/ownership publication. The source comment at
   `userland/mozjs-smoke/src/smoke.rs:188` also calls `settled()` a heuristic,
   not a scheduling barrier. `thread_record.rs:119` makes independent loads;
   the post-join observation is the bounded safe use. `pthread.rs:175`
   counts creation before `:184` releases the child, and `:165` sets ownership
   before its C entry point. CP-83/90 remain inherited substrate guards;
   these rows do not supply new dedicated TLS/quota tests.

6. **PASS — PR-body check-20 disclosure corrected.**
   The body's check-20 row now states `created >= 2` and
   `1 <= helpers <= created`, matching the enforced predicate at
   `userland/mozjs-smoke/src/smoke.rs:293`. Its explicit **Weakened:** paragraph
   names the former equality, explains pool size versus the GC's clamped share,
   and gives `created=2, helpers=1` as the justified newly accepted input.
   The rationale also remains in
   `docs/THINK-2026-11-12-ot61-c3c2-helper-threads.md:58`.

7. **PASS — no other weakening in the fix.**
   `git range-diff f14abc97~4..f14abc97 bde74478..3405fcaf` maps all four old
   implementation commits identically to `16e16754`, `3077e193`, `e803a350`,
   `392890b6`; only `d4f48b01` and `3405fcaf` follow them. The full six-file
   `392890b6..3405fcaf` diff changes the classification, associated host
   assertions, documentation and check-21 diagnostics. Check 21's actual
   predicate at `userland/mozjs-smoke/src/smoke.rs:407` remains unchanged;
   checks 20/22/24/25/26/27, required-line lists, budgets, timeouts, and guards
   are unchanged. `tools/neo-crt-logic-tests/src/lib.rs:229` strengthens the
   broadcast assertion to the explicit `Woken` category rather than dropping
   an assertion.

Verification: checked out the exact head and ran
`cargo test -p neo-crt-logic-tests --target x86_64-unknown-linux-gnu`:
**12 passed, 0 failed, 0 ignored**. The old-wait control above failed as
expected. That control used the old wait body from `392890b6`, mapped its bool
returns onto the new enum and discarded the adapter's timeout tuple member;
it did not replace the race test with a model.

The independently queried [full-tier run 47023556223](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47023556223)
names the exact reviewed SHA. At the API read it was **in progress**, with the
host job successful and all four QEMU shards still running. This is a source
re-check and host-test PASS, not a claim of a completed green target gate.

## Part 2 — #124 at `9923e47a8bf0934b31f1666c3bf2efc3f95c5724`

1. **FAIL — byte read passes; exact returned paths fail.**
   `tools/xtask/src/main.rs:13317` captures bytes and `:13353` decodes lossily,
   as requested. But the unchanged parser does not decode Git's C-quoted
   paths (`:13126`, `:13141`, `:13146`) or remove the tab terminating a spaced
   `+++` path. Real two-commit Git fixtures produced:

   | Actual path/input | Returned `FileDiff.path` | Result |
   |---|---|---|
   | `kernel/src/sched/name space.rs` | `kernel/src/sched/name space.rs` followed by a literal tab | Not exact; still full-alone by directory prefix |
   | UTF-8 `kernel/src/sched/café.rs`, `core.quotePath=true` | Literal `"b/kernel/src/sched/caf\303\251.rs"`, including quotes/backslashes | Not exact; **Quick** |
   | Path bytes `kernel/src/sched/caf\xe9.rs`, `core.quotePath=true` | Literal `"b/kernel/src/sched/caf\351.rs"` | Not exact; **Quick** |
   | Same non-UTF-8 path bytes, `core.quotePath=false` | `kernel/src/sched/caf` + U+FFFD + `.rs` | Path bytes replaced; not exact |

   Each fixture's added content contained `b"// caf\xe9\n"`, so strict
   decoding rejected the diff before this change. The quoted-path parser
   defect predates #124; accepting these previously rejected diffs makes it
   relevant to this change's safety claim.

2. **FAIL — the no-skipped-scenarios guarantee does not hold.**
   Concrete two-file input, using ordinary default path quoting:

   ```text
   kernel/src/sched/café.rs       UTF-8 path; content: pub fn scheduling_change() {}\n
   third_party/x/latin1.txt       ASCII path; bytes: b"caf\xe9\n"
   ```

   Git quotes the core path; `parse_unified_diff` retains the leading
   `"b/` and the octal escapes. `classify_gate_tier` at
   `tools/xtask/src/main.rs:13300` cannot match the core directory, and its
   unknown-kernel fallback at `:13303` also fails because the string starts
   with a quote. **Observed `GateTier::Quick`; required FullAlone** under the
   scheduler rule at `:12977`. Before #124, the Latin-1 hunk caused a decode
   error and `cmd_gate_plan` selected full-alone (`:13388`). After #124 it
   takes the successful-parse branch at `:13377`, permitting the quick suite
   in place of the mandatory full suite. No added scenario name in this input
   compensates for the wrong tier.

   Independently, the narrower assertion that lossiness can never touch a
   header/path is false: `git_diff_files_in` at `:13344` does not override
   `core.quotePath`. With that setting false, the last item-1 fixture has a raw
   invalid byte in both `diff --git` and `+++`; `diff_text` changes both.
   Default quoting preserves those header bytes, but does not fix the parser.

3. **PASS — both new tests reject a strict-decode control.**
   `tools/xtask/src/main.rs:28337` tests the invalid hunk and `:28370` tests
   a real non-UTF-8 Git diff. Both passed on the reviewed head. Temporarily
   replacing the shared `diff_text` body with
   `String::from_utf8(bytes.to_vec()).expect("strict decode control")` made
   both fail on invalid UTF-8: **0 passed, 2 failed**, exit 101. Restored the
   original source byte-for-byte afterward. This establishes their decode
   discriminator; their path assertions cover only ordinary ASCII names.

4. **FAIL — effective full-gate protection is weakened, undisclosed.**
   The entire one-file diff changes no existing test assertion, scenario
   budget, timeout, or explicit classification guard; Git command errors
   still reach the full-alone fallback at `tools/xtask/src/main.rs:13388`.
   Nevertheless, item 2's concrete mixed diff used to take that fallback and
   now becomes Quick because lossy success at `:13345` feeds unsupported
   paths to the parser. The [PR body's](https://github.com/SecondStageTurbine/LogansOS/pull/124)
   “Weakened: nothing” claim misses this behavioral reduction in gate coverage.
   This is the same finding as items 1/2, not three independent defects.

Verification: checked out the exact head and ran
`cargo test -p xtask --target x86_64-unknown-linux-gnu`:
**215 passed, 0 failed, 1 ignored** (the ignored test is pre-existing).
Ran the strict-decode negative control above. For the additional path cases,
compiled the unchanged parser, classifier and Git-reading functions extracted
from this head into a host probe and called `git_diff_files_in` on real temporary
repositories. Both quoted core-path cases and the mixed two-file case returned
Quick; the space case retained a trailing tab; disabling path quoting allowed
lossy replacement inside the path itself.

Required follow-up: parse path metadata without loss (for example, a separate
NUL-delimited Git path stream, or proper C-quote/header parsing), restrict lossy
decoding to file content, and take full-alone for unsupported path encodings.
Add a real-Git regression requiring full-alone for the mixed input above,
alongside the space/non-ASCII path assertions. Re-check #124 after that fix.

## Handoff

RAG health at `127.0.0.1:8404` was connection-refused; used direct pinned-source
reads. Only this RETURN is committed; temporary controls were restored, and no
implementation or PR body was changed. The pre-existing untracked Windows-named
npm cache was left untouched and excluded from the commit. No new QEMU run was
requested for this review-only return.

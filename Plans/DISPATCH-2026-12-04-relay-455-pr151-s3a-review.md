<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 455: Janus, #151 (OT-61 S3a), the review of the rendering loop (2026-12-04)

**MODEL** GPT-6-Luna, **EFFORT** high.
Why: it is contained code in one subsystem, with no SMP-core, scheduler or syscall change. The kernel change is
only the scenario's harness block.

You are Seat D's standing reviewer. Read the code at the stated head, from the repo. Answer each item pass or fail
with the enforcing `file:line`, and give a concrete input for any fail.

- **Head:** `a5a65a18` on `claude/ot61-s3-render-loop`, rebased on `main` `ccf64639`. Its full tier is run
  47315152703 (the PM checks it; a pre-rebase run, 47294577848, was green on all 4 shards).
- **Design:** `docs/THINK-2026-12-04-ot61-s3-render-loop.md` on the branch, with the PM's rulings: D1 (b), and D2, the
  split. S3a is the timer, the post-load display list and the drawing. S3b, the click, is not in this PR.
- **Size:** 175 files, but 94 of them are one vendored crate copy (`third_party/ot61-browser/patched/webrender-0.70.1`).
  The first-party change is the probe (`userland/script-closure-probe/src/`: `render.rs`, `script_render.rs`,
  `host.rs`, `check7_logic.rs`), xtask, the harness block and the docs.

**Items:**
- [ ] **What S3a proves:** after the load, a `setTimeout` changes the page; the script thread's own rendering loop
  reflows it; the host draws each display list with WebRender on SWGL. F0 is drawn before the timer and F1 after.
  F1 is the first display list stamped strictly after the timer's `console.log` (S2's `displayed_after`), which is
  the check S2 deferred.
- [ ] **The pixel oracle:** every probe is an exact BGRA value at a fixed point 50 px inside an edge (F0: `#a` red;
  F1: blue). The expected values are literals, not computed by the code under test. A wrong colour, a blank frame,
  or a frame that never changes each fails a numbered check; give the input for each.
- [ ] **The CP-58 discriminator** (the PM's condition): check 8 requires F1 within 1 s of the timer's log, with no
  host message to the script thread in between. Confirm from the vendored source that only the 20 ms rendering
  timer (or a `TickAllAnimations` the host never sends) sets `needs_rendering_update`, so a stopped timer means no
  F1 and a failed check.
- [ ] **The vendored webrender 0.70.1:**
  - it is the upstream crate plus the same two-file frame-time patch L3 carries for 0.70.0
    (`third_party/ot61-browser/webrender-0.70.1-neoplutarch.patch`), with nothing else changed;
  - `verify-patches.sh` covers it;
  - `VENDORED.md` records the upstream version, the hash and the license. Check the license claim against the crate's
    own files.
- [ ] **The closure's five new crates** are ones already vendored for `ot61-swgl`: same versions, with no new
  download.
- [ ] **Shutdown and threads:** the render path adds no thread that outlives `Host::exit`, and the join order still
  ends the script thread before the font service. Give the CP table's rows (CP-14, 58, 85, 107, 111), and say
  whether each names a real check.
- [ ] **Harness and xtask:** a dedicated feature and scenario, `PROBE`/`PASS` selected per feature, all eleven check
  lines required, and no change to the default build or image A.
- [ ] **The S2 wording fixes** (your relay-447 item 4): the completion task's name, and "query reflows send no
  display list" narrowed. Say whether they now match the source.
- [ ] **Nothing weakened;** the prior-art and trap sections (T1-T9) are present, and their claims hold.

Also note, for the PM: the PR says `gen-vendored-table.py` already fails on `main` with a KeyError from S1's patched
crates. Confirm or refute that it's pre-existing.

**RETURN:** `Plans/RETURN-2026-12-04-pr151-s3a-review-janus.md` on `codex/pr151-s3a-review-janus`
(`git fetch origin && git checkout -B codex/pr151-s3a-review-janus origin/main`).

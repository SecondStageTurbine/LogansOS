<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Audit: old `claude/*` branches with commits not on main (2026-12-07)

Read-only. No branch was changed or deleted. By Seat D, for the PM.

## Method

- Fetched every `claude/*` branch, with full history (`git fetch --deepen`; the clone had been shallow, which
  inflated the first counts to about 300 per branch).
- Kept the branches whose last commit is before 2026-11-29, that have no open PR, and that have at least one
  `+` line in `git cherry origin/main origin/<b>`. That leaves **55** (the PM's count was 56). `origin/main` was
  `7f566354` (2026-12-07).
- For each branch:
  - its PRs (`pulls?state=all&head=…`), and whether each PR's head is the branch tip and its merge commit is on
    main;
  - each unique commit's subject, searched in main's log (a squash or batch merge keeps the subject);
  - for anything still unmatched, the change itself compared against main's files.
- `git cherry` counts a commit as unique when main has the same change under a different patch (squash merges,
  batch merges, rebases). So "+N" below is the cherry count, not an amount of lost work.

## Summary

| Verdict | Branches |
|---|---|
| LIVE | 2: `a2-lock-hold-belt` (one commit), `ot58-docs-followup` (docs only) |
| LANDED-OTHERWISE | 34 |
| SUPERSEDED | 13 |
| WIP/SCRATCH | 6 |

## LIVE

| Branch | Last commit | +N | What it is | What it would take to land |
|---|---|---|---|---|
| `claude/a2-lock-hold-belt` | 2026-11-13 | 7 | Six of the seven landed on 2026-12-03 under the same subjects (`cecb4704a`, `d7023b67d`, `32d7708ee`, `c3ae317e0`, `eaeca7c05`, `9d26b49b8`). The seventh did not: `781341a63` "neo-init: refuse lock-switch-test with product-integration". It is a 6-line `compile_error!` belt (Muse's note on #111) so the test-only SAK hold can never be built into a product image. Main has `lock-switch-test = ["lock-terminal-test"]` (`userland/neo-init/Cargo.toml:425`) and no such guard anywhere in neo-init. | Cherry-pick `781341a63` onto main (one hunk in `userland/neo-init/src/main.rs`); host checks plus a product build that must still compile. The guard adds no code to any build. Small PR; any seat. |
| `claude/ot58-docs-followup` | 2026-11-02 | 2 | Docs only, from relay 283 (Dexter's re-check of the OT-58 THINK): `4842701cb` updates CLAUDE.md's close-gate and merge-bar lines for the tiered gate and adds the THINK's relay-283 notes; `697c8e9d7` adds the rule "a PR that adds a file under `kernel/` classifies it in the same PR (CORE_PATHS / NON_CORE_PATHS)". Main's CLAUDE.md has neither that rule nor `gate_plan_classifies_every_kernel_file`, and main's THINK has no "Relay 283" paragraph. CLAUDE.md has since been rewritten, so most of `4842701cb`'s CLAUDE.md edits are overtaken; the classification rule and the THINK note are not. | PM decision: re-apply by hand on current CLAUDE.md (the classification rule, two or three lines) and the THINK's relay-283 paragraph. The branch won't cherry-pick cleanly onto today's CLAUDE.md. Docs only; no CI. |

## Every branch

Newest first. "PR #N merged, tip = head" means the PR's head is the branch tip and its merge commit is on main.

| Branch | Last | +N | What it is | Verdict and how checked |
|---|---|---|---|---|
| `a2-lock-hold-belt` | 11-13 | 7 | A2: terminal slot, Super+Tab at lock, Home intents, chip scenarios; the lock-switch-test product guard | **LIVE** (one commit; above) |
| `l1a3-terminal-next` | 11-12 | 5 | L1a.3 terminal window | LANDED-OTHERWISE: 4 subjects on main 11-12 (`c5eb5df12`, `6289a12c9`, `dcbdadbd2`, `6afbc4294`); the 5th, `4f161a22d`, is a `DESKTOP_SCENARIOS` count fix for that rebase, overtaken (main counts 63) |
| `ot61-c3c1-product-rehearse` | 11-10 | 2 | C3c-1 SpiderMonkey smoke, steps 3-4 | LANDED-OTHERWISE: both subjects on main 11-12 (`98ba0341b`, `b3a90b75f`) |
| `zenbook-timing-release` | 11-09 | 4 | #97's timing image plus a release workflow (published the test-only pre-release `zenbook-timing-2026-11-09`) | WIP/SCRATCH: a measurement tool, kept for re-runs; #97 closed unmerged as planned (PM, 11-10), result recorded on #90 and in the quantization THINK. The pre-release, its tag and this branch were to be deleted (the PM's delete got 403). |
| `ot61-c3c1-mozjs-try` | 11-09 | 4 | Two "try only" commits (#81's libc) on the C3c-1 steps | WIP/SCRATCH: the try commits are labelled try-only; the two real commits landed (`98ba0341b`, `b3a90b75f`) |
| `l1a3-terminal-tickdiag-control` | 11-09 | 4 | L1a.3 plus "DO NOT MERGE: #98's terminal scenario with the OT-tick-1 diagnostic (relay 381)" | WIP/SCRATCH: diagnostic run; the three L1a.3 commits landed 11-12 |
| `arthur-q8-zenbook-timing` | 11-09 | 3 | PR #97, Zenbook timing image (Q4_K_M vs Q8_0) | WIP/SCRATCH: #97 closed unmerged by design (tip = #97 head); `kernel/src/ai/quant_timing*.rs` are not on main, intentionally |
| `ot61-c3c1-product-build-think` | 11-09 | 1 | PR #89 (THINK C3c-1 product build) plus one later commit "as built" | LANDED-OTHERWISE: #89 merged; main's THINK already has the as-built text and more ("48 crates", the build-script list), so the branch's commit is older than main's |
| `l1a1-stdio-spawn-sizebudget-hold` | 11-09 | 1 | Raise both size-budget ceilings to #72's measurement | SUPERSEDED: #72 merged 11-09; #96 re-baselined the budget (codegen-units=1, debug sections excluded), and main's ceilings carry their own later reasons |
| `l1a1-stdio-late-control-run` | 11-09 | 1 | "DO NOT MERGE: run pipe_stdio with its late-control (Janus #72 F1 evidence)" | WIP/SCRATCH: evidence run; its measurement is cited in main's `size-budget.toml` |
| `setup-s2-notes` | 11-08 | 1 | Setup menu S2 (4/n): the store gates | LANDED-OTHERWISE: subject on main as `cccd9c332` (11-08) |
| `setup-s2-main` | 11-08 | 1 | The same commit | LANDED-OTHERWISE: `cccd9c332` |
| `ot61-l0-layout` | 11-03 | 2 | PR #55, OT-61 L0/L1 (WIP) | SUPERSEDED by #81 (`ot61-l0-layout-v2`, merged 11-12); both subjects on main (`549123cae`, `69ad5cf10`) |
| `ot61-l0-scenario-wip` | 11-03 | 13 | WIP L0-L4 probes (layout_smoke, reflow, WebRender, fonts) | SUPERSEDED: L0/L1 landed via #81, and the later L-rungs landed as their own PRs (`layout_smoke` is on main); the 11 WIP commits are those rungs' first drafts |
| `ot61-first-page-think` | 11-02 | 6 | PR #48, THINK OT-61 first page | LANDED-OTHERWISE: #48 merged, tip = head |
| `l71-boot-time` | 11-02 | 5 | PR #16, L7.1 boot time | LANDED-OTHERWISE: #16 merged, tip = head |
| `l3a-2-fatfs` | 11-02 | 5 | PR #18, FAT via rust-fatfs | LANDED-OTHERWISE: #18 merged, tip = head |
| `pm-batch-6` | 11-02 | 4 | PM batch of keyboard commits | LANDED-OTHERWISE: the same commits are #53's and #63's heads, both merged |
| `l1a2-term-core` | 11-02 | 4 | PR #42, neo-term-core | LANDED-OTHERWISE: #42 merged, tip = head |
| `kbd-keypad` | 11-02 | 4 | PR #54, keypad and Num Lock | SUPERSEDED by #63 (the same change rebased after #53, merged 11-02) |
| `tz-think` | 11-02 | 3 | PR #51, THINK time zones | LANDED-OTHERWISE: #51 merged, tip = head |
| `pm-batch-4` | 11-02 | 3 | PM batch: OT-90 P3b-1 | LANDED-OTHERWISE: same commits as #6, merged |
| `ot90-p3b-stop-cpus` | 11-02 | 3 | PR #6, OT-90 P3b-1 | LANDED-OTHERWISE: #6 merged, tip = head |
| `ot61-r5-fetch-broker` | 11-02 | 3 | PR #29, fetch broker | LANDED-OTHERWISE: #29 merged, tip = head |
| `whpx-boot-gp` | 11-02 | 2 | PR #52, XSAVE area sizing, #GP on the panic screen | LANDED-OTHERWISE: #52 merged, tip = head |
| `pm-batch-5` | 11-02 | 2 | PM batch: L3a-1 | LANDED-OTHERWISE: same commits as #17, merged |
| `pm-batch-3b` | 11-02 | 2 | PM batch: the WHPX fix | LANDED-OTHERWISE: same commits as #52, merged |
| `ot58-docs-followup` | 11-02 | 2 | CLAUDE.md and THINK notes from relay 283 | **LIVE** (docs only; above) |
| `l3a-1-mbr` | 11-02 | 2 | PR #17, FAT from an MBR partition | LANDED-OTHERWISE: #17 merged, tip = head |
| `kbd-shifted-punct` | 11-02 | 2 | PR #53, shared US keymap | LANDED-OTHERWISE: #53 merged, tip = head |
| `kbd-keypad-onmain` | 11-02 | 2 | PR #63, keypad | LANDED-OTHERWISE: #63 merged, tip = head |
| `pm-batch-2` | 11-02 | 12 | PM batch: Stylo C2.4 and the fetch broker | LANDED-OTHERWISE: same commits as #4 and #29, both merged |
| `pm-batch-7` | 11-02 | 10 | PM batch: L3a-1, L3a-2, L7.1 | LANDED-OTHERWISE: same commits as #17, #18 and #16, all merged |
| `pm-batch-1` | 11-01 | 9 | PM batch: L3u-1/L3u-2 and the RNG seed-boot CI job | LANDED-OTHERWISE: same commits as #30 (which carries L3u-1's) and #43, both merged |
| `ot61-c2.4-stylo` | 11-01 | 9 | PR #4, Stylo closure | LANDED-OTHERWISE: #4 merged, tip = head |
| `l3u-2-msc-bind` | 11-01 | 7 | PR #30, USB mass storage bind | LANDED-OTHERWISE: #30 merged, tip = head |
| `l3a-fat-think` | 11-01 | 5 | PR #9, THINK L3a | LANDED-OTHERWISE: #9 merged, tip = head |
| `preview-vm-image` | 11-01 | 4 | PR #44, preview VM image | LANDED-OTHERWISE: #44 merged, tip = head |
| `ot58-tiered-gate-think` | 11-01 | 4 | PR #31, THINK OT-58 | LANDED-OTHERWISE: #31 merged, tip = head |
| `l3u-1-msc-logic` | 11-01 | 3 | PR #23 (closed unmerged), USB MSC logic | LANDED-OTHERWISE: its three commits (`86ef8b01f`, `ba95f005a`, `675377002`) are in #30's branch, merged |
| `l1a-terminal-think` | 11-01 | 3 | PR #12, THINK L1a | LANDED-OTHERWISE: #12 merged, tip = head |
| `rdrand-carry-fix` | 11-01 | 2 | PR #43, RDRAND carry flag | LANDED-OTHERWISE: #43 merged, tip = head |
| `ot58-s0-timings` | 11-01 | 2 | PR #32, per-scenario timings | LANDED-OTHERWISE: #32 merged, tip = head |
| `l71-boot-time-seatc3` | 11-01 | 2 | A second seat's L7.1 version | SUPERSEDED by #16 (`l71-boot-time`, merged) |
| `l3u-usb-msc-think` | 11-01 | 2 | PR #20, THINK L3u | LANDED-OTHERWISE: #20 merged, tip = head |
| `user-copy-fault` | 11-01 | 17 | PR #13, user-copy fault recovery (CP-99) | LANDED-OTHERWISE: #13 merged, tip = head |
| `neofs-large-write-probe` | 11-01 | 1 | "PROBE (not for merge): neofs_large_write at 600 s" | WIP/SCRATCH: a timing probe |
| `ot61-r6a-client` | 10-31 | 8 | PR #28 (closed unmerged), rung 6a | SUPERSEDED by #80 (`ot61-r6a-client-v2`, merged 11-10) |
| `ot61-r4d-grant` | 10-31 | 7 | PR #27 (closed unmerged), rung 4 S3b | SUPERSEDED by #79 (`-v2`, merged 11-09) |
| `ot61-r4c-atrium` | 10-31 | 6 | PR #26 (closed unmerged), rung 4 S3a | SUPERSEDED by #78 (`-v2`, merged 11-09) |
| `ot61-r4b-webrender` | 10-31 | 5 | PR #25 (closed unmerged), rung 4 S2 | SUPERSEDED by #77 (`-v2`, merged 11-08) |
| `ot61-r4-swgl` | 10-31 | 4 | PR #22 (closed unmerged), rung 4 S1 | SUPERSEDED by #66 (`-v2`, merged 11-03) |
| `ot61-c3c1-realtime` | 10-31 | 4 | PR #21 (closed unmerged), CLOCK_REALTIME in neo-crt | SUPERSEDED by #86 (`-v2`, merged 11-09) |
| `ot61-c3b-pthreads` | 10-31 | 4 | PR #24 (closed unmerged), pthreads | SUPERSEDED by #67 (`-v2`, merged 11-08) |
| `ot61-c3c1-crt-prereqs` | 10-31 | 3 | PR #11 (closed unmerged), arc4random_buf | SUPERSEDED by #65 (`-v2`, merged 11-08) |

Three branches carry WIP or probe commits on top of work that landed, and are counted by that work's verdict:
`ot61-l0-scenario-wip`, `l1a3-terminal-next` (its count fix) and `l1a1-stdio-spawn-sizebudget-hold`. Apart from the
two LIVE rows, no branch holds anything that isn't on main, superseded or a labelled probe.

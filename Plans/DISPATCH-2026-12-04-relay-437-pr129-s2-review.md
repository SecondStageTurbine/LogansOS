<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 437: Janus, a cross-family review of #129 (OT-61 S2, script drives layout)

**MODEL** GPT-6-Luna, **EFFORT** high. Why: contained code (a browser probe, its host module, and a test-harness
scenario). The only kernel change selects the scenario; no SMP core, no new syscall.

- **Head:** `44868023` on `claude/ot61-s2-script-layout`, rebased on `main` `d6b9f423`. Read at the head SHA:
  `git fetch origin && git show 44868023:<path>`. The PR body (#129) gives the page, the oracle and its derivation,
  checks 1-9, the trap table T1-T8 and the CP table. The plan is `docs/THINK-2026-12-03-ot61-s2-script-drives-layout.md`
  (PM-approved with D1 (a), D2 (b) and two changes: check 8's wording and the per-glyph derivation).
- **Runs:** full tier 47213117550 on the pre-rebase head `6ab210b1` (green, all four QEMU shards); the PR's own CI on
  `44868023` (check its result on the PR).
- You reviewed S1 (#126, relays 429 and 431), so the shared host in `host.rs` is S1's code moved into a module.

Pass or fail with the enforcing `file:line`, and a concrete input for any fail:
1. [ ] **The oracle's three exact rectangles.** `#a` `0,0,200,20`, `#b` `10,60,50,20` and `#t` `0,20,800,40` are right
   for the page's CSS under CSS 2.1 block layout (the `<script>` element is `display: none`; margins zeroed; an
   800 px initial containing block). The expected strings in `script_layout.rs` are fixed literals, not built from
   the page's own constants (the S1 item-1 lesson).
2. [ ] **The width.** 17,202 font units is the sum of the 17 advances from L4's `GLYPHS` table
   (`userland/layout-smoke/src/main.rs`), 17,202 × 16 / 2048 = 134.390625 px, and the ±0.5 px band is the only
   allowance. Kerning and ligatures are off in the page's CSS.
3. [ ] **The checks can fail.** A wrong rectangle, a width outside the band, no display list after the load, an
   unbundled font, or a non-Roboto-Slab instance for `#s` each makes the probe exit non-zero, and the harness requires
   the PASS line, exit 0 and every frame back.
4. [ ] **Check 8.** Every `AddSystemFont` name must be one `neo-font-store` has, and raw font bytes fail; `#s`'s 16 px
   instance must be Roboto Slab.
5. [ ] **Check 7.** The display list is counted only after the load completes, from the script thread's own
   rendering update, not from anything the host sends.
6. [ ] **`host.rs` is S1's host moved, not changed.** Apart from the paint host recording display lists, fonts and
   font instances, `script-page-probe` behaves as before: its page, oracle and six check lines are word for word, and
   every reply-carrying message still gets its reply.
7. [ ] **Shutdown and threads.** `ExitScriptThread` joins the script thread before the font service exits (S1's
   order); the style pool alive at process exit is handled (CP-85); the CP table covers CP-14, CP-58, CP-84, CP-85,
   CP-107, CP-111 and the channel shutdown order, each with a discriminator that exists in the code or the gate.
8. [ ] **The harness and xtask.** The shared `test_harness.rs` block picks `PROBE` and `PASS` per feature, the two
   features can't both be on in one build without a compile error or a clear failure, and xtask's scenario stages and
   requires the right lines. Nothing outside the scenario changes the default build or image A.
9. [ ] **Nothing weakened** beyond what the PR body states (it states nothing), and **the prior-art section is
   present and holds**: no borrowed code, licences unchanged from S0's closure, the trap table T1-T8 with a
   discriminator per trap.

**RETURN:** `Plans/RETURN-2026-12-04-pr129-review-janus.md` on `codex/pr129-review-janus`. Commit it and push it.

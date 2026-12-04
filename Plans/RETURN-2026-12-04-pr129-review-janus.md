<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 437: Janus review of #129 (OT-61 S2)

**Reviewed head:** `448680236d315b390230be9df70e83a199339eb7` (`claude/ot61-s2-script-layout`).
**Result:** **FAIL** — check 7 can pass without a display list arriving after load completion.

## Review

1. **PASS — oracle's three exact rectangles.** The fixed string is independent of the page's CSS and script: `userland/script-closure-probe/src/script_layout.rs:31-39`. The CSS layout arithmetic matches the stated 800 px viewport, zero margins, hidden script, and appended `#b` position; any mismatch in these three reported rectangles fails the equality check at `:87-95`.

2. **PASS — width.** The page's exact text, 16 px size, disabled kerning and ligatures are at `script_layout.rs:31`; the fixed 17,202-unit expression and ±0.5 px band are at `:41-46`. The glyph-by-glyph source derivation is included in `docs/THINK-2026-12-03-ot61-s2-script-drives-layout.md` §3.

3. **FAIL — failure paths, specifically “no display list after load.”** Rectangle and width mismatches reach numbered non-zero checks (`script_layout.rs:87-108`); the host records raw-font and unbundled-font cases (`host.rs:286-301`), and check 8 requires a Roboto Slab 16 px instance (`script_layout.rs:146-166`). The kernel requires process exit 0 and restored frames before printing PASS (`kernel/src/test_harness.rs:3774-3796`), but the check-7 ordering gap below means a run with no post-load display list can nevertheless exit 0.

4. **PASS — check 8.** The host recognizes bundled names through `neo_font_store::bytes` and records raw `AddFont` as unbundled (`host.rs:286-301`). The probe rejects any unbundled entry and requires every 16 px instance to map to `ROBOTO_SLAB` (`script_layout.rs:146-166`).

5. **FAIL — check 7 does not establish ordering.** The paint callback records only timestamps in `host.rs:286`; the probe's pump stops when both `complete_at` and any display-list entry exist (`script_layout.rs:70-74`). Check 7 later tests only `lists > 0` (`:158-162`). A display list received before `LoadStatus::Complete`, followed by load completion and no later list, therefore passes check 7. Concrete input: an execution in which `SendDisplayList` arrives at t=10 ms and `LoadStatus::Complete` at t=20 ms, with no further `SendDisplayList`; the pump predicate succeeds and check 7 passes. The recorded timestamp is only printed (`:120-130`), not enforced. Check 7 must compare a display-list timestamp against `complete_at`.

6. **PASS — shared host and S1 preservation.** The `script_page.rs` diff moves channel setup, host pump, and shutdown into `host.rs`; the page, `EXPECTED`, and six numbered check strings remain unchanged. `Host::exit` sends `ExitScriptThread`, joins, then exits the font service (`host.rs:527-535`). The paint additions are confined to recording messages and font metadata (`host.rs:217-305`).

7. **PASS — shutdown, threads, CP table.** The join-before-font-service order is explicit at `host.rs:527-535`. The plan's CP table covers CP-14, CP-58, CP-84, CP-85, CP-107, CP-111, and channel shutdown order in `docs/THINK-2026-12-03-ot61-s2-script-drives-layout.md` §6; each row names a check, kernel gate, or S1 guard/hang discriminator.

8. **PASS — harness and xtask.** The shared block selects `PROBE` and `PASS` per feature (`kernel/src/test_harness.rs:3743-3756`); enabling both features triggers the existing exactly-one-scenario compile error (`:1425-1851`). Xtask stages `SCRIPT_LAYOUT_BIN`, maps the scenario to that binary, and requires check lines 1-9 plus `done` (`tools/xtask/src/main.rs:3358-3367`, `:9070-9072`, `:22005-22024`). The changes add only a dedicated feature/scenario, with no default-build or image-A change.

9. **PASS — no weakening and prior art.** The PR body states nothing was weakened. The plan and PR body include prior art, unchanged license claim, and traps T1-T8 with discriminators; see `docs/THINK-2026-12-03-ot61-s2-script-drives-layout.md` §4 and the PR description.

## Required fix

Make check 7 require at least one display-list timestamp strictly after the recorded load-completion timestamp. Keep the timestamp diagnostic, but have the assertion enforce the ordering. As written, the gate can report the script thread's post-load rendering check as passed when only a pre-load display list was observed.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 663 — real-brain forward needle

Branch: `codex/real-brain-needle-atlas`
Reviewed: `claude/xtask-real-brain-forward-needle` @ `451389a11`

## Verdict

**FAIL.** The requested needle relocation is correct, but the real-brain path does not independently require all of its required evidence.

- **PASS — fixture needle and siblings.** In the fixture branch, `tools/xtask/src/main.rs:25876-25880` requires `model_kind=graph(fixture)`, `fixture_reply_id=1 [3]`, and `forward token=0 ms=` together. The common breadcrumb list no longer requires the forward needle for both modes (`tools/xtask/src/main.rs:25823-25832`).
- **PASS — real-brain reply and decode evidence remain required.** The common list still requires `decode done tokens=` and `reply="` at `tools/xtask/src/main.rs:25830-25831`; the real-brain branch still requires `model_kind=inventory(real-lm)` at `tools/xtask/src/main.rs:25841-25849` and retains the control-token rejection at `tools/xtask/src/main.rs:25850-25862`.
- **FAIL — real-brain `real_neom` and `qwen_template` evidence are not independently required.** The common list only requires the prefix `arthur_real_brain_boot=ok` at `tools/xtask/src/main.rs:25832`; it does not require `real_neom=` or `qwen_template=`. The kernel’s intended footer contains both fields at `kernel/src/test_harness.rs:5393-5394`, but `require_serial_contains` is a substring check (`tools/xtask/src/main.rs:27088-27104`). A concrete false-positive serial input is a real-brain log containing all common breadcrumbs, `model_kind=inventory(real-lm)`, and `arthur_real_brain_boot=ok`, but omitting `real_neom` and `qwen_template`; this passes the current xtask checks.
- **PASS — no unrelated weakening.** The candidate is limited to `tools/xtask/src/main.rs`, and its parent diff only removes the common `forward token=0 ms=` needle and adds it to the fixture-only list (`tools/xtask/src/main.rs:25823-25832`, `25872-25880`).

`cargo check -p xtask` passed on `origin/main`.


<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 569: Seat M's app hues, reviewed before its PR opens (Atlas, GPT-6-Luna, high)

MODEL: GPT-6-Luna, EFFORT: high. Contained userland code (one crate, no kernel, no syscall); the colour-science
claims are the part to check.

BRANCH: `codex/app-hues-review-atlas` (`git fetch origin && git checkout -B codex/app-hues-review-atlas origin/main`).
RETURN: `Plans/RETURN-2026-12-06-app-hues-review-atlas.md`.

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-569-app-hues.md`, then
`git fetch origin claude/ot127-i4-app-hues && git diff b5f6201d8 ed304da41`. Branch `claude/ot127-i4-app-hues` @
`ed304da41911d6f42716e10ea1561996a73f6bde`, 2 commits, `neo-atrium` only (`app_hues.rs`, `colour_vision_tests.rs`,
`lib.rs`, `Cargo.toml`) plus 2 PNGs. J.c. approved the palette; Seat M re-tuned it so it stays distinct under
colour-vision deficiency. RAG: `http://127.0.0.1:8404/health`; if it's down, note it.

Answer pass/fail with `file:line`; a concrete input for any fail. Exact constants and test vectors come from the raw
papers or reference code, never a summarizing fetch.

1. The Machado 2009 severity-1 protan, deutan and tritan matrices match the paper's published values, applied in
   linear RGB (not gamma-encoded sRGB).
2. The CIEDE2000 implementation matches Sharma, Wu and Dalal's 34 test pairs to their published precision; the test
   uses those pairs exactly.
3. Every pair of app hues the tests call distinct is distinct under each simulation by the stated threshold; name any
   pair below it and how the UI carries it instead (icon shape, label, halo).
4. Text and icons on each hue meet WCAG contrast for their size.
5. No new dependency, and nothing outside `neo-atrium` changes; the PNGs are generated from the code or say how
   they were made.
6. The tests can fail: a hue changed to collide makes a test fail.

RETURN is docs-only: no close-gate run and no disk reclaim.

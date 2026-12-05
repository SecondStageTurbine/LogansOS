<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 529-530: #176 revised, re-check of relays 519 and 520 (2026-12-05)

Read the documents at the stated head, from the repo. Pass or fail per item of your earlier RETURN, with the
section; a concrete case for any fail. Push each RETURN to its branch
(`git fetch origin && git checkout -B <branch> origin/main`). Design review only; no OT-132 code exists yet.

- **PR / head:** #176, `a4faca54` (docs only; relay 520's rows now sit in the OT-132 note's §12 table as rows 520-1 to 520-9, and the arena note's §11 points there). Summary of changes:
  https://github.com/SecondStageTurbine/LogansOS/pull/176#issuecomment-7432937179
- **OT-132 note** (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`), revision 2: its §12 maps relay 519's ten items;
  §11 is the new prior-art section. **Arena note** (`docs/DESIGN-2026-12-05-be211-dma-arena.md`), revision 3: its §11
  maps relay 520.
- The seat could not fetch the VT-d specification (blocked here). Check the spec section numbers the notes cite.

## Section 529: Janus, re-check of relay 519
**MODEL** GPT-6.1-Sol, **EFFORT** medium. Why: a narrow re-check of your own findings.
- [ ] Each of your ten items: closed, partly closed, or open, with the section.
- [ ] **The two disagreements** in §12, decided on the merits: (a) USB RMRRs relaxed after a passing quiesce instead
  of preserved in the shared fence domain; (b) storage not refused on `RemapFailed`. For (b), say under what unit
  state storage may run (e.g. only when every unit was proven left with translation off) and whether the note
  guarantees that state; if storage could run while a unit still translates or holds a half-built domain, that's a fail.
- [ ] Nothing new the revision added opens a window (the early USB quiesce, the blocked domain for unbound
  controllers, clearing firmware PMRs, the not-present-first re-point).
**RETURN:** `Plans/RETURN-2026-12-05-pr176-ot132-recheck-janus.md` on `codex/pr176-ot132-recheck-janus`.

## Section 530: Depak, re-check of relay 520
**MODEL** DeepSeek, **EFFORT** high. Why: a narrow re-check of your own findings.
- [ ] Each relay-520 item and residual: closed, partly closed, or open, with the section (bind order 2a-2d, R12 with
  the KAT of your case, the `connectivity_sids` scoping, RMRR overlap, fence bounds, the 16-queue row).
- [ ] The new step 0 (FLR) and the "uncontained" failure row: sound, and nothing new left open.
**RETURN:** `Plans/RETURN-2026-12-05-pr176-arena-recheck-depak.md` on `codex/pr176-arena-recheck-depak`.

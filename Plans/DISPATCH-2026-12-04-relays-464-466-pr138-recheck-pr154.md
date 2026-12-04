<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 464-466: #138 re-checks, and #154 (OT-125) (2026-12-04)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

## #138 (A0a, Arthur's actions in image A), for sections 464 and 465
- **Head:** `33d916fa` on `claude/ot125-a0a-actions-image-a`. **Fix range:** `d3165b0b..33d916fa` (four commits; the
  branch was rebased first, so the earlier head `c1333a09` is not an ancestor). Full tier green on all 4 shards:
  run 47347218090.
- The PR body's "Review fixes" section lists each fix with its test. The seat's summary is the PR's last comment.

### Section 464: Dexter, a narrow re-check of your relay-458 findings
**MODEL** DeepSeek.

Your last RETURN: `Plans/RETURN-2026-12-04-pr138-a0a-review-dexter.md`.
- [ ] **F1:** no dot-leading component, anywhere in a suggested or a picked path, reaches a listing or a lend
  (`.arthur`, `.system`, any other hidden folder, in any position). The host tests cover the suggestion and the pick.
- [ ] **F2:** `APK1` decode refuses `..`, `.`, a relative path and a path outside `/neofs/`, with a hand-laid
  negative vector. Encode is bounded so it can't produce a record its decoder refuses.
- [ ] **F3:** a failed or short read of the undo copy refuses the write (`REFUSED_NO_UNDO`); no empty or partial
  copy is saved. The failing-reader test fails without the fix.
- [ ] **F4:** image A ships with "whenever" unavailable (`arthur-actions-standing` off), and the pairing test
  asserts it. With it off, no code path can write a standing grant, including a forged toggle.
- [ ] **O1, O2:** an undo while a cap is out, and a used-marker write that fails, are each handled as the PR says.
- [ ] **Your other observations (O4, O6, O7, O8):** the seat's one-line call on each is in the body. Say if any
  call leaves a defect in this PR's image.
- [ ] **The stack change:** `serve()`'s path buffers and the undo reader's chunk moved to the heap after a WM stack
  fault. Check each allocation is bounded and its failure is handled, not unwrapped.
- [ ] **Nothing weakened** in the fix range.

**RETURN:** `Plans/RETURN-2026-12-04-pr138-recheck-dexter.md` on `codex/pr138-recheck-dexter`.

### Section 465: Chad, a narrow re-check of your relay-459 security findings
**MODEL** Daybreak Blue, **EFFORT** medium.
Why: it re-checks your own findings from the security read, on a four-commit fix range.

Your last RETURN: `Plans/RETURN-2026-12-04-pr138-security-standin-chad.md`. For each item, say what the code now
allows and what it refuses, with the line.
1. **Item 3:** Arthur's suggestion can't make the picker list or show a hidden folder, at any depth.
2. **Item 5:** a lent capability is revoked when the screen locks. The seat found a once-per-request check never
   saw the lock, and moved the check into every pass of the session's inner poll loop. Check that placement: every
   path on which the lock can engage while a cap is out reaches the revoke before Arthur can use the cap again.
   The scenario shows the read failing after the lock.
3. **Item 5, continued:** the lock is re-checked between the picker returning and the lend.
4. **Item 6:** no undo record exists for a write that was never lent, on every refusal path after the snapshot. An
   `undo` with no matching lend restores nothing.
5. **Item 7:** every refusal is recorded, including the incomplete request and the wrong surface. Undo is
   fail-closed on its record and on the used marker, so no record can be replayed.
6. **Your three observations:** say how each was handled, and whether what remains is acceptable for this image.
7. **Nothing weakened** in the fix range.

**RETURN:** `Plans/RETURN-2026-12-04-pr138-security-recheck-chad.md` on `codex/pr138-security-recheck-chad`. Start
it with one line saying this is the security read for #138.

## Section 466: Depak, #154 (A0b-1, `arthur-view-core`)
**MODEL** DeepSeek. A new host-tested crate with no SMP code and no syscall; nothing in an image uses it yet.

- **Head:** `b9185665` on `claude/ot125-a0b-view-core`. CI green: run 47333640561.
- **Design:** `docs/THINK-2026-12-04-arthur-acts.md` §A0, and the AVM2 seam note the PR body cites.

**Items:**
- [ ] **The AVM2 byte example** (79 bytes, in `userland/arthur-view-core/src/tests.rs`) is hand-laid field by
  field, not produced by the encoder, and both the encoder and the decoder agree with it.
- [ ] **The decoder refuses** a short record, an oversized one, a bad magic or version, an unknown code in any
  enumerated field, a length that runs past the buffer, and text that isn't valid UTF-8. Give an input it accepts
  wrongly, if any.
- [ ] **The revoke result and vault-state codes:** every code has one meaning, unknown codes are refused, not
  mapped to a default, and "revoked" can't be confused with "nothing to revoke".
- [ ] **The confirm view** (`confirm.rs`): every string the owner sees comes from the view model's fixed fields.
  Say which fields carry text Arthur chose, and that the view marks them as Arthur's.
- [ ] **`no_std`, no dependencies beyond what the PR states,** and no `unsafe`.
- [ ] **The prior-art section** is present and its claims hold; nothing weakened.

**RETURN:** `Plans/RETURN-2026-12-04-pr154-view-core-review-depak.md` on `codex/pr154-view-core-review-depak`.

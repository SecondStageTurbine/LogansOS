<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 476-477: #138 (OT-125 A0a), the second re-checks (2026-12-04)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

- **Head:** `d1456dd4` on `claude/ot125-a0a-actions-image-a`. **Fix range:** `58cd087b..d1456dd4` (`58cd087b` is
  the previous head `33d916fa` after a rebase). Full tier green on all 4 shards: run 47409989262.
- The seat's summary is the PR comment linked from its last message; the PR body's "Review fixes" section lists
  each fix with its test.
- **A wire change to note:** the permission lend now carries one decision byte before the grant (`G` then the
  grant, or `N` and nothing), recorded as an amendment to ADR-060. A plain failure there would have ended the WM's
  whole session in image A.

## Section 476: Dexter, the code
**MODEL** DeepSeek. Your last RETURN: `Plans/RETURN-2026-12-04-pr138-recheck-dexter.md`.
- [ ] **N1:** the undo record's read bound now applies to the data, not the whole record; a file of exactly 16 KiB
  with a long path can be undone. The boundary KAT fails without the fix.
- [ ] **Every refusal is recorded:** each return in `serve()` and its callers goes through one recording function.
  The host test that enumerates refusal reasons fails if a path returns without a record.
- [ ] **The decision byte:** its encoding has a hand-laid byte oracle; Arthur's side refuses any byte other than
  `G` or `N`; `N` is followed by nothing, and `G` by exactly one grant. A peer that sends `G` and then no grant, or
  a grant after `N`, is refused without ending the WM's session.
- [ ] **ADR-060's amendment** matches the code.
- [ ] **Nothing weakened** in the fix range.

**RETURN:** `Plans/RETURN-2026-12-04-pr138-recheck-2-dexter.md` on `codex/pr138-recheck-2-dexter`.

## Section 477: Chad, the security re-check
**MODEL** Daybreak Blue, **EFFORT** medium. Your last RETURN: `Plans/RETURN-2026-12-04-pr138-security-recheck-chad.md`.
Start the RETURN with one line saying this is the security read for #138.
1. **Your item 2 (a request taken in the same pass as the lock):** revoke-on-lock is now structural. Check every
   path on which the lock can engage while a cap is out, including your input with the queued non-UTF-8 request.
2. **Your item 3 (a lock during the reply, path and lend steps):** the lend is refused once the lock has engaged
   anywhere between the picker returning and the grant, using the decision byte. It is covered by host tests
   (`atrium-logic-tests`, `lend_kats::decided`), not a QEMU leg; the seat says this boot's WM can't engage the
   lock inside the handshake because its wait for Arthur blocks. Say whether the host tests prove the property,
   and whether a QEMU leg is needed.
3. **Your item 5 (refusals recorded):** the non-UTF-8 path, and every other early return, is recorded.
4. **The decision byte as a security boundary:** a misbehaving Arthur can't use it to obtain a cap after `N`, to
   stall the WM, or to make the WM end its session.
5. **A finding the seat reports, outside this PR's fixes:** in image A (without `atrium-apps`), an Arthur that
   stalls inside a lend blocks the WM, so Super+L and the idle lock wait until he answers. Nothing is lent behind
   an engaged lock, but the lock is delayed. Say whether a stalling Arthur can delay the lock **indefinitely**, and
   whether that must be fixed before image A ships or can follow.
6. **Nothing weakened** in the fix range.

**RETURN:** `Plans/RETURN-2026-12-04-pr138-security-recheck-2-chad.md` on `codex/pr138-security-recheck-2-chad`.

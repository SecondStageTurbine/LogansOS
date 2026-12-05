<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 526-527: #138 round 6, the owed-reply deadlock fix (2026-12-05)

Read the code at the stated head, from the repo. Pass or fail per item with `file:line`; a concrete sequence for any
fail. Push each RETURN to its branch (`git fetch origin && git checkout -B <branch> origin/main`).

- **Head:** `be80493e`; fix range `6c22bdcd..be80493e` (4 commits). Full tier: run 47484708606 (in progress).
- **Round 5 finding it fixes** (your relay 515 RETURN, on `main`): a deadlock introduced in round 5 where Home's resume
  (yield focus) or image A's exit wait could start while Arthur's reply was still owed.
- **The fix:** `arthur_reply::settle` delivers the owed reply while serving the lock and returns a `Settled` token;
  Home's resume and image A's exit wait take that token; the client table's settle is built on the same function.
  Legs: a yield acked 4 s late; a destroy acked 4 s late then Arthur's exit and a new Arthur; in both, Super+L locks
  and draws first. Also: a log line moved out of line to bring a WM frame back to 8,360 bytes.

## Section 526: Dexter, the code re-check
**MODEL** DeepSeek, **EFFORT** high. Why: a narrow re-check of your own round-5 finding.
- [ ] The relay-515 deadlock is closed on every path: name any way to resume Home or wait on exit with a reply owed.
- [ ] `Settled` can't be forged or reused (constructed only by `settle`, consumed once).
- [ ] No new wait introduced while holding the lock; the lock still draws first in both legs.
- [ ] The legs would fail if the fix were reverted (say which assertion).
- [ ] Nothing weakened; the test-build-only change (boots continue past Arthur's exit) stays test-only.
**RETURN:** `Plans/RETURN-2026-12-05-pr138-round6-dexter.md` on `codex/pr138-round6-dexter`.

## Section 527: Chad, the security re-check
**MODEL** Daybreak Blue, **EFFORT** medium. Why: narrow re-check; you cleared the lock in round 5.
- [ ] Super+L still locks and draws first with a reply owed, during a yield and during a destroy.
- [ ] Nothing in the range lets Arthur's session act, or see input, while the lock is up.
**RETURN:** `Plans/RETURN-2026-12-05-pr138-round6-security-chad.md` on `codex/pr138-round6-security-chad`.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 522: #108, the `desktop_apps_reuse_boot` timing fix (2026-12-05)

**MODEL** GPT-5.6-Luna, **EFFORT** medium. Why: a test-only change (xtask scenario script), no kernel or userland code.

Read the commit at the stated head, from the repo. Answer each item pass or fail with `file:line`, and give a
concrete case for any fail. Push the RETURN to its branch
(`git fetch origin && git checkout -B codex/pr108-reuse-fix-chad origin/main`).

- **PR / commit:** #108, fix `651f674a` (xtask only). PR comment with the diagnosis:
  https://github.com/SecondStageTurbine/LogansOS/pull/108#issuecomment-7432804954
- **The red it fixes:** batch run 47467086451, "A3p CP-61: no kernel wake on gen 1's keys". Seat J's diagnosis: the
  script sent each key at the launch line, so the probe could print its key and idle lines before the WM's
  `DESKTOP park set c1g<gen>`, and the check (which reads only after that line) read the wrong window. Over 10 local
  boots that rule predicted every pass and fail. The fix sends each key only after `DESKTOP park set c1g<gen> f=`;
  the check itself is unchanged.

## Checklist
- [ ] The fix changes only when keys are sent; no assertion, expected line, timeout bound or retry count changes.
- [ ] The scenario still proves what CP-61 needs: a kernel wake on each generation's keys, witnessed in the window
  the check reads. Say whether a kernel that missed the wake would still fail this scenario.
- [ ] The behaviour no longer exercised (a key arriving before the WM parks the client) is either covered by another
  scenario (name it) or is not a property this gate claims. If it's an untested real path, say so.
- [ ] The wait on `DESKTOP park set c1g<gen> f=` is bounded and fails loudly if the line never comes.
**RETURN:** `Plans/RETURN-2026-12-05-pr108-reuse-fix-chad.md` on `codex/pr108-reuse-fix-chad`.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 473: Chad, #142 (OT-123, HPET 32 bits at a time), a narrow re-check of your relay-452 findings (2026-12-04)

**MODEL** GPT-6.1-Sol, **EFFORT** medium.
Why: it re-checks your own two findings, on a one-commit fix range in timer code.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `0cbee600` on `claude/ot123-hpet32`. **Fix range:** `0d28dac3..0cbee600` (one commit; the branch was
  rebased onto `main` first, so the head you reviewed, `eab2bb36`, is not an ancestor). Quick tier green on this
  head; `gate-plan` puts this PR in the quick tier.
- **Your last RETURN:** `Plans/RETURN-2026-12-04-pr142-hpet32-review-chad.md`.

**Items:**
- [ ] **No torn counter when the retries run out.** When the high half keeps changing for every allowed retry, the
  read reports failure (or a value proven consistent); it never returns a mix of an old high half and a new low
  half. Say what the caller does with the failure, at each call site, and that none of them divides by or
  calibrates against a bad value.
- [ ] **A 32-bit-only counter and its wrap.** A measurement across one wrap is computed correctly, and an interval
  long enough to wrap twice is either impossible at our tick rates (show the arithmetic) or detected.
- [ ] **The KATs** (`tools/acpi-timer-logic-tests`) pin both: a hand-laid sequence that exhausts the retries, and a
  hand-laid wrap. Each fails without the fix.
- [ ] **A machine where 64-bit access worked** gets the same values as before.
- [ ] **Nothing weakened** in the fix range.

**RETURN:** `Plans/RETURN-2026-12-04-pr142-recheck-chad.md` on `codex/pr142-recheck-chad`
(`git fetch origin && git checkout -B codex/pr142-recheck-chad origin/main`).

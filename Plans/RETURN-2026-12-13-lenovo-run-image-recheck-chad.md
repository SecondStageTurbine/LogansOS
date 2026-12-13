<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 864 — Lenovo run image re-check

Reviewed `claude/lenovo-run-image-rebased` at `02664b69b`, the one commit in
`3152c44ad..02664b69b` (not the branch tip beyond that named commit). Scope was
the workflow and runbook only.

## Checklist

2. **CLOSED.** The first workflow step is `Refuse any ref but main`
   (`.github/workflows/lenovo-run-image.yml:46`), and its guard compares
   `RUN_REF` with `refs/heads/main` and exits before the next step
   (`.github/workflows/lenovo-run-image.yml:48-55`). The next step is disk
   cleanup, so no build or record step has run before the refusal.

3. **CLOSED.** The commit and ref are supplied through `env:` as `SHA` and
   `REF` (`.github/workflows/lenovo-run-image.yml:153-157`) and passed to the
   container as environment names (`.github/workflows/lenovo-run-image.yml:158-173`).
   The record check likewise receives `SHA` through `env:` and uses the shell
   variable (`.github/workflows/lenovo-run-image.yml:175-183`). I scanned every
   `run:` block in the workflow: none contains a `${{ }}` expression.

5. **CLOSED.** The blank-disk paragraph cites the write refusal before the
   driver (`docs/runbook-baremetal-lenovo-80e3.md:64-66`), the whole-range
   allow checks (`docs/runbook-baremetal-lenovo-80e3.md:67-68`), and the
   no-claim refusal log (`docs/runbook-baremetal-lenovo-80e3.md:69`). Each
   citation is attached to the sentence explaining that specific guard path.
   The cited implementation confirms the claims: `write_block` returns
   `WriteRefused` before `inner.write_block` (`kernel/src/drivers/block/mod.rs:665-671`),
   range checks gate the write (`kernel/src/drivers/block/mod.rs:493-516`), and
   an empty claim set logs the refusal (`kernel/src/drivers/block/mod.rs:524-542`).

6. **CLOSED.** The range changes only
   `.github/workflows/lenovo-run-image.yml:1` and
   `docs/runbook-baremetal-lenovo-80e3.md:1`; `git diff --name-only
   3152c44ad..02664b69b` showed no path outside `.github` and `docs`.

## Commands and cleanup

Ran `git fetch origin`, read the standing dispatch and queue line, checked out
the named review branch, inspected the named commit range, scanned the
workflow expressions, read the cited implementation lines, and checked the
range's changed paths. I did not run QEMU, a build, or tests; this was a
workflow/runbook re-check.

No throwaway checkout, build output, or worktree was created; nothing was
removed.

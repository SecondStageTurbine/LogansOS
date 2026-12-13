<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Lenovo run image review

Reviewed the named range `b8de419f0` and `3152c44ad` on `claude/lenovo-run-image-rebased`, not later branch changes. The branch tip was `3152c44ad` at review time. Based on source and diff inspection; no build, QEMU run, or tests were run. `git diff --check b33cabb33..3152c44ad` passed.

## 1. Workflow triggers, permissions, and publication — PASS

`.github/workflows/lenovo-run-image.yml:13-17` declares only `workflow_dispatch` and top-level `contents: read`; all unspecified token permissions are disabled. There are no push, pull request, or schedule triggers. The workflow has one artifact upload at `:171-181`, containing the ISO, record, and model licence, with 30-day retention. There is no release/package action or repository-write permission. Cache actions are not publication of a run artifact.

## 2. Command, model checks, record, and hash — FAIL

The runbook command at `docs/runbook-baremetal-lenovo-80e3.md:104-111` matches the builder's `cargo xtask iso --with-model … --usb-ehci` at `scripts/preview/build-lenovo-run-image.sh:31-35`. The fetch/check block at `.github/workflows/lenovo-run-image.yml:112-138` checks the pinned tree's LICENSE and GGUF LFS oid, the LICENSE hash and Apache text, README licence tag, and downloaded GGUF hash. Those validations match the checks in `.github/workflows/preview-image.yml:150-177` (the output-only tree/README display lines differ).

The record has commit, build id, command, and ISO SHA-256 fields at `scripts/preview/build-lenovo-run-image.sh:42-50`; `.github/workflows/lenovo-run-image.yml:159-165` recomputes the ISO hash against the record before upload. It does not include an actor, runner hostname, or unique device identifier; it does name the target product in its static heading (`:43`) and records the selected ref (`:46`).

However, `workflow_dispatch` can run against a selected branch, and there is no `refs/heads/main` guard. A dispatch from another branch would put that branch's `github.sha` into a field labelled `main commit`. The runbook instructs dispatch on `main` (`docs/runbook-baremetal-lenovo-80e3.md:96-97`), but the workflow does not enforce it. Add a main-ref guard or make the record field accurately describe the selected ref.

## 3. Injection and action pins — FAIL

No workflow input is declared. However, `.github/workflows/lenovo-run-image.yml:155` interpolates `${{ github.ref_name }}` directly into the `run` script as `-e REF="…"`. A dispatch ref is attacker-controlled text; a branch name such as `x";id;#` can break out of the shell quotes and execute another command. Pass it through a step/job `env:` value and reference the environment variable in the script (or otherwise quote it without expression interpolation).

The third-party actions use the same version-tag pin style as the existing preview workflow: checkout `@v4`, setup-buildx `@v3`, cache `@v4`, build-push `@v5`, and upload-artifact `@v4` (`.github/workflows/lenovo-run-image.yml:50-181`; compare `.github/workflows/preview-image.yml:85-105,216-232`).

## 4. `build: id=` line — PASS

`identity_logic.rs:71-78` formats exactly `build: id={value}`; `kernel/src/drivers/fb/mod.rs:103-119` prints it immediately before `cpu:`. The build script sets `NEO_BUILD_ID` to `SHA` (`scripts/preview/build-lenovo-run-image.sh:28-30`), and the workflow supplies `github.sha` (`.github/workflows/lenovo-run-image.yml:154`), so for a main dispatch it is the commit's full hash and nothing else. The banner already reports the build id (`kernel/src/main.rs:664-670`); the new line adds a serial/log output only, with no control-flow or device behavior change. It appears in builds with `fb-progress-console`; the product feature list includes that feature (`tools/xtask/src/main.rs:9458-9470`).

The product size budget is affected: the formatter and print are compiled into the product kernel and therefore contribute to the `.text` measure and the model-less ISO measure (`tools/size-budget.toml:13-30`). The budget ceilings are unchanged; no local build was run to measure the delta.

## 5. Runbook safety and operating notes — FAIL (citation gap)

The blank-disk explanation is factually supported: `write_guard_logic::judge` reads and validates the NeoFS, log-sink, and scratch markers, and partition tables only remove claims (`kernel/src/drivers/block/write_guard_logic.rs:521-617`). Empty claims make `writes_allowed()` false (`kernel/src/drivers/block/mod.rs:465-468`). But the runbook's citation at `docs/runbook-baremetal-lenovo-80e3.md:62-64` does not itself show that each attempted write is refused; cite the enforcement at `kernel/src/drivers/block/mod.rs:493-516` as well (and the no-claims refusal log at `:524-541`). The existing log-sink refusal citation `kernel/src/log/block_sink.rs:165-184` and NeoFS mount/no-superblock citation `kernel/src/fs/mod.rs:1625-1659` are correct. The feature-list citation `tools/xtask/src/main.rs:9457-9559` correctly shows the product kernel lacks `installer` and a block log sink.

T14 now correctly treats `WRITE REFUSED` as conditional on an attempted write, including `table=none`; the runbook says no `block:` line may appear if nothing writes (`:72-75,187-190`), consistent with the guard logging behavior (`kernel/src/drivers/block/mod.rs:524-541`). The added stop condition, `writes armed` for the internal disk on first boot, is backed by the code's log at `:543-548`. The mains-power instruction is at `docs/runbook-baremetal-lenovo-80e3.md:138-139`; the spinning-disk timing note is at `:256-259`.

## 6. Scope — PASS

The complete range changes only the workflow, its build script, the build identity formatter/call and its host test, and the two runbook/bring-up documents (`git diff --name-status b33cabb33..3152c44ad`). No unrelated files or changes were found.

Cleanup: removed the temporary registered worktree `../chad-lenovo-run-image-return` and pruned worktree metadata; no build output was created.

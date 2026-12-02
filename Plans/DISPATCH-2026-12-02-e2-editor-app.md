<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH: E2, the editor app (`neo-editor`), the last rung of the MVP app path (2026-12-02)

**Seat:** a cloud seat (Claude family). **Branch:** `claude/e2-editor-app`, cut from `origin/main`.
**Asked by:** J.c., 2026-12-02 ("go ahead and dispatch E2"), with D6 and D7 decided the same day.
**Design (authoritative; read it whole before writing code):**
- `docs/THINK-2026-10-29-ot67-editor.md`, especially:
  - §2 (what the MVP editor is, and the key map);
  - §3.3–§3.4 (the cap and what counts as text);
  - §4 (drawing);
  - §5 (saving, and §5.2.2's warning);
  - §7, the E2 row;
  - §8, D1–D7.
- `docs/THINK-2026-10-29-ot88-app-model.md`:
  - §2.3 (Design B);
  - §2.4 (what an app may hold);
  - §4.3 ("open with" hands the editor one file handle);
  - §6.1 (how the editor fits).

**J.c.'s decisions that bind this build:**
- **D6:** a file opened through a handle without WRITE opens as a **read-only view**: "read-only" in the title band,
  and Save unavailable.
- **D7:** an edit that would take the file past the 4 MiB cap is **refused whole**, with a status-line message. Check
  it before the document changes, against the serialized size (CRLF and BOM included), as §3.3 says. The core and the
  app share that one check.
- **D1–D5** (earlier) stand as recorded in the THINK §8.
- **One window at a time** (`Plans/DECISION-2026-11-11-one-window-first.md`).

## What to build

E2's row in the THINK §7: `neo-editor`, a Design B client (`MODULE_EDITOR = 7`). It covers:
- drawing (§4);
- keys and pointer (§2's map);
- the status line;
- opening a file it is handed;
- saving through W1 (`SYS_FILE_REPLACE`, never `ftruncate` plus `write`, which leaks: §5.2.2);
- the close prompt (Save, Don't save, Cancel).

Cut, copy and paste between apps are **E3** (they need the clipboard, C1). They are not in this build.

**Build on `main` only.** A2 (#111, launching from the Spine) and F1 (#114, the Files core) aren't merged yet. **Don't
branch from them or merge them in.** A dependent built on an unmerged base gets orphaned when that base is rebased
(CLAUDE.md's stacked-lane rule). So:
- **Opening.** Implement the editor's side of "open with": it receives one file handle at launch, per the app-model
  §4.3 and §2.4. In this build, the test scenario hands it the handle directly through the launch path `apps::open`
  already has. Files' "Open with the editor" and the Spine chip are wired in a short follow-up, **E2b**, once #114 and
  #111 are on `main`. Leave one clearly named seam for each, and say in the PR where they are.
- **Text engine.** Use `userland/neo-edit-core` (E1, on main): the gap buffer, undo, cursor moves, find, line endings,
  and the wrap cache over the `TextLayer` trait. Don't re-implement any of it. Draw through neo-text (T0), behind the
  `TextLayer` trait (§4.1).
- **Kill-switch:** the `neo-editor` module feature. With it off, the image is byte-identical to `main` (CLAUDE.md
  rule 1). Prove it, as earlier modules did.

## Gate (the E2 row's close gate)

1. A **4-shard QEMU scenario**: open a file handed to the editor, type, save, reopen, and read back the bytes and a
   digest of the window. Also:
   - the close prompt, all three answers;
   - a non-text file refused ("this isn't a text file", §3.4);
   - a read-only handle opens read-only, and Save is unavailable (D6);
   - an edit that would pass 4 MiB is refused whole, with the document unchanged (D7);
   - with the module off, the image unchanged.
2. **Host KATs** for the app logic that can live in a `*_logic.rs` (key mapping, the status line text, the close
   prompt's state machine, the D6/D7 decisions), next to `neo-edit-core`'s.
3. The **byte oracle** for any on-screen digest is computed independently of the drawing code (the existing window
   digest scenarios show the pattern).

## Rules that apply (CLAUDE.md)

- **Close-gate ritual:** run `scripts/worker-close-gate.sh` (in a cloud seat: `CLOSE_GATE_DOCKER=env bash
  scripts/worker-close-gate.sh`) before declaring done.
  - "Green" means CI URLs: the PR run, including the 4 QEMU shards.
  - Rebase on `origin/main` first.
- **Prior art:** the THINK §6 is the survey (editors, gap buffers). If you borrow anything new, add a row to the PR's
  survey table with its license and last commit.
- **Concurrency pitfall bank:** E2 is single-threaded userland (THINK §9). State that in the PR. Check
  `docs/concurrency-pitfalls.md` only if you touch the WM's client table or any lock.
- **No model identifiers** in commits or PR text. **No personal details** (names, addresses, hostnames) in anything you
  push.
- **Commit and push at every checkpoint.** The branch on `origin` is the only copy that counts.

## Review and landing

- **Review:** cross-family, GPT-6-Luna high (contained userland code; no SMP core, no new syscall). The PM queues the
  relay when the PR is green.
- **Landing:** the PM lands it as an OT-58 batch after the gate is green on the exact head, then queues E2b.

## Close condition

The PR is open, its run is green on all four shards, the close-gate evidence block is in the PR body, and you've
replied to the PM with the PR number, the head SHA and the run URL.

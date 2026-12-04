<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH: Seat J, F1b — Files as a desktop app, and "open with" into the editor (2026-12-04)

**Seat:** Seat J. F1a (#114, `files-core`) has passed all its reviews and is in its batch gate.
**Branch:** `claude/f1b-files-app`. Cut it from `claude/f1a-files-core` now, and rebase onto `origin/main` the moment
#114 lands; the PM will tell you. Don't open the PR before that: a dependent re-stacks only on a merged base.
**Design:**
- `docs/THINK-2026-10-29-ot88-app-model.md`: §2.4, §4.2 (F0's calls), §4.3 (the MVP file manager), §6.1, §8 D2 and
  D4, §9.2;
- `Plans/DECISION-2026-11-11-one-window-first.md` (critical path A2 → F1 → E2);
- `docs/THINK-2026-10-29-ot67-editor.md` §7 (E2b);
- `userland/neo-init/src/desktop_session/editor_launch.rs`, whose header names the two seams this rung replaces.

## What this rung delivers
The owner clicks **Files** on the Spine (or types `files` in Home). A real window opens on the NeoFS volume. They
browse, make a folder, rename, delete and copy. They select a text file and choose Open, and the editor opens on
that file, with exactly the rights the editor's manifest names. This absorbs **E2b**: after it, the editor is
reached from Files, and from its own chip with no file.

## Build

1. **`userland/neo-files`, the app.** A WM client like `neo-terminal` and `neo-editor`: its window, its input loop,
   and its paint of `files-core`'s render model (rows, the selection, the confirmation, the message line). It keeps
   to the design language the other apps use.
2. **The adapter: `files-core`'s `Fs` over libneo's F0 calls** (`readdir`, `stat_at`, `mkdir_at`, `unlink_at`,
   `rename_at`, open by name, `sys_file_replace`). Keep it thin: one call per trait method, with errno mapped
   through `from_errno`. The app holds **one directory capability, its root**, granted at launch. It never opens a
   path by string above that root.
3. **Launching Files:** `chip_module(1)` returns the new `MODULE_FILES`, and the Home intent `files` does the same
   (`CHIP_NAMES` already has "files"). Add the module to `atrium_launch`, with its manifest (what it accepts, and
   its rights).
4. **"Open with" (E2b):** Files opens the selected name from its own directory cap with the rights the target's
   manifest names. It sends `OP_OPEN_WITH {MODULE_EDITOR, rights}` plus the grant of that one file handle. The
   broker in the WM checks `accepts_files` and the rights, then launches the editor with that handle, in place of
   `editor_launch::for_launch`'s table.
   - The editor gets one file handle and no directory.
   - Files never passes its directory cap.
   - A request for rights the manifest doesn't name is refused, and so is a module that doesn't accept files. Each
     refusal has its message, in English and Spanish.
5. **The editor's chip with no file (E2b's other half):** a launch from the Spine opens the editor with "No file is
   open", as `for_launch` answering `None` does today. Keep the boot tests' fixed table for their scenarios only.
6. **Strings:** every new user-visible string goes through `i18n-core`, in English and Spanish, with the drift KAT
   and the no-stray-literals scan extended to `neo-files`. Mark the rows "F1b" in `TRANSLATION-NOTES.md`.

## What it must not do
- No new syscall. If the adapter needs one, stop and report.
- No change to `files-core`'s behaviour. A bug found there is its own small PR.
- No path-string authority: everything is by handle, under the root cap (the app model's §2.4).

## Seams with the new lanes (design for them; don't build them here)
- **Seat M (OT-127, the interface):** Files is an ordinary window the owner opens. A window Arthur opens for a
  request belongs to that request's Workfield. Don't hard-code anything that would stop the WM grouping a Files
  window into a Workfield later.
- **Seat L (OT-125, Arthur acts):** Arthur opens documents through its own granted caps and the trusted picker
  (`picker-core`, #138). It never goes through Files' directory cap. Files and the picker may share row painting
  later. Note in the PR what would be shared.

## Gate
- **Kernel-touching?** State what `gate-plan` says. If it touches only userland plus a scenario's harness and xtask
  lines, it's still the full tier on its own PR run.
- **Scenarios** (QEMU, on the desktop image with a hand-laid NeoFS volume):
  - `desktop_files_boot`: the chip opens Files; the listing matches the volume (folders first, sorted); make a
    folder, rename it, delete it; copy a small file; each result is checked on the framebuffer **and** on the volume
    afterwards;
  - `desktop_files_open_with_boot`: select `notes.txt` and open it; the editor opens on it; type and save; Files'
    listing shows the new size after its refresh; a non-text file gives "No app can open this";
  - a refusal leg: an open-with for rights the manifest doesn't name is refused by the broker.
- **Kill-switch:** with the `neo-files` module feature off, the desktop is bit-for-bit what it was (the Files chip
  answers as it does today). Show the product image without the feature is unchanged.
- **The stale-handle cases from F1a's item 6** hold on the real filesystem: one scenario leg renames the current
  folder from another process, and Files recovers to the nearest ancestor with its message.
- `scripts/worker-close-gate.sh`, and the full tier green on the exact head.

## Prior art and the pitfall bank
- THINK §9.2 still covers Files. State in the PR that it applies, and survey anything new you borrow (license and
  last commit date).
- The broker's launch path is cross-process. Give the CP table for what it touches (handle grant before or after
  the handshake, a client that dies mid-launch, the WM's client table), with a discriminator per row.

## Review
When green, report the head, the run URL and the fix-free close-gate. Your standing reviewer is Chad:
- a code review (GPT-6-Luna, high; contained userland plus the broker path);
- a wording read of the F1b rows, English and Spanish (GPT-5.6-Luna, medium).

The broker grants a file handle across processes, so it also gets a security read: Muse, or a stand-in while J.c. is
away.

**Disk reclaim:** you work in a cloud session, so there's nothing to reclaim on J.c.'s disk.

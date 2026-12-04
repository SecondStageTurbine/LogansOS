<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #114 item-1 narrow re-check, relay 438

- **Reviewer:** Janus
- **Dispatch:** `Plans/DISPATCH-2026-12-04-relay-438-pr114-item1-recheck.md`
- **Reviewed head:** `9342f1d48fa4c2737e042dd5e4d8184f96a2bf18`, not the newer PR head.
- **Reviewed changes:** `d2ee3f84..a20c34a7` (item 1), plus `a20c34a7..9342f1d4` (wording).
- **Result:** **FAIL on checklist 2's unconditional cleanup guarantee.** The original F0 errno/whole-file-replace finding is fixed; checklist items 1, 3, 4 and 5 pass. No implementation changes are included in this RETURN.

All source references below are at the reviewed head.

## Dispatch checklist

1. **PASS — Writes.** `userland/files-core/src/fs.rs:212` defines `Fs::replace` as whole content in one commit, returning `Result<(), FsError>` with unchanged bytes on error. This matches libneo's 0-or-negative-errno `sys_file_replace` contract at `userland/libneo/src/lib.rs:1313`. Paste calls replace once at `userland/files-core/src/files.rs:676`; the fake commits the complete buffer at `userland/files-core/src/fake.rs:456`. No `Fs::write`, `Op::Write`, streaming write loop or partial-write assumption remains in files-core. The only `sys_write` reference explains that it reaches stdout.

2. **FAIL — Paste cleanup can leave an empty destination.** The bounded-read/create/replace sequence passes: `userland/files-core/src/files.rs:649` allocates 32 KiB + 1, lines 652–658 stop after that extra byte, lines 665–668 reject growth before create, and lines 672–676 create then replace once. However, **`userland/files-core/src/files.rs:681` discards the cleanup unlink's error**. A failed replace followed by an `EAGAIN` from unlink leaves the created empty file visible after the final listing. F0 explicitly permits unlink to return `EAGAIN` (`userland/libneo/src/lib.rs:1349`, inheriting the mkdir error set at line 1330). This best-effort cleanup existed before the fix, but does not enforce the dispatch's “a failed replace leaves no destination” requirement. The strengthened KAT at `userland/files-core/src/tests.rs:778` tests successful cleanup only.

   Concrete input, reproduced by appending this temporary KAT inside the existing `tests.rs` module at the reviewed head:

   ```rust
   #[test]
   fn janus_failed_replace_and_failed_cleanup_leave_no_destination() {
       let mut files = files_with(|fs| fs.ext_file("s.txt", &vec![3; 9000]));
       files.fs_mut().space = 5000;
       files.fs_mut().fail_next(Op::Unlink, FsError::Retry);
       files.handle(Input::Copy);
       files.handle(Input::Paste);
       assert_eq!(note(&files), Some(Msg::FilesErrNoSpace));
       assert!(!files.fs().exists("/s 2.txt"));
   }
   ```

   `cargo test -p files-core janus_failed_replace_and_failed_cleanup_leave_no_destination -- --nocapture` exits 101 on the final assertion: `/s 2.txt` still exists, empty. The 9,000-byte replace exceeds the fake's 5,000-byte room and returns F0's `EINVAL`; the injected unlink `EAGAIN` then prevents removal. Cleanup failure needs handling and coverage, or an explicit PM acceptance of a weaker, best-effort guarantee; the current unconditional claim does not pass.

3. **PASS — Fake's relevant errors match F0.** Full-folder mkdir/create return `FsError::Invalid` at `userland/files-core/src/fake.rs:311` and line 413; overlong names at line 222 return that same variant; no room and replace beyond 4 MiB do so at lines 453–454, before changing bytes. Cross-folder rename also uses Invalid at line 376. These are the typed representation of `EINVAL`, not synthetic FolderFull/NoSpace errors. `userland/files-core/src/fs.rs:165` maps raw `-22` to Invalid, pinned by `userland/files-core/src/tests.rs:63`; the fake-specific KAT begins at line 818. Precisely, the typed fake does not itself call `from_errno`: the errno KAT covers that boundary, and the operation KATs then exercise Files' context reading with the same Invalid variant.

4. **PASS — Context reading, including both original races.** `userland/files-core/src/files.rs:634` reads a fresh listing only for Invalid and produces FolderFull at 64 entries, otherwise Invalid. New folder invokes this at line 503; paste create invokes it at line 674. Paste replace maps Invalid to NoSpace at line 687, after the bounded read has established a size well below 4 MiB. Other errno mappings are preserved. The unexplained-Invalid KAT at `userland/files-core/src/tests.rs:883` covers mkdir and paste create with room remaining. The 63-to-64-entry race KAT at line 852 covers both mkdir and paste create; the out-of-space replace KAT at line 778 covers the other original finding. Independently disabling each of the three context conversions makes the corresponding KAT fail: mkdir at tests.rs:863, paste create at tests.rs:877, replace at tests.rs:786, each reporting FilesErrInvalid instead of the expected contextual error.

5. **PASS — Nothing weakened; PR error-set paragraph matches.** The test diff retains the earlier KATs and assertions, replaces the partial-write cleanup KAT with a stronger failed-replace KAT, adds the errno/context KATs, and updates two expected English strings to the reviewed wording. No KAT is dropped or loosened. The live [PR #114 body](https://github.com/SecondStageTurbine/LogansOS/pull/114), inspected on 2026-12-04, correctly lists the F0 errno set, unknown-number fallback, contextual EINVAL handling and `Fs::replace` contract. Its error-set paragraph matches this head. Its separate claim that a failed replace removes the destination has the cleanup limitation in checklist 2. The live PR has advanced to `1f639582b`; that later wording commit was not substituted for the requested code snapshot.

## Verification and CI

- At the exact reviewed head, `cargo test -p files-core`: **42 passed, 0 failed, 0 ignored**.
- `cargo test -p i18n-core --features files`: **13 passed, 0 failed, 3 ignored** (fixture/report helpers).
- Three independent temporary context-removal mutations: each relevant race/error KAT failed as described above. All temporary edits were restored.
- Additional cleanup-failure repro: **failed as expected**, establishing checklist 2's counterexample. The repro was removed after verification; the review worktree is clean.
- [CI run 47234568143](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47234568143) matches SHA `9342f1d48fa4c2737e042dd5e4d8184f96a2bf18`, but GitHub reports event **pull_request**, status **completed**, conclusion **cancelled**, rather than the dispatch's “push CI.” Its **Host Tests, Format & Lint** and **Build Checks** jobs succeeded; all four QEMU shards and Batch report were cancelled. This is a successful host check, not a green complete CI run. The SHA-filtered run listing contains no push run for this SHA. The separate [test-weakening guard 47234569395](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47234569395) succeeded.

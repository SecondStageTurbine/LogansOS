<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #114 paste-cleanup re-check, relay 444

- **Reviewer:** Janus
- **Dispatch:** `Plans/DISPATCH-2026-12-04-relays-444-445-pr114-cleanup.md`, Section 444 only.
- **Reviewed head:** `33708872286a52ec5209bb39ce531d41a727faa7` on `claude/f1a-files-core`.
- **Fix range:** `1f639582..33708872`.
- **Result:** **PASS on all five checklist items.** Relay 438 item 2 is fixed. No implementation changes are included in this RETURN.

All source references below are at the reviewed head.

## Dispatch checklist

1. **PASS — The retry.** `userland/files-core/src/files.rs:727` fixes `UNLINK_TRIES` at 3. The loop at `files.rs:702` makes at most that many unlink calls. `files.rs:704` returns success immediately for either `Ok(())` or `NotFound`; `files.rs:705` continues only for `Retry`; `files.rs:706` stops immediately for every other error. Exhaustion returns false at `files.rs:709`. The limit is total attempts, not three additional retries.

2. **PASS — The honest outcome.** After create, replace and close (`userland/files-core/src/files.rs:675`, `files.rs:679`, `files.rs:680`), a failed replace whose cleanup cannot establish removal returns `Pasted::LeftEmpty` at `files.rs:681`. Paste sets `FilesErrPasteLeftEmpty` at `files.rs:626`, then passes the destination name to `finish` at `files.rs:629`; the success-shaped outcome relists with that name at `files.rs:715`. `files.rs:329` and `files.rs:352` select that named row in the fresh listing. The persistent-Retry KAT at `userland/files-core/src/tests.rs:834` checks the empty bytes, listing, selected destination and open-handle count; the non-Retry KAT at `tests.rs:858` also checks the message, empty bytes and selection.

   Other failed-paste paths leave no destination created by this paste: source open/read failure and excess growth return before create (`files.rs:651`, `files.rs:667`, `files.rs:668`); a failed create returns at `files.rs:677`; after a failed replace, successful unlink or NotFound establishes removal before the original replace error is returned (`files.rs:681`, `files.rs:687`, `files.rs:704`). The replace contract leaves bytes unchanged on failure (`userland/files-core/src/fs.rs:212`), so the newly created destination is empty. The existing successful-cleanup KAT at `tests.rs:780` covers both Invalid/no-space and I/O replace errors. These are the operation's outcomes; a later external change or failed relisting can still make a row unavailable, as with other Files operations.

3. **PASS — Relay-438 KAT and mutation sensitivity.** `userland/files-core/src/tests.rs:820` is the equivalent of my relay-438 repro: a 9,000-byte `s.txt`, fake space 5,000, one injected unlink Retry, then Copy and Paste. It now passes: NoSpace is reported, `/s 2.txt` does not exist, and only the source is listed. All three new KATs passed on the unmodified head. Independently applying each named mutation made the relevant KAT fail (exit 101):

   | Mutation | KAT | Enforcing assertion and observed failure |
   | --- | --- | --- |
   | `UNLINK_TRIES = 1` at `files.rs:727` | `a_busy_cleanup_unlink_is_tried_again` | `tests.rs:828`: got LeftEmpty instead of NoSpace. |
   | Continue for every unlink error at `files.rs:706` | `a_cleanup_refused_for_another_reason_is_not_retried` | `tests.rs:866`: got NoSpace instead of LeftEmpty because the second unlink removed the file. |
   | Restore the old NoSpace message at `files.rs:626` | `a_cleanup_that_stays_busy_says_the_empty_file_is_left` | `tests.rs:843`: got NoSpace instead of LeftEmpty. |

   The persistent-Retry KAT also verifies the exact attempt count at `tests.rs:838` and `tests.rs:849`: it queues four Retries, then proves one remains after paste and that the following unlink succeeds. Every temporary mutation was restored; the review worktree has no tracked diff.

4. **PASS — PR body's cleanup claim matches the code.** The live [PR #114 body](https://github.com/SecondStageTurbine/LogansOS/pull/114), inspected on 2026-12-04, identifies this same head and describes up to three busy-unlink attempts, followed by the new message and selection if removal fails. That matches `userland/files-core/src/files.rs:702`, `files.rs:626` and `files.rs:629`. Its review-fix paragraph accurately describes the three new KATs and the mutations verified above. NotFound is explicitly a removal success in code (`files.rs:704`), rather than a leftover-file outcome.

5. **PASS — Nothing weakened; the ignored helper hides no check.** The fix range adds three KATs without deleting or loosening an existing assertion. The named guard exception is `print_en_files_table`, `userland/i18n-core/src/files_tests.rs:65`: its entire body at `files_tests.rs:67` prints the English catalog to stdout and contains no assertion. Ignoring it hides no test of behavior. The actual snapshot comparison remains enabled at `files_tests.rs:55`, asserting equality with the pinned fixture at `files_tests.rs:57`; completeness, character and width checks remain enabled at `files_tests.rs:25`, `files_tests.rs:70` and `files_tests.rs:115`. This helper file is unchanged in the narrow fix range. The PR body identifies the same fixture printer and explains it accurately.

## Verification and CI

- Exact reviewed head, `cargo test -p files-core`: **45 passed, 0 failed, 0 ignored**.
- Exact reviewed head, `cargo test -p i18n-core --features files`: **13 passed, 0 failed, 3 ignored**. The Files fixture printer above is one of the ignored helpers; the other two are the existing main-catalog printer and width report.
- Three independent mutation checks: each failed as expected at the assertions listed above, with sources restored afterward.
- [CI run 47256041670](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47256041670) is **completed/success** at the exact reviewed SHA. All four QEMU shards, Host Tests/Format/Lint, Build Checks, Decoder Fuzz and both product boot jobs succeeded; Batch report was skipped.
- **CI provenance correction:** GitHub's API identifies that run's event as `pull_request`, not `push`. The SHA-filtered run listing contains no push run for this SHA. Therefore the cited CI is fully green, but the dispatch's “push-CI” label is not verified. This does not change any of the five code/checklist verdicts; I do not assert that a distinct push-event gate ran.
- The same SHA's [test-weakening guard 47256076857](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47256076857) completed successfully (an earlier guard run, 47256041697, was cancelled).

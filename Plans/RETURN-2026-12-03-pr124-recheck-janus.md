<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 423 — #124 narrow re-check — Janus (2026-12-03)

**PASS — all four dispatch items.** The quoted-path weakening reported in
relay 421, Part 2, is closed at the reviewed head.

Dispatch: `Plans/DISPATCH-2026-12-03-relays-423-424.md`, Section 423, read from
`origin/main` at `4acfca089`. Return branch: `codex/pr124-recheck-janus`.
Reviewed head: `b5889ce61f7728461f78c1a4bbc98ff0981b50e5` on
`claude/gate-plan-non-utf8`. All source references below are to that head's
`tools/xtask/src/main.rs`, not the RETURN branch's source.

1. **PASS — exact paths, or refusal.** `:13420` requests
   `git diff --no-renames --name-only -z`; `:13425` splits on NUL, and
   `:13428` strictly decodes each path. Invalid UTF-8 returns an error before
   content decoding. `:13448` compares every parsed header path with the
   corresponding exact name before returning the files. The error arm at
   `:13495` selects FullAlone. The committed real-Git tests at `:28578` and
   `:28603` assert exact spaced/quoted paths and refusal of a non-UTF-8 path.

   Independently replayed the original fixtures, each with content
   `b"// caf\xe9\n"`, under repository `core.quotePath=true` and `false`:

   | Path/input | Result under both settings |
   |---|---|
   | `kernel/src/sched/name space.rs` | Exact path, no trailing tab; FullAlone |
   | UTF-8 `kernel/src/sched/café.rs` | Exact decoded path; FullAlone |
   | Path bytes `b"kernel/src/sched/caf\xe9.rs"` | Diff refused: `path isn't UTF-8` |

   Accepted files' added content was exactly `"// caf\u{fffd}"`; the replacement
   character occurred in content, not paths.

2. **PASS — the mixed two-file regression requires FullAlone.** The real-Git
   test `a_quoted_core_path_beside_non_utf8_content_is_full_alone` at `:28556`
   commits exactly the previous counterexample:

   ```text
   kernel/src/sched/café.rs    UTF-8 path; pub fn scheduling_change() {}\n
   third_party/x/latin1.txt    ASCII path; bytes b"caf\xe9\n"
   ```

   `:28566` requires the exact scheduler path, and `:28567` requires
   `GateTier::FullAlone(["core path kernel/src/sched/café.rs"])`.
   The scheduler directory rule remains at `:12977`; `:13363` applies it.
   The committed test passed. Independent replay of this same input also
   returned that exact FullAlone reason with both repository quoting settings.

3. **PASS — lossy content cannot silently change the classified paths.**
   `:13415` forces `core.quotePath=true` for the Git commands, including
   the `-U0` diff at `:13436`, so invalid path bytes cannot reach the lossy
   conversion as raw header bytes. `:13459` performs lossy decoding of the
   diff text; the separate strict path stream remains authoritative.
   `header_path` at `:13169` drops the spaced-path terminator tab (`:13170`)
   and decodes C-quoting with `c_unquote` (`:13187`, strict UTF-8 at `:13220`).
   Both old/new text headers use it (`:13146`, `:13151`), and quoted
   binary/mode-only fallback paths use it at `:13129`.
   File-count disagreement returns an error at `:13441`; any path disagreement,
   checked in order with `zip`, returns an error at `:13448`–`:13450`.
   Neither can reach classification; both take the FullAlone error arm at
   `:13495`. The header unit cases at `:28613` and real-Git path cases passed.

4. **PASS — the PR's `Weakened:` disclosure is honest.** Independently read
   the [PR body](https://github.com/SecondStageTurbine/LogansOS/pull/124)
   through GitHub's API; its head SHA matched the reviewed full SHA above.
   Its `Weakened:` paragraph explicitly discloses that non-UTF-8 content can
   now permit Quick where strict decoding formerly forced FullAlone. It also
   names `9923e47a`'s undisclosed quoted-core-path weakening and states that
   this head closes it. That matches the enforcing strict-path/cross-check
   behavior at `:13428`, `:13448`, and the mixed regression at `:28567`.
   The complete `9923e47a..b5889ce6` diff changes only this xtask file's path
   parsing, Git path validation, comments and associated tests; it changes
   no classification rule, scenario budget or timeout, and removes no test
   assertion protecting those policies.

Verification: in a detached temporary worktree at the exact review head, ran
`cargo test -p xtask --target x86_64-unknown-linux-gnu`:
**219 passed, 0 failed, 1 ignored**. The ignored test is the pre-existing
`qmp::tests::real_qemu_reports_reset_then_s5`.
Then ran one temporary reviewer test using the head's real `TempRepo`,
`git_diff_files_in`, and classifier to replay the four inputs above under both
quoting settings: **1 passed, 0 failed**. Restored the source byte-for-byte;
the review worktree's tracked diff and status are clean. No implementation or
PR-body edits were made, and no QEMU result is claimed.

Only this RETURN is committed. The pre-existing untracked Windows-named npm
cache in the Janus workspace was left untouched and excluded from the commit.

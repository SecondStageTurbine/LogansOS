<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 429 — #126 OT-61 S1 cross-family review

Reviewed `claude/ot61-s1-script-thread` at `e0c4f82b41b829b358415d71dab4659288485f55`, against the dispatch checklist and PR #126 body.

## Checklist

1. **FAIL — oracle independence.** `userland/script-closure-probe/src/script_page.rs:55-69`: `expected()` interpolates `{SCRIPT}`, the same constant embedded in the page, instead of comparing against a fixed outerHTML literal. For example, changing the script text also changes the oracle automatically. Keep the expected string independent from `SCRIPT`.

2. **PASS — six checks enforced.** `tools/xtask/src/main.rs:21516-21531` requires each `ok(1)` through `ok(6)` line and `[ script-page ] done`; a missing line fails `require_serial_contains`. Check 6 includes the kernel frame return assertion: `kernel/src/test_harness.rs:3748-3764` requires process exit 0, `root.used() == baseline`, `underflows == 0`, then emits the `frames_returned=1` PASS frame.

3. **PASS — refusing stubs and capability scope.** `script_page.rs:95-166` returns no image/key/handle and reports failed image loads. `:268-299` constructs the resource, storage, and namespace channels, keeps their receivers in scope, and sets `online: false`; the resource receiver is drained and each request logged at `:377-382`. `kernel/src/test_harness.rs:3732-3739` gives the process only the root browser-runtime capability, whose rights are `THREAD_SPAWN` (`kernel/src/sched/process.rs:375-379`); no file or network capability is inherited.

4. **PASS — unanswered messages fail visibly.** The host logs script-to-constellation and namespace traffic at `script_page.rs:359-385`, answers `ActivateDocument`, and bounds the wait to 60 seconds (`:350`, `:359`). Missing console output fails check 3 (`:402-406`); missing load completion fails check 5 (`:424`). A wait on an unanswered message therefore cannot yield a green scenario.

5. **PASS — shutdown order and receiver lifetimes.** Receivers for resource, storage, namespace, constellation and embedder channels remain in the host scope (`script_page.rs:268-278`) through shutdown. It sends `ExitScriptThread`, joins the script thread, then calls `font_proxy.exit()` (`:426-434`); the host returns only afterward. I found no receiver dropped early that would make a channel wait panic.

6. **FAIL — vendored patch scope is broader than the PR body says.** Raw crates.io 0.8.0 archives for `servo-script`, `servo-script-bindings` and `servo-script-webcrypto` were fetched and compared with `third_party/ot61-browser/vendor/`; all three source trees match exactly apart from `.cargo-checksum.json`. However, the `servo-script` patch also disables WebDriver's default features and adds a `navigator.platform` fallback (`third_party/ot61-browser/servo-script-0.8.0-neoplutarch.patch:18-27,29-53`), beyond the stated `intl` removal and mozjs pin change. `VENDORED.md:110-115` documents the platform fallback, but the PR body does not name it; the extra WebDriver change is likewise not in the stated patch scope. The three `js` dependency edits themselves remove `intl` and change `=0.26.13` to `=0.26.14` as described. `VENDORED.md:116-122` labels the `intl` removal as interim and identifies S1b as restoring it.

7. **PASS — Weakened line.** The PR body correctly names `Intl.*`, `toLocaleString` and `localeCompare` as the `intl`-off effects. I found no removed/relaxed test, assertion, timeout, budget or guard in the first-party diff. The `script_page_smoke` scenario keeps the normal 180-minute workflow ceiling; the host's 60-second deadline is a failure bound, not a relaxation.

8. **PASS — prior art.** The PR body includes both the Servo constellation comparison and the CP table. The constellation reference is Servo 0.8.0, MPL-2.0; the probe depends on `servo-constellation-traits`, not `servo-constellation`, and contains no copied or linked constellation implementation (`userland/script-closure-probe/Cargo.toml:51,377`). CP-14, CP-58, CP-84, CP-85, CP-107 and CP-111 are accurately characterized as exercised/left/guarded, with the stated discriminators; the new channel-shutdown row matches the host's receiver lifetimes and shutdown order (`script_page.rs:268-278,359-400,426-434`). CP-58 correctly calls out that host-side polling tests no host wake path.

9. **FAIL (result pending) — gate evidence.** Run 47086235602 is on the exact head `e0c4f82b41b829b358415d71dab4659288485f55`. At review time its status is `in_progress` with no conclusion; all four QEMU integration shards are active. I cannot yet confirm that it is green or that the `script_page_smoke` scenario completed in a QEMU shard.

## Review outcome

Items 1 and 6 fail. Item 9 is not established: the required full-tier result is still pending. The review is against the specified commit; no tests were run locally.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 998 — MT7601U dongle image narrow re-check

**Result: checks (1)–(4) CLOSED. No remaining route found by which an on-disk vendor blob enters an image built by a current repository workflow without an explicit flag.** Relay 989's preview-container route is closed. The project lead's decision on whether a public CI image may carry the vendor file remains OPEN; this range does not decide it.

Reviewed exactly `0bb48bd85..b54b5afb8` (one commit) on `claude/ot131-mt7601u-dongle-image`. Fetched branch tip was `b54b5afb841871c60e3d086743f0d115bda8ec17`, the reviewed commit. All source references below are at that commit. RETURN branch starts from `origin/main`, with only this RETURN committed.

Semantic search was unavailable; used direct file reads and exact-symbol searches.

## (1) Preview command forces the guard — CLOSED

`scripts/preview/build-in-container.sh:31` invokes `CI=true cargo xtask vm-image --with-model ... --fresh-data`. This command-scoped assignment unconditionally supplies the marker to cargo and xtask, including when the enclosing container has no marker or a false value. Read the whole script: this is its only executable xtask call and it passes no `--wifi-dongle` (the flag appears only in explanatory comments).

`tools/xtask/src/main.rs:31388` reads the environment, `:31392` treats `true` as CI, and `:31412` returns no if-present modules under CI. The preview command delegates to ISO construction at `:30844`; the unflagged selector reaches that guard at `:31464`. Thus the preview fix works independently of environment forwarding.

## (2) Workflow and compose forwarding — CLOSED

`.github/workflows/preview-image.yml:201` adds `-e CI` to the actual image-build container invocation, which selects `neo` at `:211` and runs the script at `:212`. `docker-compose.yml:51` adds `CI: ${CI:-}` to the `neo` service environment, forwarding the host value and substituting empty when unset locally. Compared the full compose diff: only `neo` changed; `neo-vnc` and `neo-desktop` did not. The entire range changes only the preview workflow, this compose mapping, the preview script and the host test.

## (3) Host regression check and negative control — CLOSED

`tools/xtask/src/main.rs:32899` defines `preview_build_runs_xtask_with_the_ci_guard_on`. It collects every current executable script line containing `cargo xtask`, excluding comments and echo lines (`:32901`), requires a nonempty set (`:32906`), requires each call to start with `CI=true cargo xtask ` (`:32909`), and rejects the dongle flag (`:32912`). It also checks truthy parsing (`:32914`), workflow forwarding (`:32917`) and compose forwarding (`:32922`). These are source-text assertions, not a general shell parser or a Docker integration test; they cover the current script's straightforward invocation.

I ran the host test successfully. In the disposable review worktree I removed only the executable command's `CI=true` prefix, reran it, and observed the expected failure at `:32908` with `guard off: cargo xtask vm-image ...`. Restored the script and reran successfully. This independently reproduces the seat's reported negative control. Also ran `if_present_refuses_the_blob_under_ci`: passed; its present-blob CI assertion is at `:32938`.

## (4) Remaining workflow routes — CLOSED / none found

Read the workflow build invocations and the image-building scripts they call. No workflow passes `--wifi-dongle`, clears `CI`, or selects the other compose services. Besides preview:

- `.github/workflows/ci.yml:622` runs scenario images through `neo` (`:636`, commands at `:642`, `:658`, `:661`, `:663`). The new service environment carries the Actions CI marker to these builds.
- The RNG seed boot and product XSAVE boot jobs likewise use `neo` (`.github/workflows/ci.yml:866`, `:971`). Their scripts invoke unflagged ISO builds at `scripts/ci/rng-seed-boot.sh:47` and `scripts/ci/product-xsave-boot.sh:56`, inheriting that marker.
- Direct product kernel and size-budget commands run on the Actions host (`.github/workflows/ci.yml:1367`, `:1431`, `:1433`) and retain its CI environment. The other workflows perform host/build tooling, model conversion, or source checks rather than another vendor-firmware image assembly route.

The sole production `firmware_modules()` call is `tools/xtask/src/main.rs:13576`. Its unflagged alternatives are empty modules or generated synthetic test bytes (`:31451`), or the guarded if-present path (`:31464`). The explicit dongle branch precedes that guard (`:31444`) and still requires the deliberate flag and pinned blob/licence. ISO assembly removes the staging tree (`:13556`) before writing selected modules (`:13666`), so stale staged firmware is not an additional inclusion route. The preview boot disk is copied from the newly built ISO (`:30883`) before conversion (`scripts/preview/build-in-container.sh:34`).

**No remaining unflagged vendor-blob route was found in the current repository workflows.** Local builds with empty CI intentionally retain if-present behavior; that is outside the workflow claim. This is source-traced workflow coverage, not an end-to-end image or container run, and does not assert the same protection for arbitrary historical checkout revisions.

## Prior art, validation and policy boundary

The existing dated trap bank remains at `Plans/RESEARCH-2026-06-14-mt7601u-bringup-trap-mine-FINDINGS.md:4` and `:193`; `docs/ADR-054-phase-7.5-mt7601u-driver.md:45` identifies Linux v6.6/GPL-2.0. Its out-of-band firmware model at `:82` remains consistent with the staging boundary. Its older warm-resident exception at `:94` is historical, as recorded in relay 989. This delta changes no driver, protocol, register sequence or upstream-derived logic, so no new prior-art claim or gap arises.

Ran the two targeted host tests above, the marker-removal negative control with restoration and passing rerun, `bash -n scripts/preview/build-in-container.sh`, and `git diff --check 0bb48bd85 b54b5afb8`. No firmware fetch, product/kernel/ISO build, Docker build/run, QEMU or close-gate run. No vendor permission, redistribution or public-CI inclusion decision is made here; the existing explicit flag remains a technical mechanism, not policy authorization.

Cleanup: ran cargo clean in `.relay-998-review`; removed that disposable worktree and pruned registrations after pushing; created no build output outside the worker folder and left pre-existing content alone.

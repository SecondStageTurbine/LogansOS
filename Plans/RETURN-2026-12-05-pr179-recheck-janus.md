<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 532, PR #179 narrow re-check — Janus

**Reviewed head:** `bc20394b5b10c00b32f3e2ed383805235f125017` (`claude/ot127-sak-grants`).
**RETURN base:** `8b6a754231f9ea2931bc8b4fe5bc1992f0fa20af` (`origin/main`).
**RETURN branch:** `codex/pr179-recheck-janus`, as specified by relay 532, superseding the relay-528 RETURN destination.

**Verdict: PASS.** The CI defect responsible for my relay-528 FAIL is fixed. This is a narrow re-check of that defect; the implementation PASS findings in `Plans/RETURN-2026-12-05-pr179-sak-grants-janus.md` carry forward because no implementation or test code changed since `818baa029c69ca82ecbf95d32da6252bc5b16c55`.

| Check | Result | Evidence at reviewed head |
|---|---|---|
| Keyboard-layouts step restored exactly as on main | **PASS** | `.github/workflows/ci.yml:1061` names the original step; `:1062` opens its literal `run` block; `:1063`, `:1064`, `:1065`, and `:1066` retain the settings-core, setup-core, neo-atrium, and arthur-logic-tests commands respectively. The complete parsed step equals the step on the stated `origin/main` base. |
| New sak-grants step follows the complete keyboard-layouts block | **PASS** | `.github/workflows/ci.yml:1069` starts a separate step immediately after keyboard-layouts. Its `run` at `:1070` parses as exactly `cargo test -p atrium-logic-tests --features sak-grants`, with no folded keyboard-layout arguments. |
| Narrow fix; prior code findings remain applicable | **PASS** | The complete `818baa02..bc20394b` diff changes only `.github/workflows/ci.yml`: the two existing commands now occupy `:1065` and `:1066`, before the new step at `:1069`. No kernel, libneo, feature configuration, or test code changed. |

Validation: inspected the complete corrective diff and numbered workflow at the reviewed head; parsed both workflows with PyYAML and asserted exact equality of the keyboard-layouts steps, four retained command lines, immediate adjacency of the new step, and its exact standalone command. Asserted that the full changed-file list since `818baa02` contains only `.github/workflows/ci.yml`. All checks passed. Cargo tests and the GitHub Actions workflow were not rerun for this CI-ordering re-check.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 528, PR #179 `sak-grants` — Janus

**Reviewed head:** `818baa029c69ca82ecbf95d32da6252bc5b16c55` (`claude/ot127-sak-grants`), one commit on `origin/main`.
**RETURN base:** `effc4ccb0` (`origin/main`), on `codex/pr179-sak-grants-janus`.

**Verdict: FAIL the complete dispatch checklist.** The SAK table addition and decode behavior pass inspection. The CI workflow edit is malformed: it folds two existing keyboard-layout commands into the new `cargo test` command, causing that step to invoke Cargo with invalid extra arguments.

## Checklist

| Item | Result | Evidence |
|---|---|---|
| Kill-switch | **PASS** | `kernel/src/atrium/sak_logic.rs:35-46,55-65` gates `KEY_G`, the fifth table member, and the `0x20` match arm on `sak-grants`. Without it, the `sak-lock` table remains `[Tab, Space, Escape, L]`, and G maps to zero. `tools/atrium-logic-tests/src/sak_kats.rs:260-283` checks the exact table, enumerates all 256 keycodes' nonzero bits, and verifies Super+G press and release reach the client whole. The test is enabled for the default `sak-lock` workspace configuration. |
| Decode | **PASS (code)** | `kernel/src/atrium/sak_logic.rs:89-105` requires a pressed non-modifier key with Super, records the swallowed key, and swallows its release. The feature-on KAT covers left/right Super, plain G, Shift+G, and G-before-Super (`tools/atrium-logic-tests/src/sak_kats.rs:285-330`). Key-repeat input is suppressed by the i8042 decoder (`kernel/src/drivers/ps2/i8042_logic.rs:275-284`) and the USB boot-report decoder (`kernel/src/drivers/usb/hid_logic.rs:145-169`); the SAK filter is downstream of both. No explicit repeat-report KAT was added. |
| Bit `0x20` collision | **PASS** | `kernel/src/atrium/sak_logic.rs:57-65` assigns the existing chords `1, 2, 4, 8`, leaves activity at `0x10` (`:48-52`), and assigns G `0x20`. The feature-on KAT checks G against all other chord bits and the activity bit (`tools/atrium-logic-tests/src/sak_kats.rs:291-299`). `userland/libneo/src/lib.rs:3501-3504` declares `SAK_GRANTS = 0x20`, distinct from the existing `SAK_LOCK = 8` at `:3482`. |
| Interrupt path | **PASS** | The diff changes only the table/match in `kernel/src/atrium/sak_logic.rs:33-65`; `focus::latch_sak` still uses the existing lock-free `fetch_or(AcqRel)` (`kernel/src/atrium/focus.rs:763-771`), while `take_sak` still uses `swap(0, AcqRel)` (`:789-793`). No lock, allocation, or wait was added. |
| Both keyboard paths | **PASS** | The i8042 routed pump applies `state.sak.filter(event)` and calls `latch_sak` on `Chord` (`kernel/src/drivers/ps2/i8042.rs:520-533`). The USB HID pump does the same (`kernel/src/drivers/usb/hid_keyboard.rs:288-300`). Both call the shared `kernel/src/atrium/sak_logic.rs` filter. |
| CP table / I-14 | **PASS** | The PR body lists CP-51 as unchanged and still guarded by the atomic latch; CP-11 as unchanged ordering; CP-13 as N/A because the latch is one `AtomicU8`; CP-37 as unchanged lock discipline; and CP-14 as unchanged wake path. Those claims match the diff and `kernel/src/atrium/focus.rs:763-793`. I-14(a-c) is N/A to this table-only change: no AI-governance lock, liveness path, or DMA was added. |
| Nothing weakened | **PASS (implementation)** | Existing SAK cases and latch expectations remain; the test change adds `sak-grants`-specific assertions without removing earlier cases (`sak_kats.rs:138-143,260-331`). The feature remains opt-in (`kernel/Cargo.toml:985-988`). The CI regression is captured separately below. |

## CI failure

**FAIL — the new CI step breaks the keyboard-layout test commands.** In `.github/workflows/ci.yml:1062-1070`, the existing keyboard-layout step starts a literal block with `run: |`, but the inserted `sak-grants` step appears before the two remaining commands. Its `run:` at `:1068` is a plain scalar, and the more-indented lines at `:1069-1070` fold into that scalar. The resulting command combines `cargo test -p atrium-logic-tests --features sak-grants` with `cargo test -p neo-atrium --features keyboard-layouts` and `cargo test -p arthur-logic-tests --features keyboard-layouts` as arguments to one Cargo invocation. That invocation is invalid, so the workflow step fails and the two keyboard-layout checks no longer run as intended. Move the new step after the keyboard-layout block, or keep all three keyboard-layout commands inside its original block.

## Validation

Read the full diff and relevant decoder, latch, and CI code at the reviewed head. Read the PR body for its CP table and I-14 note. I did not run tests or the workflow.

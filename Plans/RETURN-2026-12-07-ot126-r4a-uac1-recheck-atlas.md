<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 773 — OT-126 R4A UAC1 parser re-check

Reviewed the one commit `797a33e12` (`4e20c3e35..797a33e12`) on `claude/ot126-audio-r4a-254ca23`, without rebasing. The requested `origin/main:Plans/DISPATCH-2026-12-05-relay-557-audio-r2a.md` is the older R2A dispatch; this re-check follows the R4A checklist in Relay 773 and the Relay 764 RETURN.

## Checklist

1. **OPEN — refuse, never salvage; structural-field coverage is incomplete.** The rule and intended structural list are at `kernel/src/drivers/usb/uac1_logic.rs:19-47`; whole-set walking and the five concrete refusal tests are at `:315-346` and `tools/uac1-logic-tests/src/tests.rs:538-581`. Those five inputs now refuse for their intended reasons. U10 also requires refusal of every strict prefix, lengths 0 and 1, an overrun, and trailing bytes (`tests.rs:491-533`). However, the configuration descriptor's length is trusted as long as it is *at least* 9: `uac1_logic.rs:334-338` accepts `c.d.len() > 9`. The interface descriptor similarly accepts any length at least 9 (`:380-383`). These standard descriptors have fixed 9-byte lengths, so this contradicts the top-level claim that structural lengths are fully enumerated and rejected.

   Concrete input for the open point: start with the valid `headset()` in `tests.rs:13-18`, insert one byte immediately after its 9-byte configuration descriptor, change that descriptor's `bLength` from 9 to 10 and update configuration `wTotalLength` by one. All subsequent descriptors and counts stay unchanged; the parser accepts the configuration descriptor because it checks only `len >= 9`.

2. **CLOSED — endpoint roles come from class fields.** `uac1_logic.rs:811-853` accepts a second endpoint only if the first is asynchronous OUT, its nonzero `bSynchAddress` names the second, and the second is isochronous IN with `Sync::None`; a further endpoint refuses. `choose` consumes only the validated `s.feedback` (`:1027`). The concrete OUT `0x02` input refuses with the named reason in `tests.rs:643-657`; the remaining role cases are at `:658-676`.

3. **CLOSED — source revisions are now pinned to full commit IDs with dates.** The five rows are in `Plans/PR-BODY-2026-12-07-ot126-r4a.md:72-79`; each has a 40-character commit ID and committed date. The stated dates agree with the available commit records for Linux (`2026-12-03`) and QEMU (`2026-12-03`); the remaining dates and full IDs are recorded in the table.

4. **CLOSED — valid fixtures remain accepted; AudioControl total 87 is correct.** The hand-laid fixture parses in `the_headset_oracle` at `tests.rs:192-222`; its AudioControl count is 10-byte header + entity lengths 12 + 9 + 9 + 12 + 13 + 13 + 9 = 87 (`tests.rs:23-91`). The QEMU read-back cell remains reported passing in the PR body (`Plans/PR-BODY-2026-12-07-ot126-r4a.md:64-69`), with the same real device/source oracle described at `:35-38`. I did not rerun QEMU in this re-check.

5. **CLOSED — the four prior passes still hold.** The byte-layout cross-check against FreeBSD, NetBSD and QEMU remains described at `Plans/PR-BODY-2026-12-07-ot126-r4a.md:32-39`; host behavior is exercised by all 18 tests; the QEMU cell and kill-switch claims are recorded at `:64-69`; and the earlier source-gating review remains unchanged by this one-commit patch. `cargo test -p uac1-logic-tests` on `797a33e12` passed 18/18. The source gating and default-off claim are documented at `:6-12`.

## Verification

- `cargo test -p uac1-logic-tests` at `797a33e12`: 18 passed, 0 failed.
- The hand-count of the fixture's AudioControl descriptors is 87 bytes.
- No implementation files were changed in this RETURN.

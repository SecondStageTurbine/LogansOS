<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 555 — audio R1B item 6 second re-check (Chad)

MODEL: Codex (GPT-6). EFFORT: high.

**Item 6: CLOSED / PASS.** The first-vendor recovery counterexample from relay
552 is refused before a retry can leave an answer for the revision query.

Reviewed only `175146bec281f896420c7637efbfea5d7f26cde6..3bf81d8131ffad36efa6d029d8177238c5831703`
on `claude/ot126-audio-r1b`, restricted to relay-552 item 6. Later branch commits
are excluded. Dispatch: `Plans/DISPATCH-2026-12-05-relays-550-551-audio-r1b.md`,
with the narrow scope and RETURN destination supplied by relay 555 in
`Plans/RELAY-QUEUE.md`. Checked out `codex/r1b-recheck2-chad` from `origin/main`
at `9857b82a466cc53c8c750fd6ecf52a4e987d821b`.
All implementation and test file:line references below are at **3bf81d813**.

## Enforcing code

- `kernel/src/drivers/audio/hda_logic.rs:605`: `fence_known` produces zero
  steps when the vendor ID is unknown. `resync` checks that empty set at
  `hda_logic.rs:595`, invalidates the transport and returns `VerbError::Unfenced`
  at `hda_logic.rs:597`, without posting a command. Later `send_verb` calls
  return `Invalid` before touching the rings (`hda_logic.rs:487`).
- `kernel/src/drivers/audio/hda.rs:579`: recovery selects identity for the
  addressed codec from its cached identity or the current partial identify.
  The mandatory `resync` at `hda.rs:587` precedes the resend at `hda.rs:591`.
  On refusal it quarantines and returns immediately (`hda.rs:588`, `hda.rs:589`);
  the former vendor-query exception is gone. Quarantine stops engines and
  records the Quarantined state (`hda.rs:672`, `hda.rs:676`).
- `kernel/src/drivers/audio/hda.rs:611`: identify starts with no known identity;
  its vendor read propagates failure at `hda.rs:612`. Only a successful vendor
  result is cached at `hda.rs:613`, before the revision read at `hda.rs:614`.
  Thus a failed first vendor query cannot proceed to revision with an unfenced
  retry's reply outstanding.

The BDL portion was already closed in relay 552 and is unchanged by this diff:
`program_stream` still accepts `FencedDmaAddr` (`hda.rs:1313`) and fences the
whole list span (`hda.rs:1318`, `hda.rs:1319`). No other checklist item is reopened.

## Reproducer rerun

Exported the exact reviewed commit's `kernel/src/drivers/audio` and
`tools/audio-hda-logic-tests` into an isolated temporary workspace, with a minimal
root manifest containing only that test crate. Production sources, model and
tests were unmodified. Ran:

```text
cargo +nightly-2026-04-16 test -p audio-hda-logic-tests --offline relay552_first_vendor_retry_leaks_into_revision -- --nocapture
```

**PASS, exit 0: 1 passed, 0 failed, 67 filtered out.** The committed regression
at `tools/audio-hda-logic-tests/src/tests.rs:1300` has three legs:

1. At `tests.rs:1309`, the original sequence still demonstrates the bug if the
   transport is used without recovery synchronization: stale vendor answer
   `0x1af40022`, deferred retry response, response count 2. The revision query
   receives `0x1af40022` instead of `0x00100101` (`tests.rs:1314`). This is the
   original reproducer's bad outcome, explicitly asserted as the negative control.
2. At `tests.rs:1319`, the same delayed-response setup with no known identity
   returns `Unfenced` from `resync` (`tests.rs:1327`), posts no new command
   (`tests.rs:1330`), and refuses both subsequent vendor and revision queries
   with `Invalid` (`tests.rs:1332`, `tests.rs:1336`).
3. At `tests.rs:1342`, recovery with a known vendor ID succeeds through the fence,
   and the revision query receives its own `0x00100101` (`tests.rs:1348`).

Also ran `cargo +nightly-2026-04-16 test -p audio-hda-logic-tests --offline`:
**PASS, exit 0: 68 passed, 0 failed; 0 doc tests.** This includes the source
integration guard `the_driver_recovers_only_through_resync` (`tests.rs:1352`)
and the prior partial-identity fence regressions.

These are host behavioral tests of the production transport and source review
of the controller's quarantine/error propagation; no guest execution is claimed.
RAG health at `127.0.0.1:8404` refused connection; used direct reads and exact
symbol searches. This RETURN is docs-only. No kernel build, QEMU, close-gate run
or disk reclaim was performed.

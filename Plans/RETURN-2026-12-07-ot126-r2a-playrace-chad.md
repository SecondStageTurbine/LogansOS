<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT126 R2A playrace review (Chad)

Reviewed `a92acdc3c..0c9bef8b9` on `claude/ot126-audio-r2a-playrace` only. The cleared R2A commit `a92acdc3c` is the base and is untouched. The diff is one commit and one file: `userland/neo-init/src/main.rs`.

The fetched `Plans/DISPATCH-2026-12-05-relay-557-audio-r2a.md` is Relay 557's earlier R2A review dispatch; it names `codex/r2a-review-janus` and `Plans/RETURN-2026-12-05-r2a-review-janus.md`, rather than this playrace review's requested branch and RETURN path. This RETURN follows the explicit playrace assignment.

## Review

1. **PASS — race exists in the cleared code.** In `a92acdc3c:userland/neo-init/src/main.rs:11967-11981`, `play_once` first reads `QUERY_COMPLETED_FRAMES` and observes fewer than `fixture::FRAMES`, then queries state. If the final period completes between those two reads, state is XRUN even though all frames are now complete and no staged frames remain. The XRUN arm calls `ACTION_START`; that restart is refused and returns error 19. This is consistent with the reported intermittent exit 19.

2. **PASS — fix handles completion at the XRUN boundary.** At `userland/neo-init/src/main.rs:11977-11989`, the XRUN arm re-reads the completed-frame count and exits the loop if all `fixture::FRAMES` completed. A true short completion still takes the bounded restart path. The change does not alter the buffer, generated audio, frame target, or repeat count; it adds no sleep or retry to mask the race. Both successful paths reach the existing STOP and close sequence at lines 12003-12009. STOP remains after the completion loop, and close remains after STOP.

3. **PASS — scope is confined.** The range changes only `userland/neo-init/src/main.rs`, inside the `audio_bringup::play_once` completion loop. No audio service or kernel file changes.

4. **PASS — scenario checks are unchanged.** The one-file diff contains only the XRUN/completed-frame handling above. It changes no scenario definitions, expected results, or assertions, and loosens no scenario check.

`git diff --check a92acdc3c 0c9bef8b9` passed. No scenario run was performed for this source review.

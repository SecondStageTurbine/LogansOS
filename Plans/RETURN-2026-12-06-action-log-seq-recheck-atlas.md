<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 588: action-log sequence re-check (Atlas)

Narrow re-check of relay 573 items 1 and 4 from `Plans/DISPATCH-2026-12-06-relays-573-575-actionlog-ot133.md`. Reviewed `claude/action-log-seq-exhausted` at `53ce918483801366b6b1fa55cfd34e1a839e62e5`, new range `ce994455..53ce9184`. References below are at that reviewed commit. RAG health at `http://127.0.0.1:8404/health` was unavailable (connection refused); read the source directly.

1. **PASS — every runtime sequence advance is checked.** `next_seq` is exactly `seq.checked_add(1)` (`userland/action-log-core/src/lib.rs:300`). `verify` calls it before changing the head, sets `broken_at = Some(head.records)` and stops on exhaustion (`:286-292`), so an ordinary record at `u64::MAX` is refused as broken in every build profile. The writer calls the same helper before encoding or updating its pending state and returns false at exhaustion (`userland/neo-init/src/desktop_session/action_log.rs:153-180`). `set_last` now delegates to `HeadTracker::set` (`:47-54`); the tracker stores the next sequence unchanged and uses a separate set flag, with no addition or subtraction on store or read (`userland/action-log-core/src/lib.rs:309-351`). The previous unchecked `next + 1` and matching `next - 1` encoding are gone.

4. **PASS — no other runtime caller has the sequence overflow.** Read the verifier, writer, tracker and their callers. Repair and truncation markers use the same checked `Pending::push_at` path; an exhausted marker or requested append returns false before the main log is written (`userland/neo-init/src/desktop_session/action_log.rs:184-185`, `:270-306`). Rotation copies the first kept record's sequence unchanged (`:199-209`), and a successful append passes `pending.next` unchanged to the tracker (`:333-334`). The runtime reader/writer/tracker contain no unchecked sequence arithmetic.

   Scope qualification: an unchecked `self.records += 1` still exists in the host scenario oracle (`tools/xtask/src/login_scenarios.rs:1444`). Its only construction starts at zero (`:1672`), followed by fixed scenario pushes and bounded loops (`:1675`, `:1796`); it neither reads a log nor accepts an externally supplied starting sequence. It cannot reproduce this exhaustion through its current callers. Thus the runtime confirmation above is not a claim that every test helper in the repository uses checked arithmetic.

The exact previous failing input is now covered: a rotation marker alone at `u64::MAX - 1`, followed by one append. `the_writer_tracks_a_head_at_the_last_sequence_number` verifies the marker, encodes the chained record, advances with `next_seq`, stores `u64::MAX` in `HeadTracker`, then verifies the resulting log and reads back the same head; the next advance returns `None` (`userland/action-log-core/src/tests.rs:367-406`). These are the WM's sequence/tracker steps, rather than a boot or file-I/O integration test. The actual writer checks the same helper and returns false on that next append (`userland/neo-init/src/desktop_session/action_log.rs:156-158`, `:304-306`).

Validation at the reviewed commit:

- `cargo test -p action-log-core`: 13 passed, including the exact tracker input and the 128-byte verifier reproducer.
- `RUSTFLAGS='-C overflow-checks=no' cargo test -p action-log-core --release`: the same 13 passed.

Docs-only RETURN; no close-gate run or disk reclaim.

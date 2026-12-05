<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 514-515: #138 (OT-125 A0a), the round-5 re-checks (2026-12-05)

- **Head:** `6c22bdcd` on `claude/ot125-a0a-actions-image-a`. **Fix range:** `e0983e23..6c22bdcd`. Full tier green
  on all 4 shards: run 47463798194. The PR body holds an audit of every send, grant and blocking receive on Arthur's
  channel in image A, each with its bound.
- Answer pass or fail with the `file:line`, and a concrete input for any fail. Push each RETURN to its branch
  (`git fetch origin && git checkout -B <branch> origin/main`).

## Section 514: Chad, the security re-check (**MODEL** Daybreak Blue, **EFFORT** medium)
Your last RETURN: `Plans/RETURN-2026-12-05-pr138-round4-security-chad.md`. Start with one line saying this is the
security read for #138.
1. **Your remaining blocker:** in image A every WM-to-Arthur reply now goes through one owed-reply path
   (`arthur_reply`), flushed by a bounded try-send while the lock is served, and `reply_send` defers to it for
   Arthur's channel, so it covers every opcode. The `donestall` leg (Arthur sends `OP_PERMISSION_DONE` and never
   takes the reply; Super+L locks and draws within the bound) shows it on both boots. Say whether any reply to Arthur
   can still block the WM.
2. **The audit's remaining blocking points**, documented as unchanged: the session-start handshake, the G/K/D handoff,
   the mailbox grant, Home's `send_intent`/resume, and `sys_wait` on Arthur's exit. For each, say: is it already on
   `main` (so #138 doesn't introduce it), and can an Arthur that stops answering use it to hold off the lock **after
   the session has started**? The PM will land #138 if none is introduced by it, and track the rest as a separate
   pre-ship blocker.
3. Nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-pr138-round5-security-chad.md` on `codex/pr138-round5-security-chad`.

## Section 515: Dexter, the diff (**MODEL** DeepSeek)
Your last RETURN: `Plans/RETURN-2026-12-05-pr138-round4-dexter.md`.
- [ ] The owed-reply path: a reply is sent exactly once, in order, never dropped silently; a reply that can't be
  delivered within the bound is recorded as undelivered; the client-table build keeps its old bound.
- [ ] The compile fix in `6c22bdcd` changes nothing else.
- [ ] Your round-4 notes are folded in. Nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-pr138-round5-dexter.md` on `codex/pr138-round5-dexter`.

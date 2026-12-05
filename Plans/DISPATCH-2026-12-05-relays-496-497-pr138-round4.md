<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 496-497: #138 (OT-125 A0a), the round-4 re-checks (2026-12-05)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

- **Head:** `e0983e23` on `claude/ot125-a0a-actions-image-a`. **Fix range:** `2cd2387a..e0983e23` (one commit;
  `2cd2387a` is the previous head `d1456dd4` after a rebase). Full tier green on all 4 shards: run 47438551001.
- **What changed:** image A's permission delivery (the reply, the picked path, the lend) is now one bounded,
  lock-serving implementation shared with the client table. A stall or a closed peer becomes a recorded refusal
  (`REFUSED_UNDELIVERED`), never the end of the session. The product kernel gains `ipc-try-send`, and the pairing
  test asserts it.

## Section 496: Dexter, the code
**MODEL** DeepSeek. Your last RETURN: `Plans/RETURN-2026-12-04-pr138-recheck-2-dexter.md`.
- [ ] **D1:** the decision bytes are pinned as literals (`b'G'`, `b'N'`, and `0x47`/`0x4e` in the mock), not the
  constants.
- [ ] **D2:** image A's grant after `G` is bounded; a peer that reads `G` and never takes the grant gets a recorded
  refusal and the WM continues. Show image A now uses the same code path the host tests cover.
- [ ] **D3:** the `holdready` leg (the request, a hold before `R`, Super+L) expects decision `N`, status 33, no cap,
  the kept cap's read failing and `DONE_LOCKED` in the chain, and can fail.
- [ ] **`ipc-try-send` in the product kernel:** what it adds to the kernel's surface, and that it is needed.
- [ ] **Nothing weakened** in the fix range.

**RETURN:** `Plans/RETURN-2026-12-05-pr138-round4-dexter.md` on `codex/pr138-round4-dexter`.

## Section 497: Chad, the security re-check
**MODEL** Daybreak Blue, **EFFORT** medium. Your last RETURN: `Plans/RETURN-2026-12-04-pr138-security-recheck-2-chad.md`.
Start it with one line saying this is the security read for #138.
1. **Your item 5, the pre-ship blocker:** an Arthur that stops receiving at any step (the reply, the picked path,
   `O`, the decision byte, the grant) can no longer delay Super+L or the idle lock past a stated bound. The
   `stallreply` leg shows the lock engage and draw while Arthur ignores the reply, and the request refused as
   undelivered after 5 s. Say what the bound is at every step, and whether anything else on the WM's loop still
   blocks on Arthur.
2. **Your item 4:** a closed or misbehaving peer ends that request, never the WM's session (no fault 35 path left).
3. **No authority leak from the new path:** a refused-as-undelivered request lends nothing, records the refusal,
   and leaves no cap behind.
4. **Nothing weakened.**

**RETURN:** `Plans/RETURN-2026-12-05-pr138-round4-security-chad.md` on `codex/pr138-round4-security-chad`.

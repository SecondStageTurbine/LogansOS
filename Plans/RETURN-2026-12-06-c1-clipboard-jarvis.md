<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Seat J C1 clipboard host half (Jarvis)

Reviewed `claude/c1-clipboard-host` commit `416275e623682e538ab2a8b9cfcbbf96ff9494b1` against `docs/THINK-2026-12-04-c1-clipboard.md`.

## Checks

- **PASS — wire layout and oracle.** `OP_CLIP_SET = 15`, `OP_CLIP_GET = 16`, the 40-byte payload, the u32 at 48, u16 kind at 52, and zero reserved fields at 54 and 56 match §3. The encoder and decoder use those offsets, and both hand-laid request fixtures match the THINK bytes: `userland/libneo/src/atrium_protocol.rs:156-159,636-647,954-968`; `tools/atrium-logic-tests/src/clipboard_kats.rs:32-60,56-82`; THINK: `docs/THINK-2026-12-04-c1-clipboard.md:101-149`.
- **PASS — status/opcode allocation.** Statuses 50-56 are assigned in the requested order; no other NMC1 opcode/status definitions or uses collide in the host source tree. Constants and request recognition are feature-gated: `userland/libneo/src/atrium_protocol.rs:156-184,210-211,783-785`.
- **PASS — feature-off behavior.** Without `atrium-clipboard`, the constants, request enum variants, decoder arms, and store module are absent; unknown opcode decoding takes the existing `BadVersion` path. The change adds no kernel files: `userland/libneo/src/lib.rs:44-45`; `userland/libneo/src/atrium_protocol.rs:156-159,210-211,783-785`; diff is limited to the eight host files named by the commit.
- **PASS — store rule order and preservation.** Set checks lock → focus → kind → size → UTF-8 before clearing or copying, and returns logged metadata for Arthur; rejected sets retain old content. Get checks lock → Arthur grant → focus → kind → empty → `max_len`, returning SIZE without truncation: `userland/libneo/src/atrium_clipboard.rs:85-109,114-133`; KATs: `tools/atrium-logic-tests/src/clipboard_kats.rs:200-267,286-315`.
- **PASS — source lifetime and trusted-view path.** The store owns its bytes and `Source` tag independent of the source client; `lend_to_view` is the separate C1-A read, refuses while locked, and returns the tag with the bytes: `userland/libneo/src/atrium_clipboard.rs:64-79,103-109,136-146`; KAT: `tools/atrium-logic-tests/src/clipboard_kats.rs:270-284`.
- **PASS — one cap allocation.** `Clipboard::new` reserves `CLIP_MAX` once; accepted sets clear and reuse the buffer. The KAT asserts capacity remains unchanged after storing exactly 65,536 bytes: `userland/libneo/src/atrium_clipboard.rs:64-79,101-102`; `tools/atrium-logic-tests/src/clipboard_kats.rs:261-267`.
- **PASS — six mutations fail their named KATs.** Reproduced M1-M6 one at a time in a disposable worktree; each failed the named tests in the recorded table: `tools/atrium-logic-tests/src/clipboard_kats.rs:6-17`. I ran the full suite on the reviewed tree: `cargo test -p atrium-logic-tests` — 178 passed, 0 failed.

## Review note

The mutation-table header's command `cargo test -p atrium-logic-tests clipboard` selects zero tests because no test name contains “clipboard.” The six mutations nevertheless failed when I reran their exact named KATs (each returned exit 101). The review dispatch file fetched as requested, `Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md`, is for Arthur-store work and names another branch and RETURN path; I followed the explicit C1 branch and RETURN path in this request.

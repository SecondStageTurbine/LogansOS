<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 669 — #178 rebase re-check (Jarvis)

**PASS** — all three requested checks. Reviewed `claude/ot133-arthur-contained`
at `7cf65695e3d4bc97c019cdd18eeca0ac41687f91`; the follow-up
`8597330ec..7cf65695e` is exactly one commit, one file, +3/-3.
Source line references below are at `7cf65695e` unless stated otherwise.

1. **PASS — `None` preserves all three bounded waits.**
   `userland/neo-init/src/desktop_session.rs:6087` constructs
   `Link::within(DISCARD_NS)`, which unconditionally returns `Bounded`
   (`:1538`), with the same single deadline shared by the name receive
   (`:6090`), READY send (`:6116`), and grant receive (`:6124`).
   `DISCARD_NS` is one second (`:4096`). The bounded retry arm (`:1562`)
   never reads `serve`: it tries the operation, returns on non-EAGAIN or
   deadline expiry, and otherwise yields. This matches the pre-OT-133
   implementation at `5b1aeaf4b:userland/neo-init/src/desktop_session.rs:1510`.
   `send` (`:1603`) and `recv_grant` (`:1618`) forward `None` to that same
   loop and retain their byte-count/handle/error results. The new EIO
   handling in `recv_grant` preserves an underlying bounded-operation EIO
   as well. No scene is served, with `arthur-contained` either on or off;
   only the separate `Served` variant can call `serve_wait` (`:1570`).

2. **PASS — no remaining missing or wrongly supplied serve argument.**
   Audited the source without evaluating cfg gates, including multiline
   method calls and qualified calls, and checked the private `Link` type's
   uses throughout neo-init. All 20 calls of these three methods are in
   `userland/neo-init/src/desktop_session.rs`:
   - Seven internal calls forward `serve` or its reborrow: `:1596`, `:1607`,
     `:1615`, `:1628`, `:1659`, `:1673`, `:1675`.
   - Seven handshake/contained-Arthur calls supply `Some(scene)` or a
     reborrow: `:1999` (keyboard-layouts), `:2037`, `:2044`, `:2129`,
     `:2297`, `:2584`, `:8296`. This retains service for Served links;
     Blocking/Bounded links ignore that argument as designed.
   - Six bounded client-table calls supply `None`: `:5746`, `:5834`,
     `:6090`, `:6116`, `:6124`, `:8340`. Their constructors are
     `Link::within` at `:5739`, `:5833`, `:6087`, `:8338`.
   The formerly missed `take` is gated by `atrium-open-with` (`:6085`),
   inside `atrium-files` (`:6058`). Feature dependencies in
   `userland/neo-init/Cargo.toml:124`, `:127`, `:130` ensure the open-with
   test enables `atrium-apps` and thus `within`; the serve parameter itself
   is unconditional (`desktop_session.rs:1519`, `:1557`, `:1603`, `:1618`).
   No feature-gated old-arity call remains in the source audit.

3. **PASS — the rebase leaves #178's own 17 commits unchanged.**
   The old series starts after `5b1aeaf4b` (parent of `a81fb9ede`), not
   after the older base quoted in the original relay 574 dispatch. Ran:

   ```text
   git range-diff 5b1aeaf4b..0e8dd2a61 0edce3809..8597330ec
   ```

   All 17 entries are `=`; none are changed, added, or dropped. In
   particular `a81fb9ede = 6b300d5f5`, `9bf3acf4c = a0bfffe76`, and
   `0e8dd2a61 = 8597330ec`. The aggregate diffs also have the identical
   stable patch ID `385baa9c22965597480f2a729fa8d91e6ad26a6f` and identical
   per-file insertion/deletion totals. This covers the Link implementation
   (`userland/neo-init/src/desktop_session.rs:1498`) and all other #178
   files, including the feature declarations (`userland/neo-init/Cargo.toml:385`).

Validation: source/call-site review, range-diff, aggregate stable patch-ID
comparison, and `git diff 8597330ec 7cf65695e --check` (clean). No build,
QEMU run, close-gate, or disk reclaim performed; this is the requested
narrow review and docs-only RETURN. RAG health at `127.0.0.1:8404` refused
the connection; used direct Git source reads and exact-symbol searches.
No failing input found within this scope.

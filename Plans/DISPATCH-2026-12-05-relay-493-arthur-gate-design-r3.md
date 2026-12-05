<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 493: Dexter, a narrow re-read of the .arthur gate design, revision 3 (2026-12-05)

**MODEL** DeepSeek. Still the security read of the design; only your three remaining items plus the new syscall.

**Read:** PR #167 at head `06f96917`: `git fetch origin claude/arthur-gate-think-r2 && git show
FETCH_HEAD:docs/THINK-2026-12-04-arthur-private-tree-gate.md`. Your last RETURN:
`Plans/RETURN-2026-12-04-arthur-gate-design-reread-dexter.md`. The seat says it checked your four code claims
before editing, and all four hold.

For each, PASS or FAIL against the revised text, with the section, and a concrete input for any fail:
1. **Your item 2, the mint (§1.2).** The cap is minted only by a new syscall, `SYS_SPAWN_ARTHUR_STORE` (a variant of
   `sys_spawn_scoped`; `ENOSYS` with the feature off). Its gate is the every-tree cap, which has no constructor but
   the root path, no DERIVE, and is refused by kind everywhere, now including `SYS_TRY_GRANT` (SystemStore's
   matching gap there gets its own commit). The inherited private scopes must name exactly one tree. Say whether any
   route still mints or obtains the cap without the session root.
2. **Your item 5, aliases (§1.1).** FAT's lookup refuses a short-name match when the entry's long name, case-folded,
   is reserved; the mount rule covers any filesystem that can alias names. Say whether another alias remains (a
   trailing dot or space, a long name that folds to the reserved name differently on FAT).
3. **Your item 9, the gate legs (§4, §6).** The control build lifts only the refusals of callers with no cap and
   keeps the bound-tree match, so the cross-account leg expects `EPERM` in both builds; a raw `SYS_READDIR` of
   `/neofs` returns the `.arthur` row.
4. **The new syscall.** `CLAUDE.md` asks that a new syscall be named and justified. Is a separate syscall the
   smallest sound way to mint this cap, or could an existing spawn variant carry it without widening any caller's
   authority? Say what its ABI review at build time must check.
5. **Your notes folded in** (the walk in the read phase before the lock; a path's tree ends at its first `.arthur`;
   the prerequisites and the Files pairing as hard build errors; Q4(a) strengthened): say if any is still wrong.

**RETURN:** `Plans/RETURN-2026-12-05-arthur-gate-design-r3-dexter.md` on `codex/arthur-gate-design-r3-dexter`
(`git fetch origin && git checkout -B codex/arthur-gate-design-r3-dexter origin/main`). Start it with one line saying
this is the security read of the design.

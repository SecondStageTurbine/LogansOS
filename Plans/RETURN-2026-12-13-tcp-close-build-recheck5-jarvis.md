<!-- SPDX-License-Identifier: CC-BY-4.0 -->
**Relay 918 — narrow TCP close build re-check — CLOSED**

Reviewed `backup/tcp-close-fin-build` at exactly `473385952`, its fetched
branch tip, and the single-commit range `340a19a0b..473385952`. Read relay
908's RETURN and all four changed files, with relevant surrounding code.
This RETURN starts from `origin/main` at `127c4a0ec`; only this file is
committed on `codex/tcp-close-build-recheck5-jarvis`.

Verdicts: **3 CLOSED; 4 CLOSED; 6 CLOSED; 10 CLOSED.** References below
are at the reviewed commit. `tcp` means `kernel/src/net/tcp.rs`, `table`
means `kernel/src/net/tcp_connections.rs`, `note` means
`docs/THINK-2026-12-07-tcp-close-fin.md`, `xtask` means
`tools/xtask/src/main.rs`, and `harness` means `kernel/src/test_harness.rs`.

**3. Terminal-transition recording — CLOSED.**

`tcp:508` now compiles `apply_event` only without `tcp-close-fin`. The
exposed setter identified in relay 908 therefore cannot bypass recording
in a feature-on build. `kernel/Cargo.toml:310` makes the feature imply
`net-socket-lineage`, also excluding the old plain-close setter at
`tcp:516`. Checked the remaining terminal writes: close/reset/deadline
use `close_and_record` (`tcp:610`, `tcp:694`, `tcp:790`, `tcp:817`);
TLS send/receive failures record before returning (`tcp:884`, `tcp:2048`);
peer RST records under the same guard (`tcp:1948`); receive completion
records TIME-WAIT or CLOSED before releasing `inner` (`tcp:2127`,
`tcp:2133`, `tcp:2137`, `tcp:2148`). The FIN-emitting orphan branch at
`tcp:714` sets an intermediate state, not a terminal one.

The universal **terminal-transition** wording at `note:457` is now true
for the reviewed feature-on source. Initial construction and C20's
intentional unrecorded retirement are not terminal transitions. C20
remains an explicit exception to a claim about *all retirement calls*.
The Unset guard still keeps the connection (`table:70`); the note now
correctly says containment is not cleanup and the count is per call
(`note:447`). This does not introduce an eventual-cleanup guarantee.
The publication wording at `note:438` now includes the original recorder's
own program order and C20, fixing relay 908's separate wording note.

**4. Private table, fixed surface, reader bodies — CLOSED.**

`tcp:33` mounts the small private module. `table:24` declares its private
static; its parent and sibling modules cannot access that static by Rust
privacy. Read the entire 130-line module. The actual mutating surface is
`insert` (`table:36`) and feature-on `retire` (`table:67`); both plain
removers have exactly the feature-off guard (`table:94`, `table:101`).
Retirement still performs identity removal and owed TIME-WAIT insertion
under one table guard (`table:75`, `table:83`), then releases the orphan
slot outside that guard (`table:88`).

The four readers do not mutate the connections table:

| Reader | Body reviewed |
|---|---|
| `get`, `table:111` | Immutable lookup and `Arc` clone; returns no table reference or guard. |
| `len`, `table:115` | Reads the count only. |
| `snapshot`, `table:121` | Iterates immutable values and collects cloned `Arc`s. |
| `round_snapshot`, `table:128` | Passes an immutable map reference and a clone-only closure to `tcp:1875`. `kernel/src/net/egress_logic.rs:92` reads a range and writes only the separate cursor (`:109`). |

Cloned sockets retain their own interior mutability; that does not expose
the map or permit table membership mutation. Cursor advancement and Arc
reference-count changes are not connections-table mutation.

`xtask:34787` compares the surface with the exact names and cfg strings
at `xtask:34828`; `xtask:34797` rejects other public item forms, and
`xtask:34802` checks other kernel Rust files for the table identifier.
The embedded whole-table-assignment/new-operation check is at
`xtask:34810`; the mixed-predicate removal check is at `xtask:34815`.
Both now differ from the required surface, addressing the two specific
relay-908 misses. The seat reports that its real plants failed; I read
the checks but did not independently execute those plants this round.

This closure uses privacy, the reviewed module bodies, and the source
check together. The source checker is a line-oriented convention check,
not a Rust parser or a proof about arbitrary future source rewrites.
As explicitly acknowledged at `note:491`, edits inside a listed reader
still require review; that review is supplied above for this commit.

**6. Test-lock inventory — CLOSED.**

`note:512` now names both `close_seam::ARMED` and `SEAM_PASSIVE` in the
standalone-lock list. Checked `tcp:1151`, `tcp:1164`, `tcp:1172` and
`tcp:1174`: ARMED is released before invoking the hook. Checked
`harness:51865`, `harness:51871`, `harness:51878`, `harness:51905`, and
`harness:51936`: passive admission finishes before SEAM_PASSIVE is taken,
and the result/reset guards end before subsequent socket work. The added
inventory accurately describes these scopes. No new lock-order edge was
introduced by moving the table; its cursor edge remains at `note:506`.

**10. Earlier closures — CLOSED within their prior scope.**

The four-file delta preserves identity-checked retirement, atomic
TIME-WAIT insertion and winner-only orphan release (`table:75`,
`table:83`, `table:88`), and admission under the same table lock
(`table:41`, `table:47`). First-record-wins remains at `tcp:764`; peer RST
still cannot overwrite an owed TIME-WAIT record (`tcp:1952`). The
publication cases remain documented at `note:423` with corrected wording
at `note:438`. Feature-off removals remain at `table:94` and `table:101`,
and feature-off completion insertion remains at `tcp:2116`.

The harness and pure close logic are unchanged in this range: relay 908's
closures for C6/C15b, state-table coverage and existing runtime-proof
limits stand (`harness:52031`, `harness:51816`, `note:463`). The required
pitfall bank and dated/licensed prior-art survey remain present and
unchanged (`note:290`, `note:314`, `note:321`). Their source-level claims
relevant to this delta agree with the checks above. No third-party code
was imported. External licence/activity claims and the explicitly
unfetched FreeBSD implementation were not revalidated in this narrow
round; the earlier verification limits remain.

**Validation and limits.** Fetched origin; read the standing dispatch,
relay 918 queue line, prior RETURN, exact delta and surrounding source.
Semantic-search health was unavailable; used direct file reads.
`git diff --check 340a19a0b 473385952` passed. This was a source review:
no Cargo tests, kernel build, source-mutation execution, QEMU, SMP run,
release run or close-gate was performed. Seat-reported plant failures
are attributed to the seat, not claimed as my execution.

Cleanup: nothing removed; no throwaway checkout, worktree, build output or test log was created for this relay.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 599 — R14 final round (Janus)

**CLOSED / PASS within the PM's final-round scope.** Reviewed
`claude/ot131-r14-pci-cmd-helpers`, delta `04e1d9072..4bfa950d9`:
only `tools/pci-write-logic-tests/src/lib.rs` changed. This closes the
relay 592 item 3 findings against the three inputs and the stated limits;
it does not claim exhaustive Rust analysis. Relay 583 items 1, 2, 4, 5 and 6
are unchanged by this delta and are not re-adjudicated. All scan references
below name that file at `4bfa950d9`.

1. **PASS — normalisation precedes matching.**
   `tools/pci-write-logic-tests/src/lib.rs:574` normalises the whole source
   before either writer or port matching. Comment and literal stripping starts
   at `:341`, integer parsing at `:435`, and whitespace/decimal normalisation
   at `:474`. The normalisation test at `:727` checks comments, ordinary/raw
   strings, a char literal, a lifetime, spacing and integer spellings.
   Identifier-separating spaces and empty literal placeholders are retained.

2. **PASS — all three prior missed inputs are controls and are detected.**
   `tools/pci-write-logic-tests/src/lib.rs:783` contains
   `pci::config_write32 /* note */ (dev, 0x04, 7)`;
   `:786` contains the multiline `Port::<u32>::new(\n0xCF8\n)` construction;
   `:791` contains `Port::<u32>::new(0x0CF8)`.
   Exact expected results at `:819`, `:821` and `:822` are respectively
   `CommandLiteral`, `RawPort` and `RawPort`. Independently scanning each
   original relay 592 input produced exactly its one expected hit.

3. **PASS — commented-out and stubbed entries are unused.**
   `tools/pci-write-logic-tests/src/lib.rs:618` and `:652` record matched
   allowlist indices from normalised source; `:708` requires every write
   and port entry to occur in those results. The control at `:828` checks
   a commented-out forwarding call and an emptied reader. Independently
   mutating the exact-head kernel snapshot reproduced both required failures:
   replacing `config_write16`'s body with its forwarding call in a comment
   plus `()` failed at `:713` with the unused `config_write16`/`offset` entry;
   replacing `config_read_u32`'s body with `{ 0 }` failed at `:719` with its
   unused port entry. Each mutation was tested separately and restored.

4. **PASS — const versus function attribution for the port inventory.**
   `tools/pci-write-logic-tests/src/lib.rs:552` identifies a const declaration
   before falling back to the preceding function; `:290` explicitly allows
   the two port constants. An independent control placed `CONFIG_ADDRESS`
   and `CONFIG_DATA` declarations after an unrelated function, then used both
   names inside `config_read_u32`. Both const entries and the reader entry
   were recorded as used, with no violations. The live inventory test passes.

5. **PASS — CF9 excluded.**
   `tools/pci-write-logic-tests/src/lib.rs:643` selects CF8 and CFC through
   CFF, excluding CF9. Independent controls accepted a reset-port CF9 use
   and rejected unlisted CF8/CFC/CFD/CFE/CFF uses, including decimal and
   padded/suffixed CF8 spellings.

**Stated limits accepted for this round.**
`tools/pci-write-logic-tests/src/lib.rs:169` explicitly disclaims indirect
writers and generated calls, runtime offsets at allowed sites, computed or
aliased ports, differently named raw writers without recognized port tokens,
assembly, ECAM and code outside the scanned tree. The introduction at `:9`
now describes a non-exhaustive regression guard. These boundaries are
consistent with text matching rather than type/dataflow analysis. No
additional completeness requirement is imposed in this final round.

Validation: archived the exact reviewed head's kernel sources and test crate
into `/tmp`, built the dependency-free host suite with `rustc --edition=2024
--test` and its snapshot `CARGO_MANIFEST_DIR`: **10/10 tests passed**.
Two additional temporary test functions independently checked the three
inputs, const/function inventory and port set: **2/2 passed**. Both independent
source mutations made the unused-entry test fail with the expected diagnostic.
No reviewed source changes are included in this RETURN.

RAG health at `http://127.0.0.1:8404/health` was unavailable (connection
refused). Docs-only RETURN; no close-gate run and no disk reclaim. Destination
is the relay 599 override: `codex/r14-final-janus`,
`Plans/RETURN-2026-12-06-r14-final-janus.md`.

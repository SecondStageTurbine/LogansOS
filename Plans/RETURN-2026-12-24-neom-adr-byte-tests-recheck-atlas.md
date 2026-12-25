<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1027

Reviewed `origin/claude/neom-adr-oracle-test-2` at `9e29531f6`, including
`9204e2a3e..9e29531f6`; the latter is the two-file narrow re-check requested.

- **(4) CLOSED —** `tools/model-logic-tests/src/lib.rs:545-559` swaps the
  tensor-count and input-count fields at header offsets `0x10` and `0x18`,
  asserts the first example's complete byte buffer is unchanged at lines
  `547-551`, and retains the second-example refusal/different-decode check at
  lines `552-559`. The node-count/io-count swap remains checked at lines
  `529-544`.
- **(5) CLOSED —** `docs/ADR-028-neom-v1-format-and-model-object.md:38-46`
  says table and data offsets are absolute, with `name_off` and `attr_off`
  relative to `string_off`; this matches the TensorEntry and NodeEntry field
  tables at lines `110-131`. The settled explanation at lines `339-348`
  closes the question and carries the qualification: the empty first-example
  heap cannot discriminate, while the second example's bytes resolve the
  string references only heap-relatively. The writer's heap-relative string
  cursors and emitted references are at `tools/neomc/src/writer.rs:192-217`
  and `:400-405,431-435`; the reader/validator uses heap-relative ranges at
  `tools/neomc/src/validator.rs:252-255,280-289,567-576`, and inspection adds
  `string_off` before `name_off` at `tools/neomc/src/inspect.rs:35-49`. No
  remaining current ADR rule says a string reference is absolute; the only
  absolute wording in the settlement paragraph is the quoted superseded
  clause.
- **(a) items 1, 2 and 3 CLOSED —** the prior passes remain true on this
  head: the second example's hand-laid header and literal bytes match,
  distinct/non-zero field reasoning is correct, and reader and writer tests
  compare independently supplied literal bytes. The relevant oracle is
  `tools/model-logic-tests/src/adr028_examples.rs:2-9,69-166`, reader checks
  are `tools/model-logic-tests/src/lib.rs:438-520`, and writer exact-byte
  checks are `tools/neomc/tests/adr028_examples.rs:33-97`.

Checks run:

- `cargo test -p model-logic-tests adr028 -- --nocapture` — 3 passed.
- `cargo test -p neomc --test adr028_examples -- --nocapture` — 2 passed.
- QEMU/build beyond these targeted host tests was not run. The semantic-search
  endpoint was unavailable, so the review used direct file reads.

It is clear for its PR.

No throwaway checkout or worktree was created. After pushing this RETURN,
`cargo clean` will remove the build output created in this worker.

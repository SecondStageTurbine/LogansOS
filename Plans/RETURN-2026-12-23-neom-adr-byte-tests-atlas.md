<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 1025

Reviewed `claude/neom-adr-oracle-test` at `f14befa47` against `origin/main`.

## Checklist

1. **PASS — second header layout and literal bytes.** The ADR lays out the
   second header at `docs/ADR-028-neom-v1-format-and-model-object.md:305-322`.
   Hand expansion in field-table order is:

   ```text
   0x00  4e 45 4f 4d                         magic "NEOM"
   0x04  01 00 00 00                         version 1
   0x08  60 00 00 00                         header_size 0x60
   0x0c  00 00 00 00                         flags 0
   0x10  03 00 00 00                         tensor_count 3
   0x14  02 00 00 00                         node_count 2
   0x18  04 00 00 00                         input_count 4
   0x1c  05 00 00 00                         output_count 5
   0x20  60 00 00 00 00 00 00 00             tensor_table_off 0x60
   0x28  80 01 00 00 00 00 00 00             node_table_off 0x180
   0x30  18 02 00 00 00 00 00 00             io_table_off 0x218
   0x38  e8 04 00 00 00 00 00 00             string_off 0x4e8
   0x40  11 00 00 00 00 00 00 00             string_len 0x11
   0x48  00 10 00 00 00 00 00 00             weight_blob_off 0x1000
   0x50  8c 00 00 00 00 00 00 00             weight_blob_len 0x8c
   0x58  8c 10 00 00 00 00 00 00             total_size 0x108c
   ```

   These bytes match the literal runs at
   `tools/model-logic-tests/src/adr028_examples.rs:78-93`, field by field and
   little-endian, including `total_size = 0x108c`. The table, node/ref, IO,
   string, and weight offsets also follow the ADR's size arithmetic at
   `docs/ADR-028-neom-v1-format-and-model-object.md:325-331`.

2. **PASS — distinct/non-zero header fields and exceptions.** The ADR names
   exactly the two exceptions at
   `docs/ADR-028-neom-v1-format-and-model-object.md:290-294`: v1 `flags` must
   be zero, and `tensor_table_off` equals `header_size` because the first table
   follows the header. Every other second-example header value is non-zero and
   distinct. The reader test asserts non-zero values and exactly one duplicate
   pair at `tools/model-logic-tests/src/lib.rs:469-482`; the literal fields are
   at `tools/model-logic-tests/src/adr028_examples.rs:78-93`.

3. **PASS — independent reader and writer assertions.** The reader asserts
   hard-coded ADR header, tensor, node, IO, weight, and name values at
   `tools/model-logic-tests/src/lib.rs:438-520`. The writer tests compare the
   complete emitted buffers against the hand-laid literal oracle with
   `first_diff` at `tools/neomc/tests/adr028_examples.rs:28-52` and
   `tools/neomc/tests/adr028_examples.rs:55-97`. The literal oracle is separate
   from both the reader and writer paths (`tools/model-logic-tests/src/adr028_examples.rs:1-9`);
   neither test derives its expected bytes from the implementation it tests.

4. **FAIL — negative swap coverage is incomplete.** The node/io offset swap
   does assert first-example byte identity at
   `tools/model-logic-tests/src/lib.rs:529-544`, and asserts that the swapped
   second example is refused or decoded differently. The tensor-count/input-
   count swap is exercised only on the second example at
   `tools/model-logic-tests/src/lib.rs:545-552`; there is no corresponding
   `assert_eq!(swapped_example_1, example_1())`. The required concrete first-
   example input would swap header offsets `0x10` and `0x18`; both values are
   `1`, so its bytes remain identical. The second-example swap is correctly
   refused or required to decode to a different header, but the first-example
   identity half of this check is absent.

5. **PASS with a qualification — string-offset reading.** The second example
   supports the field-table/implementation reading: tensor names use heap-
   relative `(0,2)`, `(2,3)`, `(5,5)` and node strings use `(10,2)`, `(12,3)`,
   `(15,2)`, as shown at
   `tools/model-logic-tests/src/adr028_examples.rs:94-100`, `:115-133`, and
   `:159-160`. Those offsets resolve inside the heap at `0x4e8` to
   `wawbcwdefgn0k=7n1`. The first example has an empty string heap and only
   zero-length string references, so its bytes are consistent with either
   absolute or heap-relative interpretation; it does not discriminate. Thus
   the bytes of example 2, and the non-contradictory bytes of example 1, support
   the relative-to-string-heap behavior used by both programs, while the ADR's
   global absolute-offset clause remains unresolved as the ADR correctly notes
   at `docs/ADR-028-neom-v1-format-and-model-object.md:336-341`.

## Commands run

- `cargo test -p model-logic-tests --lib example_ -- --nocapture`: 3 passed.
- `cargo test -p neomc -- --nocapture`: 2 ADR-028 writer tests passed; full
  package suite passed (45 tests across library, ADR-028, ISC, and KAT targets).
- No QEMU run; no kernel code was changed.

Last line cleanup: removed the temporary `seat-review` worktree and its build
output after pushing this RETURN; preserved the pre-existing unrelated
untracked cache path.

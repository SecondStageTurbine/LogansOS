// SPDX-License-Identifier: MPL-2.0
//! ADR-028's two `.neom` v1 worked examples, as literal bytes typed from the
//! ADR (`docs/ADR-028-neom-v1-format-and-model-object.md`, "Authoritative
//! worked example" and "Second worked example: every field distinct"), not
//! produced by the writer or read back by the reader. Shared by the reader's
//! host tests (this crate) and the writer's (`tools/neomc/tests`).
//!
//! Each example is a list of (file offset, literal bytes) runs over a zeroed
//! buffer of the example's `total_size`; every byte not in a run is 0.

#![allow(dead_code)]

/// Writes each run into a zeroed buffer of `total` bytes.
fn lay(total: usize, runs: &[(usize, &[u8])]) -> Vec<u8> {
    let mut bytes = vec![0u8; total];
    for &(off, run) in runs {
        bytes[off..off + run.len()].copy_from_slice(run);
    }
    bytes
}

/// Example 1, the ADR's original: one F32 scalar weight `[1.0]`, no nodes,
/// one input and one output (both value 1). Its IO entries' dtype, rank and
/// dims are not given by the ADR text; they are fixed here (and now in the
/// ADR) as F32, rank 1, dims `[1]`.
pub const EXAMPLE_1_TOTAL: usize = 0x1004;
pub fn example_1() -> Vec<u8> {
    lay(
        EXAMPLE_1_TOTAL,
        &[
            // Header.
            (0x00, &[0x4e, 0x45, 0x4f, 0x4d]),       // magic "NEOM"
            (0x04, &[0x01, 0x00, 0x00, 0x00]),       // version 1
            (0x08, &[0x60, 0x00, 0x00, 0x00]),       // header_size 96
            (0x0C, &[0x00, 0x00, 0x00, 0x00]),       // flags 0
            (0x10, &[0x01, 0x00, 0x00, 0x00]),       // tensor_count 1
            (0x14, &[0x00, 0x00, 0x00, 0x00]),       // node_count 0
            (0x18, &[0x01, 0x00, 0x00, 0x00]),       // input_count 1
            (0x1C, &[0x01, 0x00, 0x00, 0x00]),       // output_count 1
            (0x20, &[0x60, 0, 0, 0, 0, 0, 0, 0]),    // tensor_table_off 0x60
            (0x28, &[0xC0, 0, 0, 0, 0, 0, 0, 0]),    // node_table_off 0xC0
            (0x30, &[0xC0, 0, 0, 0, 0, 0, 0, 0]),    // io_table_off 0xC0
            (0x38, &[0x60, 0x01, 0, 0, 0, 0, 0, 0]), // string_off 0x160
            (0x40, &[0, 0, 0, 0, 0, 0, 0, 0]),       // string_len 0
            (0x48, &[0x00, 0x10, 0, 0, 0, 0, 0, 0]), // weight_blob_off 0x1000
            (0x50, &[0x04, 0, 0, 0, 0, 0, 0, 0]),    // weight_blob_len 4
            (0x58, &[0x04, 0x10, 0, 0, 0, 0, 0, 0]), // total_size 0x1004
            // TensorEntry[0] at 0x60: dtype F32 (0), rank 1, dims [1],
            // weight_off 0x1000 (absolute), weight_len 4, name (0, 0).
            (0x64, &[0x01, 0x00, 0x00, 0x00]),
            (0x68, &[0x01, 0, 0, 0, 0, 0, 0, 0]),
            (0xA8, &[0x00, 0x10, 0, 0, 0, 0, 0, 0]),
            (0xB0, &[0x04, 0, 0, 0, 0, 0, 0, 0]),
            // IoEntry[0] at 0xC0: value 1, F32, rank 1, input, dims [1].
            (0xC0, &[0x01, 0x00, 0x00, 0x00]),
            (0xC8, &[0x01, 0x00, 0x00, 0x00]),
            (0xD0, &[0x01, 0, 0, 0, 0, 0, 0, 0]),
            // IoEntry[1] at 0x110: value 1, F32, rank 1, output, dims [1].
            (0x110, &[0x01, 0x00, 0x00, 0x00]),
            (0x118, &[0x01, 0x00, 0x00, 0x00]),
            (0x11C, &[0x01, 0x00, 0x00, 0x00]),
            (0x120, &[0x01, 0, 0, 0, 0, 0, 0, 0]),
            // Weight blob: f32 1.0.
            (0x1000, &[0x00, 0x00, 0x80, 0x3F]),
        ],
    )
}

/// Example 2: every header field distinct and non-zero, except `flags` (0 in
/// v1) and `tensor_table_off`, which equals `header_size` because the first
/// table starts right after the header.
pub const EXAMPLE_2_TOTAL: usize = 0x108C;
pub fn example_2() -> Vec<u8> {
    lay(
        EXAMPLE_2_TOTAL,
        &[
            // Header.
            (0x00, &[0x4e, 0x45, 0x4f, 0x4d]),       // magic "NEOM"
            (0x04, &[0x01, 0x00, 0x00, 0x00]),       // version 1
            (0x08, &[0x60, 0x00, 0x00, 0x00]),       // header_size 96
            (0x0C, &[0x00, 0x00, 0x00, 0x00]),       // flags 0
            (0x10, &[0x03, 0x00, 0x00, 0x00]),       // tensor_count 3
            (0x14, &[0x02, 0x00, 0x00, 0x00]),       // node_count 2
            (0x18, &[0x04, 0x00, 0x00, 0x00]),       // input_count 4
            (0x1C, &[0x05, 0x00, 0x00, 0x00]),       // output_count 5
            (0x20, &[0x60, 0, 0, 0, 0, 0, 0, 0]),    // tensor_table_off 0x60
            (0x28, &[0x80, 0x01, 0, 0, 0, 0, 0, 0]), // node_table_off 0x180
            (0x30, &[0x18, 0x02, 0, 0, 0, 0, 0, 0]), // io_table_off 0x218
            (0x38, &[0xE8, 0x04, 0, 0, 0, 0, 0, 0]), // string_off 0x4E8
            (0x40, &[0x11, 0, 0, 0, 0, 0, 0, 0]),    // string_len 17
            (0x48, &[0x00, 0x10, 0, 0, 0, 0, 0, 0]), // weight_blob_off 0x1000
            (0x50, &[0x8C, 0, 0, 0, 0, 0, 0, 0]),    // weight_blob_len 0x8C
            (0x58, &[0x8C, 0x10, 0, 0, 0, 0, 0, 0]), // total_size 0x108C
            // TensorEntry[0] at 0x60: I32 (3), rank 1, dims [1],
            // weight_off 0x1000, len 4, name "wa" (heap 0, 2).
            (0x60, &[0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00]),
            (0x68, &[0x01, 0, 0, 0, 0, 0, 0, 0]),
            (0xA8, &[0x00, 0x10, 0, 0, 0, 0, 0, 0]),
            (0xB0, &[0x04, 0, 0, 0, 0, 0, 0, 0]),
            (0xB8, &[0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00]),
            // TensorEntry[1] at 0xC0: I32, rank 1, dims [2],
            // weight_off 0x1040, len 8, name "wbc" (heap 2, 3).
            (0xC0, &[0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00]),
            (0xC8, &[0x02, 0, 0, 0, 0, 0, 0, 0]),
            (0x108, &[0x40, 0x10, 0, 0, 0, 0, 0, 0]),
            (0x110, &[0x08, 0, 0, 0, 0, 0, 0, 0]),
            (0x118, &[0x02, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00]),
            // TensorEntry[2] at 0x120: I32, rank 1, dims [3],
            // weight_off 0x1080, len 12, name "wdefg" (heap 5, 5).
            (0x120, &[0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00]),
            (0x128, &[0x03, 0, 0, 0, 0, 0, 0, 0]),
            (0x168, &[0x80, 0x10, 0, 0, 0, 0, 0, 0]),
            (0x170, &[0x0C, 0, 0, 0, 0, 0, 0, 0]),
            (0x178, &[0x05, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00]),
            // NodeEntry[0] at 0x180: Add (1), 3 in, 2 out, inputs at 0x1E0,
            // outputs at 0x200, attr "k=7" (heap 12, 3), name "n0" (heap 10, 2).
            (
                0x180,
                &[
                    0x01, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0xE0,
                    0x01, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x0C, 0x00, 0x00, 0x00, 0x03, 0x00,
                    0x00, 0x00, 0x0A, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00,
                ],
            ),
            // NodeEntry[1] at 0x1B0: Mul (2), 5 in, 3 out, inputs at 0x1EC,
            // outputs at 0x208, attr empty (heap 17, 0), name "n1" (heap 15, 2).
            (
                0x1B0,
                &[
                    0x02, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0xEC,
                    0x01, 0x00, 0x00, 0x08, 0x02, 0x00, 0x00, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x0F, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00,
                ],
            ),
            // Value refs at 0x1E0: inputs [0,3,4] [1,2,5,6,7], then outputs
            // at 0x200: [7,8] [9,10,11].
            (
                0x1E0,
                &[
                    0, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 5, 0, 0, 0, 6, 0,
                    0, 0, 7, 0, 0, 0,
                ],
            ),
            (
                0x200,
                &[7, 0, 0, 0, 8, 0, 0, 0, 9, 0, 0, 0, 10, 0, 0, 0, 11, 0, 0, 0],
            ),
            // IoEntry[0..4] (inputs, values 3..=6) and [4..9] (outputs,
            // values 7..=11), 80 bytes each from 0x218: I32, rank 1, dims [1].
            (0x218, &[3, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1]),
            (0x268, &[4, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1]),
            (0x2B8, &[5, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1]),
            (0x308, &[6, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1]),
            (0x358, &[7, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]),
            (0x3A8, &[8, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]),
            (0x3F8, &[9, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]),
            (0x448, &[10, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]),
            (0x498, &[11, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]),
            // String heap at 0x4E8: "wawbcwdefgn0k=7n1".
            (0x4E8, b"wawbcwdefgn0k=7n1"),
            // Weights: i32 [1] at 0x1000, [2,3] at 0x1040, [4,5,6] at 0x1080.
            (0x1000, &[1, 0, 0, 0]),
            (0x1040, &[2, 0, 0, 0, 3, 0, 0, 0]),
            (0x1080, &[4, 0, 0, 0, 5, 0, 0, 0, 6, 0, 0, 0]),
        ],
    )
}

// SPDX-License-Identifier: MPL-2.0
//! The writer against ADR-028's two worked examples: given each example's
//! contents, it must emit exactly the ADR's literal bytes (laid out by hand
//! in `tools/model-logic-tests/src/adr028_examples.rs`, not by the writer).

#[path = "../../model-logic-tests/src/adr028_examples.rs"]
mod examples;

use neomc::format::{Dtype, OpCode};
use neomc::writer::{IoSpec, NeomBuilder, NodeSpec, TensorSpec};

fn dims(n: u64) -> [u64; 8] {
    let mut d = [0; 8];
    d[0] = n;
    d
}

fn io(value_index: u32, dtype: Dtype, is_output: bool) -> IoSpec {
    IoSpec {
        value_index,
        dtype,
        dims: dims(1),
        rank: 1,
        is_output,
    }
}

/// The first offset where two buffers differ, for a readable failure.
fn first_diff(a: &[u8], b: &[u8]) -> Option<usize> {
    (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i))
}

#[test]
fn writer_emits_example_1() {
    let bytes = NeomBuilder::new()
        .add_tensor(TensorSpec {
            name: String::new(),
            dtype: Dtype::F32,
            dims: dims(1),
            rank: 1,
            data: 1.0f32.to_le_bytes().to_vec(),
        })
        .add_input(io(1, Dtype::F32, false))
        .add_output(io(1, Dtype::F32, true))
        .build()
        .expect("example 1 builds");
    let want = examples::example_1();
    assert_eq!(
        first_diff(&bytes, &want),
        None,
        "writer differs from ADR example 1"
    );
}

#[test]
fn writer_emits_example_2() {
    let tensor = |name: &str, n: u64, first: i32| TensorSpec {
        name: name.to_string(),
        dtype: Dtype::I32,
        dims: dims(n),
        rank: 1,
        data: (0..n as i32)
            .flat_map(|i| (first + i).to_le_bytes())
            .collect(),
    };
    let mut builder = NeomBuilder::new()
        .add_tensor(tensor("wa", 1, 1))
        .add_tensor(tensor("wbc", 2, 2))
        .add_tensor(tensor("wdefg", 3, 4))
        .add_node(NodeSpec {
            name: "n0".into(),
            op: OpCode::Add,
            inputs: vec![0, 3, 4],
            outputs: vec![7, 8],
            attrs: "k=7".into(),
        })
        .add_node(NodeSpec {
            name: "n1".into(),
            op: OpCode::Mul,
            inputs: vec![1, 2, 5, 6, 7],
            outputs: vec![9, 10, 11],
            attrs: String::new(),
        });
    for v in 3..=6 {
        builder = builder.add_input(io(v, Dtype::I32, false));
    }
    for v in 7..=11 {
        builder = builder.add_output(io(v, Dtype::I32, true));
    }
    let bytes = builder.build().expect("example 2 builds");
    let want = examples::example_2();
    assert_eq!(
        first_diff(&bytes, &want),
        None,
        "writer differs from ADR example 2"
    );
}

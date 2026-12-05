// SPDX-License-Identifier: MPL-2.0
//! Fixture loading and the test random sources.

use std::path::PathBuf;

use pq_core::mldsa87::StackBounds;
use pq_core::{Entropy, EntropyError};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// SHA-256 of each fixture file, as `third_party/acvp-vectors/extract.py`
/// printed it. A fixture that changes fails here before any case runs.
const FIXTURE_SHA256: [(&str, &str); 7] = [
    (
        "ML-KEM-keyGen-FIPS203",
        "e1fe27f160843b54c2411db669c333e913f8d0f8313cffe19f210d5b9ac8f3cb",
    ),
    (
        "ML-KEM-encapDecap-FIPS203",
        "b62c14fe2c1aae662ac7dc7cbc6322c95ba0b95f7ef1e27160495ceda8d2dd2f",
    ),
    (
        "ML-KEM-encapDecap-FIPS203-tr1",
        "43e3f0c284da27749242957417720259dbc1a479c0ac52e61083b4f84226273f",
    ),
    (
        "ML-DSA-keyGen-FIPS204",
        "9af3ba9b42843aa5b77c2f9fc07f245746dad23e653bbfc4bfdd457f794140af",
    ),
    (
        "ML-DSA-sigGen-FIPS204",
        "bfde6e18726850ee1e123ce8870fe53998d8b3edbabf582ac1eb54da7f253723",
    ),
    (
        "ML-DSA-sigGen-FIPS204-tr1",
        "9601947885e98cc8471db56aa12913109b816484cf61650a6b2a0ab409786811",
    ),
    (
        "ML-DSA-sigVer-FIPS204",
        "0e25b97cce4fa766412099dcb625f10d7ced11fa2dba58e7f03bdfb77e677285",
    ),
];

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Load one fixture file, after checking its pinned hash.
pub fn fixture(name: &str) -> Value {
    let want = FIXTURE_SHA256
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("no pinned hash for fixture {name}"))
        .1;
    let path = repo_root().join(format!("third_party/acvp-vectors/{name}.json"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let got = hex(&Sha256::digest(&bytes));
    assert_eq!(
        got, want,
        "fixture {name} does not match its pinned SHA-256"
    );
    serde_json::from_slice(&bytes).expect("fixture is JSON")
}

/// The one group with this `tgId`. Panics if the fixture has none, so a test
/// can't pass by iterating nothing.
pub fn group(doc: &Value, tg_id: u64) -> &Value {
    doc["testGroups"]
        .as_array()
        .expect("testGroups")
        .iter()
        .find(|g| g["tgId"].as_u64() == Some(tg_id))
        .unwrap_or_else(|| panic!("no test group {tg_id}"))
}

/// The group's cases, checked against the count the plan pinned.
pub fn cases(group: &Value, expected: usize) -> &Vec<Value> {
    let tests = group["tests"].as_array().expect("tests");
    assert_eq!(tests.len(), expected, "group {}: case count", group["tgId"]);
    tests
}

pub fn field(case: &Value, name: &str) -> Vec<u8> {
    let text = case[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {}: no field {name}", case["tcId"]));
    unhex(text)
}

pub fn array<const N: usize>(case: &Value, name: &str) -> [u8; N] {
    field(case, name)
        .try_into()
        .unwrap_or_else(|v: Vec<u8>| panic!("{name}: {} bytes, expected {N}", v.len()))
}

pub fn passed(case: &Value) -> bool {
    case["testPassed"].as_bool().expect("testPassed")
}

pub fn unhex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2), "odd-length hex");
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex digit"))
        .collect()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A source that hands out exactly the given bytes, in order, and fails once
/// they run out. `calls` and `taken` let a test check what was drawn.
pub struct Fixed {
    bytes: Vec<u8>,
    pub taken: usize,
    pub calls: usize,
}

impl Fixed {
    pub fn new(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.to_vec(),
            taken: 0,
            calls: 0,
        }
    }

    pub fn exhausted(&self) -> bool {
        self.taken == self.bytes.len()
    }
}

impl Entropy for Fixed {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        self.calls += 1;
        let end = self.taken + out.len();
        if end > self.bytes.len() {
            return Err(EntropyError);
        }
        out.copy_from_slice(&self.bytes[self.taken..end]);
        self.taken = end;
        Ok(())
    }
}

/// A small deterministic generator for test inputs (SplitMix64). It is not a
/// cryptographic source and nothing outside the tests uses it.
pub struct TestRng(pub u64);

impl TestRng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let mut out = [0u8; N];
        self.fill_slice(&mut out);
        out
    }

    pub fn vec(&mut self, len: usize) -> Vec<u8> {
        let mut out = vec![0u8; len];
        self.fill_slice(&mut out);
        out
    }

    fn fill_slice(&mut self, out: &mut [u8]) {
        for chunk in out.chunks_mut(8) {
            let word = self.next().to_le_bytes();
            chunk.copy_from_slice(&word[..chunk.len()]);
        }
    }
}

impl Entropy for TestRng {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        self.fill_slice(out);
        Ok(())
    }
}

const BIG_STACK: usize = 16 << 20;

thread_local! {
    static STACK: std::cell::Cell<Option<StackBounds>> = const { std::cell::Cell::new(None) };
}

/// The bounds of the current test thread's stack. Only threads started by
/// [`big_stack`] have them.
pub fn stack() -> StackBounds {
    STACK
        .get()
        .expect("an ML-DSA test must run inside big_stack")
}

/// Record the bounds of a thread a test created itself.
pub fn set_stack(bounds: StackBounds) {
    STACK.set(Some(bounds));
}

/// Run `f` on a thread with a stack large enough for ML-DSA-87 in an
/// unoptimised test build, and record that thread's stack bounds.
pub fn big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(BIG_STACK)
        .spawn(move || {
            // The thread was just created with BIG_STACK bytes; leave a
            // margin for what the runtime used before this frame.
            STACK.set(Some(StackBounds::with_remaining(BIG_STACK - 64 * 1024)));
            f()
        })
        .expect("spawn")
        .join()
        .expect("the test thread panicked")
}

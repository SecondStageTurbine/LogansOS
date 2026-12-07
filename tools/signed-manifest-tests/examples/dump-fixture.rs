// SPDX-License-Identifier: MPL-2.0
//! Writes the fixture's signed objects to a directory, for measurements
//! made outside the workspace (rung 2b.0's stack probe).
use signed_manifest_tests::oracle;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a directory"));
    let write = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).expect(name);
    write("root_v1.bin", &oracle::root_v1_object());
    write("rotation_v2.bin", &oracle::root_v2_rotation());
    write("release.bin", &oracle::release_object());
    write("kernel.bin", oracle::KERNEL);
}

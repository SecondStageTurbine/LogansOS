// SPDX-License-Identifier: MPL-2.0
//! OT-127 I3b-1: `SYS_INSPECT`'s byte oracle, versions 1 and 2, for one
//! example process, checked at compile time: a layout that drifts from the
//! bytes below fails the build. The expected bytes are laid out by hand, as
//! in `docs/THINK-2026-12-13-interface-i3b-presence-live.md` §2.1a, never
//! derived from the structs under test (the format rule). The kernel's
//! `ProcessSnapshotV2` carries the same oracle.

use super::{
    INFER_PHASE_DECODE, PROCESS_SNAPSHOT_NAME_LEN, PROCESS_SNAPSHOT_V1_VERSION,
    PROCESS_SNAPSHOT_V2_VERSION, ProcessSnapshotV1, ProcessSnapshotV2,
};

/// The example process: state 1, pid 7, exit 0, 2 threads, 9 handles, 3
/// channel handles, 0 network handles, named `arthur`.
const fn example_v1(version: u32) -> ProcessSnapshotV1 {
    let mut name = [0u8; PROCESS_SNAPSHOT_NAME_LEN];
    let arthur = b"arthur";
    let mut i = 0;
    while i < arthur.len() {
        name[i] = arthur[i];
        i += 1;
    }
    ProcessSnapshotV1 {
        version,
        state: 1,
        pid: 7,
        exit_code: 0,
        thread_count: 2,
        handle_count: 9,
        channel_handle_count: 3,
        network_handle_count: 0,
        name_len: 6,
        name,
    }
}

#[rustfmt::skip]
const V1_BYTES: [u8; 68] = [
    // 00: version=1 state=1 pid=7 exit=0
    0x01, 0x00, 0x00, 0x00,  0x01, 0x00, 0x00, 0x00,  0x07, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 10: threads=2 handles=9 channels=3 network=0
    0x02, 0x00, 0x00, 0x00,  0x09, 0x00, 0x00, 0x00,  0x03, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 20: name_len=6, name "arth" "ur" then zeros
    0x06, 0x00, 0x00, 0x00,  0x61, 0x72, 0x74, 0x68,  0x75, 0x72, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 30: name (zeros)
    0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 40: name (zeros); end at 68
    0x00, 0x00, 0x00, 0x00,
];

#[rustfmt::skip]
const V2_BYTES: [u8; 88] = [
    // 00: version=2 state=1 pid=7 exit=0
    0x02, 0x00, 0x00, 0x00,  0x01, 0x00, 0x00, 0x00,  0x07, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 10: threads=2 handles=9 channels=3 network=0
    0x02, 0x00, 0x00, 0x00,  0x09, 0x00, 0x00, 0x00,  0x03, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 20: name_len=6, name "arth" "ur" then zeros
    0x06, 0x00, 0x00, 0x00,  0x61, 0x72, 0x74, 0x68,  0x75, 0x72, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 30: name (zeros)
    0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 40: name end | _align=0 | decoded = 0x0102030405060708, little-endian
    0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  0x08, 0x07, 0x06, 0x05,  0x04, 0x03, 0x02, 0x01,
    // 50: infer_phase=2 (decode) | _pad=0; end at 88
    0x02, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
];

const fn same<const N: usize>(a: &[u8; N], b: &[u8; N]) -> bool {
    let mut i = 0;
    while i < N {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

const _: () = {
    // SAFETY: both structs are `repr(C)` with every byte a named field (no
    // padding; their size and offset asserts in lib.rs), so each is exactly
    // its byte array.
    let v1: [u8; 68] = unsafe { core::mem::transmute(example_v1(PROCESS_SNAPSHOT_V1_VERSION)) };
    assert!(
        same(&v1, &V1_BYTES),
        "SYS_INSPECT v1 drifted from its byte oracle"
    );
    let v2: [u8; 88] = unsafe {
        core::mem::transmute(ProcessSnapshotV2 {
            v1: example_v1(PROCESS_SNAPSHOT_V2_VERSION),
            _align: 0,
            decoded: 0x0102_0304_0506_0708,
            infer_phase: INFER_PHASE_DECODE,
            _pad: 0,
        })
    };
    assert!(
        same(&v2, &V2_BYTES),
        "SYS_INSPECT v2 drifted from its byte oracle"
    );
};

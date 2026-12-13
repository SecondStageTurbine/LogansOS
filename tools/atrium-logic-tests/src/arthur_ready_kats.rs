// SPDX-License-Identifier: MPL-2.0
//! OT-133: the model-load bound's KAT and the `G` byte oracle. The values
//! are the THINK's table (`docs/THINK-2026-12-05-ot133-arthur-contained.md`
//! §2), worked by hand, not computed from the function under test.

use super::arthur_ready::{
    FLOOR_NS, MODEL_BYTES_MAX, NS_PER_MIB, UNREPORTED_MODEL_BYTES, decode_ready, encode_ready,
    load_bound_ns, ready_bound_ns,
};

#[test]
fn the_constants_are_the_think_s() {
    assert_eq!(FLOOR_NS, 120_000_000_000);
    assert_eq!(NS_PER_MIB, 250_000_000);
    assert_eq!(MODEL_BYTES_MAX, 68_719_476_736);
    assert_eq!(UNREPORTED_MODEL_BYTES, 4_294_967_296);
}

#[test]
fn a_bare_g_is_bounded_as_a_4_gib_model() {
    assert_eq!(ready_bound_ns(None), 1_144_000_000_000);
    // Relay 978 item 6: a reported 0 is no size, so the bare G's bound, not
    // the floor; the smallest real size gets the floor plus one MiB's 0.25 s.
    assert_eq!(ready_bound_ns(Some(0)), 1_144_000_000_000);
    assert_eq!(ready_bound_ns(Some(1)), 120_250_000_000);
    assert_eq!(ready_bound_ns(Some(531_000_000)), 246_750_000_000);
}

#[test]
fn the_bound_matches_the_table() {
    let table: [(u64, u64); 8] = [
        (0, 120_000_000_000),
        (1, 120_250_000_000),
        (1_048_576, 120_250_000_000),
        (1_048_577, 120_500_000_000),
        (531_000_000, 246_750_000_000),
        (4_294_967_296, 1_144_000_000_000),
        (68_719_476_736, 16_504_000_000_000),
        (u64::MAX, 16_504_000_000_000),
    ];
    for (size, bound) in table {
        assert_eq!(load_bound_ns(size), bound, "size {size}");
    }
}

#[test]
fn the_bound_never_shrinks_as_the_model_grows() {
    let mut last = 0;
    for size in (0..=(70u64 << 30)).step_by(1 << 28) {
        let bound = load_bound_ns(size);
        assert!(bound >= last, "size {size}");
        last = bound;
    }
}

#[test]
fn g_bytes_are_hand_laid() {
    // 531 000 000 = 0x1FA6_6AC0.
    assert_eq!(
        encode_ready(531_000_000),
        [0x47, 0xC0, 0x6A, 0xA6, 0x1F, 0x00, 0x00, 0x00, 0x00]
    );
    assert_eq!(
        decode_ready(&[0x47, 0xC0, 0x6A, 0xA6, 0x1F, 0x00, 0x00, 0x00, 0x00]),
        Some(Some(531_000_000))
    );
    assert_eq!(
        encode_ready(u64::MAX),
        [0x47, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]
    );
}

#[test]
fn a_bare_g_reports_no_size_and_others_are_not_a_g() {
    assert_eq!(decode_ready(&[0x47]), Some(None));
    assert_eq!(decode_ready(&[0x47, 0, 0, 0, 0, 0, 0, 0, 0]), Some(Some(0)));
    assert_eq!(decode_ready(&[]), None);
    assert_eq!(decode_ready(&[0x4D]), None);
    // A size of the wrong length isn't a G.
    assert_eq!(decode_ready(&[0x47, 0x01]), None);
    assert_eq!(decode_ready(&[0x47, 0, 0, 0, 0, 0, 0, 0, 0, 0]), None);
    assert_eq!(decode_ready(&[0x4D, 0, 0, 0, 0, 0, 0, 0, 0]), None);
}

/// OT-133 (a): the product Arthur's sized `G` for his pinned boot module. The
/// expected size is the model-pin workflow's measurement, written here by
/// hand (669,799,936 B), not read from the constant under test.
#[test]
fn the_pinned_boot_module_reports_its_pinned_size() {
    use super::arthur_ready::pinned_model_bytes;
    use super::boot_model_logic::QWEN25_05B_BYTES;
    assert_eq!(
        pinned_model_bytes("/boot/models/model-qwen2.5-0.5b.neom"),
        Some(669_799_936)
    );
    assert_eq!(QWEN25_05B_BYTES, 669_799_936);
    // The WM's bound for it: 120 s + 639 MiB x 0.25 s = 279.75 s.
    assert_eq!(ready_bound_ns(Some(669_799_936)), 279_750_000_000);
}

#[test]
fn any_other_path_has_no_pinned_size() {
    use super::arthur_ready::pinned_model_bytes;
    for path in [
        "/neofs/model-qwen2.5-0.5b.neom",
        "/boot/models/kv-persist-kat.neom",
        "/boot/models/model-qwen2.5-1.5b.neom",
        "/boot/models/",
        "/boot/models/sub/model-qwen2.5-0.5b.neom",
        "/boot/vocab/model-qwen2.5-0.5b.vocab",
        "model-qwen2.5-0.5b.neom",
    ] {
        assert_eq!(pinned_model_bytes(path), None, "{path}");
    }
}

// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/net/dns_name_logic.rs`. Every packet below is laid
//! out by hand from RFC 1035 §3.1 and §4.1.4, independent of `encode_name`.

use crate::dns_name_logic::{
    MAX_NAME_LEN, MAX_POINTER_HOPS, NameError, encode_name, read_name, validate_name,
};

/// `n` one-byte labels "a", then the root: [1,'a'] × n, 0.
fn labels(n: usize) -> Vec<u8> {
    let mut v = Vec::new();
    for _ in 0..n {
        v.extend_from_slice(&[1, b'a']);
    }
    v.push(0);
    v
}

fn dotted(n: usize) -> String {
    vec!["a"; n].join(".")
}

#[test]
fn plain_name_decodes_and_reports_its_end() {
    let p = [
        3, b'w', b'w', b'w', 7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 0, 0xff,
    ];
    assert_eq!(read_name(&p, 0), Ok((String::from("www.example"), 13)));
}

/// The defect S3 fixes: 16 labels used to exhaust the 16-slot loop guard.
#[test]
fn sixteen_and_more_labels_decode() {
    for n in [15, 16, 17, 64, 127] {
        let p = labels(n);
        assert_eq!(read_name(&p, 0), Ok((dotted(n), p.len())), "{n} labels");
    }
}

/// 127 one-byte labels is 253 bytes of text, the RFC maximum; 128 is 255.
#[test]
fn text_length_is_bounded_at_253() {
    assert_eq!(dotted(127).len(), MAX_NAME_LEN);
    assert_eq!(read_name(&labels(128), 0), Err(NameError::Invalid));
    // 63-byte labels: 3 of them plus dots is 191; a 4th makes 255.
    let mut p = Vec::new();
    for _ in 0..4 {
        p.push(63);
        p.extend_from_slice(&[b'b'; 63]);
    }
    p.push(0);
    assert_eq!(read_name(&p, 0), Err(NameError::Invalid));
}

#[test]
fn compressed_name_follows_the_pointer_and_ends_after_it() {
    // offset 0: "example" root; offset 9: "www" + pointer to 0.
    let p = [
        7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 0, 3, b'w', b'w', b'w', 0xc0, 0x00, 0xee,
    ];
    assert_eq!(read_name(&p, 9), Ok((String::from("www.example"), 15)));
}

#[test]
fn self_pointer_and_two_pointer_loop_are_refused() {
    assert_eq!(read_name(&[0xc0, 0x00], 0), Err(NameError::Invalid));
    // 0 -> 2 -> 0
    assert_eq!(
        read_name(&[0xc0, 0x02, 0xc0, 0x00], 0),
        Err(NameError::Invalid)
    );
}

/// A chain of exactly MAX_POINTER_HOPS distinct pointers ending in a label
/// decodes; one more hop is refused.
#[test]
fn pointer_hops_are_bounded_separately_from_labels() {
    fn chain(hops: usize) -> Vec<u8> {
        // pointers at 0, 2, 4, ...; pointer i targets i+1; then "a" root.
        let mut p = Vec::new();
        for i in 0..hops {
            p.extend_from_slice(&[0xc0, ((i + 1) * 2) as u8]);
        }
        p.extend_from_slice(&[1, b'a', 0]);
        p
    }
    assert_eq!(
        read_name(&chain(MAX_POINTER_HOPS), 0),
        Ok((String::from("a"), 2))
    );
    assert_eq!(
        read_name(&chain(MAX_POINTER_HOPS + 1), 0),
        Err(NameError::Invalid)
    );
}

#[test]
fn malformed_inputs_are_refused() {
    let cases: &[(&[u8], &str)] = &[
        (&[], "empty"),
        (&[0], "root only: an empty name"),
        (&[3, b'a', b'b'], "label runs past the end"),
        (&[1, b'a'], "no terminator"),
        (&[64], "label length 64"),
        (&[0x40, 0], "reserved 01 length bits"),
        (&[0x80, 0], "reserved 10 length bits"),
        (&[0xc0], "pointer cut short"),
        (&[0xc0, 0x05], "pointer past the end"),
        (&[2, 0xff, 0xfe, 0], "label not UTF-8"),
        (&[1, 0, 0], "NUL inside a label"),
    ];
    for (p, why) in cases {
        assert_eq!(read_name(p, 0), Err(NameError::Invalid), "{why}");
    }
}

#[test]
fn encode_is_the_hand_laid_wire_form_and_round_trips() {
    let mut out = [0u8; 32];
    let end = encode_name("www.example", &mut out, 0).unwrap();
    assert_eq!(
        &out[..end],
        &[
            3, b'w', b'w', b'w', 7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 0
        ]
    );
    assert_eq!(
        read_name(&out[..end], 0),
        Ok((String::from("www.example"), end))
    );
    let mut tiny = [0u8; 4];
    assert_eq!(
        encode_name("www.example", &mut tiny, 0),
        Err(NameError::BufferTooSmall)
    );
    assert_eq!(validate_name("a..b"), Err(NameError::Invalid));
    assert_eq!(validate_name(&dotted(127)), Ok(()));
}

/// Deterministic mutation sweep: every byte of a compressed sample set to
/// every value must return, never panic or loop.
#[test]
fn mutation_sweep_never_panics() {
    let base = [
        7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 0, 3, b'w', b'w', b'w', 0xc0, 0x00,
    ];
    for i in 0..base.len() {
        for v in 0..=255u8 {
            let mut p = base;
            p[i] = v;
            let _ = read_name(&p, 9);
            let _ = read_name(&p, 0);
        }
    }
}

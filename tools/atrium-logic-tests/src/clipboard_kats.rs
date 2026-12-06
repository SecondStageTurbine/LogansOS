// SPDX-License-Identifier: MPL-2.0
//! OT-88 C1 (`docs/THINK-2026-12-04-c1-clipboard.md`): the clipboard's
//! opcodes against the THINK's hand-laid bytes (§3), independent of the
//! encoder and the decoder, and the store's rule table (§2.1, §4, §5).
//!
//! **Mutations** (each made by hand, one at a time, then, from the
//! repository root, `cargo test -p atrium-logic-tests clipboard_kats::`,
//! which runs these 9 KATs and no others: if it reports 0 run, the filter
//! missed; each mutation fails exactly the KATs named, as run at the commit
//! that added this table):
//!
//! | # | Change | Fails |
//! |---|---|---|
//! | M1 | `atrium_clipboard.rs` `get`: the Arthur check before the lock check | `a_refusal_names_the_first_rule_broken`, `the_lock_refuses_everyone_and_keeps_the_content` |
//! | M2 | `get`: the Arthur check dropped | `a_refusal_names_the_first_rule_broken`, `arthur_sets_when_focused_and_never_reads_here` |
//! | M3 | `set`: `self.bytes.clear()` moved before the checks | `a_background_client_can_neither_set_nor_get`, `a_bad_set_is_refused_whole_and_the_old_content_stays`, `arthur_sets_when_focused_and_never_reads_here`, `the_lock_refuses_everyone_and_keeps_the_content` |
//! | M4 | `set`: the UTF-8 check dropped | `a_bad_set_is_refused_whole_and_the_old_content_stays` |
//! | M5 | `get`: truncate to `max_len` instead of SIZE | `the_focused_app_copies_and_another_pastes_the_same_bytes` |
//! | M6 | `atrium_protocol.rs` decode: the reserved `u16` at 54 not checked | `clip_decoder_refusals` |

use crate::atrium_clipboard::{Asker, Clipboard, Source, Stored};
use crate::protocol::{self, Clip, Identity, ProtocolError, Request};

/// The THINK's identity: namespace 0x1122334455667788, surface 1,
/// provenance 0x99.
fn identity() -> Identity {
    Identity {
        namespace_id: 0x1122_3344_5566_7788,
        surface_id: 1,
        surface_cap_provenance: 0x99,
    }
}

/// §3's `OP_CLIP_SET`, request 3, len 5, kind 1, as laid out there.
const SET_FIXTURE: [u8; 64] = [
    0x4e, 0x4d, 0x43, 0x31, 0x01, 0x00, 0x0f, 0x00, // "NMC1", version 1, opcode 15
    0x28, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // payload_len 40, reserved
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // request_id 3
    0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, // namespace
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // surface 1
    0x99, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // provenance
    0x05, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, // len 5, kind 1, reserved 0
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // reserved
];

/// §3's `OP_CLIP_GET`, request 4, max_len 65536, kind 1.
const GET_FIXTURE: [u8; 64] = [
    0x4e, 0x4d, 0x43, 0x31, 0x01, 0x00, 0x10, 0x00, // opcode 16
    0x28, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
    0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // request_id 4
    0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, //
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
    0x99, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
    0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, // max_len 0x10000, kind 1, reserved 0
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
];

#[test]
fn clip_set_and_get_byte_oracle() {
    assert_eq!((protocol::OP_CLIP_SET, protocol::OP_CLIP_GET), (15, 16));
    assert_eq!(protocol::CLIP_PAYLOAD_LEN, 40);
    let set = Clip {
        identity: identity(),
        len: 5,
        kind: 1,
    };
    let (bytes, len) = protocol::encode_request(3, Request::ClipSet(set));
    assert_eq!(len, 64);
    assert_eq!(&bytes[..64], &SET_FIXTURE[..]);
    let (header, request) = protocol::decode_request(&SET_FIXTURE).unwrap();
    assert_eq!((header.opcode, header.request_id), (15, 3));
    assert_eq!(request, Request::ClipSet(set));

    let get = Clip {
        identity: identity(),
        len: 65_536,
        kind: 1,
    };
    let (bytes, len) = protocol::encode_request(4, Request::ClipGet(get));
    assert_eq!(len, 64);
    assert_eq!(&bytes[..64], &GET_FIXTURE[..]);
    let (header, request) = protocol::decode_request(&GET_FIXTURE).unwrap();
    assert_eq!((header.opcode, header.request_id), (16, 4));
    assert_eq!(request, Request::ClipGet(get));
}

/// §3's refusals, for both opcodes: `len` 0 and `CLIP_MAX + 1`, a nonzero
/// byte at 54 and at 56 (and 63). Kind 2 decodes: the kind is the store's.
#[test]
fn clip_decoder_refusals() {
    for fixture in [SET_FIXTURE, GET_FIXTURE] {
        for (at, bytes, what) in [
            (48usize, &[0x00u8, 0x00, 0x00, 0x00][..], "len 0"),
            (48, &[0x01, 0x00, 0x01, 0x00][..], "len CLIP_MAX + 1"),
            (48, &[0xff, 0xff, 0xff, 0xff][..], "len u32::MAX"),
            (54, &[0x01][..], "reserved u16"),
            (55, &[0x80][..], "reserved u16 top"),
            (56, &[0x01][..], "reserved u64"),
            (63, &[0x01][..], "reserved u64 top"),
        ] {
            let mut bad = fixture;
            bad[at..at + bytes.len()].copy_from_slice(bytes);
            assert_eq!(
                protocol::decode_request(&bad),
                Err(ProtocolError::BadField),
                "opcode {}, {what}",
                fixture[6]
            );
        }
        // The edges that decode: 1 and CLIP_MAX, and kind 2.
        for (at, bytes) in [
            (48usize, &[0x01u8, 0x00, 0x00, 0x00][..]),
            (48, &[0x00, 0x00, 0x01, 0x00][..]),
            (52, &[0x02, 0x00][..]),
        ] {
            let mut ok = fixture;
            ok[at..at + bytes.len()].copy_from_slice(bytes);
            assert!(
                protocol::decode_request(&ok).is_ok(),
                "opcode {}",
                fixture[6]
            );
        }
        // A short or long payload is a length error, not a field error.
        let mut long = fixture;
        long[8] = 0x30;
        assert_eq!(
            protocol::decode_request(&long),
            Err(ProtocolError::BadLength)
        );
    }
    assert_eq!(
        (
            protocol::STATUS_CLIP_FOCUS,
            protocol::STATUS_CLIP_SIZE,
            protocol::STATUS_CLIP_TEXT,
            protocol::STATUS_CLIP_KIND,
            protocol::STATUS_CLIP_EMPTY,
            protocol::STATUS_CLIP_LOCKED,
            protocol::STATUS_CLIP_GRANT,
            protocol::CLIP_MAX,
            protocol::CLIP_KIND_TEXT,
        ),
        (50, 51, 52, 53, 54, 55, 56, 65_536, 1)
    );
}

const APP: Asker = Asker {
    arthur: false,
    focused: true,
    locked: false,
};
const BACKGROUND: Asker = Asker {
    arthur: false,
    focused: false,
    locked: false,
};
const ARTHUR: Asker = Asker {
    arthur: true,
    focused: true,
    locked: false,
};
const LOCKED: Asker = Asker {
    arthur: false,
    focused: true,
    locked: true,
};
const MAX: u32 = 65_536;

#[test]
fn the_focused_app_copies_and_another_pastes_the_same_bytes() {
    let mut c = Clipboard::new();
    assert_eq!(c.get(APP, 1, MAX), Err(protocol::STATUS_CLIP_EMPTY));
    assert_eq!(c.set(APP, 1, b"hello"), Ok(Stored { log: false }));
    assert_eq!(c.get(APP, 1, MAX), Ok(&b"hello"[..]));
    assert_eq!(c.source(), Some(Source::App));
    // Multibyte text is text.
    let text = "caf\u{e9} \u{2014} \u{1f600}".as_bytes();
    c.set(APP, 1, text).unwrap();
    assert_eq!(c.get(APP, 1, MAX), Ok(text));
    // A get that takes exactly the length is served; one byte less is SIZE,
    // never a cut text.
    assert_eq!(c.get(APP, 1, text.len() as u32), Ok(text));
    assert_eq!(
        c.get(APP, 1, text.len() as u32 - 1),
        Err(protocol::STATUS_CLIP_SIZE)
    );
}

#[test]
fn a_background_client_can_neither_set_nor_get() {
    let mut c = Clipboard::new();
    c.set(APP, 1, b"owner's").unwrap();
    assert_eq!(
        c.set(BACKGROUND, 1, b"swap"),
        Err(protocol::STATUS_CLIP_FOCUS)
    );
    assert_eq!(c.get(BACKGROUND, 1, MAX), Err(protocol::STATUS_CLIP_FOCUS));
    assert_eq!(c.get(APP, 1, MAX), Ok(&b"owner's"[..]));
}

#[test]
fn arthur_sets_when_focused_and_never_reads_here() {
    let mut c = Clipboard::new();
    assert_eq!(c.set(ARTHUR, 1, b"for you"), Ok(Stored { log: true }));
    assert_eq!(c.source(), Some(Source::Arthur));
    // Arthur's get is GRANT, focused or not.
    assert_eq!(c.get(ARTHUR, 1, MAX), Err(protocol::STATUS_CLIP_GRANT));
    let arthur_back = Asker {
        focused: false,
        ..ARTHUR
    };
    assert_eq!(c.get(arthur_back, 1, MAX), Err(protocol::STATUS_CLIP_GRANT));
    assert_eq!(
        c.set(arthur_back, 1, b"x"),
        Err(protocol::STATUS_CLIP_FOCUS)
    );
    // An app pastes what Arthur copied; the tag says who.
    assert_eq!(c.get(APP, 1, MAX), Ok(&b"for you"[..]));
    // The trusted view lends it to Arthur after the owner's yes (C1-A).
    assert_eq!(c.lend_to_view(false), Ok((&b"for you"[..], Source::Arthur)));
}

#[test]
fn the_lock_refuses_everyone_and_keeps_the_content() {
    let mut c = Clipboard::new();
    c.set(APP, 1, b"kept").unwrap();
    assert_eq!(c.set(LOCKED, 1, b"x"), Err(protocol::STATUS_CLIP_LOCKED));
    assert_eq!(c.get(LOCKED, 1, MAX), Err(protocol::STATUS_CLIP_LOCKED));
    let arthur_locked = Asker {
        locked: true,
        ..ARTHUR
    };
    assert_eq!(
        c.get(arthur_locked, 1, MAX),
        Err(protocol::STATUS_CLIP_LOCKED)
    );
    assert_eq!(c.lend_to_view(true), Err(protocol::STATUS_CLIP_LOCKED));
    // Copy, lock, unlock, paste.
    assert_eq!(c.get(APP, 1, MAX), Ok(&b"kept"[..]));
}

#[test]
fn a_bad_set_is_refused_whole_and_the_old_content_stays() {
    let mut c = Clipboard::new();
    c.set(APP, 1, b"old").unwrap();
    let over = alloc::vec![b'a'; MAX as usize + 1];
    assert_eq!(c.set(APP, 1, &over), Err(protocol::STATUS_CLIP_SIZE));
    assert_eq!(c.set(APP, 1, b""), Err(protocol::STATUS_CLIP_SIZE));
    // Invalid UTF-8: a lone continuation byte, a cut multibyte character,
    // an overlong encoding.
    for bad in [&b"\x80"[..], &b"caf\xc3"[..], &b"\xc0\xaf"[..]] {
        assert_eq!(
            c.set(APP, 1, bad),
            Err(protocol::STATUS_CLIP_TEXT),
            "{bad:?}"
        );
    }
    assert_eq!(c.set(APP, 2, b"image?"), Err(protocol::STATUS_CLIP_KIND));
    assert_eq!(c.get(APP, 2, MAX), Err(protocol::STATUS_CLIP_KIND));
    assert_eq!(c.get(APP, 1, MAX), Ok(&b"old"[..]));
    assert_eq!(c.source(), Some(Source::App));
    // Exactly the cap is stored, in the buffer allocated at creation.
    let cap = c.capacity();
    assert!(cap >= MAX as usize);
    let full = alloc::vec![b'z'; MAX as usize];
    c.set(APP, 1, &full).unwrap();
    assert_eq!(c.len(), MAX as usize);
    assert_eq!(c.capacity(), cap, "never grown");
}

/// §5: the content and its tag outlive the client that set it; only a new
/// set or a clear replaces them.
#[test]
fn the_content_outlives_its_source_until_a_clear() {
    let mut c = Clipboard::new();
    c.set(ARTHUR, 1, b"from arthur").unwrap();
    // (Arthur's client ends; the store knows nothing of clients.)
    assert_eq!(c.get(APP, 1, MAX), Ok(&b"from arthur"[..]));
    assert_eq!(c.source(), Some(Source::Arthur));
    c.clear();
    assert!(c.is_empty());
    assert_eq!(c.source(), None);
    assert_eq!(c.get(APP, 1, MAX), Err(protocol::STATUS_CLIP_EMPTY));
    assert_eq!(c.lend_to_view(false), Err(protocol::STATUS_CLIP_EMPTY));
}

/// The order of the checks: the lock first, then Arthur's grant rule, then
/// the focus, then the kind, then the content. Each row breaks two rules at
/// once and expects the first.
#[test]
fn a_refusal_names_the_first_rule_broken() {
    let c = Clipboard::new();
    let arthur_locked_back = Asker {
        arthur: true,
        focused: false,
        locked: true,
    };
    assert_eq!(
        c.get(arthur_locked_back, 2, 0),
        Err(protocol::STATUS_CLIP_LOCKED)
    );
    let arthur_back = Asker {
        locked: false,
        ..arthur_locked_back
    };
    assert_eq!(c.get(arthur_back, 2, 0), Err(protocol::STATUS_CLIP_GRANT));
    assert_eq!(c.get(BACKGROUND, 2, 0), Err(protocol::STATUS_CLIP_FOCUS));
    assert_eq!(c.get(APP, 2, 0), Err(protocol::STATUS_CLIP_KIND));
    assert_eq!(c.get(APP, 1, 0), Err(protocol::STATUS_CLIP_EMPTY));
    let mut c = Clipboard::new();
    assert_eq!(
        c.set(BACKGROUND, 2, b"\x80"),
        Err(protocol::STATUS_CLIP_FOCUS)
    );
    assert_eq!(c.set(APP, 2, b"\x80"), Err(protocol::STATUS_CLIP_KIND));
    assert_eq!(c.set(APP, 1, b""), Err(protocol::STATUS_CLIP_SIZE));
}

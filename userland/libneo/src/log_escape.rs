// SPDX-License-Identifier: MPL-2.0
//! Relay 490 item 3: how a name is written into a log line. Pure (no
//! syscalls), so `neo-files` mounts this file by `#[path]` for its view log,
//! and its host KATs and `atrium-logic-tests` check the one escaper.

/// A name for a log line, in pieces passed to `out`: printable ASCII as it
/// is, except `\`, and every other byte as `\xNN`. So no name (a control, a
/// bidi mark, U+2028 or U+2029, any byte past ASCII) can split or reorder a
/// log line (relay 490 item 3: the editor logged the name verbatim). The
/// editor and Files log names through this; the broker's `escaped` is the
/// same rule.
pub fn log_escape(name: &[u8], mut out: impl FnMut(&[u8])) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &byte in name {
        if (0x20..0x7f).contains(&byte) && byte != b'\\' {
            out(&[byte]);
        } else {
            out(&[
                b'\\',
                b'x',
                HEX[usize::from(byte >> 4)],
                HEX[usize::from(byte & 15)],
            ]);
        }
    }
}

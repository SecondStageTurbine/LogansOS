// SPDX-License-Identifier: MPL-2.0
//! The first flight a client configuration sends, taken apart.
//!
//! rustls shuffles the order of ClientHello extensions per configuration and
//! fills the random, the session id and the key share from the random
//! source, so two hellos from the same choices are never the same bytes.
//! [`Hello`] keeps everything a configuration *chooses* and drops only what
//! is random: extensions are sorted by type, and a key share is reduced to
//! its group and length.

use std::sync::Arc;

use rustls::ClientConfig;
use rustls::client::UnbufferedClientConnection;
use rustls::pki_types::ServerName;
use rustls::unbuffered::ConnectionState;

/// What a ClientHello says, without its random parts.
#[derive(Debug, Eq, PartialEq)]
pub struct Hello {
    pub record_version: u16,
    pub legacy_version: u16,
    pub session_id_len: usize,
    pub cipher_suites: Vec<u16>,
    pub compression: Vec<u8>,
    /// `(type, body)`, sorted by type. The key-share body is replaced by
    /// `(group, length)` pairs.
    pub extensions: Vec<(u16, Vec<u8>)>,
    /// `(group, key length)` for each key share offered, in order.
    pub key_shares: Vec<(u16, usize)>,
}

const EXT_KEY_SHARE: u16 = 0x0033;

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        head
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn u16(&mut self) -> u16 {
        u16::from_be_bytes(self.take(2).try_into().unwrap())
    }
    fn u24(&mut self) -> usize {
        let b = self.take(3);
        usize::from(b[0]) << 16 | usize::from(b[1]) << 8 | usize::from(b[2])
    }
    fn vec8(&mut self) -> &'a [u8] {
        let n = usize::from(self.u8());
        self.take(n)
    }
    fn vec16(&mut self) -> &'a [u8] {
        let n = usize::from(self.u16());
        self.take(n)
    }
    fn done(&self) -> bool {
        self.0.is_empty()
    }
}

/// The bytes a fresh client connection wants to send first.
pub fn first_flight(config: ClientConfig, host: &str) -> Vec<u8> {
    let name = ServerName::try_from(host).unwrap().to_owned();
    let mut conn = UnbufferedClientConnection::new(Arc::new(config), name).unwrap();
    let mut out = vec![0u8; 16 * 1024];
    let status = conn.process_tls_records(&mut []);
    match status.state.unwrap() {
        ConnectionState::EncodeTlsData(mut encode) => {
            let n = encode.encode(&mut out).unwrap();
            out.truncate(n);
            out
        }
        other => panic!("expected the ClientHello, got {other:?}"),
    }
}

/// Parse one TLS record holding one ClientHello.
pub fn parse(flight: &[u8]) -> Hello {
    let mut record = Reader(flight);
    assert_eq!(record.u8(), 22, "a handshake record");
    let record_version = record.u16();
    let mut body = Reader(record.vec16());
    assert!(record.done(), "one record");
    assert_eq!(body.u8(), 1, "a ClientHello");
    let length = body.u24();
    let mut hello = Reader(body.take(length));
    assert!(body.done(), "one handshake message");

    let legacy_version = hello.u16();
    hello.take(32); // random
    let session_id_len = hello.vec8().len();
    let cipher_suites = hello
        .vec16()
        .chunks(2)
        .map(|c| u16::from_be_bytes(c.try_into().unwrap()))
        .collect();
    let compression = hello.vec8().to_vec();
    let mut extensions = Vec::new();
    let mut key_shares = Vec::new();
    let mut list = Reader(hello.vec16());
    assert!(hello.done());
    while !list.done() {
        let kind = list.u16();
        let data = list.vec16();
        if kind == EXT_KEY_SHARE {
            let mut shares = Reader(Reader(data).vec16());
            while !shares.done() {
                let group = shares.u16();
                key_shares.push((group, shares.vec16().len()));
            }
            extensions.push((kind, Vec::new()));
        } else {
            extensions.push((kind, data.to_vec()));
        }
    }
    extensions.sort();
    Hello {
        record_version,
        legacy_version,
        session_id_len,
        cipher_suites,
        compression,
        extensions,
        key_shares,
    }
}

/// The hello a configuration sends to `host`.
pub fn of(config: ClientConfig, host: &str) -> Hello {
    parse(&first_flight(config, host))
}

/// Lower-case hex, 32 bytes to a line.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes
        .chunks(32)
        .map(|line| line.iter().map(|b| format!("{b:02x}")).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Read back what [`to_hex`] wrote.
pub fn from_hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    assert!(
        digits.len().is_multiple_of(2),
        "an odd number of hex digits"
    );
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

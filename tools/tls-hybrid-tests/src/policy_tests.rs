// SPDX-License-Identifier: MPL-2.0
//! `tls_policy` with the hybrid feature on: what each profile puts in its
//! ClientHello (the plan's section 13.3), and whole handshakes in memory
//! against servers that do and don't have the group.

use std::sync::Arc;

use rustls::client::UnbufferedClientConnection;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::server::UnbufferedServerConnection;
use rustls::unbuffered::{ConnectionState, UnbufferedStatus};
use rustls::{
    ClientConfig, Error, HandshakeKind, NamedGroup, ProtocolVersion, ServerConfig,
    SupportedProtocolVersion,
};

use crate::hello::{self, Hello};
use crate::script::{self, Draw};
use crate::tls_hybrid::{HybridGroup, X25519Group};
use crate::tls_policy::{self, HybridGroups, KeyExchange, Policy, PolicyError, RecordLayer};
use crate::{PHASE4_TEST_CERT, PHASE4_TEST_HOST, PHASE4_TEST_KEY, PHASE4_TEST_ROOTS};

const HYBRID: u16 = 0x11ec;
const X25519: u16 = 0x001d;

fn client(policy: &Policy) -> ClientConfig {
    tls_policy::client_config(policy, PHASE4_TEST_ROOTS).unwrap()
}

fn extension(hello: &Hello, kind: u16) -> Option<Vec<u8>> {
    hello
        .extensions
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, body)| body.clone())
}

/// The hybrid share's bytes and, when one follows it, the X25519 share's,
/// found in the raw flight by their headers: group, then length.
fn share_bytes(flight: &[u8]) -> (Vec<u8>, Option<Vec<u8>>) {
    let header = [0x11, 0xec, 0x04, 0xc0];
    let at = flight
        .windows(4)
        .position(|w| w == header)
        .expect("a 1216-byte X25519MLKEM768 share");
    let hybrid = flight[at + 4..at + 4 + 1216].to_vec();
    let rest = &flight[at + 4 + 1216..];
    let classical = rest
        .starts_with(&[0x00, 0x1d, 0x00, 0x20])
        .then(|| rest[4..36].to_vec());
    (hybrid, classical)
}

// ---- what is sent ----

#[test]
fn browsing_offers_the_hybrid_group_first_and_a_classical_share_beside_it() {
    for layer in [RecordLayer::Kernel, RecordLayer::UserSpace] {
        let flight = hello::first_flight(client(&Policy::browsing(layer)), PHASE4_TEST_HOST);
        let hello = hello::parse(&flight);
        // supported_groups (10): X25519MLKEM768, X25519, P-256, P-384.
        assert_eq!(
            extension(&hello, 10).unwrap(),
            [0, 8, 0x11, 0xec, 0x00, 0x1d, 0x00, 0x17, 0x00, 0x18]
        );
        assert_eq!(hello.key_shares, [(HYBRID, 1216), (X25519, 32)]);
        // The classical share is the hybrid share's own X25519 key.
        let (hybrid, classical) = share_bytes(&flight);
        assert_eq!(classical.unwrap(), hybrid[1184..]);
        match layer {
            RecordLayer::Kernel => {
                assert_eq!(extension(&hello, 43).unwrap(), [2, 0x03, 0x04]);
                assert_eq!(hello.cipher_suites, [0x1303]);
            }
            RecordLayer::UserSpace => {
                assert_eq!(extension(&hello, 43).unwrap(), [4, 0x03, 0x04, 0x03, 0x03]);
            }
        }
    }
}

#[test]
fn strict_offers_the_hybrid_group_and_nothing_else() {
    for layer in [RecordLayer::Kernel, RecordLayer::UserSpace] {
        let config = client(&Policy::strict(layer));
        assert!(!config.enable_early_data, "early data is off");
        let hello = hello::of(config, PHASE4_TEST_HOST);
        assert_eq!(extension(&hello, 10).unwrap(), [0, 2, 0x11, 0xec]);
        assert_eq!(hello.key_shares, [(HYBRID, 1216)], "no classical share");
        // TLS 1.3 alone, whatever the record layer could carry.
        assert_eq!(extension(&hello, 43).unwrap(), [2, 0x03, 0x04]);
        assert!(extension(&hello, 42).is_none(), "no early_data extension");
        // No TLS 1.2 suite is listed: every suite is a TLS 1.3 one (0x13xx).
        assert!(!hello.cipher_suites.is_empty());
        assert!(
            hello.cipher_suites.iter().all(|s| s >> 8 == 0x13),
            "{:x?}",
            hello.cipher_suites
        );
    }
}

// ---- handshakes in memory ----

#[derive(Debug, PartialEq)]
enum Progress {
    /// Needs bytes from the peer.
    Blocked,
    /// The handshake is over and application data may flow.
    Done,
    Closed,
}

macro_rules! step {
    ($conn:expr, $incoming:expr, $outgoing:expr) => {{
        let conn = $conn;
        let incoming: &mut Vec<u8> = $incoming;
        let outgoing: &mut Vec<u8> = $outgoing;
        loop {
            let UnbufferedStatus { discard, state } = conn.process_tls_records(&mut incoming[..]);
            let outcome = match state {
                Err(err) => Some(Err(err)),
                Ok(ConnectionState::EncodeTlsData(mut encode)) => {
                    let mut buffer = vec![0u8; 20 * 1024];
                    let n = encode.encode(&mut buffer).expect("encode");
                    outgoing.extend_from_slice(&buffer[..n]);
                    None
                }
                Ok(ConnectionState::TransmitTlsData(transmit)) => {
                    transmit.done();
                    None
                }
                Ok(ConnectionState::BlockedHandshake) => Some(Ok(Progress::Blocked)),
                Ok(ConnectionState::WriteTraffic(_)) => Some(Ok(Progress::Done)),
                Ok(ConnectionState::Closed) | Ok(ConnectionState::PeerClosed) => {
                    Some(Ok(Progress::Closed))
                }
                Ok(other) => panic!("unexpected state {other:?}"),
            };
            incoming.drain(..discard);
            if let Some(outcome) = outcome {
                break outcome;
            }
        }
    }};
}

/// How many ClientHello records are in a client's plaintext output: a
/// handshake record (22) whose first message byte is client_hello (1).
fn client_hellos(sent: &[u8]) -> usize {
    let mut rest = sent;
    let mut count = 0;
    while rest.len() >= 5 {
        let len = usize::from(u16::from_be_bytes([rest[3], rest[4]]));
        if rest[0] == 22 && rest.get(5) == Some(&1) {
            count += 1;
        }
        rest = &rest[(5 + len).min(rest.len())..];
    }
    count
}

struct Outcome {
    client: Result<(), Error>,
    server: Result<(), Error>,
    group: Option<NamedGroup>,
    version: Option<ProtocolVersion>,
    kind: Option<HandshakeKind>,
    hellos: usize,
}

/// Run a handshake between the two configurations. `tamper` may change the
/// server's first flight before the client sees it.
fn handshake(client: ClientConfig, server: ServerConfig, tamper: impl Fn(&mut [u8])) -> Outcome {
    handshake_as(Arc::new(client), PHASE4_TEST_HOST, server, tamper)
}

/// [`handshake`] with a shared client configuration and a chosen name.
fn handshake_as(
    client: Arc<ClientConfig>,
    host: &'static str,
    server: ServerConfig,
    tamper: impl Fn(&mut [u8]),
) -> Outcome {
    let name = ServerName::try_from(host).unwrap().to_owned();
    let mut outcome = Outcome {
        client: Ok(()),
        server: Ok(()),
        group: None,
        version: None,
        kind: None,
        hellos: 0,
    };
    let mut c = match UnbufferedClientConnection::new(client, name) {
        Ok(c) => c,
        Err(err) => {
            outcome.client = Err(err);
            return outcome;
        }
    };
    let mut s = UnbufferedServerConnection::new(Arc::new(server)).unwrap();
    let (mut to_server, mut to_client) = (Vec::new(), Vec::new());
    let mut all_client_bytes = Vec::new();
    let mut first_server_flight = true;
    let (mut c_done, mut s_done) = (false, false);
    for _ in 0..20 {
        let before = to_server.len();
        // A side that has failed is not stepped again.
        if outcome.client.is_ok() {
            match step!(&mut c, &mut to_client, &mut to_server) {
                Ok(Progress::Done) => c_done = true,
                Ok(_) => {}
                Err(err) => outcome.client = Err(err),
            }
        }
        // Only what is sent before the keys change is readable here; later
        // records are encrypted and never start with a ClientHello anyway.
        all_client_bytes.extend_from_slice(&to_server[before..]);
        let before = to_client.len();
        if outcome.server.is_ok() {
            match step!(&mut s, &mut to_server, &mut to_client) {
                Ok(Progress::Done) => s_done = true,
                Ok(_) => {}
                Err(err) => outcome.server = Err(err),
            }
        }
        if first_server_flight && to_client.len() > before {
            tamper(&mut to_client);
            first_server_flight = false;
        }
        if (c_done && s_done) || (outcome.client.is_err() && outcome.server.is_err()) {
            break;
        }
        // One side failed: give the other one more turn to read its alert.
        if outcome.client.is_err() && to_server.is_empty() {
            break;
        }
        if outcome.server.is_err() && to_client.is_empty() {
            break;
        }
    }
    if outcome.client.is_ok() && !c_done {
        outcome.client = Err(Error::General("the client never finished".into()));
    }
    if outcome.server.is_ok() && !s_done {
        outcome.server = Err(Error::General("the server never finished".into()));
    }
    outcome.group = c.negotiated_key_exchange_group().map(|g| g.name());
    outcome.version = c.protocol_version();
    outcome.kind = c.handshake_kind();
    outcome.hellos = client_hellos(&all_client_bytes);
    outcome
}

fn no_tamper(_: &mut [u8]) {}

fn server_over(
    provider: CryptoProvider,
    versions: &[&'static SupportedProtocolVersion],
) -> ServerConfig {
    let certs = vec![CertificateDer::from(PHASE4_TEST_CERT).into_owned()];
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(PHASE4_TEST_KEY).clone_key());
    ServerConfig::builder_with_details(Arc::new(provider), tls_policy::clock())
        .with_protocol_versions(versions)
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap()
}

/// A server built from the seam, as `libneo::tls`'s test server is.
fn hybrid_server() -> ServerConfig {
    let policy = Policy::browsing(RecordLayer::UserSpace);
    let provider = tls_policy::shape(&policy, rustls_rustcrypto::provider()).unwrap();
    server_over(provider, tls_policy::versions(&policy))
}

/// A server with the provider's own groups: no hybrid group.
fn classical_server() -> ServerConfig {
    server_over(
        rustls_rustcrypto::provider(),
        &[&rustls::version::TLS13, &rustls::version::TLS12],
    )
}

fn tls12_only_server() -> ServerConfig {
    server_over(rustls_rustcrypto::provider(), &[&rustls::version::TLS12])
}

#[test]
fn browsing_agrees_the_hybrid_group_with_a_server_that_has_it() {
    for layer in [RecordLayer::Kernel, RecordLayer::UserSpace] {
        let done = handshake(client(&Policy::browsing(layer)), hybrid_server(), no_tamper);
        done.client.unwrap();
        done.server.unwrap();
        assert_eq!(done.group, Some(NamedGroup::X25519MLKEM768));
        assert_eq!(done.version, Some(ProtocolVersion::TLSv1_3));
        assert_eq!(done.kind, Some(HandshakeKind::Full));
        assert_eq!(done.hellos, 1);
    }
}

#[test]
fn browsing_reaches_a_classical_server_in_one_round_and_says_so() {
    let done = handshake(
        client(&Policy::browsing(RecordLayer::UserSpace)),
        classical_server(),
        no_tamper,
    );
    done.client.unwrap();
    done.server.unwrap();
    // The label the caller reports: the group is classical.
    assert_eq!(done.group, Some(NamedGroup::X25519));
    assert_eq!(
        tls_policy::key_exchange(done.group),
        Some(KeyExchange::Classical)
    );
    assert_eq!(done.version, Some(ProtocolVersion::TLSv1_3));
    // The second share was used: no retry request, one ClientHello.
    assert_eq!(done.kind, Some(HandshakeKind::Full));
    assert_eq!(done.hellos, 1);
}

#[cfg(feature = "tls12")]
#[test]
fn browsing_still_reaches_a_tls_1_2_server() {
    let done = handshake(
        client(&Policy::browsing(RecordLayer::UserSpace)),
        tls12_only_server(),
        no_tamper,
    );
    done.client.unwrap();
    done.server.unwrap();
    assert_eq!(done.version, Some(ProtocolVersion::TLSv1_2));
    assert_ne!(done.group, Some(NamedGroup::X25519MLKEM768));
    assert_eq!(done.hellos, 1);
}

#[test]
fn strict_agrees_the_hybrid_group() {
    for layer in [RecordLayer::Kernel, RecordLayer::UserSpace] {
        let done = handshake(client(&Policy::strict(layer)), hybrid_server(), no_tamper);
        done.client.unwrap();
        done.server.unwrap();
        assert_eq!(done.group, Some(NamedGroup::X25519MLKEM768));
        assert_eq!(done.version, Some(ProtocolVersion::TLSv1_3));
        assert_eq!(done.hellos, 1);
    }
}

#[test]
fn strict_refuses_a_classical_server_and_does_not_try_again() {
    let done = handshake(
        client(&Policy::strict(RecordLayer::UserSpace)),
        classical_server(),
        no_tamper,
    );
    assert!(done.client.is_err(), "the client must not finish");
    assert!(done.server.is_err());
    assert_eq!(done.group, None);
    assert_eq!(done.hellos, 1, "one ClientHello, no second attempt");
}

#[test]
fn strict_refuses_a_tls_1_2_server_and_does_not_try_again() {
    let done = handshake(
        client(&Policy::strict(RecordLayer::UserSpace)),
        tls12_only_server(),
        no_tamper,
    );
    assert!(done.client.is_err(), "the client must not finish");
    assert_eq!(done.version, None);
    assert_eq!(done.hellos, 1, "one ClientHello, no second attempt");
}

/// Flip one bit in the middle of the first record of the server's flight
/// (the ServerHello, which carries its key share).
fn spoil_the_server_share(flight: &mut [u8]) {
    let len = usize::from(u16::from_be_bytes([flight[3], flight[4]]));
    assert!(len > 1120, "the ServerHello carries a hybrid share");
    flight[5 + len - 600] ^= 0x04;
}

#[test]
fn a_spoiled_server_share_fails_the_handshake_with_no_second_attempt() {
    for policy in [
        Policy::browsing(RecordLayer::UserSpace),
        Policy::strict(RecordLayer::UserSpace),
    ] {
        let done = handshake(client(&policy), hybrid_server(), spoil_the_server_share);
        assert!(done.client.is_err(), "the client must not finish");
        assert_eq!(done.hellos, 1, "one ClientHello, no second attempt");
    }
}

// ---- the random source fails ----

static SCRIPTED_HYBRID: HybridGroup = HybridGroup::new(script::fill);
static SCRIPTED_X25519: X25519Group = X25519Group::new(script::fill);
static SCRIPTED: HybridGroups = HybridGroups {
    hybrid: &SCRIPTED_HYBRID,
    x25519: &SCRIPTED_X25519,
};

#[test]
fn a_failed_draw_stops_the_handshake_before_anything_is_sent() {
    for policy in [
        Policy::browsing(RecordLayer::UserSpace),
        Policy::strict(RecordLayer::UserSpace),
    ] {
        for draws in [vec![Draw::Fail], vec![Draw::Bytes(vec![7; 64]), Draw::Fail]] {
            let expected = draws.len();
            let provider =
                tls_policy::shape_with(&policy, rustls_rustcrypto::provider(), &SCRIPTED).unwrap();
            let config =
                tls_policy::client_config_from(Arc::new(provider), &policy, PHASE4_TEST_ROOTS)
                    .unwrap();
            script::set(draws);
            let done = handshake(config, hybrid_server(), no_tamper);
            assert!(
                matches!(done.client, Err(Error::FailedToGetRandomBytes)),
                "got {:?}",
                done.client
            );
            assert_eq!(done.hellos, 0, "nothing was sent");
            // No retry, and no fall back to the classical group's own draw.
            assert_eq!(script::taken().len(), expected);
            assert_eq!(script::unexpected(), 0);
        }
    }
}

#[test]
fn the_error_type_still_names_the_unavailable_case() {
    // With the feature on nothing returns it; the variant stays so callers
    // written for either build compile.
    let _ = PolicyError::StrictUnavailable;
    for layer in [RecordLayer::Kernel, RecordLayer::UserSpace] {
        assert!(tls_policy::provider(&Policy::strict(layer)).is_ok());
    }
}

#[test]
fn a_finished_handshake_is_labelled_hybrid_or_classical() {
    let done = handshake(
        client(&Policy::browsing(RecordLayer::UserSpace)),
        hybrid_server(),
        no_tamper,
    );
    assert_eq!(
        tls_policy::key_exchange(done.group),
        Some(KeyExchange::Hybrid)
    );
    assert_eq!(tls_policy::key_exchange(None), None);
    for classical in [
        NamedGroup::X25519,
        NamedGroup::secp256r1,
        NamedGroup::secp384r1,
        NamedGroup::MLKEM768,
    ] {
        // Anything that is not the hybrid group is not reported as hybrid.
        assert_eq!(
            tls_policy::key_exchange(Some(classical)),
            Some(KeyExchange::Classical)
        );
    }
}

#[test]
fn an_empty_offer_is_refused_with_the_feature_on() {
    for policy in [
        Policy::browsing(RecordLayer::Kernel),
        Policy::strict(RecordLayer::Kernel),
        Policy::strict(RecordLayer::UserSpace),
    ] {
        // A provider with no suite the policy accepts.
        let mut base = rustls_rustcrypto::provider();
        base.cipher_suites.clear();
        assert_eq!(
            tls_policy::shape(&policy, base).err(),
            Some(PolicyError::Refused)
        );
    }
    // The kernel record layer carries one suite. Without it Strict has none.
    let mut base = rustls_rustcrypto::provider();
    base.cipher_suites
        .retain(|s| s.suite() != rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256);
    assert_eq!(
        tls_policy::shape(&Policy::strict(RecordLayer::Kernel), base).err(),
        Some(PolicyError::Refused)
    );
}

// ---- one attempt, whatever goes wrong ----

#[test]
fn a_certificate_error_fails_the_handshake_with_no_second_attempt() {
    for policy in [
        Policy::browsing(RecordLayer::UserSpace),
        Policy::strict(RecordLayer::UserSpace),
    ] {
        // The server's certificate is for another name.
        let done = handshake_as(
            Arc::new(client(&policy)),
            "other.test",
            hybrid_server(),
            no_tamper,
        );
        assert!(
            matches!(done.client, Err(Error::InvalidCertificate(_))),
            "got {:?}",
            done.client
        );
        assert_eq!(done.hellos, 1, "one ClientHello, no second attempt");
    }
}

/// A client on its own: what it sends when stepped `turns` times, being fed
/// `reply` after its first flight.
fn lone_client(
    policy: &Policy,
    turns: usize,
    reply: impl Fn(&[u8]) -> Vec<u8>,
) -> (Vec<u8>, Result<(), Error>) {
    let name = ServerName::try_from(PHASE4_TEST_HOST).unwrap().to_owned();
    let mut c = UnbufferedClientConnection::new(Arc::new(client(policy)), name).unwrap();
    let (mut incoming, mut sent) = (Vec::new(), Vec::new());
    let mut result = Ok(());
    for turn in 0..turns {
        match step!(&mut c, &mut incoming, &mut sent) {
            Ok(_) => {}
            Err(err) => {
                result = Err(err);
                break;
            }
        }
        if turn == 0 {
            incoming = reply(&sent);
        }
    }
    (sent, result)
}

#[test]
fn a_server_that_never_answers_gets_one_client_hello() {
    for policy in [
        Policy::browsing(RecordLayer::UserSpace),
        Policy::strict(RecordLayer::UserSpace),
    ] {
        // The transport's timeout is the caller's. Here: however often the
        // waiting client is run, it sends nothing more.
        let (sent, result) = lone_client(&policy, 25, |_| Vec::new());
        result.unwrap();
        assert_eq!(client_hellos(&sent), 1);
        let (first, _) = lone_client(&policy, 1, |_| Vec::new());
        assert_eq!(sent.len(), first.len(), "nothing after the first flight");
    }
}

/// A HelloRetryRequest that asks for `group`, built by hand (RFC 8446
/// section 4.1.4): a ServerHello whose random is the fixed retry value,
/// echoing the client's session id.
fn retry_request(client_flight: &[u8], suite: u16, group: u16) -> Vec<u8> {
    const RETRY_RANDOM: [u8; 32] = [
        0xcf, 0x21, 0xad, 0x74, 0xe5, 0x9a, 0x61, 0x11, 0xbe, 0x1d, 0x8c, 0x02, 0x1e, 0x65, 0xb8,
        0x91, 0xc2, 0xa2, 0x11, 0x16, 0x7a, 0xbb, 0x8c, 0x5e, 0x07, 0x9e, 0x09, 0xe2, 0xc8, 0xa8,
        0x33, 0x9c,
    ];
    // record header (5), handshake header (4), version (2), random (32).
    let at = 5 + 4 + 2 + 32;
    let session_id_len = usize::from(client_flight[at]);
    let session_id = &client_flight[at + 1..at + 1 + session_id_len];

    let mut body = vec![0x03, 0x03];
    body.extend_from_slice(&RETRY_RANDOM);
    body.push(session_id_len as u8);
    body.extend_from_slice(session_id);
    body.extend_from_slice(&suite.to_be_bytes());
    body.push(0); // compression
    let mut extensions = vec![0x00, 0x2b, 0x00, 0x02, 0x03, 0x04]; // TLS 1.3
    extensions.extend_from_slice(&[0x00, 0x33, 0x00, 0x02]); // key_share: the group asked for
    extensions.extend_from_slice(&group.to_be_bytes());
    body.extend_from_slice(&(extensions.len() as u16).to_be_bytes());
    body.extend_from_slice(&extensions);

    let mut message = vec![0x02, 0x00];
    message.extend_from_slice(&(body.len() as u16).to_be_bytes());
    message.extend_from_slice(&body);
    let mut record = vec![0x16, 0x03, 0x03];
    record.extend_from_slice(&(message.len() as u16).to_be_bytes());
    record.extend_from_slice(&message);
    record
}

#[test]
fn strict_refuses_a_retry_request_for_a_classical_group() {
    for group in [X25519, 0x0017, 0x0018] {
        let (sent, result) = lone_client(&Policy::strict(RecordLayer::Kernel), 4, |flight| {
            retry_request(flight, 0x1303, group)
        });
        assert!(
            result.is_err(),
            "a retry for group {group:#06x} was accepted"
        );
        assert_eq!(client_hellos(&sent), 1, "no second ClientHello");
    }
}

#[test]
fn the_hand_built_retry_request_is_one_a_client_obeys() {
    // The control for the test above: Browsing offers P-256 but sends no
    // share for it, so the same hand-built message asking for P-256 is a
    // legitimate retry request, and the client answers with a second
    // ClientHello. So the refusals above are about the group.
    let (sent, result) = lone_client(&Policy::browsing(RecordLayer::Kernel), 4, |flight| {
        retry_request(flight, 0x1303, 0x0017)
    });
    result.unwrap();
    assert_eq!(client_hellos(&sent), 2);
}

#[test]
fn a_second_connection_does_a_fresh_hybrid_exchange() {
    for policy in [
        Policy::browsing(RecordLayer::UserSpace),
        Policy::strict(RecordLayer::UserSpace),
    ] {
        let config = Arc::new(client(&policy));
        let server = hybrid_server();
        let first = handshake_as(config.clone(), PHASE4_TEST_HOST, server.clone(), no_tamper);
        let second = handshake_as(config, PHASE4_TEST_HOST, server, no_tamper);
        for done in [first, second] {
            done.client.unwrap();
            done.server.unwrap();
            assert_eq!(done.group, Some(NamedGroup::X25519MLKEM768));
            // No session is resumed: this build keeps no session store.
            assert_eq!(done.kind, Some(HandshakeKind::Full));
            assert_eq!(done.hellos, 1);
        }
    }
}

// ---- what the feature links ----

/// The packages `tls-hybrid` adds to what libneo links, by name and version.
/// A change here is a change to what an image with the feature would carry,
/// and to `userland/pq-core/crypto-inventory.json`'s closure.
#[test]
fn the_feature_adds_exactly_these_packages_to_libneo() {
    let tree = |features: &[&str]| -> std::collections::BTreeSet<String> {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
        let output = std::process::Command::new(cargo)
            .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args([
                "tree", "-p", "libneo", "--prefix", "none", "-e", "normal", "--locked",
            ])
            .args(features)
            .output()
            .expect("run cargo tree");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| l.split(" (").next().unwrap().to_owned())
            .collect()
    };
    let without = tree(&[]);
    let with = tree(&["--features", "tls-hybrid"]);
    assert!(
        without.len() > 20,
        "cargo tree listed {} packages",
        without.len()
    );
    assert!(without.is_subset(&with), "the feature removes nothing");
    let added: Vec<&str> = with.difference(&without).map(String::as_str).collect();
    assert_eq!(
        added,
        [
            "cmov v0.5.4",
            "crypto-common v0.2.2",
            "ctutils v0.4.8",
            "digest v0.11.3",
            "hybrid-array v0.4.15",
            "keccak v0.2.2",
            "kem v0.3.0",
            "ml-dsa v0.1.2",
            "ml-kem v0.3.4",
            "module-lattice v0.2.4",
            "pq-core v0.0.1",
            "rand_core v0.10.1",
            "sha3 v0.12.0",
            "shake v0.1.0",
            "signature v3.0.0",
            "sponge-cursor v0.1.0",
        ]
    );
    // X25519, the comparison and the wiping are crates libneo links already.
    for present in ["x25519-dalek v2.0.1", "subtle v2.6.1", "zeroize v1.8.2"] {
        assert!(without.contains(present), "{present}");
    }
}

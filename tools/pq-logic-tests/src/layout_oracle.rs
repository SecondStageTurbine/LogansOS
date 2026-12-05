// SPDX-License-Identifier: MPL-2.0
//! The byte oracle for the encodings we will store or send: the public keys,
//! the ciphertext and the signature.
//!
//! The decoders and the packer below are written here from FIPS 203 (§4.2.1,
//! §7) and FIPS 204 (§7.1, §7.2, Algorithms 20 to 27). They share no code
//! with pq-core or its backend. Each is first pinned by hand-laid bytes, then
//! run over the official NIST values and over pq-core's own output, so a
//! wrong layout on either side shows.
//!
//! What a layout check cannot do is recompute a lattice value by hand. The
//! complete expected bytes for whole keys, ciphertexts and signatures are the
//! NIST vectors in `kat_mlkem` and `kat_mldsa`, which neither we nor the
//! backend's authors produced.

use pq_core::{Error, Secret, mldsa87, mldsa87::Hedge, mlkem768};
use sha3::digest::{ExtendableOutput, Update, XofReader};
use sha3::{Digest, Sha3_512, Shake256};

use crate::common::{Fixed, TestRng, array, big_stack, cases, field, fixture, group, stack};

// ---- bit packing, FIPS 203 Algorithms 3 to 6 and FIPS 204 Algorithms 9 to 19:
// value i occupies stream bits [i*width, (i+1)*width), least significant bit
// first, and stream bit n is bit n%8 of byte n/8.

fn unpack(bytes: &[u8], width: usize) -> Vec<u32> {
    assert_eq!(bytes.len() * 8 % width, 0);
    (0..bytes.len() * 8 / width)
        .map(|i| {
            (0..width).fold(0u32, |value, bit| {
                let n = i * width + bit;
                value | (u32::from(bytes[n / 8] >> (n % 8)) & 1) << bit
            })
        })
        .collect()
}

fn pack(values: &[u32], width: usize) -> Vec<u8> {
    assert_eq!(values.len() * width % 8, 0);
    let mut out = vec![0u8; values.len() * width / 8];
    for (i, value) in values.iter().enumerate() {
        assert!(*value < 1 << width);
        for bit in 0..width {
            let n = i * width + bit;
            out[n / 8] |= ((value >> bit) & 1) as u8 * (1 << (n % 8));
        }
    }
    out
}

#[test]
fn hand_laid_bit_packing() {
    // 12 bits: 1 = 0x001, 6 = 0x006 -> 01 | 60 | 00.
    assert_eq!(pack(&[1, 6], 12), [0x01, 0x60, 0x00]);
    // 12 bits: 0xabc, 0xdef -> bc | fa | de.
    assert_eq!(pack(&[0xabc, 0xdef], 12), [0xbc, 0xfa, 0xde]);
    // 10 bits: 1023, 0, 1, 512 -> ff | 03 | 10 | 00 | 80.
    assert_eq!(pack(&[1023, 0, 1, 512], 10), [0xff, 0x03, 0x10, 0x00, 0x80]);
    // 20 bits: 0x12345, 0xabcde -> 45 | 23 | e1 | cd | ab.
    assert_eq!(
        pack(&[0x12345, 0xabcde], 20),
        [0x45, 0x23, 0xe1, 0xcd, 0xab]
    );
    // 4 bits: 0xa, 0x5 -> 5a.
    assert_eq!(pack(&[0xa, 0x5], 4), [0x5a]);
    for width in [4, 10, 12, 20] {
        let values: Vec<u32> = (0..64u32)
            .map(|i| i.wrapping_mul(2_654_435_761) >> (32 - width))
            .collect();
        assert_eq!(unpack(&pack(&values, width), width), values);
    }
    assert_eq!(unpack(&[0xbc, 0xfa, 0xde], 12), [0xabc, 0xdef]);
    assert_eq!(
        unpack(&[0x45, 0x23, 0xe1, 0xcd, 0xab], 20),
        [0x12345, 0xabcde]
    );
}

// ---- ML-KEM-768 (FIPS 203 Table 2: k = 3, q = 3329, du = 10, dv = 4)

const Q: u32 = 3329;
const KEM_K: usize = 3;
const KEM_T_LEN: usize = KEM_K * 256 * 12 / 8; // 1152
const KEM_U_LEN: usize = KEM_K * 256 * 10 / 8; // 960
const KEM_V_LEN: usize = 256 * 4 / 8; // 128

#[test]
fn mlkem768_sizes_follow_from_the_parameters() {
    assert_eq!(KEM_T_LEN + 32, mlkem768::ENCAPSULATION_KEY_LEN);
    assert_eq!(mlkem768::ENCAPSULATION_KEY_LEN, 1184);
    assert_eq!(KEM_U_LEN + KEM_V_LEN, mlkem768::CIPHERTEXT_LEN);
    assert_eq!(mlkem768::CIPHERTEXT_LEN, 1088);
    assert_eq!(mlkem768::SEED_LEN, 32 + 32);
    assert_eq!(mlkem768::SHARED_SECRET_LEN, 32);
}

/// `ek = ByteEncode12(t̂) ‖ ρ`, with `(ρ, σ) = G(d ‖ k)` and `G` = SHA3-512
/// (FIPS 203 Algorithm 13, K-PKE.KeyGen, lines 1 and 19).
fn check_encapsulation_key_layout(ek: &[u8], d: &[u8]) {
    assert_eq!(ek.len(), KEM_T_LEN + 32);
    let t_hat = unpack(&ek[..KEM_T_LEN], 12);
    assert_eq!(t_hat.len(), KEM_K * 256);
    assert!(t_hat.iter().all(|c| *c < Q), "a coefficient is not reduced");
    let mut g = Sha3_512::new();
    Digest::update(&mut g, d);
    Digest::update(&mut g, [KEM_K as u8]);
    assert_eq!(
        &ek[KEM_T_LEN..],
        &g.finalize()[..32],
        "ρ is not at offset 1152"
    );
}

#[test]
fn mlkem768_encapsulation_key_layout() {
    let doc = fixture("ML-KEM-keyGen-FIPS203");
    for case in cases(group(&doc, 2), 25) {
        // The official bytes satisfy the hand-written layout...
        check_encapsulation_key_layout(&field(case, "ek"), &field(case, "d"));
    }
    // ...and so does pq-core's output, on seeds no vector covers.
    let mut rng = TestRng(11);
    for _ in 0..50 {
        let seed: [u8; 64] = rng.bytes();
        let (_, ek) = mlkem768::keygen(&mut Fixed::new(&seed)).unwrap();
        check_encapsulation_key_layout(&ek, &seed[..32]);
    }
}

/// A key laid out by hand: coefficient i is (5i + 1) mod q, ρ is 0, 1, .. 31.
/// Any reduced coefficients form a well-formed key, so it must be accepted;
/// raising one coefficient to q or above must be refused, wherever it sits.
#[test]
fn mlkem768_hand_laid_encapsulation_key() {
    let coefficients: Vec<u32> = (0..768u32).map(|i| (5 * i + 1) % Q).collect();
    let rho: Vec<u8> = (0..32).collect();
    let build = |coefficients: &[u32]| [pack(coefficients, 12), rho.clone()].concat();

    let key = build(&coefficients);
    assert_eq!(&key[..6], [0x01, 0x60, 0x00, 0x0b, 0x00, 0x01]); // 1, 6, 11, 16
    assert_eq!(key.len(), 1184);
    assert_eq!(mlkem768::check_encapsulation_key(&key), Ok(()));
    let (ct, _) = mlkem768::encapsulate(&key, &mut Fixed::new(&[9u8; 32])).unwrap();
    assert_eq!(ct.len(), KEM_U_LEN + KEM_V_LEN);

    for (index, value) in [
        (0, Q),
        (0, 4095),
        (1, Q),
        (255, Q),
        (256, Q + 1),
        (767, Q),
        (767, 4095),
    ] {
        let mut bad = coefficients.clone();
        bad[index] = value;
        let bad = build(&bad);
        assert_eq!(
            mlkem768::check_encapsulation_key(&bad),
            Err(Error::InvalidKey),
            "coefficient {index} = {value}"
        );
    }
    // The largest reduced value is fine.
    let mut edge = coefficients.clone();
    edge[767] = Q - 1;
    assert_eq!(mlkem768::check_encapsulation_key(&build(&edge)), Ok(()));
}

// ---- ML-DSA-87 (FIPS 204 Table 1: k = 8, l = 7, γ1 = 2^19, β = τη = 120,
// ω = 75, λ = 256 so c̃ is 64 bytes)

const DSA_K: usize = 8;
const DSA_L: usize = 7;
const GAMMA1: i64 = 1 << 19;
const BETA: i64 = 60 * 2;
const OMEGA: usize = 75;
const C_TILDE_LEN: usize = 64;
const Z_LEN: usize = DSA_L * 256 * 20 / 8; // 4480
const HINT_LEN: usize = OMEGA + DSA_K; // 83
const T1_LEN: usize = DSA_K * 256 * 10 / 8; // 2560

#[test]
fn mldsa87_sizes_follow_from_the_parameters() {
    assert_eq!(32 + T1_LEN, mldsa87::VERIFYING_KEY_LEN);
    assert_eq!(mldsa87::VERIFYING_KEY_LEN, 2592);
    assert_eq!(C_TILDE_LEN + Z_LEN + HINT_LEN, mldsa87::SIGNATURE_LEN);
    assert_eq!(mldsa87::SIGNATURE_LEN, 4627);
    assert_eq!(mldsa87::SEED_LEN, 32);
}

/// `pk = ρ ‖ SimpleBitPack(t1, 2^10 − 1)`, with
/// `(ρ, ρ′, K) = H(ξ ‖ IntegerToBytes(k, 1) ‖ IntegerToBytes(ℓ, 1), 128)` and
/// `H` = SHAKE256 (FIPS 204 Algorithm 6, ML-DSA.KeyGen_internal, line 1).
fn check_verifying_key_layout(vk: &[u8], xi: &[u8]) {
    assert_eq!(vk.len(), 32 + T1_LEN);
    let mut h = Shake256::default();
    h.update(xi);
    h.update(&[DSA_K as u8, DSA_L as u8]);
    let mut rho = [0u8; 32];
    h.finalize_xof().read(&mut rho);
    assert_eq!(&vk[..32], rho, "ρ is not at offset 0");
    assert_eq!(unpack(&vk[32..], 10).len(), DSA_K * 256);
}

#[test]
fn mldsa87_verifying_key_layout() {
    big_stack(|| {
        let doc = fixture("ML-DSA-keyGen-FIPS204");
        for case in cases(group(&doc, 3), 25) {
            check_verifying_key_layout(&field(case, "pk"), &field(case, "seed"));
        }
        let mut rng = TestRng(12);
        for _ in 0..20 {
            let xi: [u8; 32] = rng.bytes();
            let vk = mldsa87::verifying_key(stack(), &Secret::from_bytes(xi)).unwrap();
            check_verifying_key_layout(&vk, &xi);
        }
    });
}

/// What is wrong with a signature's encoding, if anything
/// (FIPS 204 Algorithm 27 sigDecode, Algorithm 21 HintBitUnpack, and the
/// `‖z‖∞ < γ1 − β` test of Algorithm 8).
fn signature_layout_fault(sig: &[u8]) -> Option<&'static str> {
    if sig.len() != C_TILDE_LEN + Z_LEN + HINT_LEN {
        return Some("length");
    }
    let z = unpack(&sig[C_TILDE_LEN..C_TILDE_LEN + Z_LEN], 20);
    assert_eq!(z.len(), DSA_L * 256);
    // BitPack(z, γ1 − 1, γ1) stores γ1 − z.
    if z.iter()
        .any(|raw| (GAMMA1 - i64::from(*raw)).abs() >= GAMMA1 - BETA)
    {
        return Some("z out of range");
    }
    let hint = &sig[C_TILDE_LEN + Z_LEN..];
    let (positions, cuts) = hint.split_at(OMEGA);
    let mut index = 0usize;
    for cut in cuts {
        let cut = usize::from(*cut);
        if cut < index || cut > OMEGA {
            return Some("hint cut");
        }
        let first = index;
        while index < cut {
            if index > first && positions[index - 1] >= positions[index] {
                return Some("hint positions not increasing");
            }
            index += 1;
        }
    }
    if positions[index..].iter().any(|p| *p != 0) {
        return Some("hint padding not zero");
    }
    None
}

/// Every official signature is canonical under the hand-written decoder.
#[test]
fn mldsa87_official_signatures_have_the_layout() {
    let groups: [(&str, &[u64]); 2] = [
        ("ML-DSA-sigGen-FIPS204", &[5, 12, 17, 24]),
        (
            "ML-DSA-sigGen-FIPS204-tr1",
            &[9, 11, 22, 24, 33, 35, 46, 48],
        ),
    ];
    let mut checked = 0;
    for (name, tgs) in groups {
        let doc = fixture(name);
        for tg in tgs {
            for case in cases(group(&doc, *tg), 15) {
                assert_eq!(signature_layout_fault(&field(case, "signature")), None);
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 180);
}

/// pq-core's signatures are canonical too, and each hand-made encoding fault
/// is refused. The base is an official signature that pq-core accepts.
#[test]
fn mldsa87_hand_laid_signature_faults_are_refused() {
    big_stack(|| {
        let mut rng = TestRng(13);
        for _ in 0..10 {
            let seed = Secret::from_bytes(rng.bytes());
            let sig =
                mldsa87::sign(stack(), &seed, b"layout", b"", Hedge::Random(&mut rng)).unwrap();
            assert_eq!(signature_layout_fault(&sig), None);
        }

        let doc = fixture("ML-DSA-sigGen-FIPS204-tr1");
        let case = &cases(group(&doc, 9), 15)[0];
        let vk = field(case, "pk");
        let message = field(case, "message");
        let context = field(case, "context");
        let good: [u8; 4627] = array(case, "signature");
        mldsa87::verify(stack(), &vk, &message, &context, &good).unwrap();
        let refused = |sig: &[u8], fault: Option<&'static str>| {
            assert_eq!(signature_layout_fault(sig), fault);
            assert_eq!(
                mldsa87::verify(stack(), &vk, &message, &context, sig),
                Err(Error::InvalidSignature),
                "{fault:?}"
            );
        };

        let z_at = C_TILDE_LEN;
        let hint_at = C_TILDE_LEN + Z_LEN;
        let set_z = |index: usize, raw: u32| {
            let mut z = unpack(&good[z_at..hint_at], 20);
            z[index] = raw;
            let mut sig = good;
            sig[z_at..hint_at].copy_from_slice(&pack(&z, 20));
            sig
        };
        // z = γ1 − raw. raw = β gives z = γ1 − β, the first value out of
        // range; raw = 2γ1 − β gives −(γ1 − β). First and last coefficient.
        for index in [0, DSA_L * 256 - 1] {
            refused(&set_z(index, BETA as u32), Some("z out of range"));
            refused(
                &set_z(index, (2 * GAMMA1 - BETA) as u32),
                Some("z out of range"),
            );
            refused(&set_z(index, 0), Some("z out of range"));
            // One step inside the range: well-formed, but not this signature.
            let inside = set_z(index, BETA as u32 + 1);
            if inside != good {
                refused(&inside, None);
            }
        }

        let cuts: Vec<usize> = good[hint_at + OMEGA..]
            .iter()
            .map(|c| usize::from(*c))
            .collect();
        let total = cuts[DSA_K - 1];
        assert!(
            total < OMEGA,
            "the base signature leaves no padding to alter"
        );
        // A non-zero byte in the padding after the last position.
        let mut sig = good;
        sig[hint_at + total] = 1;
        refused(&sig, Some("hint padding not zero"));
        let mut sig = good;
        sig[hint_at + OMEGA - 1] = 0xff;
        refused(&sig, Some("hint padding not zero"));
        // A cut past ω.
        let mut sig = good;
        sig[hint_at + OMEGA + DSA_K - 1] = OMEGA as u8 + 1;
        refused(&sig, Some("hint cut"));
        // Cuts that go down: the last one below the one before it.
        assert!(
            cuts[DSA_K - 2] >= 1,
            "the base signature has no hint before the last polynomial"
        );
        let mut sig = good;
        sig[hint_at + OMEGA + DSA_K - 1] = cuts[DSA_K - 2] as u8 - 1;
        refused(&sig, Some("hint cut"));
        // A repeated position, and positions out of order, inside one polynomial.
        let (start, end) = (0..DSA_K)
            .map(|i| (if i == 0 { 0 } else { cuts[i - 1] }, cuts[i]))
            .find(|(start, end)| end - start >= 2)
            .expect("a polynomial with two hints");
        let mut sig = good;
        sig[hint_at + start + 1] = sig[hint_at + start];
        refused(&sig, Some("hint positions not increasing"));
        let mut sig = good;
        sig.swap(hint_at + start, hint_at + end - 1);
        refused(&sig, Some("hint positions not increasing"));
    });
}

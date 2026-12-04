<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-129 — Post-quantum cryptography findings, 2026-12-04

Research only. Repository snapshot: `a906cb733c9bba2bddc3967cef78afeec48a1ea7`.
No implementation, dependency change, signature policy change, or target build is part of this return.

**Evidence labels apply to every assertion, including table rows:** **[R]** = read directly in repository
source or an upstream raw specification, manifest, report or API response; **[S]** = an attributed secondary
summary; **[U]** = unverified, an inference, a proposed choice, or an estimate, never a measured result.
A paragraph or table introduced with a label inherits that label unless an individual clause overrides it.
An upstream constant-time or verification claim reported as [R] means the claim was read, not independently
proved here. No secondary summaries are used as authority for bytes, sizes, licences or audit coverage.

[U] **Recommendation:** first fix/qualify the random source, then add `X25519MLKEM768` to both TLS paths,
with an explicit compatibility policy. Design dual-required update/image authentication before updates ship.
Do not describe the whole system as post-quantum: Wi-Fi, public-web authentication, boot firmware, password
entropy, and short integrity fields remain separate problems. Prefer a small pure-Rust KEM integration for
our unusual target, conditional on conformance and side-channel gates; compare it against the existing
AWS-LC-backed rustls hybrid implementation before selecting the build route.

[R] The local semantic-search health request to `http://127.0.0.1:8404/health` returned connection refused.
Discovery therefore used `rg` and direct reads, as permitted by `AGENTS.md`. The review covered `kernel/`,
`userland/`, `tools/`, `boot/`, root and standalone lockfiles, and `third_party/`, including browser patched
and vendor trees and bundled engine build utilities. Searches included RSA, ECDSA/EdDSA, DH/SAE, TLS
providers, signing/verification, wrapping, AEAD, hashes, KDFs and random-source call sites.
[U] Negative inventory findings below are bounded source-search results, not proof about opaque firmware,
external build machines or every possible feature combination. Presence in a lockfile is not execution.

## 1. Inventory: asymmetric cryptography

[R] Runtime/library versions are resolved lockfile versions, not manifest lower bounds. Root `Cargo.lock`
contains rustls **0.23.47**, rustls-rustcrypto **0.0.2-alpha**, x25519-dalek **2.0.1**, p256 **0.13.2**,
p384 **0.13.1**, ed25519-dalek **2.2.0**, rsa **0.9.10**, ring **0.17.14**, and rustls-webpki
**0.102.8 and 0.103.17**. The standalone `userland/fetch-broker/Cargo.lock:688` resolves rustls
**0.23.46** and webpki **0.102.8 and 0.103.16**. These closures must be reviewed separately.
The manifest constraints `0.23.34` in `userland/libneo/Cargo.toml:25` and
`userland/fetch-broker/Cargo.toml:39` do not pin that version.

[R] In the following tables, `B/` expands to
`third_party/ot61-browser/patched/servo-script-webcrypto-0.8.0/`, `V/` to
`third_party/ot61-browser/vendor/`, and `M/` to
`third_party/ot61-mozjs/vendor/mozjs-138c9470/mozjs-sys/mozjs/third_party/python/`.
The unpatched WebCrypto vendor copy duplicates the same algorithm families; patched `B/` is the wired copy
(`userland/script-closure-probe/Cargo.toml:439`).

| [R] Use and source | Algorithm and library | Image / feature / other party |
|---|---|---|
| TLS client key agreement, `userland/libneo/src/tls.rs:211`, `:224`; dependency `userland/libneo/Cargo.toml:25` | rustls 0.23.47 / rustls-rustcrypto 0.0.2-alpha: X25519, secp256r1, secp384r1 ECDHE. Provider `src/kx.rs:108` lists only these three groups; no KEM | Linked by product userland; actual connections depend on network service/capability use. Peer: HTTPS server; integration fixtures also exercise an in-OS server. No evidence every image boots with an active TLS connection |
| Broker TLS agreement, `userland/fetch-broker/src/tls.rs:113` | Same provider/curves, rustls 0.23.46; TLS 1.3 **and TLS 1.2** enabled | Separate standalone broker/scenario, not proof of product deployment: `tools/xtask/src/main.rs:6239`, `:9201`. Peer: fetched web origin |
| TLS certificate and handshake verification, `userland/libneo/src/tls.rs:217`, `userland/fetch-broker/src/tls.rs:107` | Provider `src/verify.rs:12`: RSA-PKCS1-v1.5 / RSA-PSS with SHA-256/384/512; ECDSA P-256/P-384 with SHA-256/384; Ed25519. Libraries rsa, p256, p384, ed25519-dalek above, webpki certificate path handling | Active TLS surfaces; root stores populated from caller certificates. Web server / issuing CAs. Both clients use `with_no_client_auth`, so no client certificate signature is generated |
| TLS server signing/key loading, `userland/libneo/src/tls.rs:234`, `:245` | PKCS#8 private key, rustls-rustcrypto `src/sign.rs` supports classical signing families; actual algorithm is the supplied key's algorithm | Helper and fixture server, not a shipped update signer. Peer: connecting TLS client. Private key is loaded, not encrypted by a public-key envelope here |
| WPA3-Personal SAE H2E, `kernel/src/net/wpa/sae.rs:53`, `:172`, `:228`, `:268`; state machine `kernel/src/net/wpa/sae_sm.rs` | Group 19 P-256 password-authenticated key exchange, p256 0.13.2; shared point → HMAC/HKDF-SHA256 PMK | Implemented behind `wifi` (`kernel/Cargo.toml:374`), not default kernel features. Peer: Wi-Fi AP. P-256 SAE is quantum-vulnerable even though PMK is 256 bits |
| WPA2 PSK, `kernel/src/net/wpa/kdf.rs:27` | **No asymmetric scheme**: password → PBKDF2 PMK, symmetric four-way handshake | AP; relevant exclusion so it is not misclassified as DH |
| Browser WebCrypto ECDH, `B/subtlecrypto/ecdh_operation.rs:49`; X25519 `:34` in `x25519_operation.rs`; X448 `:35` in `x448_operation.rs` | p256/p384/p521 0.14.0; x25519-dalek 3.0.0; x448 0.14.0-pre.12 | Dormant `subtlecrypto`; page chooses peer keys. Not browser HTTPS transport |
| Browser WebCrypto signing/verification, `B/subtlecrypto/ecdsa_operation.rs:28`, `:119`; `ed25519_operation.rs:28`, `:52`; `ed448_operation.rs:35`, `:76`; `rsa_pss_operation.rs:27`, `:98`; `rsassa_pkcs1_v1_5_operation.rs:27`, `:80` | ECDSA P-256/384/521; Ed25519, Ed448; RSA-PSS, RSA-PKCS1-v1.5. ecdsa 0.17.0; ed25519-dalek 3.0.0; ed448-goldilocks 0.14.0-pre.15; rsa 0.10.0-rc.19 | Dormant feature. Page/application supplies signing keys and counterpart; no OS trust policy supplied by these APIs |
| Browser public-key encryption / wrapping and private-key import/export, `B/subtlecrypto/rsa_oaep_operation.rs:7`, `B/subtlecrypto/rsa_common.rs:175`, `:611`; wrapping dispatcher `B/subtlecrypto.rs:1451`, `:1652` | RSA-OAEP with SHA-1/256/384/512; rsa 0.10.0-rc.19. SPKI/PKCS#8/JWK encodings. `wrapKey` may encrypt serialized key bytes with RSA-OAEP (or a symmetric algorithm) | Dormant feature. Page chooses recipient and persisted/exported key. An encoding is not encryption. No OS public-key vault wrapping found |
| Browser PQ KEM, `B/subtlecrypto/ml_kem_operation.rs:28`, `:96`, `:173`; hybrid `B/subtlecrypto/hybrid_kem_operation.rs:27`, `:73` | ML-KEM-512/768/1024, ml-kem 0.3.3; ML-KEM-768-X25519 through x-wing 0.1.1 | Dormant. Application KEM API, not rustls's TLS named-group implementation; X-Wing and TLS use different combiners |
| Browser PQ signatures, `B/subtlecrypto/ml_dsa_operation.rs:29`, `:109` | ML-DSA-44/65/87, ml-dsa 0.1.1 | Dormant; arbitrary page key/peer. Pin requires hardening review before enabling (§4) |
| Alternate TLS implementations in browser closure, `V/rustls-0.23.47/src/crypto/aws_lc_rs/pq/mod.rs:14`, `V/rustls-0.23.47/src/crypto/ring/kx.rs`; older rustls 0.23.46 mirrors these | AWS-LC hybrid + classical signatures/ML-DSA capabilities, or ring classical KX/signatures. Source availability is feature dependent | Not the active libneo provider. `third_party/ot61-browser/stubs/ring-0.17.14/src/lib.rs:3` is an **empty** stand-in. The probe patches it at `userland/script-closure-probe/Cargo.toml:377`; cannot provide real cryptography |
| Bundled engine build utilities, `M/rsa/rsa/pkcs1.py:172`, `:204`, `:320`, `:342`; `M/ecdsa/ecdsa/keys.py`; `M/ecdsa/ecdsa/ecdh.py` | Python rsa 4.9-family and ecdsa 0.19.1 per `M/pyproject.toml:20`, `:55`: RSA encryption/signatures, ECDSA/EdDSA, ECDH utility APIs | Host tooling/vendor code and its tests, not target userland or network trust. No product signer invocation found. Exact executed host version is [U] until its Python environment is inspected |
| Updates, base images and package publisher signatures, `docs/THINK-2026-07-10-ot51-update-rollback-model.md:40`, `:126`; `docs/OPEN-THREADS.md:43`, `:110` | Planned hash + publisher signature. Offline root authorizes replaceable release key; binary manifest, NeoFS anti-rollback counter already decided. **No implementation algorithm/library/version selected** | Planned L3/OT-44 distribution. Peers: our release infrastructure / third-party publishers. No existing Ed25519 update verifier to “upgrade” |
| Existing boot/install integrity, `kernel/src/boot_modules.rs:105`, `kernel/src/boot_model_logic.rs:205`, `kernel/src/install_bundle_logic.rs:261`, `kernel/src/installer.rs:135` | BLAKE3 checks/pins, **not public-key signatures** | Product/install paths and optional bundle features; compare supplied content to pinned/recorded hashes. They do not authenticate a new publisher key |
| Firmware Secure Boot, `docs/THINK-2026-10-27-ot87-installer.md:910`, `:919` | Support deferred; no in-repository firmware signature-verification library identified | Test/install prerequisite is Secure Boot off. Firmware vendor is the outside verifier. OS dual signatures alone cannot change its trust anchors |

[R] WebCrypto feature boundary: `B/lib.rs:11`, `:13` gates the modules; `B/Cargo.toml:33` enables
`subtlecrypto` and its optional crypto dependencies. `third_party/ot61-browser/patched/servo-script-0.8.0/Cargo.toml:54`
forwards it, while `userland/script-closure-probe/Cargo.toml:43` does not request it. The bundled script
lockfile, not root `Cargo.lock`, carries the PQ crates (`third_party/ot61-browser/patched/servo-script-0.8.0/Cargo.lock:3388`,
`:3405`). No SSH, IPsec, HPKE service, WPA-Enterprise/802.1X implementation, or public-key disk-key wrapping
was identified in product paths. [U] Future upstream browser features and opaque device firmware must get their
own inventory when enabled; a disabled upstream API is not a product security promise.

## 2. Inventory: symmetric cryptography and hashing

[U] Assessment model: ideal quantum key search/preimage search can reduce an n-bit exhaustive search to
roughly 2^(n/2) queries; generic collision search can approach 2^(n/3). These are conservative query-model
comparisons, not forecasts of physical attack cost. A 256-bit cipher key meets the requested key-width
criterion; an ideal 256-bit hash meets a 128-bit **preimage** criterion, not a 128-bit quantum **collision** criterion.
NIST categories in §3 must not be relabelled as exact quantum bit strengths.
A MAC's online forgery bound, attempt limits, and access model matter: do not automatically halve every
authentication tag or claim a 128-bit tag certifies 128-bit quantum authentication. Nonces, salts, UUIDs and
checksums are not secret keys. A long KDF output cannot manufacture password entropy.

[R] The [BLAKE3 design document §4.1](https://raw.githubusercontent.com/BLAKE3-team/BLAKE3-specs/master/blake3.pdf),
downloaded raw and read locally, targets 128-bit security for all its goals, including preimage and collision,
despite its 256-bit default output. [U] The ideal-query estimates above are only screening tools;
this report does not certify BLAKE3 as giving 128-bit post-quantum preimage resistance. Keep its existing
checksum roles distinct from new high-assurance signed content commitments.

[R] Shared versions: ChaCha20-Poly1305 0.10.1, ChaCha20 0.9.1, Poly1305 0.8.0; AES 0.8.4,
AES-GCM 0.10.3, CCM 0.5.0, CMAC 0.7.2, SHA-1 0.10.6, SHA-2 0.10.9, HMAC 0.12.1,
HKDF 0.12.4, PBKDF2 0.12.2, BLAKE3 1.8.5, Argon2 0.5.3 (internally BLAKE2 0.10.6).
Argon2 uses BLAKE2b-512 (512-bit intermediate hash) and its variable-length H′ expansion;
the shared vault/login entry point requests 256 output bits (`userland/vault-core/src/lib.rs:104`).
These are root lockfile resolutions; browser versions differ and are listed separately.

| [R] Consumer / enforcing source | Primitive, key/output/tag lengths | [U] Meets width / security boundary? |
|---|---|---|
| Vault `userland/vault-core/src/lib.rs:23`, `:51`, `:87`, `:127`, `:135`; ADR-075 §3 | Argon2id v0x13, 64 MiB, t=3, p=1, 32-byte master output; 16-byte salt. ChaCha20-Poly1305 32-byte key, 12-byte nonce, 16-byte tag; authenticated header | Key width yes, secrecy bounded by master password and Argon2 cost. Keep full tag, enforce per-key nonce limits. Core implemented; Phase-B scenario exists at `tools/xtask/src/main.rs:4191`; ADR header still says Phase B deferred, so neither header nor host KAT alone proves product vault integration |
| Sign-in `userland/login-core/src/lib.rs:33`, `:231`, `:263`, `:304` | Same Argon2id; verifier 32 bytes; recovery verifier truncated to 24 bytes; recovery code 20 base32 symbols = at most 100 random bits; salt/account ID 16 bytes | Main output width yes, password entropy unknown. Recovery secret fails a 128-bit exhaustive-search target even classically; ideal quantum search ≈50 bits, not 96 bits merely because its verifier has 192 bits |
| Sign-in/settings checksums `userland/login-core/src/lib.rs:40`, `:89`, `:472`; `userland/settings-core/src/lib.rs:46`, `:343` | Unkeyed BLAKE3, 16-byte credential/settings checksums and 8-byte attempts-record checksum | 128/64-bit checksum fields are short. Corruption detection only: anyone able to rewrite can recompute them; widening alone adds no authentication. Keep this distinction in migration scope |
| TLS libneo `userland/libneo/src/tls.rs:213`, kernel offload `kernel/src/net/tls_record.rs:15` | TLS13_CHACHA20_POLY1305_SHA256: 256-bit key, 96-bit IV, 128-bit tag; transcript SHA-256, HKDF/HMAC-SHA256 (256-bit hash/output blocks) | Cipher width yes. Transcript collision strength is a separate requirement. Offload encrypts records only, has no KEM. Hybrid KX requires no lattice arithmetic in kernel |
| Broker `userland/fetch-broker/src/tls.rs:113`, provider `src/lib.rs:111`, `:243` | TLS 1.2/1.3 AES-128-GCM-SHA256, AES-256-GCM-SHA384, ChaCha20-Poly1305-SHA256; GCM/Poly1305 tags 128 bits, IV 96 bits; TLS1.2 HMAC-based PRF / TLS1.3 HKDF; SHA-256/384, certificate hashes also SHA-512 | AES-128 fails 256-bit key criterion (ideal key search ≈64). AES-256/ChaCha256 pass width. Prefer 256-bit suites if requiring that policy; TLS1.2 remains classical KX |
| WPA2 PMK/PTK/GTK `kernel/src/net/wpa/kdf.rs:27`, `:37`, `:64` | PBKDF2-HMAC-SHA1, 4096 iterations, 256-bit PMK; HMAC-SHA1 PRF (160-bit blocks) produces 384-bit PTK (KCK/KEK/TK each 128), GTK 128 bits | PMK output is long but password and old PRF limit it. Link keys are 128 bits. Do not substitute a private PRF on the wire |
| WPA3 key schedule `kernel/src/net/wpa/sae.rs:63`, `:75`, `:247`, `:268`, `:292` | HKDF-SHA256, HMAC-SHA256; KCK/PMK 32 bytes each, PMKID 16 bytes, confirm 32 bytes; HKDF field-map expansion 48 bytes | KCK/PMK widths yes, but P-256 SAE compromises agreement under Shor. PMKID is an identifier, not an authentication tag |
| EAPOL `kernel/src/net/wpa/eapol.rs:34`, `:121`, `:126` | WPA2 HMAC-SHA1 truncated to 128-bit MIC; SAE descriptor uses AES-128-CMAC, 128-bit MIC with 128-bit KEK/KCK on four-way path | 128-bit link keys fail width; retain mandated tags for interoperability. SHA-1 collision attacks are not automatically HMAC key recovery |
| CCMP `kernel/src/net/wpa/ccmp.rs:39`, `:43`, `:46` | AES-128-CCM; 13-byte nonce, **64-bit MIC** | Short key and short tag. No CCMP-256/GCMP-256 implementation identified here; upgrading requires AP/chip/AKM support |
| Management PMF `kernel/src/net/wpa/bip.rs:45`, `:127`, `:136` | AES-128-CMAC, truncated **64-bit** MIC, 48-bit IPN | Short key/tag. PMF is not PQ authentication |
| Group-key wrapping `kernel/src/net/wpa/keywrap.rs:2`, `:73` | RFC3394 AES-128 key wrap/unwrap, 128-bit KEK, 64-bit integrity register | Symmetric wrapping; no public-key encapsulation. Short-key and protocol constraints remain |
| NeoFS `kernel/src/fs/neofs/format.rs:100`, `:142`, `:188`, `:296`; inode content `kernel/src/fs/neofs/inode.rs:2381` | BLAKE3 256-bit content/root/free-map hashes and checksums; mkfs mirror `tools/neofs-mkfs/src/format.rs` | Width fits an ideal 128-bit preimage / ≈85-bit quantum collision model, not a BLAKE3 PQ guarantee. Its design targets 128-bit classical security. Root authentication is not supplied by an unkeyed hash |
| Action log `userland/action-log-core/src/lib.rs:29`, `:154`, `:237` | Unkeyed BLAKE3 truncated to **128-bit** previous-record hash | Fails 128-bit PQ preimage target (≈64); generic collisions ≈43. Full log replacement/truncation can be recomputed without an externally trusted head; width alone does not make an audit trail authoritative |
| Agent memory `userland/neo-arthur/src/memory_crypto.rs:30`, `:100`, `:136`, `:169`; key generation `userland/neo-arthur/src/memory_encryption.rs:40` | ChaCha20-Poly1305, 256-bit per-category keys, 96-bit nonce, 128-bit tag; key + 128-bit counter stored in raw `.key` bytes; low 96 counter bits form nonce | Key width yes; possession of `.key` defeats encryption regardless of PQ. Feature `arthur-memory-encryption` is optional (`userland/neo-arthur/Cargo.toml:45`). Counter wrap must be bounded at nonce width, not merely u128 width |
| Boot modules / install bundle `kernel/src/boot_modules.rs:105`, `kernel/src/install_bundle_logic.rs:261`; host builder `tools/xtask/src/main.rs:9371` | BLAKE3 32-byte hashes/pins, not a MAC/signature | Preimage width passes the naive model; full PQ strength is unverified. New signed-manifest design must specify collision-resistant content digests independently |
| Other BLAKE3 consumers `kernel/src/drivers/block/write_guard_logic.rs:141`, `kernel/src/drivers/block/claim_logic.rs:274`, `kernel/src/ai/sharing.rs:87`; `userland/login-core/src/lib.rs:370` | 256-bit disk markers/claims, tensor dedup, metadata hashes; host icon/build/sysroot content stamps (`tools/xtask/src/main.rs:11221`) | Mostly identity/integrity/cache checks. Need trusted anchor or exact-byte comparison if elevated to adversarial authentication |
| IPv6 address generation `kernel/src/net/ipv6.rs:274` | BLAKE3 first 8 bytes → 64-bit interface identifier | Not a cryptographic authenticator or a 256-bit secret; widening cannot change IPv6 IID format |
| RNG `kernel/src/rng/drbg.rs:19`, `:44`, `:52`, `:79`, `:93`; `kernel/src/rng/entropy.rs:16` | ChaCha20 256-bit seed/key, 96-bit zero initial nonce; SHA-256 seed mix; four 64-bit RDRAND words XOR timer samples; reseed at 10,000 calls or 2^20 counted blocks | Width yes, entropy/health guarantee **no**, see OT-122 and §7. Comment's “60s” is not a timer check in `fill_bytes`. Reseed comment says previous state, but code mixes fresh input + counters, not the previous key |

[R] The active CSPRNG API `kernel/src/rng/mod.rs:59` serves `SYS_GETRANDOM`, syscall dispatch
`kernel/src/arch/x86_64/syscall.rs:1389`. `userland/libneo/src/lib.rs:96` registers the getrandom 0.2 custom
backend, first uses the syscall, and **on ENOSYS falls back to direct RDRAND** (`:114`), with no CPUID or
all-ones health check. The vault's direct-syscall policy must not be generalized to all TLS consumers.
Product kernel features include `kernel-rng` (`tools/xtask/src/main.rs:8513`); tests use a deterministic
seed (`kernel/src/rng/mod.rs:39`). The newer `std` overlay also routes randomness to the syscall
(`userland/neoplutarch-std-overlay/std/neoplutarch_rt.rs:232`, `random_neoplutarch.rs:22`).

[R] Dormant WebCrypto symmetric/hash inventory, `B/Cargo.toml:33`, `B/subtlecrypto.rs:4756` and the
adjacent algorithm registration table / operation modules: AES-CBC/CTR/GCM/OCB and AES-KW use
128/192/256-bit keys; GCM accepts variable tag lengths (32–128 bits); ChaCha20-Poly1305 uses 256-bit
key/96-bit nonce/128-bit tag. HMAC has caller-selected key length and SHA-1/256/384/512; SHA-1 digest
160 bits, SHA-256/384/512 256/384/512 bits; SHA-3/SHAKE/cSHAKE and K12 have algorithm/caller-selected
outputs. HKDF/PBKDF2 output length and password cost are caller selected; Argon2d/i/id are also exposed.
The operation entry points and sizes are recorded below; the feature is off for all rows.

| [R] Dormant operation / file:line | Key/output/tag bits |
|---|---|
| `B/subtlecrypto/aes_cbc_operation.rs:24`, `aes_ctr_operation.rs:28` | AES key 128/192/256; CBC IV/counter block 128, no MAC supplied by either mode |
| `B/subtlecrypto/aes_gcm_operation.rs:26`, `aes_ocb_operation.rs:30` | AES key 128/192/256; GCM tag 32/64/96/104/112/120/128; OCB tag 64/96/128 |
| `B/subtlecrypto/aes_kw_operation.rs:20` | AES wrapping key 128/192/256, 64-bit integrity register |
| `B/subtlecrypto/chacha20_poly1305_operation.rs:26` | Key 256, nonce 96, tag 128 |
| `B/subtlecrypto/hmac_operation.rs:28`, `:95` | Caller-selected key; SHA-1/256/384/512 output 160/256/384/512 |
| `B/subtlecrypto/hkdf_operation.rs:22`, `pbkdf2_operation.rs:22` | HMAC-selected SHA family; requested derived length, password cost selected by caller |
| `B/subtlecrypto/argon2_operation.rs:20` | Argon2d/i/id, caller-selected memory/passes/lanes/output |
| `B/subtlecrypto/sha_operation.rs:13`, `sha3_operation.rs:13` | SHA-1 160, SHA-2 256/384/512; SHA3-256/384/512 |
| `B/subtlecrypto/cshake_operation.rs:13`, `turboshake_operation.rs:13`, `kangarootwelve_operation.rs:12` | cSHAKE128/256, TurboSHAKE128/256, KT128/256; caller-selected output length; security-family suffix is not output length |
| `B/subtlecrypto/kmac_operation.rs:28`, `:89` | KMAC128/256; caller-selected key and output length |

[R] The browser's SHAKE support is also a primitive dependency of PQ and XOF operations; it is not an
additional network suite. Short XOF output or caller-selected short keys do not establish a uniform security level.
Browser closure versions are AES 0.9.3, aes-gcm 0.11.1, aes-kw 0.3.1, cbc 0.2.1, ctr 0.10.1,
ocb3 0.2.0, chacha20poly1305 0.11.0, HMAC/HKDF/PBKDF2 0.13.0, Argon2 0.6.0,
SHA-2 0.11.1, SHA-3 0.12.0, shake 0.1.0, k12 0.5.1. They are not additional active OS ciphers.
[U] Enabling WebCrypto cannot promise a global 256-bit-key policy while pages can request AES-128,
short GCM tags or weak passwords. Compression CRC/Adler, hash maps and build IDs are non-cryptographic
checks/identifiers and are not candidates for a PQ algorithm swap.

## 3. The standards, exactly

[R] The PDFs were downloaded as binary files directly from NIST, parsed locally with `pypdf`, and the
following tables were read in those files, not a summarizing fetch. SHA-256 of the fetched artifacts:

| Published raw standard | SHA-256 |
|---|---|
| [FIPS 203](https://nvlpubs.nist.gov/nistpubs/FIPS/NIST.FIPS.203.pdf) | `fe1f12f32a7e44ec9fdebbf400cda843a40b506dee676725234dc6f7923b6cac` |
| [FIPS 204](https://nvlpubs.nist.gov/nistpubs/FIPS/NIST.FIPS.204.pdf) | `57239b9f84c03227eda3ca0991204dc7764c79af9ce2e6824eda774918d46b6b` |
| [FIPS 205](https://nvlpubs.nist.gov/nistpubs/FIPS/NIST.FIPS.205.pdf) | `8ef34228276f3386d23cb0da8c14592b8cfb0db3358016bba64df7a004f8d13d` |

[R] NIST also lists **potential corrections**, not an amended standard. Both raw spreadsheets were
fetched and parsed locally: [FIPS 203 corrections](https://csrc.nist.gov/files/pubs/fips/203/final/docs/fips-203-potential-updates.xlsx),
SHA-256 `edf899c89762449f43d7713883caeefc2e4ae9ae98d5a76b339547db22cb3ac7`;
[FIPS 204 corrections, updated 2026-07-31](https://csrc.nist.gov/files/pubs/fips/204/final/docs/fips-204-potential-updates.xlsx),
SHA-256 `5bc93ce63bc647e6d1d456cb2d3a171426c15aca4a7a0e0edd40d08b7a34c793`.
They do not change the key/ciphertext/signature sizes below. ML-DSA corrections include message-domain
notation, hint bounds and signing-loop analysis (minimum allowable loop-limit correction **814 → 821**).
[U] Qualification must reconcile candidate rejection limits/domain handling with these corrections and
ACVP profiles; do not implement ambiguous explanatory prose in preference to the specified algorithm.

[R] Sizes below are **bytes**, raw algorithm encodings, excluding certificates/ASN.1/container overhead.
Expanded secret keys differ from compact regeneration seeds. A KEM creates a shared secret; it is not a
signature and it does not directly encrypt arbitrary files.

| FIPS 203 §8 Table 3 / security text | NIST category | Encapsulation/public key | Decapsulation/private key | Ciphertext | Shared secret |
|---|---:|---:|---:|---:|---:|
| ML-KEM-512 | 1 | 800 | 1632 | 768 | 32 |
| ML-KEM-768 | 3 | 1184 | 2400 | 1088 | 32 |
| ML-KEM-1024 | 5 | 1568 | 3168 | 1568 | 32 |

[R] ML-KEM key generation consumes independent 32-byte `d` and `z`; compact seed storage is 64 bytes.
FIPS 203 recommends 768 as the default with margin/performance tradeoff; that does not certify any particular
library or our RNG.

| FIPS 204 §4 Tables 1–2 | NIST category | Public key | Expanded private key | Signature |
|---|---:|---:|---:|---:|
| ML-DSA-44 | 2 | 1312 | 2560 | 2420 |
| ML-DSA-65 | 3 | 1952 | 4032 | 3309 |
| ML-DSA-87 | 5 | 2592 | 4896 | 4627 |

[R] ML-DSA key regeneration seed is 32 bytes. Hedged signing consumes a 32-byte random value;
deterministic signing is also specified. External pure signing includes a domain prefix and context
(up to 255 bytes); internal signing/KAT APIs and HashML-DSA are distinct interfaces.

| FIPS 205 §11 Table 2; private key 4n from §9.1 | NIST category | Public key 2n | Private key 4n | Signature |
|---|---:|---:|---:|---:|
| SLH-DSA-SHA2-128s | 1 | 32 | 64 | 7856 |
| SLH-DSA-SHAKE-128s | 1 | 32 | 64 | 7856 |
| SLH-DSA-SHA2-128f | 1 | 32 | 64 | 17088 |
| SLH-DSA-SHAKE-128f | 1 | 32 | 64 | 17088 |
| SLH-DSA-SHA2-192s | 3 | 48 | 96 | 16224 |
| SLH-DSA-SHAKE-192s | 3 | 48 | 96 | 16224 |
| SLH-DSA-SHA2-192f | 3 | 48 | 96 | 35664 |
| SLH-DSA-SHAKE-192f | 3 | 48 | 96 | 35664 |
| SLH-DSA-SHA2-256s | 5 | 64 | 128 | 29792 |
| SLH-DSA-SHAKE-256s | 5 | 64 | 128 | 29792 |
| SLH-DSA-SHA2-256f | 5 | 64 | 128 | 49856 |
| SLH-DSA-SHAKE-256f | 5 | 64 | 128 | 49856 |

[R] SLH-DSA generation consumes three n-byte seeds; private encoding also contains the derived root.
`s` optimizes size, `f` signing speed. Categories are 1/3/5, **not** 128/192/256 quantum-bit claims.
FIPS 205 states its signature-count bound (up to 2^64 per key) and separates EUF-CMA from stronger
message-binding properties (§11); a raw signature-size comparison does not settle the whole trust design.

[R] Category anchors are: 1/3/5 compare with generic AES-128/192/256 key search; 2/4 compare with
SHA-256/384 collision search. In particular ML-DSA-44 is **category 2**, not category 1 or “level 128”.
[U] If the product requirement literally means the idealized 128-bit quantum key-search target everywhere,
category-3 ML-KEM-768 should not be casually presented as satisfying it; request an explicit category-5
policy and measure its protocol/implementation cost.

### TLS 1.3 hybrid agreement

[R] As checked 2026-12-04, [RFC 10024](https://www.rfc-editor.org/rfc/rfc10024.txt) (August 2026,
Standards Track / Proposed Standard) defines `X25519MLKEM768` and the P-256/P-384 combinations.
[IANA's raw supported-groups registry](https://www.iana.org/assignments/tls-parameters/tls-parameters-8.csv)
assigns **4588 = 0x11EC** to `X25519MLKEM768`, recommended **Y**, DTLS-OK **Y**, reference RFC 10024.
The old draft's Datatracker API still returns rev 05 with a null RFC field; it is stale relative to the
published RFC and registry, not grounds to call the group experimental.

[R] RFC 10024 §§4.1–4.3: client share = `ML-KEM ek || X25519 public` = **1216 bytes**;
server share = `ML-KEM ciphertext || X25519 public` = **1120 bytes**; input secret =
`ML-KEM secret || X25519 secret` = **64 bytes**, fed through the TLS key schedule. Do not reverse the
components because the group name starts with X25519. Relative to one 32-byte X25519 share in each
flight this adds **1184 client + 1088 server = 2272 bytes**, excluding framing and any extra classical
share. Require X25519 low-order/all-zero rejection and the FIPS encapsulation-key/ciphertext checks.
Neither `X25519Kyber768Draft00` nor X-Wing is wire compatible with this named group.

[R] Published deployment evidence, not a live scan of our endpoints:
[Cloudflare](https://blog.cloudflare.com/post-quantum-visibility/) negotiates it on visitor-facing TLS1.3
when the client supports it, and [its origin rollout](https://blog.cloudflare.com/automatic-key-exchange-for-origins/)
uses measured preferences and warns about multi-packet ClientHello/middlebox failures.
[Mozilla's 2026-12-03 statement](https://blog.mozilla.org/en/mozilla/post-quantum-transition/) says Firefox
supports it and offers hybrid and classical shares. [Cloudflare's client account](https://blog.cloudflare.com/serverless-matrix-homeserver-workers/)
lists Chrome, Firefox and Edge support. [U] Safari/platform-specific support and our chosen update endpoint
were not directly tested; do not infer support from browser brand alone. Deployed classical certificates
can authenticate a hybrid handshake; that protects captured confidentiality, not future signature forgery.

### Signatures, certificates, Wi-Fi and firmware

[R] [RFC 9881](https://www.rfc-editor.org/rfc/rfc9881.txt) (October 2025) specifies pure ML-DSA X.509
identifiers/encodings; [RFC 9909](https://www.rfc-editor.org/rfc/rfc9909.txt) (December 2025) does so for
SLH-DSA, including its specified pure/prehash profiles. Thus “no PQ X.509 standard exists” is false.
[R] [RFC 10073](https://www.rfc-editor.org/rfc/rfc10073.txt) (November 2026, Proposed Standard) now defines
composite ML-DSA with RSA-PSS/PKCS1-v1.5, ECDSA, Ed25519 and Ed448 profiles, combiner/domain/prehash and
encodings. Composite is a single algorithm/key/signature at the protocol boundary. Two separate manifest
signature fields with AND verification are an application policy, not automatically this RFC's composite
format. Implement one precisely; never improvise a concatenation and call it standard-compliant.
[U] Recommend separate typed, domain-bound signature records initially because we control the manifest;
standard composite encoding is a reasonable alternative if certificate/tool interoperability is actually needed.

[R] Public-web availability is a different question: Mozilla's current statement reports private-PKI PQ TLS
authentication support but no publicly trusted PQ certificate authorities yet. [U] Therefore inventory and
plan authentication migration, but do not require arbitrary web servers to present PQ chains now. Alternate
certificate constructions and protocol adoption remain moving work; pin RFC profiles and verifier support
rather than a generic “hybrid certificate” checkbox. [U] Merkle-tree certificate proposals and any
alternative/multiple-certificate negotiation need separate current-draft review before use; their current
revision/status was not established here and they are not prerequisites for our private manifest format.

[R] [IEEE P802.11bt task-group status](https://www.ieee802.org/11/Reports/tgbt_update.htm) reports
PQC AKMs, key establishment/signatures, a PQ password-authenticated exchange and handshake changes under
development; its September 2026 report records draft 1.0 comments and work toward 1.1.
[The official 2026-12-02 timeline](https://www.ieee802.org/11/Reports/802.11_Timelines.htm) lists draft 1.10,
not a published amendment. [U] No finalized, interoperable PQ WPA3-Personal replacement was established by
this research. WPA3's present P-256 SAE does not become PQ by changing a TLS library. No new proprietary
ML-KEM SAE handshake is recommended; retain TLS end-to-end over Wi-Fi and watch the amendment/AP support.

[R] [UEFI's published specification index](https://uefi.org/specifications) lists 2.11;
[2.11 §2.6.5](https://uefi.org/specs/UEFI/2.11/02_Overview.html#cryptographic-algorithm-requirement)
still requires classical SHA-256/RSA capabilities. The current
[firmware vendor requirements](https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/pqc-uefi-secure-boot-requirements-windows-devices)
say **UEFI 2.12 is not yet published**, describe PQ code-first work, ECIT capability discovery, multi-signed
images and planned composite `MLDSA87-ECDSA-P384-SHA512` support. [U] There is concrete work, not “nothing”,
but no published 2.12 profile or evidence our installed firmware verifies it. PQ boot requires firmware/boot
chain/root provisioning and revocation work beyond signing an OS manifest. Do not promise PQ Secure Boot
on the present machines.

## 4. Library survey and ranking

[R] Licence allow-list read in `CLAUDE.md:976`: MIT, Apache-2.0, BSD, zlib, ISC, MPL-2.0, Unicode-3.0,
the explicitly approved dtoa notice, 0BSD, Unlicense/CC0. GPL/LGPL/AGPL code must not be copied.
All candidate choices below require retaining the **actual transitive licence notices**, not just the wrapper's
SPDX string. No code is vendored in this return.

[R] Freshness below is the **last default-branch commit** returned by GitHub's raw commits API, with UTC
committer date, checked 2026-12-04. It is not the release tag or a claim the whole repository is audited.
Manifests and README/security/proof files were fetched at those SHAs. Current rustls main is 0.24 development
and has split provider crates; do not accidentally upgrade the existing 0.23 integration to it.

| [R] Candidate / inspected version | Licence | Last commit UTC / SHA | no_std / target-build answer | Constant-time claims / independent audit |
|---|---|---|---|---|
| [rustls 0.23.47 used; main 0.24-dev](https://github.com/rustls/rustls/tree/110253bf3ece7646a9cf9624b9df37bdde62a465) | Apache-2.0 OR ISC OR MIT | 2026-12-04T14:40:18Z; `110253bf3ece7646a9cf9624b9df37bdde62a465` | Yes with alloc and custom provider. Existing 0.23 integration is in our sources; latest main target build [U]. | Protocol code delegates timing-sensitive primitives. Cure53 report 2020-06-15 covers rustls 0.16.0 or newer and ring/webpki; not a 0.23.47/PQ/provider audit. |
| [0.0.2-alpha used; main 0.1.0-pre.0](https://github.com/RustCrypto/rustls-rustcrypto/tree/69e771683955d7b32c96b11908e9a9b00f0d51fe) | MIT OR Apache-2.0 | 2026-11-09T19:47:10Z; `69e771683955d7b32c96b11908e9a9b00f0d51fe` | Yes, alloc required; current integration exists. No hybrid in used or inspected main KX list. | README warns against production use. Independent provider audit [U] not located; no claim inherited from rustls audit. |
| [ring 0.17.14 used transitively](https://github.com/briansmith/ring/tree/b287c58f1dc2764e98c7c48583c2726ded52e6c7) | ISC / Apache-2.0 / retained per-file notices | 2026-11-07T20:56:22Z; `b287c58f1dc2764e98c7c48583c2726ded52e6c7` | no_std+alloc modes, C/assembly and supported platform glue. No ML-KEM group. Browser stub is unusable as crypto. | Constant-time design/implementation claims require architecture review. Cure53 2020 secondary scope includes ring; exact ring revision not named in inspected report, current version coverage [U]. |
| [aws-lc-rs main 1.19.0](https://github.com/aws/aws-lc-rs/tree/b4606001f381ac3a344f0ba189e443b9dcd0a733) | ISC AND (Apache-2.0 OR ISC) | 2026-12-03T02:01:19Z; `b4606001f381ac3a344f0ba189e443b9dcd0a733` | No: inspected src/lib.rs explicitly requires std. C backend, alloc and OS/CRT randomness; neither custom user target is demonstrated. | AWS-LC crypto, stable APIs do not make target integration audited. Independent report with version/scope [U] not established; FIPS module status is not an audit of our build. |
| [AWS-LC C backend](https://github.com/aws/aws-lc/tree/4eecb79328b6dcd58f7b824c44bf332c8acbe5c1) | Apache-2.0 / ISC / retained component notices | 2026-12-04T04:48:01Z; `4eecb79328b6dcd58f7b824c44bf332c8acbe5c1` | C library, no Rust no_std guarantee. Cross C/assembly, CRT/allocator, entropy hook and platform support required; target [U]. | Source includes constant-time/verified components, not whole-library/whole-OS proof. Exact-version independent PQ audit [U] not established. |
| [ml-kem 0.3.4; browser pin 0.3.3](https://github.com/RustCrypto/KEMs/tree/b26db85a9b44e532a0167333ce34743b6886e22c) | Apache-2.0 OR MIT | 2026-11-17T17:13:22Z; `b26db85a9b44e532a0167333ce34743b6886e22c` | Yes, default alloc in manifest; fixed-size mode possible. Caller RNG; Rust 1.87. Likely portable [U], actual target build unverified. | ctutils/checkct, recent timing/reduction/zeroize hardening. README explicitly says never independently audited. No auditor/date/version to report. |
| [ml-dsa 0.1.2; browser pin 0.1.1](https://github.com/RustCrypto/signatures/tree/69d25bc5ba2f1512104e0341e1155801af28d053) | Apache-2.0 OR MIT | 2026-12-03T20:29:11Z; `69d25bc5ba2f1512104e0341e1155801af28d053` | Yes; disable default getrandom/PKCS8 when unnecessary, inject RNG. Alloc reduces large stack temporaries. Target [U]. | ctutils/checkct and signing rejection handling. README explicitly says never independently audited. 0.1.2 fixes constant-time issues, so do not reuse 0.1.1 unchanged. |
| [slh-dsa 0.2.0](https://github.com/RustCrypto/signatures/tree/69d25bc5ba2f1512104e0341e1155801af28d053) | Apache-2.0 OR MIT | 2026-12-03T20:29:11Z; `69d25bc5ba2f1512104e0341e1155801af28d053` | no_std design; default alloc/PKCS8; caller RNG. Target [U]. | README audit warning; no independent audit claimed. Hash-based arithmetic is not itself evidence of timing resistance. |
| [libcrux-ml-kem 0.0.12 main](https://github.com/celabshq/libcrux/tree/1d6a3ddd667d23fba8980c86a3eef177aa01e929) | Apache-2.0 (workspace manifest) | 2026-12-03T09:46:43Z; `1d6a3ddd667d23fba8980c86a3eef177aa01e929` | Yes, default enables std; disable std/select mlkem768, caller-randomness APIs avoid OS RNG. Pure Rust portable/SIMD; target [U]. | Source secret-independence claim; top README explicitly excludes compiled-binary side-channel verification. Proof table has incomplete cells; no independent exact-version audit located [U]. |
| [libcrux-ml-dsa 0.0.12 main](https://github.com/celabshq/libcrux/tree/1d6a3ddd667d23fba8980c86a3eef177aa01e929) | Apache-2.0 (workspace manifest) | 2026-12-03T09:46:43Z; `1d6a3ddd667d23fba8980c86a3eef177aa01e929` | std default can be disabled; select mldsa65, caller randomness; portable/SIMD and large fixed data. Target [U]. | Verified badge is a maintainer claim, not independent audit. No detailed ML-DSA proof-status file at attempted path; binary timing and independent exact-version audit [U]. |
| [pqcrypto-mlkem 0.1.1 main](https://github.com/rustpq/pqcrypto/tree/c848e392c78c4352a87e2504bd1a6f29419ba3bb) | MIT OR Apache-2.0 wrapper; PQClean per-algorithm notices | 2026-09-16T07:14:28Z; `c848e392c78c4352a87e2504bd1a6f29419ba3bb` | Rust no_std wrapper with C PQClean, alloc; default std/AVX2/NEON; getrandom bridge may panic over FFI. Target [U]. | PQClean constant-time checks are useful, not a commissioned audit. No exact-wrapper audit located [U]. README says UNMAINTAINED, no security fixes; reject for new product use. |
| [pqcrypto-mldsa 0.1.2 main](https://github.com/rustpq/pqcrypto/tree/c848e392c78c4352a87e2504bd1a6f29419ba3bb) | MIT OR Apache-2.0 wrapper; PQClean per-algorithm notices | 2026-09-16T07:14:28Z; `c848e392c78c4352a87e2504bd1a6f29419ba3bb` | Same C build/RNG/alloc issues as mlkem; target [U]. | Same unmaintained warning and unverified independent-audit status; do not select. |
| [fips203 0.5.0](https://github.com/integritychain/fips203/tree/3a35e31ac19f12898875f2669d8bc1873206be40) | MIT OR Apache-2.0 | 2026-11-20T18:34:57Z; `3a35e31ac19f12898875f2669d8bc1873206be40` | no_std, no alloc; disable default-rng, inject rand_core 0.6 RNG. Rust 1.85. Target [U]. | README claims no secret branches except public-seed expansion, source review + dudect; compiler/CPU excluded. No commissioned independent audit located [U]. |
| [fips204 0.5.0](https://github.com/integritychain/fips204/tree/a465e122b2a1f2f71b4f7bf824419f11bdfa66ce) | MIT OR Apache-2.0 | 2026-11-20T18:34:37Z; `a465e122b2a1f2f71b4f7bf824419f11bdfa66ce` | no_std, no alloc; disable default-rng/select parameter set, caller RNG. Rust 1.85. Target [U]. | Claims constant time within an attempt, variable rejection attempts. No commissioned independent audit located [U]. |

[R] Reproducible freshness query: `https://api.github.com/repos/<owner>/<repo>/commits?per_page=1`;
raw files: `https://raw.githubusercontent.com/<owner>/<repo>/<sha>/<path>`.
The libcrux repository redirects from `cryspen/libcrux` to `celabshq/libcrux`. For each candidate the table
links its pinned source tree; manifest licences, feature lists, READMEs and proof claims are read at that pin.

[R] The used rustls-rustcrypto 0.0.2-alpha crate records VCS commit
`838ca01f655335badaec8bbcf0bd03c090da9b92` in its `.cargo_vcs_info.json`;
[its group list](https://raw.githubusercontent.com/RustCrypto/rustls-rustcrypto/838ca01f655335badaec8bbcf0bd03c090da9b92/src/kx.rs)
and [verification table](https://raw.githubusercontent.com/RustCrypto/rustls-rustcrypto/838ca01f655335badaec8bbcf0bd03c090da9b92/src/verify.rs)
are the exact provider sources for the inventory, distinct from current main.
AWS-LC's inspected `LICENSE` explicitly selects BSD-3-Clause for its dual-licensed jitter-entropy component;
s2n-bignum offers Apache-2.0/ISC alternatives. [U] Elect allowed licences and retain notices rather than
rejecting a dual-licensed component merely because another offered option is GPL.

[R] Audit report actually inspected:
[Cure53 TLS-01 PDF](https://raw.githubusercontent.com/rustls/rustls/110253bf3ece7646a9cf9624b9df37bdde62a465/audit/TLS-01-report.pdf),
2020-06-15, scope rustls “0.16.0 or newer”, with ring, webpki, sct and native-certs as secondary scope.
[U] No inferred coverage of our custom provider, its old webpki closure, ML-KEM, ML-DSA, current compiler,
or OS entropy adapter is justified. “No audit located” in the table means this research did not establish
an auditor + date + exact code scope; it is not proof nobody has audited any component.

[R] Pin-specific caveats from raw sources:

- [RustCrypto ML-KEM manifest](https://raw.githubusercontent.com/RustCrypto/KEMs/b26db85a9b44e532a0167333ce34743b6886e22c/ml-kem/Cargo.toml)
  enables `alloc` by default even though its README says defaults are empty. Treat the manifest as authoritative.
  [Its changelog](https://raw.githubusercontent.com/RustCrypto/KEMs/b26db85a9b44e532a0167333ce34743b6886e22c/ml-kem/CHANGELOG.md)
  records removal of secret-dependent CBD lookups in 0.3.3 and additional hardening in 0.3.4.
- [RustCrypto ML-DSA changelog](https://raw.githubusercontent.com/RustCrypto/signatures/69d25bc5ba2f1512104e0341e1155801af28d053/ml-dsa/CHANGELOG.md)
  records constant-time, context-length, zeroization and error-return fixes in 0.1.2. Our browser's 0.1.1
  is dormant, not an acceptable new signing pin without reviewing/backporting these fixes.
- [Libcrux overview](https://raw.githubusercontent.com/celabshq/libcrux/1d6a3ddd667d23fba8980c86a3eef177aa01e929/Readme.md)
  limits verification claims and explicitly says executables are not verified side-channel resistant.
  [ML-KEM proof status](https://raw.githubusercontent.com/celabshq/libcrux/1d6a3ddd667d23fba8980c86a3eef177aa01e929/libcrux-ml-kem/proofs/verification_status.md)
  is incomplete, including generic ind_cpa and NEON arithmetic cells. [U] Do not translate a green badge
  into a proof of the portable/AVX2 path with our compiler; qualify exactly the selected artifact.
- [pqcrypto README](https://raw.githubusercontent.com/rustpq/pqcrypto/c848e392c78c4352a87e2504bd1a6f29419ba3bb/README.md)
  explicitly discontinues updates and security fixes. `pqcrypto-internals/src/lib.rs:26` at that pin calls
  getrandom then `expect` at the C RNG boundary. [U] This is a poor fit for recoverable entropy failures.

### TLS backend choice and target compatibility

[R] The existing rustls **0.23.47** source has its hybrid implementation at
`V/rustls-0.23.47/src/crypto/aws_lc_rs/pq/mod.rs:14` and `pq/hybrid.rs`;
`src/crypto/aws_lc_rs/mod.rs:256` places it in the preferred/default group list. The ring backend
and used RustCrypto provider do not implement it. Merely changing `prefer-post-quantum`, the enum,
Cargo features or group ordering with our current provider cannot supply the missing primitive.

[R] AWS-LC-backed builds need a host C compiler targeting the OS ABI, a native library build (`cc` or
CMake route), assembly processing appropriate to the platform (Perl-generated/prebuilt assembly;
NASM or prebuilt NASM on applicable Windows targets), Rust alloc/std, and backend runtime platform
services, including a working random source. Bindgen/libclang may be needed for an unsupported target;
not every supported target needs all tools. `aws-lc-rs` 1.19.0's raw `src/lib.rs` explicitly says it requires
std; disabling Rust default features is not sufficient to create a no_std port.

[R] Our two targets differ: `userland/x86_64-neoplutarch-user.json:8` uses `os=none`;
`userland/x86_64-unknown-neoplutarch.json:8` uses `os=neoplutarch` with our std/CRT overlay and no dynamic
linking. Existing `neo-crt` and std work are relevant but do not supply AWS-LC's supported-target checks,
C entropy backend or CPU-dispatch proof automatically. The existing RustCrypto provider is pure Rust,
`#![no_std]` with alloc, and uses our getrandom 0.2 route.
[U] **Build answer:** current provider integration is present; PQ candidates have only source-level target
fit assessed here. No new-target `cargo check`, link or QEMU result is claimed. AWS-LC is not demonstrated
buildable on either target as-is; pure Rust candidates are plausible, not verified. A separate disposable
cross-build/link/RNG probe is rung 0, before committing to a provider port.

[U] Ranking for **this OS**, conditional on qualification:

1. **TLS: libcrux ML-KEM portable path + rustls custom-group adapter**, retaining the current classical
   provider, is the first route to probe. It avoids a whole C/std/OS backend port and has explicit proof
   artifacts/caller randomness. Prove no_std/alloc closure, bounds and secret-independent compiled code;
   if that route fails, compare RustCrypto ml-kem **0.3.4+** with the same gates. Neither primitive alone
   supplies the TLS combiner, key-share codec or HRR behavior. Use rustls's existing hybrid implementation
   as protocol prior art, not a private protocol invention.
2. **Updates: RustCrypto ml-dsa 0.1.2+ with Ed25519**, both required, is the first small Rust implementation
   to qualify; compare portable libcrux ML-DSA as an independent oracle/alternative. The ranking is based
   on target fit and maintenance, **not independent audit superiority**. Require an independent security
   review and explicit acceptance of the unaudited implementation before production signing.
3. **AWS-LC/rustls's existing hybrid** is the protocol-integration baseline and may win if the std/CRT/entropy
   probe proves small. On this target its port has more uncertainty than the small custom-group seam.
   Keep it as the alternative; existing FIPS status cannot be transferred to our modified environment.
4. **fips203/fips204** are useful small no-alloc independent conformance comparators and fallback candidates;
   explicit RNG and MSRV fit well, but independent-audit and target proof remain missing.
5. **SLH-DSA** is the diversity option for an infrequently used offline recovery/root path, after verification
   cost measurement; not the first routine release signer. **pqcrypto is rejected** for new use because it
   is explicitly unmaintained, even if its C code can be ported.

[R] Browser reuse boundary: the lockfile is a useful version/provenance lead, not a vendored ML-KEM/ML-DSA
implementation ready to link. The wired WebCrypto feature would pull the whole browser crypto API and its
AWS-LC/OS dependencies. [U] Reuse the maintained primitive crate in a minimal explicit dependency closure;
do not enable WebCrypto to obtain TLS KX, nor use a DOM KEM wrapper as the TLS group. Our SDK's RNG 0.2
adapter does not automatically implement rand_core 0.10/getrandom 0.4; choose caller-provided randomness
and propagate failures. Enabling dormant functionality needs its own dependency/advisory/licence review.

## 5. Known-answer tests and byte-oracle acquisition

[R] Official algorithm validation examples are in the
[NIST ACVP server repository](https://github.com/usnistgov/ACVP-Server/tree/c719d09ba78c58c8a2083f0967c23fafb2e088bc/gen-val/json-files),
commit **`c719d09ba78c58c8a2083f0967c23fafb2e088bc`**, UTC last commit 2026-12-01T19:56:53Z.
Each directory contains registration, prompt, expected results, validation and internalProjection JSON.
The **internalProjection** contains both input and expected output bytes; prompt and expectedResults can
also be joined on `vsId`/`tgId`/`tcId`. The FIPS algorithms and tables specify how to interpret those inputs;
they are not a substitute for complete published keygen/sign/verify fixtures. FIPS 204's appendix NTT
constants are useful intermediate checks, not a complete signature KAT.

[R] Fetch directly, for example (commands are acquisition instructions, not implemented product code):

```sh
curl -fL --output mlkem-keygen.json \
  https://raw.githubusercontent.com/usnistgov/ACVP-Server/c719d09ba78c58c8a2083f0967c23fafb2e088bc/gen-val/json-files/ML-KEM-keyGen-FIPS203/internalProjection.json
sha256sum mlkem-keygen.json
```

[R] This return downloaded **all** the following raw internalProjection files and parsed their JSON.
Use the identical URL prefix and append `<directory>/internalProjection.json`. Pin the complete raw file
hash and selected group/case IDs, preserving all metadata; do not copy hex from a rendered summary.
`-tr1` and non-`-tr1` have different coverage/seed-key profiles: do not silently substitute them.

| Directory | SHA-256 of raw internalProjection.json |
|---|---|
| ML-KEM-keyGen-FIPS203 | `1708c2d54d17a53577cd56694c002ef7a6687baaf05d567a077fee770a56d713` |
| ML-KEM-encapDecap-FIPS203 | `42d4cf0816c9998fd43259ffd28773944be096a94dff2140346fa3f6de75f055` |
| ML-KEM-encapDecap-FIPS203-tr1 | `d27b2713e9080430de259dc7dead23cdbec7debf392f09c0d032d444fe94c87f` |
| ML-DSA-keyGen-FIPS204 | `d4f2771fcb883f8cb77503b6e10416b0e2d4f7c20f5cd4998fa387a3b8ac9c8c` |
| ML-DSA-sigGen-FIPS204 | `ba88872cab864233a00a440bd8702fc6592ab28c46f556d608c82e36a6b0d3b6` |
| ML-DSA-sigGen-FIPS204-tr1 | `b2dc5c6a0659c5550385be95a711fbf324e42707dfc9dd7e048c0c322ad5421e` |
| ML-DSA-sigVer-FIPS204 | `4854f7925098fab1a5d934ad9d18c7173588257fded326749977630d5fe9173a` |
| SLH-DSA-keyGen-FIPS205 | `37e3005b8c9592ea602157e46eb7d9cd17d95455b9c5fc0c1a1a4726609c8592` |
| SLH-DSA-sigGen-FIPS205 | `88ebee9d9aa95a38cd4ecf6c0bb63668782c3af9a931acbcd6364f86e6693347` |
| SLH-DSA-sigGen-FIPS205-tr1 | `bb677c87bd41b20fb1ce429585dc83eddecf9676ada59a54ae2d56bc8094607f` |
| SLH-DSA-sigVer-FIPS205 | `fc63f0985992bad1e68d24a74b3eec2b82199b4a94b06ba7195b61c44ec092d0` |
| SLH-DSA-sigVer-FIPS205-tr1 | `b966888070594b425041e85884ecf27f93281944abb3d9dcf6663a7168791be5` |

[U] Required byte-oracle matrix for a future implementation:

- **ML-KEM**: all parameter sets keyGen (first cases 1, 26, 51); exact full `ek`, `dk`; deterministic
  encapsulation input `m`, ciphertext `c`, secret `k`; valid and implicit-rejection decapsulation; seed and
  expanded key formats; malformed encapsulation key/noncanonical modulus and private-key hash checks.
  For 768, non-tr1 encap group 2/case 26 and decap group 5/case 86 are starting cases. In tr1, pin group
  8/case 152 (encap), group 3/case 43 (seed decap), group 4/case 58 (expanded decap), group 11/cases
  212 onward (encapsulationKeyCheck), group 14/cases 242 onward (decapsulationKeyCheck).
  Rejection is an expected secret derived from the rejected ciphertext, not a handshake-valid result.
- **ML-DSA**: all parameter keyGen; tr1 external pure ML-DSA-65 group 5/case 61 (deterministic, seed key),
  group 7/case 91 (expanded key), group 29/case 421 (hedged, fixed vector randomness), plus contexts and
  external/internal/prehash separation. sigVer group 3 includes case 31 **false** (hint modified), case
  32 **true**, case 33 **false** (message modified). Add repeated hint index, out-of-range norm, wrong
  length, wrong context, alternate-encoding and wrong-key negatives; a round-trip alone misses these.
- **SLH-DSA**: all 12 sets keyGen; selected recovery candidate SHA2-256s keyGen group 9/case 81;
  tr1 sigGen external pure group 29/case 237 deterministic and group 83/case 705 randomized;
  sigVer external pure group 29/cases 393–406 include modified R, FORS and length errors. Test pure,
  prehash, contexts and optional randomness as distinct modes. Run the full vector group before relying
  on any selected first case, especially when first verification cases are deliberately invalid.
- **TLS**: FIPS KATs do not test the combiner. Pin the RFC 10024 layout/secret order, independent peer
  transcript/traffic-secret fixtures, X25519 rejection, FIPS key checks, HRR, fragmented records,
  resumption/group-policy recheck, classical-only peer, policy-forbidden fallback, truncated share and
  duplicate/unknown group negatives. Public endpoints are interoperability evidence, not deterministic KATs.
- **Dual signatures**: fixed encoded manifest and both signatures from independently pinned implementations;
  corrupt either signature/key ID/content digest/context/version/epoch and require failure, including
  cross-release splice and downgrade cases. Do not validate expected bytes by regenerating them with
  the same library under test.

[R] Acquisition cross-checks below were calculated from **decoded raw JSON hex**, not from candidate-library
output. Full long fields should be pinned byte-for-byte from the files above; these checksums locate them:

| Case | Raw field lengths and SHA-256 of decoded expected bytes |
|---|---|
| ML-KEM keyGen tg2/tc26 | ek 1184: `1d36fae0368a910719b0a7f18524d0c4d4bad9f531a6b83d1b61ad2c37e1b165`; dk 2400: `c9080ab64d442e821563837d4212f611ee0f7cdeca271e7f9623a4c7dd2c5a6a` |
| ML-KEM tr1 encap tg8/tc152 | c 1088: `cd69c08eec2e03ea96507e47eb631629e962056c73cb68f9c595a84331babe21` |
| ML-DSA keyGen tg2/tc26 | pk 1952: `2e1ce7bf4fa9e8fe95222ee73e72656b3fda0c15b5f0fc0f5906f4a20254c9e7`; sk 4032: `62d32c82bfb6a82dd8f657c3436b52cdc3101fc93df813d15c3ae6fd35508ad8` |
| ML-DSA tr1 sigGen tg5/tc61 | signature 3309: `4056c69bbd1b6b44047d6a13c2c594765f161178194c5d0fe49da33c752990ad` |
| SLH-DSA keyGen tg9/tc81 | pk 64: `0051e60135e2d448c327cffc6d54f7ff2b6f8116ed942e2a238219b33188c3e4`; sk 128: `64f15fcd90508acbfebe770f6d6f095c716d23cc1885e3b2912574dca5c44ce3` |

[R] One exact short answer from ML-KEM tr1 encap tg8/tc152:

```text
m = BBDC70899B79EDF568C629CDF6896CC278EF63B6C0DE5FA89D67ACE3B23E7A2E
k = E191CDCAB34BB822AA367DC9F41B5101B9EFE0A9C04FD01A7D497998EF0EAF8D
```

[U] An ACVP example pass is not a NIST validation certificate, independent audit or entropy certification.
The implementation gate should compare against the entire relevant suite and an independent implementation,
then retain a small fast deterministic regression subset with its source-file hashes.

## 6. A build ladder, in dependency order

[U] Units below: **depth** counts sequential prerequisite artifacts/interfaces, not number of crates.
A **cycle** means implement → build gate → classify failures → repair/re-gate; estimates are planning ranges,
not evidence of previous runs. **H** = host KAT/oracle + fmt/clippy/dependency/licence checks;
**T** = cross-build/link both userland targets and on/off closures;
**I** = independent TLS peer/network integration + product size/stack measurements;
**Q** = repository's complete mandatory QEMU gate when kernel/boot/syscall behavior is touched.
An inexpensive probe failing is a route-selection result, not permission to weaken gates.

| Rung / dependency order | Gate and kill-switch | Depth; expected cycles; gate cost; uncertainty |
|---|---|---|
| **0a. OT-122 entropy prerequisite**, before any PQ production claim | Missing RDRAND, CF failures, repeated all-ones, early boot and resume/reseed negatives; real non-`neo-test` production-RNG boot; getrandom API failures and every enabled backend. Qualify approved non-RDRAND source separately. Kill-switch = disable unqualified source and refuse secret generation when no approved source remains; no deterministic fallback | Existing separate lane. Depth 1 (qualified seed/API) before KEM/signing; 2–4 cycles as planning allowance. H+T+Q plus affected hardware. High uncertainty until approved non-RDRAND source/health evidence exists |
| **0b. Primitive/backend qualification** after RNG contract | Pin maintained source/licences; ACVP all selected modes; independent oracle, no_std/alloc target link and RNG-error propagation; stack/CPU timing probe. Compare libcrux/RustCrypto minimal route against AWS-LC+CRT probe. Kill-switch = feature off, dependencies absent, existing provider configuration preserved | Depth 2 (primitive then provider seam); 2–4 cycles. H+T, no new kernel behavior required. Medium Rust API/stack uncertainty; high AWS-LC target/entropy uncertainty |
| **1. TLS hybrid first** after 0a/0b | Add `X25519MLKEM768` to both libneo and broker; advertise first and send a usable share, retain classical groups under approved policy. Independent hybrid peer, classical-only peer, HRR, fragmentation/loss, large chain, malformed-share/RNG failure, resumption and kill-switch transcript/behavior comparisons. Do not disable cert verification. Kill-switch = old provider/group list, bit-for-bit old configuration; sensitive-service strict policy refuses classical instead of retrying weakly | Depth 3 (qualified primitive → rustls group/combiner → both clients). 2–4 cycles after qualification. H+T+I, product size gate; Q if any kernel/offload/RNG change is bundled, otherwise existing network scenarios. Main uncertainty 2 KiB output bound, heap/stack, API/trait integration and middleboxes |
| **2a. Signature/manifest contract before update implementation** after 0a + signature 0b, can proceed independently of TLS integration | Versioned canonical binary manifest, algorithm/key IDs, complete content digests, lengths, platform/product, epoch, minimum version and role separation; both signature slots required. Root metadata and root→release-key authorization are also dual-required. Independent byte oracle, parser/negative splice/downgrade tests. Kill-switch before launch = no accepted new signed-update format; immutable previous installation remains runnable | Depth 3 (signature pair → encoded authority/manifest → verifier policy). 2–3 cycles. H+T, security review. Medium canonicalization/root-rotation uncertainty; costs dominated by verifier integration rather than raw signature bytes |
| **2b. Wire signing to image/update/app admission** after 2a and existing L3/installer substrate | Both signatures checked before placement/selection/boot; missing either fails; wrong key/epoch/platform, replay, interrupted write, root rotation, release revocation and recovery gates. Retain offline root/replaceable release key, A/B and NeoFS counter decisions. Kill-switch = disable new update admission and retain last verified deployment. Never turn AND into OR or accept unsigned/classical-only updates after trust policy activation | Depth 4–5 (2a → install admission → boot selection → recovery). 3–5 cycles. H+T+I and Q for boot/kernel integration; silicon run if boot-variable behavior changes. High integration/recovery uncertainty; no new boot code in this research |
| **3a. Short local integrity fields and recovery secrets** after threat-model/format decision | Version log/credential formats; widen only cryptographic fields; trusted checkpoint/head if authoritative auditability is wanted. Require rollback/truncation/rewriting negatives and old-record migration. For 128-bit quantum collision target choose ≥384-bit collision-resistant primitive, not merely a longer BLAKE3 XOF. New recovery secrets need ≥256 random bits if ideal 128-bit quantum exhaustive-search resistance is the goal. Kill-switch = old format for old data, read-only/no-new-writes if new policy unavailable; explicit versioned migration, never silently reinterpret old bytes | Depth 2–3 (threat model → encoding/migration → consumers). 2–4 cycles. H+T plus storage/login/log scenarios; Q if kernel format readers change. Medium migration/user recovery and trusted-head uncertainty |
| **3b. TLS cipher policy** alongside rung 1 once approved | Prefer AES-256/ChaCha256; strict profiles do not negotiate AES-128 or TLS1.2. Negotiate against old/current peers, observe policy rejection distinctly. Kill-switch = previous suite preference only for profiles explicitly allowed classical compatibility | Depth 1 after TLS policy; 1–2 cycles. H+T+I. Low implementation uncertainty, endpoint compatibility unmeasured |
| **4. Standards/platform watch list** | Track IEEE 802.11bt final AKMs + real AP/chip support; PQ public-root certificates/client trust; UEFI2.12 final profile, ECIT/firmware/root enrolment; optional SLH recovery diversity. Gate each future lane with exact standard, compatible peer and target evidence. Kill-switch = no new advertised capability until proved | Depth external/unbounded; no credible cycle estimate before standards/peer dependency closes. Research/interop probes now, separate H/T/I/Q later. High external uncertainty |

[U] **Fallback semantics:** offer both groups, let authenticated TLS negotiation select the supported one,
and record the negotiated group for policy/diagnostics. Do not re-connect with PQ disabled after an arbitrary
TLS error: that turns network interference into a downgrade mechanism. A server lacking hybrid can be
allowed for general browsing **only if the owner accepts captured-traffic risk**. Our future update service
should require hybrid for transport where available, but signed-artifact authenticity must stand on its own,
including offline transport. TLS1.2 cannot satisfy a hybrid-required profile. A feature-off equality test is
a pre-activation regression control, not a security downgrade route once signed authority is installed.

[U] Signed hashes need their own security target. Recommend SHA-384 or SHA-512 content digests in the new
signed manifest, with explicit domain/version/length binding and a pinned algorithm identifier. Do not sign
only an attacker-chosen 128-bit content handle. Two signing algorithms should cover the same canonical
message and key-role metadata; cryptographic AND is not an administrative two-person threshold. A broken
classical algorithm must not permit replacement of the PQ trust key through classical-only root rotation.
[U] Existing NeoFS BLAKE3 can remain for checksums and existing anchored-integrity semantics,
without claiming a new 128-bit PQ guarantee; adding 48 output bytes
to BLAKE3 does not raise its underlying compression/chaining collision-security ceiling. If a hard 128-bit
quantum collision requirement is imposed on all adversarial content identities, that is a separate NeoFS
format/hash migration, with substantial kernel/mkfs/read-path gates, not a one-line digest-length edit.

## 7. Risks and what would prove this wrong

### Size, speed, image budget and boot

[R] At this snapshot `tools/size-budget.toml:19` caps kernel `.text` at **1,595,269 bytes**;
`:30` caps model-less image A ISO minus kernel debug sections at **125,127,082 bytes**. The recorded
ISO measurement in its reason is 124,078,506 bytes (1 MiB below the cap), not a new measurement here.
Userland duplication of statically linked crypto contributes per executable. A provider source archive's
size is not its linked `.text` size; the dormant browser dependencies are not free image budget.

[U] TLS wire cost is known from §3: +2272 share bytes versus X25519 alone, plus optional extra shares and
extensions. Exact handshake flight size/packet count depends on certificates, TCP segmentation and buffering.
`userland/libneo/src/tls.rs:34` has a **2048-byte** output buffer; the broker uses **16640 bytes**
(`userland/fetch-broker/src/tls.rs:24`) and 2048-byte socket chunks. This is a concrete encode/fragmentation
gate; do not assume that splitting socket writes fixes a too-small buffer passed to the rustls encoder.
Test client and server flights near and over the bound, HRR and long certificate chains. Increase a bound
only with measured justification, retained cap, denial-of-service accounting and off-mode proof.

[R] Ed25519 public key/signature are 32/64 bytes. With ML-DSA-65, raw dual public material is
**1984 bytes** and signatures **3373 bytes**; with ML-DSA-87 these are **2624** and **4691**.
These exclude headers and root/release certificates. SLH-DSA-SHA2-256s alone has a **29792-byte** signature;
using it for every routine release increases wire/storage/parser limits materially. ML-KEM-1024 alone
adds **384 bytes of public key and 480 ciphertext bytes** over 768; the standard level-5 TLS hybrid uses
P-384, so its complete shares must also account for the larger classical point.
[U] Arithmetic counts do not predict milliseconds on our low-end hardware. Measure keygen/encap/decap,
sign/verify, peak heap and stack on portable x86-64 (including an older AMD CPU without AVX2/BMI2), and
the newer Intel machines. Add verification cost to real boot with both success and invalid-signature paths.
Keep routine PQ operations in userland; boot verification location must be justified by the trust chain.
No measured image-size delta or boot slowdown is claimed in this return.

### Randomness and OT-122

[R] Current guarantees are narrower than “CSPRNG initialized”: production init gathers four RDRAND words,
requires CF=1 within ten retries per word, mixes timer samples and hashes to a 256-bit ChaCha key.
`kernel/src/rng/entropy.rs:53` executes RDRAND without CPUID detection; `:81` checks CF only and accepts
all-ones. `docs/OPEN-THREADS.md:111` records OT-122 open and the AMD suspend/resume stuck-value hazard.
Jitter here is an XOR input, not a measured/approved independent entropy source. The test-mode fixed seed
cannot validate this path. `Csprng::fill_bytes` applies keystream to caller contents (`drbg.rs:59`), and reseed
uses fresh input + counters, not old key material; neither fact is a proof of a standard SP800-90 DRBG.
[U] Investigate whether nonzero destination bytes can influence consumer expectations and require explicit
fresh-buffer/API tests; this research does not assert a demonstrated key-recovery exploit.

[U] ML-KEM needs good generation (`d`,`z`) and encapsulation randomness; ML-DSA/SLH-DSA need good key seeds
and correctly implemented optional hedging. Their deterministic modes do not repair a predictable key seed.
FIPS algorithm conformance does not make this custom RNG FIPS approved. Production PQ claims wait on OT-122,
its approved non-RDRAND alternative, non-test boot evidence and review of userland direct-RDRAND fallback.
Require seed failure to abort the operation; no zero/clock-derived seed or compatibility bypass.

### Side channels and machines we own

[U] Assess malicious local processes/pages observing cache/timing, secret-dependent branches/table indexes,
compiler-added division or early-exit compares, SIMD feature dispatch, speculative execution, stack remnants
and log/debug output. Portable code is the baseline on the older AMD machine; never force AVX2 merely
because the build machine has it. Compare emitted machine code and run timing-distribution tests for the
actual compiler/flags/CPU. The fixed-array no-alloc route can create large transient stack frames; allocation
can reduce stack but adds bounds, OOM and erasure paths. Verification of a mathematical function is not
verification of the RNG, binding code, executable timing, caller lifetime or platform memory isolation.
Physical power/EM/fault resistance is not established by the inspected software claims.

### Falsifiers and stop conditions

| [U] Recommendation | Evidence/test that would falsify the recommendation or force a different route |
|---|---|
| libcrux portable KEM first | Cross-build/link on either target fails without a broad platform port; full ACVP differs; portable dispatch reaches unsupported instructions; compiled secret-dependence/timing leak; stack/size gates fail. Switch to qualified RustCrypto or compare AWS-LC probe, not weaken the gate |
| Small pure-Rust TLS adapter over a full backend port | Adapter cannot reproduce RFC wire/combiner/HRR and failure handling, or AWS-LC probe demonstrates fewer dependencies/invariants with working entropy and lower measured image cost. Prefer AWS-LC if that evidence wins |
| Prefer X25519MLKEM768 | A conforming independent peer fails, the configured endpoint does not deploy it, middlebox/MTU scenarios fail the agreed compatibility policy, or security target requires category 5. Measured or cryptanalytic evidence, not branding, determines a 1024 route |
| Classical fallback for general browsing | Owner requires PQ confidentiality for all traffic, or an attacker can force a second weaker connection/override a strict profile. Remove fallback for that profile; do not label fallback sessions PQ |
| Ed25519 + ML-DSA-65 dual-required manifests | One corrupt/missing signature still passes; classical-only root metadata replaces PQ key; same signature accepted under wrong domain/role/epoch; KAT/side-channel/advisory check fails. Block release signing. If category 5 is required, choose ML-DSA-87 instead |
| Leave 256-bit BLAKE3 in existing NeoFS for anchored integrity | Threat model requires 128-bit quantum collision resistance for attacker-chosen content IDs, or data can be admitted using an untrusted/recomputed root. Design hash/anchor migration, not simply output expansion |
| Widen action-log link and strengthen recovery codes | Trusted-head test allows whole-history replacement despite widening, or code entropy/user transcription constraints make proposed recovery flow unusable. Add anchoring/recovery design rather than pretend width suffices |
| Randomness prerequisite is sufficient once OT-122 closes | Production boot/resume accepts constant/stuck output, approved-source health test can be bypassed, getrandom failure becomes a predictable key, or test seed reaches product mode. Reopen RNG qualification even if all algorithm KATs pass |
| Defer PQ Wi-Fi and firmware implementation | Published final standards plus interoperable AP/firmware on our actual hardware and qualifying library/driver support appear. Open a bounded lane then; current watch-list status is not a permanent refusal |

## 7a. How the OS itself should be shaped for this — relay 468

[R] Follow-up source baseline: `origin/main` at `23c9a0c28` (2026-12-04); the original research above
remains pinned to its original snapshot. The intervening main changes were dispatch/state documentation.
RAG was checked again and refused the connection. Formats below were read from the repository's actual
source bytes, not reconstructed from a web summary. [U] These are design recommendations, not new
ratified invariants or claims that the proposed services already exist.

### 1. Algorithms as policy: one authority, bounded implementations

[R] The existing seams are two userland rustls configurations (`userland/libneo/src/tls.rs:217`,
`userland/fetch-broker/src/tls.rs:106`), capability-bounded dialing, and a fetch broker whose content client
has no dial cap (`docs/THINK-2026-10-30-ot61-r5-fetch-broker.md:20`). The app model gives each process
manifest-selected caps (`docs/THINK-2026-10-29-ot88-app-model.md:130`). The update model stages a complete
deployment alongside the previous one, rather than mutating the running system
(`docs/THINK-2026-07-10-ot51-update-rollback-model.md:36`). The current root/release split and binary
manifest decisions are recorded in `docs/OPEN-THREADS.md:110`.

[U] **Build the policy seam now; design the service boundary now and integrate it in bounded rungs.**
Place the choosing authority in a small privileged **userland crypto-policy broker**, launched by neo-init
with a read-only view of authenticated policy from the verified deployment. Applications request a purpose,
peer/object and profile through their existing network, vault or installation broker; they cannot supply
an arbitrary replacement policy. A shared pure policy evaluator can run in these brokers and in the boot
verifier, using the same versioned policy artifact. One policy authority does not require every hash or TLS
record to make an IPC round trip. Keep bulk primitives and connection state local to their bounded consumer.
The early boot verifier uses an embedded minimum policy before any service can run. No lattice KEM belongs
in the kernel record offload merely to centralize decisions.

[U] Owner-authorized signed updates change policy epochs and admitted implementations. Per-purpose rules
distinguish **new write/sign/negotiate**, **legacy read/verify**, and **revoked**. Retiring new encryption
need not destroy an old vault: retain an explicitly allowed legacy decoder until an authenticated,
crash-safe re-encryption has committed; verify all rewritten objects before removing it. Preserve the
previous copy and recovery reader until the migration gate closes. A signature algorithm known broken
cannot be retained as an unrestricted legacy verifier: accept old material only through a stronger trusted
checkpoint/content commitment or a separately authorized recovery procedure. Re-signing unauthenticated
old bytes would just bless an attack. Maintain a signed inventory of pending migrations; never remove the
only unlock path while unreadable data remains.

[U] **Downgrade rule:** a peer, app, stored header, error handler or rollback image may never lower the
minimum policy bound to the purpose and policy epoch. Authenticate algorithm IDs, format version, role,
key ID and epoch with the data/manifest/transcript; reject unknown IDs and never reinterpret them as a
default. TLS chooses only among allowed advertised groups in its authenticated handshake; no reconnect
with PQ disabled on failure. Bind resumption state to the original security profile and policy epoch, and
invalidate it on a stricter policy. Recovery/A-B rollback may choose an older *permitted* deployment but
cannot roll back a revoked trust policy. The current NeoFS counter protects against the stated remote
update threat, not hostile disk snapshot restore; hardware-backed monotonicity remains later work.

### Stored formats and the migration/byte-oracle obligation

[R] In this table, “implicit” means the format version fixes an algorithm in code; it is not an explicit
algorithm identifier. Existing identifiers are not all authenticated. [U] A format version can identify a
fixed suite unambiguously, but all new security envelopes should carry explicit algorithm/suite and key
identifiers as well as their version. Do not alter today's reserved bytes without a format change.

| [R] Stored format and raw source | Version / explicit crypto ID today | [U] Required migration and independent oracle |
|---|---|---|
| Vault `userland/vault-core/src/record.rs:6`, `:43`, `:158`; `userland/vault-core/src/session.rs:368` | `NEOVLT01`, v1; explicit KDF=1 and AEAD=1, costs and lengths. The session authenticates the literal 40-byte header as AAD | Preserve v1 read support and its literal `hand_laid_record_byte_oracle`; add a separately hand-laid v2 envelope, key epoch and authenticated context. Re-encrypt under a new key/suite atomically; reject tampered/unknown IDs, truncation and trailing bytes |
| Login credentials / recovery `userland/login-core/src/lib.rs:28`, `:94`; failed-attempt record `:446` | `NEOCRED1` v1 / `NEOFAIL1` v1; Argon2id and truncated BLAKE3 implicit; KDF cost fields explicit | New credential/recovery entropy or hash suite needs a new version and literal old/new slot bytes, including checksum coverage and reserved fields. Rehash after successful unlock; no password-free conversion of a verifier. Attempt counter must survive migration without resetting lockout |
| Settings `userland/settings-core/src/lib.rs:42`, `:350` | `NEOSET1` v1; checksum implicit BLAKE3-128 | Keep checksum semantics separate from authorization; oracle at `:495` is an existing independent-layout starting point. New suite/version fixture and interrupted migration negatives; no claim checksum alone authenticates crypto policy |
| Action log `userland/action-log-core/src/lib.rs:26`, `:134`, `:237` | `NAL1` v1; BLAKE3-128 chain implicit | A new version identifies hash width/suite; independent old/new record bytes plus an authenticated transition checkpoint linking both histories. Never reinterpret the old 16-byte link as the new hash or claim widening repairs unanchored old history |
| Agent memory `.mem` / `.key`, `userland/neo-arthur/src/memory_crypto.rs:26`, `:74`, `:95`, `:135` | `.mem` v1 byte; implicit ChaCha20-Poly1305. `.key` is raw 32-byte key + 16-byte counter: **no version or algorithm ID**. Current AEAD uses empty AAD (`:160`) | New authenticated envelope for both, binding category/key ID/suite/epoch and nonce; literal legacy and new fixtures, counter exhaustion, cross-category splice and consistent snapshot-rollback cases. Rotate a key when restoring an old counter domain; raw legacy keys remain a custody risk |
| NeoFS superblock/inode/free-map/content, `kernel/src/fs/neofs/format.rs:24`, `:139`, `:185`, `:296`; `docs/specs/neofs-format.md:43` | Format/type v1; BLAKE3 implicit throughout. Unkeyed hashes do not authenticate an attacker-writable root | A changed hash is a filesystem format + mkfs + boot-reader migration, not just one field. Pin independent block/inode/free-map and content fixtures, mixed-version rejection and interrupted root-switch cases. Keep existing format unless its actual threat model needs migration |
| Installer bundle, sparse parts and slot maps, `kernel/src/install_bundle_logic.rs:11`, `:35`, `:59`, `:170` | `NEOINST1` v1; BLAKE3 implicit. Sparse/slot-map subformats derive their interpretation from the enclosing format; no independent signature or algorithm ID | Existing `tools/install-bundle-logic-tests` is the byte-oracle family. New outer signed manifest binds exact expanded/stored interpretation and part lengths; literal signed-envelope bytes and wrong-version/hash/part-splice negatives |
| Block ownership/log-sink/scratch markers, `kernel/src/drivers/block/write_guard_logic.rs:43`, `:55`, `:62`, `:70`, `:139` | NeoFS v1 marker, `NEO_LOG_v1` header v3, scratch v2 magic; BLAKE3 seals implicit. Disk claim digests in `kernel/src/drivers/block/claim_logic.rs:259` are in-memory identity checks, not a separately versioned signature record | Preserve I-17 write-admission semantics and the independent `tools/block-guard-logic-tests` markers. New digest/version needs wrong-disk, malformed-marker and old-marker fixtures; never treat a recomputable seal as publisher authentication |
| Boot model / model containers and pins, `kernel/src/boot_model_logic.rs:12`, `kernel/src/boot_modules.rs:105`, `tools/neomc/src/format.rs:10` | `NEOM` versions 1–4 describe model layout, not a signature suite. Whole-file BLAKE3 pins are external implicit integrity checks | Preserve model-layout oracles; version the authenticated admission envelope separately with digest and signer IDs. Include wrong model version, rewritten pin and substituted model negatives. No need to insert signatures into tensor structures |
| Permission grants `userland/libneo/src/grant_store.rs:33`, `:71`; WM store `userland/neo-init/src/desktop_session/permission.rs:4` | JSON version 1, **no crypto**; authority is WM-only file access | Version any future authentication envelope; keep canonical-byte/schema oracle and bad-version deny tests. Do not pretend the existing version field is a signature |
| Update root/release metadata, image/app manifest, policy and future sealed-key envelope | Planned; no implemented signed format/algorithm ID to reuse (§1) | Design explicit version, algorithm IDs, key IDs, role/context and monotonic epoch now; independently authored exact-byte fixtures for each envelope, both-required signatures, root rotation and recovery. No installed trust format to preserve yet |

[U] Every row's eventual format change must satisfy ledger I-12: an independently hand-laid fixture for
each supported version, asserted against encoder and decoder separately, plus invalid-ID and migration
negatives. The research above identifies sources; it does **not** certify that every existing consumer
already passes a complete migration oracle. No new binary format is implemented by this document.

### 2. A build-generated crypto inventory

[U] **Worth building now**, before enabling more providers. Generate a versioned inventory from the exact
image's resolved Cargo feature closures, lockfiles, vendored patches, module manifest and embedded trust
store. Each entry names consumer/purpose, algorithm and parameter/key/output/tag size, library version and
source revision, feature/build target, compiled versus enabled status, certificate fingerprint/public-key
algorithm/validity and policy disposition. Include host signers separately; exclude secret keys. Root and
standalone broker closures are different (§1); disabled WebCrypto crates must be marked dormant, not counted
as negotiated protection. A lockfile-only SBOM cannot establish where a primitive is called or a key is used.

[U] Require explicit per-consumer declarations tied to resolved dependencies and source review, then diff
them against the image and an allowlist in CI. Refuse a new unlisted algorithm/use, unapproved key size,
unclassified vendored crypto, or stale/missing entry. A negative fixture adding an undeclared consumer
must make the gate red. Bind the resulting inventory hash to the signed deployment. This is stronger than
promising a source grep discovers all arithmetic; generated/opaque code remains an explicit coverage limit.

[U] Runtime records complement the build inventory: report actual negotiated group/suite, peer certificate
fingerprint, active policy epoch and remaining legacy objects. They cannot prove absent dormant algorithms
or enumerate unseen certificates. Prefer bounded local counters/events without retaining browsing history
or plaintext secrets. Settings should show the installed policy, active protection per connection/service,
classical compatibility use, expiring trust keys and migrations pending; a clear “unknown” is preferable to
a single “quantum safe” badge. Runtime inventory UI can follow the build gate.

### 3. Network permission and honest defaults

[R] The WM permission broker, not Arthur, owns the grant record; missing/malformed grants confer no authority,
and capabilities are lent/revoked for an action (`userland/neo-init/src/desktop_session/permission.rs:4`).
This built permission path is for file actions, not an already implemented network PQ prompt. The fetch
broker's own policy is HTTPS-only and rechecks redirects
(`docs/THINK-2026-10-30-ot61-r5-fetch-broker.md:85`). NetDialCap constrains destination authority; it does
not inspect TLS negotiated inside a caller holding a raw connection.

[U] **Build hybrid preference and strict profiles with rung 1; design general network grants now.** General
browsing should allow authenticated classical TLS when the peer lacks hybrid, with a visible diagnostic
and an optional owner warning, not a prompt for every page. No measured web-wide percentage is available
in this research. Sensitive owner-selected services require hybrid and refuse classical/TLS1.2 before
sending credentials or application bytes. Authentication and certificate checking remain mandatory.
Arthur cannot authorize its own exception: the WM grants a scoped peer/purpose/profile capability and
logs the choice. A strict grant only attenuates; redirects, pooled connections and resumed sessions must
recheck the effective profile. Default behavior remains usable with classical-only peers.

[U] A TLS-terminating PQ tunnel to **our** gateway can protect the client→gateway leg if explicitly selected;
it cannot make the gateway→classical origin leg PQ or preserve end-to-end origin confidentiality. Avoid a
transparent universal proxy. To claim system-wide enforcement, remove raw dial authority from ordinary
apps in the enforced product profile and mediate all egress; privileged network tools with raw capabilities
are an explicit boundary. Merely sharing a crypto library cannot constrain arbitrary app cryptography.

### 4. Signatures from the first instruction: the attainable chain

[R] Current boot/install checks are BLAKE3 integrity pins, and our installer instructions defer Secure Boot
(§1). There is no deployed PQ firmware chain established on our machines. Microsoft now documents
[future UEFI PQ requirements](https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/pqc-uefi-secure-boot-requirements-windows-devices),
including unfinished UEFI 2.12/ECIT work; that is not firmware support on these PCs.

[U] **Design the whole chain now; build admission before updates ship; boot integration is a later gated rung.**
With enrolled classical Secure Boot, firmware can authenticate an owner-controlled EFI verifier/loader.
That trusted verifier contains both trust roots and enforces classical **AND** PQ signatures on a manifest
covering the kernel, boot modules, base image, policy, relevant boot arguments/configuration and release
authorization. Only those verified bytes may execute or be handed off; protect verification-to-use identity
and bounds. The kernel/init admission path then checks app bundles and staged updates under the same
role/epoch rules. Hash mutable handoff fields or reconstruct/validate them: signing a file does not
authenticate a mutable Limine response structure. No current Limine behavior proving this full chain is
claimed; deciding a small verifier versus a loader change requires its own source/interop gate.

[U] On today's Secure-Boot-off configuration, this chain starts at a **manually trusted verifier and its
pinned roots**, not at the CPU's first instruction. An attacker who can replace that verifier can skip all
later signature checks. Even classical Secure Boot leaves its firmware/classical first link vulnerable to
a future quantum forger; downstream PQ verification does not cure that link. Firmware/ROM and option ROMs
are outside our signing authority. Physical write protection or a controlled boot medium can establish a
limited local starting assumption; TPM measurement only reports state to a trusted observer, it does not
by itself refuse malicious boot code. Preserve recovery with both signature checks and the policy floor.

### 5. Key lifetime and erasure

[R] Vault `MasterKey`/secret buffers use `Zeroizing` (`userland/vault-core/src/lib.rs:51`, `:127`);
`userland/vault-core/src/session.rs:196` drops the master on lock, and store draws a fresh nonce or fails closed. It retains one
master per unlock rather than deriving a new master per record; no automatic timer/long-lived signing-key
rotation is established by that state machine. Agent-memory `CategoryKey` is `Copy, Clone` and serializes raw
keys (`memory_crypto.rs:74`, `:100`), so it is not evidence of comprehensively erased key memory.

[R] TLS currently uses ephemeral ECDHE (§1); rustls exposes traffic-key refresh
(`third_party/ot61-browser/vendor/rustls-0.23.47/src/conn/unbuffered.rs:485`). Our broker creates a new
configuration per connect (`userland/fetch-broker/src/tls.rs:128`), not a demonstrated persistent ticket
rotation service. Libneo wipes its syscall handoff buffer using `fill(0)` (`tls.rs:186`); kernel offload
uses a volatile wipe and wipes directional keys/IVs on drop (`kernel/src/net/tls_record.rs:193`, `:211`).
The exported offload has fixed traffic keys and no demonstrated TLS KeyUpdate path. A normal fill is not
by itself proof of compiler-resistant erasure. RNG reseeds on count thresholds, not a measured lifetime
clock (`kernel/src/rng/drbg.rs:53`); OT-122 limitations in §7 still apply.

[U] **Build lifetime/error/erasure contracts with each crypto consumer.** Fresh qualified randomness for each
ephemeral hybrid handshake, destroy ephemeral secrets on completion/error, cap connections by record limits
and reconnect before offload exhaustion. Classical ECDHE forward secrecy protects against later theft of
the signing key, not a later quantum solution of recorded ECDHE shares. TLS KeyUpdate derives from existing
traffic secrets; it is not a fresh PQ KEM exchange or compromise-healing ratchet. Disable 0-RTT initially;
require fresh hybrid exchange or explicitly qualified PSK-DHE resumption in a strict profile. Do not inherit
classical ticket state after policy tightening.

[U] Keep offline root custody; use replaceable release keys with signed role, validity/version/epoch and
revocation metadata. Rotation overlaps verification while changing new signing authority; emergency recovery
must not become classical-only. Vault idle/session lock and logout/crash revoke handles and wipe working
secrets; rotate/re-encrypt deliberately on compromise or policy change, not on every boot. Avoid secret
copies, debug formatting and core dumps; use zeroizing ownership and inspect compiled cleanup paths.
Freed-frame clearing and DMA/process isolation need their own gates. Software erasure is best effort for
registers/caches, copied plaintext and physical attacks; no absolute “all RAM copies gone” promise.

### 6. Private-key custody without an enclave

[U] **Choose a capability-bounded userland key service**, extending the vault pattern. Clients receive opaque
revocable handles scoped to key, purpose, allowed operation, peer/domain and policy epoch. The service
signs/decrypts internally and never exports a private key; no arbitrary raw signing oracle. It may return an
authorized plaintext result, so non-export is not a claim a compromised authorized client cannot abuse a
key. Keep the offline update root off the running OS. Bound requests, message sizes and memory; crash/lock
revokes handles, wipes resident keys and refuses operations. This contains ordinary app compromise, not a
hostile kernel or DMA master.

[R] Hardware evidence is bounded: the [OptiPlex 7080 manual](https://www.dell.com/support/manuals/en-us/optiplex-7080-sff/7080_sff_ss/energy-star-and-trusted-platform-module-tpm?guid=guid-de13d538-bcd6-493a-a04f-3f64889f52af&lang=en-us)
lists an integrated TPM 2.0; the [M710 Tiny PSREF](https://psref.lenovo.com/syspool/Sys/PDF/ThinkCentre/ThinkCentre_M710_Tiny/ThinkCentre_M710_Tiny_Spec.pdf)
lists TPM 2.0 with a TPM1.2 downgrade caveat. The Zenbook DSDT invokes a TPM method
(`docs/THINK-2026-10-27-ot90-shutdown-restart.md:112`). The 80E3 investigation explicitly has no evidence
of a TPM (`docs/THINK-2026-12-04-lenovo-80e3-bringup.md:345`). [U] These establish model/firmware leads,
not enabled, owned, usable TPM2 instances on every physical box. TPM versions/capability dumps for the
Zenbook, both OptiPlex units, M710/M910 and other test machines remain unverified here. No key-custody claim
may depend on them until ACPI discovery plus TPM2_GetCapability and sealing/unsealing gates pass.

[R] The lead “TPM 2.0 has no PQ algorithms” needs a date qualifier. TCG's
[2026-10-15 readiness guidance](https://www.trustedcomputinggroup.org/resources/blogs/is-your-tpm-truly-pqc-ready)
describes ML-KEM/ML-DSA in Library v1.85 and PC Client Profile 1.07, and distinguishes PQ-ready from
upgradeable TPMs. [U] **No such firmware support is verified on our installed TPMs.** Treat those devices
as classical sealing/wrapping/measurement helpers initially, not PQ signers. Seal a symmetric wrapping key
for the service's encrypted PQ key blob, with an explicit password/recovery route and measured-policy update
procedure. Unsealed keys still enter service memory; classical public-key-wrapped blobs may retain HNDL
risk. Sealing does not turn a PQ private key into a non-exportable TPM PQ key or solve rollback automatically.

[U] Kernel-held long-term keys do not fit: they enlarge the always-privileged parser, lifetime and fault
surface without enclave isolation. Keep only what the kernel needs (existing short-lived record keys,
boot verifier public roots), use normal capability isolation for private-key custody, and design an optional
TPM backend later. A TPM backend must not be a dependency for machines lacking one.

### Cost and invariant ledger impact, per idea

[U] Units/gate letters are those of §6; ranges are expected build→gate→diagnose cycles, not measurements.
Two proposed contracts are shared across the rows: **P** = authenticated, purpose-bound policy/format/epoch
cannot be weakened by an untrusted caller or rollback; **K** = private keys are non-exportable through the
service interface and authority ends on lock/revoke. These require explicit ledger review and executable
guards when built; this research does not append ledger rows. Reuse I-12 (byte oracles), I-15 (capability
attenuation) and I-2 (off-mode equality). An off switch must never violate an already activated P floor.
[R] The ledger's 2026-11-18 audit already records 18 rows, including I-17/I-18. [U] Do not casually grow
it to 20: first consolidate and decide whether P/K are scoped obligations of existing rows or genuinely
new cross-cutting contracts, with the ledger's page-fit review and guards in the implementing build.

| Idea / disposition | Depth; cycles; gate cost; uncertainty | Ledger addition / falsification gate |
|---|---|---|
| 1. Policy seam now, full broker/migrations by consumer | 2 for evaluator/artifact; 3–5 for consumers/migration; 2–4 cycles per bounded rung; H+T+I, Q for boot/FS readers; medium, high for legacy recovery | P is one proposed cross-cutting contract, not one per algorithm. I-12 fixtures for each changed format. Falsified by a revoked suite/old policy accepted through a peer, header, error or A/B rollback |
| 2. Build inventory now; runtime view later | Depth 2 (resolved closure → checked declarations); 1–3 cycles; H+image assembly, T per target; medium coverage uncertainty. Runtime events/UI add depth 1 and 1–2 cycles with I | I-12 schema and P allowlist guard, no separate global inventory service invariant. Missing/disabled closure entry or undeclared-use negative passing falsifies completeness claim |
| 3. Hybrid preference/strict grant now with TLS; full network permissions designed now | Depth 3 (policy → broker TLS → grant/redirect/resumption enforcement); 2–4 cycles; H+T+I, Q if cap enforcement changes; medium/high bypass and interoperability uncertainty | P + I-15. Strict request obtaining plaintext over classical, redirect/pooled-session bypass, or unprivileged raw dial falsifies enforcement |
| 4. Signed admission designed now/built before updates; verified boot later | Depth 4–5 per §6 rung 2; 3–5 cycles plus hardware-specific loader probe; H+T+I+Q and owned hardware; high first-link/recovery uncertainty | P + I-12, and an explicit trust-start assumption. Wrong/missing signature or changed verified bytes accepted at next stage falsifies chain. Firmware replacement bypass outside the assumption forbids “from first instruction” claim |
| 5. Lifetimes/erasure with each consumer | Depth 2 (ownership/error contract → teardown/rotation); 2–3 cycles; H+T+I, Q for record-offload/RNG changes; medium, physical erasure unproved | K + I-15 teardown; nonce/key limits and error propagation guarded per consumer. Signing after revoke, nonce reuse, surviving secret buffers or resumed weak profile falsifies the promised scope |
| 6. Userland key service next; TPM optional later; long-term kernel custody rejected | Service depth 3 (key handles → IPC → lifecycle); 2–4 cycles H+T+I and capability negatives; medium. TPM adds discovery/driver/sealing/recovery depth ≥3, 3–5 probe cycles H+T+Q+hardware; high until capabilities known | K is the second proposed contract; reuse I-12/I-15 for IPC and stale handles. Exported private bytes, cross-role signing or a stale/revoked handle succeeding falsifies custody; hostile-kernel resistance is expressly outside it |

## 7b. What other operating systems did, verified — relay 468

[R] Primary-source check performed 2026-12-04. **Available**, **enabled by default**, **pilot**, and **future
target** are distinct statuses below. Vendor statements are read claims, not independent deployment tests.
Dates identify the release or the explicitly dated announcement/update; missing release evidence is marked
[U]. No secondary summary is used to infer a shipped feature. A cryptographic primitive in an API is not
evidence every protocol, certificate chain or boot path uses it.

### Windows

| Claim | [R] Verified version/date and primary source | Qualification |
|---|---|---|
| Core library and API support | SymCrypt underlies the CNG and certificate-function ML-KEM/ML-DSA additions. [GA announcement](https://techcommunity.microsoft.com/blog/microsoft-security-blog/post-quantum-cryptography-apis-now-generally-available-on-microsoft-platforms/4469093), November 2025, names Windows 11 24H2/25H2, Server 2025 and .NET 10; May 2025 was Insider preview | Page header says Nov 18; version footer says published Nov 12. Those are announcement metadata, not separate GA releases. [Server KB5068861](https://support.microsoft.com/en-us/servicing/os/windows-server/2025/11/november-11-2025-kb5068861-os-build-26100-7171), 2025-11-11, build 26100.7171, records the API addition. Protocol use remains separate |
| Hybrid TLS 1.3 in Schannel | [2026-07-14 GA post](https://techcommunity.microsoft.com/blog/post-quantum-crypto-tech-blog/asp-net-kestrel-and-schannel-ga-with-tls-1-3-post-quantum-cryptography/4536649) and [Windows feature update](https://techcommunity.microsoft.com/blog/microsoft-security-blog/new-windows-features-to-secure-today%E2%80%99s-data-in-a-post-quantum-world/4523370): Windows 11 24H2/25H2 KB5089573, 26H1 KB5095091; Server 2025 KB5099536, build 26100.33158 | [Supported-groups documentation](https://learn.microsoft.com/en-us/windows/win32/secauthn/tls-supported-groups-in-windows-11-24h2-and-later) lists `x25519_mlkem768`, P-256/768 and P-384/1024 hybrids as supported, **disabled by default**, configured by policy/TLS cmdlets. No default-on system-wide claim |
| Pure PQ TLS | Same supported-groups page lists `mlkem512`, `mlkem768`, `mlkem1024` for TLS1.3, off by default. Page dated 2026-05-29 describes Insider minima: Windows 24H2/25H2 26100.8514, “26H2” 28000.2173, Server 29550 | [U] Exact **GA** release for pure groups is not established by this evidence: the July GA announcement expressly concerns hybrids. The page still says Insider and its 26H2 label differs from July's 26H1. Do not silently reconcile those labels or call pure-PQ authenticated TLS default |
| ML-DSA certificate issuance | June 2 post, updated July 14, says ADCS on Server 2025 has ML-DSA-44/65/87 issuance GA **as of May 2026**, including CA/OCSP signing, requiring a newly deployed CA hierarchy | [U] Exact servicing KB for ADCS GA not established here. [2026-10-08 pilot report](https://www.microsoft.com/en-us/security/blog/2026/10/08/post-quantum-authentication-why-organizations-should-start-testing-certificate-ecosystems-now/) dates public-root-ecosystem testing to Aug 27; pilot certificates are not publicly trusted or for production. It identifies July 28 updates for supported ML-DSA certificate evaluation, not universal web authentication |
| Rest of platform | [2025-08-20 roadmap](https://www.microsoft.com/en-us/security/blog/2025/08/20/quantum-safe-security-progress-towards-next-generation-cryptography/) targets early adoption by **2029**, completion across products/services by **2033**. June/July 2026 feature post lists Kerberos, Hello/passkeys, Wi-Fi/IPsec, BitLocker, software/firmware signing, with more progress in 2026/2027 | [U] These are targets; individual shipped versions/dates for sign-in, Kerberos and Wi-Fi were not confirmed. [UEFI requirements](https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/pqc-uefi-secure-boot-requirements-windows-devices) now target optional/off-by-default 27H2 readiness and a **2028 release-cycle** default for qualifying new devices; UEFI2.12 is explicitly unpublished. Neither date proves deployed PQ firmware today |

[U] Windows lesson: platform API/provider and policy boundaries can spare normal TLS applications algorithm
rewrites, but explicit opt-in, framework routing and actual Schannel version still matter. Retaining classical
groups provides compatibility only where policy permits; the cited defaults do not prove all Windows
connections already prefer PQ. Certificates, sign-in and boot have separate transition gates.

### Apple

| Claim | [R] Verified version/date and primary source | Qualification |
|---|---|---|
| iMessage PQ establishment and ratchet | [PQ3 engineering report, 2024-02-21](https://security.apple.com/blog/imessage-pq3/): hybrid ECC + Kyber initial establishment and periodic PQ rekeying, plus ECDH rekey per response; iOS/iPadOS17.4, macOS14.4, watchOS10.4. [Security release list](https://support.apple.com/en-ca/100100): iOS/iPadOS17.4 shipped Mar 5, macOS14.4/watchOS10.4 Mar 7, 2024 | Kyber in that report must not be silently renamed a byte-identical FIPS203 implementation. PQ3 authentication remained classical in the report. Upgrade applies to supported conversations; no proof old peers all acquire PQ protection |
| System TLS1.3 on by default | [Platform Security quantum chapter](https://support.apple.com/guide/security/quantum-secure-cryptography-apple-devices-secc7c82e533/web), published 2026-01-28, identifies default-on TLS in `URLSession`/`Network` for OS26 generation. [Release announcement](https://www.apple.com/newsroom/2025/09/new-versions-of-apples-software-platforms-are-available-today/), 2025-09-15, dates that generation | [Network preparation guide](https://support.apple.com/en-us/122756), published 2026-06-18, names iOS26, iPadOS26, macOS Tahoe26 and visionOS26 and the `X25519MLKEM768` share. Servers without it select another advertised group in the handshake. The default applies to system networking users, not arbitrary bundled TLS engines |
| SSH, VPN and developer APIs | Same 2026-01-28 platform chapter: macOS26 adds PQ SSH key exchange; OS26 native VPN/IKEv2 APIs add PQ encryption; CryptoKit adds ML-KEM768/1024 and ML-DSA65/87 across iOS/iPadOS/macOS/tvOS/watchOS26 | [U] Exact SSH package/group/version and per-VPN proposal/default are not established by that chapter; require specific peer/configuration evidence. CryptoKit signature availability does not prove PQ app/firmware signing or universal PQ certificate authentication |

[R] Apple documents server compatibility through normal group selection and warns large ClientHello messages
can break incorrectly implemented legacy servers. Its support guide exposes negotiated-group diagnostics
with `nscurl --tls-diagnostics`. [U] Copy the authenticated negotiation and observability; do not add a
silent error-triggered weaker retry. PQ3's periodic fresh KEM input is a useful long-lived-session lesson,
not permission to invent a new messaging protocol or confuse TLS KeyUpdate with a PQ ratchet.

### Linux: libraries, distributions and the kernel are separate

| Claim | [R] Verified version/date and primary source | Qualification |
|---|---|---|
| OpenSSL primitives and TLS default | [3.5.0 NEWS, raw tagged source](https://raw.githubusercontent.com/openssl/openssl/openssl-3.5.0/NEWS.md), 2025-04-08: native ML-KEM, ML-DSA, SLH-DSA; default keyshares `X25519MLKEM768` **and** X25519. [Tagged group-list source, line 204](https://raw.githubusercontent.com/openssl/openssl/openssl-3.5.0/ssl/t1_lib.c) places the hybrid first | Version 3.0 plus a provider is not the same release/default. An app or distro overriding groups may change it. A primitive/provider does not install PQ roots or change kernel disk encryption |
| OpenSSH default | [10.0 notes](https://www.openssh.org/txt/release-10.0), 2025-04-09: `mlkem768x25519-sha256` preferred. [Project PQ guidance](https://www.openssh.org/pq.html): hybrid sntrup761+X25519 default since 9.0 (Apr2022); ML-KEM hybrid added 9.9, preferred 10.0; 10.1 warns on classical agreement | Normal common-algorithm negotiation can still select classical unless restricted. [10.4 notes](https://www.openssh.org/txt/release-10.4), 2026-07-06: experimental ML-DSA44+Ed25519 signatures **not default**. “SSH has no PQ signatures” would now be overbroad; no universal installed-host identity migration proved |
| RHEL system policies | [Security hardening](https://docs.redhat.com/en/documentation/red_hat_enterprise_linux/10/html-single/security_hardening/index) says 10.0 introduced PQ support; 10.1 enables it in predefined policies, `NO-PQ` disables. [Vendor rollout report](https://www.redhat.com/en/blog/whats-new-post-quantum-cryptography-rhel-101), displayed 2026-02-04, says 10.1 enables TLS in OpenSSL/GnuTLS/NSS/Go; 9.7 OpenSSL/NSS uses `DEFAULT:PQ` opt-in | Policy consumes actual library support; enabling PQ does not require PQ-only peers or imply every FIPS certificate includes new algorithms. Report also records ML-DSA87+Ed448 RPM signing with additional RSA compatibility signatures: older clients verify only RSA. Therefore “Linux has done no PQ code signing” is false |
| SUSE system policies | [SLES16.0 release notes §5.15](https://documentation.suse.com/releasenotes/sles/16.0/), revision 2026-10-30, enable SSH PQ key exchange in default system crypto policy, allowing ML-KEM768+X25519 and sntrup761+X25519. [Launch page](https://more.suse.com/EMEA__SLES16_launch_LP.html) dates 16.0 GA to 2025-11-04 | Do not backdate every rolling release-note change to original GA. [SLE15SP7 crypto-policy update](https://www.suse.com/support/update/announcement/2026/suse-cu-2026%3A14679-1/) records a 2026-09-09 policy advisory/backport. [U] Uniform PQ TLS default across every SLE version not confirmed; library availability alone is insufficient |
| Kernel Crypto API and module signatures | [v7.0 tag metadata](https://api.github.com/repos/torvalds/linux/git/tags/3131ff5a117498bb4b9db3a238bb311cbf8383ce), 2026-04-12; commit `028ef9c96e96197026887c0f092424679298aae8`. Raw [crypto/mldsa.c](https://raw.githubusercontent.com/torvalds/linux/v7.0/crypto/mldsa.c), [crypto/Kconfig](https://raw.githubusercontent.com/torvalds/linux/v7.0/crypto/Kconfig), [certs/Kconfig](https://raw.githubusercontent.com/torvalds/linux/v7.0/certs/Kconfig) expose ML-DSA44/65/87 verification and module-signing choices | Kernel signing/private-key operations return `-EOPNOTSUPP`; host [scripts/sign-file.c](https://raw.githubusercontent.com/torvalds/linux/v7.0/scripts/sign-file.c) signs. Module choices require OpenSSL≥3.5; Kconfig prefers 4+ for CMS_NOATTR. v6.19 lacks this wrapper. Support is selectable, not proof distro modules/boot firmware all require PQ signatures |
| Disk encryption | Raw [v7.0 dm-crypt documentation](https://raw.githubusercontent.com/torvalds/linux/v7.0/Documentation/admin-guide/device-mapper/dm-crypt.rst) configures symmetric ciphers/modes and key material/keyring references; it does not turn ML-KEM/ML-DSA into sector encryption | [U] “PQ disk encryption” must be decomposed into symmetric strength, unlock KDF/secret entropy, key wrapping/sealing and rollback. No general Linux-wide migration of all LUKS/TPM unlock schemes is verified here. Kernel PQ signature support is unrelated to changing sector ciphers |

[R] Raw tagged files were downloaded directly, without copying upstream implementation code into the
repository. Acquisition SHA-256 pins (tags/paths are linked above):

| Artifact | SHA-256 |
|---|---|
| Linux v7.0 `crypto/mldsa.c` | `a42d4a6cda266561fd928ca3e4457e4e4a6379ffa1fc8e18ff547cba99960904` |
| Linux v7.0 `certs/Kconfig` | `6a8f0dfe9e3ac972b088c74ece1d9fb9d8db1af24dde7fc935fadf1568b126e8` |
| Linux v7.0 `scripts/sign-file.c` | `387433f87947258a0b224b7d1b81ce06c4b8d6db0d8fa0be28ebc287f3763ab0` |
| OpenSSL openssl-3.5.0 `NEWS.md` | `3a0061fc1492f9569a14a1a2aee638b8d83923a929ab099b445e15ec3a42d4a8` |

[R] The Apple quantum chapter was fetched as raw HTML after the browser fetch failed; its own footer says
2026-01-28. Vendor pages can change and have inconsistent metadata (noted above). The assertions are
bounded to the content read on 2026-12-04; no live interoperability, owned-machine TPM probe or performance
test was performed. The original dispatch's no-PQ-TPM premise is superseded by the TCG source, not silently
accepted as a hardware fact.

### Lessons for our system

[U] The table is an inference from the primary evidence above, not a claim every vendor followed one
linear network→identity→code-signing sequence. RHEL already signs packages, while Windows exposes identity
APIs before universal network defaults; calendar order alone is not a security architecture.

| System | Observed order | Abstraction apps use | Compatibility | What the cited evidence does not establish |
|---|---|---|---|---|
| Windows | SymCrypt/CNG primitives → ADCS issuance and opt-in Schannel groups → certificate pilot; remaining scenarios on separate roadmaps | CNG/certificate APIs, Schannel and group policy | Retained configurable classical groups; PQ is not yet a universal default | PQ default for every TLS app, migrated Hello/Kerberos/Wi-Fi, deployed PQ firmware; roadmap is not release evidence |
| Apple | PQ3 messaging → OS26 system TLS/SSH/VPN and CryptoKit | System networking frameworks, native VPN and CryptoKit | TLS selects classical group if needed; PQ3 requires supporting peers | PQ public-web authentication and app/firmware signature enforcement; system TLS defaults do not control third-party engines |
| Linux ecosystem | OpenSSH hybrid default → OpenSSL native PQ/default hybrid → distro policy and RPM signatures; kernel ML-DSA in 7.0 | OpenSSL/provider interfaces, OpenSSH config, distro crypto-policies; kernel Crypto API/keyrings for verification | Common classical group when allowed; RHEL RPM retains RSA for old verifiers | Uniform behavior on old distros, all modules using PQ keys, firmware trust, all disk-unlock mechanisms migrated |

[U] A system designed now can require purpose-scoped capabilities, one authenticated policy epoch,
complete build inventory, explicit legacy migration and dual-required update trust **before** installed
formats and publisher keys freeze. We need not preserve classical-only acceptance in our new update format
the way legacy package clients do. Keep the established offline-root/release-key, A/B and recovery model.
For external TLS, copy the deployed `X25519MLKEM768` group and ordinary same-handshake classical selection
for a compatible browsing profile; retain strict profiles for endpoints we control. Never describe PQ key
exchange as PQ certificate authentication, or classical firmware plus a PQ kernel check as an entirely PQ
boot chain. Primitive conformance, entropy, target timing and resource gates in §§5–7 remain prerequisites.

## 8. Decisions for the project lead

[U] These are recommendations requiring product/security-policy selection, not decisions made by this research.
The existing offline-root/release-key split, binary-manifest/A-B/rollback decisions remain the starting point.

| Choice | Recommendation | Cost / alternative |
|---|---|---|
| Security target | Name **NIST category 3 as the default operational PQ profile**: ML-KEM-768 and ML-DSA-65; retain 256-bit symmetric keys. Do not advertise it as an exact 128-bit quantum guarantee | Best deployed TLS interoperability and compact signatures. If the requirement is category 5 / conservative ideal 128-bit quantum key search, use ML-KEM-1024 via the standardized P-384 hybrid and ML-DSA-87; larger shares/keys, separate backend support and measurements |
| Servers without hybrid | Permit classical negotiated TLS for general browsing, visibly classified in diagnostics/policy; sensitive-service profile requires hybrid. No retry-on-error downgrade | Compatibility retained but captured classical sessions remain exposed. A global hybrid-only policy is simpler to describe and rejects some origins; endpoint impact must be measured |
| Routine update/image signature pair | **Ed25519 + ML-DSA-65, both required**, covering canonical versioned manifest; same policy from root metadata through release-key rotation, admission and recovery | +3309 raw signature bytes over Ed25519 alone, +1952 PQ public-key bytes per key; signing/review/storage/gates in rung 2. Choose ML-DSA-87 (+4627 / +2592) for category 5. Standard composite certificate profile is optional, not necessary for private binary manifests |
| Implementation assurance | Authorize qualification of small maintained pure-Rust candidates, with independent review and target timing/entropy evidence before production; compare AWS-LC as a route, not a presumed drop-in | Additional host/cross-build/oracle cycles; none of inspected primitive candidates has a newly verified independent audit of our exact closure. If audited exact-version code is mandatory, production waits for that evidence; library popularity is not a substitute |
| Short local formats / recovery | Version action log and recovery credentials; select whether the log is corruption evidence or authenticated audit evidence. Raise random recovery-secret entropy and add trusted anchoring if authentication is promised | Larger records/checkpoints and longer recovery representation; no bulk NeoFS reformat merely for ordinary checksum use. A strict quantum-collision target adds a separately gated hash-format migration |
| Offline root diversity | Keep SLH-DSA as a measured recovery/root alternative, not mandatory routine third signature initially | Reduces lattice-family concentration if selected, but SHA2-256s adds 29792-byte signatures plus verifier/boot/recovery complexity. A third required signature is an extra cross-cutting invariant |

[U] Completion criterion for the eventual migration is a table of **negotiated/enforced** algorithms per active
surface, with failed-negotiation and failed-signature evidence, qualified entropy and measured resource costs.
Installing a PQ crate or adding an unused signature field does not meet it.

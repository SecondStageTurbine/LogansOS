<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Return: Relay 428 — S2a advisory bumps (#125)

**Reviewer:** Chad  
**Reviewed head:** `6d42caaf8d45bb239557f24d500dee8af783772f` (`claude/s2a-advisory-bumps`)  
**Advisory source:** raw `rustsec/advisory-db` git tree at `95ffa3a6ea9f8b8b614bc6c85eff2937f9cc758b`

## Review

1. **PASS — The five rustls advisories, the webpki advisory, the nine heapless advisories, and the anyhow advisory named in the change are fixed by the locked versions.** The RustSec raw files under `crates/rustls/`, `crates/rustls-webpki/`, `crates/heapless/`, and `crates/anyhow/` give these patched ranges:
   - `rustls 0.23.47` (`Cargo.lock:1815`): RUSTSEC-2026-0285 is patched at `>=0.23.45`; RUSTSEC-2026-0346 through `-0349` are patched at `>=0.23.46`.
   - `rustls-webpki 0.103.17` (`Cargo.lock:1878`): RUSTSEC-2026-0382 is patched at `>=0.103.16, <0.104.0-alpha.1` (or `>=0.104.0-alpha.8`).
   - `heapless 0.9.4` (`Cargo.lock:868`): RUSTSEC-2026-0574 through `-0582` each list `>=0.9.4` as patched.
   - `anyhow 1.0.105` (`Cargo.lock:132`): RUSTSEC-2026-0190 is patched at `>=1.0.103`.

2. **FAIL — Other advisories apply to packages in the lockfile.** The whole raw advisory tree was checked against the locked package/version set. In addition to the five known advisories on `rustls-webpki 0.102.8` (RUSTSEC-2026-0049, `-0098`, `-0099`, `-0104`, and `-0382`), I found:
   - `crypto-bigint 0.5.5` (`Cargo.lock:471`), RUSTSEC-2026-0387: patched at `>=0.7.6`. The advisory describes timing variability in operations intended to be constant-time. A concrete trigger is using an affected operation on secret integers where an observer can measure timing.
   - `rsa 0.9.10` (`Cargo.lock:1774`), RUSTSEC-2023-0071: patched at `>=0.10.0`. This is the Marvin timing side channel; a concrete trigger is an RSA private-key operation exposed to an attacker who can make queries and observe response timing.
   - `curve25519-dalek 4.1.3` (`Cargo.lock:502`), RUSTSEC-2026-0620: patched at `>=5.1.0`, with versions `<1.1.0` marked unaffected. The advisory's concrete trigger is scalar multiplication on an attacker-chosen Edwards or Ristretto point when the AVX-512 backend is selected on x86_64. The lockfile establishes the affected version, but not whether this backend is selected in a deployed build; confirm feature/backend reachability.

   The same scan's apparent `rand 0.8.6` match is **not** an outstanding advisory: RUSTSEC-2026-0097 lists `>=0.8.6, <0.9.0` as patched, which includes the locked 0.8.6. `rustls-webpki 0.103.17` is also in the patched ranges of its earlier 2026 advisories (`-0049`, `-0098`, `-0099`, and `-0104`); only the `0.102.8` copy remains affected.

3. **FAIL — The upgrades include behavior and API changes to account for.** I compared upstream rustls tags `v/0.23.40..v/0.23.47` and the published heapless 0.9.3/0.9.4 changelogs and source.
   - Rustls adds QUIC `read_hs_in_space()` to track packet-number space and reject a handshake message split across spaces; the prior `read_hs()` is deprecated in favor of it. `ServerConfig::check_quic()` is also added for explicit QUIC configuration validation. The `rustls` Cargo default feature list remains `std`, `tracing`, and `webpki`. Existing server defaults `send_tls13_tickets = 2` and `max_early_data_size = 0` remain; new `max_tls13_tickets` defaults to `0`, so the new ticket-request behavior is disabled by default. The release also fixes TLS protocol handling described by the listed rustls advisories.
   - Heapless adds `Vec::push_mut`, indexing for `Vec`, `IndexMap`/`IndexSet` `swap_remove` and `shift_remove*`, `BinaryHeap::retain`, and other collection methods. It deprecates `IndexMap`/`IndexSet::remove()` in favor of `swap_remove()`, caps `IndexMap` capacity at `u16::MAX + 1`, and reports an MSRV increase from 1.87 to 1.88. Its default feature set is unchanged. The repository pins `nightly-2026-04-16`, which is newer than that MSRV floor.

4. **PASS — smoltcp does not use the heapless lock-free types named in the advisories.** In the published `smoltcp 0.13.1` source, heapless references under `src/` use `heapless::Vec` and `heapless::LinearMap` only (for example `src/iface/route.rs`, `src/iface/neighbor.rs`, `src/socket/tcp.rs`, and `src/socket/dns.rs`). No heapless queue, pool, SPSC, or Treiber-stack type is used on this path.

5. **PASS — The lockfile diff is confined to the four named packages, with no new dependency or licence change.** `git show 6d42caaf -- Cargo.lock` changes only `anyhow`, `heapless`, `rustls`, and `rustls-webpki`. Comparing the old and new published crate manifests shows the licence strings are unchanged: anyhow `MIT OR Apache-2.0`, heapless `MIT OR Apache-2.0`, rustls `Apache-2.0 OR ISC OR MIT`, and rustls-webpki `ISC`.

6. **PASS — Nothing was weakened.** The commit changes only `Cargo.lock`; it changes no tests, budgets, timeouts, or guards. The standing review requirement is in `CLAUDE.md:962-969` (2026-12-02).

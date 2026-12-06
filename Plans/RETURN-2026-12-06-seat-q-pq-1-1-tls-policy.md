<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 1.1, the TLS policy seam (Seat Q, 2026-12-06)

**Branch:** `claude/ot129-pq-1-hybrid-tls`, stacked on #162 @ `922612e97`. No PR, so no CI run. The plan is
`docs/THINK-2026-12-06-ot129-1-hybrid-tls.md` on the same branch.

## What it does

Rung 1.1 moves every TLS choice into one module and changes nothing a server can see. No hybrid group yet.

- **`userland/libneo/src/tls_policy.rs`** (new): `Profile` (`Browsing`, `Strict`), `RecordLayer` (`Kernel`,
  `UserSpace`), `Policy` (private fields, two constructors, no setters), and `provider`, `versions`, `clock` and
  `client_config`. `client_config` is also the certificate verifier's seam: the only place a verifier is chosen.
- **`userland/libneo/src/tls.rs`**: `client_config` and `server_config` build from `tls_policy`; the file keeps only
  secret extraction, which belongs to the kernel record layer. Its own `provider`, `FixedTime` and the fixed-date
  constant are gone.
- **`userland/fetch-broker/src/tls.rs`**: `config` is one call to `tls_policy::client_config`. Its copy of
  `FixedTime` and the constant are gone.
- **`libneo` feature `tls12`** (new, off by default): lets `tls_policy` offer TLS 1.2 to a caller whose record layer
  has it. The broker turns it on; its own `rustls` dependency already had it.
- **`tools/tls-policy-tests`** (new, host only): six tests.

**Strict has nothing to accept yet.** Until the hybrid group exists, `Policy::strict(..)` makes `provider` and
`client_config` return `PolicyError::StrictUnavailable`. It never falls back to a classical group.

## Kill-switch evidence

`both_configurations_send_the_hello_they_sent_before` builds each configuration two ways, from a frozen copy of the
code at `922612e97` and from `tls_policy`, takes the ClientHello each sends, and compares them. rustls shuffles the
extension order per configuration and fills the random, the session id and the key share from the random source, so
the comparison is of everything a configuration chooses: versions, suites, compression, every extension's type and
body (sorted by type), and each key share's group and length. It is not a byte-for-byte comparison of the flight,
and the plan's phrase "byte-identical" was too strong for what rustls allows; this is the strongest comparison the
library permits without replacing its random source.

The comparison was checked to have teeth: changing the ALPN value in `tls_policy`, and separately reversing the
group order, each made it fail. A second test asserts the fields it relies on against literal values (suite
`0x1303`, groups X25519, P-256, P-384 in that order, versions 1.3 or 1.3 then 1.2, one 32-byte X25519 share).

## What was run

| Check | Result |
|---|---|
| `cargo test -p tls-policy-tests` | 6 passed |
| `cargo test -p tls-policy-tests --no-default-features` (no `tls12`) | 5 passed |
| `cargo test -p pq-logic-tests inventory` (the feature-unification tripwire) | 7 passed |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo fmt --all --check` | clean |
| `cd userland/fetch-broker && cargo build -Zjson-target-spec` (the user target) | builds |

## What was not run

- **No QEMU scenario.** This container has no QEMU and Docker is not running, and the branch has no PR. The
  scenarios that exercise this code are `phase4_https_fetch` and the fetch broker's. The host test shows the
  ClientHello is unchanged; it does not show a handshake completing on the target. That is owed before this lands.
- **The full close-gate script** was not run on this head.
- **Other images that link `libneo`** were not each built for the target; only the broker was. The workspace clippy
  compiles `libneo` on the host.

## Notes for the reviewer

- **Weakened: nothing.** No test, budget, timeout or guard was changed. Two constants and two `FixedTime` types were
  deleted because they moved, with the same value (asserted by a test).
- **`fetch-broker/Cargo.lock` is stale on the base** (it lacks `i18n-core`, which `libneo` depends on) and was
  before this change. Building the broker rewrites it; I left the committed file as it was.
- **The host tests compile `tls_policy.rs` by `#[path]`**, as `tz-logic-tests` does for `libneo::civil`, because a
  host test crate can't link `libneo` (it owns the allocator and the panic handler). So the module must stay free of
  `crate::` paths. It is today.
- **Prior art:** none needed for this rung; it moves existing code. The plan carries the survey for the hybrid group.

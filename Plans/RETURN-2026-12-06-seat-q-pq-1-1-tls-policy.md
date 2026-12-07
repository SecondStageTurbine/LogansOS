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

## Addendum, 2026-12-06: after the design read (relay 601)

Jarvis's read of the plan asked for a byte comparison of the ClientHello, not a field comparison, and for seeded
negative controls on the source guard. Both are built. The plan's section 13 is the specification.

- **The comparison is now byte for byte, against committed bytes.** `tools/tls-policy-tests/src/fixed.rs` is a
  provider whose two sources of randomness are fixed: rustls's `secure_random` (the hello's random, the session id
  and the extension-order seed) and the X25519 private key (a test-only group that injects the key and uses
  `x25519-dalek`'s real arithmetic). `fixtures/hello-kernel.hex` and `hello-user.hex` are the bytes the frozen old
  code sends under it, made by `examples/capture-baseline.rs`. The test asserts: the old code repeats itself; the
  old code equals the committed bytes; **the new code equals the committed bytes**. Nothing is masked.
- **How the test reaches the provider.** `tls_policy` has two internal functions, `shape` and
  `client_config_from`, that take the base provider as an argument; the public `provider` and `client_config` call
  them with the real one. They are `pub(crate)`, so `libneo` does not export them, and the test crate reaches them
  because it compiles the module by path. No fixed random source exists in a product build. A test checks both are
  still `pub(crate)`.
- **A second test** ties the fixed provider back to the real one: with the real provider, the hello parses to the
  same fields as the baseline.
- **The guard has a seeded negative control for each thing it forbids** (fourteen: a provider built in place, group
  and suite assignments, version lists, root store and verifier calls, clock types, a configuration built directly).
  Each is planted in a copy of each consumer's source and must be caught.
- **An empty offer is an error:** a record layer and a provider with no suite in common, or no groups, gives
  `PolicyError::Refused`.
- One line of `tls_policy` changed shape for this: the kernel record layer's suite is now selected by keeping the
  provider's ChaCha20-Poly1305 entry, not by assigning a one-element list. The byte comparison covers it.

**Mutation checks on the byte comparison:** changing the ALPN value, reversing the group order, and forcing TLS 1.3
only for user space each made it fail.

**Run on this head:** `tls-policy-tests` 8 passed with `tls12` and 8 without; the rung 0b tripwire 7 passed;
workspace clippy `-D warnings` and `cargo fmt --check` clean; the broker builds for the user target. The test crate
adds `x25519-dalek` 2.0.1 as a direct dependency (already in the lockfile). What was not run is unchanged from
above: no QEMU scenario, no full close-gate, no target build of the other images.

## Addendum, 2026-12-06: relay 604 (Chad), one fail closed

Chad passed five of six items on `3eaaa67ce..7a5794bc9`. The fail: this RETURN said the comparison fails when the
ALPN value is changed, but only the group-order case was a committed test. That was right, and the rewrite for
relay 601 had since dropped the group-order case from the committed tests too.

`a_changed_choice_does_not_send_the_baseline` now commits the cases: unchanged equals the baseline; then a changed
ALPN value, a reversed group order, a dropped group, an added suite, another server name and (with `tls12`) a
dropped version each give bytes that differ from it. The earlier "mutation checks" in this RETURN were edits to
`tls_policy.rs` run by hand; they are still true, and this test is the standing form of them.

`tls-policy-tests`: 9 passed with `tls12`, 9 without.

**For the PR body, when there is one:** rung 1.1's evidence is "each configuration sends the committed baseline
bytes under a fixed random source". With the real random source two hellos are never the same bytes, and the
field-by-field test covers that case.

## Addendum, 2026-12-07: the two QEMU scenarios, run locally

The close-gate is host-side, and landing mode means this branch has had no CI run. The two scenarios that link the
routed TLS paths were run in this seat's container on `13915957d` (QEMU 8.2.2; CI uses 10.2.3):

| Scenario | What it exercises | Result |
|---|---|---|
| `phase4_https_fetch` | `libneo::tls` through `tls_policy`, kernel record layer | pass, first attempt |
| `fetch_broker` | the broker's TLS through `tls_policy`, user-space record layer | pass, first attempt |

This is local evidence, not the PR's CI run; the PR's own run is still owed when landing mode lifts.

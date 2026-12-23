<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: a design read of Veilid, and what we can learn from it

**Date:** 2026-12-23. **Asked by:** J.c. ("what can we learn from" Veilid). **Kind:** research only. No code is
copied here, nothing was built or run, nothing was filed upstream.

## 0. What was read, and how

- **Source:** `https://gitlab.com/veilid/veilid`, cloned with `git`, read from the files themselves.
- **Pinned commit:** `afc3f13582848d8c01fe56de12ce3088baa949e1` (committed 2026-12-14, subject "release cleanup").
  `veilid-core` is version 0.6.0 (`veilid-core/Cargo.toml:4`).
- **Licence:** MPL-2.0 (`Cargo.toml:19`, `LICENSE`), the same as our source tree.
- **Size:** `veilid-core/src` is about 179,000 lines of Rust. The workspace lock file names 665 packages.
- **Not read:** veilid.com and the developer book (not reachable from here), the Flutter, Python and WASM bindings,
  and the tests. Statements about behaviour come from the code and its doc comments at the pinned commit, not from
  running a node.
- **Our side:** every `file:line` for our tree is on `origin/main` at `0feb84db7` unless a branch is named. OT-129's
  signed-manifest crate is only on `claude/ot129-pq-2b-3a`; the mail THINK is on `claude/mail-feeds-research` at
  `56d2ffc18`.

Veilid paths below are relative to the repository root at the pinned commit.

## 1. Summary

Veilid is a peer-to-peer framework: every user runs the same node, nodes find each other through a Kademlia-style
routing table, and applications get three things from it: messages to a peer over routes that hide both ends'
addresses, a distributed key-value store whose records are signed by their owner, and local encrypted storage.

| # | Idea | Veilid | Us |
|---|---|---|---|
| 1 | Versioned crypto suites | One four-character tag per whole suite, on every key, signature, hash and envelope | **Have it**, per algorithm and stricter; a few older formats carry no hash tag |
| 2 | Identity is a key pair | Yes, for nodes and for record owners | **Lack it**: one local account with a password verifier |
| 3 | Encrypted store plus a small protected store | Yes: an encrypted table store, its key in the OS keychain | **Partly**: a vault process with the same shape for passwords; no general encrypted store, no hardware-backed slot |
| 4 | Private and safety routes | Yes, one hop each by default, at most five | **Lack it**, and nothing planned needs it |
| 5 | Signed, sequenced DHT records for a person's own data | Yes | **Lack it**; OT-42 (deferred) is the nearest plan |
| 6 | Same node everywhere, no privileged servers | Mostly: bootstrap nodes and their signing keys are the exception | Not applicable today: we have no peer node at all |
| 7 | Treatment of untrusted peer input | Size caps, signatures first, a time window, per-address rate limits, timed bans | **Partly**: size caps in our parsers; no rate control, parsers not fuzzed in CI |

What is worth adopting is in section 10. In short: (1) finish what OT-129 already decided, giving the older
formats an algorithm tag; (2) design the record format for syncing one person's machines (OT-42) on Veilid's
record model, without its network; (3) add per-source rate control and timed bans to anything of ours that
listens. Porting Veilid itself is not recommended (section 9).

## 2. Versioned crypto suites

**What Veilid does.**

- A suite is named by a four-character code, `CryptoKind` (`veilid-core/src/crypto/types/mod.rs:8`). The one real
  suite is `VLD0` (`veilid-core/src/crypto/crypto_system/vld0/mod.rs:12`): Ed25519 signatures, X25519 key
  agreement, HPKE over X25519, XChaCha20-Poly1305, BLAKE3, Argon2 (the calls are at `vld0/mod.rs:26-693`; the
  crates are listed in `veilid-core-optimized/Cargo.toml:46-77`). There is also a `NONE` suite for tests.
- Every key, signature, hash, node id, route id and record key is a pair of (kind, bytes)
  (`veilid-core/src/crypto/types/crypto_typed.rs:19-24`; the list of types is `types/mod.rs:62-105`). As text it
  is written `VLD0:<base64>`. A bare value with no prefix is read as the best kind the build supports
  (`crypto_typed.rs:15`).
- An identity can hold one key per suite at once: a "group" keeps at most one entry per kind, sorted best first
  (`veilid-core/src/crypto/types/crypto_typed_group.rs:11-16`). Suites the build accepts are an ordered list
  (`veilid-core/src/crypto/mod.rs:35-52`), and two peers use the best kind both have (`types/mod.rs:34-37`).
- The wire envelope has its own version code `ENV0`, followed by the suite's code, so the framing and the
  algorithms change independently (`veilid-core/src/crypto/envelope/mod.rs:23-45`).
- The next suite is named but not built. `VLD1` is a constant and nothing else
  (`veilid-core/src/crypto/crypto_system/vld1/mod.rs:1-6`), its entry in the accepted list is commented out
  (`crypto/mod.rs:48-51`), and the calls that would need it return "unimplemented"
  (`crypto_system/mod.rs:183,193`). The doc comments say it is to be ML-DSA and ML-KEM (`types/mod.rs:64-85`).
  **Veilid has no post-quantum protection today.**

**What we do.** We already have this, decided in OT-129 and built in a stricter form.

- `userland/pq-core/src/suite.rs:5-32`: every format that depends on an algorithm carries a 4-byte `SuiteTag`
  (registry version, a reserved zero byte, a 16-bit algorithm id). A reader rejects a tag it does not know and
  never treats an unknown id as a default. Ids are at `:68-75`.
- `Plans/DECISION-2026-12-04-ot129-post-quantum.md:21`: every stored format gets an algorithm identifier and a
  version, with an authenticated policy epoch that cannot be lowered.
- On `claude/ot129-pq-2b-3a`, `userland/signed-manifest-core/src/envelope.rs:4-32`: magic `NEOSIG1\0`, an envelope
  version, and each signature carries its own tag. Both Ed25519 and ML-DSA-87 are required
  (`signed-manifest-core/src/lib.rs:10-12`).
- The vault record carries key-derivation and cipher ids, authenticated
  (`docs/ADR-075-cap-bounded-password-vault.md:79-85`).

**Differences that matter.**

| Point | Veilid | Us | Which is better for us |
|---|---|---|---|
| What a tag names | A whole bundle of six algorithms | One algorithm | Ours. A bundle tag is shorter and makes negotiation one comparison, but replacing one algorithm means a new bundle and re-keying everything under it. A hybrid pair fits our scheme directly; in Veilid's it needs a new suite. |
| Unknown tag | Bare value falls back to the best kind | Rejected | Ours. A default is where downgrade bugs come from. |
| Downgrade | Best common kind wins; no epoch | Policy epoch that only rises | Ours. |
| Several keys per identity during a change | Yes, one per suite, as a first-class type | Not modelled | **Veilid's.** When we replace a signing algorithm we will need "this key or its successor" for a while. Our root format has a release-key version and a minimum (`signed-manifest-core/src/root.rs:4-13` on the branch), which covers releases; nothing covers a user or device key yet because we have none (section 3). |
| Older formats | Everything tagged | NeoFS (`kernel/src/fs/neofs/format.rs:24-25`), the install bundle (`kernel/src/install_bundle_logic.rs:59-60`) and the action log (`userland/action-log-core/src/lib.rs:26-27`) have a format version but use BLAKE3 with no hash tag | Gap on our side, already named by the decision (`DECISION…:15,21`). |

**Verdict: have it.** The lesson is not the mechanism but the reminder that it only works if nothing is left
untagged. See adoption 1.

## 3. Identity is a key pair

**What Veilid does.** A node's identity is a key pair it generates for itself; the public key is the node id
(`veilid-core/src/veilid_config.rs:545-558`: empty means "generate fresh"). The same holds for data: whoever holds
a record's owner secret key is its owner (`veilid-core/src/veilid_api/routing_context.rs:432-440`). No server
issues, stores or can revoke an identity. The price is the usual one: lose the secret key and the identity is gone;
copy it and there are two of you. The code has no recovery scheme; that is left to applications.

**What we do.** Identity is a local account record, not a key.

- `docs/THINK-2026-10-27-ot66-login-session.md:22-26`: a user is a userland record with no kernel uid; a session
  is the set of capabilities handed out at login.
- `:101-112`: one account, made at first boot: 16 random bytes of id, a display name, a credential, a home.
- `userland/login-core/src/lib.rs:2-14`: the credential is an Argon2id verifier of the password (`NEOCRED1`).
- There is likewise no account on anyone's server. That half we already have.

**Verdict: lack it, and do not need it on one machine.** A password verifier is enough to open a session on the
machine in front of you. A key pair becomes necessary the moment the owner has to be recognised by *another*
machine: a second device of theirs (OT-42, `docs/OPEN-THREADS.md:42`), or a signed message. At that point the
account should gain a key pair generated on the device, with the secret held by the vault process and never by
apps (ADR-075's rule that the master key never leaves the vault, `docs/ADR-075-cap-bounded-password-vault.md:14-19`).
Adding a key to the account changes the account format and what a session's capabilities can do, so it is J.c.'s
decision when OT-42 opens. Nothing to do before then.

## 4. An encrypted store and a small protected store

**What Veilid does.** Two stores, deliberately unequal.

- The **table store** is a general key-value database (SQLite natively, IndexedDB in a browser:
  `veilid-core/Cargo.toml:158,221,274`). Values are encrypted with XChaCha20-Poly1305 under a random nonce; keys
  are encrypted too, with a nonce derived from the key's content so that the same key always encrypts to the same
  bytes and can still be looked up (`veilid-core/src/table_store/mod.rs:1284-1312`). Even table names are stored
  as an encrypted map (`table_store/mod.rs:33,203-218`).
- The **protected store** holds a handful of small secrets in the operating system's keychain
  (`veilid-core/src/protected_store/native.rs:39-54`). Its one built-in entry is `device_encryption_key`, the key
  that unlocks the table store (`protected_store/mod.rs:16`). Applications cannot read or overwrite that entry
  through the public API (`protected_store/mod.rs:14-29`).
- An optional password wraps the device key before it goes into the keychain: Argon2 derives a key from the
  password, which encrypts the device key (`table_store/mod.rs:404-510`). Changing the password re-wraps one small
  value instead of re-encrypting the database (`table_store/mod.rs:553-575`).
- If no keychain is available the node refuses to start, unless the configuration explicitly allows a plain file
  fallback (`protected_store/native.rs:153-206`). A locked keychain is treated as "try again", not as "missing",
  so a fallback never overwrites secrets that are merely locked (`native.rs:168`).

**What we do.**

- The vault (`docs/ADR-075-cap-bounded-password-vault.md`) is the same split, for passwords: one process holds the
  master key and the encrypted store, and neither leaves it (`:14-19`); it has no network capability (`:48-50`);
  Argon2id and ChaCha20-Poly1305 (`:58-63`). Its record format is `userland/vault-core/src/record.rs:6`.
- The mail THINK's auth broker (`docs/THINK-2026-12-23-mail-and-feeds-research.md:290-332` at `56d2ffc18`) takes
  the split one step further than Veilid: the mail app never sees the password at all. A broker gets a one-shot
  grant from the vault for one sign-in, signs in, wipes the secret and hands back the open connection.
- `.system/` paths are gated by a capability only neo-init holds (`kernel/src/sched/process.rs:212,1074`;
  `docs/SDK-ABI.md:202-203`).

**Differences.**

| Point | Veilid | Us |
|---|---|---|
| Who may read the secret | Any code in the application's process | Only the vault process; callers get results or one-shot grants. **Ours is stronger.** |
| A general encrypted store for app data | Yes | No. NeoFS is not encrypted at rest; only vault records are. |
| Where the unlocking key rests | The OS keychain, which on phones and Macs is hardware-backed | A key derived from the password each time (`ADR-075:191`: nothing is stored that could verify a guess). No hardware-backed slot. |
| Changing the password | Re-wrap one key | Not stated in ADR-075 for a vault with many records |
| Hiding names as well as values | Yes | Vault only |

**Verdict: partly.** Two things are worth keeping in mind, neither urgent:

- **Wrap, do not derive, once there is more than a vault.** If we ever encrypt user data at rest, Veilid's shape
  is the right one: a random data key, wrapped by a key derived from the password (and later by a TPM), so a
  password change or a second unlock method touches one small record. This is a storage-format decision and would
  go to J.c. with that work.
- **"Locked" is not "absent".** Their rule that a store which cannot be read right now must never be replaced by a
  fresh one is the same class of bug as our write guard's "damaged is not blank" rule, and worth carrying into any
  vault recovery path.

## 5. Private routes and safety routes

**What Veilid does.** Each end hides its own address, independently.

- A **private route** is built by the receiver: a chain of hops ending at itself, published as an opaque blob.
  Anyone holding the blob can send to it without learning where it ends
  (`veilid-core/src/veilid_api/api.rs:749-763`, import at `:867-878`).
- A **safety route** is built by the sender: a chain of hops in front of its own traffic
  (`veilid-core/src/veilid_api/types/safety.rs:232-241,269-286`).
- A message travels sender, safety hops, private hops, receiver. Each hop's instructions are encrypted to that hop
  alone (`veilid-core/proto/veilid.capnp:184-215`).
- The default is **one hop** each (`veilid-core/src/veilid_config.rs:529-535`); the most a node will carry is
  four by default and five at the limit (`veilid_config.rs:1217-1227,1917-1924`).
- Routes are tested before use and kept under repair: idle routes are pinged, failing ones dropped, four spare
  safety routes kept ready (`veilid-core/src/routing_table/route_spec_store/mod.rs:41-58`). The route machinery
  alone is about 6,100 lines (`route_spec_store/`).
- Sending to a bare node id, which reveals the sender, is behind a feature named `footgun-nodeid-target`
  (`veilid-core/src/veilid_api/routing_context.rs:416-417`).

**What it would cost us.** Routes are not a feature one adds to a client. They need other people's nodes to
forward for you, and yours to forward for them. That means: a node that accepts inbound traffic from strangers on
every machine (we have listening sockets, `docs/SDK-ABI.md:299-300`, but no service that uses them beyond
loopback); the whole peer layer underneath (routing table, NAT crossing, section 7); and bandwidth and battery
spent on other people's traffic. With one hop each side, an observer who runs or watches both hops can link the
two ends; the code's own default is a trade for speed, not strong anonymity. We found no analysis in the
repository of what the routes resist.

**Does anything we plan need it?** No. A search of `docs/`, `Plans/` and the backlog finds no plan for onion
routing, mixnets or hiding the user's address. The mail and feeds work talks to ordinary servers over TLS. OT-42
is between the owner's own devices, which trust each other and do not need to hide from each other.

**Verdict: lack it; leave it.** If hiding the user's address ever becomes a goal, using an existing network as a
client (a Tor or similar client in a broker process holding the dial capability) is far cheaper than becoming a
relay network. That would be a new backlog item, not something to start now.

## 6. DHT records for a person's own data

**What Veilid does.**

- A record is addressed by a key derived from its owner's public key and its schema, so creating the same owner
  and schema twice gives the same record (`veilid-core/src/veilid_api/routing_context.rs:432-440`).
- A **schema** fixes how many numbered slots ("subkeys") the record has and who may write which. `DFLT`: only the
  owner writes (`veilid-core/src/veilid_api/types/dht/schema/dflt.rs:3-19`). `SMPL`: the owner plus named members,
  each with their own run of slots (`schema/smpl.rs:3-30`). Limits: 1,024 slots and 256 writers per record
  (`schema/mod.rs:22-24`), 32,768 bytes per slot and 1 MiB per record
  (`veilid-core/src/veilid_api/types/dht/mod.rs:36-38`).
- Every value is signed by its writer and carries a **sequence number**; a storing node accepts only a higher one
  (`veilid-core/src/storage_manager/set_value.rs:66,601-603`). On reading, the highest sequence number wins; if
  nodes hold different values at the same number, the value most of them hold wins
  (`routing_context.rs:690-693`).
- Values can be encrypted with a secret that travels with the record's key, so storing nodes hold ciphertext
  (`veilid-core/src/crypto/types/record_key.rs:3-17`; `veilid-core/src/storage_manager/record_encryption.rs`).
- Writes made offline are queued and sent later (`veilid-core/src/storage_manager/constants.rs:13-18`), a node can
  ask to be told when a slot changes (`routing_context.rs:830`), and several records can be changed together in a
  transaction (`veilid-core/src/storage_manager/transaction.rs`).
- A value is written to 5 nodes and read from 3 by default (`veilid-core/src/veilid_config.rs:1287-1296`).
  Records are kept alive by being re-published; a record nobody refreshes is eventually dropped. It is a meeting
  point, not an archive.

**What we do.** Nothing. OT-42 (`docs/OPEN-THREADS.md:42`, deferred) states the goal: the owner's own devices under
one capability graph, with no cloud. The research so far is about delegation between devices
(`docs/THINK-2026-07-03-harmonyos-federation-mechanisms.md`), not about how data moves. There is no plan for sync,
backup, CRDTs or a DHT.

**What is worth taking, and what is not.** The record model separates cleanly from the network that carries it.

- **Worth taking, as a design:** a record that is (owner key, schema, numbered slots), each slot value signed and
  sequenced, with writers named in the schema. For one person's machines this gives: one slot run per device, so
  two devices never write the same slot and there is nothing to merge at the slot level; any device can check any
  value without trusting whoever carried it; a stale copy can never replace a newer one. Our action log is
  already a hash chain (`userland/action-log-core/src/lib.rs:2-12`); a per-device log in a per-device slot run is
  a natural fit.
- **Not worth taking:** the public DHT as the carrier. Two machines owned by one person can exchange records
  directly on the home network, or through any untrusted relay or storage service, because the signatures and
  the encryption do the protecting. That needs none of the routing table.
- **What Veilid does not give:** merging. "Highest sequence number wins" loses one side of a concurrent edit to
  the same slot. It works when each writer owns its slots. Shared editable state (settings changed on two
  machines) needs a rule on top, which Veilid leaves to applications.

**Verdict: lack it.** See adoption 2. It defines a new format and a new identity, so it goes to J.c.

## 7. The same node everywhere, bootstrap, and NAT

**What Veilid does.**

- One library, `veilid-core`, runs on desktop, phone and in a browser. It is asynchronous throughout and picks its
  runtime at build time: tokio by default, async-std, or the browser's (`veilid-core/README.md`, "Cargo
  features"; `veilid-core/Cargo.toml:204-211`).
- Nodes are equal in protocol but not in role. Each advertises **capabilities**: route, tunnel, signal, relay,
  validate-dial-info, DHT, app-message, bootstrap, block-store
  (`veilid-core/src/veilid_api/types/veilid_capability.rs:6-24`). A phone can decline to relay; a server can do
  everything. The top-level README says plainly that well-connected servers "help the network more than others"
  (`README.md`, "Run a Node").
- **Bootstrap is the privileged part.** A new node dials `bootstrap.veilid.net` by default and trusts three
  signing keys built into the code (`veilid-core/src/veilid_config.rs:594-603`). The bootstrap's answer is a
  signed list of nodes (`BOOTSTRAP-SETUP.md:1-13`). A network can run with no signing key, and the same file says
  what that costs: "nothing tells a node which network it reached, since DNS is open to tampering". Anyone can run
  a separate network with their own bootstrap and keys.
- **Transports:** UDP, TCP, WebSocket, secure WebSocket, and two WebTransport modes
  (`veilid-core/src/network_manager/types/protocol_type.rs:89-97`). A browser node can only dial out.
- **Crossing NAT**, in order of preference (`veilid-core/src/routing_table/types/contact_method.rs:6-21`):
  an existing connection; direct; ask the peer, through a third node, to connect back; ask it to open a hole from
  both sides at once; send through a relay. UPnP port mapping is on by default
  (`veilid-core/src/veilid_config.rs:724-753`). A node works out its own reachability by asking others to dial it
  back.

**What we do.** We have no peer node, so the comparison is about ingredients.

- Present: IPv4 and IPv6, UDP sockets, our own TCP, DNS, DHCP (`kernel/src/net/mod.rs:4-40`), TLS in userland
  (`userland/libneo/src/tls.rs:2`), listening sockets (`docs/SDK-ABI.md:299-300`).
- Absent: WebSocket, QUIC, UPnP, any NAT traversal, any asynchronous runtime for our programs, and `std::net`
  (`userland/neoplutarch-std-overlay/apply-overlay.py:345-352` lists `net`, `process`, `pipe` as unsupported).

**Verdict: nothing to adopt now; two notes for later.**

- The **capability list per node** is the honest form of "no privileged servers": equal protocol, unequal
  duties, each declared. If our devices ever talk to each other, a low-power device declaring what it will not do
  is the right shape, and it matches how our own capabilities already work.
- **Bootstrap trust is a built-in key.** Any design of ours that finds peers through a name must sign what the
  name returns, for the reason Veilid's own document gives. For one person's devices the better answer is to need
  no bootstrap at all: devices that have been paired know each other's keys.

## 8. Untrusted input from peers

**What Veilid does.** Several layers, each cheap, in this order.

1. **Size first.** An envelope is at most 65,507 bytes and at least 170 (`veilid-core/src/crypto/envelope/mod.rs:10-11`);
   application messages and record values at most 32,768
   (`veilid-core/src/veilid_api/routing_context.rs:394`; `types/dht/mod.rs:36`).
2. **Version and suite checked before anything is parsed** (`crypto/envelope/mod.rs:85-103`).
3. **Signature over the whole envelope**, header included, so a relay cannot alter it (`envelope/mod.rs:43-44`).
4. **A time window.** A message more than 10 seconds old or ahead is dropped
   (`veilid-core/src/veilid_config.rs:1224-1225`), and a repeated timestamp from the same sender is refused as a
   replay (`veilid-core/src/network_manager/address_filter.rs:20-49`). The filter also knows when the node itself
   was frozen, so a pause does not make every peer look late (`address_filter.rs:51-56`).
5. **Per-source limits.** At most 32 connections per IPv4 address or per IPv6 /56, and 128 new connections a
   minute from one source (`veilid_config.rs:1355-1361,1390-1393`).
6. **Timed bans with a named reason.** A peer whose packet is too short, mis-framed, fails to decrypt or fails to
   decode is banned for 60 minutes, by address for transport-level faults and by node id for message-level ones
   (`veilid-core/src/network_manager/types/punishment.rs:3-22`; `address_filter.rs:6-8`). The tables that remember
   this are themselves bounded (`address_filter.rs:7-8`).
7. **Lists capped before they are allocated or walked**, and a record value checked against its schema and
   signature wherever it arrives from (`CHANGELOG.md:195,198-199`).

The change log is candid about how this was learned: each of the following was a real fault, found by outside
reporters, and fixed: a non-ASCII character in an address that crashed the node (`CHANGELOG.md:193`); oversized
lists of empty elements (`:195`); small unauthenticated requests drawing large replies (`:196`); a connection flood
that deadlocked the connection manager (`:427`); an oversized WebSocket header that pinned a CPU (`:1132`, with
the proof of concept kept in `doc/security/poc/`).

**What we do.**

- Size caps exist in each parser: TCP receive queue 64 KiB (`kernel/src/net/tcp.rs:120`), half-open connections
  reaped (`tcp.rs:123-127`), SYNs refused when the backlog is full (`tcp.rs:64-66`); DNS packet and name limits
  (`kernel/src/net/dns.rs:26-28`; `kernel/src/net/dns_name_logic.rs:17-22`); TLS record 16 KiB
  (`kernel/src/net/tls_record.rs:21-23`); frame size and a per-pass receive budget
  (`kernel/src/net/rx_logic.rs:19`; `kernel/src/net/rx.rs:50`).
- **No rate control and no bans** anywhere in the network stack.
- **The parsers run in ring 0, are not fuzzed, and their tests are not in CI**
  (`Plans/PLAN-2026-12-02-robustness-survey.md:25-27`). The plan to fix that exists (`:47,67`; backlog B-9,
  `docs/BACKLOG.md:21`). One known bug: legal DNS names with 16 or more labels are refused (`:23-24`).

**Verdict: partly.** Veilid's faults are the same classes our robustness plan already expects, which is evidence
the plan is aimed correctly. What we lack outright is layers 5 and 6. Today almost nothing of ours listens, so the
exposure is small; it stops being small with the first service that does. See adoption 3.

## 9. Could any of it run on our OS?

Not as it is. What a port would need, as a chain of dependencies:

| Step | Needs | State here | Cycles (build, gate, diagnose) |
|---|---|---|---|
| A | `std::net` (TCP and UDP sockets, listeners, name lookup) in our std overlay | Listed as unsupported (`apply-overlay.py:345-352`); the kernel syscalls exist | 3 to 5; mechanical, but every call needs an error mapping and a scenario |
| B | A readiness interface (the equivalent of epoll) that tokio's reactor, mio, can sit on | Absent. We have blocking calls and `SYS_WAIT_ANY`. mio is an empty stub in the browser lane (`third_party/ot61-browser/stubs/mio-1.2.4`) | 5 to 10; **new kernel interface, touches the scheduler's wait paths** (SMP-core review, cross-family lens) |
| C | tokio with its multi-thread runtime, timers and net | Vendored only into browser test crates; no runtime in the OS | 3 to 6 after B |
| D | SQLite (C) for the table store, or a replacement backend | No C library for it in userland outside the browser lane's toolchain | 3 to 6, or write a NeoFS-backed backend for the `keyvaluedb` interface: 2 to 4 |
| E | A keychain backend for the protected store | Our vault could be it; needs a small adapter | 1 to 2 |
| F | TLS via aws-lc-rs (C and assembly) and QUIC (quinn) for WebTransport, or build without those transports | Our TLS is rustls with a different provider | 0 if left out (UDP and TCP only; then the default bootstrap, which is WSS and WebTransport, is unreachable: `CHANGELOG.md` 0.6.0 notes); 4 to 8 if kept |
| G | Cap'n Proto runtime, 600-odd other crates | Vendoring and licence review of each (our survey rule) | 2 to 4, mostly review |
| H | Then the node itself: clocks, random numbers, interface discovery, UPnP | Each a platform shim | 3 to 6 |

Depth: A, then B, then C, then the rest in parallel, then H. That is on the order of 20 to 45 cycles, two of the
steps (B and C) kernel-touching with full-tier gates, to arrive at a node that relays strangers' traffic on a
machine whose design is built around not doing that. Step B is the only part with value of its own: a readiness
interface would also serve the browser lane and any future server. It should be judged on those, not on this.

**Recommendation: do not port.** Take designs (section 10), not the code.

**If code were ever wanted later**, the only pieces small and self-contained enough to consider are the typed-key
wrappers (`veilid-core/src/crypto/types/crypto_typed.rs`, `crypto_typed_group.rs`) and the DHT schema encoders
(`veilid-core/src/veilid_api/types/dht/schema/`). Both are MPL-2.0: the files would keep their notices, stay under
MPL-2.0 file by file, go under `third_party/veilid/` with the commit recorded, and get a NOTICE entry. Both are
also short enough that writing our own to our tag scheme is the better course. Their policy on machine-written
contributions is stated: the project "does **not** accept pull requests that are fully or predominantly
AI-generated" (`AGENTS.md:3-4`; `CONTRIBUTING.md:7`). Under our standing rule that means any change of ours to
their code would be carried as a local patch and never offered upstream. Nothing is being offered.

## 10. Worth adopting, ranked

At most three, as asked.

**1. Finish the tagging OT-129 already decided: give every stored format that still names no algorithm a tag.**
Veilid's whole scheme rests on nothing being untagged. Ours has three formats that fix BLAKE3 by silence: NeoFS
checksums, the install bundle's per-part digests, and the action-log chain. The decision
(`Plans/DECISION-2026-12-04-ot129-post-quantum.md:15,21`) already says to version them. Worth adding from Veilid:
a format should be able to hold a value under the old algorithm and the new one side by side during a change, as
their key groups do.
*Touches formats (NeoFS on disk, the install bundle, the action log) and their byte oracles (I-12): **goes to
J.c.** before any format changes.* Cost: one design note, then one small rung per format, each with a migration
rule. Not urgent: BLAKE3 is not under threat; the point is to do it before more data exists in the old layout.

**2. For OT-42, design the sync record on Veilid's model: owner key, schema, per-device slot runs, signed and
sequenced values, optional encryption; carried directly between the owner's machines, with no DHT.**
It gives checking without trusting the carrier, no stale overwrite, and no merge problem where each device writes
only its own slots. It needs the account to gain a key pair (section 3).
*Touches identity, the permission model (what one device may do on another's behalf) and a new format: **goes to
J.c.**, and only when OT-42 is opened; it is deferred today.* Cost: a THINK with a cross-family review, since the
record's rules are a security boundary.

**3. Per-source rate control and timed bans for anything of ours that accepts input from the network.**
Three small pieces from section 8: a cap on connections and on new connections per minute per source address or
prefix; a bounded table of sources that sent malformed input, refused for a fixed time with the reason recorded;
and lists capped before they are allocated. Add to the robustness plan as a step beside the fuzzing work
(`Plans/PLAN-2026-12-02-robustness-survey.md`).
*Touches no invariant, permission or format; it is a policy inside the network stack. PM-level.* It would be
kernel-touching (TCP accept path), so full-tier gate and AAG when built. Low priority until something listens
beyond loopback.

Considered and not ranked: the wrap-don't-derive key layout (section 4), which belongs with whichever work first
encrypts user data at rest; per-node capability lists (section 7), which belong with OT-42; private routes
(section 5), which nothing needs.

## 11. What Veilid's own documents say about audits and limits

- **Audits: none stated.** No file in the repository at this commit mentions an external security audit. The
  README lists "Security reviews" among the kinds of help the project is looking for (`README.md`, "Development").
  The developer book and website were not reachable and may say more.
- **Version:** 0.6.0, pre-1.0, with a long list of breaking changes in this release alone (`CHANGELOG.md:1-12`).
- **Security fixes are recorded openly**, with credit to reporters, and proofs of concept are kept
  (`CHANGELOG.md:193-199,427,1132`; `doc/security/poc/`). Several were remote crashes or resource exhaustion by
  any peer.
- **Post-quantum:** planned as `VLD1`, not implemented (section 2).
- **Bootstrap depends on names and built-in keys**, and an unsigned network cannot tell a node which network it
  joined (`BOOTSTRAP-SETUP.md:8-13`).
- **Anonymity:** default routes are one hop each side (section 5); no stated analysis of what that resists was
  found in the repository.
- **Storage is not permanent:** deleting a record locally "does not delete it from the network", and a record
  nobody refreshes is not kept (`veilid-core/src/veilid_api/routing_context.rs:641-645`).
- **Insecure key storage** exists as an explicit, off-by-default fallback (`protected_store/native.rs:153-206`).

## 12. Prior-art table (survey rule)

| Project | What it is | Licence | Last commit read | Alive? | Take |
|---|---|---|---|---|---|
| Veilid, `gitlab.com/veilid/veilid` | Peer-to-peer framework in Rust | MPL-2.0 | `afc3f1358`, 2026-12-14 | Yes: active releases, change log current | Designs only (section 10). No code. |

This note surveys one project because that was the question. Before OT-42's design, the same read is owed for the
alternatives in the same space (for example Iroh, libp2p, Automerge and similar record and sync designs), with
licences and dates checked the same way.

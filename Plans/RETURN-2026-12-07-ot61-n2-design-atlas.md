<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 757: OT-61 N2 design read (Atlas)

**Verdict: FAIL / revise the design before implementation.** D1-D4 remain the
PM's accepted choices; this read identifies contracts those choices do not yet
satisfy. No N2 implementation was built or changed.

Reviewed `docs/THINK-2026-12-07-ot61-n2-browser-fetches.md` at
`backup/ot61-n2-think`, `01d90f9b567352ff04b8cac13c4ad8975b06e9c6`, against
`backup/ot61-n1-fetch-r3`, `fc6a8e185dcf27cb22b0526ed39c7b6dad884964`.
Design references below mean that note; source references mean the pinned N1
stack, not current main. Paths abbreviated in the note as `neo-init/...` mean
`userland/neo-init/...`.

Executed the requested fetch and read of
`Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md` on origin/main.
That document contains relays 579-581, not 757; the user's queue line supplies
757's scope, branch and RETURN destination. Followed its docs-only instructions:
no close-gate run and no disk reclaim. RAG health on `127.0.0.1:8404` returned
connection refused; read pinned source directly. The Windows RAG startup path is
not available in this Linux workspace.

## 1. Authority — FAIL

**D2 cannot be handed to the broker as written.** Design §3 D2 / lines 57-59
requires a WM-derived cap without GRANT at spawn. The ordinary and budgeted
userland spawn paths share `kernel/src/arch/x86_64/syscall.rs:2140-2205`:
non-file inheritance requires GRANT at line 2191 and otherwise returns EPERM.
`spawn_browser` already documents this constraint for BrowserRuntime at
`userland/neo-init/src/desktop_session.rs:5063-5089`.

Concrete sequence: derive `USE|DERIVE|REVOKE + DIAL` in the WM, then
`sys_spawn("fetch-broker", &[broker_channel, derived_dial])`. Spawn returns
EPERM before creating the broker. N1's kernel harness bypasses this userland
constraint by constructing inherited handles directly
(`kernel/src/test_harness.rs:4168-4198`); it does not prove D2 works in the WM.
Giving GRANT temporarily and letting the child drop it is a different contract
with a live delegation window. Specify an authorized transfer that installs a
GRANT-less child atomically, preserving a WM-held revocation ancestor; do not
silently weaken D2 to match the existing API.

**GRANT-less dial does not imply no transferable network authority.** The
broker's own request root is correctly stripped of GRANT, and both syscall
grant variants and the common install recheck that bit
(`userland/fetch-broker/src/main.rs:112-141`;
`kernel/src/arch/x86_64/syscall.rs:7014`, `9431`;
`kernel/src/sched/process.rs:4247-4250`). However, successful dial creates a
fresh-root TcpSocket with full rights, independently of the dial cap
(`kernel/src/arch/x86_64/syscall.rs:6250-6258`). Those rights include GRANT
(`kernel/src/sched/process.rs:290-291`, `315-319`). Neither grant syscall nor
the shared install refuses TcpSocket by kind.

Concrete adversarial sequence: after an authorized connection, a compromised
broker offers its socket over the content channel; content parks in
`SYS_RECV_GRANT`; broker invokes `SYS_TRY_GRANT(socket, USE + READ|WRITE)`.
The socket installs in content through `install_granted_cap`, despite the
GRANT-less dial ancestor. Content can now use network I/O directly. Blocking
`SYS_GRANT` and spawn inheritance accept that socket too. The current honest
broker streams bytes, but the requested authority boundary must survive a
compromised broker. Specify socket nondelegation on all transfer paths and test
it; checking only the absence of NetDial is insufficient.

The by-kind audit also finds an existing asymmetry: blocking grant refuses
MountAuthority and PowerControl (`syscall.rs:9460-9471`); try-grant does not
(`6997-7046`), and the shared install only has the ArthurStore kind refusal
(`process.rs:4240-4250`). Their normal minted rights lack GRANT, so this is
not evidence that a normally minted cap escapes; it does fail an unqualified
claim that the by-kind refusals hold on every grant path. Name and test the
required refusals instead of relying on that claim.

**Scope needs an explicit kernel feature and fixture exception.** Honest broker
policy checks HTTPS, bad ports, literal addresses and each redirect
(`userland/fetch-proto/src/policy.rs:102-121`, `139-160`, `162-202`;
`userland/fetch-broker/src/main.rs:158-177`). Host/port scopes are enforced by
`syscall.rs:6206`. But DNS-result public-address enforcement is conditional on
`net-dial-public-only` (`syscall.rs:6219-6248`); `net-dial-cap` alone does not
imply it (`kernel/Cargo.toml:296-300`). Also `fixture-loopback` retains
NON_PUBLIC specifically for phase4.test (`fetch-broker/src/main.rs:429-436`).
Design §2's "each request ... public addresses" needs that exception and §4's
scenario needs the stronger kernel feature, as N1 has at Cargo.toml:595-600.
Concrete sequence on the weaker kernel: request an HTTPS DNS name resolving to
127.0.0.1; the URL check accepts the name and dropping NON_PUBLIC does not stop
the dial. A WM-derived wildcard cap also bounds a compromised broker less than
the honest broker's URL policy: state the actual kernel scope separately.

**The literal browser isolation requirement has a WM exception to resolve.**
D1 gives content a session channel as well as the broker channel. The existing
handshake sends CREATE_SURFACE directly to the WM, receives a further surface
channel and later grants a buffer and activator
(`userland/script-closure-probe/src/browser_script.rs:233-330`). Thus content
already reaches another process without the fetch broker. After handshake,
"its only channel besides the session" (design §4) is also false because of the
surface channel. Preserve the desktop protocol, but explicitly allowlist its
WM channels and non-network authorities and identify the fetch channel by an
unambiguous inherited slot/identity. A runtime-table check must reject Socket,
TcpSocket and TcpListener too, and account for later grants, not merely startup
NetDial absence.

## 2. Lifetime — FAIL

Design §3 D1/D2, §5 T1 and §6 CP-53 promise channel-close exit plus WM revoke
and reap. They specify neither atomic death coupling nor a complete ownership
and rollback state machine. The broker only checks channel closure at the top
of its receive loop (`fetch-broker/src/main.rs:66-76`). During a request it can
retry dial indefinitely (`206-220`), wait on TLS, or block sending a response
(`86-89`). TLS has a per-wait 10 s no-progress timeout, not immediate
browser-death detection (`fetch-broker/src/tls.rs:26-58`).

Concrete sequence: browser sends FETCH; broker enters TLS or dial retry;
browser crashes or is killed; broker retains its request root and runs before
the WM next observes the death and revokes. This is already a forbidden live-cap
window, even if the next WM iteration eventually fixes it. A broker exit log
*after* the browser log proves eventual ordering, not absence of that window.
Both processes are separate children of the WM, not an automatically killed
process group. Browser exit-group cleanup handles its own threads
(`kernel/src/sched/process.rs:5840-5867`), not the broker.

Two more concrete failure sequences need contracts:

- Broker spawn succeeds, then budgeted browser spawn fails or its handshake
  fails. `spawn_browser` currently returns just a browser ProcessHandle
  (`desktop_session.rs:5074-5119`); no design owner or rollback handles the
  broker process, retained channel ends and revocation ancestor at each step.
- Session closes or WM exits while broker is stuck. Existing app shutdown
  (`desktop_session.rs:6000-6042`) tracks browser clients only. Closing a WM
  ancestor is not revocation: capability close/teardown reparents surviving
  descendants (`kernel/src/sched/process.rs:3514-3539`). A broker may retain
  its authority after the WM's handle is gone.

Specify exit, fault, external kill, WM-end, session-end, and every partial-spawn
failure edge, including revoke failure handling and retained endpoint closure.
The strict zero-window requirement needs a kernel-enforced lifetime/revocation
relationship at browser death, not post-observation WM polling. Killing the
broker is also necessary: revoking dial authority does not revoke already-open
sockets, deliberately installed as independent roots at syscall.rs:6255-6258.
This requirement cannot be discharged by the current "no new syscall" sentence
without explaining an existing mechanism that provides the coupling.

## 3. WM outside the data path — PASS at design scope

Design §3 D1 and §4 put the one content/broker channel directly between the two
children. The shim supplies the host ResourceHook and the broker parses HTTP
and TLS; no response is routed through the WM
(`fetch_shim.rs:104-151`, `174-277`; `fetch-broker/src/main.rs:248-305`). The WM
spawns and retains lifecycle metadata only. The existing WM limits each app's
turn and uses try-send replies (`desktop_session.rs:5316-5336`), and its reap
uses WNOHANG with a kill deadline (`5923-5948`). Broker traffic therefore has
no new WM receive/parser loop to flood; a hung browser's desktop handshake is
already bounded by Link (`1495-1618`).

Preserve those properties when resolving item 2: broker reap must use the same
nonblocking discipline, never `sys_wait(broker, 0)` in the WM loop. Fixture
readiness at session startup also needs a deadline and failure result. This
PASS is the proposed topology and cited bounded WM machinery, not validation
of an unwritten N2 spawn/reap implementation or a claim that the browser's shim
is itself stall-proof.

## 4. Test-only separation and kill-switch — FAIL as a complete contract

PASS subparts: D3/D4 and §4 expressly put the fixed URL and WM fixture start
behind browser-net-fixture. Existing N1 DNS injection is inside a scenario-only
block (`kernel/src/test_harness.rs:4128-4153`); use an equivalent dedicated N2
scenario guard, not a general desktop/net-dial guard. Root dial minting is
feature-gated (`kernel/src/main.rs:1190-1194`). Image A's explicit kernel roots
at `tools/xtask/src/main.rs:9061-9178` omit net-dial-cap; the shipped image
remains outside this scenario's authority grant.

The named userland guard is **not on fc6a8e18**. Its separate branch is
`backup/product-userland-feature-guard` at
`dd7f4958824c325a5e22f33a8a765335f0795782`; there,
`tools/xtask/src/product_userland_features_tests.rs:84-93` does classify
browser-net-fixture (and fixture-loopback) as test-only. This is a host-test
feature-closure guard for listed product builds, not a universal Cargo compile
rejection. The pinned stack's `product_features_tests.rs:98-139` checks only
kernel neo-test reachability. Record the guard as a required integration
prerequisite, with its required CI invocation, rather than claiming it already
protects this stack.

Concrete discriminator: make a product userland feature transitively enable
browser-net-fixture. On the pinned stack no userland fixture-closure test exists
to reject that edge. On the guard stack the test must fail. Also specify the
cross-crate feature mapping for neo-init, the browser binary, worker and broker,
including fixture-loopback, and the dedicated kernel DNS guard.

The off claim (§7) has no stated comparison procedure or feature implication.
Concrete configuration to resolve: browser-net disabled while
browser-net-fixture is selected. D4 would still start a fixture unless the
feature graph makes this configuration impossible or the start is gated on
both. Require fixture => browser-net in the relevant crates, and define an off
build/run against pinned S4b behavior with no fixture, broker, DNS injection,
extra inherited channel or fetched navigation. Clarify whether "bit for bit"
means source/behavior or executable bytes and supply the corresponding check.

## 5. Connectivity fault containment — FAIL

Design §6's three pitfall rows and §7's I-14 sentence do not constitute the
requested connectivity containment argument. PASS subpart: no new driver or
DMA producer is proposed; HTTPS remains CPU-side parsing over N1's existing
NIC/loopback path. That supports "no new device DMA", not the other two claims.

The dial syscall snapshots the handle and drops its lock before DNS/TCP
(`kernel/src/arch/x86_64/syscall.rs:6185-6187`), which is useful evidence, but
the note does not audit the complete spawn/fetch/cleanup path for governance
locks or state that network waits occur without such locks. Name the relevant
locks and the audited call boundaries.

Concrete stall sequence: broker takes a FETCH and then stops receiving; next
fetch enters `Shim::start_next`'s blocking channel send
(`fetch_shim.rs:130-140`). Host pump cannot reach its next deadline check or
browser session poll while that send is parked (`host.rs:580-637`). Separately,
a never-ready dial can remain in the broker's retry loop, and a flooding broker
can keep `Shim::poll`'s unbudgeted receive loop busy (`fetch_shim.rs:362-385`).
A pump timeout and broker_gone handling do not cover a live but stalled or
flooding peer. Specify deadlines, per-turn work limits, cancellation, browser
error/end behavior and how WM kill/revoke contains these cases. Include DNS,
connect, TLS, body and IPC stalls, rather than equating a closed channel with
all network failures. Existing per-I/O TLS timeouts and body/redirect bounds
are useful partial limits, not an end-to-end bound.

## 6. Scenario and failing control — FAIL

The positive shape in §4 is sound: use real launch, document/CSS broker logs,
fixture paths and independent pixel comparison. Existing
`tools/xtask/src/main.rs:28127-28174` can compare the window client rect against
a hand-derived frame while masking the pointer. The N1 oracle is 800x600
(`fetch_logic.rs:122-145`); N2 needs its stated independent 640x400 oracle and
capture trigger, rather than copying N1's hash. S4a's existing capture wrapper
checks F1/F2 on screen, not F0 (`main.rs:28177-28213`), so the wrapper must change
as well as the page load.

Concrete mismatch: run the unchanged N1 fixture page through the unchanged
shim. It loads the document and CSS, then sends
`http://phase4.test:4433/refused`, which the broker rejects. N1 requires exactly
**three** shim fetch records (`fetch_logic.rs:73-109`;
`fetch_page.rs:176-200`). N2 §4 line 89 requires exactly the document and CSS.
It will reject the inherited page's valid run. Distinguish two successful
resource fetches from the third policy-refused fetch and assert all three
outcomes. Cookie/history tests are expected response semantics, not a broken
pipeline control.

No N2 deliberately broken control is named. Concrete false-positive sequence:
render S4b's bundled red F0 while a separate broker fetch satisfies serial-log
presence checks; the same picture plus uncorrelated logs can pass without
showing that the fetched bytes caused the window. Require a control that
changes/removes the served stylesheet (or disables shim forwarding) while
retaining the same pixel expectation, and demonstrate that the scenario fails
at the identified frame/load assertion. Correlate logs with the launched
browser/broker identities and navigation. Add death/stuck-broker and failed
second-spawn controls for the lifetime claims; eventual exit logs alone do not
prove item 2. Product feature contamination and the off build need their own
failing/passing checks from item 4.

## Disposition

Revise the note to settle authority transfer, nondelegable network objects and
the explicit WM-channel exception; specify death-coupled revocation plus spawn
rollback; pin the guard dependency and feature graph; add the connectivity
containment argument; and repair the scenario oracle with a failing control.
Retain the accepted per-browser broker, WM-derived authority, fixed test URL
and test-only session fixture choices. This is a design gate, not a request to
build those changes in this RETURN.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 772: OT-61 N2 design revision 2 (Atlas)

**Verdict: A1 and K1 PASS at design scope. L1 is acceptable for the PM's
fixture-only scenario, but the all-exits lifetime contract and scenario need
the specific L1 corrections below. No image approval: K2 first.** This is a
design review, not verification of an implementation or approval of K1's code.

Reviewed `docs/THINK-2026-12-07-ot61-n2-browser-fetches.md` at exactly
`8959b2871166ab97c8f6e6efc73a4e4bfa456180`, not the subsequently advanced
`backup/ot61-n2-think` tip. Design section references below mean that revision.
Source references mean its pinned N1 base
`b9db5e5d123b7503daca9eba1ab3e7838a3a0ce8`, unless explicitly marked main.
Main was `ad0b105d0459638bd9c7a650c6509d8558013b19` after fetch.

Executed the requested `git fetch origin && git show
origin/main:Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`.
That dispatch contains relays 579–581; the user's queue line supplies relay
772's task, branch and RETURN path. Followed the dispatch's docs-only rule:
no close-gate run, no disk reclaim. RAG health at `127.0.0.1:8404` was connection
refused; read the known source paths directly. Its Windows startup path is not
available here.

The PM's queue-line decisions override the note's recommendations and dependency
tables: A1; runtime delivery by grant under the new feature; separately reviewed
K1 first; L1 for N2 only; K2 deferred to its own THINK before the first image
networking slice. Requiring K2 merely because revision 2 recommends it would
misread this assignment.

## 1. A1 and runtime delivery — PASS

Design §§3.1–3.1.2 correctly use existing grant rather than spawn inheritance.
`kernel/src/arch/x86_64/syscall.rs:2191` requires GRANT for ordinary non-file
inheritance and preserves the inherited rights. Do not inherit D0 at all:
spawn the broker with content and bootstrap channels, then grant D0 through
the bootstrap channel with both `offered` and the receiver's `max_rights`
excluding GRANT.

`kernel/src/sched/process.rs:4209` (`complete_grant`) locks CAP_GRAPH before
looking up the source by cap id, rechecks the source's GRANT at line 4247,
intersects source/offered/max rights at line 4252, and installs a fresh child
with `Some(source_cap_id)` at line 4281. The graph lock covers lookup through
installation. The WM's D0 remains installed as the revocation parent. Revoke
either precedes installation and makes it fail, or follows it and includes the
child. There is no intermediate GRANT-bearing broker handle and no
derive-and-close interval. The bootstrap channel is authority to communicate
with the WM, not a copy of its dial cap. The source lookup by cap id also
avoids confusing a reused donor handle slot with the original offer.

`SYS_GRANT`, `SYS_TRY_GRANT` and both receive forms converge on this install;
the source checks are at `syscall.rs:9431` and `:7014`. The proposed receiver
ceiling protects against a mistaken WM offer of GRANT. A compromised receiver
cannot expand the WM's offered mask. The harness must likewise install a
GRANT-less NetDial directly, and the broker rejects a GRANT-bearing harness
input (§3.1.1).

No excess authority arises from A1 itself. Two separate hazards must still be
removed: today's broker expects a different handle layout and derives/closes
the inherited dial cap (`userland/fetch-broker/src/main.rs:112`); today's dial
sockets have GRANT independently (item 2). Changing only the WM would not
implement A1. Keep the fixed host/port and NON_PUBLIC mask explicit: receiving
without GRANT does not narrow a wildcard scope. Apply the same bootstrap
intersection to BrowserRuntime before starting threads, as accepted by the PM;
the browser receives only USE + THREAD_SPAWN.

## 2. K1, transfers and revocation — PASS as specified

Design §3.2 fixes both defects identified in relay 757: the socket's rights
must be full TCP rights **with GRANT removed unless the authorizing dial cap
has GRANT**, and its parent must be that precise authorizing cap id. This is
not an intersection of TCP semantic rights with NetDial semantic rights.

For the broker's GRANT-less cap:

| Transfer | Why the socket cannot leave |
|---|---|
| Blocking SYS_GRANT | Source GRANT check, `syscall.rs:9431`; shared install rechecks at `process.rs:4247` |
| SYS_TRY_GRANT | Source GRANT check, `syscall.rs:7014`; same shared install |
| Spawn inheritance, including budgeted spawn | Generic non-file GRANT requirement, `syscall.rs:2191` |

Derive cannot restore a removed right. Removing GRANT therefore closes the
socket-to-compromised-content sequence even when content deliberately waits
for a grant; honest-content handle checks alone would not do that.

Revoke walks descendants under CAP_GRAPH (`process.rs:3824`), removes the
socket handles and releases detached objects outside the graph lock. The
last network handle leaving closes the connection (`process.rs:2224`), rather
than merely leaving an unreachable live TCP table entry. Next handle lookup
fails EBADF. Already transmitted bytes cannot be recalled; this is not a
promise to undo I/O already authorized before revoke.

K1's implementation review must preserve the existing parent-liveness check
in `install_cap` / `install_minted_locked` (`process.rs:3584`, `:3632`): snapshot
the cap id and rights, drop the handle lock for DNS/TCP, then install against
that id under CAP_GRAPH. If revoke wins during dial, reject installation and
clean up the newly created connection. Do not look up the numeric slot again
after dial or hold CAP_GRAPH across networking. §9's concurrent-dial/revoke
case belongs in K1's separate review. `Conn::close` already orders TLS drop,
socket close, then scope revoke (`fetch-broker/src/main.rs:240`), matching the
note's required order.

**Remaining network authority:** the broker still has its scoped NetDial,
its own socket I/O and the ability to relay arbitrary bytes inside the scope.
GRANT-bearing dial holders still create delegable sockets. Root-pattern
holders can still create full-rights listeners and accepted sockets
(`syscall.rs:5957`, `:5998`, `:6025`); K1 covers dialled sockets, not that path.
The fixture holds that broader authority intentionally. K1 does not revoke
other independent network roots, disable ambient syscalls in a feature-off
kernel, or revoke anything automatically on browser death. The narrow N2
broker cannot listen, so these are not alternative socket carriers available
to it. A child can inherit its channels and participate in a proxy protocol,
but cannot inherit its GRANT-less dial cap or K1 sockets; revoking D0 cuts off
the broker's network objects even if an inherited channel keeps IPC alive.

## 3. L1's window — PASS for scenario scope; FAIL for an unconditional all-exits bound

Design §4.1 accurately calls L1 one WM turn **plus scheduling**, and explicitly
says it fails the strict zero-window requirement. It is not a fixed duration
in milliseconds: bounded inline launch waits (§4.2, §6.3) and scheduling can
delay the next poll. Poll every live browser with WNOHANG, not only entries
already on `dying`; the existing `reap_dying` at
`userland/neo-init/src/desktop_session.rs:5923` alone does not discover every
live browser's death.

- A compromised but still-running browser can request arbitrarily many broker
  operations permitted by the protocol, consume its budget, stop receiving,
  or retain/delegate its channels. L1 does not detect compromise or start a
  death timer while it remains alive. With runtime bootstrap and K1 it cannot
  acquire a delegable runtime, dial cap or socket from these paths.
- A crashed/exited browser executes no further user instructions after its
  teardown. Its earlier requests, queued bytes and broker connections can
  continue until WM revoke. An honest broker may notice EOF sooner; that is
  not the security mechanism.
- A compromised broker can ignore EOF and URL/TLS policy, dial repeatedly,
  send or receive arbitrary plaintext or TLS traffic on existing or new
  connections to `phase4.test:4433`, and relay to any surviving content peer
  until revoke. The kernel binds host and port, not URL path, HTTP method,
  traffic rate or HTTPS. NON_PUBLIC is deliberately retained. It cannot
  widen the kernel scope, listen with this non-root scope, or transfer K1
  sockets through any of the three paths. The fixture-only bound assumes the
  scenario-owned DNS injection continues to resolve that name solely to the
  controlled fixture; a hostname scope is not a general IP pin.

That exposure is acceptable for this scenario-only fixture with no product or
real-service authority. WM-observed death must revoke D0 before delayed broker
reap, so even a malicious broker loses existing K1 sockets. WM-initiated end,
session end and launch unwind should revoke immediately in those WM paths,
rather than waiting for the browser to cooperate.

**Residual FAIL: WM death is not a one-turn window under L1.** §4.3's WM-death
row relies specifically on K2, which the PM deferred. Concrete sequence:
grant D0's child to a compromised broker; establish a K1 socket; kill WM/init;
its teardown retires and reparents descendants (`process.rs:3514`, `:3527`),
rather than revoking them. Broker ignores channel closure and keeps using or
creating fixture connections. There is no next WM turn to revoke. K1 does not
change this. The scenario must explicitly treat WM death as an aborted run
and terminate the guest, or supply a separate surviving cleanup owner. It
cannot claim all exits are bounded by one WM turn. This is an exception to
state in the L1 scenario contract, not a reason to force K2 into this slice.

**L1 cannot ship in an image.** K2 must first have its own THINK, implementation,
teardown/graph/SMP review and death/revoke controls, with K1 already reviewed.
Product authority and legacy-syscall closure must also be settled (§8), and
fixture privileges excluded. Adding logs or shortening WM polling cannot
replace kernel lifetime enforcement. The future K2 THINK must address the
spawn-to-tie race too: §4.2 grants broker authority before spawning/tying the
browser. A browser can die between steps 6 and 7 while the broker runs; later
ESRCH plus revoke does not retroactively eliminate that interval, contrary to
§4.1's wording. Gate activation until a successful live tie, or provide an
atomic relationship, before claiming zero-window image behavior.

## 4. The note's three findings — PASS, with main versus future defects distinguished

1. **Runtime GRANT: correctly described (§3.1.2).** Main's
   `userland/neo-init/src/desktop_session.rs:5314` still derives USE|GRANT +
   THREAD_SPAWN and the comment still claims no peer beyond the session.
   The surface handshake already makes that channel count inaccurate. N2's
   non-WM broker peer creates the concrete delegation sequence: compromised
   browser offers BrowserRuntime; compromised broker parks in RECV_GRANT;
   the grant succeeds and gives broker thread authority under its own budget.
   This is not network/governance authority. The excessive right and inaccurate
   comment are on main today; the non-WM exploit topology is introduced by N2,
   not demonstrated in today's shipped browser. Accepted runtime bootstrap
   fixes that topology under the new feature.
2. **Ambient image networking: correctly described and a defect on main today
   for a capability-confined browser claim (§2, §8).** Main's product kernel
   roots (`tools/xtask/src/main.rs:9455`) do not enable net-dial-cap; its legacy
   socket-create/connect/resolve dispatch remains ambient
   (`kernel/src/arch/x86_64/syscall.rs:1352`). A process can invoke those paths
   without NetDial. K1 alone neither enables the feature in the image nor
   closes this bypass. This finding is about the configured image kernel,
   not proof of a particular machine's external connectivity.
3. **Wildcard listening: correctly described (§3.3, §8).** Main's
   `kernel/src/arch/x86_64/syscall.rs:5957` permits listen for root host/port
   plus USE and DIAL, without a separate LISTEN right. This is current API
   behavior, not a new K1 bug. Giving such a wildcard cap to a supposedly
   outbound-only product broker would be a confinement defect; that product
   grant is not implemented by N2 or shown on main. The fixture needs this
   authority, while `phase4.test:4433` does not satisfy the root-pattern check.
   N3 must narrow the port or split LISTEN authority as the note says.

## 5. Relay-757 items 2, 4, 5 and 6

| Earlier item | Result on revision 2 with PM decisions | Evidence |
|---|---|---|
| 2: lifetime, every exit and half-failed launch | **FAIL as an exhaustive L1 contract; substantially repaired.** Ownership, rollback, reaping and each exit now have sections. The WM-death exception and K2-dependent cleanup must be restated for L1 | §§4.1–4.4; item 3 above |
| 4: test guards and off contract | **PASS at design scope.** Explicit integration prerequisite, CI invocation, direct/transitive contamination controls, cross-crate staging, feature implications and behavior-based off comparison | §§6.1–6.4 |
| 5: connectivity fault containment | **PASS at design scope.** Named locks/call boundaries, no new DMA producer, deadlines and bounded nonblocking shim work address the earlier concrete stalls | §§7.1–7.3, §4.4 |
| 6: scenario and C1–C7 | **PASS for oracle/control coverage; FAIL if executed unchanged under L1.** K2-specific expected lines and dependencies must be replaced for this scenario | §§10.1–10.2; details below |

Item 2's remaining unwind correction is concrete, independent of whether K2
is deferred: §4.2 steps 7/8 say kill both processes then revoke, while the
following paragraph claims revoke first on every failure. Under L1 step 7 is
removed, but runtime-grant failure still needs explicit revoke-first cleanup,
and handshake failure must not merely wait for a nonexistent tie. Sequence:
broker receives D0; browser spawn succeeds; runtime grant times out; follow
the written step-8 failure action; a broker scheduled before deferred teardown
can still dial before WM revoke. Specify revoke, close every retained bootstrap
endpoint, kill and track both children, then nonblocking reap. Steps 5/6 should
explicitly close P/D0 after revoke as well; tracking their handles must not
vanish on an early return. C5 correctly exercises the important successful
broker / failed browser spawn case. A logged failed revoke plus eventual kill
is a backstop, not proof of immediate revocation.

Item 4's guard is honestly pinned to the separate `dd7f4958` prerequisite.
Its `tools/xtask/src/product_userland_features_tests.rs:84` recognizes fixture
name components; `fixture-loopback` is also explicit. These are product-build
feature-closure checks, not a universal Cargo prohibition. The synthetic-edge
tests and `cargo test -p xtask product_userland_features` must run on N2's
integrated tree. Removing cap-exit-tie from the scenario feature list is a PM
L1 adaptation, not weakening the fixture guards. Off means inherited state and
behavior, not executable byte identity; S4a/S4b runs and forbidden broker,
fixture and navigation lines give a checkable comparison.

Item 5 now explicitly replaces the blocking shim send with a 5-second
try-send deadline, bounds poll to 32 messages per pump turn, and gives a
35-second fetch deadline around the broker's 30-second request. The stated
implementation audit of maximum in-kernel dial duration remains required
(§7.2); a user-space timeout alone cannot interrupt a syscall. For L1, replace
the table's reliance on an already-fired tie with WM revoke and the fixture
window. This PASS is completeness of the design response, not proof that
unwritten deadline code or a future K1/K2 lock audit already passes.

Item 6 repairs the three-fetch count, supplies a distinct independently
constructed blue 640×400 frame, changes the capture wrapper, and correlates
browser/broker pids with fixture paths. C1 changes CSS while preserving fetch
success; C2 disables forwarding; C3 kills mid-fetch; C4 stalls broker; C5 fails
the second spawn; C6 contaminates product features; C7 checks the off build.
These now cover the earlier missing discriminators.

Concrete L1 failure if left verbatim: build N2 without cap-exit-tie, run its
positive scenario or C3; neither can emit the required `cap tie revoked` line,
so the checker fails even when the WM revokes correctly. Remove step 7, the
K2 feature/dependency and mandatory tie lines from N2; change C3 to require
WM-observed death, D0 revoke, subsequent socket EBADF and broker reap. Add a
WM-revoke-disabled control which leaves the socket usable and fails the same
authority assertion. Permit the stated pre-revoke fixture window; do not
rename this a zero-window test. C4 likewise expects WM revoke/kill rather than
a tie. Keep K2's pre-waitability/zero-window controls in K2's own future slice.

## Disposition

Proceed with A1/runtime bootstrap and the separate reviewed K1 first. The
revision answers the former transfer, guard, containment and oracle omissions.
Before building N2, record the PM's L1 substitution in the launch/unwind,
feature graph, exit table and C3/C4 assertions, and state the WM-death abort
exception. Do not claim the original lifetime invariant is satisfied under
L1, or carry L1 into an image. This RETURN changes documentation only; no
kernel/userland code or scenario was built, and no gate was run.

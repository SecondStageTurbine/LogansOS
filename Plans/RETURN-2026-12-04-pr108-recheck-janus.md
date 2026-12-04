<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 475 — PR #108 A3p re-check

Reviewer: Janus (Codex).
Dispatch: `Plans/DISPATCH-2026-12-04-relay-475-pr108-recheck.md`.
Reviewed head: `e659885c3a0ed70251a5a610a258b12921f9b764`
(`claude/a3p-parked-loop`), read in a detached worktree.
RETURN branch: `codex/pr108-recheck-janus`, reset to `origin/main`
`b2cd19629` as dispatched. All source coordinates below are at the reviewed
head unless explicitly marked otherwise. No implementation changes.

**Verdict: PASS the implementation re-check and Guard 2. FAIL the literal
requirement that all three weakening flags be justified in the PR body:**
the two bound increases are explained; the item-level lint allowance is
not. This is a documentation completion issue, not test weakening or an
observed production defect. Two other inaccurate protocol/comment claims
are identified below without treating them as implementation failures.

## 1. Relay 412 Guard 2 — PASS

`tools/xtask/src/main.rs:32505` now removes the gen-2 kernel fire and
replaces the two-line block with `DESKTOP park woke ms=490 ready=\n`
(`:32506`–`:32512`). It expressly asserts the retained wake (`:32514`),
absence of `c1g2f` (`:32515`), absence of the associated request-fire
combination (`:32516`), and oracle refusal (`:32517`). This is the exact
correction requested in the relay-412 RETURN.

The accepted fixture retains Arthur's `parked=1 why=1` fire
(`:32477`) and gen 2's timer-first fire and surface-ready wake
(`:32491`–`:32492`); acceptance is asserted at `:32498`. Guard 1 remains
at `:10471`–`:10479`, with its negative mutation at `:32549`–`:32552`.
The gen-2 fire still must occur between its first key and idle and under a
registration naming its surface handle and cap (`:10455`–`:10469`);
the next WM wake must precede idle and name `c1g2f` (`:10481`–`:10486`).
All three pinned CP-61 unit tests pass independently.

## 2. Closed session — PASS implementation; correct the protocol shorthand

**PASS — one end and no subsequent service of that client.**
`userland/neo-init/src/desktop_session.rs:4458` skips the session receive
if a surface/reply failure already selected an end reason. `:4462` maps
session `EPIPE` to `gone`; `:4466`–`:4468` is the sole subsequent end call
for this iteration, at its tail. `end` takes the client out of `others`
before closing anything (`:4835`), clears its pending reply (`:4838`),
closes its session (`:4839`), and moves the remaining resources to
`dying` (`:4840`). Reaping afterwards is the intended cleanup, not another
request or reply to the removed client. Later switching reads the current
live table (`:4671`–`:4675`, `:4717`). The next park rebuilds its items after
`turns` (`:2129`, `:2193`, `:2221`); `clients` excludes removed entries
(`:3778`–`:3782`). Closure between the receive and park is level-ready,
so it is handled on the following turn, not lost.

**PASS — dropping a message at the new drain cannot steal an outstanding
legitimate exchange.** The seat's assertion that clients send only `R`
and `A` on their sessions is factually incomplete. The complete incoming
inventory for the non-Arthur client table at this head is:

- `CREATE_SURFACE`: consumed by the synchronous startup handshake at
  `desktop_session.rs:1665` before table insertion (`:4275`, `:4292`).
- `R`, then `A`, in the surface-channel grant: consumed by `Link::grant_over`
  (`:1565`–`:1568`), called during that handshake (`:1718`).
- `B`, the startup scanout-check completion: consumed at `:1722`.
- The client's ACTIVATE-only focus-cap grant: received at `:1815`–`:1820`
  before the handshake returns its `Client` (`:1829`). This is a capability
  transfer, not a byte message; `recv_ready` deliberately excludes a blocked
  grantor (`kernel/src/ipc/mod.rs:623`–`:632`).
- `D`, in reply to the WM's route-handoff `K`: synchronously consumed by
  `switch` (`desktop_session.rs:4725`–`:4726`) or `resume_front` (`:4796`).
  Resume runs before the new drain (`:4345`–`:4347`); queued switching runs
  after it (`:4488`–`:4492`). Failed exchanges end the client (`:4740`,
  `:4801`), so a late reply cannot reach a future drain on a live entry.
- For the editor, another `R`/`A` pair for the initial file lend:
  `userland/neo-worker/src/editor_app.rs:259`, `:638`–`:643`.
  The WM receives it inside `lend_editor_file`
  (`desktop_session.rs:4098`–`:4103`, `:4118`), synchronously during `open`
  before its initial `switch` (`:4287`, `:4297`). A failed lend proceeds
  through that bounded `K`/`D` switch; an outstanding stale `R` or `A`
  prevents a successful handoff and the client is ended. Motion notes
  (`:3930`–`:3946`) have no acknowledgement.

The probe confirms `B`, focus grant, and `D` at
`userland/neo-worker/src/probe_app.rs:111`, `:186`, `:225`; terminal has
`B`/`D` at `terminal_app.rs:161`/`:310`; editor at
`editor_app.rs:129`/`:251`. Browser has the same grant, create, `B`, and
`D` protocol at `userland/layout-smoke/src/browser.rs:146`, `:191`, `:194`,
`:318`. None sends an unsolicited session request in its ordinary loop.
Thus legitimate messages can occur inside synchronous helpers called by
`turns`, but none is pending for the new drain at `:4460`.

**PASS — no dependency on the old spin-until-exit behavior found.**
The receiver at `:4460` only drains an out-of-protocol send. It neither
changes the surface request protocol nor removes the tick retry of owed
replies/reaping (`:3499`–`:3502`, `:2228`–`:2231`). The handshakes above
remain synchronous; none relies on the WM leaving a sender blocked until
exit. No test or oracle references `session-dropped` or requires the old
session-spin behavior.

Documentation correction: the new long-message exception at
`desktop_session.rs:3372`–`:3374` is inaccurate. A concrete 17-byte
unprompted `sys_send` meets the 16-byte drain at `:4459`;
`kernel/src/ipc/mod.rs:307` copies `min(len, max_len)` and completes the
sender at `:312`. It consumes that sender, rather than retaining readiness
because the message is too long. This does not defeat the fix; the comment
should describe truncation and consumption.

**PASS — the other listed handles do not retain a closed-channel spin.**
A live client's surface failure sets `ended` (`desktop_session.rs:4426`),
and a failed owed reply does likewise (`:4372`–`:4376`); an owed surface is
excluded from the wait (`:3382`). Arthur's surface failure leaves the serve
loop (`:2163`–`:2166`), and while he is owed a reply it is excluded
(`:2199`–`:2202`) and retried with a deadline (`:3519`–`:3526`). Arthur's
session is not an item (`:2203`–`:2221`). Home focus and pointer route are
WM-owned input leaves, not client session endpoints (`:2210`, `:455`);
input readiness is receivability plus queued input, not peer closure
(`kernel/src/atrium/focus.rs:319`–`:328`). The SAK item has no handle
(`desktop_session.rs:458`–`:460`), and tests a latch
(`kernel/src/arch/x86_64/syscall.rs:7140`–`:7142`). No pipes or other channel
kinds appear in this loop's set. This conclusion concerns the dispatched
client-death path; it does not claim recovery from arbitrary corruption of
the WM's own handle table.

## 3. Sixteen-item wait — PASS

`kernel/src/sched/wait_any.rs:53` and
`userland/libneo/src/wait_abi.rs:8` both set 16. The libneo wrapper passes
the full slice length (`userland/libneo/src/lib.rs:3263`), without clipping.
`kernel/src/arch/x86_64/syscall.rs:7171`–`:7172` returns `EINVAL` for 17
before buffer validation or copy (`:7180`, `:7184`); decoded items are
passed as `items[..n]` (`:7193`). Item 17 is refused, not silently omitted.
Leg 7 checks only bit 15 and one IPC wake (`kernel/src/test_harness.rs:29495`);
leg 8 contrasts the same kernel-half pointer at 17 (`EINVAL`) and 16
(`EFAULT`) (`:29505`–`:29511`). These kernel legs were source-reviewed,
not executed here.

The WM helper's early return at `desktop_session.rs:3384` and
`Scene::park`'s `take(WAIT_ITEMS_MAX - 2)` at `:449` are internal capacity
limits, not the syscall ABI. At the current six-client bound there are at
most ten non-Arthur items plus Arthur and Home, leaving room for route and
SAK (14 total), so neither truncates this loop's actual set.

## 4. Nothing weakened — PASS code; FAIL literal PR-body completion

The guard against `origin/main...e659885c`, using the fetched PR #108 body,
reports exactly three flags and exits successfully:

1. `limit-raised`, `kernel/src/sched/wait_any.rs:53`: `ITEMS_MAX` 8 → 16.
   Justified: the requested ABI capacity change; fixed arrays remain
   bounded and legs 7/8 explicitly enforce acceptance at 16 and refusal at
   17. The PR body's `Weakened:` section names and explains this file.
2. `limit-raised`, `userland/libneo/src/wait_abi.rs:8`:
   `WAIT_ITEMS_MAX` 8 → 16. Justified: userspace must agree with that ABI;
   the syscall independently enforces its bound. The same body section
   names and explains this file.
3. `lint-allow`, `userland/neo-init/src/desktop_session.rs:3406`:
   `#[allow(clippy::declare_interior_mutable_const)]`. Justified in code:
   the adjacent `const NONE: AtomicU64` initializes each element of the
   test-only witness's `LAST` array (`:3403`, `:3407`–`:3408`); the array
   holds distinct atomics, and accesses use atomic swaps (`:3419`). The allow
   is item-local, suppresses no runtime/test assertion, and changes no
   timeout or retry. **The fetched PR body does not name this allowance or
   explain it.** The guard treats item-level lint allows as notices and
   therefore does not require its explanation, but the dispatch asks for
   all three.

Concrete input for this documentation failure: run
`scripts/check-test-weakening.py origin/main e659885c --body <PR-108-body>`
with the current body from
<https://github.com/SecondStageTurbine/LogansOS/pull/108>. It emits the three
notices, while `Weakened:` lists only the first two files. Add the third
file and the item-local witness-initializer justification above to finish
that literal requirement. No test weakening was found.

## Validation and limits

Extracted the exact pinned `require_cp61_parked_death`, `CP61_LOG`, and its
three unit tests into a temporary Rust harness, preserving `super::` via
a test module. Added one independent test covering: removal of Arthur's
parked fire, a retained gen-2 fire without its WM ready bit, and removal of
only the gen-2 fire with its empty-ready tick wake and cap-44 registration
preserved. `rustc --edition 2024 --test`: **4 passed, 0 failed** (including
the upstream wrong-order mutation matrix). The weakening guard returned
**3 flagged, all named**, exit 0; the notice exemption explains the body
omission above. Inspected the pinned fix, client lifecycle, protocol,
readiness and bound code. RAG health was unavailable (connection refused),
so discovery used source searches and direct reads. No workspace build or
QEMU/full-tier rerun; run 47405926872 is dispatch-supplied evidence, not an
independently reproduced result.

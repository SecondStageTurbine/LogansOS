<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 649: EHCI E2/E3 restack re-reviews (Jarvis)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`, supplemented by
relay 649 in `Plans/RELAY-QUEUE.md`. RETURN branch: `codex/ehci-e2-e3-jarvis`, based on
`origin/main` at `0801c7cbf`. Documentation only; no implementation changes.

| Part | Reviewed range | Verdict |
|---|---|---|
| A, #169, E2 high-speed hubs | `91774ef66420e1cee3477ef4e19654f1824eac02..36064ab83f3cbd2151ea49f509db0e255841deb3` (1 commit) | **FAIL**: failed reset request can leave an unaddressed child enabled while the next port is enumerated |
| B, #170, E3 split transactions | `36064ab83f3cbd2151ea49f509db0e255841deb3..8156cea9ca3a3525e22100c51e63595d7b78932c` (3 commits) | **FAIL**: split timeout/error recovery does not clear the TT buffer; the actual caps arguments are not covered by the KATs |

Line references in Part A are at `36064ab83`; those in Part B are at `8156cea9c`.
The E1 API adaptations themselves pass inspection. The functional findings below
already exist at the prior heads; they are not regressions introduced by resolving
the restack conflicts. Part B also inherits Part A's hub failure.

**Part A — E2 (#169)**

1. **PASS — E1 queue ownership and fenced allocation are inherited by every hub
   and high-speed child.** `enumerate_device` constructs the same `Device` for a
   hub as for a root-port device (`kernel/src/drivers/usb/ehci.rs:1132-1155`).
   `Device::new` uses `Queue::new(ctrl, Schedule::Async, chars, caps)`, allocates
   its control data with `arena_page`, calls `link(&ep0)`, and retains its data
   page through `keep` (`ehci.rs:805-815`). `Queue::new` obtains the controller's
   addressing/register context and allocates its QH/qTD page through `arena_page`
   (`ehci.rs:608-629`); that helper allocates in the arena and fences the span
   (`ehci.rs:183-189`). `link` retains the page in the owning controller before
   publishing its address (`ehci.rs:757-772`). Endpoint queues carry their owning
   controller and Async/Periodic schedule (`ehci.rs:991-997`). Early hub errors,
   unsupported children and dropped claims therefore cannot release a reachable
   QH/qTD or the hub's control data page. Successful hubs additionally remain in
   `HUBS` (`ehci.rs:1216,1418`). The QH and its qTD ring share a fenced page with
   the reworked layout; E2 does not introduce another allocator or publish path.

2. **PASS — restack preserves the E2 behavior.** Compared `e586cbf9^..e586cbf9`
   with `91774ef66..36064ab83` using `git range-diff`. The entire hub section
   starting at `static HUBS` is byte-identical between `e586cbf9` and `36064ab83`.
   `hub_logic.rs`, `hub_tests.rs`, and `xhci.rs` are also byte-identical. The KAT
   module-list resolution retains both E1's `dma_isolation_logic` mount/re-export
   and E2's hub module/tests (`tools/ehci-logic-tests/src/lib.rs:19-29`). The shared
   xHCI request/status refactor is unchanged, including its deliberate rejection
   of a descriptor with the wrong type (`kernel/src/drivers/usb/xhci.rs:1617-1629`).

3. **PASS on finite waits; FAIL on failed-reset port isolation.** Power requests
   cover ports `1..=desc.ports`, followed by power-good (`ehci.rs:1295-1310`).
   The descriptor caps the port count at 15 and computes `2 * bPwrOn2PwrGood +
   100 ms`, hence 100–610 ms (`kernel/src/drivers/usb/hub_logic.rs:143-154`).
   Reset polling uses a TSC deadline of 500 ms, 10 ms poll delays, the connected/
   enabled/out-of-reset decision, then 10 ms recovery (`ehci.rs:1358-1389`;
   `hub_logic.rs:60-64,225-233`). This is finite, but 500 ms is the polling
   deadline, not a strict end-to-end bound: a synchronous GET_STATUS can itself
   consume the 1 s control timeout before the deadline is checked, and the
   subsequent change acknowledgement/disable are separate bounded transfers.

   **Finding A1:** `SET_FEATURE(PORT_RESET)` returning an error takes the
   `continue` at `ehci.rs:1344-1356`, without disabling the port or abandoning
   further default-address enumeration. A failed control transfer does not prove
   the hub failed to execute the request. The existing disable helper also drops
   its request result (`ehci.rs:1246-1251`), so the other cleanup paths do not
   establish that an attempted disable succeeded.

   **Concrete input:** a two-port high-speed hub at address 1 with two connected
   high-speed children. On port 1, the hub accepts PORT_RESET, finishes the reset
   and enables the child at address 0, but the hub control request's status stage
   never completes. E1's control timeout resets the hub's EP0 queue and returns
   an error. Port 2's status/reset requests succeed. E2 immediately reaches
   `enumerate_device(..., Some((1, 2)))` (`ehci.rs:1402-1405`) while port 1 still
   answers at address 0. The next descriptor/SET_ADDRESS can reach two children.

   Reproduced with the **unmodified extracted hub functions** from each reviewed
   head, the corresponding real `hub_logic`, a scripted Device/control transport,
   and a synthetic TSC. Both executions logged:

   ```text
   request bm=23 req=3 value=4 port=1
   request bm=23 req=3 value=4 port=2
   enumerate parent=Some((1, 2)) prior_port_at_default=true
   ```

   There was no `CLEAR_FEATURE(PORT_ENABLE)` for port 1 between those requests.
   This is a host control-flow reproduction, not a silicon run. Resolve every
   failed reset through confirmed port isolation before resetting/addressing a
   sibling; if isolation cannot be established, stop enumerating that hub.

4. **PASS — E1 host-side timeout recovery is retained, with its existing limit.**
   Every hub request goes through `Device::control_read`/`control_no_data`
   (`ehci.rs:1219-1235`). Control waits remain bounded and invoke `ep0.reset()` on
   incomplete/halted transfers (`ehci.rs:878-903`). Reset confirms the queue's
   schedule paused before rewriting descriptors and kills the controller on an
   unconfirmed pause/resume (`ehci.rs:714-742`). Pages remain retained even if a
   halt is unconfirmed. As already disclosed by relay 581, repeated transfer
   timeouts alone do **not** kill the controller at this base; the separate
   `91774ef66..8e51121fb` timeout-strike follow-up is absent from both reviewed
   parts. A1 concerns what the hub caller does after that bounded error return.

5. **PASS — 31 KATs; caller failure coverage incomplete.** Ran the pinned E2 KAT
   crate's test root with `rustc --edition=2024 --test`: **31 passed, 0 failed**.
   Its six hub tests pin request fields, descriptor/power-good values, port
   status/reset decisions and E2's slower-child refusal
   (`tools/ehci-logic-tests/src/hub_tests.rs:8-183`). E1's layout/fence and schedule
   pause/failure KATs remain present. They mount pure logic, not `drive_hub`, and
   therefore do not catch A1 or failed-disable handling. Add a transport-level
   test of the actual hub enumeration flow using the accepted-reset/lost-status
   input above, including refusal to continue if disabling the port fails.

**Part B — E3 (#170)**

1. **PASS — both conflict resolutions use E1's ownership API and preserve caps.**
   EP0 is `Queue::new(ctrl, Schedule::Async, ep0_chars(0, target),
   target.endpoint_caps(false))`, then `link(&ep0)` and `keep(ctrl, &data)`
   (`kernel/src/drivers/usb/ehci.rs:822-840`). Configured endpoints derive a
   `Target` from `self.link()`, calculate `target.endpoint_caps(ep.is_interrupt())`,
   choose Periodic for interrupt and Async for bulk, and use
   `Queue::new(self.ctrl, schedule, chars, caps)` followed by `link(&queue)`
   (`ehci.rs:1007-1036`). `Queue` owns controller/register/schedule context
   (`ehci.rs:597-633`); `link` retains its page before publication
   (`ehci.rs:772-786`). QH/qTD/control data allocation and submission continue
   through the fenced E1 paths (`ehci.rs:188-192,623,830,852-855,874-884,1073-1085`).
   No hub or split QH/qTD bypasses those paths.

2. **PASS — E3 semantics survive the restack.** Compared
   `7bd35512^..20da8276` with `36064ab83..8156cea9c` using `git range-diff`.
   The image/runbook commit maps unchanged; the split and seam commits have the
   expected E1 queue-constructor/link context adaptations. The entire hub section
   from `static HUBS` is byte-identical between `20da8276` and `8156cea9c`.
   The high-speed interrupt mask remains `HS_INTERRUPT_SMASK` through
   `Target::endpoint_caps(true)`; no split caps were replaced by E1's high-speed
   literals. `Claimed::link` returns the EHCI device's actual address/speed/TT
   (`kernel/src/drivers/usb/host.rs:328-333`).

3. **PASS — individual QH encodings and topology selection.** A slower child is
   assigned its immediate high-speed hub address and downstream port
   (`ehci.rs:1463-1475`); a split full-speed hub is explicitly refused
   (`ehci.rs:1202-1216`). Split EP0 starts at 8 bytes, then resizes after the
   first descriptor read (`ehci.rs:1178-1185`). `qh_chars` supplies EPS, the
   non-high-speed EP0 control bit and the selected reload; split reload is zero
   (`kernel/src/drivers/usb/ehci_logic.rs:298-307,376-385`). Interrupt split caps
   use S-mask `0x01` and C-mask `0x1c` (start in microframe 0, complete in 2–4);
   async split caps keep both masks zero while retaining hub/port
   (`ehci_logic.rs:326-329,388-403`). The hand-laid low-speed mouse oracle is
   `0x4201_1c01` for interrupt caps and `0x4201_0000` for async caps
   (`tools/ehci-logic-tests/src/lib.rs:227-262`). This verifies individual words,
   not aggregate TT bandwidth admission: every periodic QH still uses the common
   per-frame chain, with no per-TT bandwidth allocator or endpoint interval
   placement added here (`ehci.rs:776-786,1029-1036`).

4. **FAIL — E1's queue-only recovery is insufficient for an interrupted async
   split transaction (B1).** The timeout/error path calls `ep0.reset()` and returns
   (`ehci.rs:915-921`); pipe recovery also calls only `queue.reset()`
   (`ehci.rs:1099-1102`). That reset pauses the schedule, clears host descriptor
   state and resumes it (`ehci.rs:719-747`). It never requests CLEAR_TT_BUFFER on
   the high-speed parent hub, waits for TT cleanup, or refuses reuse of an
   uncleared translator. `Target` carries routing fields, but there is no TT
   recovery connection back to the retained hub. The hub request layer has no
   CLEAR_TT_BUFFER request either (`kernel/src/drivers/usb/hub_logic.rs:19-23,76-118`).

   **Concrete input:** a full-speed device behind hub 1, port 4 starts a control
   transfer. The start-split is accepted, but complete-split processing suffers a
   transaction error or never finishes before `CONTROL_TIMEOUT_MS`. Leave the
   translator's control/bulk buffer busy/indeterminate. The schedule pause can
   succeed, so the host QH is reset and resumed while that hub-side buffer is
   untouched. A subsequent transfer through the same translator is allowed and
   can remain blocked by the abandoned split. Disabling the child on an
   enumeration error (`ehci.rs:1474-1485`) does not itself perform TT-buffer
   cleanup; after enumeration, ordinary control/bulk recovery does not even take
   that port-disable path.

   A1 is also still present at this head: the failed-reset `continue` is at
   `ehci.rs:1417-1429`, and the unchecked disable is at `ehci.rs:1319-1324`.

   This is the new obligation imposed by E3 on the otherwise correctly restacked
   E1 timeout path. As a primary-source cross-check, Linux's
   [EHCI TT recovery](https://github.com/torvalds/linux/blob/master/drivers/usb/host/ehci-q.c#L140-L168)
   clears the translator after interrupted/error async splits and its
   [completion handling](https://github.com/torvalds/linux/blob/master/drivers/usb/host/ehci-q.c#L409-L452)
   connects that cleanup to cancellation and transfer errors. Its
   [completion callback](https://github.com/torvalds/linux/blob/master/drivers/usb/host/ehci-q.c#L126-L137)
   gates relinking on cleanup completion. These sources support the hub-side
   recovery requirement; the failure conclusion is from this branch's missing
   recovery path, not a hardware run. Add the hub request/routing and block reuse
   until cleanup succeeds, or explicitly refuse the affected translator/device.

5. **PASS — 34 KATs; FAIL — actual changed split caps calls are not pinned (B2).**
   Ran the pinned E3 test root: **34 passed, 0 failed**. The added tests cover
   `Target`/caps/reload, seam conversion and EP0 sizing
   (`tools/ehci-logic-tests/src/lib.rs:227-295`); hub decisions now select
   `ThroughTt` (`tools/ehci-logic-tests/src/hub_tests.rs:169-178`). E1's isolation,
   fence, layout and pause KATs are retained.

   **Concrete negative control:** in a temporary E3 source snapshot, changed EP0's
   production `Queue::new` caps argument at `ehci.rs:828` to `0`, and the
   configured endpoint constructor's caps argument at `ehci.rs:1035` to `0`.
   All **34 tests still passed**. Restored the snapshot afterward. The test root
   mounts `ehci_logic`, `dma_isolation_logic` and `hub_logic`, never `ehci.rs`
   (`tools/ehci-logic-tests/src/lib.rs:16-29`). Thus the pure oracles do not prove
   that either changed constructor actually receives their result. The real
   calls are correct by inspection, but the requested coverage of those calls
   is missing. Add a testable production queue-construction seam that checks the
   resulting QH caps, owning controller and selected schedule for HS, FS and LS,
   plus an interrupted-split recovery test that catches B1.

**Scenarios and validation limits, both parts**

- Inspected the scenario wiring at the reviewed heads. `usb_ehci_hs` attaches a
  storage device directly to `ehci0.0`; `usb_ehci_hid` attaches high-speed-capable
  QEMU mouse/keyboard devices directly to the root bus
  (`tools/xtask/src/main.rs:18316-18338`, E3 line numbers). These exercise the HS
  constructor/link paths. The storage scenario's reachable-QH audit checks at
  least three kept queues and zero unkept queues
  (`kernel/src/test_harness.rs:18582-18599`). They do not execute `drive_hub` or a
  split `Target`. The xHCI hub scenarios exercise the shared class layer, not EHCI
  ownership or TT recovery. Consequently the caps-zero negative control above
  has no split scenario counterpart.
- The QEMU hub/TT limit and 80E3 acceptance boundary are already disclosed in
  `docs/THINK-2026-12-04-ehci-80e3.md:23-35,73-74`. Missing silicon evidence alone
  is not counted as a new code failure. The runbook/image additions preserve the
  explicit `--usb-ehci` opt-in (`tools/xtask/src/main.rs:8954-8956,9340-9373`;
  `docs/runbook-baremetal-lenovo-80e3.md:71-85`). Neither local QEMU nor the 80E3 was
  run in this review; `qemu-system-x86_64` is unavailable here. The PR descriptions
  report six passing local scenarios on the restacked stack; that is author
  evidence, not a run I reproduced.
- Checked exact-head CI through the public GitHub API. At the observation,
  [E2 run 47618902360](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47618902360)
  and [E3 run 47618892681](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47618892681)
  had passed host tests/format/lint, build checks, product boot, RNG boot and
  decoder fuzz; all eight QEMU shards were still in progress. Neither complete
  run is claimed green. Both exact-head test-weakening guards had succeeded.
- Local tests used the pinned blobs extracted under `/tmp/jarvis-relay649`, with
  the installed repository toolchain `nightly-2026-04-16`. Commands were
  `rustc --edition=2024 --test <snapshot>/tools/ehci-logic-tests/src/lib.rs -o
  <binary>` followed by each binary: E2 **31/31**, E3 **34/34**, and E3 caps-zero
  negative control **34/34**. The extracted hub-flow reproducer ran at both
  heads and reproduced A1 at both. No existing assertion, timeout or budget was
  weakened by the review.
- RAG health check failed with connection refused at `127.0.0.1:8404` (curl exit
  7). Used direct pinned-file reads and Git comparisons. No close-gate run and no
  disk reclaim, as dispatched.

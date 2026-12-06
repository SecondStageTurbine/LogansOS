<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 656: EHCI E2/E3 findings re-check (Jarvis)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`, supplemented
by relay 656 in `Plans/RELAY-QUEUE.md`. RETURN branch:
`codex/ehci-e2-e3-recheck-jarvis`. Narrow re-check of relay 649 after the restack
onto E1 `101f95ca`; documentation only.

| Finding | Reviewed range | Verdict |
|---|---|---|
| A1, #169: failed-reset port isolation | `30ba65e0..2bb93106` | **CLOSED** |
| B2, #170: production QH caps coverage | `e8784e40..b421a0c9` | **CLOSED**, with split hardware coverage still KAT-only |
| B1, #170: interrupted async split recovery | `b421a0c9..8e10f5c4` | **OPEN**: final-status errors bypass cleanup; control cleanup can select the wrong direction |

References below are at the corresponding range's ending commit unless stated
otherwise. These verdicts do not reopen the broader E1 review or claim silicon
acceptance.

**A1 — CLOSED.** At `2bb93106`, `hub_logic::isolate_port` requires an accepted
CLEAR_FEATURE(PORT_ENABLE), then a fresh successful GET_STATUS with enable clear
(`kernel/src/drivers/usb/hub_logic.rs:285`). A failed reset uses that helper
(`hub_logic.rs:378`); reset exhaustion, unsupported slower children and failed
enumeration also use it (`hub_logic.rs:397`, `hub_logic.rs:405`,
`hub_logic.rs:412`). An unconfirmed isolation makes `may_continue` false and
`walk_ports` returns before the next port (`hub_logic.rs:324`, `hub_logic.rs:351`).
The actual EHCI driver invokes that walk through its control-pipe transport
(`kernel/src/drivers/usb/ehci.rs:1241`, `ehci.rs:1378`). At `8e10f5c4`, the same
isolation rule remains at `hub_logic.rs:287`, `hub_logic.rs:372`,
`hub_logic.rs:346`; the driver still calls the walk (`ehci.rs:1544`).

The six scripted transport tests exercise the lost-reset-status input, rejected
or ignored disable, enumeration failure, unsupported children/dead reset, and
rejected reset with no effect (`tools/ehci-logic-tests/src/hub_tests.rs:336`).
Their enumeration callback checks that no sibling is enabled and unaddressed
(`hub_tests.rs:305`). Locally reproduced the negative control at `2bb93106`:
replace only the failed-reset outcome's `isolated: isolate_port(t, p)` with
`isolated: true`, leaving all other paths intact. **Three tests fail**, each
observing port 1 still at address 0 while port 2 is addressed. Restored the
temporary source afterward.

**B2 — CLOSED.** At `b421a0c9`, `QueueParams` has private fields and the single
`queue_params` function computes characteristics, capabilities and schedule
(`kernel/src/drivers/usb/ehci_logic.rs:345`, `ehci_logic.rs:367`).
`Queue::new` accepts that type, obtains its words, and writes the actual QH caps
(`kernel/src/drivers/usb/ehci.rs:657`, `ehci.rs:683`). Both EP0 and configured
endpoints call the seam (`ehci.rs:852`, `ehci.rs:1057`). The hand-laid HS/FS/LS
word and max-packet KATs are at
`tools/ehci-logic-tests/src/lib.rs:769`. Replacing the seam's caps expression
with zero locally fails the three speed/target word tests, then was restored.

The scenario check reads reachable QH words from the retained DMA pages, walking
both schedules (`ehci.rs:334`). It checks HS EPS and caps `0x4000_0000` for async,
`0x4000_0001` for periodic, and refuses bad words or insufficient queue counts
(`kernel/src/test_harness.rs:18893`). `usb_ehci_hs` requests at least three async
QHs (`test_harness.rs:18640`); `usb_ehci_hid` requests at least two async and two
periodic (`test_harness.rs:18967`). Thus a zero written inside the constructor is
now observable by the scenarios, while the private seam closes the old arbitrary
caps argument. Split QH words remain covered by host KATs; these scenarios do
not prove a real TT transaction. The author's reported constructor-zero QEMU
failure was inspected as reported evidence, not reproduced here.

**B1 — OPEN. Encoding PASS; recovery incomplete.** At `8e10f5c4`, async split
control timeout/early halt and bulk requeue now call `recover_tt`
(`kernel/src/drivers/usb/ehci.rs:948`, `ehci.rs:1138`). It routes a class request
to the registered parent hub and blocks that controller/hub on request failure
(`ehci.rs:1387`, `ehci.rs:1409`). The parent is registered before child
enumeration (`ehci.rs:1543`), and control/pipe submission checks the blocked set
(`ehci.rs:888`, `ehci.rs:1117`). The bounded blocked table fails closed on
saturation (`kernel/src/drivers/usb/ehci_logic.rs:427`, `ehci_logic.rs:437`).
These additions address the previously missing plumbing, but leave two concrete
holes:

1. **A transaction error on the last status qTD never calls recovery.**
   `Device::control` records completion errors in `result` and pops retired qTDs
   (`ehci.rs:940`). `Queue::pop` advances the tail for a retired halted/error qTD
   (`ehci.rs:742`; completion decoding at `ehci_logic.rs:249`). If that is the
   status qTD, all queued qTDs have been popped: `finished` is true and
   `in_flight()` is zero. The sole recovery condition at `ehci.rs:948` is false;
   `ehci.rs:957` returns the error without CLEAR_TT_BUFFER or blocking the TT.

   Concrete input: full-speed device 7 behind single-TT hub 1, EP0
   SET_CONFIGURATION(1). SETUP completes; the IN status start-split reaches the
   TT, but complete-split processing ends with a transaction error. Model the
   retired status token as `QTD_HALTED | QTD_XACTERR` with ACTIVE clear and the
   TT's IN buffer still busy. The method returns `control transfer failed`,
   makes zero reset/clear calls and leaves the translator unblocked. A following
   control request passes the blocked check with the stale TT buffer untouched.

2. **Control cleanup uses the setup direction, which need not be the interrupted
   transaction's direction.** `dir_in` comes from bmRequestType (`ehci.rs:891`),
   but status goes in the opposite direction, or IN for no-data requests
   (`ehci.rs:920`). Recovery nevertheless uses `dir_in` unchanged
   (`ehci.rs:950`, `ehci.rs:1401`) and sends only one clear (`ehci.rs:1402`).

   Concrete input: the same no-data SET_CONFIGURATION to device 7, with its IN
   status transaction timing out after a start-split. Recovery sends wValue
   `0x0070` (control EP0, device 7, OUT), rather than clearing IN `0x8070`.
   A hub can successfully accept this OUT-buffer no-op while its IN buffer stays
   busy; the code logs `cleared` and leaves the translator unblocked. The
   corresponding problem also occurs when the SETUP or opposite-direction status
   transaction of a data-bearing control transfer is interrupted. Clear both
   control directions and require both successes, or identify and clear every
   possibly interrupted transaction; refuse TT reuse if cleanup is unconfirmed.

Direct specification check: [USB 2.0, section 11.24.2.3 and Table 11-18, printed
pages 423–424](https://eater.net/downloads/usb_20.pdf#page=451) assigns endpoint
number to bits 3:0, address to 10:4, type to 12:11, reserves 14:13, and places
direction in bit 15. Thus `hub_logic::tt_buffer_value` is correct with
`type << 11` (`kernel/src/drivers/usb/hub_logic.rs:424`): bulk IN EP1 of device 7
is `0x9071`; `type << 12` would instead produce `0xa071`, putting a bit in the
reserved field. Request 8, bmRequestType `0x23`, zero length and single-TT index
1 also agree (`hub_logic.rs:435`). The specification permits a clear of an
unbuffered transaction to succeed as a no-op, which is why clearing OUT alone
does not establish cleanup of IN. As a secondary implementation cross-check,
[Linux hub.c](https://github.com/torvalds/linux/blob/master/drivers/usb/core/hub.c#L763-L779)
clears both directions for control; its encoding also shifts the type by 11
(`usb_hub_clear_tt_buffer`, same file).

**Validation and limits.** Extracted pinned blobs under `/tmp/jarvis-relay656`.
Using the installed `nightly-2026-04-16` toolchain, compiled each head's
`tools/ehci-logic-tests/src/lib.rs` directly with `rustc --edition=2024 --test`
and ran the binaries: **37/37 at `2bb93106`, 44/44 at `b421a0c9`, 49/49 at
`8e10f5c4`**. Negative controls: A1 **34 passed / 3 failed**; B2 **41 passed /
3 failed**. Both mutations were confined to temporary snapshots and restored.

For B1, a host control-flow reproducer extracts `Device::control`, `Queue::pop`
and `recover_tt` verbatim from `8e10f5c4`, mounts its real `ehci_logic` and
`hub_logic`, and substitutes recording hub transport, memory-backed DMA, and
queue submission/reset/wait primitives. It scripts successful SETUP plus either
halted/XACTERR status or active timed-out status. It records:

```text
timeout=false result=Err("control transfer failed") in_flight=0 resets=0 clear_values=[] blocked=false
timeout=true result=Err("control transfer timed out") in_flight=0 resets=1 clear_values=[0070] blocked=false
```

This reproduces the production branch/request choices, not a physical TT's
electrical behavior. The existing five new B1 KATs cover request bytes,
transport success/failure, TT identity and the blocked set
(`tools/ehci-logic-tests/src/hub_tests.rs:485`, `src/lib.rs:903`,
`src/lib.rs:922`, `src/lib.rs:939`); they do not execute `Device::control` or
`recover_tt`, so all 49 still pass with these holes present. Add recovery-path
tests for a final-status error and for SETUP/data/status direction differences,
including failure of either required control-direction clear.

`qemu-system-x86_64` is unavailable here; no QEMU or 80E3 run is claimed. RAG
health at `127.0.0.1:8404` returned connection refused (curl exit 7); used pinned
file reads and Git diffs. No close-gate run and no disk reclaim, as dispatched.

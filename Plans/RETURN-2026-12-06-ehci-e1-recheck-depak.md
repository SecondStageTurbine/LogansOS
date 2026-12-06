<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 581 — EHCI E1 containment re-check (Depak)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`, Section 581.
Reviewed range: `8af0c5651ea389abe5604073a1ab4f08adef7667..91774ef66420e1cee3477ef4e19654f1824eac02`
(10 commits). Pinned head: `91774ef66420e1cee3477ef4e19654f1824eac02`.
Earlier containment review: `Plans/RETURN-2026-12-05-pr168-ehci-e1-containment-depak.md` (relay 508).
All line references are at the pinned head. RAG (`127.0.0.1:8404/health`) refused the connection (curl exit 7);
direct reads of the pinned blobs. No implementation edits.

**Verdict by item: 1 PASS; 2 PASS on the controller-failure paths, with one named limit; 3 PASS; 4 PASS on the
ordering and on `no-iommu` / `iommu-not-driven` / `tables-unreadable` / `unknown`, with the `remapping` c2-proof
admission OPEN (safely refused today). No containment FAIL.**

## 1. qTD page pointers cannot reach past the fenced span — PASS

The bound is enforced at the submission point. `transfer_buffers` refuses a transfer longer than the
`FencedDmaAddr`'s own length (`kernel/src/drivers/usb/ehci_logic.rs:432-437`), and `qtd_buffers` emits only the
buffer words for pages the last byte actually reaches (unused words are 0), refusing anything past five pages
(`ehci_logic.rs:405-425`). `Pipe::submit` runs that check before it publishes a qTD
(`kernel/src/drivers/usb/ehci.rs:1025-1045`); `Queue::push` is the only publish path and fills exactly the
`[u32; 5]` it is given (`ehci.rs:665-687`). The other `push` caller is the control path, whose data stage starts
at `CONTROL_DATA` and is capped at `CONTROL_MAX = 0x1000 - 0x100` (`ehci.rs:63-66, 831-833, 853-871`), so it can
name page 0 of its own 4 KiB fenced page only.

The 508 concrete input is now refused/safe: an 8-byte fenced buffer in the arena's last page with
`submit(addr, 4096)` returns `None`; `submit(addr, 8)` names that page only. The host KAT pins both
(`tools/ehci-logic-tests/src/lib.rs:265-283`) and the page arithmetic, including the 508 last-page case and the
five-page maximum (`lib.rs:221-263`). The frame list, async head, every QH and qTD ring are fenced pages
(`ehci.rs:434-496, 629-675, 754-769`), and every buffer pointer is checked against its fenced span (or, in the
control path, bounded inside the one fenced page); `addressing` refuses an arena that crosses a
4 GiB segment (`ehci_logic.rs:371-387`), so `lo()`/`hi()` cannot silently truncate. I found no path that posts a
qTD without this check.

## 2. Host-system-error is read, and failures stop the controller — PASS, with one named limit

`STS_HSE` (`ehci_logic.rs:114`) is decoded by `failed()` together with a self-halt (`ehci_logic.rs:568-570`), and
`healthy()` reads `USBSTS`, calls `kill()` and reports the controller unusable (`ehci.rs:254-274`). `kill()` clears
RS, ASE and PSE in one write, waits boundedly for HCHalted, and marks the controller dead; every page it can reach
stays kept (`ehci.rs:239-252`, stop at `ehci_logic.rs:517-524`). `healthy()` is consulted at the start of every
control transfer, inside its wait loop, after it, in `Pipe::submit` and in `completions`
(`ehci.rs:834, 875-883, 1039-1049`), so an HSE is noticed before a further transfer is posted.

Controller-level failure paths halt or are bounded:

- bring-up: `halt_and_reset` / `start` stop the controller on reset, run or schedule failure
  (`ehci_logic.rs:574-621`); a refused start with an unconfirmed halt retains the three published schedule pages
  instead of freeing them (`ehci.rs:499-507`).
- schedule rewrite: `Queue::reset` pauses the queue's schedule and confirms ASS/PSS off before touching any qTD
  or the QH overlay; if pause or resume cannot be confirmed it drops the lock and `kill()`s the controller
  (`ehci.rs:711-740`). This is the 508 "no rewriting an active queue head" requirement.

The named limit: a transfer timeout is not a controller stop. `Device::control` times out, calls `ep0.reset()`
(pause-confirmed queue reset), and resumes the schedule (`ehci.rs:875-900`); it halts only when that pause/resume
is unconfirmed. So the 508 "persistent transfer failure" trigger is not implemented as a halt or a failure
counter — a controller that keeps completing schedule pauses but never retires transfers stays running and is
retried by the next caller. The containment property still holds (no active descriptor is rewritten, every
reachable page is kept, the wait is TSC-bounded), which is why I do not count this as a containment FAIL; if
item 2's "every failure path" is meant to include a persistent transfer timeout, that one leg is open. A
concrete input: a device NAKs a control transfer past `CONTROL_TIMEOUT_MS`; `ehci.rs:894-900` resets the queue
and returns an error with RS still set.

## 3. A linked QH is never freed while the controller can see it, hub case included — PASS

`Controller::keep` is the controller-lifetime hold (`ehci.rs:207-224`); `link()` appends the QH page to it
**before** it publishes the QH (`ehci.rs:754-769`), and `keep()` is the data-page counterpart
(`ehci.rs:322-325`). `Device::new` links ep0 and keeps the control data page (`ehci.rs:801-821`); every queue
from `configure_endpoints` is linked and therefore kept (`ehci.rs:961-1001`). There is no unlink path in E1;
trap E10 records what the first unlink must do (`docs/THINK-2026-12-04-lenovo-80e3-bringup.md:306`). Dropping a
`Device` or `Pipe` drops an `Arc` but not the page, because `keep` holds a clone; `DmaBuffer::drop` releases the
span only at the last reference (`kernel/src/drivers/block/dma.rs:241-253`).

The hub case is covered structurally. `enumerate` sees class 0x09, logs it and returns `Ok(())`
(`ehci.rs:1137-1146`), so `dev` drops — but `Device::new` already linked and kept ep0 and the data page, and no
unlink follows. On the 80E3's root port 1 (`0438:7900`), that leaves the hub's idle ep0 QH reachable and held for
the controller's life instead of returning its 4 KiB page to the arena. The `usb_ehci_hs` scenario's schedule
audit (`ehci.rs:281-320`) walks both schedules and fails on any reachable QH not in `keep`
(`kernel/src/test_harness.rs:18584-18603`); the QEMU stick exercise asserts `reachable >= 3, unkept == 0`. The
bring-up pages (dummy, frame list, async head) live in the `Controller` (`ehci.rs:207-223, 526-537`), and the
unconfirmed-halt path `forget`s them (`ehci.rs:499-507`).

Adjacent, not counted: `keep` holds QH pages and the control data page, not the class drivers' fenced data
buffers. A `Pipe` dropped with an active qTD would still leave that qTD naming a buffer whose `DmaBuffer` goes
back to the arena. E1 has no detach/unplug path (`port_scan` runs once) and `control` resets before returning, so
there is no live path in this branch; the first detach (E2) must quiesce the queue before the buffer is freed.

## 4. Isolation state read before bus mastering; admission — PASS on ordering and three states; remapping OPEN

The read happens before any controller gets bus mastering. `ehci::init` takes `dma_isolation::state()` at
`ehci.rs:341-352` and returns on `Err` before `dma_arena::init` and before the per-controller `bring_up`;
`bring_up` is where `pci::enable_memory_and_bus_mastering` is called (`ehci.rs:390-393`). The state is decided at
boot at `kernel/src/main.rs:774`, before `usb::init` at `:828` and `iommu::init` at `:856`; `usb-ehci` implies
`dma-isolation` (`kernel/Cargo.toml:2284`), so there is no build where EHCI runs without a decided state.

The admission table is `ehci_logic::isolation_verdict` (`ehci_logic.rs:668-679`):

- `NoIommu` and `NotDriven`: `Ok(())`, arena-only, with the platform's notice. The notice is raised by
  `dma_isolation::init` exactly for the states where `needs_notice()` holds
  (`kernel/src/drivers/dma_isolation.rs:69-70, 102-115`; `dma_isolation_logic.rs:136-158`). `NotDriven` is
  exercised end-to-end by `usb_ehci_iommu`: QEMU `intel-iommu` without `vtd` → `NotDriven` → running, notice up,
  refused 0 (`kernel/src/test_harness.rs:50195-50222`; QEMU wiring `tools/xtask/src/main.rs:18006-18010`). The
  QEMU `usb-ehci`-only stick and HID scenarios are the `NoIommu` path (no DMAR).
- `Unreadable` and `Unknown`: refused by `ehci_logic.rs:674-677`, before bus mastering.
- `Remapping`: refused (`ehci_logic.rs:671-673`), recorded as trap E11
  (`docs/THINK-2026-12-04-lenovo-80e3-bringup.md:307`). This is the **OPEN** leg: EHCI does not implement the
  c2 proof (`iommu::fence_source_id` exists at `kernel/src/drivers/iommu/mod.rs:531`; the deferred follow-up is
  to bring EHCI up after VT-d init, fence its source-id and check it). The branch therefore does not run on a
  machine whose state is `Remapping` (a DMAR with `vtd` built) at all. That is the safe side of the rule —
  nothing unproven is admitted — but the item's "admitted with the c2 proof when remapping" is not implemented,
  so E1 has no EHCI on a machine with a driven IOMMU. Concrete input: a machine with a DMAR and `vtd` built (the
  state `Remapping`) logs `ehci: N controller(s) found - not driven: isolation=remapping ...` and never sets the
  PCI bus-master bit.

**Is the KAT-only `tables-unreadable` leg enough?** Yes, for the decision. `isolation_verdict(Unreadable)` is
KAT'd on the exact mounted module (`tools/ehci-logic-tests/src/lib.rs:630-652`), and the decision side
(damaged/absent child table or FADT → `Unreadable`) is KAT'd in `tools/dma-isolation-logic-tests/src/lib.rs`
(`:39-40, 69-110, 115-...`). The driver guard is one early return before `dma_arena::init`/`bring_up`
(`ehci.rs:343-352`), with no fall-through to the bus-master enable, so the untested integration is a straight line
whose ordering is visible at both ends. Forcing `Unreadable` in QEMU would need a deliberately corrupted/removed
ACPI table or a build flag; the rule forbids the build flag, and a corrupted table is not a safe gate input. The
residual is that the `REFUSED` count / no-bus-mastering plumbing is not exercised end-to-end for that state; I
would not block on it, but a future containment-refusal scenario (like the accel probe's PCI COMMAND check) could
pin it cheaply.

## What I ran

- `cargo test -p ehci-logic-tests --offline` at the pinned head: **25 passed, 0 failed**, including
  `a_transfer_stays_inside_its_fenced_buffer`, `structure_offsets_and_buffer_pages`, `sixty_four_bit_layout`,
  `failed_reads_hse_and_a_self_halt` and `isolation_state_decides_whether_ehci_runs`.
- `cargo test -p dma-isolation-logic-tests --offline`: **8 passed, 0 failed** (the `Unreadable` decision legs).
- RAG down (see header). No close-gate run and no disk reclaim, as dispatched (docs-only RETURN).

## Adjacent, outside this range (not counted)

`kernel/src/drivers/dma_isolation_logic.rs:54-56` still documents `Isolation::NotDriven` as "refuse DMA that
needs isolation", which the 2026-12-05 rule and `arena_only_allowed`/`needs_notice`
(`dma_isolation_logic.rs:148-158`) have superseded. Code and KATs are right; the enum comment is stale. It is in
the notice commit (`8af0c5651`), i.e. outside `8af0c5651..91774ef66`, so I have not counted it here — worth a
one-line fix in the notice branch or the next `dma_isolation` touch.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: #168 EHCI E1 — containment read (Depak)

Containment read (I-14, dispatch Section 508), not the Section 507 code review.

**Reviewed head:** `8f817dfb0c86bddf8c120f9cf15688e589634095` on `claude/ot123-ehci-e1`
(stacked on E0). **Range:** `d4a7e83971671d17eb4ce61731aa61cb76621090..8f817dfb`.

**Verdict: BOUNCE.** Items 1, 3 and 4 fail; item 2 passes with a residual note.

## 1. Every DMA buffer from `dma_arena::fence` — FAIL (low, on the second clause)

The allocation path is fenced. The frame list, the async head, every queue head and
qTD ring page, and the control data page all come from `arena_page`
(`kernel/src/drivers/usb/ehci.rs:143-149`), which allocates from the arena and passes
`dma_arena::fence`; the frame list is filled from the dummy QH
(`ehci.rs:276-294`), the async head is self-linked (`ehci.rs:296-329`), and every QH
horizontal link and qTD next pointer is arithmetic on that fenced page
(`ehci.rs:483-489, 564-575`). The class drivers' data buffers are fenced at their own
call sites (`kernel/src/drivers/usb/msc.rs:119-124`,
`kernel/src/drivers/usb/cdc_ecm.rs:746-762`,
`kernel/src/drivers/usb/hid_keyboard.rs:389-401`,
`kernel/src/drivers/usb/hid_mouse.rs:406-418`).

The second clause fails. `qtd_buffers` unconditionally emits the five qTD buffer
pointers as the start address and the next four page addresses
(`kernel/src/drivers/usb/ehci_logic.rs:392-401`). Nothing checks those addresses
against the fenced span or the arena end, and `Pipe::submit` accepts any `len` without
comparing it to the `FencedDmaAddr`'s own length (`ehci.rs:811-818`; the witness's
`len` is never read). Concrete input: a 4 KiB buffer in the arena's last page
(`arena_base + 0x7f000` in the 128-page arena), `submit(addr, 8)`: the qTD's buffer
words 2–5 are `arena_base + 0x80000 .. 0x83000`, one page past the end of the arena.
With `submit(addr, 4096)` on a `FencedDmaAddr` of length 8, the controller uses those
out-of-fence page pointers. The same applies to a maximum-length control transfer:
the data stage starts at offset `0x100` of a one-page buffer
(`ehci.rs:60-63, 650-667`) and the qTD still carries four page pointers beyond it.

Adjacent 507 observation (not counted above): `QTD_BASE` is `0x40` (`ehci.rs:58`) while
the 64-bit QH is `0x44` bytes (`ehci_logic.rs:344-348`). On a 64-bit controller the
last QH overlay high word lands on qTD 0's next pointer, so the controller's own
overlay write can redirect the ring. QEMU's EHCI may be 32-bit (0x30 QH), which would
hide this; the 80E3 silicon is the discriminator.

## 2. The interrupt path — PASS, with a residual note

There is no EHCI interrupt path to enter. `USBINTR` is written to 0 at bring-up
(`kernel/src/drivers/usb/ehci.rs:333`) and is never written again; the driver
registers no MSI or INTx handler, and `host::poll_events` polls only xHCI
(`kernel/src/drivers/usb/host.rs:122-124`). So the path takes no AI-governance lock and
does no work at all, and a repeatedly-asserting controller cannot deliver an interrupt
to driver code. **The mask is `USBINTR = 0`.** Nothing else masks it: the PCI command
register is only given I/O, memory and bus-master bits
(`kernel/src/drivers/pci.rs:725-737`, no interrupt-disable bit 10) and no handler is
installed. A controller that asserts despite `USBINTR = 0` would leave the line
unhandled; that is a hardware-level residual, not a governance-lock or software-storm
path in this driver. The design (`docs/THINK-2026-12-04-ehci-80e3.md` §6(a)) names an
ISR that acknowledges `USBSTS`; E1 deliberately polls instead. That is containment-
safer, but it also means `USBSTS` is never acknowledged (`ehci.rs` reads it only for
HCH/ASS/PSS at `:265, :271, :344-351`).

## 3. A misbehaving controller — FAIL (high)

The driver neither halts the controller nor keeps its reachable memory out of general
use.

- **Host-system-error is never seen.** `STS_HSE` is defined
  (`kernel/src/drivers/usb/ehci_logic.rs:114`) but no code reads it. Concrete input:
  the controller sets `USBSTS.HSE` (bit 4) after a bad descriptor; every `USBSTS` read
  (`ehci.rs:265, 271, 344, 351`) tests only HCH/ASS/PSS, so the driver keeps scheduling
  and polling a controller the spec has declared failed.
- **No halt and stop.** `CMD_RS` is cleared only before reset
  (`ehci.rs:262-268`); after it is set at `:342` there is no path that clears it. A
  control transfer that never completes is abandoned by clearing its qTDs and
  returning an error (`ehci.rs:671-693`), and a class driver's bulk wait ends in
  `Pipe::requeue` (`ehci.rs:828-831`); both leave the controller running and in
  `CONTROLLERS`. Concrete input: a controller that accepts `CMD_RS` but never
  completes a control transfer keeps its schedule enabled, and the next port/transfer
  is still issued to it.
- **A linked queue is freed while the controller can still see it.** `Queue::new`
  links the control queue into the async ring in `Device::new`
  (`ehci.rs:607-621`), and there is no unlink or Drop path
  (`Device` at `:580-593`, `Queue` at `:435-445`). `DmaBuffer::drop` returns the arena
  span immediately (`kernel/src/drivers/block/dma.rs:241-253`). Concrete inputs:
  1. The normal 80E3 case: a high-speed hub on root port 1 is logged and `enumerate`
     returns `Ok(())` (`ehci.rs:914-923`), dropping `dev`; its linked 4 KiB QH/qTD
     page goes back to the arena with the async ring still pointing at it.
  2. Any device no class driver claims: `let _ = offer_device(...)` at `:957` drops
     the returned `Some(Claimed)`. The comment at `:954-956` says the idle queue "is
     kept" — the code does the opposite.
  3. Enumeration failure (`?` at `:895, :905, :909, :927, :930`) or a partial
     `configure_endpoints` (a linked queue, then the next endpoint is neither bulk nor
     interrupt at `:757-760`) drops already-linked pages the same way.
  4. A bring-up failure after `CMD_RS` is set (`:342-355`, e.g. PSS/ASS never
     assert) returns `Err` and drops `dummy`, `frame_list` and `async_head` while
     `PERIODICLISTBASE`/`ASYNCLISTADDR` still point at them.
- **Active descriptors are rewritten.** On a control timeout `ep0.reset()` is called
  (`ehci.rs:686-693`), which clears every qTD token and rewrites the QH overlay
  (`:538-550`), without first halting the QH or waiting for the controller to stop.
  Concrete input: a device NAKs `SET_ADDRESS` for longer than `CONTROL_TIMEOUT_MS`
  (`:65, :671-675`); the host rewrites the still-active qTD while the controller owns
  it.

## 4. The device-isolation state is consulted — FAIL (high)

It is not consulted at all. At this head the state module is not even present
(`kernel/src/drivers/dma_isolation.rs` is absent; it lives on
`claude/ot123-iommu-platform`, #171). `ehci::init` (`ehci.rs:187-215`) checks only the
arena's presence, and `bring_up` enables bus mastering unconditionally at
`ehci.rs:226`; neither reads `dma_isolation::state()` nor even
`iommu::available()/enabled()`. `usb-ehci` depends only on `usb-host`
(`kernel/Cargo.toml:2223`), so it can run with `vtd` off on a machine with a DMAR.

Concrete inputs:
- A machine whose ACPI has a DMAR and whose build has `vtd` off: the rule says refuse
  (`iommu-not-driven`); EHCI fences the arena and drives DMA.
- A machine with a damaged ACPI child table (`tables-unreadable`): the rule says
  refuse; EHCI drives DMA.
- A machine with VT-d built: `drivers::usb::init()` runs at
  `kernel/src/main.rs:814`, before `drivers::iommu::init()` at `:842`, so EHCI takes
  bus mastering before the controller could be identity- or fence-domained, and the
  driver never proves its device is remapped into the arena.
- The 80E3's no-IOMMU case is the one that may run under the arena alone. The driver
  cannot know it is that case: it assumes it in the module doc (`ehci.rs:31-32`)
  instead of reading the machine-wide decision and relying on its notice.

## Required changes before merge

1. Read the isolation state before `enable_memory_and_bus_mastering` (`ehci.rs:226`):
   allow the arena-only path only for `no-iommu`; for `remapping`, prove the EHCI
   controller is in the fence domain and initialise after VT-d (`main.rs:814` vs
   `:842`); refuse `iommu-not-driven`, `tables-unreadable` and `unknown`.
2. Add a halt/quiesce path: on `USBSTS.HSE`, a persistent transfer failure, or a
   bring-up failure after `CMD_RS`, clear `CMD_RS`, wait for HCH, and only then
   release any page the controller can still reach. Never drop a still-linked QH.
3. Make `Pipe::submit` reject `len > addr.len()`, and bound `qtd_buffers` to the
   fenced span/arena (do not emit buffer pointers past the arena end).
4. Do not reset an active queue head: halt it or prove it idle before rewriting qTDs.

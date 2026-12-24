<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-128 G1, the Xe3 identify-only probe

**Status: revision 2, after Atlas's design read** (relay 733, `Plans/RETURN-2026-12-07-ot128-g1-probe-design-atlas.md`,
FAIL, revise). G1 is from `docs/THINK-2026-12-04-arthur-on-the-gpu.md` §6 and the G0 THINK
`docs/THINK-2026-12-07-ot128-g0-xe3.md` §2. Branch `claude/ot128-g1-xe3-probe`; the code implements this revision.
The run follows `docs/runbook-baremetal-zenbook-s14.md`: photos are the evidence, since there is no serial port.

## Relay 752 (Atlas's third read): the two remaining points

Atlas closed the PM extent and the product guard, and confirmed the ordinary path is read-only and config-only.

- **2, the subsystem IDs were read before the type check.** Revision 2 read `0x2C`/`0x2E` and printed them as
  `subsys=` before checking the header type, so a type-1 header (a bridge) had two of its own fields labelled as
  subsystem IDs. The reads are now behind the check:
  - **One ordered function:** `probe_logic::read_header` makes every header read through a small `ConfigRead` trait:
    COMMAND and STATUS, which every header type shares, then, for a type-0 header only, the subsystem IDs and BAR0/BAR2
    (with their upper dwords when 64-bit). The kernel backs the trait with `config_read16`/`config_read32`.
  - **The subsystem IDs** are printed on their own `xe: subsys=` line after the type check. The `xe: pci` line no
    longer carries them.
  - **The test:** the host KATs back the trait with a stub config space, laid out by hand, that records every offset
    read. Two new tests (13 in all):
    - header types `0x01`, `0x81`, `0x02` and `0x7F`: exactly `[0x04, 0x06]` is read, and no type-0 fields come back;
    - header types `0x00` and `0x80`: `[0x04, 0x06, 0x2C, 0x2E, 0x10, 0x14, 0x18]` is read (BAR0 is 64-bit, BAR2
      isn't), and the values match the stub.
  - **Which test catches the old order** (corrected after relay 771):
    - **The mutation:** the two subsystem reads moved from after the check to before it, as revision 2 had them.
    - **What catches it:** the non-type-0 test alone fails, because a type-1 header now reads `0x2C` and `0x2E` too.
      With that mutation, 12 tests pass and 1 fails.
    - **What the type-0 test checks instead:** a type-0 header still reads the same offsets in the same order and
      gets the same values, so it passes under that mutation. It guards the type-0 sequence and values: a lost
      subsystem or BAR read, a missed or extra upper-dword read, or a wrong decode.
    - **The earlier claim was wrong:** an earlier version of this NOTE said both tests fail. That came from a
      different mutation, which added the reads before the check without removing them after it. That reads the IDs
      twice on type 0, so the type-0 test failed too.
- **4, the counter's claim, narrowed.** What it covers, and the stated limit:
  - **Covered:** both PCI-addressed configuration writers, `config_write_u32` (`drivers/pci.rs`) and the ACPI power
    path's `SPACE_PCI_CONFIG` byte write (`acpi/power.rs`).
  - **What the scenario shows:** the probe's own path makes zero counted writes and zero BAR mappings, in the boot run
    and in the re-runs.
  - **The stated limit:** a generic port write whose address happens to be the config-data port, `0xCFC`-`0xCFF` (an
    ACPI `SystemIO` register at that address, written through `outb`), isn't counted.
    - That path isn't on G1's call path, and isn't instrumented for this.
    - Whether firmware may name a register there is a separate hardening question, which the PM has recorded. It
      isn't part of G1.
  - The relay 745 answer below said the counter covered "every CFC write in the kernel". That was too broad, and this
    replaces it.

## Relay 745 (Atlas's re-read of revision 2): the three blockers, answered by number

Atlas confirmed the ordinary path is config-only and the MMIO code is gone (items 1, 3, 5 and 7 pass). The three
blockers, with what the code does now:

- **2, a malformed PM capability.** The shared `pci::power_management_csr` reads `cap + 4` with unchecked `u8`
  arithmetic: a PM header at `0xFC` panics with overflow checks, or wraps to `0x00` and reads the vendor ID as PMCSR.
  The PM tells me Seat K takes the shared helper's fix as a defect on `main`. G1 no longer uses that helper:
  - It gets the capability's offset from the bounded walk (`pci::capability_offset`).
  - It checks the PM capability's whole extent with checked arithmetic, `probe_logic::pm_csr_offset`. The capability
    is 8 bytes, so its header must be dword-aligned, at least `0x40`, and its last byte must be inside configuration
    space; that means at most `0xF8`.
  - Only then does it read PMCSR. A header outside that prints `pm=malformed cap=0x.. state=unknown`, and nothing past
    the header is read.
  - The header type is validated too: only a type-0 header (`header_type & 0x7F == 0`) has its BARs and capabilities
    interpreted (and, after relay 752, its subsystem IDs read). Any other type prints `header_type=… type0=0`, ends
    the header step, and ends with `done outcome=unsupported_header`.
  - **Fixtures** (`tools/xe3-probe-logic-tests`, 11 then, 13 after relay 752):
    - `0xFC` gives `None`, `0xF8` gives `0xFC`, and `0x40` gives `0x44`;
    - below `0x40`, or unaligned, gives `None`;
    - for all 256 header values, every accepted offset keeps the capability inside `0x00..=0xFF`;
    - the header-type cases cover type 0, multi-function type 0, a bridge and CardBus.
  - When Seat K's shared fix lands, the local check can give way to it.
- **4, the write counter's coverage, and the boot counts.**
  - The kernel has two raw configuration data-port writers: `drivers/pci.rs`'s `config_write_u32`, and the ACPI power
    path's `SPACE_PCI_CONFIG` byte write in `acpi/power.rs` (found by grepping every `0xCFC` port use). Both now
    increment the counter while the window is open. (Relay 752 narrowed this claim: a generic `SystemIO` port write that
    aliases `0xCFC` isn't counted. See above.)
  - **The boot counts** are now checked before anything resets the window. A write during the boot run FAILs
    `boot_config_write`.
  - **The step lines are all required:** `begin` and `end` for discovery, header and capabilities. For the stand-in,
    which has no PM capability, the exact `pm=none state=unknown` is required.
  - **Three controls, each with its own exact failure:**
    - `-control` flips bus mastering on the scenario's re-run: `command_changed`;
    - `-control-same` rewrites COMMAND on the re-run: `config_write`;
    - `-control-boot` rewrites COMMAND during the boot run only: `boot_config_write`.
    - The re-run controls are armed by the scenario, so the boot run is clean in both.
- **6, product builds.**
  - **The image:** the Zenbook run uses C0's measurement image, which is non-product (`arthur-perf-probe` is refused
    with `product` too), with `xe3-probe` added.
  - **The guard:** so `xe3-probe` is refused with `product` at compile time, by an always-compiled
    `#[cfg(all(feature = "xe3-probe", feature = "product"))] compile_error!` in `main.rs`. `desktop` with `xe3-probe`
    was checked to fail with that error.
  - **The test features** imply `neo-test`, never `product`, so the controls can't reach a product image either.

## What changed, and why: G1 is configuration space only

Revision 1 planned six MMIO reads through BAR0. Atlas showed that none could be established as safe and in range:
- **The forcewake ACK address was the wrong generation.** `0x130044` is the legacy one; for graphics 12.70 and later,
  `xe` selects `FORCEWAKE_ACK_GT_MTL` at `0x0dfc` (`xe_force_wake.c:52`-`:59`).
- **`DSMBASE` is read in `xe`'s discrete-GPU path,** not the integrated one.
- **BAR0's extent can't be known without sizing it,** which writes the BAR. Alignment gives no lower bound, so no read
  past the first page, and strictly not even within it, is provably inside the BAR.
- **`xe`'s own MMIO accessor can write** (`mmio_flush_pending_writes`).
- **The existing page-mapping helper maps writable.**

Atlas offered the way out: omit accesses whose safety can't be established. **Revision 2 omits all of them.** G1 reads
PCI configuration space only, and only fields the PCI specifications define. `GMD_ID`, GGC and the stolen base move to
G3a, where the driver owns the device: it can size BAR0 with the console accounted for, take forcewake, and map
read-only.

Two device-specific config registers were considered and also left out: `SNB_GMCH_CTRL` (`0x50`) and the stolen base
at `0xC0`/`0xC4`. Linux's early quirks read them for integrated parts through Raptor Lake, but its table stops there
(`arch/x86/kernel/early-quirks.c:550`-`:561` at `292ac9b693fa`). Panther Lake isn't in it, so their layout and read
behaviour on this part are unestablished.

## What G1 records

| What | Where (config space, `00:02.0`) | Why a later rung needs it |
|---|---|---|
| Vendor, device (`8086:B0A0` expected), revision, class, header type | header `0x00`-`0x0E` | That this is the Panther Lake part G0 planned for (`ptl=1`) |
| Subsystem vendor and ID | `0x2C`, `0x2E` | Which board variant it is |
| COMMAND (memory decode, bus master) and STATUS | `0x04`, `0x06` | The firmware's state, printed as found. `bus_master=1` from firmware is expected (scanout) and isn't the probe's doing. |
| BAR0 (GTTMMADR) and BAR2 (aperture), raw, with the upper dword when 64-bit | `0x10`/`0x14`, `0x18`/`0x1C` | G3a maps BAR0. The type, 64-bit and prefetch bits are decoded; the extent is printed `unknown`, never inferred. |
| Power management: PMCSR and its state | the PM capability, read only after its whole extent is checked (relay 745 item 2) | Whether firmware left it in D0 |
| Whether MSI, MSI-X and PCI Express capabilities exist | the capability list | G4's interrupt choice |

**DMAR facts come from OT-132, not G1.** OT-132's `vtd=preflight` (design `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`,
line 448) prints:
- every DMAR unit and its scope;
- every RMRR, with its range and scope;
- the framebuffer's range and its coverage.

G2 needs exactly that.

## What G1 touches, exactly (relay 733 items 1-4)

- **PCI configuration reads only.**
  - The header fields above, through the existing `config_read16`/`config_read32`.
  - The capability list, through the existing `find_capability`. That walk is bounded at 48 entries and stops on a null
    or self-pointing next pointer (`drivers/pci.rs`).
  - Every field read is defined by the PCI Local Bus or PCI Express specification, and reading it has no side effect
    there.
- **No configuration write:** no BAR sizing, and no COMMAND, PMCSR or other register change.
- **No BAR mapping and no MMIO read:** item 3's extent question and item 4's mapping question don't arise.
- **No power transition, no forcewake, no bus-mastering change.** Nothing binds, and nothing is loaded.
- **Bracketed steps** (F10):
  - each step is `xe: begin step=…` and `xe: end step=…`: discovery (the bus scan), the header, the capabilities;
  - the probe ends with exactly one `xe: done outcome=absent|identified_ptl|identified_other`;
  - the lines are printed as they happen (the framebuffer mirror shows them live), and again above the touchpad check.

## Power outcomes (relay 733 item 2)

| Observation | What G1 reports | What it does not claim |
|---|---|---|
| The function answers, and PMCSR reads D0-D3hot | `pm=<raw> state=D0…D3hot` | A readable PMCSR can't be D3cold, and D0 says nothing about the GTs' internal power gating |
| No PM capability | `pm=none state=unknown` | Not "D0" |
| No function at `00:02.0`, or it doesn't answer (vendor reads `0xFFFF`, so the bus scan skips it) | `xe: absent_or_unreadable slot=00:02.0`, plus any display-class functions elsewhere, then `done outcome=absent` | Not which of the two it was. Config space in D3cold doesn't answer either. |

Nothing is skipped on power state, because nothing in G1 depends on it.

## I-14 (fault containment; relay 733 item 5, PASS)

- **(a) Locks:** no ISR and no governance lock. G1 runs once at boot, beside the BE211 probe, outside any governance
  guard.
- **(b) Liveness:** a bounded sequence of config reads and a bounded capability walk, with no wait on device state.
- **(c) DMA:** none caused by G1. Firmware's bus mastering and the console's scanout continue as before; G1 prints
  COMMAND as it finds it.

## Kill-switch and build (relay 733 item 7)

- **Feature `xe3-probe`, default off; off, the module isn't compiled.** Its users are gated too: the boot hook and the
  summary call in `main.rs`, and the `has_capability` gate in `drivers/pci.rs`.
- **It rides the non-product measurement image only** (relay 745 item 6): `main.rs` refuses it with `product`, and
  `desktop` implies `product`.
- **The product check:** the product kernel without the feature is byte-identical to the base. Both sides use the same
  toolchain, features and paths, with the build ID fixed and panic locations stripped (`-Zlocation-detail=none`), so
  line shifts don't count. Nothing else is normalized.

## The QEMU scenario `xe3_probe` (relay 733 item 7)

**The fixture:** xtask places a `secondary-vga` at the probe's own slot, `00:02.0`, by removing q35's default NIC,
which took that slot. The boot VGA stays at `00:01.0`. The stand-in's vendor (`1234`) is accepted only under the test
feature, and it reports `ptl=0`, `outcome=identified_other`.

**The independent check, at the access boundary.** Under the test feature only, `drivers/pci.rs` counts two things
while the probe's window is open:
- every configuration write through either PCI-addressed writer (`config_write_u32`, and the ACPI power path's
  `SPACE_PCI_CONFIG` byte write). A generic port write that aliases the config-data port (`0xCFC`-`0xCFF`, through
  `outb`) is outside the counter: it is a stated limit, and isn't on the probe's path;
- every BAR mapping, in both `map_bar_region` functions.

The window is open from the probe's first step to its `done` line.

The scenario checks four things:
1. **The boot run** made zero config writes and zero mappings (its counts are checked before the window is reset),
   found the stand-in at `00:02.0`, and printed every step's `begin` and `end` line, ending
   `done outcome=identified_other`.
2. **A second run, with COMMAND read before and after:**
   - COMMAND is unchanged, else `command_changed`;
   - zero config writes, else `config_write` (a same-value or restored write counts);
   - zero BAR mappings, else `bar_mapped`.
3. **Decode off.** The scenario clears memory decode itself, outside the window, and runs the probe. The probe reports
   `decode=off`, still with zero writes and zero mappings. Then the scenario restores COMMAND.
4. **No PM capability:** the stand-in has none, so the exact `pm=none state=unknown` is required.

**Three controls, each with its own exact failure:**
- `neo-test-xe3-probe-control` flips bus mastering on the re-run and leaves it until after the check: FAILs
  `command_changed`.
- `neo-test-xe3-probe-control-same` rewrites COMMAND with its own value on the re-run: FAILs `config_write`, which a
  before/after compare alone couldn't see.
- `neo-test-xe3-probe-control-boot` rewrites COMMAND during the boot run only: FAILs `boot_config_write`.

**What QEMU proves and doesn't.** It proves the probe's access discipline: reads only, no counted write, no mapping,
every step, a terminal line. It can't prove anything about Panther Lake's power or registers, and G1 now claims nothing that
needs it.

## Failure modes on the Zenbook run (relay 733 item 6)

| # | What goes wrong | How the photo tells us |
|---|---|---|
| F1 | No Intel display function at `00:02.0`, or it doesn't answer | `absent_or_unreadable slot=00:02.0`, plus the display-class functions found elsewhere |
| F2 | A different device ID | The `pci` line shows it, with `ptl=0`, and `done outcome=identified_other` |
| F3 | Memory decode off | `decode=off`. A finding about firmware: G1 reads nothing through BARs, so nothing changes. |
| F4 | Not in D0 | `state=` from PMCSR (D1, D2 or D3hot). `pm=none` means unknown, not "not D0". A PM header whose capability wouldn't fit prints `pm=malformed cap=… state=unknown`. |
| F5 | (retired: no MMIO samples) | |
| F6 | BAR0 isn't a 64-bit memory BAR | The `bar0` line's `io=`/`64bit=` bits; G3a's mapping plan changes |
| F7 | (retired: no media-GT read) | |
| F8 | (retired: no GGC read; moved to G3a) | |
| F9 | BAR0's size | Not determined in G1: `extent=unknown`. G3a sizes it. |
| F10 | The probe hangs | The last `begin` line names the step: discovery, header or capabilities. A missing `done` line means the probe didn't finish. A last step localizes the stall; it doesn't by itself prove the GPU caused it. |
| F11 | The machine stops after G1 | Required evidence, in order: G1's `done` line, then the touchpad check's `TOUCHPAD CHECK` prompt, then its `RECEIVED` line with non-zero `reports=` after the PL moves a finger. That is two photos, before and after the touch (`docs/runbook-baremetal-zenbook-s14.md`, the touchpad section). A frozen or black panel is a failed or inconclusive run, never a pass; the next step is the same image without `xe3-probe`. |
| F12 | (retired: no mapping) | |

## Prior art

- **Trap mining** is G0's §3 bank. Of its rows, G1 keeps X14 (never touch display or scanout). X5 and X8 apply to
  G3a now, along with Atlas's notes:
  - the PTL ACK register at `0x0dfc`;
  - a read-only accessor, never `xe_mmio_read32`, whose flush path can write;
  - BAR0 sized before any read past page 0.
- **The BE211 identity probe** (OT-131 item 1, `drivers/net/iwl/mod.rs`) is the model for the boot hook and the
  evidence re-print. Unlike it, G1 never writes COMMAND.
- **No code is copied.** The PTL ID list is a fact, from `pciids.h:871`-`:884` at `292ac9b693fa`.

## Review

Contained, read-only driver code: config reads, no SMP, no syscall, no DMA. No core path is touched; the PCI counters
exist only under the test feature. Its gate tier is quick. Its acceptance is the Zenbook photo pair (F11), which the
merge bar doesn't wait for.

## Order

G1's run waits for a Zenbook window. The same window can carry three boots:
1. C0's probe image, with `xe3-probe` added;
2. OT-132's `vtd=preflight` boot;
3. the normal image, for Arthur's split.

G3a, now owning the MMIO identity reads, is planned after G2.

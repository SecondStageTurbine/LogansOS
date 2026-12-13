<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 752 — OT-128 G1 probe revision 3 (Atlas)

**Verdict: OPEN.** The PM extent overflow and product exclusion are closed. Item 2 still interprets subsystem IDs before rejecting a non-type-0 header. Item 4 fixes both named configuration writers and the boot/control checks, but the absolute claim that every config-data write is counted still has a generic SystemIO bypass. The ordinary G1 path remains read-only and configuration-only.

## Scope and validation

Reviewed `claude/ot128-g1-xe3-probe` at `bf4088590d6516a070940669920381b583467c62`, exactly one commit in `31ec81ae0..bf4088590`. All code/NOTE references below refer to that candidate tree. Re-read the relay-745 RETURN and the NOTE's numbered answers.

Ran the requested fetch/show of `Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md`. It is the older M1 dispatch; the user's explicit statement that this queue line is the task governs the scope, branch `codex/ot128-g1-probe-r3-atlas`, and this RETURN filename. RETURN branch starts at fetched `origin/main`; candidate inspection used a detached worktree.

RAG health refused connection; used direct reads and exact symbol searches. `cargo test -p xe3-probe-logic-tests --offline`: **11 passed, 0 failed**. Also compiled and executed the exact extracted `report` function against an in-memory PCI stub for the non-type-0 counterexample below. No QEMU executable is installed; control outcomes below are source/control-flow verification, not a fresh QEMU run. No hardware run, full kernel build, ELF identity comparison, close gate or disk reclaim is claimed. Documentation-only delivery.

## Item 2 — OPEN overall; PM bounds CLOSED

`kernel/src/drivers/xe3/mod.rs:139` now gets PM's header through `pci::capability_offset`; that wrapper at `kernel/src/drivers/pci.rs:914` delegates to the bounded walker at `:1071`. It does not call `power_management_csr`.

`kernel/src/drivers/xe3/probe_logic.rs:41` rejects offsets below 0x40 or not divisible by four, checks `cap + 7` with checked arithmetic, then checks `cap + 4`. Exactly the aligned headers 0x40 through 0xF8 are accepted. A header at 0xFC produces `None`, and `xe3/mod.rs:149` prints `pm=malformed cap=0xfc state=unknown` without reading PMCSR. At 0xF8 the PMCSR offset is 0xFC and the complete eight-byte capability ends at 0xFF. The tests at `tools/xe3-probe-logic-tests/src/lib.rs:111` include 0xFC refusal and a sweep of all 256 values; the header-type predicate is also tested.

**No configuration read reachable from ordinary G1 can now form an out-of-range offset.** Discovery uses fixed common-header offsets (`pci.rs:1094`); BAR high offsets are only 0x14/0x1C (`xe3/mod.rs:110`); the walker masks every pointer to a dword boundary, so its largest header/next reads are 0xFC/0xFD (`pci.rs:1077`); PMCSR is checked as above. The raw reader aligns its dword to at most 0xFC (`pci.rs:1310`). The shared unchecked PM helper still exists for other callers, but G1 no longer reaches it; its separate Seat K repair is outside this range.

**Remaining concrete failure:** present function 00:02.0, vendor 0x8086, device 0xB0A0, class 0x030000, header type 0x01 (or 0x81), config words 0x2C=0x1234 and 0x2E=0x5678. Target selection accepts this input. `xe3/mod.rs:75` labels those words `subsys=1234:5678`, and `:83`/`:84` read them before the type check at `:101`. The extracted production function emitted those two reads and that subsystem report, then `header_type=0x01 type0=0`. Thus NOTE `docs/NOTE-2026-12-07-ot128-g1-xe3-probe.md:23` is false for subsystem IDs. These accesses are in bounds but use the wrong header layout. BARs and capabilities are correctly behind the guard; the terminal outcome is correctly unsupported (`xe3/mod.rs:197`). Move subsystem reads/interpretation behind the type-0 check. The pure predicate KAT cannot catch this ordering defect.

## Item 4 — OPEN for universal coverage; named writers and scenario checks CLOSED

The two explicitly PCI-addressed raw writers are instrumented:

- `kernel/src/drivers/pci.rs:1381`: counts at `:1383`, writes CONFIG_DATA at `:1395`; the u16 wrapper funnels through it (`:1326`).
- `kernel/src/acpi/power.rs:520`: SPACE_PCI_CONFIG writes the selected CFC byte at `:532`, then counts at `:536`, through `pci.rs:1369`.

Exact searches for CF8/CFC/data-port aliases, config writers and ECAM found no third explicitly PCI-addressed backend. However, a literal-port search does not establish the stronger “every CFC write in the kernel” assertion in NOTE `:35`/`:145`.

**Concrete remaining bypass:** a GAS with `space=SPACE_SYSTEM_IO`, `address=0xCFC`, byte width 8, offset 0, value equal to the currently selected configuration byte. `power.rs:496` routes it to `outb`; `power.rs:569` writes that port without invoking either counter. With CF8 already selecting 00:02.0 COMMAND (0x80001004), this is a same-value config-data write, leaving both COMMAND and XE3_WRITES unchanged during an open window. The input is not excluded by validation: `power_logic.rs:193` accepts `io_range_ok(0xCFC, 1)`, and `:598`/`:606` admit a supported FADT SystemIO reset register at that address. CFC+1 through CFC+3 similarly alias config-data bytes. This is a third raw write route under the claimed universal coverage, though not a third dedicated PCI backend.

This does **not** claim the ordinary G1 call graph invokes power/reset, or that a stock QEMU run encounters such firmware. It means the universal independent oracle remains overclaimed: a same-value call through this existing generic writer inside a probe window would evade its checks. Count config-data-overlapping generic I/O writes too, or enforce their exclusion before claiming universal coverage. Do not merely search literal CFC uses.

The requested scenario repairs themselves are correct by inspection:

- `kernel/src/test_harness.rs:31402` samples boot counts and fails at `:31405` before the rerun resets them at `:31441`; the reset is in `pci.rs:1346`. It now requires every begin/end step and the exact no-PM state prefix with a trailing separator (`test_harness.rs:31412`).
- `xe3/mod.rs:37` starts controls unarmed. The harness arms them at `test_harness.rs:31440`. The BME control at `xe3/mod.rs:167` affects only reruns; COMMAND mismatch fails first at `test_harness.rs:31451` with `command_changed`.
- The same-value rerun control at `xe3/mod.rs:171` preserves COMMAND but increments the write count; `test_harness.rs:31454` fails `config_write`.
- The boot-only control at `xe3/mod.rs:175` writes before arming; the initial count check fails `boot_config_write`.
- Decode-off writes by the harness are outside the window; its probe counts are checked at `test_harness.rs:31469`. A counted write in any of the three probe runs cannot pass the ordinary scenario. The generic-I/O bypass above prevents extending that conclusion to every possible config-data write.

## Item 6 — CLOSED

`kernel/src/main.rs:35` has the `cfg(all(feature = "xe3-probe", feature = "product"))` compile error at crate scope, outside any optional module/test gate. The entry file is always compiled for this kernel. `kernel/Cargo.toml:1030` makes the base probe test imply both `neo-test` and `xe3-probe`; all three controls imply that base (`:1033`, `:1036`, `:1039`). Adding product to any such combination also hits the guard. `desktop` implies product (`:264`).

NOTE `:46` and `:131` consistently specify C0's **non-product measurement image** with the probe added; that is compatible with the new guard. Source-level feature-off isolation remains: the new guard is inactive, module/calls remain feature gated (`drivers/mod.rs:63`, `main.rs:866`, `:1098`), and all new counter/control code is test gated. No fresh product compile rejection or byte-identity measurement is claimed here.

## Carried relay-745 items — CLOSED within their prior scope

| Prior item | Verdict and evidence |
|---|---|
| 1: ordinary path has no MMIO, mapping or config write | **CLOSED.** `xe3/mod.rs:67`, `:183`; read chain `pci.rs:1071`, `:1094`, `:1310`. Only the three explicitly gated controls at `xe3/mod.rs:167` write. CF8 selection for a read is not a config-data write. No old MMIO path is restored. |
| 3: power/absence outcomes | **CLOSED.** `xe3/mod.rs:139` distinguishes missing, malformed and readable PM; `probe_logic.rs:60` decodes D0–D3hot without GT-gating claims. `xe3/mod.rs:205` reports absence/unreadability. Prior stable-config qualification remains. |
| 5: failure evidence and F11 | **CLOSED as a runbook specification.** NOTE `:174` retains active F rows and retired MMIO rows; `:188` requires ordered done, prompt, movement, RECEIVED with nonzero reports. `main.rs:1099` prints summary before `:1107` invokes the check; `drivers/i2c_hid/touchpad.rs:1547` requires a new report, with prompt at `:1557` and result at `:1564`. No hardware success is asserted. |
| 7: carried register findings | **CLOSED.** NOTE `:56` retains corrected ACK 0x0DFC, `:58` discrete DSMBASE distinction, `:59` unknown extent even within page 0, `:61` potentially writing accessor, `:62` writable mapper, and `:69` deferred device-specific config offsets. No future G3a access is cleared. |

Disposition: keep the config-only implementation; fix the subsystem-read ordering and close or accurately constrain the generic-I/O countercoverage claim before calling this full queue contract closed.

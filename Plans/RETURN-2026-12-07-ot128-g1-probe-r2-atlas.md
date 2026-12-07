<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 745 — OT-128 G1 probe revision 2 (Atlas)

**Verdict: FAIL.** The ordinary G1 path is now configuration-only, and the old MMIO implementation is gone. The remaining blockers are malformed PM capability bounds, the claimed completeness of the write oracle, and the requested product exclusion.

## Scope and execution

- Reviewed `claude/ot128-g1-xe3-probe` at **`31ec81ae0cb2b83b21072906af04b07a94c02f5f`**, range `c27fb7af4..31ec81ae0`, including `4b262ee13` and NOTE revision 2 (`b3def1bb0`). All code and NOTE line references below refer to the final reviewed tree, not the RETURN branch's main-based kernel.
- Re-read `Plans/RETURN-2026-12-07-ot128-g1-probe-design-atlas.md` (relay 733).
- Ran the requested `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md`. That document is the older M1 dispatch. The user explicitly says the relay-745 queue line is the task; `Plans/RELAY-QUEUE.md:581` agrees. Its branch and RETURN names govern this delivery.
- RETURN branch: `codex/ot128-g1-probe-r2-atlas`, based on `origin/main` at `eb1030d6d4d2115d8fcb8792f9c697aa9ceefe52`. Review used a separate detached worktree at the pinned candidate.
- RAG health refused connection (curl exit 7). Used direct file reads and exact symbol searches.
- Ran `cargo test -p xe3-probe-logic-tests --offline`: **9 passed**, no failures. Also executed the exact extracted `find_capability` and `power_management_csr` function bodies with an in-memory configuration backend, both with overflow checks enabled and disabled; results below.
- No QEMU executable is installed here. No QEMU/control execution, kernel ELF comparison, hardware run, close gate, or disk reclaim is claimed. This RETURN changes documentation only.

## Seven requested verdicts

| Item | Verdict | Evidence and scope |
|---|---|---|
| 1. No config writes, mapping or MMIO; old path unreachable | **PASS for ordinary G1** | `kernel/src/drivers/xe3/mod.rs:55` (`report`) and `:144` (`identity_probe`); PCI read chain at `kernel/src/drivers/pci.rs:113`, `:920`, `:1065`, `:1088`, `:1294`. Deliberate negative controls at `xe3/mod.rs:137` and `:139` are the requested test-only exceptions. |
| 2. Spec-defined reads and safe bounded capability traversal | **FAIL** | The traversal is bounded and masks pointer alignment (`pci.rs:1071`–`:1083`), but PMCSR uses unchecked `u8` addition at `pci.rs:922`. A PM header at `0xfc` panics or wraps into the vendor ID. |
| 3. Power/absence reporting | **PASS for valid, stable config; malformed-config safety fails item 2** | `xe3/mod.rs:115`–`:120`, `:161`–`:181`; `probe_logic.rs:36`–`:42`; `pci.rs:117`, `:1089`. No GT-gating conclusion is printed. |
| 4. QEMU fixture, independent counters, rerun/decode-off and controls | **FAIL overall; ordinary scenario/check ordering PASS by inspection** | Stand-in placement and both intended controls are coherent. The counter's claim to cover every configuration-write path is false: `kernel/src/acpi/power.rs:520`–`:532` writes config directly without `pci.rs:1369`. Boot counts are also discarded without checking. Details below. |
| 5. Remaining F-row evidence and ordered F11 pair | **PASS as a runbook specification** | NOTE “Failure modes,” lines 124–139; implementation and qualification below. No successful Zenbook evidence is asserted. |
| 6. Feature-off unchanged; feature impossible in product | **FAIL overall; feature-off source isolation PASS** | Inclusion/calls/counters are gated. There is no product incompatibility guard; NOTE “Kill-switch and build,” line 87, explicitly allows the feature with `product`. |
| 7. Relay-733 register findings carried forward accurately | **PASS for the carried facts** | NOTE lines 11–28 and “Prior art,” lines 143–147, retain the corrected ACK, DSMBASE path distinction, unknown extent, writable mapping and potentially writing accessor. This is not clearance of G3a's future access design. |

## 1. Reachability and access inventory

`identity_probe` calls the read-only enumerator, selects the fixed BDF/vendor/class, reports the header and capabilities, then records one terminal outcome. `enumerate_all` calls `read_device`; neither enables a device, sizes a BAR, maps memory, or binds a driver. The reporting path reads COMMAND/STATUS, subsystem IDs, raw BAR0/BAR2 and their high halves only when the low half denotes a 64-bit BAR. MSI/PCIe/MSI-X are presence checks, not reads of their MMIO tables or writes of interrupt controls.

Compared directly with `4b262ee13`: `ReadSkip`, `read_registers`, `READ_LOG`, the volatile BAR loads, huge-mapping checks and the probe's `map_bar_region` calls are deleted. Its MMIO register allowlist/decodes are removed from `probe_logic.rs`. No new MMIO mapping helper remains in the range (`kernel/src/mm/mod.rs` has no change). Shared PCI mapping functions still exist for other drivers; ordinary G1 does not reach them.

The CF8 address-port write in `pci.rs:1315` selects a configuration read; it is not a configuration-register write. The actual transaction reads CFC at `:1316`. The two control features deliberately reach CFC writes, as item 4 requires; a literal prohibition including those negative-control builds would conflict with that requirement.

## 2. Malformed capabilities: bounded does not establish field bounds

The ordinary offsets are standard header fields on the intended type-0 display function: IDs `0x00/0x02`, COMMAND/STATUS `0x04/0x06`, revision/class `0x08`–`0x0b`, header type `0x0e`, BAR dwords `0x10/0x14/0x18/0x1c`, subsystem `0x2c/0x2e`, capability pointer `0x34`; capability ID/next are at each list header, and PMCSR is PM+4. Discovery additionally reads common header fields on other functions. The implementation reads header type but does not validate type 0 before interpreting the type-0-specific fields.

The three named malformed-list cases behave as follows in the extracted production walker:

| Fixture | Observed result |
|---|---|
| `0x40 -> 0x44 -> 0x40`, IDs not matching PM | Returns `None` after exactly **48 capability headers**; a multi-node loop cannot run forever. |
| Initial pointer `0x3f` | Masks to `0x3c`, returns `None` without reading a capability header below `0x40`. Next pointers receive the same mask/range treatment. |
| Initial pointer `0x43`, PM ID at `0x40` | Masks to `0x40`, returns `Some(0x40)`; no unaligned transfer. This is normalization, not explicit malformed-list rejection. A self-link and null next pointer terminate. |

**Concrete failure:** a present Intel display function has STATUS.CapabilitiesList=1, capability pointer `0xfc`, and bytes `[0x01, 0x00]` at `0xfc/0xfd` (PM ID, null next). `find_capability` accepts it. `power_management_csr` computes `0xfc_u8 + 4` at `pci.rs:922`:

- With overflow checks: the exact extracted function **panics: attempt to add with overflow**.
- Without overflow checks: the offset becomes `0x00`. The same function returns **`Some(32902)` = `Some(0x8086)`**, reading vendor ID as PMCSR. This would print D2. With vendor `0x1234` on the test stand-in it would falsely print D0.

Thus neither every returned field nor malformed-list safety is established. Check the complete required PM capability extent before accessing PMCSR, with checked arithmetic and a terminal unknown/malformed outcome. Add a fixture for the last aligned header `0xfc`; the existing nine host tests exercise pure decodes, not the PCI walker. Validate the header layout before applying type-0-only interpretation too.

## 3. Power outcomes

For a valid readable PMCSR, bits 1:0 select D0, D1, D2 or D3hot (`probe_logic.rs:36`); the report prints raw PMCSR and state. It emits no inference about GT/media gating. For a missing capability, `None` prints exactly `pm=none state=unknown`. STATUS lacking the list bit, a low pointer, or exhausting an unmatched loop also produces this unknown outcome, never a default D0.

An initially unresponsive/absent function returning vendor `0xffff` is excluded by discovery and yields `xe: absent_or_unreadable slot=00:02.0` and `xe: done outcome=absent`. This does not distinguish D3cold from absence. These are the requested ordinary outcomes, not a guarantee against config disappearing between reads; there is no independent per-read transport-validity mechanism. The malformed PM counterexample belongs to item 2 and must be fixed before treating arbitrary config as a readable PMCSR.

## 4. QEMU and the counter's actual coverage

**What passes by inspection:** `tools/xtask/src/main.rs:19362`–`:19367` removes the default NIC and requests `secondary-vga,addr=02.0`. `xe3/mod.rs:49` permits vendor `0x1234` only with the test feature and still requires BDF `00:02.0` and display class; it reports `ptl=0`. The harness requires `identified_other` (`test_harness.rs:31407`). It samples COMMAND around the second run, then tests changed COMMAND, writes and mappings in that order (`:31424`–`:31442`). Both mapping entry points count attempts (`pci.rs:679`, `:708`), and the config u16 wrapper funnels into the counted u32 writer (`:1320`–`:1325`, `:1367`–`:1369`). Same-value and restored writes through these helpers count.

The BME-flip control (`xe3/mod.rs:138`) toggles bit 2 on each run. On a writable stand-in, the second run's final COMMAND differs from its immediately preceding sample, so it reaches `command_changed` before the nonzero-write check. The same-value control (`:140`) preserves COMMAND and increments the writer count, so it reaches `config_write`. The boot control's write is included in the second run's initial state, not accidentally undone before that run's comparison. These are test-only mutations of the QEMU fixture, not ordinary G1 behavior.

The decode-off leg clears bit 1 outside the window, reruns, requires a `decode=off` line and zero writes/maps, and restores COMMAND (`test_harness.rs:31446`–`:31454`). An unexpected helper write/map or a missing decode-off report can fail `xe3_decode_off_leg`.

**Concrete countercoverage failure:** `kernel/src/acpi/power.rs:494`'s `gas_write8`, branch `SPACE_PCI_CONFIG` at `:520`, writes CF8 and CFC directly at `:531`–`:532`. It never reaches `config_write_u32` or `xe3_count`. For example, a GAS naming segment/bus 0, device 2, function 0, offset 4 has address `2 << 32 | 4`; rewriting the existing COMMAND low byte through that branch during an open window leaves COMMAND unchanged and `XE3_WRITES=0`. Therefore NOTE lines 98–101's assertion that every config write passes through the counter is false. This is an existing alternate raw access implementation, not a claim that today's ordinary probe calls restart or that such a write was observed in QEMU. The counter certifies helper traffic, not all machine PCI writes. Route that backend through an instrumented width-correct boundary too, or enforce and accurately state a narrower coverage invariant.

**Concrete unchecked boot case:** the window opens on the boot run (`xe3/mod.rs:147`), but the harness never checks its counts. Its second `identity_probe` resets them (`pci.rs:1342`–`:1344`). A same-value helper write confined to the first invocation would pass the boot text checks, disappear from the counts, and leave the second/decode-off legs passing. Check boot counts before resetting the window.

Two additional acceptance gaps: the boot needle list omits `begin step=header` and `begin step=capabilities`, and only requires a prefix `xe: pm=` (`test_harness.rs:31400`–`:31407`). Deleting either begin line or substituting D0 for the no-PM outcome would not fail that list. Require the missing step lines and exact `pm=none state=unknown` for the no-PM fixture. Current ordinary code emits the right lines; the tests do not yet enforce all the NOTE's stated claims.

## 5. F-row evidence and F11

| Active row | Observable discriminator |
|---|---|
| F1 | `absent_or_unreadable slot=00:02.0`, terminal absent, and up to four other display functions (`xe3/mod.rs:162`–`:181`). |
| F2 | Raw vendor/device, `ptl=0`, terminal `identified_other` for an accepted Intel display function with another ID (`:63`, `:158`). Non-Intel functions are outside ordinary target acceptance and go through F1. |
| F3 | COMMAND and explicit `decode=off` (`:79`–`:83`). |
| F4 | Raw PMCSR and D-state, or `pm=none state=unknown` (`:115`–`:120`). Missing PM means unknown, not proof of non-D0; interpret the row title accordingly. |
| F6 | BAR0 raw value, `io=` and `64bit=` (`:99`–`:108`). |
| F9 | `extent=unknown`; explicitly no size determination in G1. |
| F10 | Live discovery/header/capabilities begin/end lines, and missing terminal done. This localizes a step, not a root cause. |
| F11 | NOTE line 138's ordered before/after evidence, described below. |

F5/F7/F8/F12 are explicitly retired, not failed observations that the new probe must somehow supply. F4's interpretation is subject to the malformed PM issue above.

F11 now gives a followable sequence: photograph the completed G1 `done` line followed by `TOUCHPAD CHECK`; move a finger; photograph the later `touchpad check RECEIVED` with nonzero reports. `main.rs:1095` reprints G1 before `:1103` calls the check. `touchpad.rs:1557` prints/flushed the prompt before waiting, and `:1547`–`:1551` requires a report counter increase after its sample to return success; `:1564` prints the result. Capture promptly in the six-second interval, since success proceeds to the desktop. The NOTE correctly treats black/frozen output as failed/inconclusive and requests the feature-off control. A single photo of a static prompt no longer satisfies acceptance.

## 6. Feature-off isolation versus product exclusion

**Source-isolation PASS:** `drivers/mod.rs:63` excludes the entire module. The boot call (`main.rs:861`), summary (`:1094`), PCI read/helper cfg expansions (`pci.rs:904`–`:995`), both mapping counter hooks and all counter declarations are conditional on the feature/test features. With `xe3-probe` and its dependent test features off, these additions produce no new kernel path. Workspace host-test registration/lockfile and CI matrix changes do not themselves execute in that kernel. The NOTE's fixed-build-ID and stripped-location ELF comparison is specified at lines 88–90; I did not run it, so byte identity is not a measured result here.

**Concrete product-exclusion failure:** `kernel/Cargo.toml:452` defines `xe3-probe=[]` with no incompatibility guard anywhere in the new module/build changes. Requesting kernel features `product,xe3-probe` includes the module and boot call. NOTE line 87 explicitly says it “isn't refused with product.” `cargo xtask iso --product-kernel --features xe3-probe` also has a concrete accepted route: parser `tools/xtask/src/main.rs:13132`–`:13138`, build at `:13157`, extra-feature composition at `:9615`–`:9618`. The default product list omitting the feature does not make that combination impossible. Add an explicit compile-time incompatibility with `product` and verify the rejected combination, while keeping the authorized bring-up image path distinct. This verdict concerns the missing exclusion, not a claim that I successfully built an entire product image here.

## 7. Carried register findings

The NOTE accurately records the core relay-733 facts:

- Correct later-generation ACK `0x0dfc`, rather than legacy `0x130044` (lines 12–13, 145).
- Linux's DSMBASE access was the discrete path, not evidence for this integrated part (line 14).
- Unknown BAR extent cannot be inferred from base alignment, including safety inside page 0 (lines 15–16).
- The existing MMIO accessor can flush with a write; the existing mapper maps writable (lines 17–18, 146).
- GMD_ID, GGC and stolen-base observations are deferred, rather than replaced with undocumented device-specific config offsets (lines 20–28).

The short G3a bullet “BAR0 sized before any read past page 0” (line 147) must be read with lines 15–16: page 0 is not an exception to extent validation. It is not a complete later-rung checklist. Relay 733's media-zero ambiguity, D0 versus internal gating, DSMBASE two-dword/read-order requirements, read-only/NX/UC mapping ownership and full mapped-page extent checks still require a G3a design. No revision-2 G1 code reads those registers, so none of those unresolved later-rung requirements is silently exercised here.

## Required disposition

Keep the configuration-only scope. Before clearing this queue's full contract: reject out-of-bounds PM capability bodies, close or precisely constrain the raw-write counter bypass and check boot counts, strengthen the missing scenario assertions, and reject `product` plus `xe3-probe` at compile time. The revised ordinary path and F11 specification close the earlier MMIO and static-photo objections; they do not close these remaining failures.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 2026-12-06: EHCI E11 build narrow re-check (Relay 660, Jarvis)

**Verdict: CLOSED for both relay-654 FAILs; PASS for the requested deferred-loop coverage.**

Reviewed `claude/ot123-ehci-e11-build` at `bb7bc64e9dc21d85e78d124a5c35e0b8c9e21ceb`, range `b124cf3f4..bb7bc64e9` (one commit, four files). References below are at that head unless explicitly identified as E1. This is a narrow re-check of `Plans/RETURN-2026-12-06-ehci-e11-build-jarvis.md`, not a renewed review of every E11 requirement.

Fetched origin and read `origin/main:Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md` as requested; used relay 660's explicit branch and RETURN names. RAG health at `http://127.0.0.1:8404/health` returned connection refused; used direct source reads. Docs-only RETURN; no close-gate run or disk reclaim.

## Narrow findings

1. **FAIL 1 CLOSED: malformed capability traversal no longer confirms handoff.** `kernel/src/drivers/usb/ehci_logic.rs:891` returns `Absent` only for EECP zero or a zero next pointer, `At(offset)` for a legacy capability, and `Malformed` for a nonzero pointer below 0x40, an unaligned pointer, a repeated offset, or exhaustion of the 48-dword bound (`:887`, `:897`, `:916`). It validates each offset before indexing or reading it. `confirmed_handoff` at `:945` returns `released=false, smi_off=false` on `Malformed` (`:957`), before any config write or ownership wait; clean absence returns both true without writes (`:949`).

   The real deferred driver invokes that helper through `legacy_handoff_confirmed` at `kernel/src/drivers/usb/ehci.rs:834`, then applies `handoff_verdict` at `:653`. A scoped RMRR with either confirmation false is rejected by `kernel/src/drivers/usb/ehci_logic.rs:731`. Deferred bring-up enables only memory decode at `kernel/src/drivers/usb/ehci.rs:613`; the rejection returns before reset (`:661`) and BME grant (`:666`). Its BME was cleared and read back during defer (`kernel/src/drivers/usb/ehci_logic.rs:808`, `:826`), so this refusal leaves BME clear.

   The exact former counterexample is now a passing KAT at `tools/ehci-logic-tests/src/lib.rs:1007`: EECP `0x40`, config DWORD `0x00004002` at `0x40`, and a scoped RMRR. It asserts `Malformed`, both confirmations false, no writes, and scoped-RMRR refusal. Tests at `:1037`, `:1054`, and `:1071` also exercise invalid pointers, a two-offset cycle, clean absence, capability discovery, BIOS timeout, and stuck SMI enables. The full 48-hop bound is verified by source inspection; the supplied KATs do not explicitly construct a 48-entry chain.

2. **FAIL 2 CLOSED: E1's non-VT-d path and controlled-build `.text` are restored.** The entire `legacy_handoff` function at `kernel/src/drivers/usb/ehci.rs:793` exactly matches E1 `101f95ca1` by extracted-function comparison, including its original writes and `smi=off` output. The non-VT-d branches use E1's isolation verdict (`:344`), three-argument bring-up (`:382`, `:603`), original BME enable (`:607`), and original handoff (`:646`). The deferred adapter, state, loop, post-IOMMU entry, and confirmed handoff are VT-d gated (`:398`, `:415`, `:428`, `:479`, `:833`); raw PCI adapters require both `usb-ehci` and `vtd` (`kernel/src/drivers/pci.rs:947`, `:953`, `:959`). Pure logic helpers remain available for host tests, and scenario helpers have `neo-test` guards; the production non-VT-d build has no executable additions from them.

   Independently rebuilt E1 `101f95ca1e2d7ad670d455e5c56adf56bb0a1569` and E11 head in the same checkout directory, with the same toolchain, dev profile, feature set, and build ID. Extracted `.text` sections are byte-identical by `cmp`, each **3,261,476 bytes**, each SHA-256 **`148295941b28f2f8e29db44c4ec7afcd17683b1cb666ac59facd60fc8dc5955c`**.

   Reproduction, run from `kernel/` at each revision:

   ```sh
   NEO_BUILD_ID=101f95ca1e2d7ad670d455e5c56adf56bb0a1569 cargo build -Zjson-target-spec --features usb-ehci
   ```

   Extract with `objcopy --dump-section .text=OUTPUT ../target/x86_64-neoplutarch/debug/kernel`, then compare outputs. Holding the build ID constant matters: `kernel/build.rs:24` otherwise embeds HEAD, and the banner at `kernel/src/main.rs:663` changes. Initial default-ID builds had equal size but 308 differing `.text` bytes (E1 hash above; head `a60b733acf9180aefe72ec7718c82041791dc417d942c56e0af0962b2401a7fd`). Disassembly showed changed references to reordered banner/string data. With the same explicit build ID on both revisions, identity is reproduced. Thus the controlled comparison supports closure; arbitrary builds with distinct embedded IDs are not byte-identical.

3. **Coverage PASS: the production deferred iteration now runs through the recording fake.** `kernel/src/drivers/usb/ehci_logic.rs:858` implements `defer_all<C: ConfigSpace>`, calling `quiesce_for_defer` for each controller and reporting its outcome. Production `defer` delegates to this exact loop at `kernel/src/drivers/usb/ehci.rs:431`; its callback only finds the device, logs, records successes, and counts refusals. The passing KAT at `tools/ehci-logic-tests/src/lib.rs:890` drives EHCIs 00:1d.7 and 00:1d.6 plus UHCI 00:1d.0, checks each EHCI's COMMAND read/clear/readback sequence, two successful outcomes, and BME clear on all three functions. Existing stuck-EHCI and stuck-companion KATs also pass. This addresses the earlier helper-only loop coverage observation. The fake exercises the shared loop, not the surrounding kernel callback, MMIO implementation, or full boot-to-fence sequence; those remain source-audited here, without a hardware acceptance claim.

## Validation

- `cargo test -p ehci-logic-tests` at head: **39 passed**, no failures; doc tests passed.
- Kernel-directory `cargo check -Zjson-target-spec --features neo-test-usb-ehci-vtd` at head: **passed**, with warnings.
- Kernel-directory non-VT-d builds at E1 and head, including the fixed-build-ID comparison above: **passed**. Toolchain: `rustc 1.97.0-nightly (e8e4541ff 2026-04-15)` / `nightly-2026-04-16`.
- `git diff b124cf3f4 bb7bc64e9 --check`: **passed**.
- No implementation changes, QEMU scenario reruns, or scoped-RMRR hardware tests performed in this narrow re-check.

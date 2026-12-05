<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR171 DMA isolation state code review (Atlas)

At J.c.'s `iommu-not-driven` state, an IOMMU table exists but this kernel has no driver to use it (IVRS is unsupported here, and DMAR is unsupported when `vtd` is not built); drivers must not treat the fenced arena alone as sufficient.

Reviewed commit: `4b72a100ff865a6e5ac3cb71c013d8e49610ce34`.

## Section 488 checklist

1. **FAIL — table-only decision; malformed-table handling.** The decision also takes `vtd_built`: for the same DMAR-only tables, `vtd_built=true` yields `Remapping`, while `false` yields `NotDriven` (`kernel/src/drivers/dma_isolation_logic.rs:54-66`; the build value is passed at `kernel/src/drivers/dma_isolation.rs:29-30`). Concrete input: `Tables { dmar: true, ivrs: false }` changes state when the `vtd` build feature changes, contrary to the dispatch requirement that build flags cannot change the result. Also, ACPI discovery only checks the matching table's signature before reporting presence (`kernel/src/acpi/mod.rs:191-198`, `280-283`); it does not validate the IOMMU table's length or checksum. Concrete input: a checksum-valid XSDT with a valid FADT and a DMAR entry whose table has signature `DMAR` but a bad checksum is reported as `dmar=true`, producing `Remapping` or `iommu-not-driven` rather than `tables-unreadable`.

2. **FAIL — conditional progress-console output.** For `no-iommu`, `init` emits the notice once after the state decision (`kernel/src/drivers/dma_isolation.rs:25-49`), and `serial_println!` reaches the boot log, but its progress-console write is compiled only with `fb-progress-console` (`kernel/src/drivers/console/serial.rs:202-205`). The shipping `desktop` feature includes `dma-isolation` but not `fb-progress-console` (`kernel/Cargo.toml:249-253`). Concrete input: a no-IOMMU desktop boot without `fb-progress-console` logs the notice but does not print it in the progress console.

3. **PASS — one-time state before driver reads.** `kernel_main` calls `dma_isolation::init` before the driver-start sequence (`kernel/src/main.rs:769-779`). `DONE.swap` rejects later calls and the state is release-stored once (`kernel/src/drivers/dma_isolation.rs:19-31`); `state()` acquire-loads it (`:52-55`).

4. **PASS — scenarios and host KATs have failure paths.** The three xtask scenarios are registered and add the corresponding Intel or AMD IOMMU device (`tools/xtask/src/main.rs:8037-8059`, `17678-17684`). The boot harness compares actual state and notice with expectations and calls `debug_exit(EXIT_FAILURE)` on mismatch (`kernel/src/test_harness.rs:49839-49872`). The four host tests contain assertions for the decision table, arena/notice policy, codes, and notice text (`tools/dma-isolation-logic-tests/src/lib.rs:32-86`). This is a code-path review; I did not run the QEMU scenarios or host tests.

5. **PASS — kill-switch and USB behavior.** The new state module, ACPI request, boot init, and USB summary line are gated by `dma-isolation` (`kernel/src/drivers/mod.rs:18-23`, `kernel/src/main.rs:769-779`, `kernel/src/drivers/usb/xhci_silicon.rs:621-629`). The USB addition reports state; it does not alter USB DMA setup, which remains the fenced arena (`kernel/src/drivers/usb/xhci_silicon.rs:621-629`).

6. **PASS — nothing weakened in the reviewed diff.** The diff adds the state implementation and its feature-gated call/reporting and tests. It does not remove or relax existing guards or change USB DMA operations (`git diff 4b72a100^ 4b72a100`).

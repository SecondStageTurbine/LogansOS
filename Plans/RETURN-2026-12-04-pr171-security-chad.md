This is the security read for #171.

J.c.: `iommu-not-driven` means firmware advertises an IOMMU, but this kernel does not drive it; a driver that needs isolation must refuse DMA rather than fall back to the fenced arena alone. This PR publishes that decision but does not change driver behaviour.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #171 security read (Chad, standing in for Muse)

Reviewed head `4b72a100` on `claude/ot123-iommu-platform`. Overall verdict: **FAIL** because item 1 does not conservatively distinguish hidden or signature-corrupt IOMMU tables from genuine absence.

## 1. Absence is decided conservatively — FAIL

Root-level corruption is conservative: a missing RSDP, invalid RSDP/root checksum, bad root signature, or missing FADT makes `iommu_tables` return `None` (`kernel/src/acpi/mod.rs:114-140, 162-180, 274-280`), and `decide(None, ...)` becomes `tables-unreadable` (`kernel/src/drivers/dma_isolation_logic.rs:43-56`). Such firmware can make the kernel refuse the arena-only posture.

Hidden or signature-corrupt IOMMU tables are not conservative. After finding a valid FADT, `iommu_tables` reduces DMAR and IVRS to two independent `find_table(...).is_some()` results (`kernel/src/acpi/mod.rs:268-283`). `find_table_in` skips unreadable child entries and recognizes a child solely from its first four signature bytes; it does not distinguish a missing entry or damaged signature from genuine absence (`kernel/src/acpi/mod.rs:182-200`). `decide` maps `{ dmar: false, ivrs: false }` directly to `NoIommu` (`kernel/src/drivers/dma_isolation_logic.rs:54-71`), the only state that permits arena-only DMA (`kernel/src/drivers/dma_isolation_logic.rs:75-80`).

Concrete failing input: on a machine with working Intel VT-d, publish a checksum-valid RSDP/XSDT and valid FADT, publish no IVRS, and either omit the DMAR address from the XSDT or change the DMAR signature from `DMAR` to `DMAX`. The root and FADT pass, both lookups return false, and the kernel reports `no-iommu` and allows the arena-only posture. A body-corrupt table whose four-byte signature survives instead counts as present; depending on the signature and build it can force `iommu-not-driven` or `remapping`, because this decision point does not validate table usability. Thus bad firmware can produce `tables-unreadable`, `iommu-not-driven`, `remapping`, or, incorrectly, `no-iommu`; it is not restricted to a conservative refusal state.

## 2. State immutability and user exposure — PASS

The state storage is private, starts `Unknown`, and its only write is the release-store in `init`; `DONE.swap(true, ...)` makes every later call a no-op (`kernel/src/drivers/dma_isolation.rs:19-31`). The sole production call is in early boot, before the later driver bring-up (`kernel/src/main.rs:769-779`). Reads decode one atomic byte, while the notice API exposes only the derived boolean (`kernel/src/drivers/dma_isolation.rs:52-60`).

At this head there is no syscall or userland binding for either API. The only production consumer found is the kernel's xHCI summary, which reads `state().name()` (`kernel/src/drivers/usb/xhci_silicon.rs:621-629`); the other consumers are the test harness. A user process therefore reads no firmware table, address, or mutable health state—indeed, this PR exposes no user-process read path at all.

## 3. Notice suppression — PASS

For an enabled `dma-isolation` build, the notice predicate is exactly `Isolation::NoIommu` (`kernel/src/drivers/dma_isolation_logic.rs:82-85`). After the decision, `init` has one notice branch and no command-line, runtime, or caller-controlled suppression condition: that predicate sets the notice bit and prints the fixed text (`kernel/src/drivers/dma_isolation.rs:29-49`). The framebuffer progress console is started before the decision (`kernel/src/main.rs:740-745, 769-779`), and `serial_println!` fans the line to the UART, kernel log sink, and progress console (`kernel/src/drivers/console/serial.rs:190-205`). The compile-time kill-switch removes the whole facility, as designed; within the facility, only the decided state controls whether the notice is emitted.

Verification at `4b72a100`: `cargo test -p dma-isolation-logic-tests` passed 4/4, and `git diff --check 4b72a100^ 4b72a100` passed. The four host tests cover the already-reduced decision table, not the malformed/hidden-table input above (`tools/dma-isolation-logic-tests/src/lib.rs:32-46`).

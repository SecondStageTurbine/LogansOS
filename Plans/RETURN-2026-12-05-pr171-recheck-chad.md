This is the security read for #171.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #171 security re-check (Chad)

Reviewed head `b9ccdad43a916da6a94cd27855fb2f73256e3256` and fix range `c92db794..b9ccdad4`. Overall verdict: **FAIL** because the preliminary FADT search can dereference an out-of-width child before the new conservative child walk checks it.

## 1. Conservative child validation and PCI fallback — FAIL

The new full walk does check each yielded child address against the CPU physical-width limit, requires a 36-byte-to-1-MiB header length, and checks the checksum (`kernel/src/acpi/mod.rs:290-325`); `tables_from` turns any non-intact child into `None` (`kernel/src/drivers/dma_isolation_logic.rs:71-85`), and `decide(None, ...)` is `tables-unreadable` (`kernel/src/drivers/dma_isolation_logic.rs:102-108`). The PCI scan also detects class `08h`, subclass `06h` (`kernel/src/drivers/dma_isolation.rs:30-36`) and forces `iommu-not-driven` (`kernel/src/drivers/dma_isolation_logic.rs:107-109`).

However, `iommu_tables` first calls `find_table(..., b"FACP")` before that checked walk (`kernel/src/acpi/mod.rs:281-297`). `find_table_in` dereferences every child it visits to read its signature without a physical-width guard because this caller supplies an always-true readability predicate (`kernel/src/acpi/mod.rs:143-146, 182-198`). This violates `phys_slice`'s requirement that the physical range be valid (`kernel/src/acpi/mod.rs:72-93`) and can fault before the damaged entry becomes `Child { intact: false }`.

Concrete failing input: a checksum-valid XSDT whose first child entry is `1 << 51` on a CPU reporting 48 physical-address bits, followed by a valid FADT. The preliminary FADT search attempts to map/read the first entry; it does not reach the width check at `kernel/src/acpi/mod.rs:308-310`, so the damaged child is not guaranteed to yield `tables-unreadable`.

Retried counterexamples:

- A clean XSDT with a valid FADT but no DMAR entry now yields `no-iommu` when no IVRS or IOMMU PCI function exists (`tools/dma-isolation-logic-tests/src/lib.rs:94-105`). This is the explicitly trusted-firmware case, not damage.
- A readable DMAR whose signature is changed to `DMAX` without repairing the checksum yields `tables-unreadable`: the child checksum fails, `tables_from` returns `None`, and `decide` returns `Unreadable` (`tools/dma-isolation-logic-tests/src/lib.rs:67-81`).
- An IOMMU PCI function with class `08h`, subclass `06h` yields `iommu-not-driven` even when the tables otherwise indicate no IOMMU (`tools/dma-isolation-logic-tests/src/lib.rs:34-57`).

## 2. Trusted clean omission is stated — PASS

The design says that an intact root with no DMAR entry is indistinguishable from absence and is accepted because firmware is part of the trusted base, just as it is for every other table the kernel consumes (`kernel/src/drivers/dma_isolation_logic.rs:23-29`). The clean-omission KAT records the same rationale and expected `no-iommu` result (`tools/dma-isolation-logic-tests/src/lib.rs:94-105`).

Verification at `b9ccdad4`: `cargo test -p dma-isolation-logic-tests` passed 6/6, and `git diff --check c92db794..b9ccdad4` passed.

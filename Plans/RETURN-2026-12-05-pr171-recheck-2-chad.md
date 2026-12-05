This is the security read for #171.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #171 second security re-check (Chad)

Reviewed head `b99b033686162dbdb116b017fd6547e03c415f12` and fix range `9a6e0ee5..b99b0336`. Overall verdict: **PASS**.

## 1. One physical-width-checked walk — PASS

`iommu_tables` range-checks the root header before reading it, then checks the declared full root range before reading the root body (`kernel/src/acpi/mod.rs:286-306`). It derives every child from that checksum-valid root and checks the child's 36-byte header range before reading any child byte, then checks the declared full child range before reading its body (`kernel/src/acpi/mod.rs:310-339`). `in_phys_range` uses checked addition and accepts a range only when its exclusive end is at or below `1 << phys_bits`, so overflow and an address at the width boundary are rejected while a table ending exactly at the boundary is accepted (`kernel/src/drivers/dma_isolation_logic.rs:71-78`).

Any out-of-range child becomes non-intact; `tables_from` returns `None` for any non-intact child, and `decide(None, ...)` is `tables-unreadable` (`kernel/src/drivers/dma_isolation_logic.rs:84-98,114-121`). Thus the requested `1 << 51` child on a 48-bit CPU yields `tables-unreadable`. I also exercised a child starting exactly at `1 << 48`; it is rejected. The committed boundary KAT also covers a range crossing the boundary and a range ending exactly at it (`tools/dma-isolation-logic-tests/src/lib.rs:94-111`).

The FADT is found only while reducing those already checked, intact children. A root with no intact `FACP` returns `None`, hence `tables-unreadable` (`kernel/src/drivers/dma_isolation_logic.rs:84-98`; `tools/dma-isolation-logic-tests/src/lib.rs:114-123`).

## 2. No unchecked alternate firmware-table path — PASS

The isolation decision calls `acpi::iommu_tables` once and passes that result directly to `decide` (`kernel/src/drivers/dma_isolation.rs:28-40`). The earlier preliminary `find_table(..., b"FACP")` walk is gone; `iommu_tables` contains only the checked root/child walk above and does not call `find_table`, `find_table_in`, `read_table`, or another ACPI table reader. The additional PCI evidence is enumeration, not another firmware-table read.

Verification at `b99b0336`: `cargo test -p dma-isolation-logic-tests` passed 8/8 after adding the exact-`1 << 48` boundary assertion in a disposable review worktree; `git diff --check 9a6e0ee5..b99b0336` passed.

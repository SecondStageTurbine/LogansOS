<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 579 — iommu-not-driven isolation notice (Chad)

**Reviewed head:** `8af0c5651ea389abe5604073a1ab4f08adef7667` on `claude/ot123-isolation-notice-not-driven`. **Range:** `19fe8fc98..8af0c5651`.

## Section 579

- **PASS — Notice decision and unreadable refusal.** `Isolation::arena_only_allowed()` includes `NoIommu | NotDriven`, and `needs_notice()` delegates to that decision (`kernel/src/drivers/dma_isolation_logic.rs:143-156`). `decide(None, ...)` remains `Unreadable` (`dma_isolation_logic.rs:114-122`), and the host decision-table KAT retains that assertion (`tools/dma-isolation-logic-tests/src/lib.rs:35-44`). The notice text is accurate for both allowed states (`dma_isolation_logic.rs:192-196`).
- **PASS — Raised once by the platform before DMA drivers.** `kernel_main` calls `dma_isolation::init` before block, network, and USB initialization (`kernel/src/main.rs:769-779, 809-828`). `init` is guarded by `DONE`, stores `NOTICE_RAISED` and emits the notice only when the chosen state needs it (`kernel/src/drivers/dma_isolation.rs:28-32, 67-97`). The platform's DMAR and IVRS scenarios expect `NotDriven`, and check the notice decision (`kernel/src/test_harness.rs:50040-50056, 50075-50085`).
- **PASS — Host tests distinguish every state's notice decision.** The KAT iterates `Unknown`, `Remapping`, `NoIommu`, `NotDriven`, and `Unreadable`; its expected set explicitly includes both `NoIommu` and `NotDriven` (`tools/dma-isolation-logic-tests/src/lib.rs:147-163`). Dropping `NotDriven` from `needs_notice()` or `arena_only_allowed()` makes the equality assertion fail.
- **PASS — Scoped change; tests not weakened.** In `dma_isolation.rs`, the only code changes add the notice decision to the diagnostic and clarify what `notice_raised()` represents (`kernel/src/drivers/dma_isolation.rs:52-67, 110-115`); notice emission and one-shot behavior remain intact. The host KAT changes strengthen the expected decision to cover `NotDriven` and the notice wording (`tools/dma-isolation-logic-tests/src/lib.rs:147-190`). No test was removed or loosened in the reviewed range.

No tests were run as part of this review. The local RAG health endpoint was unavailable (`127.0.0.1:8404`); source was reviewed directly.

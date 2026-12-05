<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 554: fact-check of the AMD-Vi research (Jarvis, GPT-6.1-Sol, high)

MODEL: GPT-6.1-Sol, EFFORT: high. A cross-family check (Codex against Qwen) of a ~4,000-line research document whose
claims about a memory-protection unit will drive a kernel lane; exact register and field facts matter.

BRANCH: `codex/amd-vi-factcheck-jarvis` (`git fetch origin && git checkout -B codex/amd-vi-factcheck-jarvis origin/main`).
RETURN: `Plans/RETURN-2026-12-05-amd-vi-factcheck-jarvis.md`.

Read with:
```
git fetch origin
git show origin/main:Plans/DISPATCH-2026-12-05-relay-554-amd-vi-factcheck.md
git show origin/main:docs/RESEARCH-2026-12-05-amd-vi-FINDINGS.md
git show origin/main:Plans/DISPATCH-2026-12-05-relay-509-amd-vi-research.md   # what was asked
```

The document is Prometheus's (local Qwen) answer to relay 509: AMD-Vi as the path to close the I-14(c2) gap on AMD
machines (today they run under the fenced arena with a notice, J.c.'s 2026-12-05 iommu-not-driven rule). Eight
sections: the spec and programming surface, the smallest containment path, interrupt remapping, a trap bank, QEMU's
amd-iommu fidelity, prior art and licences, a cost ladder, and a recommendation.

Exact bytes and register values come from the raw source (the AMD IOMMU spec PDF, upstream source files fetched with
git or curl), never from a summarizing fetch. RAG is available (`http://127.0.0.1:8404/health`); if it's down, note it.

## Checklist (pass/fail per item, with the document's line and your source; a correction for every fail)

1. Every register offset, bit position and field width the document gives (MMIO registers, the device table entry,
   command and event formats, the IRTE) matches the AMD IOMMU specification. Check all of them in §1-§3; list each
   mismatch with the spec's table or section.
2. The IVRS parsing claims (block types, device entries, ranges, aliases, special devices) match the ACPI and AMD
   specs, and every trap in §4 that depends on them is real.
3. The "smallest path to containment" in §2 really contains a device: name any step it skips that would leave
   translation or DMA open (for example invalidation ordering or device-table caching).
4. §5's QEMU claims match QEMU's own `hw/i386/amd_iommu.c` at a pinned commit: what is emulated, what isn't.
5. §6's licence and last-commit claims for each project are correct (give the SHA and date you checked).
6. §7 uses cycles, dependencies and gates, not human calendar time.
7. §8's recommendation follows from the evidence, and its "what would prove it wrong" tests are real tests.
8. Anything important for an AMD-Vi lane that the document misses.

RETURN is docs-only: no close-gate run and no disk reclaim.

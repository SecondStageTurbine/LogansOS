<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 547-548: #157 audio R1A (HD Audio containment and command transport)

#157 is Seat O's (Claude-authored) HD Audio driver, rung 1A: containment and the codec command transport only, behind
the `audio-hda` feature, default off. One commit, `a0b070deb` (rebased onto main `2d1a6120`, now reading
`dma_isolation::state()` from #171 instead of a local adapter). About 5,500 lines: `kernel/src/drivers/audio/`
(`hda.rs`, `hda_logic.rs`, `admit_logic.rs`), `kernel/src/drivers/iommu/mod.rs`, `kernel/src/acpi/`, an IDT vector,
`kernel/src/test_harness.rs` (8 QEMU cells) and `tools/audio-hda-logic-tests`.

Design: `docs/THINK-2026-12-04-audio-rung0-hda-design.md`. Build dispatch: `Plans/DISPATCH-2026-12-04-seat-o-voice-audio-r1a.md`.
Admission policy (J.c., 2026-12-05, in `CLAUDE.md` I-14): remapping is admitted with the c2 proof; `no-iommu` and
`iommu-not-driven` are admitted under the fenced arena with the platform's plain notice; unreadable tables are refused.

Read everything with:
```
git fetch origin
git show origin/main:Plans/DISPATCH-2026-12-05-relays-547-548-pr157-audio-r1a.md
git show origin/main:docs/THINK-2026-12-04-audio-rung0-hda-design.md
git fetch origin pull/157/head && git show --stat a0b070deb
```

RAG (semantic code search) is available: health-check with `Invoke-RestMethod http://127.0.0.1:8404/health` (or curl
on the box). If it's down, note it in your RETURN and use direct file reads. Query e.g. 'HD Audio CORB RIRB DMA arena'.

Answer each item pass/fail with the enforcing `file:line`; give a concrete input for any fail. Push your RETURN.
It's docs-only, so no close-gate run or disk reclaim.

## Relay 547: code review (Janus, GPT-6-Luna, high)

WORKTREE: your worker folder. BRANCH: `codex/pr157-r1a-review-janus` (`git checkout -B codex/pr157-r1a-review-janus origin/main`).
RETURN: `Plans/RETURN-2026-12-05-pr157-r1a-review-janus.md`.

1. With `audio-hda` off, the kernel builds the same as main: nothing new is compiled in, no IDT vector, no PCI claim.
2. CORB/RIRB pointer handling: every read and write pointer wraps at the ring size the controller reports; no index can
   pass the ring end.
3. Every hardware wait (reset, CORB/RIRB start, codec response) has a bounded timeout and a defined failure path.
4. The MSI/IRQ handler takes no governance lock (INFLIGHT, RECENCY, ARENA, the reservation, TABLE) (I-14a).
5. Admission matches the policy above for each state, and the refusal path leaves the device with bus mastering off.
6. Teardown and the clean stop leave no DMA running and no vector installed.
7. The `dma_isolation::state()` swap: the local adapter is fully gone, and no state is read twice with different answers.
8. Host tests in `tools/audio-hda-logic-tests` cover each branch of `admit_logic.rs`; name any branch with none.
9. Prior art: the PR body carries the driver trap-mining bank for HDA (vendor spec, Linux/BSD sources) and each trap has
   a discriminator. Missing or unsupported claims fail this item.

## Relay 548: containment and security read (Depak, DeepSeek, high)

WORKTREE: your worker folder. BRANCH: `codex/pr157-r1a-security-depak` (`git checkout -B codex/pr157-r1a-security-depak origin/main`).
RETURN: `Plans/RETURN-2026-12-05-pr157-r1a-security-depak.md`.

1. Every buffer the controller can DMA to or from (CORB, RIRB, the position buffer, any BDL) comes from the fenced
   arena, and no other physical address is ever written to a DMA base register.
2. A controller that misbehaves (wrong RIRB write pointer, a response storm, a DMA fault) can't make the kernel write
   outside the RIRB, loop without bound, or starve other CPUs (I-14b).
3. Values read back from the device (pointers, counts, codec responses) are bounds-checked before use as indices.
4. Under `iommu-not-driven` and `no-iommu`, the notice is raised and nothing claims isolation the platform doesn't give.
5. Under unreadable tables, no DMA is enabled at any point, including during probe.
6. The `storm` and `dma_fault` cells really exercise those paths (they fail if the guard is removed); say how you checked.
7. Anything you'd want answered before R1B adds the playback syscalls (0x1D0-0x1D4) on top: list it as notes, not fails.

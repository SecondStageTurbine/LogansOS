<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: #157 audio R1A code review (Janus)

Reviewed commit: `a0b070deb7ae5ba52e6b37d36be1eebbd53c0320` (`origin/claude/ot126-audio-r1a`), based on `2d1a61201170528311f5e9f90d648c1d2916b365`.

The local RAG endpoint at `127.0.0.1:8404` was unavailable; review used direct source reads and the PR body. I did not run tests or builds.

1. **PASS — feature-off isolation.** The driver module and boot/init/service calls are gated by `audio-hda` (`kernel/src/drivers/mod.rs:16-17`, `kernel/src/main.rs:872-874,933-934`); the IDT descriptor, stub, and handler are also gated (`kernel/src/arch/x86_64/idt.rs:341-343,478-490,1277-1282`). PCI helpers are gated by `audio-hda` or existing features (`kernel/src/drivers/pci.rs:906-927`). The dedicated off scenario is `neo-test-audio-hda-off` (`kernel/Cargo.toml:1020-1022`). Thus an audio-disabled build does not compile or bind the HDA driver or install its IDT entry. The shared `dma-isolation` notice-policy change is separately present in `kernel/src/drivers/dma_isolation_logic.rs:141-153`.

2. **PASS — ring pointer bounds.** Software advances each pointer modulo its controller-advertised entry count (`kernel/src/drivers/audio/hda_logic.rs:466-471`); the hardware RIRB write pointer is reduced modulo that same count before use (`hda_logic.rs:503-508,536-541`). CORB writes and RIRB reads also check the computed byte range before accessing the buffer (`kernel/src/drivers/audio/hda.rs:294-317`).

3. **PASS — bounded hardware waits.** Reset, quiesce, ring start/stop and CORB reset use bounded `wait8`/`wait16`/`wait32` helpers and return named stages on timeout (`kernel/src/drivers/audio/hda_logic.rs:558-598,616-653,657-684,711-786,791-797`). Codec responses have the `VERB_DEADLINE_US` poll limit and invalidate the transport on timeout (`hda_logic.rs:482-530`).

4. **PASS — ISR lock discipline.** `handle_interrupt` uses MMIO and atomics only; it does not acquire `CTRL`, `LAST_REFUSAL`, or governance locks (`kernel/src/drivers/audio/hda.rs:867-901`). The IDT wrapper only calls it and sends EOI (`kernel/src/arch/x86_64/idt.rs:1277-1282`).

5. **PASS — admission policy and refusal state.** `admit` reads `dma_isolation::state()` once and maps unreadable/unknown states to refusal, remapping to the c2 proof, and no-IOMMU/not-driven to fenced-arena admission (`kernel/src/drivers/audio/hda.rs:374-405`). Bind clears bus mastering before probing (`hda.rs:725-729`); refusals return before the single proof-gated grant (`hda.rs:407-416,689-708,751-784`).

6. **FAIL — clean stop does not uninstall the vector.** Stop masks controller interrupts and stops DMA engines, clears bus mastering, then releases buffers (`kernel/src/drivers/audio/hda.rs:559-577,973-997`). It does not disable the PCI MSI capability configured at `hda.rs:779-783`; the feature-gated IDT handler remains installed at `kernel/src/arch/x86_64/idt.rs:341-343`. A clean-stop input therefore leaves vector `0xf7` installed/configured even though `INTCTL` is masked. The device should be MSI-disabled as part of teardown, with a defined disposition for the IDT entry.

7. **PASS — platform state source.** The local adapter is removed in this commit; `admit` reads the shared `dma_isolation::state()` once (`kernel/src/drivers/audio/hda.rs:374-405`). The IOMMU proof gathers and checks topology, unit TES, arena range, context readback, and invalidations in one path (`kernel/src/drivers/iommu/mod.rs:704-817`).

8. **FAIL — one admission branch lacks a host test.** The tests cover the `addr_width_bits == 0` refusal but do not exercise the `addr_width_bits > 63` arm of `precheck` (`kernel/src/drivers/audio/admit_logic.rs:153-155`; `tools/audio-hda-logic-tests/src/tests.rs:831-844`). Concrete missing test input: call `precheck(GOOD, true, ARENA, 64)` and expect `Err(Refusal::AddressWidth)`. Other admission pre/post-check, DRHD, RMRR, and scope-parser branches have named fixtures in `tests.rs:769-1034`.

9. **PASS — prior-art trap bank.** The PR body has a dedicated “Trap bank (design §5)” with a discriminator for each listed reset/discovery, ring-pointer/overflow, response-count, DRHD-scope, DMA, storm, wrong-function, teardown, and admission trap. Its prior-art survey names the Intel HDA specification, pinned FreeBSD controller/codec sources, ACPICA layout, and pinned QEMU behavior; the scope-appropriate claims have named tests or observable failure stages. The survey notes that the implementation seat could not fetch the Intel PDF; the design document carries the spec retrieval/hash and Linux/OpenBSD references.

Review result: items **6** and **8** fail; all other dispatched items pass by source inspection. No build or runtime claim was independently rerun.

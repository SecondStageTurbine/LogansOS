<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 513: Depak, a design read of the BE211's DMA arena and VT-d domain (#176, OT-131) (2026-12-05)

**MODEL** DeepSeek. A design read before any code; it is the containment read for the Wi-Fi driver's memory. Start
the RETURN with one line saying this is the containment read of the design.

**Read:** PR #176: `git fetch origin pull/176/head && git show FETCH_HEAD:docs/DESIGN-2026-12-05-be211-dma-arena.md`.
Background: `CLAUDE.md` I-14; `docs/ADR-045-phase-7.5-fenced-dma-arena.md`; `docs/ADR-050-phase-7.5-vtd-iommu.md`;
the graphics arena and domain pattern the design copies (OT-63 Slice 5, `docs/ADR-076-scanout-dma-fence.md` and
`kernel/src/drivers/graphics_arena.rs`); the DMA ledger in PR #172 and its review
(`Plans/RETURN-2026-12-05-pr172-be211-review-jarvis.md`, item 4: the counts are not final yet).

Items, each PASS or FAIL against the text, with a concrete input for any fail:
1. **Separation:** a third arena with its own VT-d domain keeps the Wi-Fi card from reaching anything but its own
   buffers, and keeps USB and Ethernet from reaching the Wi-Fi buffers. Name any path that crosses.
2. **The bind order** (probe verdict, arena, domain switch, fenced buffers, bus mastering, the kick) leaves no window
   in which the card can do DMA outside its domain, including after a failed step. Say what happens to the domain
   and the arena on each failure, and whether any reachable memory is returned to general use too early.
3. **Bluetooth on the same module** (`E376`) stays out of the Wi-Fi domain with bus mastering off: say whether the
   two functions can share a requester ID or an RMRR, and what then.
4. **The three new traps** (R11, an RMRR for the Wi-Fi function that would fault after the domain switch; R12, the
   function under a VT-d unit we don't drive; R13, the order-11 reservation failing from fragmentation): each has a
   discriminator, and the design says what the driver does in each case (refuse, with a named line).
5. **Size:** 8 MiB for the first rungs, against the ledger's counts and Jarvis's note that the counts are not
   reconciled. Say whether the design sizes from the right numbers, and what happens when a later rung needs more.
6. **No new invariant** is claimed. Say whether a third arena is a new cross-cutting rule or an instance of I-14.

**RETURN:** `Plans/RETURN-2026-12-05-be211-arena-design-depak.md` on `codex/be211-arena-design-depak`
(`git fetch origin && git checkout -B codex/be211-arena-design-depak origin/main`).

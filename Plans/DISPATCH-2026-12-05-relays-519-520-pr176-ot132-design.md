<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 519-520: #176, the OT-132 design (VT-d in shipped images) and the BE211 arena design revision 2 (2026-12-05)

Read the documents at the stated head, from the repo, and the code they cite. Answer each item pass or fail with the
enforcing section (and `file:line` for any code claim), and give a concrete case for any fail. Push each RETURN to
its named branch (`git fetch origin && git checkout -B <branch> origin/main`). These are design reviews: no code
exists yet for OT-132, and none is written until the note is reviewed.

- **PR / head:** #176, `98d8365d` on `claude/ot131-wifi-arena-design` (docs only).
- **Files:** `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`, `docs/DESIGN-2026-12-05-be211-dma-arena.md`.
- **The thread:** OT-132 in `docs/OPEN-THREADS.md` (the `vtd` feature is in no product image; USB comes up before
  `iommu::init` and is never fenced; `fence_connectivity()` has no production caller).
- **Decided policy, not under review:** J.c. (2026-12-05, CLAUDE.md, the I-14 section): when an IOMMU is present but
  not driven (`iommu-not-driven`), drivers run under the fenced arena alone with a plain notice, until OT-132 and the
  AMD-Vi work land; `tables-unreadable` refuses. §6 now states this rule and adds a refusing state, `RemapFailed` (a VT-d that failed to start with any unit left translating, or firmware-left TES=1; V10); review that mapping and its proof in §2.4.

## Section 519: Janus, the OT-132 design
**MODEL** GPT-6.1-Sol, **EFFORT** high. Why: it reorders DMA bring-up and turns on remapping for every device, which
is memory-isolation core.
- [ ] **Order:** `iommu::init` runs before every DMA-capable driver starts DMA, on every boot path the note names.
  Name any driver that can start DMA before its domain exists.
- [ ] **xHCI hand-over:** the BIOS handoff runs while identity-mapped; bus mastering is cleared and read back before
  the reset; the controller is fenced into its domain before bus mastering is granted again. Name any window in which
  the device can DMA to memory outside its domain, and any device state that survives the reset.
- [ ] **The isolation state** reads `remapping` only when every unit has TES = 1, and the note says what happens on a
- [ ] **`RemapFailed` vs `iommu-not-driven`** (§2.4): after a failed init every unit is disabled and GSTS re-read; the decision is the host-tested `vtd_logic::outcome`; the state is written once before any driver binds. Name any path where a device could bind while a unit still translates, or where NotDriven is reported with TES=1 anywhere.
  machine with several units where one fails.
- [ ] **Failure behaviour:** for each device class in the note, what it does when VT-d fails to start is stated and
  consistent with the I-14 rule above (arena with notice, or refuse).
- [ ] **The identity-mapped list** is complete for the Zenbook and the QEMU q35 config; the blocked-domain next step
  is coherent. Name any function missing.
- [ ] **RMRRs** are honoured for every device that has one, and the note says how an RMRR that overlaps the arena or
  governance memory is handled.
- [ ] **The Zenbook proof run** (V1–V9): each failure mode has a discriminator on a channel the Zenbook has (screen
  photos, the fb progress console; no serial), and the run never writes the internal NVMe.
- [ ] **Kill-switch:** with `vtd` off the boot is bit-for-bit the previous layer, and the note says how that's proved.
- [ ] **Concurrency:** the note covers invalidation (context/IOTLB) ordering against domain changes and against other
  CPUs, with a pitfall-bank row (`docs/concurrency-pitfalls.md`) and discriminator for each.
- [ ] The prior-art section the design needs (trap-mining for VT-d bring-up; licences and dates for anything
  borrowed) is present and its claims hold.
**RETURN:** `Plans/RETURN-2026-12-05-pr176-ot132-design-janus.md` on `codex/pr176-ot132-design-janus`.

## Section 520: Depak, re-check of your arena findings
**MODEL** DeepSeek, **EFFORT** high. Why: a narrow re-check of your own relay-513 findings.
- [ ] Each relay-513 item is answered in the revision (the note's §8 maps them). For each: pass or fail with the
  section, and say whether the answer is sound, not just present.
- [ ] Anything the revision added that opens a new containment hole (the bind order, the BDF-alias refusal, the 4 GiB
  guard, the order-14 sizing, removing the Wi-Fi sid from `connectivity_sids`).
**RETURN:** `Plans/RETURN-2026-12-05-pr176-arena-rev2-depak.md` on `codex/pr176-arena-rev2-depak`.

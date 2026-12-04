<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 440 (Jarvis): Radeon R5 driver research, OT-124 (research only, no code)

MODEL: GPT-6.1-Sol. EFFORT: high. This is a long research job across a whole GPU family. It needs careful reading of
specs and licenses, not code.

WORKTREE: your own worker folder (never another coder's, never the repo root).
BRANCH:   `codex/radeon-r5-research-jarvis` (`git fetch origin && git checkout -B codex/radeon-r5-research-jarvis origin/main`)
READ:     `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-04-relay-440-radeon-r5-research.md`

## Why
J.c. bought a Lenovo 80E3 test laptop: an AMD A8-6410 APU with Radeon R5 graphics (OT-123, Seat K). For the first
boot, the firmware framebuffer (GOP) is enough, because we draw in software. J.c. (2026-12-04) asked to start
research for a real Radeon driver now. **This relay is research only.** Its output is a findings document that a later
build is planned from. Write no driver code.

## Read first (`git show origin/main:<path>`)
- `CLAUDE.md`: these sections:
  - "Unfamiliar features: survey open source before writing from scratch";
  - driver trap-mining;
  - I-14 fault containment;
  - the byte-oracle rule;
  - "No human-labor time estimates".
- `docs/ADR-030-phase-6-accelerator-driver-class-substrate.md`, `docs/ADR-032-phase-6-intel-gen9-gpu-compute-driver.md`,
  `docs/ADR-077-gpu-p1-compute-service.md`. These cover how our Intel GPU driver and the compute service are shaped.
  The Radeon work should fit the same class.
- `kernel/src/drivers/accel/` and `kernel/src/drivers/iommu/`.
- `docs/OPEN-THREADS.md`, rows OT-123 and OT-124.

## Checklist: answer each item in the findings document, with sources
1. **Identify the GPU exactly.**
   - Give the PCI vendor and device ID(s) for the A8-6410's Radeon R5.
   - Name the GPU generation, its codename and its display-engine version.
   - Say which Linux driver binds it by default (`radeon` or `amdgpu`) and why.
   - Take IDs from raw sources (PCI ID lists, driver ID tables fetched with `curl`/`git`), never from a summarizing
     fetch.
2. **Find the public documentation.**
   - List every AMD document that covers this generation: the ISA guide, register references, the
     programming guides AMD published for this family, and the family 16h BKDG for the APU side.
   - Give each one's URL, version and what it covers.
   - Say what is **not** documented publicly, so we know where we depend on reading other drivers.
3. **Survey the prior art.** Make one table row per candidate:
   - **Candidates:**
     - Mesa (radeonsi, the ACO compiler, the winsys);
     - LLVM's AMDGPU backend;
     - Linux `radeon`/`amdgpu`, and the register headers they include;
     - FreeBSD's drm-kmod;
     - Haiku's `radeon_hd` driver;
     - any Rust GPU or AtomBIOS projects;
     - coreboot.
   - **Each row gives:**
     - the license, checked per file where a project mixes licenses (much of Linux `drivers/gpu/drm/amd` carries
       MIT-style text; check, don't assume);
     - the last commit date and SHA;
     - whether it's alive, archived or abandoned;
     - how it fits our kernel;
     - what we would take: code, design, or nothing.
   - **License rule:** GPL code is read for principle only and never copied.
4. **Firmware.** List the microcode or firmware blobs this GPU needs, and for which engines (graphics/compute command
   processor, SDMA, RLC, power management, video).
   - Give their source (for example `linux-firmware`) and their license text.
   - Say which capabilities work without any blob.
   - This is the decision J.c. will have to make, so state it plainly: what we can do blob-free, and what needs
     redistributing AMD's binaries.
5. **AtomBIOS.** Say whether display setup (mode setting) needs the video BIOS's AtomBIOS tables and command
   interpreter, how big that interpreter is in the prior art, and whether we can keep the firmware-set mode and avoid
   it.
6. **Memory and DMA.**
   - How VRAM works on this APU (carved out of system RAM), and how GART/page tables work for this generation.
   - Whether this platform has an AMD IOMMU, and what that means for I-14(c). Our IOMMU code is Intel VT-d only today.
7. **The capability ladder.** Lay out the rungs from "identify the device and read its registers" up to accelerated
   2D, compute dispatch and 3D. For each rung give:
   - what it delivers;
   - what it depends on;
   - whether it needs firmware;
   - how many uncertain build-and-test cycles it likely takes (no calendar or person-time estimates);
   - how it could be gated: QEMU has no Radeon, so say which parts can be tested on the host and which only on the
     laptop.
8. **The trap bank seed.** List the documented field traps for this GPU family, each with how we'd detect it: hangs,
   ring timeouts, power-gating, display corruption, firmware load order.
9. **Fit with our Intel GPU work.** Say what carries over unchanged from the ADR-030 accelerator class and the Intel
   driver, what needs a new abstraction, and whether one shared design for the two families is worth it.
10. **A recommendation**, covering:
    - the first rung worth building;
    - what it gives users on this laptop over the firmware framebuffer;
    - the decisions J.c. needs to make (firmware licensing first).

## Rules
- Exact values (IDs, register offsets, firmware names) come from raw files fetched with `curl` or `git`. Cite the URL
  and commit for each.
- The repo is public: no personal details, addresses or hostnames. Don't commit vendor binaries or large copied
  headers. Cite them, and copy only the specific values you rely on.
- No human-labor time estimates. Use dependencies, build-and-test cycles and uncertainty instead.

## RETURN
Push `docs/RESEARCH-2026-12-04-radeon-r5-gcn-FINDINGS.md` (first line `<!-- SPDX-License-Identifier: CC-BY-4.0 -->`)
on branch `codex/radeon-r5-research-jarvis`. Put a one-paragraph summary at the top: the ID, the generation, the
first recommended rung, and the firmware decision. The PM banks it.

RAG (semantic code search) is available for this project. Use it for conceptual "where is X done?" questions; grep
still wins for exact symbols. Health-check first: `Invoke-RestMethod http://127.0.0.1:8404/health`. If it's down, note
that in your RETURN and use direct file reads. The PL manages the RAG. Example query:
`$body=@{query='accelerator driver class GPU ring submission'; top_k=5}|ConvertTo-Json; Invoke-RestMethod -Uri http://127.0.0.1:8404/search -Method POST -Body $body -ContentType "application/json"`

**Disk reclaim:** this relay is docs only, so `cargo clean` isn't needed. Keep your folder.

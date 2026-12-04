<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 474 (Jarvis): Arthur on a discrete NVIDIA card, research (OT-130, research only, no code)

MODEL: GPT-6.1-Sol. EFFORT: high. A research job across a very large driver, its licences and our inference path.

WORKTREE: your own worker folder (never another coder's, never the repo root).
BRANCH:   `codex/nvidia-compute-research-jarvis` (`git fetch origin && git checkout -B codex/nvidia-compute-research-jarvis origin/main`)
READ:     `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-04-relay-474-nvidia-compute-research.md`

## Why
J.c. (2026-12-04): what we have now is small because of the machines we test on, *"but when someone installs this
on a regular computer with a good graphics card, like a 5090, then Arthur would be a way more capable agent."*
He wants that to be true. Today it isn't: we have no NVIDIA driver, so on such a machine Arthur runs on the CPU.
Seat N (OT-128) covers the graphics hardware we own (Intel Gen9, the Zenbook's Xe2, the Lenovo's Radeon). This
thread asks what it would take to run Arthur's model on a current NVIDIA card, and whether there is a cheaper
first step.

## Deliver
`docs/RESEARCH-2026-12-04-nvidia-compute-FINDINGS.md`, first line `<!-- SPDX-License-Identifier: CC-BY-4.0 -->`.
Mark every claim as read in the source, taken from a summary, or unverified.

### 1. What is open, exactly
- NVIDIA's published kernel modules (`open-gpu-kernel-modules`): licence (per file where it differs), last commit
  date and SHA, which card generations they support, and what they contain: device bring-up, memory management,
  the GSP firmware interface, the unified-memory driver. Say what is **not** there.
- The GSP firmware: where it comes from, its redistribution terms, how it is loaded and what talks to it (the RPC
  protocol and its stability across driver versions).
- The userspace compute stack: what is proprietary (CUDA and its libraries) and what open alternatives reach the
  hardware: Nouveau and the NVK Vulkan driver in Mesa, the Rust `nova` driver work in Linux, and their state for
  compute on the newest generation. Licences and dates for each.
- Our own rule for AMD firmware (`CLAUDE.md`: pinned upstream commit and hash, licence shipped, never
  disassembled, only behind the driver's feature) and whether NVIDIA's firmware terms allow the same.

### 2. The smallest path to a matrix multiply on the card
Our GPU service today is a compute queue, not a graphics API (`docs/ADR-077-gpu-p1-compute-service.md`,
`kernel/src/drivers/accel/`). Describe, in dependency order, what a from-scratch driver needs before it can run
one compute kernel on a 50-series card: PCI and BAR setup, power-on, loading the firmware, the RPC channel, memory
and address-space setup, a channel, submitting work, and how compute code is expressed for the card (what
instruction set or intermediate form, and who compiles it). For each step give the best open reference to read
for the principle. GPL code is read, never copied.

### 3. What it buys Arthur
- Memory and throughput of the current card generations, and what model sizes each holds at the quantisations we
  use (`docs/THINK-2026-11-08-arthur-quantization-choice.md`).
- Tokens per second we could expect for the models Seat L and Seat N are weighing, from published measurements on
  comparable stacks, with the source of each number. Compare with a fast modern CPU with plenty of memory, since
  that needs no new driver.

### 4. Alternatives worth weighing first
- A larger model on the CPU of a capable machine, with the AVX2 and AVX-512 or AVX-VNNI paths: how far it gets.
- Discrete cards with fully open stacks and documentation (AMD's recent Radeon generations, Intel Arc): how much
  less work each is than NVIDIA, and what they hold.
- Whether a Vulkan-compute route would serve several vendors at once, and what that would cost us to host.

### 5. Containment
A discrete card is a device with its own firmware and direct memory access. State what I-14 requires of this
driver (`CLAUDE.md`, including J.c.'s rule of 2026-12-04 for a machine with no IOMMU), and whether the card's
memory model lets us fence it under the IOMMU.

### 6. A ladder and its cost
Rungs in dependency order, each with its gate (a card can't be emulated in QEMU, so say what is host-testable,
what needs hardware, and which hardware), expected build-gate-diagnose cycles and the uncertainty. No calendar or
person-time estimates. Say plainly if this is a many-cycle, high-uncertainty program, and what the first rung
would prove.

### 7. Recommendation
Which path gives the owner a more capable Arthur soonest, and which is right in the long run, with what would
prove each recommendation wrong. The PM takes the recommendation and reports it; anything that needs a purchase
is J.c.'s decision.

## Rules
Research only: no code, no dependency changes. No names or personal details. No model identifiers in the document.
Exact figures come from the raw source.

## RETURN
Commit the findings on your branch, push, and reply with the commit SHA.

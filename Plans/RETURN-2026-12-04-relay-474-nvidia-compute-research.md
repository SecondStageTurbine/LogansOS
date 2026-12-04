<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 474, OT-130 NVIDIA compute research

[R] Branch: `codex/nvidia-compute-research-jarvis`. Worktree: assigned `workers/jarvis` worker directory. Dispatch: `Plans/DISPATCH-2026-12-04-relay-474-nvidia-compute-research.md` on `origin/main`. Initial research base: `e9357c33e168f5aaaa2d82d78f18b3bd2ed302ae`.

[R] Delivered: [`docs/RESEARCH-2026-12-04-nvidia-compute-FINDINGS.md`](../docs/RESEARCH-2026-12-04-nvidia-compute-FINDINGS.md). All seven dispatch topics are covered, with claim provenance marked read, summary or unverified. The dispatch names the findings file but supplies no separate RETURN filename; this conventional relay-matched RETURN accompanies it as requested.

[U] Recommendation: larger CPU model, optimized integer dots and batched prefill first. Continue the owned-hardware accelerator lane. Native NVIDIA support is a version-pinned, many-cycle hardware program; investigate one consumer Blackwell target before promising inference. Consider a multi-vendor Vulkan runtime after one complete adapter proves its hosting and authority cost. Purchases remain the owner's decision.

[R] The findings distinguish open host code from proprietary firmware/CUDA; record per-file licence exceptions; inspect Blackwell FSP/FMC/GSP boot and versioned RPC; give raw firmware SHA-256 examples without adding blobs; compare memory and published inference measurements; apply all three IOMMU-policy cases; and propose a dependency-ordered ladder with diagnostic gates and uncertain cycle counts.

[R] Prior-art survey, checked 2026-12-04; complete source links and per-file qualifications are in findings §1 and §4:

| Reference | Licence | Observed latest commit/date | Use |
|---|---|---|---|
| NVIDIA published kernel modules | Individual-file MIT default; GPL-only, OpenIB/BSD, BSD and LLVM-exception exceptions listed | `f6913565e860631c94879f463d0f3e0a7e7da9e2`, 2026-12-02 | RM, memory, firmware protocol and channels; no code imported |
| Linux Nouveau subtree | Inspected entry/GSP files MIT; Linux dependencies per-file | `9a3415a159e7615a7043280ccc4ac310199df697`, 2026-11-27 | Device/firmware principle |
| Linux Nova-Core subtree | Inspected Rust GPL-2.0 | `3e3404c52370595e37eb5b942df169884f38a124`, 2026-10-06 | Boot/queue principle only |
| Mesa mirror, NVK/NAK, RADV/ANV | Inspected files MIT; overall per-file | `e29e7ce473e41c27519f9ff39380473c6d3d9868`, 2026-12-04 | Compiler and dispatch design |
| linux-firmware | NVIDIA binary redistribution terms, `LICENCE.nvidia` | `f567178d07c4873df35be4c7ae6bf2f3d289e860`, 2026-12-04 | Raw byte/hash and redistribution inspection |
| llama.cpp | MIT | `8b8de44c287ae2390adbb7a6d7e251f514602c43`, 2026-12-04 | Published benchmark reports and quantization layout |
| Intel graphics compiler | Root MIT; dependencies separately audited | `619881d503a8ae547ef8c49e5f763788eebfeed7`, 2026-12-04 | Alternative compiler reference |

[R] Validation: SPDX first lines, all seven findings sections, local Markdown targets, absence of personal/model identifiers in document text, firmware hashes against directly fetched upstream bytes, published Vulkan figures against raw API bodies, and `git diff --check`. Self-inspected the staged scope: exactly the findings and this RETURN; no source, dependencies, firmware, tests, guards, budgets or timeouts changed.

[R] CI applicability: documentation-only research. `.github/workflows/ci.yml` ignores `docs/**`, `Plans/**` and Markdown for routine CI and runs branch QEMU only by manual dispatch. No kernel build, QEMU/hardware run or CI-green result is claimed. The implementation close-gate is not a research measurement.

[R] Limitations: no hardware was used and no new inference benchmark was run. Published results are attributed rather than claimed as our backend's speed. No verified matched NVK/Blackwell benchmark covers every candidate. Firmware redistribution analysis is conditional, not shipping approval. The semantic-search health endpoint at `127.0.0.1:8404` refused connection; direct file reads were used. A pre-existing unrelated untracked cache directory was left untouched.

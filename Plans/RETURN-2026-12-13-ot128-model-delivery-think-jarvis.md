<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 831 — OT-128 model delivery THINK

Reviewed `backup/ot128-model-delivery-think` at `ace296e2f`, as dispatched. This is a design read; no code was
changed. The semantic search service was unavailable, so I used direct source reads. I did not
run a build, QEMU, or tests.

## Checklist

1. **PASS — §0, §1, §9 decision 1.** One CPU weights build per model/quantization is sound: C1 selects the scalar,
   AVX2, or AVX-VNNI implementation at runtime over the same Q8_0 bytes. The VNNI path is gated by runtime feature
   census and the self-check (`kernel/src/ai/ops/qk_matmul.rs:310-315,1088-1106,1447-1462`). The C1 implementation
   explicitly says it is byte-identical to the per-column path. No separate weights copy per CPU ISA is needed.

2. **FAIL — §2, §8 D1.** The filter design names the right constraints: engine availability, resident-memory fit,
   CPU-feature subset, and model-volume space; it then ranks only surviving candidates. The feature subset rule is
   explicit in `tier-core` (`userland/tier-core/src/lib.rs:43-58,151-164`), and its proposal distinguishes
   `NeedsMeasurement` from `Ready` (`:125-137,166-198`). However, the unchanged `resolve` has an explicit-pin path
   which runs a present, fitting candidate without consulting a measurement (`userland/tier-core/src/lib.rs:255-287`,
   especially 280-285). Therefore “ready only by measurement” is preserved for Auto proposals, but is bypassable by
   a tier pin unless the design explicitly defines that owner override as permitted. Also, T0c freezes usable GPU
   memory, not a per-family capability map; a nonzero aggregate cannot by itself prove that a particular
   `gpu:<family>` passed its oracle if multiple GPU families are supported. D1 must use family-keyed oracle/memory
   facts (or state a single-family invariant) before that filter can be relied on.

3. **PASS, with a publication rule to make explicit — §3, §4 steps 3–4, §8 D2.** A staging pathname outside the
   admitted pin set is not loadable; promoting partial bytes to a pinned final name still fails the expected BLAKE3
   unless they are the admitted content. Existing NeoFS loading checks the hash before reading and rechecks the
   same generation after reading (`kernel/src/neofs_model.rs:38-40,83-95,97-115`; syscall path
   `kernel/src/arch/x86_64/syscall.rs:3733-3758`). This refuses a torn in-place rewrite during the read. The THINK
   also says to keep the old build until the new one has passed checks and run. The implementation contract should
   make final publication an atomic replacement of a complete file and retain generation-specific open handles;
   never truncate or rewrite the admitted final object in place. Then a concurrent load sees a complete old or new
   generation, or refuses it, rather than admitting partial bytes.

4. **FAIL — §4 steps 1–4, §9 decision 2.** The trust chain is the right one: rung 2a signs the artifact's SHA-512;
   kernel admission verifies that digest and binds the same bytes' NeoFS BLAKE3 once; every later load checks that
   BLAKE3. The manifest really has a `Model` artifact kind with name, length, and SHA-512
   (`userland/signed-manifest-core/src/release.rs` at `c5edbbf3b`, lines 47-55, 70-76, 156-164). The admission
   description never says to compare the actual file length with the signed artifact length. That comparison must
   be part of admission because selection and the owner's size confirmation rely on the length too. After
   admission, bytes can still be changed on disk; this is a gap in time, but not an integrity bypass: a subsequent
   load rejects changed content by BLAKE3, and an in-flight read rejects a changed generation at `recheck`. The
   digest pair must be computed over one immutable NeoFS generation and the pair persisted atomically with the
   admitted catalog state. **No unsigned interim before rung 2b is the right call.**

5. **PASS — §0, §6, §8 D4.** A GPU build requires the family driver to pass its logit oracle on that machine (G6),
   the preceding hardware rungs (G2–G5) to be proven there, a measured CPU-layout-versus-GPU-layout decision, and
   measured per-machine speed before `ready`. These prerequisites are stated. The G6 oracle is the offer gate; a
   synthetic host KAT is not treated as real-hardware readiness.

6. **PASS, with a date-format note — §5.** The stated licence split is consistent with the cited source locations:
   inference-snaps documentation uses CC-BY-SA-3.0 while its shared CLI, example snap, and `lscompute` are GPL-3.0;
   Ollama, GGUF/ggml, and llama.cpp are MIT. The listed commit ids exist. The Ollama `0befa6e` and llama.cpp
   `6790357` commit timestamps are 2026-12-13 in UTC, corresponding to 2026-12-12 in Pacific time; label the
   timezone so the table's date basis is clear. The THINK expressly limits GPL sources to principle-only reading
   and says no code was borrowed; nothing in this design indicates GPL implementation material was taken.

7. **FAIL — §7.** The one-command install, engine classes, offline operation, and status mappings are fair as a
   description of the stated docs. The local application API gap is correctly flagged. “Runs sandboxed” is not
   fairly mapped to a model object in the kernel: signature/pin integrity controls which bytes load, but do not
   sandbox inference execution. This row should remain a gap until an actual isolation boundary is designed and
   demonstrated; pinned files alone do not establish it.

8. **PASS, with the caveats above — §8 D0–D4 and §9 decisions 1–5.** I agree with the sequence: define signed model
   metadata (D0), host selector KATs (D1), signed kernel admission (D2), brokered fetch/media copy (D3), and GPU
   delivery only after G6 (D4). The companion record's signed encoding needs to be settled at D0. I agree with the
   five recommendations: one CPU build per model/quantization; kernel verification and binding; no unsigned
   delivery before 2b; GPU delivery only after G6 and measurement; and model-volume storage with external staging.
   Decision 5 must publish whole generations atomically, and decision 2 must check the manifest length. None of the
   recommendations relaxes the signed-admission or fail-closed integrity invariant. The measurement bypass is the
   existing explicit-pin behavior called out in item 2, not a new relaxation stated by these recommendations; make
   the intended override policy explicit.

No tests or builds were run. No throwaway checkout or worktree was created, and nothing was removed.

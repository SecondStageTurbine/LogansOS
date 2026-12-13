<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 851 — OT-128 model delivery THINK re-read

Reviewed `docs/THINK-2026-12-13-ot128-model-delivery.md` at `c6167ef77` on `backup/ot128-model-delivery-think` (revision 2), as dispatched. This is a design review; no implementation, build, QEMU run, or test was performed.

| Item | Verdict | Check and reference |
|---|---|---|
| 1. Earlier pass: one CPU build per model and quantization | **CLOSED (PASS stands)** | §0 lines 24–27 and §1 lines 48–56 preserve the byte-identical CPU layout rationale and limit separate builds to different quantizations or layouts. |
| 2. Ready state, owner pin, GPU table | **CLOSED** | §2 lines 63–92. Auto `ready` requires a measurement stored with current frozen facts; stale measurements are discarded when facts change. An unmeasured build can only be a proposal. The explicit pin bypass remains subject to engine, memory, features, and presence filters; it never becomes ready or enters auto choice, and first use measures it. GPU eligibility checks the matching family row with oracle result and memory; absent that table, no GPU build is offered. This closes the speed bypass while keeping the owner-selected slow-build exception bounded. |
| 3. Publication, switching, open handles | **CLOSED** | §3 lines 107–120. Final names are immutable, each update receives a sequence-qualified distinct name, and rename refuses replacement. The pin-set entry is the single kernel switch. A load resolves one entry, so it can select the old or new version, not a partially published file. The old version is retained through the swap until no handles hold it; open handles and the load recheck preserve generation integrity. A crash between rename and binding leaves an unbound file, which §4 step 4 refuses to load. |
| 4. Admission-to-load integrity | **CLOSED** | §4 lines 141–165. Admission counts bytes and computes SHA-512 and BLAKE3 in one pass over a recorded generation, rechecks it, and verifies signed length and SHA-512 before rename. The resulting name, length, BLAKE3, and sequence binding is stored kernel-private beside the trust record. At load, the bound BLAKE3 is checked over the generation read and rechecked after reading. A write in the interval after admission's generation recheck cannot cause different bytes to be accepted at load: the binding still requires the original BLAKE3, so a changed file fails closed. This can make a build damaged/unavailable, but does not create a byte substitution path. |
| 5. Earlier pass: GPU dependency | **CLOSED (PASS stands)** | §6 lines 198–214 retains the G6 family oracle, prerequisite rungs, layout decision, and measured-speed gate. |
| 6. Earlier pass: prior-art licences and dates | **CLOSED (PASS stands)** | §5 lines 178–194 retains project licenses and UTC last-commit dates, and states that no code is borrowed. |
| 7. Ubuntu comparison | **CLOSED** | §7 lines 216–244 gives a gap for each comparison row. It explicitly says nothing in this design confines inference; integrity is not isolation, and it names the missing local application API and absent endpoint. This is a fair comparison to the cited inference-snaps docs, with scope and roadmap limitation stated. |
| 8. Earlier pass: rungs and decisions | **CLOSED (PASS stands)** | §8–9 retain the staged dependency/oracle plan and recommendation table; D2 now includes length validation and publication. |

No uncertainty that changes these verdicts. No semantic-search query was needed for this targeted document and its explicit references.

Removed: no throwaway checkout, worktree, or build output was created for this relay, so nothing was removed.

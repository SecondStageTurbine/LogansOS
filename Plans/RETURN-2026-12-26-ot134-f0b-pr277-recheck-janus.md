<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1074 — PR #277, OT-134 F0b — janus

**Clear to land for this narrow kernel re-check.** Relay 1072 items 7 and 11 are closed. No new kernel blocker found. The requested arithmetic equivalence needs a precise qualification: it holds for every address with a region the kernel can publish, not for every arbitrary pair of `u64` arguments. The latter assertion is false; the concrete boundary input and the enforcing region invariant are below.

Reviewed exactly `00e034b76..1bb047ed2a98574d66c4a1c074ffdce6763db013` on Seat Q's `claude/ot134-f0b-fatal-reporter`; fetched tip matched the named head. Read the standing dispatch, queue line 1074 and relay 1072's RETURN. Implementation scope was `kernel/fatal/`, `kernel/src/`, `kernel/Cargo.toml`; read the runner, XSAVE script and pitfall changes only as evidence for the explicitly requested checks. References below are at `1bb047ed2` unless identified otherwise. RETURN branch starts at fetched `origin/main`, `105c6fdb62f554f631f27850ba7d2e4121d161db`, with only this file changed.

Semantic search was unavailable; used direct source reads.

## 1. Reservation, acceptance and commit — CLOSED (old item 7)

`kernel/fatal/src/slots.rs:48` now distinguishes UNLOGGED=0, RESERVED=1 and LOGGED_DONE=2. `reserve_unlogged` acquire-loads READY before the exclusive UNLOGGED→RESERVED CAS and payload read (`:201`–`:209`). READY publication remains release and the payload stays immutable (`:148`–`:167`); no new WRITING read was introduced. `commit_logged` increments TAKEN only on RESERVED→LOGGED_DONE (`:217`); refusal changes RESERVED→UNLOGGED without incrementing TAKEN (`:228`). `logged` requires LOGGED_DONE (`:238`).

I searched all reservation/commit/release callers. The sole production caller is `kernel/src/log/block_sink.rs:1196`: format into its own bounded stack buffer, append newline, offer once, commit only on true, otherwise release and stop (`:1197`–`:1213`). `line_into` bounds every output byte (`kernel/fatal/src/report.rs:305`); the reader supplies 223 bytes of its 224-byte buffer, so the newline remains in bounds. No ordinary return bypasses commit/release. The deliberately breaking `fatal-slot-log-drops` control is the explicit exception to acceptance (`block_sink.rs:1203`), not product behavior.

Checked interleaving: A reserves READY; B cannot reserve it while A formats/offers. If refused, A releases and B can retry. If accepted, the whole line is already staged before A commits; B cannot select it either before or after that commit. A later flush before the commit also cannot allow a second reservation. A reader halted between reservation and completion can leave RESERVED forever, including after successful staging but before commit; that is the stated non-returning-reader limit (`slots.rs:198`). No additional permanent-reservation path found in normal execution. Acceptance remains enqueue acceptance, not a promise against subsequent device failure or global machine-fatal shutdown.

## 2. Whole-line staging API — CLOSED

`kernel/src/log/block_sink.rs:1125` checks closed/IN_FLUSH, tries SINK once, rejects absent sink, tries inner once, rejects degraded or insufficient staging room, then performs one complete slice copy and publishes the new staged length (`:1126`–`:1149`). Every refusal precedes that copy; insufficient room merely sets FLUSH_PENDING. It never calls formatting, flushing, device admission or device I/O and has no retry/wait loop. Both locks use the existing outer-SINK→inner order.

An active sink flush either trips IN_FLUSH or prevents acquisition of the locks held by that flush; a flush starting after the initial IN_FLUSH load cannot race the copy through those same locks (`block_sink.rs:322`, `:345`, `:1258`, `:1271`). The bounded copy itself runs while holding both. Ordinary `write_fmt`'s body is exactly unchanged from `00e034b76`; the old staged writer at `:1087` is unchanged too. Other callers retain their prior drop/format/flush behavior.

## 3. Offer after pending flush — CLOSED

`kernel/src/log/block_sink.rs:1234` offers, calls `flush_pending_staged`, then offers again at `:1242`. All helper guards have been dropped when it returns (`:1248`–`:1281`); no sink lock is held across either offer. Each offer uses only try-locks and staging, with no call back into `flush_pending`. Thus the second offer introduces neither reverse lock order nor recursive I/O. If room became available, that offer stages the line and sets FLUSH_PENDING for a subsequent call; this is intentionally not a second immediate flush.

## 4. Refusal, competing drains and disk oracle — CLOSED (old item 11)

The guest forces an outer-lock refusal (`kernel/src/test_harness.rs:26180`), requires zero accepted and nonzero refused, and verifies the slot remains unlogged (`:26181`–`:26189`). It then runs two spawned drainers plus the current thread, 2,000 drains each, waits for both completion counters, drains once more, requires logged and accepted==1, and explicitly flushes (`:26195`–`:26235`). The counters surround actual acceptance results in `kernel/src/log/block_sink.rs:1204`, rather than merely observing selection.

The runner's `tools/xtask/src/main.rs:25416` builds the expected line from the NMI transcript's CPU/vector/rip/rsp/link_rip; it counts both any line prefix for slot 1 and the complete expected newline-terminated line in the disk bytes, requiring exactly one of each. Its positive-scenario hook reads the sink disk and calls that oracle at `:28908`. The host test at `:35531` rejects missing, duplicate, different-frame and truncated copies. These source assertions close the old logged-bit/free-space false pass.

`fatal-slot-log-drops` is declared at `kernel/Cargo.toml:932` and short-circuits acceptance while committing LOGGED (`block_sink.rs:1203`). Its acceptance counters remain zero by design (`:1205`). It bypasses the preliminary refusal assertions and eventually reaches `reason=nmi_record_not_accepted` at `test_harness.rs:26229`, as stated. `fatal-slot-log-off` still reaches `nmi_record_not_logged`. The F0a test branch remains separate at `:26239`. I did not execute either guest/control; these are source-established outcomes, not reproduced runtime results. The three drainers establish competition; they do not guarantee simultaneous instruction execution on three CPUs.

## 5. Inference guard arithmetic — CLOSED for kernel inputs; universal-pair claim is false

`kernel/src/mm/inference_stack_logic.rs:81` replaces address additions with offsets and wrapping subtraction. Let L=65,536, H=L+SIZE=327,680, N=H+4,096=331,776. For region r with r+N representable, and any address a: r==0 yields None in both; a<r cannot hit either old interval and is rejected directly; otherwise d=a-r is exact. The old low interval is equivalent to d<L, and the old high interval to H<=d<H+4,096, exactly the new tests. At d=L the low guard ends; at d=H the high guard begins; at d=N it ends. This proves agreement for every address, including 0 and MAX, for every such region, rather than only the sampled boundaries.

The kernel enforces that domain: `kernel/src/mm/inference_stack.rs:130` rejects any region whose checked r+REGION_LEN overflows, and only a chosen, mapped region is release-published into REGION (`:82`, `:107`). REGION starts at zero (`:67`). Thus every region the product classifier can load satisfies the proof's precondition. The new path also removes the arithmetic panic edges before the report in `kernel/src/arch/x86_64/idt.rs:1274`.

**Concrete counterexample to literal all-`u64` equivalence:** r=MAX-10, a=MAX. New `guard_hit` returns Low at `inference_stack_logic.rs:90`; the old `region + GUARD_LOW` at `:108` overflows with overflow checks enabled. With wrapping additions instead, old returns None, also different. This is an input, not a concurrency failure; the published-region invariant excludes it. The added host test intentionally asks the new function to return Low for this pair (`tools/module-reclaim-logic-tests/src/lib.rs:615`), so that test must not be cited as proving unrestricted equivalence. No product change is required for this excluded input. Any description saying "every input" should specify every address with a valid/nonwrapping published region.

The kill switch selects `guard_hit_by_address` at `inference_stack.rs:165`–`:167`; its body is exactly the old classifier body, including the additions, not the new arithmetic under another name.

## 6. This round's two kill-switch changes — CLOSED by source

The guard choice above restores F0a's form. With `fatal-report-via-panic`, both fatal-record offers in `kernel/src/log/block_sink.rs:1230` and `:1238` compile out. `flush_pending` retains its initial closed check and calls only `flush_pending_staged`, marked inline(always) under the switch (`:1247`). I compared the helper from its FLUSH_PENDING check onward with exact F0a `2b9ba422a`'s `flush_pending` tail: identical text. The wrapper supplies the unchanged closed check. No extra offer, changed lock, changed flag ordering or second flush remains under the switch. This establishes behavior/source restoration for these changes; I did not reproduce emitted-function or image equality.

## 7. Product XSAVE controls — CLOSED for the remaining property

Evidence outside kernel scope: `scripts/ci/product-xsave-boot.sh:115` now requires the named #GP header, vector 13 with error 0, link_rip diagnostics, closing unrecorded line, and the same CPUID-model application condition. It rejects a panic banner beside that record (`:118`). The old control required a panic banner, named #GP(0), link_rip and the same model condition. For the retained property—trusting understated EBX causes a diagnosed terminal #GP(0)—the replacement is at least as strong: explicit vector/error and report-completion evidence replace the obsolete panic-route witness. The witness side additionally rejects any fatal record (`:98`). The product trap reporter supplying these fields is unchanged in this range.

This remains a set of transcript substring checks, not an oracle for every frame field's value, readable framebuffer pixels, an XSAVE fault instruction address, or the final halt instruction. Those were not established by the old checks either. The script does not dynamically support the F0a kill-switch transcript in this new branch; that is distinct from restoration of the kernel's behavior requested in item 6.

## 8. Effect on other relay-1072 passes — CLOSED; no reversal

The complete kernel diff contains only the slot protocol, sink staging/drain, guard classifier/selector, one control declaration and the NMI scenario changes reviewed above.

- **Old 1–3 (closed crate/profile, marks, identity/early window):** none of their implementation changed. The new reservation methods are ordinary-context readers, outside the terminal reporter's closed call graph. Package settings, entry marks, CPU lookup and early ownership remain as reviewed.
- **Old 4 (publication/nesting):** READY/release and immutable payload protocol are unchanged (`kernel/fatal/src/slots.rs:148`–`:176`); new durable reader preserves acquire-READY before read (`:204`).
- **Old 5–6 (claim/walks/exit and non-claiming NMI):** reporter, claim and entry code are unchanged. Reservation neither takes the output claim nor makes the NMI call the ordinary sink.
- **Old 8–10 (framebuffer, canary, ordinary panic walks):** no changes to those implementations; no new delivery/serialization guarantee beyond their stated limits.
- **Old 12 (terminal flush rule):** reader retains its terminal/machine-fatal cut (`kernel/src/log/block_sink.rs:1193`), and extracted pending-flush helper retains the terminal cut before sink locks (`:1255`). No terminal flush route added.
- **Old 13 (kill switch):** this round's changes pass the specific source comparisons in item 6. The earlier source-restoration qualification remains; no byte-equality claim made.
- **Old 14 (governance/prior art):** no fatal-root lock acquisition added; the new staging locks are ordinary-context only, non-waiting, in the existing order. CP-131 and the design's previously reviewed prior-art section remain present. Updated `docs/concurrency-pitfalls.md:5438` accurately describes reserve/accept/release and the non-returning-reader limit; `:5450` corrects the earlier byte-equality wording. I checked the changed claims, not a fresh upstream survey.

## Validation and disposition

Ran fetch/exact-revision/source/diff checks, all reader-call-site searches, and `git diff --check` over the specified kernel range. Ran a Python source-body comparison: old classifier equals retained kill-switch classifier; F0a pending-flush tail equals extracted helper; ordinary `write_fmt` equals the pre-range body. Ran 110,051 arithmetic model comparisons over valid-region boundary cases plus deterministic random regions/addresses, including the highest nonwrapping region. All passed; the mathematical domain proof is in item 5. These are model/source checks, not compiled Rust tests.

No build, Cargo tests, fatal stack-depth gate, QEMU scenario/control, XSAVE boot job, full suite, close gate or ELF comparison was run for this relay. QEMU was unavailable. Relay 1072's earlier runs remain earlier evidence, not runs of this revision. Runner/script assertions described here were inspected, not executed; no seat runtime results are claimed as mine.

No kernel change required before landing from this seat. Preserve the valid-region qualification in any equivalence claim; do not report equality for arbitrary wrapping region bases. The acceptance-to-device interval and a reader halted while holding a reservation retain their explicitly stated limits.

Cleanup: no throwaway checkout/worktree, temporary file or build output was created for this relay; nothing required removal. The worker folder and unrelated artifacts were left alone.

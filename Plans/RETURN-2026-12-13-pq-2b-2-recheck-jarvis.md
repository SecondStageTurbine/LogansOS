<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 924 — rung 2b.2 narrow re-check

Reviewer: jarvis. Date: 2026-12-13. **Overall: OPEN.** The original trial/committed-anchor sequence is
closed, and the hash order and walk controls are fixed. Two obligations remain open: the boot-result hash
used to mint `Running` is caller-mutable, and two admitted test cases still never reach good.

Reviewed `claude/ot129-pq-2b-2` at exactly `4e4cd98f39906c295a1ce3ec2bf2971459470cb4`, range
`5772b7f92..4e4cd98f3`, reading `2901e7601` and `4e4cd98f3` as one change. The fetched branch tip equals
that endpoint. Controlling plan: section 20 of `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` at
`0a335c6ea`. Read relay 909's RETURN from `codex/ot129-2b2-admission-jarvis`. Code/test references below
are at the reviewed endpoint. No implementation changes were made.

1. **Items 4 and 8 — OPEN on the constructor guarantee; CLOSED on the original admission sequence.**
   `Host.running` is mandatory (`userland/signed-manifest-core/src/admit.rs:177`). `Running` has private
   fields at `:314`; the sole struct construction is `BootRoot::running` at `:330`. No Default, decoding,
   conversion, or other constructor exists; Clone copies an existing value. `BootableRelease` also has
   private fields (`userland/signed-manifest-core/src/verify.rs:274`) and its sole construction follows
   the passed verifier at `:334`.

   However, the hash tying the boot-root result to its slot is **public and writable**
   (`userland/signed-manifest-core/src/admit.rs:303`), while `running` trusts that field at `:332`.
   The private `slot` prevents a struct literal, but does not protect the slot/hash association.
   Concrete distinguishing sequence: start with the two-good-slot fixture used at
   `tools/signed-manifest-tests/src/admit.rs:399`, with distinct A and B manifests; obtain both passed
   boot checks and A's boot-root result. If A's exposed hash is changed to B's checked hash before
   pairing the results, the constructor accepts B's boot check and labels the resulting value A.
   The required same-slot rejection is therefore not enforced by the API. The existing cross-pair test
   at `:406` checks only unmodified results. This is a source-level constructor-contract finding;
   current-record hash matching still rejects a value whose hash disagrees with the current A entry.
   Keep the constructor's slot/hash provenance private, exposing read-only accessors, and cover that
   encapsulation requirement. A caller should not be able to edit the evidence the constructor trusts.

   The original running-state checks themselves are closed: `admit.rs:235` requires the current slot to
   be good with the same hash; `:242` rejects a target equal to the running slot; `:246` requires both
   anchor versions to equal the running slot's recorded anchor. `boot_root` reports admission off for
   placed/trial at `:379`. The named regression is
   `a_release_on_trial_admits_nothing_whatever_its_anchor` (`tools/signed-manifest-tests/src/admit.rs:338`).
   It admits `rel(7,0,3,1)` from fresh B into A with no rotations, reaches trial A, and checks both targets
   produce `Off::RunningNotGood` at `:361`. It marks A good at `:375`, reuses the same `running_a`, rejects
   A with `TargetIsRunning`, and admits into B at `:381`. The old B running value against replaced B is
   refused at `:386`. These checks pass. The stale-value protection is effective for an unchanged boot
   token; the stronger claim that callers cannot edit its constructor evidence remains open above.

2. **Item 3 — CLOSED.** SHA-512 comparison precedes `require_stack`, decoding and all signature/policy
   work (`userland/signed-manifest-core/src/verify.rs:303`, `:307`). The three named tests pass:
   `manifest_hash_mismatch_refused` (`tools/signed-manifest-tests/src/admit.rs:895`),
   `kernel_root_not_the_compiled_anchor_refused` (`:974`), and
   `the_boot_check_hashes_before_it_looks_at_the_stack` (`:943`). The last checks junk plus wrong hash
   plus no stack returns `NotTheAdmittedManifest`, and correct hash plus no stack returns `StackTooSmall`
   (`:964`, `:967`). The other tests retain validly signed replacement-manifest and compiled-anchor coverage.

3. **Item 6 — CLOSED for the added negative cases and walk; OPEN for every admission reaching good.**
   Product alone with the correct platform is refused at `tools/signed-manifest-tests/src/admit.rs:1026`.
   Placed and trial boot-root results are both checked at `:826`, including pending roots and admission off.
   A chain damaged at rotation 4 with valid rotation 5 still present returns root 3 and admission off at
   `:744`. The actual walk invokes `follow` (`userland/signed-manifest-core/src/admit.rs:126`), whose
   first ordinary failure returns immediately at `:152`, while a stack shortage returns its own error
   at `:151`. The counting test at `tools/signed-manifest-tests/src/admit.rs:763` proves exact call counts
   for success, first/middle failure, and stack shortage. These tests pass; continuing after failure is
   no longer defended as equivalent to the required immediate stop.

   The positive-path helper at `tools/signed-manifest-tests/src/admit.rs:162` does carry its admissions
   through placing, placed, trial and good (`:153`), with `step` invoking `check_step`, record checking
   and encode/decode checking (`tools/signed-manifest-tests/src/trust.rs:115`). The named original trial
   regression also completes its manually managed admission at `admit.rs:375`.
   But two direct successful calls bypass that helper and never finish: `admit.rs:702` admits the
   root-5 release and ends after checking the placed-slot refusal at `:713`; `:795` admits another root-5
   release and checks placed/trial boot roots through `:856`, without marking it good. Concrete missing
   sequences are those existing successful admissions followed by their returned placing and placed
   records, trial A and good A at epoch 1, each through `step`. The first currently omits even applying
   both returned records through `step`. Thus the report's claim that every success uses one helper is
   false. This is a test-completion gap, not evidence that those records cannot reach good.

4. **New consequence — CLOSED: unreachable `NoGoodSlot` loses no record protection.**
   A successful `admit` has already established its running slot is good (`admit.rs:235`) and its target
   differs (`:242`). With exactly A/B slots, that good running slot is necessarily the target's other
   slot. It therefore implies the guard at `userland/signed-manifest-core/src/trust.rs:544`.
   The record still executes that guard through the dry run at `admit.rs:279`; it has not been deleted
   or weakened. Direct record tests still exercise `NoGoodSlot` on placing, placed, trial and the sole
   good-slot replacement (`tools/signed-manifest-tests/src/trust.rs:634`). This logical redundancy holds
   independently of the constructor-contract issue: admission still requires an actual current good slot.

5. **Surviving epoch-floor mutation — CLOSED, equivalent for admission acceptance.**
   `Record::check` requires the floor to equal the committed tip epoch
   (`userland/signed-manifest-core/src/trust.rs:507`); record versions cannot decrease epochs (`:410`).
   Admission requires a complete committed walk (`admit.rs:249`), then advances only through authenticated
   rotations (`:261`), whose epochs cannot decrease (`verify.rs:131`). Thus the root used by the release
   verifier is never below the record floor. Replacing only the epoch-floor handoff at `admit.rs:268`
   with zero cannot change its verdict at `verify.rs:214`. The explicit handoff should remain. This is
   an invariant argument; I did not independently rerun the seat's 26 mutations or reproduce a bypass.

Standing prior-art check: section 20.6 at the controlling plan explicitly inherits the earlier surveys;
the dated source/licence tables remain at `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md:25` and
`docs/THINK-2026-12-07-ot129-2b1-trust-record.md:289`, including their stated access/freshness limits.
This narrow range adds no primitive, borrowed source, driver, shared-state concurrency or kernel caller.
The implementation still uses the surveyed consecutive authenticated root steps and floors committed at good;
this re-check makes no new claim of upstream freshness and does not repeat relay 909's external-source audit.

Validation: `cargo test -p signed-manifest-tests` passed all 84 tests (24 admission tests), with zero
failures and zero doc tests; `git diff --check
5772b7f92 4e4cd98f3` passed. RAG health was unavailable; used direct reads. No QEMU, kernel/image build,
stack probe, clippy, neo-sign tests, close gate or CI was run. The seat's mutation/clippy/fmt counts are
its reported results, not independently executed results of this relay. Only this RETURN is committed.

Cleanup: after the initial RETURN push, ran `cargo clean` in `.relay-924-review` (300.3 MiB removed), removed that clean detached worktree, and ran `git worktree prune`; no unrelated files or outside-worker build output were removed.

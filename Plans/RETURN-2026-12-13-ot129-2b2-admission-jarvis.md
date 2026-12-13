<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 909 — OT-129 rung 2b.2 admission review

Reviewer: jarvis. Date: 2026-12-13. **Overall: FAIL.** The running-release state is not enforced,
the boot hash is not literally the first check required by section 20, and the tests do not detect every
non-equivalent gate removal. The signature AND, key separation, sequence rules and root-chain checks have
not been weakened in this range.

Reviewed `claude/ot129-pq-2b-2` at exactly `5772b7f92cc1f0611a90e330068a9205fc3e58b8`, range
`b0c748794..5772b7f92`. The base is its ancestor. The controlling plan is
`docs/THINK-2026-12-06-ot129-2b-signed-admission.md` **section 20 at `a0c1fa6cc`**, not merely the
earlier sections cited by the seat. Implementation and test line numbers below are at the reviewed commit;
plan line numbers are at that plan commit. No changes were made to the reviewed branch.

1. **PASS — `admit`'s specified gate flow, section 20.2.**
   `userland/signed-manifest-core/src/admit.rs:206` refuses the switch first, then absence of a record at
   `:209`. The walk at `:93` verifies the compiled anchor, rejects below-base and unreached versions, compares
   the entire stored root object with the anchor at `:123`, and verifies only the rotations above it. Admission
   demands a complete committed walk at `:210`. The update count is bounded at `:216` before checking any
   update rotation, then `:223` uses `TrustedRoot::advance_all`. Each step authenticates both root pairs and
   requires exactly the next version (`userland/signed-manifest-core/src/verify.rs:124`, `:131`, `:145`).
   Record key version, sequence and epoch floors feed the unchanged release verifier at `admit.rs:225`.
   Its policy checks follow signatures (`verify.rs:208`, `:214`, `:221`, `:227`, `:230`); device and confirmed
   expiry follow those. Finally `admit.rs:241` and `:244` dry-run `placing` and `placed`, returning both records
   at `:247`. The record enforces the incoming anchor's lower bound and another good slot at
   `trust.rs:539`, the post-base-movement cap at `:585`, and reached root/key/sequence at `:598` and `:610`.
   I checked replay at and below the floor, lower/wrong epoch, fork, skipped/reversed rotations, nine rotations,
   and the accumulated cap under a pinned base through the passing tests. Work follows section 20.2's order;
   the initial anchor/committed-chain work is bounded and uses trusted compiled bytes. The broader running-state
   requirement is the separate failure in item 4.

2. **PASS — root selection and damaged-prefix recovery, sections 20.3 and 4.6.**
   `userland/signed-manifest-core/src/admit.rs:286` returns the verified anchor with unknown floor/hash and
   admission off when there is no record. `:294` refuses empty/placing slots. `:297` selects committed rotations
   for good and committed-plus-pending for placed/trial; `:301` refuses a good slot claiming a pending-only
   anchor. `:99`, `:109`, `:123` implement below-base, not-reached and fork refusals. `:127` stops at the first
   failed rotation and retains exactly the root before it; `:308` preserves the record's epoch floor and slot
   manifest hash and reports damage. The original damaged-chain test proves root 3 → 4, failure at 5, root 4
   returned (`tools/signed-manifest-tests/src/admit.rs:572`). A compiled anchor at 5 need not reverify the
   damaged transition below itself (`:589`), as the plan requires. Item 4 covers the trial admission flag.

3. **FAIL — literal hash-first order in section 20.4 (minor contract mismatch).**
   `userland/signed-manifest-core/src/verify.rs:296` calls `require_stack` before the hash comparison at `:297`.
   The controlling plan at `:928` says the hash precedes anything else. Concrete input: an already-established
   trusted root 3; object `b"junk"`; expected manifest hash `[0; 64]`; matching product/platform; epoch floor 1;
   compiled anchor version 3; `StackBounds::from_lowest_address(usize::MAX)`. The review control expected
   `NotTheAdmittedManifest` and obtained `StackTooSmall`. This is a cheap resource precondition, not an
   authentication bypass, and follows the older crate-wide documentation (`lib.rs:21`); nevertheless it differs
   from the PM's controlling order. Reconcile that order explicitly rather than claiming exact conformance.
   All content checks otherwise pass review: hash before decode, role/key, both signatures, epoch, product and
   platform, signed manifest anchor versus compiled version (`verify.rs:297`, `:300`, `:307`, `:313`, `:315`,
   `:320`, `:323`). `Boot` at `:260` has no sequence or clock, neither is consulted, and the private-field
   `BootableRelease` at `:274` is distinct from `VerifiedRelease` and `Admission` with no conversion supplied.

4. **FAIL — admission while the running release is not good (P2).**
   An explicit off switch always refuses (`userland/signed-manifest-core/src/admit.rs:206`), as do no record
   and a damaged committed walk. But `Off::RunningOnTrial` at `:115` tests only whether the **anchor version**
   is pending-only. A trial release can use a committed anchor. `Host` at `:153` has no running-slot identity
   or running-release state, so the function cannot establish that this release is good. `boot_root` knows
   the requested slot's state but sets its admission flag only from chain damage at `:312`.

   Concrete, valid sequence, using the existing test fixtures: start with `fresh()` (B good, sequence 5,
   root/anchor 3); admit `rel(7, 0, 3, 1)` into A with no rotations; take the returned placed record through
   `trial(A)` and run A. `boot_root(root_object(3), Some(&trial), A, st())` returns
   `admission_off == None`. Then `admit(host(root_object(3), &trial), update(rel(8, 0, 3, 1), [], A), st())`
   returns **Ok**, allowing placement over the running trial release. B is good, so the other-slot rule does
   not prevent this. I ran this sequence: the control printed `replacement admitted=true` and failed the
   expected `RunningOnTrial` assertion. Pending-only anchors are covered; trial releases generally are not.
   The report's assertion that such a release's anchor must be pending is false. Enforcing the broader rule
   requires trustworthy running-slot/state context, not that anchor-version inference alone.

5. **PASS — stack shortage is an error, not damaged-chain recovery.**
   `userland/signed-manifest-core/src/admit.rs:130` returns
   `Refused::Object(Error::StackTooSmall)` before the catch-all damage arm at `:131`. The initial anchor's
   errors also propagate at `:96`; update-rotation errors propagate at `:224`. I inspected those paths.
   The new tests do not exercise the distinct rotation-walk shortage arm; removing it survives them
   (item 6). This pass is code inspection, not a kernel-stack measurement.

6. **FAIL — mutation coverage and section 20.5's test obligations (P2); both reported equivalence arguments
   are valid for the admission/root result.**
   All 20 new tests pass, but they do not detect every non-equivalent removal. At
   `userland/signed-manifest-core/src/verify.rs:320`, remove **only** the product comparison, retaining the
   platform comparison. All 20 still pass. Concrete distinguishing input: take the installed sequence-5,
   epoch-1, anchor-3 manifest; set product to `otheros`, retain the correct platform and release pair, sign it
   with that pair, and supply its own SHA-512, floor 1 and compiled anchor 3. Original code returns
   `WrongDevice`; the mutant returns Ok. My added product control passes on the original and fails on this
   mutant. The existing boot gate test checks only platform (`tools/signed-manifest-tests/src/admit.rs:812`).
   Removing the special walk `StackTooSmall` arm also survives all 20, despite changing item 5's required result.
   The slot-state test never calls `boot_root` for a trial record (`:598`), and the trial-anchor test covers
   only a new pending anchor (`:554`). The hash/stack ordering control in item 3 is absent too.

   Section 20.5 at plan `:954` also requires **every** admitted case to pass the returned records through
   `check_step` and good. The helper does so (`tools/signed-manifest-tests/src/admit.rs:93`), but some successes
   only assert Ok or inspect fields, for example `:168`, `:335`, `:359`, `:422`, `:453`. This is a test
   obligation gap, not evidence those particular records are invalid.

   The epoch-floor mutant is equivalent here: a constructible/decoded `Record` requires its floor to equal
   the committed tip epoch (`trust.rs:507`); versions/epochs are nondecreasing (`:408`); `admit` requires a
   complete authenticated walk before reaching the manifest and rotations cannot lower that epoch
   (`verify.rs:131`). Thus zeroing only `Device.policy_epoch` in `admit` cannot admit another release.
   Keep the explicit floor handoff and standalone verifier tests.

   Removing only the walk's `break` is also equivalent **for the returned root and admission verdict**, while
   doing unnecessary bounded public-key work: after failure at version N, the root stays N−1; later stored
   rotations name N+1 or above because `Record::versions` enforces consecutiveness (`trust.rs:408`), so none
   can advance that root (`verify.rs:131`). `complete` stays false. It is not equivalent in cost or the
   literal requirement to stop immediately; keep the break. The original damage fixture corrupts the last
   rotation (`tools/signed-manifest-tests/src/admit.rs:521`), so that fixture alone never exercises continuing
   into a subsequent rotation. I independently ran both reported equivalent mutations; both survived.

   My independent mutation run used the original 20-test subset, restoring source between changes:
   **19 controls: 15 caught, 4 survived**. Caught: switch, damaged-chain admission, fork, below-base,
   update rotations, sequence handoff, good-slot use of pending roots, boot damage flag, boot hash,
   boot key, boot signatures, boot epoch, boot device, boot compiled-anchor equality, and the early update
   rotation cap. Survived: admit epoch-floor handoff, continuing the walk, boot product alone, and the
   walk's distinct stack-shortage arm. The first two have the equivalence arguments above; the latter two
   are coverage gaps. I did not have the seat's exact fifteen mutation patches; these are independently
   reconstructed and expanded controls, not a claim to have rerun an archived seat harness.

7. **PASS — public verification inputs, errors and cost.**
   There are **no secret inputs in these three verification/admission paths**; public keys are public,
   and signatures, manifest bytes, record state, device labels, floors and confirmed time are not secrets.
   Signing seeds used by host fixtures are outside these paths. Distinct errors at `admit.rs:62` and
   `verify.rs:297` reveal public failure categories, not a secret-dependent oracle. The inherited
   `verify.rs:32`–`:55` computes both signature results and combines them with AND, reporting one
   `BadSignature`; it does not identify the failing algorithm. Subsequent policy failures follow authentication.
   Runtime varies with public lengths, rotations and public verification failures; no new check's cost depends
   on secret data. This is source review, not a constant-time machine-code claim or a fresh primitive audit.

8. **FAIL — reviewer choices, because the first is not implemented generally.**
   The report actually has four bullets at
   `Plans/RETURN-2026-12-13-seat-q-pq-2b-2-admission.md:42`, `:44`, `:47`, `:49`.
   The first fails on the concrete no-rotation root-3 trial-A sequence in item 4: admission succeeds before A
   is good. The two-cap choice is sound: `admit.rs:216` bounds update rotation work before it starts;
   `trust.rs:585` applies the exact retained-chain-plus-pending cap after `placing` may move the base.
   The stack-error choice is sound in the implementation (`admit.rs:130`), with the coverage gap noted above.
   The additional anchor-copy choice is sound for boot: `verify.rs:323` compares the signed manifest with
   the supplied compiled anchor, and `boot_root` does not use the slot's recorded anchor as boot authority.
   The record's anchor copy still serves its structural/base rules, as intended.

9. **PASS — scope, omissions and standing rules, sections 20.1, 20.6, 20.7.**
   The diff changes no kernel code, dependency pin, byte layout or primitive. `lib.rs:28` retains `no_std`
   and `forbid(unsafe_code)`. The functions read no disk, settings or clock; confirmed time is an input.
   The seat explicitly says the stack probe was not rebuilt (report `:56`), defers the image feature-off
   byte comparison to first kernel linkage (`:98`), and leaves kernel callers/artifact read-back to later
   rungs (`:103`). The dependency-isolation test passed (`tools/signed-manifest-tests/src/inventory.rs:144`).
   These are appropriate omissions for section 20; no kernel stack or image assurance is claimed here.

   Prior art is inherited, as section 20.6 at plan `:962` requires; there is no new source or borrowed code.
   The dated licence/source table is in `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md:25` and the record
   note's `docs/THINK-2026-12-07-ot129-2b1-trust-record.md:289`, with its explicit historical freshness/access
   limitations. I checked the relevant principles against primary sources on 2026-12-13:
   [TUF 1.0.37, dated 2026-10-08, section 5.3](https://theupdateframework.github.io/specification/latest/#update-root)
   requires consecutive roots authenticated by old and new thresholds; the
   [AVB README at `db0f2e554a6ac4ca86e2e42f60f45ca22e018448`](https://android.googlesource.com/platform/external/avb/+/db0f2e554a6ac4ca86e2e42f60f45ca22e018448/README.md#Updating-Stored-Rollback-Indexes)
   supports advancing floors only from successful slots in the Android A/B policy it describes. It also
   documents another policy permitting rollback; this is precedent for the chosen policy, not a universal
   AVB rule or evidence for resetting image sequences across key changes. Section 19's qualification remains
   appropriate. No driver/concurrency pitfall bank is newly required for these pure functions.

Validation I ran: fetched origin and read the standing dispatch and relay 909 queue line; inspected the exact
range and controlling plan; `cargo test -p signed-manifest-tests -p neo-sign` (**80 + 9 passed**);
`cargo clippy -p signed-manifest-core -p signed-manifest-tests -p neo-sign --all-targets -- -D warnings`
(passed); `git diff --check b0c748794..5772b7f92`; the temporary review controls described in items 3, 4, 6;
and the mutations summarized above. Clippy passed again after restoring the reviewed source. Direct
`rustfmt --edition 2024 --check` passed on every changed Rust file. `cargo fmt --all --check` could not run
because the nested review worktree makes a vendored crate resolve the surrounding workspace incorrectly;
that invocation is not a formatting pass. The original 20-test subset was rerun after restoring all mutations.

The RAG health check was unavailable; direct file reads were used. I did not run QEMU, a kernel/image build,
the stack probe, a target-stack measurement, a close gate, or CI. Temporary test/source edits were confined to
the detached review worktree and restored; only this RETURN is committed on the RETURN branch from `origin/main`.

Cleanup: after the first RETURN push, ran `cargo clean` in `.relay909-review` (545.5 MiB removed), deleted its 22 review-created controls/script/log files, removed that detached worktree, and ran `git worktree prune`; no unrelated files were removed.

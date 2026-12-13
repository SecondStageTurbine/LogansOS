<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 847, anti-rollback sequence-floor reset (Jarvis)

Reviewed `claude/ot129-pq-2b-1`, exactly `bd59f17f6..5eb2d5a25`: code `4d3bbc990`, then the layout note and Seat Q's RETURN. Read section 19 and the amended section 4 at plan commit `c64b8d3dd` on `claude/ot129-pq-2b-think`, against my relay-824 section 6 (`Plans/RETURN-2026-12-07-ot129-2b1-recheck-jarvis.md:113`). This RETURN starts from `origin/main` at `ea2b57d5a` on `codex/ot129-floor-reset-jarvis`.

**Result: the reset implementation passes; item 6 FAILS for a negative-test coverage regression.** No production floor-reset bypass found. Restore the isolated rule-6 reader negative and correct the report's claim about the two rung-2a tests. Items 1–5 and 7–9 pass within this host-only rung's scope. The policy-epoch decision remains open for J.c.

Semantic search was unavailable; used direct file reads and exact-symbol searches.

## 1. Ordering, reset authority and timing — PASS

`userland/signed-manifest-core/src/trust.rs:392` resolves key versions from the stored base/chain/pending roots. `userland/signed-manifest-core/src/trust.rs:680` compares the committed key before and after appending pending rotations. Only a strict rise replaces `good_sequence` with this trial release's sequence; otherwise `good` takes the maximum. `placing`, `placed` and `trial` leave the floor unchanged (`trust.rs:534`, `trust.rs:562`, `trust.rs:636`). This is ordering by (release key version, sequence), assuming the caller authenticates the chain and release as documented at `trust.rs:8` and `trust.rs:922`.

`tools/signed-manifest-tests/src/trust.rs:962` separately exercises all four non-authorisers: a valid root-pair-only rotation leaves the release-key version unchanged and rejects sequence 1; an old pair claiming version 2 fails under either root; a compiled anchor alone changes no floor and cannot make an old-root release admissible; pending rotations leave the floor through placed/trial and disappear on abandonment. `userland/signed-manifest-core/src/verify.rs:128` binds a pair change to a version rise; `verify.rs:201` binds the manifest to that exact authorised pair/version. The existing signature negatives at `tools/signed-manifest-tests/src/tests.rs:588` still run.

## 2. The three required changes — PASS

Admission is domain-scoped at `userland/signed-manifest-core/src/trust.rs:605` and `userland/signed-manifest-core/src/verify.rs:224`. Rule 5 resolves each slot's admitted root at `trust.rs:486`: an old-domain good slot is retained without comparing its number to the new domain; a current-domain good slot stays at or below its floor; a new-domain candidate need only have a nonzero sequence. The crossing release must have `min_installed_sequence == 0` (`verify.rs:234`); same-domain prerequisites still apply (`verify.rs:231`). Zero sequences remain malformed (`userland/signed-manifest-core/src/release.rs:229`) and are independently refused by the record (`trust.rs:574`).

The seat's recovery test at `tools/signed-manifest-tests/src/trust.rs:858` passes: old floor `u64::MAX-1`, key 2 sequence 1 admitted/placed/trialled with the old floor, then good at (2,1), with the old slot unchanged. It rejects a crossing prerequisite of 3, rejects equal sequence 1 afterward, accepts sequence 2, and still enforces same-domain prerequisites. My additional signed-object probe took the actual verified manifest fields and SHA-512 into the record, in both A-to-B and B-to-A directions; both passed and retained the old entry exactly. `Device` documents that both installed values come from the record (`verify.rs:163`); the CLI now requires `--installed-key-version` (`tools/neo-sign/src/main.rs:481`).

## 3. Step rule 2 and no second reset — PASS

`userland/signed-manifest-core/src/trust.rs:925` requires generation +1, nondecreasing policy epoch and committed key, and a nondecreasing sequence floor while the key is unchanged. Every key rise must satisfy `crossed_at_good` (`trust.rs:953`): nonempty old pending list, exact old-chain-plus-pending bytes as the new chain, no new pending rotations, identical base, trial-to-good with identical admitted entry, identical other slot, and floor equal to the newly good release's nonzero sequence. This checks structure; signature authenticity remains a precondition.

`tools/signed-manifest-tests/src/trust.rs:1159` rejects the wrong floor, changes to either manifest entry, a placed-to-good jump, same-key floor decline and key-version decline. `tools/signed-manifest-tests/src/trust.rs:1063` advances key 2 to sequence 4 and refuses its original sequence-1 release, both alone and with its already-used rotation. I ran both tests.

## 4. Old key at the largest sequence after commit — PASS

`tools/signed-manifest-tests/src/trust.rs:917` signs key 1's sequence `u64::MAX` at epoch 2, eliminating an incidental epoch refusal. After commit to key 2 it gets `UntrustedReleaseKey` under root 2 (`userland/signed-manifest-core/src/verify.rs:202`), `Rollback` under root 1 where the signatures are valid (`verify.rs:224`), and `Refusal::Rollback` from `Record::placed` (`userland/signed-manifest-core/src/trust.rs:609`). I ran this test; none of these paths admits the larger old-domain number.

## 5. The two additional narrowings — PASS; keep both

The stored-root rule at `userland/signed-manifest-core/src/trust.rs:407` rejects a lower release-key version anywhere in chain or pending history. This mirrors the authenticated rule already at `userland/signed-manifest-core/src/verify.rs:133`; it excludes no chain `advance` could legitimately authenticate. My probe signed a root-3 rotation reverting key version 2 to 1: the verifier returned `RootChain`, and a resealed record containing it returned `Inconsistent`.

`userland/signed-manifest-core/src/trust.rs:613`, reinforced by rule 5 at `trust.rs:493`, requires the incoming release's domain to equal the domain the offered rotations reach. Otherwise old-key sequence `u64::MAX` plus the genuine key-2 rotation could carry an old-domain number into the new domain at good. My probe confirms that offer is refused with `RootNotReached`. It also confirms the legitimate boundary: a release admitted under root 1 can accompany a root-only rotation to root 2 when both name key version 1, and complete trial/good. The restriction is equality of key domains, not equality of root versions. A release under an intermediate key that the offered chain subsequently retires is correctly refused; stop the offered chain at that key or supply a release under the final key.

## 6. Changed expectations and negative-test strength — FAIL (test coverage only)

The moved sequence negative is correct: `tools/signed-manifest-tests/src/trust.rs:354` accepts the cross-domain fixture at floor 7, then uses a same-key chain to accept floor 6 and reject floor 7 for a placed sequence 7 (`trust.rs:359`). This preserves the intended within-domain check. The rung-2a edits retain the original key and anchor refusals. However, two qualifications prevent an unqualified pass:

**Finding: restore the no-good-slot negative's isolation** (`tools/signed-manifest-tests/src/trust.rs:346`; new enforcing predicate at `userland/signed-manifest-core/src/trust.rs:493`). The unchanged fixture now has pending key version 2. Its purported rule-6-only negative makes slot A placed under root/key 1 at sequence 6, while B is placed under root/key 2 at sequence 7. A therefore also violates the new rule 5, which requires every candidate to use the pending tip's key version. The positive control at `trust.rs:352` makes A good and removes both violations at once; it does not establish isolation.

Concrete control: delete only the reader's `!self.slots.iter().any(Slot::is_good)` predicate at `userland/signed-manifest-core/src/trust.rs:500`. The existing `a_record_that_breaks_a_rule_is_not_read` still passes; in fact, all 59 existing manifest tests pass with that predicate removed. A correctly isolated negative instead starts with same-key root 1/key 1, A good at sequence 5, floor 5; place B at sequence 7 under root 2 that still names key 1; reseal after making A placed at sequence 6. Both candidates now satisfy rule 5, but neither is good. Production refuses it; the mutant accepts it. My temporary isolated test passed on production and failed on this mutant. Move the no-good-slot negative and its positive control onto this same-key fixture as well. The production rule at `trust.rs:500` remains intact; this finding concerns the regression's detectability.

**Report correction:** `tools/signed-manifest-tests/src/tests.rs:487` explicitly asserts the crossing release with prerequisite 3 is refused, then uses 0. The second test, `tests.rs:559`, only changes its fixture to 0; it does not add that refusal assertion. `Plans/RETURN-2026-12-07-seat-q-pq-2b-1-trust-record.md:162` overstates this as both tests asserting it. Coverage of the crossing prerequisite exists in the first test and at `tools/signed-manifest-tests/src/trust.rs:874`, so this discrepancy alone is a note, not a verifier failure.

## 7. Byte layout and independent reconstruction — PASS

No serializer/deserializer layout changed (`userland/signed-manifest-core/src/trust.rs:695`, `trust.rs:737`). The new test is `tools/signed-manifest-tests/src/trust.rs:1134`; the note is `docs/THINK-2026-12-07-ot129-2b1-trust-record.md:184`.

I independently built a fresh 30,409-byte array from literal offsets, without using `hand_laid`, the record encoder, or its offset constants to construct it: header 40, two 88-byte slots, root at 216 of length 10,043, rotation at 10,259 of length 20,086, SHA-512 at 30,345. Inserted the existing independent fixture's root objects. At generation 3: floor at 24 and A sequence at 56 are `fe ff ff ff ff ff ff ff`; B sequence at 144 is `01 00 00 00 00 00 00 00`; A good, B placed, chain count 0, pending count 1, epoch 1. Encoder equality and decoder equality both passed. Checksum:

`559a21bc1b4ad37eeaa40731e85258b92714286ba550bc4bc68226ecceac048408f3a5966615a2057423b3a2ffa28411a7712fd30ec21ec99d382734a7648e04`

I also independently rebuilt the good record: generation 5, floor 1, epoch 2, B state good, chain count 1, pending count 0; A and the root-object bytes untouched. Both equalities passed. Checksum:

`915dcf1aec8e168c6b2b56c76fe332aa8e53b5eb846aa00438c5849d103f91bc662b1a500fbdbb5a8c5950cd4dd13d3b20e9483b4d0e321f9d12c7ec106ceec1`

The unchanged byte format has changed semantics: old readers that globally compare sequences are not thereby compatible with reset records. This remains a coordinated pre-freeze rule change.

## 8. Power cuts and four mutation controls — PASS within the model

`tools/signed-manifest-tests/src/trust.rs:1500` covers install, placing, placed, trial, good and the next placing/placed. Its expected pairs are four old-domain/old-floor records followed by three (2,1) records. `trust.rs:1513` passes these seven writes through `write_with_cuts` (`trust.rs:1379`): all block-group subsets, every individual missing block, every prefix/suffix, plus 60 seeded random subsets per write. Selection must return the exact previous record unless the new image is wholly present, then the exact new record; the torn copy remains the next target. The new test requires more than 1,000 incomplete cuts and passed. The existing broader cut model and body/checksum controls passed too.

This exercises neither the real store writer nor filesystem durability, torn sectors, lying sync, or late writes. First install may recover no record. The note states these obligations at `docs/THINK-2026-12-07-ot129-2b1-trust-record.md:237`; it is not evidence that the future real-store cut test has run.

I independently ran targeted controls and restored the code after each:

| Mutation | Observed detector |
|---|---|
| `good` always preserves the global maximum | Recovery test at `trust.rs:858` fails |
| Remove `placed`'s explicit lower-key refusal | Old-key test at `trust.rs:917` fails: `RootNotReached` instead of `Rollback`; the separate tip-domain check still refuses the input |
| `check_step` accepts any key rise without `crossed_at_good` | Step test at `trust.rs:1159` fails: `Ok` instead of `Inconsistent` |
| Verifier compares sequences globally | Recovery test at `trust.rs:858` fails: sequence 1 gets `Rollback` |

These are my targeted results, not a reproduction of the seat's full-suite mutation failure counts. The additional rule-6 mutation in item 6 exposes a different coverage gap.

## 9. Policy epoch — PASS as an accurately stated open limit; note for J.c.

Plan section 19's final paragraph (`docs/THINK-2026-12-06-ot129-2b-signed-admission.md:841` at `c64b8d3dd`) is right. `userland/signed-manifest-core/src/verify.rs:211` checks lower bounds against the root and device, not equality with the root. `userland/signed-manifest-core/src/trust.rs:672` accepts and persists the manifest epoch while refusing any later decline.

This is the same fast-forward/provenance class as the sequence problem: a release signer can poison persisted state that rotating that signer out does not repair. The consequences differ because epoch comparison allows equality. A key-1 release at epoch `u32::MAX` can be verified and marked good; a genuine key-2 sequence-1 release at epoch 2 then gets `PolicyEpoch`. A key-2 release at epoch `u32::MAX` can still update and reset its sequence, but no future epoch increase remains available for policy revocation. The seat's test at `tools/signed-manifest-tests/src/trust.rs:1099` passes; my additional signed-object probe independently verified both the lower-epoch refusal and maximum-epoch acceptance.

For future devices, make the epoch root-authoritative: require manifest epoch equal to its authenticated root's epoch, and carry that authority consistently through admission and mark-good. This prevents a release-only signer from raising it independently. Equality alone does not repair an already poisoned device: that needs a separately specified, authenticated root-authorised recovery of the stored epoch, with explicit revocation semantics and atomic persistence tests. Raising the root and all subsequent releases to the maximum permits updates but leaves epoch exhaustion unresolved. Do not silently lower the epoch on an ordinary release-key rotation. This decision is separate from accepting the sequence reset.

## Prior art and verification

The rollback survey, licences and read dates are present at `docs/THINK-2026-12-07-ot129-2b1-trust-record.md:259`. I checked the reset-specific rationale directly against [TUF 1.0.37, section 5.3 step 11](https://theupdateframework.github.io/specification/latest/#update-root) and [Uptane's root-update procedure](https://raw.githubusercontent.com/uptane/uptane-standard/master/uptane-standard.md): both discard timestamp/snapshot metadata after the corresponding signing-key rotation to recover from fast-forward. That supports the principle; neither specifies this record's mark-good implementation or permits resetting every counter. TUF's stated date is 2026-10-08 and its [licence](https://raw.githubusercontent.com/theupdateframework/specification/master/LICENSE.md) is Community Specification License 1.0. The survey explicitly records unavailable commit dates and its incomplete AVB read; I did not re-certify its untouched MCUboot/U-Boot/TPM material. No external code was copied.

Ran on the unmodified reviewed code: `cargo test -p signed-manifest-tests -p neo-sign -- --test-threads=1`: **59 manifest tests and 9 CLI tests passed**, including the two cut models. Ran three temporary independent probes (literal-offset layout, signed pipeline in both slot directions plus epoch limit, and the two narrowings): **3 passed**. Ran the isolated rule-6 probe: **1 passed on production, failed as intended when only rule 6 was removed**. Ran the four targeted controls above; each failed as expected and was reverted. Temporary probes are review evidence, not product changes in this RETURN.

Not run: close-gate, full workspace tests, kernel/image/target builds, QEMU, or real-store power cuts. The seat's clippy/fmt and other reported runs are not substituted for my results.

Cleanup: removed the temporary probes and mutation edits, cleaned the build output in `.relay847-review`, removed that throwaway worktree, and pruned worktree registrations; left pre-existing work alone.

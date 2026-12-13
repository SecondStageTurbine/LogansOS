<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 715 — OT-129 rung 2b THINK re-check (Dexter)

**MODEL:** DeepSeek (Dexter), medium. Docs-only re-check: no code, no QEMU, no close-gate run (the relay calls
this a docs-only RETURN).

- **Reviewed:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on `claude/ot129-pq-2b-think` @
  `1777e209ed5a5c4c7991bb4886d7346b216afb01`, one commit over `694f6e33a` (one file, +70/-28). All THINK
  line numbers below are that file.
- **Prior RETURN:** `Plans/RETURN-2026-12-06-pq2b-design-recheck-dexter.md` (relay 605), reviewed at
  `327d75ba1`. The two open items there are the two this relay re-reads.
- **RETURN branch:** `deepseek/ot129-2b-think-recheck-dexter`, based on `origin/main` @
  `7a17276bf`. This file is the only change.
- **Relay / dispatch:** RELAY 715, `Plans/RELAY-QUEUE.md:553`. It names
  `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`; that dispatch file still carries relays 576–578
  only, so the task text is the queue line above, as it was for relay 605.
- **RAG:** `http://127.0.0.1:8404/health` was unreachable (connection refused). Fell back to `git show`,
  grep and read. Not a blocker.

## Verdict

| # | relay-605 open item | Verdict |
|---|---|---|
| 1 | The kernel-private store's per-syscall tests had no kernel rung; 2b.1 was host only | **CLOSED** on the missing rung: **2b.1a** is added and the format freeze moves to it. One §7 line still contradicts the one-writer rule (below). |
| 2 | §4.6 trusted a newer compiled anchor without proving it was reached from the stored chain | **OPEN**: the newer-anchor path is closed, but an anchor **below** the record's base is not covered, and the new base rule creates exactly that case. |
| 3 | The added kernel rung must leave 2b.0 able to start | **CLOSED** for 2b.0: 2b.1a sits after 2b.1 and does not enter 2b.0's scope. §7's summary still calls 2b.3 the first kernel gate and must be corrected. |

**Overall:** 2b.0 is not blocked. The store rung is now in the plan. The anchor rule fixes the exact
higher-anchor path I reported in relay 605, but the new "base advances at mark good" rule drops the rotations
an older kernel needs, and §4.6 has no row for that case; as written it either refuses an old slot or trusts the
pre-rotation root again. That is a build-spec gap for 2b.2/2b.4, not for 2b.0.

---

## 1. Open item 1 — the kernel-private store now has a rung: CLOSED

### 1a. What section 13 changed

Section 13's second row (`THINK:459`) says the per-syscall tests had no kernel rung and adds **2b.1a**,
kernel-touching, where the mechanism and the negative tests run under QEMU and the record format is frozen.
That is applied in the three places it has to be:

- **§4.2** now splits the work correctly: the pure decision is host-tested in 2b.1 "beside `store_check`"; the
  object-level mechanism and one negative test per syscall are **2b.1a**; "the record format is frozen after
  2b.1a passes, not at 2b.1" (`THINK:130-133`).
- **§7's rung table** adds 2b.1a between 2b.1 and 2b.2 (`THINK:328`), makes it kernel-touching with the gate
  tier from `gate-plan` and an AAG, and makes **2b.2 depend on 2b.1a** (the frozen format) at `THINK:329`.
- **§7's note** repeats the freeze point and adds the one-writer hand-off: in 2b.3 the installer's first record
  "goes through the worker, the record's only writer" (`THINK:345-347`).

This answers the open item: the format is no longer frozen at the end of a host-only rung, and the per-syscall
tests have a named kernel rung before 2b.2 builds on the format.

### 1b. The one remaining contradiction in section 7

Section 13's third row (`THINK:460`) says "4.2 and section 7: the installer asks the worker to write it." §4.2
does say that (`THINK:139-141`), and §7's note says it (`THINK:346-347`), but the **2b.3 row of §7's own table**
still says the installer "writes the first `NEOTRUST1`" (`THINK:330`). That is the exact sentence relay 605
asked to be reconciled, and it still reads as the installer writing it.

**Fix:** change `THINK:330` to "asks the worker to write the first `NEOTRUST1`" (or "causes the first record to
be written by the worker"), so the table, the note at `THINK:345-347` and §4.2 all say one thing.

This is a text fix, not a reason to reopen the rung: 2b.1a's scope is right. It is listed here because the
relay asked for consistency with the sections the change overrides.

---

## 2. Open item 2 — the anchor rule: OPEN for a kernel whose anchor is below the record's base

### 2a. The path I reported in relay 605 is closed

The old §4.6 let a newer compiled anchor replace the trusted root on its own. The new text is the right rule:

- "On a device that has a record, the anchor is never a source of new trust. The trusted root changes only by
  a verified rotation." (`THINK:221-225`).
- A newer anchor is **refused**, and the slot fails its boot check (`THINK:233`).
- An anchor whose version is on the chain but whose bytes differ is **refused** as a fork (`THINK:234`).
- A new kernel's anchor reached by the update's pending rotations is found on the chain and the rotations
  above it are re-verified (`THINK:232`, `THINK:240-243`).

That closes my concrete relay-605 input (a release-key-signed kernel with a higher anchor replacing the root
pair). The "what this rule does not do" paragraph (`THINK:246-250`) is also the right limit: a kernel that
does not run the check is outside any rule inside a kernel.

### 2b. The new base rule creates an older-anchor case the table does not cover

§4.1 now stores a **base** root object plus rotations. The base is defined as "the signed root object the
device was installed with" (`THINK:91`), but §4.1 then says that when a release whose kernel anchor is above
the base is marked good, "that anchor becomes the record's base and the rotations at or below it are dropped"
(`THINK:102-105`). So the base is no longer the install root after the first such mark-good, and the rotation
objects below the new base are gone.

The §4.6 table (`THINK:230-236`) has rows for:

- anchor on the chain, byte for byte (`THINK:232`);
- anchor version **beyond** everything the chain and pending rotations reach (`THINK:233`);
- anchor version on the chain but bytes differ (`THINK:234`);
- rotations **above** the anchor not verifying (`THINK:235`);
- no readable record (`THINK:236`).

There is **no row for an anchor whose version is below the base**. That is not a theoretical corner: it is the
state after the base advance the note itself defines.

**Concrete input:**

1. Device installed with kernel `K1`, root `R1`. Record base is `R1`; slot A is `good`.
2. Update to kernel `K2`, root `R2`, admitted with the rotation `R1 -> R2`; the release is marked good. Base
   becomes `R2` and the `R1 -> R2` rotation is dropped (`THINK:102-105`).
3. The old slot A still contains `K1`, whose compiled anchor is `R1`, and A/B fallback is a kept feature
   (`THINK:148-150`). S13 selects A.
4. `K1` looks for its anchor `R1` on the record's chain, now `[R2]`. `R1` is below the base, so it is neither
   "on the chain" nor "beyond everything."

Two implementations are possible, and both are wrong as written:

- If "not found" is treated as a failed forward verification, the §4.6 row for "rotations above the anchor
  don't verify" (`THINK:235`) makes the **trusted root `R1`** and keeps the floors. `K1` then trusts the root
  the device rotated away from, and slot A's manifest under `R1` verifies. That is a root rollback: a rotation
  was performed and an old root is accepted again. If the rotation was to revoke a compromised `R1` release
  key, the fallback boots the revoked release. This is the "a rotation accepts a root it shouldn't" path.
- If "not found" is treated as a refusal, the old slot is **unbootable after any base advance**, so A/B
  fallback across a root advance silently disappears. The note does not state that; §4.5 says the old slot
  "stops verifying" only because the current root moved (`THINK:197-199`), which is a different statement.

The first is the serious one. `TrustedRoot::advance` permits a root-pair-only rotation (same release pair and
epoch) at version + 1 (`userland/signed-manifest-core/src/verify.rs:110-142`), so the old slot's manifest and
floors can still pass under `R1`. The device then accepts a root that the verified chain had already left.

**Fix (one of):**

- add an explicit row: `anchor version < record's base` -> **refused**, the slot fails its boot check, and
  state in §4.5 that A/B fallback across a base advance is not available (S13 falls back only within the same
  root chain); or
- keep the base at the install root (do not shorten it at mark good), or retain the rotations from the oldest
  supported kernel anchor, so an old kernel can verify forward from its anchor to the chain tip. If the 8-rotation
  cap is the reason for dropping, say what happens when the cap is reached.

Whichever is chosen, §4.6 should never fall back to the anchor when the anchor is **below** the base. The
fallback to the anchor for a damaged chain (`THINK:235`) is the same class of trust rollback, milder because it
needs a damaged record, and should be bounded the same way: either the record is repaired/refused, or no `good`
slot is booted under a root below the base.

### 2c. First boot

The no-record row (`THINK:236`) trusts the compiled anchor, which is correct **initial** trust for a fresh
install. What is not pinned is the first record: §4.1 calls the base "the signed root object the device was
installed with," §4.5's fresh-install row says the first record is written with slot `good` (`THINK:211`), and
§4.2 says the installer asks the worker to write it (`THINK:139-141`), but the note does not say in so many
words that the base written then is the **compiled anchor**. It should, because that is what makes the first
boot after install find its anchor on the chain. This is a one-sentence specification, not a reopened finding.

---

## 3. Check 3 — the added rung leaves 2b.0 startable: CLOSED

2b.0 is the image-target qualification rung (`THINK:326`). It does not depend on the record format, on 2b.1,
or on 2b.1a. The new rung is downstream of 2b.1's pure rule and upstream of 2b.2 (`THINK:328-329`), so it does
not enter 2b.0's scope. 2b.0 can start on its own inputs (#162 and rung 2a landed) with no decision left open
by this change.

2b.1a is also scoped adequately for the later dispatch: it names the mechanism (refusal at the resolved object,
even for `SystemStore`), the per-syscall negative tests, the kernel-touching gate tier from `gate-plan`, an AAG,
and the condition for SMP-core review (`THINK:328`). The sealed-region fallback, if NeoFS cannot refuse at the
object, is a PM decision for **2b.1a** (`THINK:135-137`), not for 2b.0.

The only problem is the earlier summary sentence:

> "2b.0 to 2b.2 are no-QEMU-design work for most of their length and don't conflict with other lanes. 2b.3 is
> the first kernel gate of this lane." (`THINK:333-334`)

With 2b.1a in the table, 2b.0–2b.2 is no longer a no-QEMU run and 2b.3 is no longer the first kernel gate.
**Fix:** change it to name 2b.1a as the first kernel gate and keep 2b.0–2b.1/2b.2 as the no-QEMU part.

---

## 4. Earlier sections that now contradict section 13

The relay asked for these by name. Four sentences conflict with the revision:

| Earlier text | Contradicts | What it now says |
|---|---|---|
| §7, `THINK:333-334`: "2b.0 to 2b.2 are no-QEMU-design work … 2b.3 is the first kernel gate" | 2b.1a at `THINK:328` and §13 row 2 at `THINK:459` | 2b.1a is kernel-touching and precedes 2b.2; 2b.3 is not the first kernel gate. |
| §7's 2b.3 row, `THINK:330`: the installer "writes the first `NEOTRUST1`" | §4.2 `THINK:139-141`, §7 note `THINK:345-347`, §13 row 3 `THINK:460` | The installer asks the worker to write it. |
| §12's row 1d, `THINK:437`: "4.6: the anchor becomes the root, the floors are kept, the device boots" | New §4.6 `THINK:233` | A newer anchor is refused, not made the root. §12 is the relay-597 changelog and should be marked superseded or corrected. |
| §4.1's base definition, `THINK:91`: "the signed root object the device was installed with" | §4.1's shortening rule `THINK:102-105` | After the first base advance the base is the new kernel's anchor, not the install root. The definition and the rule must agree; this is the same base question as item 2. |

A fifth, less important: §12's row 1b (`THINK:435`) still says the chain is "re-verified from the compiled
anchor at every boot." With a base advance that is only true above the anchor; rotations below it are gone. That
is the item-2 gap, not a separate finding.

---

## 5. Residual from relay 605 (citations, not verdicts)

- §4.2's sealed-region fallback still cites `kernel/src/write_guard_logic.rs:11`, `:55-62` (`THINK:136`). That
  path does not exist on the reviewed branch; the file is `kernel/src/drivers/block/write_guard_logic.rs`
  (the `NEO_LOG_v1` magic is at `:55`). This is the citation correction from relay 605 item 5 that was not
  carried into this commit.
- The `.system` citations are now the ones I gave: `private_tree_check` at
  `kernel/src/arch/x86_64/syscall.rs:10336-10360` on `main` at `a7fc92167`, `store_check` at
  `kernel/src/fs/private_tree_logic.rs:192`, `root_system_store_cap` at
  `kernel/src/sched/process.rs:1514`. I checked those three at `a7fc92167`.

---

## Recommendation

- **2b.0:** proceed. Nothing in this re-check blocks it.
- **2b.1 / 2b.1a:** proceed with the rung as written; fix the §7 2b.3 sentence and the §7 summary in the same
  edit so the dispatch text does not say the installer writes the first record or that 2b.3 is the first kernel
  gate.
- **2b.2 / 2b.4:** do not build the anchor rule until the base/older-anchor row is added. The host test should
  include `anchor_below_base_refused` (or the retained-chain equivalent), and a boot/QEMU case should boot an
  old-anchor slot after a base advance and show the chosen outcome: refused, with the fallback rule stated, or
  verified forward from the retained chain. The current table has no answer.

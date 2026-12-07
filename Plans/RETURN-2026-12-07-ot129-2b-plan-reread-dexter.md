<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 738 — OT-129 rung 2b THINK re-read #3 (Dexter)

**MODEL:** DeepSeek (Dexter), high. Docs-only re-read: no code, no QEMU, no close-gate run, no disk reclaim.

- **Reviewed:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on `claude/ot129-pq-2b-think` @
  `90eb588d29f11ce805749695a9157664c584853c`, one commit over
  `b96f7ba0b1dd7ac02b68a9b4eea257e238462887` (one file, +77/-14). All `THINK:` line numbers below are that file
  at `90eb588d2`.
- **Prior RETURN:** `Plans/RETURN-2026-12-07-ot129-2b-think-recheck2-dexter.md` (relay 723), reviewed at
  `b96f7ba0b`.
- **Rung 2a code read for checks 4 and 5:** `claude/ot129-pq-2a-manifest` @
  `46633e86dcdd3eb6784e5653d959a0836340d9e4` and `claude/ot129-pq-2a-signer` @
  `f68911c1a7d63840d0dc2128782d2fa2270607a4` (not landed). The 2a design is
  `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md` at that head.
- **RETURN branch:** `deepseek/ot129-2b-plan-reread-dexter`, based on `origin/main` @
  `231a4d61b34e051d14655a4915fe495fe81c4dd8`. This file is the only change.
- **Relay / dispatch:** RELAY 738, `Plans/RELAY-QUEUE.md`. It names
  `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`; that dispatch still carries relays 579–581 only,
  so the task text is the queue line, as it was for relays 715 and 723.
- **RAG:** `http://127.0.0.1:8404/health` was unreachable (connection refused). Fell back to `git show`, grep and
  read. Not a blocker.

## Verdict

| # | Check | Verdict |
|---|---|---|
| 1 | Each relay-723 item is closed, including the three sub-points | **CLOSED** on the anchor field, below-base, off-chain and first-record base; **OPEN (documentation only)** on the accumulated-rotation sentence in 4.1 and the §12/§4.2 residuals |
| 2 | 4.1–4.6 are consistent; confirm or reject the end-of-15 reading | **PARTIAL.** The anchor lifecycle is consistent. 4.3's `verify_bootable` inputs and 4.4's missing manifest-hash check are gaps. **Reject** the end-of-15 reading as the boot check's source: the record stores a copy, but 4.4 reads the signed slot manifest, and that is the authenticated value. A careful attacker prefers the record's copy. |
| 3 | No crash or manifest replay boots an anchor version admission would refuse | **CLOSED for the anchor version**, given 4.6's rows are applied to the compiled anchor and 4.4 hashes the manifest. **OPEN** for the same-anchor/replayed-content case while 4.4's hash sentence is missing; that is a sequence rollback, not an anchor violation. |
| 4 | The 2a change is the smallest that works; name anything else that must change | **YES for the format, rule and signer argument.** **NO for "nothing else in 2a moves"**: the fixed length, oracle offsets, tests, fixtures, CLI and 2a THINK all move (section 4). |
| 5 | The narrow 2a re-check proposed is enough | **NOT ENOUGH.** It misses the literal offset probes in `tests.rs`, `RELEASE_FIXED_LEN`, the fixture regeneration and the CLI reproduction/negative tests (section 5). |

**Overall:** 2b.0 is not blocked. The anchor-version route is the right one and the three relay-723 sub-points
are closed. Before the 2b.1a format freeze, add the 4.4 manifest-hash sentence, settle the 4.3 entry-point input
(or name the kernel-side comparison), state the base-rise condition at `placing`, and land the full 2a change set
below. None of those reopens the base rule.

---

## 1. Relay-723 items

| Relay-723 item | Status | Where |
|---|---|---|
| A stale anchor version on replace (the per-slot field's lifecycle) | **CLOSED** | §4.1 "The anchor version", `THINK:114-126`; §4.5 update order, `THINK:250`; §15 row, `THINK:546` |
| A reported anchor below the base | **CLOSED** | §4.1 admission bullet, `THINK:120-122`; §4.6 below-base row, `THINK:274` |
| A reported anchor off the chain | **CLOSED** | §4.1 admission bullet, `THINK:120-122`; §4.6 beyond/fork rows, `THINK:271-272` |
| The first record's base | **CLOSED** | §4.1 fresh-install bullet, `THINK:129-132`; §4.5 fresh-install row, `THINK:249`; §15 row, `THINK:548` |
| 4.5's opening "everything moves at mark good" sentence | **CLOSED** | §4.5 opening, `THINK:222-223` |
| The accumulated-rotation case (§6a of relay 723) | **OPEN (doc)** | §4.1 cap paragraph, `THINK:134-138`, still says the cap binds only when one update carries more than eight; §14 only says "not established", `THINK:536-537` |
| §12 row 1d's old 4.6 rule | **OPEN (doc)** | `THINK:488` still says "the anchor becomes the root, the floors are kept, the device boots"; §13 `THINK:509` and §14 `THINK:516-518` supersede it but the row is not marked |
| §4.2's sealed-region path | **OPEN (doc)** | `THINK:168` cites `kernel/src/write_guard_logic.rs`; on `origin/main` it is `kernel/src/drivers/block/write_guard_logic.rs` |
| §4.5's "the base has not moved" | **OPEN (wording)** | `THINK:233`; the base may have moved to the old slot's own anchor at the other slot's retirement, though never above it |

### 1a. Stale value on replace — CLOSED

The field is no longer a kernel self-report. `THINK:95` now says the per-slot value is "copied from the slot's
verified manifest, which names it and is signed". The lifecycle is explicit:

- **Taken at `placed`**: `THINK:123-125` says the record takes it "in the write that sets the slot `placed`,
  together with the manifest's hash".
- **Cleared at `placing`**: `THINK:124-126` says the `placing` write "clears it with the rest of that slot's
  entry, so a value from the slot's previous content can't survive", and §4.5's update row repeats "it clears
  that slot's whole entry including its anchor version" (`THINK:250`).
- **No "unknown"**: `THINK:125-126`; every `placed`, `trial` or `good` slot has one.
- **The running slot's kernel never writes it**: `THINK:127-128`; the record's only writer is the admission
  worker (`THINK:171-175`), which copies the signed manifest's value.

The relay-723 sequence (slot B old `R5`, replaced by a release whose kernel anchor is `R3`) now ends with the
`placing` write clearing `R5` before the content is overwritten, so the min rule cannot see a stale `R5`. This
is closed. One wording point: `THINK:128` and `THINK:546` say "the kernel never writes this field", while
§4.2 makes the verification worker (kernel code) the record's only writer. Say "the running slot's kernel never
writes its own anchor; the worker copies it from the verified manifest" so the two sections do not read as a
contradiction.

### 1b. A value below the base, or off the chain — CLOSED

Admission now refuses both before anything is placed: the version must be "that of a root on the record's chain
or reached by the update's pending rotations, and must not be below the base", with its own refusal reason
(`THINK:120-122`). The boot check has the matching rows: beyond the chain/pending is refused
(`THINK:271`), a byte fork at the same version is refused (`THINK:272`), and below the base is refused
(`THINK:274`). The corresponding tests are named in §15 (`THINK:566-568`).

Two precision notes, neither a reopen:

- Admission checks the **version**; a same-version fork is caught only at boot by the byte comparison
  (`THINK:272`). That is consistent with the manifest carrying a version, not a root body, but say it in 4.1 so
  "on the chain" is not read as byte-identity at admission.
- "Off the chain" in the relay-723 sense (a version with no root object) is closed by `THINK:271`. A version
  reached by the update's pending rotations is deliberately allowed; it is not "off the chain" (`THINK:120-122`).

### 1c. The first record's base — CLOSED

`THINK:129-132`: the first record's base is the root at the manifest's anchor version, and the installer refuses
a bundle whose manifest names another version than the installer's own compiled anchor, because it has only
that root object and no rotations. §4.5's fresh-install order writes the record after the parts are placed and
checked (`THINK:249`). §15's test `fresh_install_base_is_manifest_anchor` is the right negative
(`THINK:568-569`). The fresh-install sequence that failed in relay 723 (installer `R5`, bundled kernel `R3`) is
now refused at install rather than left to the first boot check. Closed.

The residual assumption is stated at `THINK:132`: installer and installed system come from one build. That is
the right bound for 2b.3; a cross-build install would need the installer to carry and prove the rotations, which
2b.3 does not. No change requested.

### 1d. The 4.5 opening sentence — CLOSED

`THINK:222-223` now separates the two clocks: "The floors and the current root move at 'mark good', and not
earlier. The base moves only when a slot is retired (4.1), and never past the anchor of a slot the device still
counts on." That is the relay-723 correction. §4.5's per-operation table agrees (`THINK:250`).

`THINK:233` still says "the base has not moved" in the old-slot paragraph. It is true of the mark-good write but
not of the retirement write, which may have moved the base to the old slot's own anchor. The conclusion (the old
slot never falls below the base) still holds; "the base is never above the old slot's anchor" would be the
accurate sentence. Wording only.

### 1e. The accumulated-rotation sentence — OPEN (documentation)

`THINK:134-138` still says:

> In an A/B update the slot being overwritten is the old one, so the write that sets it `placing` is normally
> the one that lets the base rise to the running kernel's anchor. The cap therefore binds only when one update
> carries more than eight rotations above the running kernel's anchor.

That is still the relay-723 §6a case, unchanged. Concrete sequence:

1. The device keeps a same-epoch rollback: slot A stays running (anchor `R1`), slot B is overwritten each time.
2. Update 1 carries one rotation `R1 -> R2`; slot B is marked good, then the next update overwrites B again.
   The base stays at `R1` because A is still live.
3. Repeat with one rotation per update: after the eighth such update the chain above the base has eight
   rotations. The ninth update carries one more rotation, still only one per update, but the chain above the
   base would be nine.
4. Admission refuses the ninth update at the cap, although no single update carried more than eight above the
   running anchor.

The refusal is safe (the update is not placed), but the sentence is false, and §10/§14 do not state the
accumulation. Fix 4.1 to say the eight-rotation bound can be reached by accumulation under a kept same-epoch
rollback; §10 should list it; 2b.2/2b.4 should test eight and nine rotations both in one update and across
updates. This is a documentation/test item, not a 2b.0 or 2b.1 format blocker.

### 1f. The §12 row and the §4.2 citation — OPEN (residual, documentation)

These are the residuals relay 723 listed in its section 7; they are still present.

- `THINK:488` (§12 row 1d) still says "4.6: the anchor becomes the root, the floors are kept, the device
  boots." That was the pre-relay-605 rule. §13 (`THINK:509`) rewrote 4.6 so the anchor is never a source of new
  trust. Mark row 1d superseded, or rewrite it as "4.6: a newer compiled anchor is refused unless it is on the
  chain or the pending rotations, byte for byte." No code sequence: the current 4.6 text is what a build reads;
  the row is a change-log line that a later reader can mistake for the rule.
- `THINK:168` cites `kernel/src/write_guard_logic.rs:11`, `:55-62`. On `origin/main` the file is
  `kernel/src/drivers/block/write_guard_logic.rs`; the cited lines are right. Fix the path.

---

## 2. Sections 4.1 to 4.6 after the change

### 2a. What is consistent

The anchor lifecycle is now stated the same way in all four places that touch it:

- §4.1's per-slot table (`THINK:95`) and "The anchor version" (`THINK:114-132`) say it comes from the signed
  manifest, is copied at `placed`, cleared at `placing`, and has no "unknown".
- §4.3's boot/admission table (`THINK:184-198`) keeps the two questions apart; the boot check does not compare a
  sequence number.
- §4.4's artifact rules (`THINK:204-218`) are unchanged by the anchor field.
- §4.5's order table (`THINK:245-253`) puts the `placing` clear, the `placed` copy and the `good` floors/chain in
  one record write each, matching §4.1.
- §4.6's new row (`THINK:273`) and the rollback paragraph (`THINK:283-286`) use the same value.

No section now says the kernel reports its own anchor at first boot; §14's note (`THINK:516-518`) marks the old
text superseded. The base rule (`THINK:106-112`) and the below-base row (`THINK:274`) are consistent.

### 2b. Gap: 4.3's `verify_bootable` inputs do not include the new comparison

`THINK:195-198` lists the boot entry point's inputs as "the root, the object, the product and platform and the
epoch floor", and says it has no sequence or clock parameter. The new 4.6 row (`THINK:273`) requires the boot
check to compare the compiled anchor with "the anchor version in this slot's signed manifest (as the record
holds it)". That value is not in 4.3's list. It is either:

- a new argument to `verify_bootable` (the record's expected anchor version, and the kernel's compiled anchor or
  its version), or
- a comparison in the kernel caller after `verify_bootable` returns.

Name which. Concrete input: the record's copy is `R5`, the slot's signed manifest names `R3`, and the kernel's
compiled anchor is `R5`. If `verify_bootable` is implemented exactly as 4.3 lists, it has no `R5`/`R3` pair and
returns `Ok`; the 4.6 row exists only in prose. If the caller is specified to compare, it must also decide what
happens when the record's copy and the manifest field disagree (see 2d). This is a build-spec gap, not a change
to the base rule.

### 2c. Gap: 4.4 never checks the manifest against the record's manifest hash

The record stores the slot's `manifest SHA-512` (`THINK:95`). 4.4 says "every artifact the manifest lists is read
back and checked" (`THINK:209-212`), but it never says the **manifest object itself** is read, hashed and
compared with that stored hash at select or boot. 4.3 says signatures are "re-checked from the stored manifest"
(`THINK:186`), which is ambiguous: the record does not store the manifest, only its hash and a few fields.
Without the manifest hash check, the record's hash field is unused and a replayed signed manifest can be used.

Concrete replay, same anchor and epoch:

1. Slot B is `good` for release 12; the record holds manifest hash `H12`, anchor `R5`, base `R3`.
2. The attacker replaces slot B's manifest and every artifact with release 9, a valid signed release under the
   same root/release key, same epoch, anchor `R5`, sequence 9 (lower than `good_sequence` 12).
3. At boot, 4.3 verifies both signatures under the current root (valid), 4.4 checks each artifact against the
   **replayed** manifest (all match), 4.6 finds the compiled anchor `R5` equal to the record's copy `R5` and not
   below the base `R3`. 4.3 deliberately does not compare the sequence. The slot boots release 9 although the
   record says release 12.
4. If 4.4 had hashed the manifest object and compared it with `H12`, step 3 would fail at once.

This is not an anchor-version violation (the anchor is `R5`, which admission would accept), so check 3's
anchor property still holds. It is a content/sequence rollback that the record's `manifest SHA-512` exists to
stop. Add to 4.4: "the manifest object itself is read and checked against the record's `manifest SHA-512` before
its artifact list or anchor version is used." That sentence is also what makes the end-of-15 reading below sound.

### 2d. The end-of-15 reading: reject it as the boot check's source

The record does store a copy of the value: `THINK:95` lists the per-slot anchor version, and `THINK:123-125`
says it is taken from the manifest at `placed`. So the parenthetical "as the record holds it" is literally true
about **storage**. The inference that the boot check's "anchor version in this slot's signed manifest" must
therefore be the record's copy does not follow. 4.4 reads the manifest from the slot, and the signed manifest's
field is the authenticated value; the record's copy is a second, unsigned copy. **Reject the reading as the
source for the comparison**; use the signed manifest's field (hash-checked against the record) and keep the
record's copy as a second check.

The record's copy is **not signed**. It is protected by the record's provenance, the generation/checksum and the
kernel-private store (4.2), not by either signature. The signed manifest's field is protected by Ed25519 and
ML-DSA-87. If the boot check compares the compiled anchor only with the record's copy, then a record-write bug, a
crash that leaves the copy stale, or a record restore can pair a kernel with an anchor the signed manifest does
not name, without forging a signature. The plan's own sentence at `THINK:127-128` promises "A kernel whose
compiled anchor is not the root version its own signed manifest names is refused"; the record-copy-only reading
does not enforce that unless the record's copy is checked against the manifest's field.

**Which a careful attacker prefers.** The **record's copy**, because it is the unsigned duplicate: it is the
softer target. An attacker who can affect the record can set it to the value a chosen kernel was compiled
against, while leaving the signed manifest saying something else. If the boot check instead compares the
compiled anchor with the signed manifest's field (re-read from the slot and hash-checked against the record),
the attacker must forge the manifest or also replace it and its record hash, which is a much larger step. The
record's copy is still useful as a second check; the fix is to require **both**:

> At boot the compiled anchor must equal the anchor version in the slot's signed manifest, read from the slot and
> checked against the record's manifest SHA-512, and must also equal the record's stored copy; disagreement
> refuses the slot.

That keeps the 4.6 row's wording literally true, uses the record hash that is already stored, and does not trust
the unsigned copy alone.

### 2e. The base rise at `placing` and the "no live slot below the base" claim

`THINK:122` says admission's checks mean "no live slot's anchor is ever off the chain or below the base." That
also depends on the base rise at `placing` (`THINK:110-112`, `THINK:250`). The `placing` write clears the slot
being retired and may raise the base to the lowest anchor among the slots still live; the new slot's anchor is
not in the record yet. If the new anchor is below the remaining live slot's anchor, the base rises above it at
`placing`, and the `placed` write then records a live slot below the base. 4.6's claim that the below-base row
"cannot refuse a slot the device still counts on" (`THINK:283-286`) would then be false for that slot.

The plan has the premise that excludes this, in 4.6's forward check: "a release whose kernel anchor isn't
reached from the previous release's anchor by the rotations it ships is refused on the build host"
(`THINK:290-293`). If "previous release" means the release that remains live (the running slot in the normal
A/B update), then the new anchor is at least that anchor, so the base cannot rise above it. State that
explicitly in 4.1 or 4.5; otherwise a reader who takes `THINK:290`'s "built against a newer root must carry the
rotations" as the whole rule can sign an older-anchor release that lands below the raised base.

Concrete input, if the forward check is read only as the "newer root" sentence: slot A is running at anchor `R5`,
slot B is inactive at anchor `R3`; the update into B has manifest anchor `R3` and a sequence above
`good_sequence`. Admission against the old base `R3` passes. The `placing` write for B raises the base to the
remaining live anchor `R5`; the `placed` write records B at `R3`. B is a live slot below the base and its next
boot is refused. With the full "reached from the previous release's anchor" check read against A, the build host
refuses the release and the state is unreachable. Say which reading is intended.

---

## 3. Crash and replay states

### 3a. A crash at each step

The update order is `THINK:250`: record `placing` (clears the slot and may raise the base) -> place the parts ->
read back and check -> record `placed` (hash + anchor) -> S13 trial -> record `good` (floors + chain). The record
write is "the new record to the copy not holding the current one, sync" (`THINK:252-253`), so a cut leaves the
old record or the new one.

| Crash point | Record state | Slot content | Bootable? |
|---|---|---|---|
| Before the `placing` write | old `good`/`placed` | old, verified | old anchor (unchanged) |
| During the `placing` write | old record (with the slot's old anchor) or new `placing` (entry cleared) | old content (placement starts only after the write returns) | old copy: old content; new: `placing` is not bootable (`THINK:210`) |
| After `placing`, before or during placement | `placing`, entry cleared | torn/new | No |
| After placement, during read-back | `placing` | new, being checked | No |
| During the `placed` write | `placing` or `placed` | new, already read back and checked | `placing`: no; `placed`: the record's hash and anchor are the manifest's |
| During the `good` write | `trial` or `good` | new, verified | Yes, with the same anchor/hash; floors and chain are the all-or-nothing part |

No row leaves a `placed`, `trial` or `good` slot whose record copy belongs to a different slot content: the
`placing` write clears before content is touched, and the `placed` write is the first write that carries the new
copy and the new hash together. That part of check 3 is closed.

### 3b. Replaying an older signed manifest

- **Anchor below the base:** 4.6's below-base row refuses the compiled anchor (`THINK:274`), and the record-copy
  comparison refuses if the copy differs. Closed.
- **Anchor off the chain / beyond the pending rotations:** 4.6's beyond row refuses (`THINK:271`); a same-version
  fork is refused by the byte row (`THINK:272`). Closed.
- **Same anchor, lower sequence:** 4.3 deliberately does not compare the sequence at boot (`THINK:189`), and
  4.4 does not hash the manifest object (2c). The replay in 2c boots. This is **OPEN** and is the concrete
  sequence for the item. It is a content/sequence rollback, not an anchor-version violation: the anchor is on
  the chain and not below the base, so the admission anchor rules would have accepted it. The fix is the 4.4
  hash sentence, not a new boot rule.
- **Restoring an older record:** the plan already states the disk-snapshot limit (`THINK:24-26`) and the
  no-readable-record row trusts the anchor (`THINK:276`). Not a crash or a signed-manifest replay; it is the
  physical-access limit. Say so in 3's summary.

### 3c. The anchor-version answer

For the specific question — can a slot boot with an anchor version the admission rules would have refused — the
answer is **no**, provided:

1. 4.6's chain/base rows are applied to the **compiled** anchor (the kernel's own root), not only to the record's
   copy;
2. 4.4 hashes the manifest object against the record's `manifest SHA-512` before using its field or artifact
   list; and
3. the base-rise-at-`placing` condition in 2e holds (new anchor at least the remaining live slot's anchor).

The text as written states (1) in the rows and (3) only through the forward check; (2) is missing. With (2)
missing, the open replay is a sequence/content rollback, not an anchor violation. I would not reopen 4.6's
below-base or damaged-chain decisions for this; the fix is one sentence in 4.4.

---

## 4. The rung 2a change: is it the smallest that works?

### 4a. The format, the rule and the signer argument are minimal

- **One 4-byte field** is the right width: the root metadata's version is a `u32` (`THINK-2a:87`; `root.rs`), and
  a version, not a root body, is what the manifest can name. A root body is 10,043 bytes (`THINK:102`) and is not
  needed in the manifest; the record's chain carries the object.
- **After the policy epoch** groups it with the policy fields and keeps the release key/sequence block together.
  That is a design choice, not a wire-size requirement; the cost is the offset churn in section 4b, not a reason
  to add a second format version.
- **One verifier rule** is enough: `1 <= anchor_version <= ` the root version the manifest is verified under.
  The upper bound is available without a new parameter: `verify_release` already has `TrustedRoot`
  (`verify.rs:178-184`) and `root.metadata().root_version` (`root.rs`). The lower bound belongs in
  `ReleaseManifest::check` so the encoder, decoder and signer refuse 0 before a body is signed; the upper bound
  belongs in `verify_release` **after** both signatures, as a policy rule, with one new `Error` variant. Do not
  add a chain or base parameter to 2a; that is 2b.2's check (`THINK:120-122`).
- **One required signer argument** is enough, but name it and its type in the plan (for example
  `--kernel-root-version N` as a `u32`). The signer builds `ReleaseManifest` at
  `tools/neo-sign/src/main.rs:416-431`; adding the field there and to `options.only` at `:386-401` is the whole
  signer change, plus the doc header at `:12-16`. The `check` lower bound makes `neo-sign release` refuse 0
  without a second signer rule.
- **`NEOSIG1` unchanged** is safe because nothing has shipped in the old body layout: 2a says it is in no image
  (`THINK-2a:17`) and 2b says the same (`THINK:35`). The envelope version is 1 and the body layout is not a
  separately versioned object, so a new envelope version would be pure cost. The format string stays.

### 4b. What else in 2a must change

The sentence "Nothing else in 2a moves" (`THINK:564`) is not true at the code/test level. These are all in the
2a branches and must move with the field:

1. **`userland/signed-manifest-core/src/release.rs`**
   - `RELEASE_FIXED_LEN` at `:38` changes from 120 to 124; the module doc table at `:4-23` moves every later
     offset by 4.
   - `ReleaseManifest` (`:86-98`) gains the field; `encode` (`:129-155`) writes it after `policy_epoch`;
     `decode` (`:157-210`) reads it in the same place; `check` (`:213-241`) refuses 0.
2. **`userland/signed-manifest-core/src/lib.rs`** — one new `Error` variant for the upper-bound rule
   (`:47-83`). Keep the rule after `check_signatures` in `verify_release`, so an unauthenticated body with a bad
   field still reports `BadSignature`.
3. **`tools/signed-manifest-tests/src/oracle.rs`** — the release body at `:122-151` gains the four literal bytes
   at offset 40; every comment offset after 40 moves by 4. `fixtures/ed25519.txt`'s
   `signature.release.by_release_1` must be regenerated because the bytes both signatures cover change; re-run
   `make-fixtures.sh`, which uses `examples/fixture-messages.rs` to write the new release message. No script
   logic change.
4. **`tools/signed-manifest-tests/src/tests.rs`**
   - `RELEASE_FIXED_LEN` assertion and body-length arithmetic at `:186-187` (120 -> 124).
   - The `manifest()` constructor at `:113-114` gains the field.
   - The literal release-body probes at `:836-880` are all offsets after 40 and move by 4:
     `b[40]` (sequence 0) -> `b[44]`; `b[118]` (count) -> `b[122]`; `b[120]` (artifact kind) -> `b[124]`;
     `b[122]` (name) -> `b[126]`; `b[117]` (digest tag version) -> `b[121]`; `b[114]` (digest tag algorithm) ->
     `b[118]`; `b[64]` (product) -> `b[68]`; `b[71]` (product padding) -> `b[75]`. Left unmoved, the "sequence 0" test
     would exercise the new field and the count/kind probes would hit the wrong bytes (some would fail, some
     would pass for the wrong reason).
5. **`tools/neo-sign/src/main.rs`** — doc header `:12-16`; `release`'s `options.only` `:386-401`; the
   `ReleaseManifest` construction `:416-431`.
6. **`tools/neo-sign/tests/cli.rs`** — the `RELEASE` argument array at `:112-141` gains the new argument and its
   length changes from 27; `it_reproduces_the_hand_laid_fixture` `:164-228` must still match the regenerated
   oracle; add a missing-argument negative and a 0/above-root negative at `:230-271` / `:358-417`.
7. **`docs/THINK-2026-12-05-ot129-2a-signed-manifest.md`** — the release body table `:105-123` and the negatives
   list `:161-168` must name the new field and the two bounds. The crate's `release.rs` doc is the same table.
8. **Stacked branch:** `claude/ot129-pq-2b-0` @ `979edc478` is stacked on `f68911c1a`; it must rebase and
   re-run its kernel/user-target build after the 2a format change. That is not a 2a edit, but the plan should
   not assume 2b.0's measured tree is unchanged.

No other semantic change is needed: the envelope, signatures, artifact table, keys and root metadata are
untouched.

---

## 5. Is the proposed narrow 2a re-check enough?

**No.** The plan's narrow re-check (`THINK:562-564`) is: the new field's place in the hand-laid oracle, the one
verifier rule and its negatives, and the signer's argument. That omits the following, each of which can fail
independently:

1. **The fixed length and the literal offset probes.** `tests.rs:186-187` asserts `RELEASE_FIXED_LEN == 120` and
   a body length built on 120; `tests.rs:836-880` has eight literal offsets. These are not the oracle body; they
   are the tests that would catch a wrong insertion point. Re-check them at 124/44/122/124/126/121/118/68/75.
2. **The crate's encode/decode/check and canonical form.** `ReleaseManifest::check` must refuse 0; `decode` then
   `encode` must round-trip the new field; a body with the field moved (for example the four bytes at 40 swapped
   with the sequence) must be refused or produce a different canonical body. The oracle alone does not prove the
   decoder's offsets.
3. **The fixture regeneration.** The release signature in `fixtures/ed25519.txt` is over the old body.
   Regenerating the oracle body without regenerating the fixture makes `it_reproduces_the_hand_laid_fixture`
   fail; leaving both the body and the signature at the old layout makes it pass against the old 120-byte format
   and tests nothing new. The re-check must confirm the fixture file's release signature changed and the CLI
   reproduction test passes against the new body.
4. **The signer argument's full surface.** The `RELEASE` array in `cli.rs:112-141`, the required-argument
   negative, `--kernel-root-version 0` (refused by `check`), and a value above the trusted root at verify time
   (refused by the new rule). The plan's "the signer's argument" sounds like one parser change; it is the parser,
   the body field, the header doc and the CLI tests.
5. **The verifier rule's boundaries and order.** Accept 1 and the root version; refuse 0 and root version + 1;
   after a rotation, the upper bound moves with the rotated root; a bad field on a body with a bad signature
   still reports `BadSignature`, not the new error. These are the negatives the plan names, but the boundary
   cases (1 and root version) are what prove the comparison is `<=` and not `<`.
6. **The 2a design table and the crate docs.** If the THINK table still says 120 and the old offsets, the next
   reader builds the wrong layout even if the code is right. This is a docs-only re-check item, but it is part
   of 2a.

A sufficient narrow re-check is therefore: run `cargo test -p signed-manifest-tests -p neo-sign` (host only),
regenerate the fixtures, inspect the oracle and the literal offsets, check the rule's four boundary cases and
its post-signature position, check the CLI required/0/above-root cases, and diff the 2a THINK's table. That is
still narrow (two crates, no image, no QEMU), but it covers the mechanical breakage the plan's list misses.

---

## 6. Recommendation

- **2b.0:** proceed. The route (anchor version from the signed manifest) is the right decision, and the three
  relay-723 sub-points are closed. Its measured kernel/user build should be re-run after the 2a field lands,
  because it is stacked on the 2a tip.
- **Before 2b.1a freezes the format:**
  - add the 4.4 sentence that the manifest object is hashed against the record's `manifest SHA-512` before use;
  - settle 4.3's `verify_bootable` input (or name the kernel-side comparison), and require the boot check to
    compare the compiled anchor with **both** the record's copy and the signed manifest's field;
  - state the base-rise-at-`placing` condition (new anchor at least the remaining live slot's anchor, via the
    forward check read against the release that remains live);
  - land the full 2a change set in section 4b and run the re-check in section 5.
- **2b.1 / 2b.2:** keep the named tests `anchor_cleared_on_placing`,
  `base_rises_only_to_lowest_live_anchor_on_chain`, `fresh_install_base_is_manifest_anchor`, and add:
  record copy vs manifest field disagreement; same-anchor/lower-sequence replay; below-base and off-chain;
  eight and nine rotations in one update and across updates under a kept rollback.
- **2b.2 / 2b.4:** state the accumulated eight-rotation cap (`THINK:134-138`) and test it; the safe refusal is
  the right behavior, but the sentence as written is false.

**Docs-only:** no code, no QEMU, no close-gate, no disk reclaim.

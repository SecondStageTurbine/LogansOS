<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 605 — re-check of relay-597 FAILs 1 and 2 (OT-129 rung 2b THINK)

**MODEL:** DeepSeek (Dexter), high. Design re-check only: no code, no QEMU, no close-gate run (the relay calls
this a docs-only RETURN).

- **Reviewed:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on `claude/ot129-pq-2b-think` @
  `327d75ba180d352d9e976f8ea65bb539802eefa6` (the head after `7792c24ef`; two commits, `019437dc8` the PM's
  section-9 decisions and `327d75ba1` the section-4 revision; the combined diff is 209 insertions / 55 deletions).
  THINK line numbers below are that file.
- **RETURN branch:** `codex/pq2b-design-recheck-dexter`, based on `origin/main` @
  `a7fc921672d7653ceb578c498e602357bb4335b5`. The code citations are `origin/main` at that SHA, unless a 2a
  file is named, which is `claude/ot129-pq-2a-signer` @ `074d057831cb9b35737311caecfb18298f34bffb`.
- **Relay / dispatch:** RELAY 605, `Plans/RELAY-QUEUE.md`; it names
  `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md` and the branch/RETURN above.
- **RAG:** `http://127.0.0.1:8404/health` was unreachable (connection refused); fell back to `git show`, grep and
  read. Not a blocker.

## Verdict

| # | Re-check item | Verdict |
|---|---|---|
| 1 | Kernel-only writing of `NEOTRUST1` actually built | **CLOSED as a design finding; OPEN as a rung.** §4.2 no longer asserts it: it says it is not built, names a kernel-private object and one negative test per syscall, and freezes the format only after the tests pass. But §4.2 puts those tests in 2b.1, which §7 calls **host only**; no kernel rung builds the mechanism before the format freeze. |
| 2 | The stored root authenticated | **CLOSED for the record's chain; OPEN at §4.6.** §4.1 stores the signed rotation chain and re-verifies it with `TrustedRoot::advance_all`, which fixes 1b. But §4.6 trusts a newer **anchor** without proving it was reached from the stored chain, so a release-key-signed kernel can replace the **root pair** without a root-key rotation. |
| 3 | Root-at-admission can't strand a device | **CLOSED.** §4.5 moves the root and the floors at mark-good, stores the update's rotations as pending, checks the candidate against them, and keeps the old slot verifying under the current root until the new one is good. |
| 4 | Boot-check inputs and artifact checks specified | **CLOSED.** §4.3's `verify_bootable` takes the root, object, product/platform and epoch floor, and has **no sequence or clock parameter**; `min_installed_sequence` and expiry are admission-only. §4.4 names the artifact check at select and at boot. |

**Overall:** 1b (stored root) is fixed, 2b (root-at-admission) and 2c (boot inputs/artifacts) are fixed, and 1c
(kernel-only writer) is now correctly stated as unbuilt and specified. Two open items remain before the THINK is
a build spec: the §4.6 newer-anchor rule is a root-replacement path (item 2), and the store's per-syscall tests
have no kernel rung (item 1). 2b.0 (the image-target measurement) is unaffected and can proceed.

---

## 1. Kernel-only writing — the design is now honest, the build has no rung

### 1a. What the revision fixed

§4.2 no longer claims the writer exists. It says plainly "It is not built today, and the settings store is the
wrong model" (`THINK:113-117`), explains why `/neofs/.system/` is not enough (the `SystemStore` cap is minted into
neo-init, and the WM is the settings store's writer, `THINK:114-116`), and specifies the replacement:

- a **kernel-private object in NeoFS**, with the refusal on the **resolved object**, not the path text
  (`THINK:119-124`);
- every userland path operation, including reads, create, write, truncate, unlink, rename and directory listing,
  and **even for `SystemStore`** (`THINK:124-126`);
- **one negative test per syscall**, as `SystemStore`'s holder and as an ordinary process, before the record
  format is frozen (`THINK:127-128`);
- a sealed raw region as the fallback if NeoFS cannot refuse at the object, which goes back to the PM because it
  changes decision 3(e) (`THINK:130-132`);
- one writer: the verification worker, one request in flight (`THINK:134-137`).

That is the right shape, and it removes the false assertion that was FAIL 1c. The substance of my old concrete
input (as the `SystemStore` holder, unlink or truncate the record) is now explicitly the test case.

### 1b. Open — the rung that builds it

§4.2 says "**2b.1's** first task is the mechanism and one negative test per syscall" (`THINK:127-128`). §7's rung
table says 2b.1 is "The trust state, **host only**" — format, byte oracle, two-copy selection, monotonic rules,
power-cut model (`THINK:300`). The first kernel rung is 2b.3 (`THINK:302`), and it depends on 2b.2, which depends
on the 2b.1 format. So the gate "the format is not frozen before the per-syscall tests pass" (`THINK:128`,
`THINK:317`) has no rung that can run a syscall test before the format is used.

A host test can exercise a pure decision function — the current `.system` rule has exactly that shape
(`kernel/src/fs/private_tree_logic.rs:192-199`, `store_check`, with a host KAT) — but "as `SystemStore`'s holder
and as an ordinary process" is a kernel handle-table test, not a host one. The mechanism's logic can be host-tested
in 2b.1; the refusal at the object and the per-syscall cases cannot.

**Fix (one of):**
- make 2b.1 kernel-touching for this task (its gate/review then changes from "host only" to the kernel gate); or
- keep the pure decision and byte oracle in 2b.1, move the object-level mechanism and the per-syscall tests to a
  named kernel rung (2b.3 or a 2b.1a), and freeze the format only after that rung, not at 2b.1.

Also state that the **installer's first record write** in 2b.3 goes through the same single writer, or that 2b.3
runs before any worker exists and no other writer can run concurrently. §4.2 says the worker is the only reader
and writer (`THINK:134-137`), while §7 has the installer writing the first `NEOTRUST1` (`THINK:302`); name the
hand-off in 2b.3's dispatch.

### 1c. Citation correction, not a verdict change

The `.system` guard is not at `kernel/src/arch/x86_64/syscall.rs:10178-10190` (`THINK:114`). On current `main` it
is `private_tree_check` at `kernel/src/arch/x86_64/syscall.rs:10336-10360`: it normalizes the path, asks
`holds_system_store()` at `:10340-10342`, and refuses with `EPERM` at `:10356-10359`. The cap is minted by
`root_system_store_cap()` at `kernel/src/sched/process.rs:1514-1519` and installed into neo-init at
`kernel/src/main.rs:1193-1197`; not at `process.rs:1055-1059` (`THINK:115`). The fact the note relies on — the WM /
neo-init can reach `.system` — is unchanged.

---

## 2. Stored root — the chain is authenticated; the anchor rule is the new hole

### 2a. CLOSED — the record now stores and re-verifies a signed chain

§4.1 replaces the unsigned 5,264-byte body with the **signed rotation chain** from the compiled anchor to the
current root (`THINK:89-91`, `THINK:98-100`). This is the right fix. `TrustedRoot::advance` decodes the two
envelopes over the same body, checks the new root pair and the old root pair, requires the new version to be exactly
the current one plus one, refuses any counter going down, and requires a release-pair change to be a key-version
change (`userland/signed-manifest-core/src/verify.rs:110-142`). `advance_all` applies them in order and changes
nothing on a failure (`verify.rs:144-151`). Re-verifying the chain from the anchor at every boot is an
authenticated root: a writer who puts a higher-version body in the record cannot make it verify without the old
root key and the new root key.

The size is consistent with the 2a format: a root body is 5,264 bytes, an envelope is `16 + 5,264 + 4,763 =
10,043` bytes (`userland/signed-manifest-core/src/envelope.rs:33-41`, `:75`;
`root.rs:21`), and a rotation is two envelopes
= 20,086 bytes; eight rotations is 160,688 bytes and sixteen signature pairs (`THINK:102-105`). The floors are
honestly labelled **provenance only** (`THINK:93-94`, `THINK:109-111`), which is the correct claim once §4.2's
writer exists.

### 2b. OPEN — §4.6 trusts a newer anchor without proving it from the chain

§4.6 says: "The anchor is newer than the record's root (a new kernel with a newer anchor): the anchor is the
trusted root and the stored chain is dropped" (`THINK:217-219`). The anchor is the root metadata object the kernel
was built against (`THINK:213`), and `TrustedRoot::anchor` accepts it on its own self-signature by the root pair it
names (`verify.rs:86-101`). The kernel bytes are authenticated by the **release** manifest, not by the root key.
So the chain that §4.1 now stores can be bypassed by a kernel that carries its own anchor.

**Concrete input (root replacement with a compromised release key):**

1. The device has record root `R1` (root version 1, release pair `P_rel1`, epoch `E`), and the attacker has
   `P_rel1`'s private key but not `R1`'s root key. This is the compromise a root rotation exists to recover from.
2. The attacker builds `R2'`: root version 2, the **same** release pair `P_rel1` and release key version, a new
   root pair they hold, self-signed. `RootMetadata::check` allows this (root != release, versions consistent,
   `userland/signed-manifest-core/src/root.rs:61-79`).
3. The attacker builds kernel `K2'` with `R2'` compiled in, and a release manifest signed by `P_rel1` whose
   artifact list contains `K2'`. No rotation is included.
4. The running `R1` kernel's installer verifies the manifest under `R1` (`verify_release`, `verify.rs:178-221`),
   places `K2'`, and records the slot `placed` with **no pending rotations** (`THINK:206`).
5. On the next boot, `K2'` reads the record: root `R1`, no pending rotation. Its anchor `R2'` has a higher root
   version, so §4.6 **trusts `R2'` and drops the stored chain** (`THINK:217-219`). §4.3 then checks the slot's
   manifest under the current root (`THINK:149`). Because `R2'` kept `P_rel1`, the manifest still verifies: same
   `release_pair_id`, same `release_key_version`, same signatures (`verify.rs:193-200`). The slot boots.
6. On mark-good the record's root becomes `R2'` (`THINK:206`). The attacker's root pair is now the device's root,
   and the old root key has been bypassed without ever signing a rotation.

The per-slot field "the root version it was admitted under" (`THINK:95`) is stored but not used by §4.3's boot
rule; it is the field that would expose the jump.

**Fix:** when the anchor is newer than the record's root, require the record's **pending rotations** to advance
the record's root to exactly the anchor — root version **and** body — before trusting it:
`anchor == advance_all(record.root, pending_rotations)`, otherwise refuse and keep the old root / admission off.
Equivalently, have the installer verify the new kernel's anchor against the rotation chain before placing it. A
fresh install with no readable record may still trust its compiled anchor (initial trust), and the "record's chain
reaches past the anchor" case (`THINK:215-216`) is unchanged. The 2b.4 update path could add the same check later,
but §4.6 is the boot rule and should be correct on its own.

This is not a reopening of 1b: the stored chain is authenticated. It is the anchor source of trust that is not.

---

## 3. Root-at-admission — CLOSED

§4.5 retracts the old "the root moves at admission … delaying it helps nobody" and moves **both the root and the
floors** to mark-good (`THINK:184-194`). The update's rotations are stored as **pending**, the candidate slot is
checked against the root they lead to, and the old slot keeps verifying under the current root until the new one
is good. The order table makes the record claim no more than has happened, per operation (`THINK:201-209`). A
power cut before mark-good therefore leaves the old root and the old good slot bootable; the candidate's root is
recoverable from the pending rotations. That closes my 2b stranding case. The revocation latency is stated and
made decision 7 (`THINK:196-199`, `THINK:361-362`).

**Residual for 2b.1/2b.4, not a re-open:** if a trial slot fails after `placed`, its pending rotations must be
discarded, not left to be applied to a later candidate; the THINK's order table does not name that reset. The
record format should make pending rotations per-slot or explicitly cleared on a failed trial.

---

## 4. Boot-check inputs and artifact checks — CLOSED

§4.3 defines `verify_bootable` as a separate entry point taking the root, the object, the product and platform and
the epoch floor, with **no sequence or clock parameter at all** (`THINK:157-160`). The table states the
consequences: sequence is not compared, `min_installed_sequence` is not checked (it is an upgrade-path rule
already applied at admission), and expiry is not checked (freshness is for admitting, not for running)
(`THINK:146-155`). That closes the 2c input contract: a caller cannot mis-feed `installed_sequence = 0` or a
`None`/wrong clock into a weaker or stricter check.

§4.4 closes the artifact half: at select, every artifact is read back and checked with `check_artifact`, and a
mismatch leaves the slot `placing`, which is never bootable (`THINK:171-172`; `verify.rs:230-260`); at boot, each
artifact is hashed against the manifest as the kernel reads it, and a mismatch fails that slot
(`THINK:173-174`). The kernel image that is doing the checking cannot check itself, and the note says so
(`THINK:175-177`), which is the honest limit already in §1.

**Residual for 2b.4, not a re-open:** "hashing as it loads" needs a defined granularity if the kernel demand-pages
the userland image — whole-file before execution, or per-page against a whole-file check — and the slot's stored
manifest SHA-512 (`THINK:95`) should be compared with the record before the manifest is used. Both are 2b.4
details; 2b.4 is already blocked on S13/S14.

---

## 5. The other relay-597 1d items

All four are addressed in the revision; no new defect found beyond §4.6 above.

| 1d item | Where | Verdict |
|---|---|---|
| A newer anchor than the record's root was undefined | §4.6 `THINK:217-219` | Defined (anchor wins, floors kept) — but the rule is the §4.6 hole in item 2 |
| The read/plan/write was not serialized | §4.2 `THINK:134-137` | Addressed by the one-worker queue; the installer's first write still needs the 2b.3 hand-off named (item 1b) |
| The record-vs-act order was stated two ways | §4.5 `THINK:201-209` | Addressed by one per-operation table; record last for a fresh install, record-then-place for an update |
| Revocation latency was not a stated limit | §4.5 `THINK:196-199`, decision 7 `THINK:361-362` | Addressed and accepted as a policy choice |

Two more citation corrections (not verdicts) for the THINK's build spec:
- the sealed log region is `kernel/src/drivers/block/write_guard_logic.rs:11`, `:55-62`, not
  `kernel/src/write_guard_logic.rs` (`THINK:131`);
- `refuse_guard_off_image` is at `tools/xtask/src/main.rs:9410` and the `CARGO_TARGET_<TRIPLE>_RUSTFLAGS`
  append at `:11796` on current `main`, not `:9154-9183` / `:11500-11510` (`THINK:227`, `THINK:247`). The facts
  hold; the line numbers are stale.

---

## Recommendation

- **2b.0:** can proceed. It is the measurement rung and does not depend on the record format or the anchor rule.
- **2b.1:** do not freeze `NEOTRUST1` at the end of a host-only rung. Decide 1b's rung first: either make the
  store mechanism a kernel task in 2b.1 (with its gate), or keep the pure decision/byte oracle in 2b.1 and make
  the object-level mechanism plus the per-syscall tests a named kernel rung before the freeze.
- **2b.2/2b.4:** fix §4.6's newer-anchor rule before the boot check is implemented: require the anchor to equal
  `advance_all(record.root, pending_rotations)` (or the installer to verify it against the chain), and use the
  per-slot admitted-root version. The record already has the fields; the rule is what is missing.

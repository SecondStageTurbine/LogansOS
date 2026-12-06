<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 597 — OT-129 rung 2b design read (Dexter)

**MODEL:** DeepSeek (Dexter), high. Design read only: no code, no QEMU, no close-gate run (the relay calls this a
docs-only RETURN). **This is a design read, not a security review of built code.**

- **Reviewed:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on `claude/ot129-pq-2b-think` @
  `7792c24ef3a2161d5dc2e5b67ae24fdd7ee127be` (one file). All THINK line numbers below are that file.
- **RETURN branch:** `codex/pq2b-design-dexter`, based on `origin/main` @
  `fcc2e4f811d91cc517365516c10334dda1b3fab0`. The code citations are the THINK's own tree
  (`claude/ot129-pq-2b-think`), because the THINK cites line numbers from it; they are not claimed to be
  `origin/main`'s current line numbers.
- **Relay / dispatch:** RELAY 597, `Plans/RELAY-QUEUE.md:436`. The relay names
  `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`; that dispatch carries relays 576–578 and does not itself
  contain 597, so the task text is the queue line above.
- **RAG:** `curl --max-time 5 http://127.0.0.1:8404/health` was unreachable in this session (connection refused).
  Fell back to `git show` + grep/read. Not a blocker.

| # | Check | Verdict |
|---|---|---|
| 1 | `NEOTRUST1` cannot be rolled back or forked by a crash, a torn write or userland | **FAIL** — the two-copy/generation protocol passes for a single serialized writer; the kernel-only writer and the record's root authentication do not |
| 2 | The boot check allowing same-epoch A/B fallback is safe | **FAIL as written** — the epoch rule itself is the right one; §4.3's root-at-admission rule can strand the device, and the boot-check inputs/artifact checks are underspecified |
| 3 | The kernel verifier's stack and worker plan is bounded | **PASS, with conditions** — 192 KiB + guard, one worker; the per-thread stack mechanism and the hand-off bound must be pinned in 2b.0 |
| 4 | Nothing in 2b.0–2b.3 depends on the unbuilt OT-51/S13/S14 | **PASS** — 2b.4 is the first rung that names them |

**Overall:** points 3 and 4 stand. Points 1 and 2 need design changes before 2b.1's record format is frozen. 2b.0
(the image-target measurement) can still run: it does not depend on the record format, and its kernel-target
measurement is the input to section 3. 2b.1 should wait for the root/chain and kernel-only-writer decisions.

## 1. FAIL — §4.1–§4.4: two copies are sound, but "kernel-written only" is not established and the stored root is not authenticated

### 1a. PASS for the narrow crash/torn-write protocol

`userland/settings-core/src/lib.rs:447-478` is the model the THINK borrows: `select` decodes both copies and picks
the valid one with the higher generation, with `a` winning an equal-generation tie (`:447-467`); `plan` writes only
the copy not holding the current record, at `current + 1`, and refuses on `checked_add` overflow (`:469-478`). A
crash during a write therefore leaves the current copy intact, and a torn copy fails its 16-byte checksum rather
than being selected. The floors only rise, so losing the newer copy leaves the device at the older state, not a
lower one. That part is sound for one serialized writer.

### 1b. FAIL — the record's root is only the 5,264-byte body; the boot rule cannot verify "reached from it"

The record stores "Trusted root metadata (the 5,264-byte body)" (`THINK:80`), not the signed root envelope and not
the anchor→current rotation chain. At boot the note requires "the stored root must be the anchor or a later version
reached from it" (`THINK:123-124`), but a 5,264-byte `RootMetadata` body carries no signature of its own and no
rotation that links it to the anchor. A writer who can alter the record can therefore put a higher-version root body
naming its own root/release pair, recompute the 16-byte checksum (`THINK:84` explicitly says it is not a security
boundary), and the kernel's version comparison passes because the forged version is higher. `verify_release` then
reads `trusted.release` from that forged body (`verify.rs:191-200`), so a release signed by the writer's pair is
accepted. This is **root-key replacement**, not just a floor rollback.

Fix: store the anchor→current rotation chain in the record (or a bounded equivalent) and re-verify it at boot with
`TrustedRoot::advance_all` (`verify.rs:144-151`), or authenticate the record with a key/MAC the writer does not
hold. If the record is deliberately trusted only by provenance (the kernel wrote it), then 1c must be a real
guarantee, and the note should say so instead of "the content is checked against the anchor" (`THINK:84`) — the
anchor check only constrains the root version, not the floors.

### 1c. FAIL — "kernel-written only" is asserted, not built; the existing `.system` guard is held by the userland WM

The note says only the kernel writes the record and "no file capability reaches it", then admits the NeoFS check is
"not checked" (`THINK:88-89`, repeated at `THINK:259`). The existing path rule for `.system` is `system_store_check`
(`kernel/src/arch/x86_64/syscall.rs:10178-10190`): a path under a mount's `.system/` is `EPERM` unless the process
holds `SystemStore`. That cap is minted into neo-init (`kernel/src/sched/process.rs:1055-1059`), and the WM is the
userland writer of `/neofs/.system/settings.a`/`.b` (`userland/settings-core/src/lib.rs:8-27`, `:8` "The WM is the
store's only writer"). If `NEOTRUST1` uses the same `.system` store, the WM/neo-init can open, write, truncate and
unlink it. If it uses another path, NeoFS has no per-user ownership; the inode rights are per-file, not per-caller
(`kernel/src/fs/neofs/inode.rs:418-419`, `:2010-2024`), and the `.system` guard does not apply.

Concrete input (as neo-init/WM, the `SystemStore` holder): `unlink` `/neofs/.system/neotrust1.a` and `.b`, which
drops the device to the anchor with zero floors (`THINK:125-129`); or, if the kernel creates the record writable (the
note does not say it creates it read-only), open `.a` with `O_WRONLY|O_CREAT|O_TRUNC` and write a well-formed record
with `generation = current + 1`, `policy_epoch = 0`, `good_sequence = 0`, the anchor root body, and a recomputed
checksum. The syscall check returns `Ok` (`syscall.rs:10184-10190`), `select` accepts the higher generation
(`settings-core/src/lib.rs:449-467`), and the boot check then runs on the forged state or on the anchor. That is the
userland rollback the relay asks about.

Fix: name the storage. Either a kernel-private inode/path with a refusal that applies even to `SystemStore` and
covers create, write, truncate, unlink and rename, or a record authenticated by something userland cannot forge.
"Same as settings" is the wrong writer model: settings deliberately has a userland writer; `NEOTRUST1` cannot reuse
that path and cap unchanged.

### 1d. Other findings in §4

- **"Stored root below the anchor is refused" is undefined** (`THINK:123-124`). A newer kernel can compile a newer
  anchor than the record's root. Does the kernel ignore the record (falling back to the anchor with zero floors,
  `THINK:125-129`) or refuse to boot? The first is a silent floor drop, the second a brick after a kernel update.
  Name the behavior and the migration path.
- **The read/plan/write is not serialized.** Two kernel callers can both read `A` at generation N and `plan` `B` at
  N+1 with different states; the last write wins, but a caller can return a verdict for a state that was not
  persisted. Add a `SwitchMutex` around the read-plan-write or a single writer thread. The existing installer path
  has no global install lock around `installer::install` (`kernel/src/installer_ui.rs:151-188`), so "only the
  kernel" is not the same as "one writer".
- **The record-vs-act order is stated two ways.** §4.3 says "new record … sync, then act" (`THINK:121-122`), while
  2b.3 says the installer copies/checks the parts and then writes the first `NEOTRUST1` (`THINK:207`). For 2b.3 the
  latter is the safe order (record last); for 2b.4 the note must pin the order per operation so a crash cannot leave
  the record claiming a placement that never happened.
- **Revocation latency is not stated as a limitation.** The epoch floor moves at mark-good (`THINK:102`, `:116-118`),
  so a revoked lower-epoch release remains bootable until a higher-epoch release is marked good. If the
  higher-epoch release cannot boot, the device stays on the revoked release. The note is honest that revocation
  takes effect "once a device marks that release good" (`THINK:104-106`), but the research's "cannot roll back a
  revoked trust policy" is only met after mark-good. This is a PM policy decision (move the epoch floor at
  admission with a recovery path, or accept the latency); it is not a crash/torn-write defect.

## 2. FAIL as written — §4.2–§4.3: the epoch rule is right; the root-at-admission rule, the boot inputs and the artifact check are not

### 2a. PASS for the narrow epoch/sequence rule

`verify_release` refuses `manifest.policy_epoch < device.policy_epoch` and `< trusted.policy_epoch`
(`verify.rs:203-205`), then refuses `manifest.sequence <= device.installed_sequence` (`:206-208`). The boot entry
the note proposes drops only the sequence comparison (`THINK:109-112`), so an older same-epoch slot remains
permitted while a lower-epoch slot is refused. That is the research's "recovery may choose an older *permitted*
deployment but cannot roll back a revoked trust policy" (`docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md:658-659`)
and J.c.'s A/B fallback. The rule itself is safe.

### 2b. FAIL — §4.3 advances the root at admission, which can retire the only bootable slot

A rotation is authentic on its own and "delaying it helps nobody" (`THINK:119-120`), so the record's trusted root
moves at admission. But `TrustedRoot::advance` allows a new release pair when `key_changed == version_raised`
(`verify.rs:128-141`) and allows `next.policy_epoch >= current.policy_epoch` (`:131-134`). After such a rotation, the
running slot's manifest no longer matches the trusted root: `manifest.release_pair_id != trusted.release.pair_id()`
or `release_key_version != trusted.release_key_version` is `UntrustedReleaseKey` (`verify.rs:193-199`), and
`manifest.policy_epoch < trusted.policy_epoch` is `PolicyEpoch` (`:203-205`). If the new release under the new root is
not yet marked good, the old slot is the only bootable one. A power cut between the rotation admission and the new
mark-good leaves no bootable slot.

Concrete input: record root v1 / release key v1 / epoch floor 5; a verified rotation to root v2 with release key v2
and `policy_epoch = 6` is admitted; power is cut before a v2-signed release is marked good; next boot tries the old
slot signed by v1 at epoch 5 and gets `UntrustedReleaseKey` (pair/key version) or `PolicyEpoch`. The note's
"delaying it helps nobody" is false for this case. Fix one of:

- advance the root only at mark-good, with the rotation carried in the update until the new release is good;
- keep the old root (and its release pair/epoch) accepted for already-admitted slots until a release under the new
  root is good — the research's "rotation overlaps verification" (`RESEARCH…:786`);
- or restrict runtime rotations to root-key-only (unchanged release pair and `policy_epoch`) and state that a
  release-key/epoch rotation is only admitted together with a release that will be marked good before the old root
  is dropped.

The note also does not say which root the boot check uses (the current root or the slot's). If the current root,
the above is the result. If the slot's root, the kernel needs a trusted root history and a revocation check; a
5,264-byte body alone is not that (1b).

### 2c. FAIL — the boot-check input contract is not defined, and the artifact digests are not in the boot table

- `verify_bootable` "shares every check with `verify_release` except the sequence comparison" (`THINK:109-112`).
  `verify_release` also checks `device.installed_sequence < manifest.min_installed_sequence` (`verify.rs:209-211`).
  The `Device` doc says `installed_sequence` is 0 if none is installed (`verify.rs:163-164`). If the boot caller passes
  0 for a slot whose `min_installed_sequence > 0`, the slot fails `TooOldToUpgrade` even though the sequence
  comparison was dropped. The table says "sequence — not compared" (`THINK:101`) but does not define the boot
  `Device`. Specify: pass the slot's sequence (or skip the min-installed check too) and the record's epoch floor;
  say whether `now` is `None` at boot, since expiry is shared with `verify_release` (`verify.rs:215-221`).
- The boot table (`THINK:98-102`) checks signatures, key/epoch and sequence but not the slot's artifact digests.
  `verify_bootable` sharing `verify_release` does **not** check artifacts; `check_artifact` is a separate call
  (`verify.rs:230-260`). A torn write of the slot's kernel/userland bytes leaves the manifest signature valid but
  the bytes corrupt; the boot check as specified would accept the slot. The 2b.3 installer checks each part's SHA-512
  as it copies (`THINK:207`), but 2b.4's select/boot must call `check_artifact` for each slot file. The research's
  "interrupted write" gate needs that check; it should be named in 2b.2's pure function and 2b.4's boot step, not
  left to the 2b.3 copy loop.

## 3. PASS, with conditions — §3: the stack and worker are bounded on paper; 2b.0 must pin the mechanism

**The bound.** `STACK_BYTES_VERIFY` is 160 KiB (`userland/pq-core/src/mldsa87.rs:36`) and `STACK_MARGIN` is 16 KiB,
so `STACK_BYTES = 160 + 2×16 = 192 KiB` (`userland/signed-manifest-core/src/verify.rs:69-74`). One dedicated worker
with that stack plus a guard page (`THINK:59-62`), and the verifier's own entry check refuses with `StackTooSmall`
when less remains (`verify.rs:57-66`). The signed object is bounded too: the envelope body cap is 64 KiB
(`envelope.rs:39-41`), plus the fixed signature section. A wrong stack size is an error, not an overflow. This is a
bounded design.

**Condition 1 — the per-thread stack mechanism.** The current kernel `Thread::new` allocates
`vec![0u128; STACK_WORDS]` at the global `STACK_SIZE = 32 KiB` (`kernel/src/sched/thread.rs:58`, `:66`, `:313-318`);
the only 256 KiB variant is behind `neo-test-arthur-real-brain-boot` (`:60-65`). The THINK's §10 admits the scheduler
fit is not established (`THINK:260-262`). 2b.0 must add a per-thread stack-size constructor (or a dedicated static
stack) and prove it on the kernel target. Do **not** raise the global `STACK_SIZE`: that gives every kernel thread a
192 KiB stack, a thread-count-proportional increase, not the one worker the plan describes.

**Condition 2 — the hand-off must be a bounded kernel copy with a bounded queue.** The note says "a caller hands it
the object and sleeps until the verdict" (`THINK:60`), but a kernel worker has no caller pmap; reading the caller's
user buffer directly is not established. Bind the hand-off to `HEADER_LEN + MAX_BODY_LEN + SIGNATURES_LEN`
(`envelope.rs:33-38`, `:41`) copied into a kernel-owned buffer, and bound the queue to one in-flight request (or a
fixed size). Otherwise "one worker" is not a bound on memory. The 2b.0 measurement should include this copy.

**Condition 3 — the kernel-target measurement.** The 160/192 KiB figures are the user-target measurement; the THINK
says the kernel target is not measured (`THINK:65-67`, `:204`, `:258`). 2b.0 must measure it and resize the worker
stack from the measurement, not silently reuse the user constant. If the kernel-target build or size is unacceptable,
the note's fallback B is the PM's decision (`THINK:68`, `:237-238`).

## 4. PASS — §7: 2b.0–2b.3 do not depend on OT-51/S13/S14

The rung table's dependency chain is clean for the first four rungs:

- **2b.0:** `#162` and rung 2a landed (`THINK:204`). `#162` is the 2a primitive PR, not OT-51.
- **2b.1:** 2b.0's API (`THINK:205`), host only.
- **2b.2:** 2b.1 (`THINK:206`), host only. `verify_bootable` is a pure function here; wiring it to a boot is 2b.4.
- **2b.3:** 2b.2 and the section 3 decision (`THINK:207`). Fresh-install admission into slot A. The installer already
  writes slot A only (`kernel/src/installer.rs:22-28`); slots A and B are preallocated, only A is written
  (`tools/xtask/src/esp_template.rs:36-47`). No slot B, no activation flip, no tries counter, no UEFI variable, no
  "boot good" — all of those are 2b.4's `Not startable` list (`THINK:208`). The installer's existing BLAKE3 pin is
  kept as a second check (`kernel/src/installer.rs:61`, `:132-151`).

I found no 2b.0–2b.3 dependency on OT-51 slice 1, S13 or S14. 2b.4 is correctly the first rung that names them, plus
the UEFI variable writer and S14's design.

**Two integration notes, not dependency failures:**

- **The signed manifest's route into the installer is not stated.** 2b.3 says "the installer verifies the bundle's
  manifest against the compiled anchor" (`THINK:207`). The installer's current bundle manifest is `NEOINST1`
  (`kernel/src/install_bundle_logic.rs:2`, `:59`, `:230-233`; `kernel/src/installer.rs:130-151`), while the 2a signed
  manifest is the `NEOSIG1` release envelope (`userland/signed-manifest-core/src/envelope.rs:31`). The note does not
  say whether the signed release manifest is a bundle part and how its artifact list relates to `NEOINST1`'s part
  table. This is not OT-51/S13/S14, but the 2b.3 dispatch must specify it, or the installer cannot know what it is
  verifying.
- **2b.3's "mark good" is the installer's successful install, not a first boot** (`THINK:116-118`). That is within
  2b.3 and does not need S13, but the first boot after a fresh install has no fallback if the installed system is
  broken; the installer can re-run. State that as a 2b.3 limitation.

## Recommendation

- **2b.0:** can proceed. It is the measurement rung and does not depend on the record format. Add the per-thread
  stack-size/scheduler measurement to its scope (condition 1/3).
- **2b.1:** do not freeze `NEOTRUST1` until 1b/1c and 2b are decided: the record must carry an authenticated root
  (chain or MAC) or have a real kernel-only writer, the read-plan-write must be serialized, and the root/epoch
  advance timing must not strand the device.
- **2b.2/2b.4:** add the boot `Device` input contract and the per-artifact `check_artifact` step to the boot/select
  path before 2b.4 is dispatched.

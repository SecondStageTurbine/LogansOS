<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-128 T0c, the hardware facts behind the tier choice

**Status:** design for T0c, branch-only (`backup/ot128-t0c-think`), written while relay 792 re-reads T0b. It builds on:
- T0a, `userland/tier-core`, cleared at `82a7fa6f8`;
- T0b, `SYS_MACHINE_REPORT`, under re-check at `be385d446`;
- `docs/NOTE-2026-12-07-ot128-t0-tier-picker.md`, whose "For T0c" paragraph raised the problem this THINK settles;
- `docs/THINK-2026-12-04-arthur-on-the-gpu.md` §2.10, the tier picker.

T0c is the rung that stores the owner's choice and the machine's facts, applies the choice at boot, and shows it.
This THINK covers two questions the PM asked first:
1. **What core count can be fingerprinted**, given that T0b's count is an instantaneous snapshot.
2. **What the picker does when the fingerprint changes** between boots.

It also covers what follows from those: what is stored, where, and how each piece is tested. Every decision below has
a recommendation; under the standing rule for OT-128's later questions, the PM can take them without asking J.c.,
except where a section says otherwise.

## 1. The problem: T0b reports "now", the fingerprint needs "this machine"

`tier-core::fingerprint` hashes four facts: RAM in whole GiB, the CPU feature bits, the core count, and usable GPU
memory in whole GiB. T0a assumes they "don't move between boots of the same machine". Read through T0b, three of the
four can move without the machine changing:

| Fact | What T0b reports | How it can move on the same machine |
|---|---|---|
| Cores | CPUs up right now: the caller plus every ready bit set | A CPU quiescing for a TLB shootdown reads as down. An AP that is slow at bring-up (the degraded timeout path in `smp::bring_up_aps`) is missing, then joins later. Either reads as "hardware changed" and shows the owner the proposal again for nothing. |
| CPU features | The intersection over the CPUs up right now | When a CPU drops out of "up", it drops out of the intersection. On a mixed part the intersection can briefly *gain* a feature that CPU lacks. |
| RAM (GiB) | The sum of Limine's usable entries, then `>> 30` | The usable total depends on firmware reservations: graphics stolen memory (a firmware setting), and runtime-services and ACPI regions that can shift by MiB between firmware versions. Near a GiB boundary, flooring flips the value. |
| Usable GPU memory | 0 today. After G6, the memory of GPUs whose driver passed its logit oracle | Changes when a driver passes or fails its oracle. That is a real capability change, not noise (§3.1). |

A fingerprint that flaps is worse than none. The owner learns that the "your hardware changed" prompt means nothing,
and stops reading it on the boot when it matters.

## 2. Stable facts: freeze them once, at the end of bring-up

### 2.1 Options for the core count

| | Source | Stable between boots? | Means |
|---|---|---|---|
| A | Limine's reported count (`smp::reported_cpu_count`) | Yes, unless firmware or hardware changes | The machine's topology, including any AP our kernel rejects |
| B | CPUs admitted when bring-up finishes: frozen once, right after `bring_up_aps()` returns | Yes on a healthy machine. It drops when an AP fails bring-up, which the boot log already calls degraded. | How many cores this kernel actually got this boot |
| C | A sticky "ever ready" mask: set at a CPU's first ready, never cleared | Grows during boot; its value depends on when it is read | Nothing stable to hash until bring-up is over, which makes it B |
| D | T0b's CPUs up (today's) | No (§1) | The instantaneous count; right for sizing work, wrong for identity |

**Recommendation: fingerprint A; also freeze and report B; keep D for sizing threads.**
- **A is identity.** It answers "is this the same machine?", which is the fingerprint's only job. A rejected AP is
  rejected every boot, so it doesn't make A flap.
- **B is health.** When B is below A, some cores didn't start this boot. That isn't a hardware change, and it is
  never folded into the fingerprint. The picker treats it as a fact to state (§3.3): the larger tier may be slower
  this boot, and the owner is told why, once.
- **D stays what T0b reports,** and the rule uses it only where it needs "how many cores can work now".

### 2.2 Features and RAM, the same way

- **Features: the intersection over the CPUs admitted at the freeze** (B's set). Each CPU recorded its own features
  before it first set its ready bit (T0b F3, `machine_report::record_this_cpu`), so the freeze reads only recorded
  values: no CPUID on other CPUs, no IPI and no wait. A quiescing CPU no longer matters: the frozen set doesn't
  change after bring-up.
- **RAM: compare with a tolerance, rather than hashing floored GiB.** Two readings are the same RAM when they differ
  by less than 1 GiB. That needs the stored value in MiB, not a hash (§2.4). Installed RAM changes in steps of
  4 GiB or more on any machine we target, so a 1 GiB band separates firmware jitter from a real change with room on
  both sides.
- **GPU memory:** as T0b reports it, compared in whole GiB. Its changes are real (§3.1).

### 2.3 Where the frozen facts come from: a record v2, not a new syscall

T0b's record is version 1, 40 bytes. T0c adds **version 2**, a superset:
- `SYS_MACHINE_REPORT` accepts `len == 40` (v1) or `len == 56` (v2), as `SYS_MEM_INFO` does for its v1 and v2;
- v1 callers are unaffected;
- v2 appends three frozen fields after the v1 bytes:

| Offset | Size | Field (v2 only) |
|---|---|---|
| 40 | 4 | CPUs reported by firmware (A) |
| 44 | 4 | CPUs admitted at the end of bring-up (B) |
| 48 | 4 | CPU features usable on every admitted CPU at the end of bring-up |
| 52 | 4 | reserved, 0 |

The freeze is one function, called once from `main.rs` right after `bring_up_aps()`, behind `machine-report`:
- it reads the ready bits and the recorded features once;
- it stores the three values in write-once atomics;
- nothing ever changes them afterwards.

An AP that becomes ready after the freeze is up (D counts it) but isn't admitted (B doesn't). That is the boot-log
"degraded" case. B is the count the kernel had when bring-up decided.

- **Why not add these to v1 now:** T0b is under review as v1. Changing its ABI now would reopen a review that is
  nearly closed, for fields only T0c reads.
- **The byte oracle:** v2 gets its own hand-laid 56-byte record in `tools/machine-report-logic-tests`, alongside v1's.
  - Decoding v1 as v2 is refused (wrong length), and so is the reverse.
  - A v2 record with the reserved word non-zero is refused.

### 2.4 Store the facts, not only their hash

T0a's `fingerprint` is a 32-bit hash. A hash can say "something changed". It can't say what changed, and it can't
compare RAM with a tolerance. **Recommendation:** T0c stores the facts themselves, and compares them field by field.
A new pure function in `tier-core` returns what changed:

```
pub struct Facts { ram_mib: u32, cpus_reported: u32, features: u32, gpu_gib: u32 }
pub enum Change { Same, Grew(Fields), Shrank(Fields), Mixed(Fields) }
pub fn compare(stored: &Facts, now: &Facts) -> Change
```

`Fields` is a bit set: RAM, cores, features, GPU.
- **RAM:** the same within 1 GiB.
- **Cores and GPU GiB:** equal or not.
- **Features:** compared as sets. A gained bit is growth, a lost bit is shrinkage.

`fingerprint` stays in T0a as it is. `Decision.fingerprint` remains useful as a compact "same facts" check in logs,
but T0c's decision no longer depends on it. That is a change to `tier-core`'s `resolve`, so it is a T0c code review
item, not a change to the cleared T0a.

## 3. When the facts change between boots

The rule in one line: **never load something that no longer fits, never change the owner's setting, and say what
changed once.**

### 3.1 Classify the change

| `compare` says | Meaning | This boot runs | Shown to the owner |
|---|---|---|---|
| `Same` | Nothing changed (RAM within 1 GiB) | The choice, as today | Nothing |
| `Grew` | More RAM, more cores, a new feature, a usable GPU | The current choice. Under `auto`, the old proposal if it still holds; a larger tier is proposed but isn't `ready` until it is measured on this machine (§3.2). | "This machine can now run {tier}" once a measurement makes it `ready`. Until then, nothing: there is no proposal to make yet. |
| `Shrank` | Less RAM, fewer cores, a lost feature, a GPU no longer usable | Whatever still fits. A choice that no longer fits or lacks a feature falls back to Q **this boot**, before loading. A pin is kept as the setting. | What changed and what runs instead: "Memory went from 32 GiB to 16 GiB; Arthur's larger model needs 20 GiB, so Arthur is using the quick model. Your choice is kept." |
| `Mixed` | Both | As `Shrank` for safety | As `Shrank`, naming every changed field |

Notes:
- **Fewer usable GPUs is a real change.** After an OS update, a driver can fail its logit oracle on this machine.
  The GPU then stops counting, and the owner should hear that, not have it hidden.
- **A falling count of admitted cores (B) is not in this table.** That is health, not identity (§3.3).

### 3.2 The measured speed belongs to the facts it was measured on

The rule's `ready` needs the larger tier's measured decode speed. That measurement holds only for the facts it was
taken under: more cores or a GPU make it faster, and fewer make it slower.
- **T0c stores the speed together with the facts it was measured on.**
- **When the facts change,** the stored speed is discarded. The tier goes back to `needs_measurement`, and the next
  boot that loads it measures it again.
- **The measurement** is the existing generate path's own decode timing, taken during normal use: never a separate
  benchmark run at boot, and never a delay to the first reply.

This is what makes `Grew` safe. The picker doesn't assume more hardware means a tier is fast enough; it measures, and
proposes only on the measured number.

### 3.3 Cores that didn't start (B below A)

That isn't a fingerprint change. The picker states it once per boot where it happens:
- it is in the boot summary and in Settings' machine page: "2 of 16 cores didn't start this boot";
- if a tier is running, its speed estimate is marked as taken on more cores than are running now.

It doesn't change the choice. If the tier is too slow this boot, the owner can step down by hand. Arthur stepping
down on its own, mid-session, is the silent change the vision rules out.

### 3.4 When the new facts are stored

**Recommendation: store the new facts once the change has been presented to the owner, whatever the owner does next.**
- **Presented** means shown in Settings or the boot summary, or spoken by Arthur ("Computer, wake up": the owner may
  never open Settings, so Arthur says it once, in one sentence, when the owner first addresses it that boot).
- **Not storing until the owner accepts** would repeat the same prompt every boot for an owner who decided to keep
  their choice. That trains them to ignore it, the failure §1 is about.
- **Not storing at all until presented** keeps the prompt alive across boots that the owner didn't see: for example,
  a machine that boots, sits unattended and reboots.

### 3.5 A machine that alternates (a dock, an eGPU)

- **What happens:** a laptop docked to an eGPU and then undocked alternates `Grew` and `Shrank` on every change, and
  each one is stated.
- **What v1 does:** it keeps one stored fact set, so this will repeat. Shrinkage is still safe, because §3.1 falls
  back before loading.
- **Deferred:** keeping up to two known fact sets, each with its own choice and measured speed, is deferred until
  there's a GPU tier that a dock can add or remove (after G6). Until then no machine we support has hardware that
  comes and goes between boots in a way the facts see. The THINK records this, so it isn't rediscovered.

## 4. Storage and who may write it

- **The constraint:** `settings-core` values are `u32` with three types (`Bool`, `Choice`, `Minutes`), each
  range-checked. A MiB count, a feature mask and a stored speed are none of these.
- **Recommendation:** T0c adds one type, `Raw32`: any `u32`, no range check, never shown as an editable control. It
  then adds these keys:

| Key | Type | Written by |
|---|---|---|
| `TierChoice` | `Choice` (`tier-core::Choice::to_setting`, 0..=6) | Settings and setup only (WM-only, like `KeyboardLayout`) |
| `FactsRamMib`, `FactsCpus`, `FactsFeatures`, `FactsGpuGib` | `Raw32` | The picker, at §3.4's point |
| `MeasuredMsPerToken` | `Raw32`, 0 = not measured | The picker, after a measurement on the current facts |

- **Why WM-only for the choice:** no client, and that includes Arthur's own process, can change which model runs. The
  vision's "Arthur never changes silently" then rests on a write check, not on a promise.
- **Why the facts keys are picker-only:** they are the picker's private memory, and an owner gains nothing by editing
  them by hand.
- **Settings' key ids are never reused,** per `settings-core`. New ids follow the current highest.

## 5. How each piece is tested

- **`tier-core::compare`** (host KATs, oracles by hand):
  - same facts;
  - RAM ±1 MiB at a GiB boundary (Same);
  - RAM +4 GiB (Grew) and −16 GiB (Shrank);
  - a gained and a lost feature (Mixed);
  - cores ± (Grew/Shrank);
  - GPU 0 → 8 GiB (Grew) and back (Shrank).
- **`resolve` with facts:**
  - Shrank under a pin that no longer fits runs Q, keeps the pin, and says why;
  - Grew under `auto` with an unmeasured tier stays on the old choice with `needs_measurement`;
  - Same with a stored speed is `ready`;
  - changed facts discard the stored speed.
- **The record v2:** the byte oracle in §2.3; v1 unaffected; the kernel's freeze is write-once (a second call
  changes nothing).
- **QEMU, the stability discriminator:** boot with 4 CPUs and read v2. Then have one AP quiesce itself and read again.
  - `tlb_shootdown::quiesce_local_cpu` exists, but quiesces only the CPU that calls it. Getting an AP to call it
    needs a new test-only hook, part of T0c's work: for example, through the fork-join's probe-unit path that C0
    added.
  - The frozen fields (A, B, frozen features) must be equal.
  - T0b's instantaneous count may differ.
  - This is item 5's failure, made a test.
- **QEMU, B below A:** a test-only feature that leaves one AP out of the freeze (as C0's `neo-test-perf-probe-sparse` does, on its branch). B < A,
  the fingerprint facts are unchanged, and the scenario sees the "didn't start" state.
- **The kill-switch:** with `tier-picker` off, the boot model is today's fixed choice, and the product kernel is
  byte-identical (the T0b method: build ID fixed, `-Zlocation-detail=none`, paths remapped).

## 6. Prior art

No survey is claimed here for libraries to borrow from: T0c's pieces are a comparison, four settings keys and a
write-once freeze, and none needs outside code.
- **The design question has outside answers worth reading before the T0c dispatch:**
  - how Windows decides a "significant hardware change" for re-activation (by component, with tolerance, not one
    hash);
  - how systemd's `machine-id` deliberately does not derive from hardware.
- I haven't read either at a raw source for this THINK, so neither is cited as fact here. The T0c dispatch carries
  the survey table (licences and last-commit dates) per the unfamiliar-feature rule if any code or format is taken.

## 7. The decisions, with recommendations

| # | Decision | Recommendation | Why |
|---|---|---|---|
| 1 | Which core count to fingerprint | Firmware-reported (A) | Identity, stable; health (B) reported separately |
| 2 | How the frozen facts reach userland | `SYS_MACHINE_REPORT` v2 (56 bytes), frozen right after `bring_up_aps()` | No new syscall; T0b's v1 review stays closed |
| 3 | Hash or fields | Store the fields; compare with a 1 GiB RAM tolerance | A hash can't tolerate jitter or say what changed |
| 4 | When to store new facts | Once presented, in Settings, the boot summary or Arthur's voice | Never nag; never lose an unseen change |
| 5 | Shrinkage | Fall back to Q before loading; keep the setting; say why | Never load what doesn't fit; never change the owner's choice |
| 6 | Growth | Propose only after measuring on the new facts | No guessing that more hardware is fast enough |
| 7 | Measured speed | Stored with its facts; discarded when they change | A measurement only holds for its machine |
| 8 | Docks and eGPUs | One fact set in v1; two known sets deferred to after G6 | No hardware we support changes that way yet |
| 9 | Who writes the choice | WM-only key | Arthur can't change the model silently, by construction |

None of these relaxes an invariant, spends money or publishes anything, so all fall under the PM's standing authority
to take the recommendation (CLAUDE.md, "Decisions the PM takes on the recommendation").

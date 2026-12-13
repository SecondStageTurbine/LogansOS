<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-128 T0c, the hardware facts behind the tier choice

**Status:** design for T0c, branch-only (`backup/ot128-t0c-think`). **Revision 2** answers relay 823 (Janus,
`Plans/RETURN-2026-12-07-ot128-t0c-think-janus.md`); see "Relay 823, answered" at the end. It builds on:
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
| A | Limine's reported count, **raw** (`smp::reported_cpu_count`, which isn't clamped; T0b's loop clamps only its iteration to `MAX_CPUS`) | Yes, unless firmware or hardware changes | The machine's topology as firmware reports it, including any AP our kernel rejects. CPUs above `MAX_CPUS` (64) are counted in A but can never be admitted or record features; machines beyond 64 CPUs are out of scope for T0c, and A > 64 is stated in the machine page, never silently clamped. |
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
- **But admission can vary between boots** (relay 823 item 1). On a mixed part, if a lower-feature AP misses the
  bring-up deadline on one boot, that boot's intersection *gains* its feature; the same hardware would then compare
  as changed. So **the features are identity only on a complete boot** (§2.5); on a degraded boot they are health,
  like B.
- **RAM is not identity at all** (relay 823 item 4, §2.6). It is compared only through what it decides: whether a
  build fits.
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

The freeze is one function, called once from `main.rs` right after `bring_up_aps()`, behind `machine-report`.

**Admission closes at the freeze, and a late AP never runs** (relay 838 item 1). Revision 3 let an AP that missed the
freeze come up afterwards and take work, which no feature check could cover. Revision 4 closes admission instead:
- **One admission word:** an `AtomicU64`. Bit *i* (1 to 63) is AP *i*, admitted; bit 0 is `CLOSED`. The BSP is
  always admitted and isn't in the word.
- **The AP side**, in `ap_entry`, after `enable_sse` and the `cpu_id` check, before it touches any shared state (the
  same point a rejected AP halts, `smp.rs`):
  1. it reads CPUID and XGETBV, and stores its usable features in its own slot (`Relaxed`);
  2. it sets its bit with a compare-and-swap loop (`AcqRel`) that fails if `CLOSED` is set;
  3. if `CLOSED` was set, it counts itself in `APS_LATE` and calls `halt_forever()`, exactly as a rejected AP does.
     It never initializes its scheduler, never sets its ready bit, and never runs work this boot.
- **The freeze:** one `fetch_or(CLOSED)` (`AcqRel`). It returns the exact admitted set, linearized with every AP's
  CAS: an AP is either in that set or halts. B is the set's population plus the BSP. The frozen features are the
  intersection of the BSP's and every admitted AP's recorded features. They are the features of every CPU that can
  run anything this boot, with no exceptions.
- **An admitted AP that is still initializing at the freeze** is in B and in the intersection, and may become ready
  later. Its *instructions* are safe: its features are in the set. **That is the whole claim** (relay 852 item 1b):
  - Admission says only which CPUs may ever run work, and so which features every one of them has.
  - It does not make AP initialization recoverable. An AP that wedges inside per-CPU init while holding a shared
    resource is the existing CP-29 failure: the global allocator lock is the documented case (`smp.rs`'s
    serialized-bring-up comment, `docs/concurrency-pitfalls.md` CP-29). Another CPU that then allocates waits on that
    lock. Admission neither causes this nor recovers it.
  - The existing guards stay exactly as they are: serialized bring-up, and the ready and shootdown-ready masks, which
    stay the conditions for scheduling and shootdown targets (CP-27). B is admission, not readiness, and replaces
    neither.
  - An admitted AP that merely runs late, holding nothing, costs only speed: B counts it before it does any work.
- **A late AP's registration is removed at the freeze** (relay 852 item 1a). Before launching an AP, the bring-up loop
  registers its LAPIC ID (`apic::register_lapic_id`, `smp.rs`). It unregisters it only for a CPU that bring-up itself
  saw rejected (`APS_REJECTED`). A late AP halts after that loop has returned. Left registered, `cpu_stop::stop_others`
  (which targets every registered CPU) would wait for its acknowledgment and then send it an NMI. With no kernel IDT,
  that is CP-108's third trap. So:
  - **The freeze unregisters every launched AP outside the admitted set:** for each AP the loop registered, if its bit
    isn't in the word `fetch_or(CLOSED)` returned, `apic::unregister_lapic_id`, with a log line ("left offline: not
    admitted by the freeze"). This is the same step the loop takes for a rejected AP, done by the BSP at the one point
    where the admitted set is final.
  - **That covers both cases.** An AP that resumes later and halts, and an AP that never resumes, are both outside the
    set at the freeze, so both are unregistered, whether or not they ever run again.
  - **After the freeze nothing targets them.** They were never ready, so they are never shootdown targets. They are no
    longer registered, so `stop_others` doesn't target them. Nothing re-sends INIT or SIPI.
    - The build checks, by a grep listed in its pitfall table, that no IPI path uses the "all excluding self"
      shorthand, which would reach a halted CPU whether it is registered or not.
    - The window between the bring-up loop returning and the freeze is the same as today's for an AP the loop already
      calls degraded. The freeze runs immediately after the loop, in the same function sequence in `main.rs`, so T0c
      doesn't widen it.
- **XCR0 at the record point:** `enable_sse` applies the BSP's XSAVE policy (#52), and an AP that can't take it is
  rejected there, so XGETBV after it reads the XCR0 the AP will run with. The build checks that this holds; if any of
  that setup moves later in `ap_entry`, the record and the CAS move with it, still before shared state.
- **This replaces T0b's sticky flag** (set at the first ready mark) for T0c's frozen features. T0b's live v1 record
  keeps its own rule.

- **Why not add these to v1 now:** T0b is under review as v1. Changing its ABI now would reopen a review that is
  nearly closed, for fields only T0c reads.
- **The byte oracle:** §2.7, hand-laid here, independent of any code; the build copies it into
  `tools/machine-report-logic-tests` alongside v1's.
- **Publication** (relay 823 item 2): the freeze writes the three values, then sets one `frozen` flag with
  `Release`. A v2 read loads the flag `Acquire` first; before the freeze it returns `EAGAIN`, never a partly
  written set. The v2 record's live fields (offsets 0 to 39: features now, RAM, free bytes, CPUs up) are measured at
  each call, as v1's are, and can differ between calls; only offsets 40 to 51 are frozen.

### 2.4 Store the facts, not only their hash

T0a's `fingerprint` is a 32-bit hash. A hash can say "something changed". It can't say what changed, and it can't
compare RAM with a tolerance. **Recommendation:** T0c stores the facts themselves, and compares them field by field.
A new pure function in `tier-core` returns what changed:

```
pub struct Facts { cpus_reported: u32, cpus_admitted_max: u32, features: u32, gpu_gib: u32 }
pub enum Change { Same, Grew(Fields), Shrank(Fields), Mixed(Fields), Degraded }
pub fn compare(stored: &Facts, now: &Frozen) -> Change
```

`Fields` is a bit set: cores, features, GPU. RAM is not in it (§2.6).
- **Cores (A) and GPU GiB:** equal or not.
- **Features:** compared as sets, a gained bit is growth and a lost bit shrinkage, **only on a complete boot**
  (§2.5). On a degraded boot `compare` returns `Degraded` and nothing is committed.

### 2.5 Complete and degraded boots (relay 823 item 1)

A boot is **complete** when B, the CPUs admitted at the freeze, is at least the stored `cpus_admitted_max` for the
same A. It is **degraded** when B is below it.
- **Rejected APs don't make every boot degraded.** An AP that bring-up rejects (the FPU save policy) is rejected on
  every boot, so it is missing from B every time, and `cpus_admitted_max` never counted it.
- **On a complete boot,** the features are the intersection over the same set of CPUs as last time, or a larger one.
  They are compared, and committed per §3.4.
- **On a degraded boot** (same A, B below the stored maximum), the features aren't compared and nothing is
  committed. The boot shows the health notice (§3.3), and the stored facts and speed stay as they are.
- **When B exceeds the stored maximum** (same A), the stored facts came from a degraded boot (the first one, say).
  The new B, the new features and the maximum are committed quietly: that isn't a hardware change. The stored speed
  is discarded, because it was measured on fewer cores; the next load measures again.
- **When A changes,** that is a hardware change whatever B says, and `cpus_admitted_max` restarts from this boot's B.

**What a degraded boot may load** (relay 830 item 1, relay 838 item 1). On a degraded boot the stored choice is kept,
but before any model is opened the fit and feature check runs against what *this* boot can run:
- **Features:** the build's required features must be in this boot's frozen features. Those are exact. Since
  admission closes at the freeze (§2.3), no CPU outside the admitted set runs anything this boot, so a missing
  low-feature core can't come up late and run work. (Revision 3 also required the stored complete features, as a
  guard against late cores. With admission closed that guard isn't needed, and is dropped.)
- **Memory:** this boot's usable RAM (§2.6).
- **If the check fails,** this boot runs Q, the setting is kept, and the health notice says why: "2 of 16 cores didn't
  start; Arthur's larger model needs AVX-VNNI, which this boot can't guarantee, so Arthur is using the quick model."
  Nothing is loaded that this boot can't run, which is §3.1's rule applied to a degraded boot as to any other.
- **If it passes,** the choice runs. Its stored speed was measured on more cores, and the machine page says so
  (§3.3).

**A core that doesn't start on several boots running** (relay 830 item 1, relay 838 items 2 and 3). The picker
never concludes a core is dead. It notices that the same count has been missing on 3 boots in a row, asks the owner
whether to treat that count as normal, and keeps the question until the owner answers it or the count changes.

**The state** is one `Raw32` settings key, `CoreRun`:
- bits 0 to 1, the state: 0 `Normal`, 1 `Counting`, 2 `Asked`;
- bits 8 to 15, *n*: degraded boots counted in this run;
- bits 16 to 23, *b*: the admitted count the run is about (at most 64).

It is meaningful only for the stored A, and an A change resets it.

**When it changes:**
- once per boot, at classification, right after the freeze;
- on an owner answer, during a boot.

Every transition writes all its keys in **one settings-record write**. `settings-core` writes the whole record to
whichever of its two copies doesn't hold the current generation. A power cut therefore leaves either the old record
or the new one: a transition happens completely or not at all. If a boot's classification write is lost, the next
boot classifies afresh, counting one degraded boot fewer, which only delays the question.

**The state machine.** This boot's B is "complete" when it equals the stored maximum, "refined" when it exceeds it
with the same A, and "degraded at b" when it is below it.

| # | State | Event | Next state | Written (one record) | Owner sees |
|---|---|---|---|---|---|
| 1 | `Normal` | complete boot | `Normal` | no `CoreRun` write; the ordinary comparison's writes if an identity fact changed (facts, speed = 0, the pending notice; §3.4) | the ordinary hardware-change notice, if any; nothing about cores |
| 2 | `Normal` | refined boot | `Normal` | max = B, frozen features, speed = 0 | nothing (not a hardware change) |
| 3 | `Normal` | degraded at *b* | `Counting(b, 1)` | `CoreRun` | the health line (§3.3) |
| 4 | `Counting(b, n)`, n + 1 < 3 | degraded at *b* | `Counting(b, n + 1)` | `CoreRun` | the health line |
| 5 | `Counting(b, 2)` | degraded at *b* | `Asked(b)` | `CoreRun` | the question, pending (§3.4) |
| 6 | `Counting(b, n)` | degraded at *b′* ≠ *b* | `Counting(b′, 1)` | `CoreRun` | the health line |
| 7 | `Counting(b, n)` | complete or refined boot | `Normal` | `CoreRun` = `Normal`, **plus** row 2's keys if refined, **plus** row 1's ordinary comparison writes if an identity fact changed. All in the same record. | the ordinary hardware-change notice, if any |
| 8 | `Asked(b)` | degraded at *b*, including a reboot with no answer | `Asked(b)` | nothing | the question again, once this boot |
| 9 | `Asked(b)` | degraded at *b′* ≠ *b* | `Counting(b′, 1)` | `CoreRun` | the question is withdrawn; the health line |
| 10 | `Asked(b)` | complete or refined boot | `Normal` | `CoreRun` = `Normal`, **plus** row 2's keys if refined, **plus** row 1's ordinary comparison writes if an identity fact changed. All in the same record. | the question is withdrawn; the ordinary hardware-change notice, if any |
| 11 | `Asked(b)` | owner accepts, this boot's B = *b* | `Normal` | max = *b*, frozen features, speed = 0, `CoreRun` = `Normal` | "14 cores is now this machine's normal count." This boot is now complete. |
| 12 | `Asked(b)` | owner accepts, this boot's B ≠ *b* | `Asked(b)` | nothing | "The core count changed since you were asked; nothing was changed." Unreachable by rows 9 and 10, which withdraw the question at boot before it can be shown; kept as a guard. |
| 13 | `Asked(b)` | owner declines | `Counting(b, 0)` | `CoreRun` | nothing more; asked again after 3 more degraded boots at *b* (rows 4 and 5 from n = 0) |
| 14 | any | A changed | `Normal` | facts per §3.4 (a hardware change), max = B, `CoreRun` = `Normal` | the hardware-change notice |

**How the core question and the ordinary comparison compose** (relay 852 item 2a). At boot classification the
picker computes one transaction:
- the core question's transition from this table;
- on a complete or refined boot, the ordinary identity comparison of §2.4 (A, the frozen features, GPU), with its
  writes (facts, speed = 0, the pending notice) as §3.4 defines them.

Both go into **one** settings-record write. So a boot that ends a run (rows 7 and 10) and also finds the frozen
features changed writes the reset, the new features, the discarded speed and the pending notice together. Rows 1, 7
and 10 differ only in their `CoreRun` write.

**Answers with no matching question are ignored.** An owner answer changes anything only in `Asked(b)` on a boot
whose B is *b* (rows 11 and 13). In any other state, `Normal` or `Counting`, an answer writes nothing: a duplicate
accept after row 11, a decline after a withdrawal, or a reply that arrives after rows 9 or 10 withdrew the question.
Row 12 is the in-state guard. These are not rows of their own, because they write nothing.

**What the table settles:**
- **A reboot with no answer** keeps the question (row 8). Revision 3 lost it until boot 6.
- **An answer after the count changed** can't apply to the wrong count: the boot that sees the new count withdraws
  the question first (rows 9 and 10), and row 12 guards anyway.
- **Accepting is undone by the hardware itself.** If the missing core comes back, the next boot is refined (row 2) and
  restores the higher count and the wider features quietly. So an owner who accepts after 3 transient misses loses
  nothing lasting.
- **Why 3.** A one-off miss (a slow AP on a busy host, a firmware hiccup) rarely repeats on three boots in a row at the
  same count, while a core that stays missing repeats every time. On a machine booted daily, 3 reaches the owner
  within a few days. Each degraded boot already shows the health line, so the owner isn't uninformed in between. The
  wording claims nothing about the core ("haven't started on the last 3 boots"), because 3 misses don't prove it's
  dead.
- **The owner decides, never the picker:** lowering the machine's normal count changes what "this machine" is, and
  the vision says Arthur doesn't make those silently.

### 2.6 RAM: compared by what it decides, never as identity (relay 823 item 4)

Usable RAM is Limine's usable total, and firmware decides it. A firmware update or a graphics-memory setting can
move it by a gigabyte or more with no hardware change, and we have no stable installed-memory fact (the kernel has no
SMBIOS parser).
- **So RAM never says "hardware changed",** and no tolerance band is needed. Revision 1's "within 1 GiB" rule and its
  boundary question (is exactly 1 GiB the same?) are gone.
- **RAM matters only through the fit.** Each boot, T0a's fit check runs on today's usable RAM anyway (§3.1).
  - If the current choice still fits, nothing is said about RAM, and the stored speed stands: decode speed follows
    bandwidth, cores and the engine, not the RAM total.
  - If it no longer fits, the boot falls back before loading, and the notice says what is literally true: "Usable
    memory is now 14.2 GiB; the larger model needs 20 GiB." It never claims a DIMM was removed.
  - If a larger tier now fits, it is a proposal that needs a measurement (§3.2), as any growth is.
- **What is lost, deliberately:** a sub-gigabyte RAM loss that doesn't change any fit is invisible. Nothing depends on
  it.

`fingerprint` stays in T0a as it is. `Decision.fingerprint` remains useful as a compact "same facts" check in logs,
but T0c's decision no longer depends on it. That is a change to `tier-core`'s `resolve`, so it is a T0c code review
item, not a change to the cleared T0a.

### 2.7 The v2 record, laid out by hand (relay 823 item 3)

The same machine as v1's oracle (`tools/machine-report-logic-tests` `RECORD`): AVX2 and AVX-VNNI, 31 GiB usable,
27.5 GiB free, 16 CPUs up now, 90,000 MB/s, no GPU. Frozen: 16 CPUs reported by firmware, 14 admitted at the end of
bring-up (a degraded boot), frozen features AVX2 only.

```
offset  bytes                       field
     0  02 00 00 00                 version 2
     4  03 00 00 00                 features now: AVX2 | AVX-VNNI
     8  00 00 00 c0 07 00 00 00     usable RAM 31 GiB = 0x7_C000_0000
    16  00 00 00 e0 06 00 00 00     free 27.5 GiB = 0x6_E000_0000
    24  10 00 00 00                 CPUs up now: 16
    28  90 5f 01 00                 bandwidth 90,000 MB/s = 0x1_5F90
    32  00 00 00 00 00 00 00 00     usable GPU memory: none
    40  10 00 00 00                 A, CPUs reported by firmware: 16
    44  0e 00 00 00                 B, CPUs admitted at the freeze: 14
    48  01 00 00 00                 frozen features: AVX2
    52  00 00 00 00                 reserved, 0
total 56 bytes
```

Bytes 4 to 39 are v1's oracle's, byte for byte; only the version word differs in that range. Each refusal is its own
KAT:
- the 56 bytes with version 1 at offset 0: refused (a v2 length must carry version 2);
- v1's 40 bytes with version 2 written at offset 0: refused (a v1 length must carry version 1);
- lengths 55 and 57: refused;
- reserved word `01 00 00 00`: refused;
- frozen features with an undefined bit (`10 00 00 00`): refused;
- B greater than A (`11 00 00 00` at 44): refused;
- B zero: refused (the BSP is always admitted).

## 3. When the facts change between boots

The rule in one line: **never load something that no longer fits, never change the owner's setting, and say what
changed once.**

### 3.1 Classify the change

| `compare` says | Meaning | This boot runs | Shown to the owner |
|---|---|---|---|
| `Same` | No identity fact changed | The choice, if it still fits today's usable RAM (§2.6) | Nothing, unless the fit changed (§2.6) |
| `Degraded` | Fewer cores admitted than this machine's maximum (§2.5) | The choice **if** it passes this boot's fit and feature check (§2.5); otherwise Q, with the setting kept. Nothing committed. | The health notice (§3.3); after 3 in a row, the question of §2.5 |
| `Grew` | More cores, a new feature, a usable GPU | The current choice. Under `auto`, the old proposal if it still holds; a larger tier is proposed but isn't `ready` until it is measured on this machine (§3.2). | "This machine can now run {tier}" once a measurement makes it `ready`. Until then, nothing: there is no proposal to make yet. |
| `Shrank` | Fewer cores, a lost feature, a GPU no longer usable | Whatever still fits. A choice that no longer fits or lacks a feature falls back to Q **this boot**, before loading. A pin is kept as the setting. | What changed and what runs instead: "The graphics processor is no longer usable; Arthur's larger model needs it, so Arthur is using the quick model. Your choice is kept." |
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

### 3.4 When the new facts are stored, and when the notice ends (relay 823 item 5)

Revision 1 stored the new facts once the change was "presented". That loses a notice: a changed boot renders its
summary, stores the facts, and the machine reboots before the owner looks; the next boot compares equal and says
nothing. **Revision 2 separates the facts from the notice:**
- **The facts are stored at once,** on the boot that sees the change (a complete boot, §2.5). Later boots compare
  against the newest facts, so a second change is seen as itself.
- **The notice is a pending record of its own:** what changed, from what to what. It stays pending, across boots,
  until the owner **acknowledges** it:
  - "OK" on the boot summary or the Settings machine page, or opening that page and dismissing it;
  - or, by voice, a reply to Arthur's one-sentence statement of it ("Got it", "OK"). Arthur says it when the owner
    first addresses Arthur on a boot with a pending notice, and again on later boots until acknowledged. That is once
    per boot, never repeated within a session.
  - Rendering or speaking it is not acknowledgment. Only an owner action ends it.
- **A further change while one is pending** merges into it: the notice shows the oldest "from" and the newest "to"
  for each field, so it describes the net change, not a history.
- **Not waiting for acceptance:** acknowledging means "I've seen it", not "I accept the proposal". An owner who keeps
  their choice acknowledges once and isn't asked again for the same change.
- **Store:** one `Raw32` key, `NoticePending`: a bit set of changed fields, 0 = none. The "from" values are the
  facts' previous values, kept in a second set of keys (`NoticeFrom*`) written only when a notice is created.

### 3.5 A machine that alternates (a dock, an eGPU)

- **What happens:** a laptop docked to an eGPU and then undocked alternates `Grew` and `Shrank` on every change, and
  each one is stated.
- **What v1 does:** it keeps one stored fact set, so this will repeat. Each transition is a distinct change, and
  each gets one pending notice until acknowledged (§3.4). If the owner doesn't acknowledge between transitions, the
  notices merge, and the net change may be none, in which case the pending notice is cleared. Shrinkage is still
  safe, because §3.1 falls back before loading.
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
| `TierChoice` | `Choice` (`tier-core::Choice::to_setting`, 0..=6) | Settings and setup only |
| `FactsCpus`, `FactsCpusAdmittedMax`, `FactsFeatures`, `FactsGpuGib` | `Raw32` | The picker, per §2.5 and §3.4 |
| `MeasuredMsPerToken` | `Raw32`, 0 = not measured | The picker, after a measurement on the current facts |
| `NoticePending`, `NoticeFrom*` | `Raw32` | The picker creates them; an owner acknowledgment clears them (§3.4) |
| `CoreRun` | `Raw32`: the state, *n* and *b* (§2.5's table) | The picker, at boot classification and on an owner answer, each transition in one record write |

**How that is enforced** (relay 823 item 6: the type doesn't do it):
- **The choice** is enforced by the store's existing write policy, not by the `Choice` type. Every new key is added
  with `client_writable == false` (`settings-core`'s policy list, as `KeyboardLayout` is). The WM rejects a client
  write to any key not on the client-writable list, and `OP_SETTING` is accepted only from the Settings app
  (`neo-init/src/desktop_session/settings.rs`). So no client, Arthur's own process included, can change which model
  runs, and "Arthur never changes silently" rests on that check.
- **The picker runs inside that same WM boundary,** in `neo-init`'s desktop session, not as a client. The store has no
  per-key writer capability, so "picker-only" for the facts and notice keys means "WM-side code only", by the same
  client-writable check. Nothing outside the WM can write them.
- **Arthur's voice acknowledgment** reaches the WM as an event (the owner's reply), not as a settings write. The WM
  clears the notice.
- **Settings' key ids are never reused,** per `settings-core`. New ids follow the current highest.

## 5. How each piece is tested

- **`tier-core::compare`** (host KATs, oracles by hand):
  - same facts;
  - a gained and a lost feature (Mixed) on a complete boot;
  - cores ± (Grew/Shrank);
  - GPU 0 → 8 GiB (Grew) and back (Shrank);
  - **degraded:** same A, B below the stored maximum, with the late AP's features missing from the intersection:
    `Degraded`, nothing committed (relay 823 item 1's case);
  - **degraded load check:** a build needing a feature this boot's frozen features lack runs Q, with the pin kept
    (relay 830's case); a build needing only features the frozen set has runs, even if the stored complete set lacked
    one, because no CPU outside the frozen set runs this boot (§2.3);
  - **`CoreRun`, one KAT per row of §2.5's table** (14 rows), on a pure `next(state, event) -> (state, writes)`.
    Called out among them:
    - three degraded boots at 14 of 16: the question (rows 3 to 5);
    - **a reboot after the threshold with no answer:** still `Asked(14)`, the question shown again (row 8);
    - **an answer after the count changed:** a boot at 13 withdraws `Asked(14)` and starts `Counting(13, 1)` (row 9);
      an accept arriving with B ≠ *b* changes nothing (row 12);
    - **a decline:** `Counting(14, 0)`, and the question returns after exactly 3 more degraded boots at 14 (row 13);
    - **the resets:** a complete boot (rows 7 and 10), a different count (rows 6 and 9), an A change (row 14);
    - **accept, then the core returns:** row 11, then row 2 restores the higher count;
  - **composition** (relay 852 item 2a): `Counting(14, 1)`, then a complete boot whose frozen features differ from the
    stored ones, gives one record with `CoreRun` = `Normal`, the new features, speed 0 and the pending notice. The
    same from `Asked(14)`, and from a refined boot;
  - **answers with no question:** an accept in `Normal`, a duplicate accept after row 11, and a decline in
    `Counting` each write nothing;
  - **cut safety, with a real torn write** (relay 852 item 3). This reuses `settings-core`'s torn-write model
    (`tests.rs`, `every_cut_leaves_the_old_record_or_the_new`), not just one `encode`.
    - Start with `Asked(14)`, max 16 and a non-zero speed, and apply row 11.
    - Cut the write of the inactive copy at every prefix, and at every mix of old and new bytes the model produces.
    - Recover both copies through `select`.
    - Require either the whole old tuple (`Asked(14)`, 16, the old features, the old speed) or the whole new one
      (`Normal`, 14, the frozen features, 0).
    - Repeat for row 5 (the threshold), row 13 (decline), rows 7 and 10 (the resets, with the composed fact change)
      and row 14;
  - **refined:** same A, B above the stored maximum: committed quietly, speed discarded;
  - **RAM:** usable RAM down 1.5 GiB with the choice still fitting gives no notice; the same with the choice no longer
    fitting falls back with the "usable memory" notice (relay 823 item 4's case).
- **The notice** (host KATs on the pending-notice state):
  - a change, then a reboot with no acknowledgment: still pending (relay 823 item 5's case);
  - acknowledged: cleared, and not raised again for the same facts;
  - two changes merged: oldest "from", newest "to"; a change and its reversal: cleared.
- **`resolve` with facts:**
  - Shrank under a pin that no longer fits runs Q, keeps the pin, and says why;
  - Grew under `auto` with an unmeasured tier stays on the old choice with `needs_measurement`;
  - Same with a stored speed is `ready`;
  - changed facts discard the stored speed.
- **The record v2:** the byte oracle in §2.7; v1 unaffected; the kernel's freeze is write-once (a second call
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
- **QEMU, a late AP never runs** (relay 838 item 1, relay 852 item 1a): a test-only feature holds one AP before its
  admission CAS until after the freeze, then releases it.
  - The AP must halt: `APS_LATE` = 1, its ready bit never set, no work ever runs on it.
  - B and the frozen features exclude it.
  - **Its LAPIC ID is unregistered** at the freeze (`apic` reports it invalid), so `stop_others`'s target set excludes
    it. The scenario reads the target set rather than sending the NMI.
  - A fork-join job over every reported CPU must complete without that CPU (its slot stolen, or never published).
  - **Controls:**
    - admission left open: the late AP becomes ready, and the scenario FAILs on its ready bit;
    - the unregister step skipped: the scenario FAILs on the target set.
- **QEMU, an admitted AP delayed after its CAS** (relay 852 item 3): a test-only feature delays one AP after its
  successful admission CAS, before its per-CPU init, until after the freeze.
  - It is in B and in the frozen features, and still registered.
  - Until it marks itself ready, it is in neither the ready mask nor the shootdown-ready mask, and a shootdown issued
    meanwhile neither targets it nor waits for it.
  - Once released, it initializes, becomes ready, and runs a fork-join unit.
  - It holds nothing shared while delayed: the delay is before per-CPU init, so this tests late readiness, not the
    wedged-initializer case, which 1b leaves to CP-29's existing guards.
- **The kill-switch:** with `tier-picker` off, the boot model is today's fixed choice, and the product kernel is
  byte-identical (the T0b method: build ID fixed, `-Zlocation-detail=none`, paths remapped).

## 6. Prior art

No survey is claimed here for libraries to borrow from: T0c's pieces are a comparison, four settings keys and a
write-once freeze, and none needs outside code.
- **The design question has outside answers the T0c build dispatch must survey at source** (relay 823 item 8):
  - Microsoft's "Reactivating Windows after a hardware change" and Activation Troubleshooter documentation: what
    counts as a significant change (the motherboard example). This is product documentation, not reusable source.
    Revision 1 said Windows decides "by component, with tolerance"; no primary source read here establishes that,
    so the claim is withdrawn, and the dispatch tests it rather than repeating it.
  - systemd's `machine-id(5)` and the code that creates `/etc/machine-id`: that the normal id is installation
    identity and does not track hardware replacement, and separately its firmware-derived option. Licence and last
    commit recorded for any code read.
- Nothing from either is adopted: T0c's comparison is ours. The survey checks that our separation (identity facts,
  health and a notice) doesn't miss a known failure.

## 7. The decisions, with recommendations

| # | Decision | Recommendation | Why |
|---|---|---|---|
| 1 | Which core count to fingerprint | Firmware-reported (A), raw; features count as identity only on a complete boot (§2.5) | Identity, stable; health (B) reported separately; admission can't flap the features |
| 2 | How the frozen facts reach userland | `SYS_MACHINE_REPORT` v2 (56 bytes), frozen right after `bring_up_aps()` | No new syscall; T0b's v1 review stays closed |
| 3 | Hash or fields | Store the fields; RAM isn't identity, only a fit input (§2.6) | A hash can't say what changed; firmware moves usable RAM with no hardware change |
| 4 | When to store new facts | At once; the notice stays pending until the owner acknowledges it (§3.4) | Never nag after acknowledgment; never lose an unseen change |
| 5 | Shrinkage | Fall back to Q before loading; keep the setting; say why | Never load what doesn't fit; never change the owner's choice |
| 6 | Growth | Propose only after measuring on the new facts | No guessing that more hardware is fast enough |
| 7 | Measured speed | Stored with its facts; discarded when they change | A measurement only holds for its machine |
| 8 | Docks and eGPUs | One fact set in v1; two known sets deferred to after G6 | No hardware we support changes that way yet |
| 9 | Who writes the choice | WM-only key | Arthur can't change the model silently, by construction |

None of these relaxes an invariant, spends money or publishes anything, so all fall under the PM's standing authority
to take the recommendation (CLAUDE.md, "Decisions the PM takes on the recommendation").

## Relay 823, answered (revision 2)

| Item | Verdict | What changed |
|---|---|---|
| 1, identity versus health | FAIL | §2.2 and §2.5: features count as identity only on a complete boot (B at least this machine's stored maximum). A degraded boot compares and commits nothing. A higher B commits quietly and discards the speed. §2.1: A is the raw firmware count, not clamped; above 64 CPUs is out of scope and stated. |
| 2, freeze | PASS | §2.3: one `Release` flag after the three writes; a v2 read before it returns `EAGAIN`; live and frozen fields kept apart. |
| 3, v2 byte oracle | FAIL | §2.7: 56 bytes laid out by hand, a degraded-boot example, and seven refusal cases. |
| 4, the RAM band | FAIL | §2.6: RAM is no longer identity. It is compared only through the fit, with a notice that states usable memory as measured. The band and its boundary question are gone. |
| 5, presentation | FAIL | §3.4: facts stored at once; a pending notice survives reboots until an owner acknowledgment (a click, or a spoken reply); rendering isn't acknowledgment. §3.5: dock and undock notices merge while pending. |
| 6, who writes | PASS | §4: the check is `client_writable == false` and the WM's only-writer boundary, not the type; the picker runs inside the WM. |
| 7, decisions | PASS | Decisions 1, 3 and 4 reworded to the above. |
| 8, prior art | OPEN for the build | §6: the dispatch surveys Microsoft's activation documentation and systemd's `machine-id(5)` at source. Revision 1's "per-component tolerance" claim about Windows is withdrawn. |

## Relay 830, answered (revision 3)

| Item | Verdict | What changed |
|---|---|---|
| 1, a core that never comes back | OPEN | §2.5: on a degraded boot, the fit and feature check runs before any load, against the stored complete features AND this boot's (so a missing core can't widen it); if it fails, Q runs and the setting is kept. A dead core: after N = 3 consecutive degraded boots at the same count, the owner is asked whether that count is the machine's normal; accepting commits it, declining keeps every boot degraded and protected. Why 3 is in §2.5. §3.1's `Degraded` row, §4's keys and §5's KATs updated. |
| 3, 4, 5, 6 | CLOSED | No change. |
| 8, prior art | With the build dispatch | No change. |

## Relay 838, answered (revision 4)

| Item | Verdict | What changed |
|---|---|---|
| 1, a late core on a degraded boot | OPEN | §2.3: admission closes at the freeze. One admission word: an AP sets its bit by CAS before touching shared state, and the freeze's `fetch_or(CLOSED)` returns the exact set. An AP that arrives later halts on the rejected-AP path and never runs. §2.5's load check therefore uses this boot's exact frozen features. §5: a QEMU test holds an AP past the freeze, with a control. |
| 2, the owner question's durable state | OPEN | §2.5: one `CoreRun` key (state, *n*, *b*) and the state table, 14 rows: what is stored on reaching the threshold, a reboot with no answer (the question stays), an answer after the count changed (withdrawn first, guarded anyway), a decline. Every transition is one settings-record write, so a cut applies it fully or not at all. |
| 3, keys and tests | OPEN | §4: `CoreRun` replaces `DegradedRun`. §5: one KAT per table row, the four named cases called out, plus cut safety and the late-AP QEMU test. |
| 4, relay 830 closures | CLOSED | No change. |

## Relay 852, answered (revision 5)

| Item | Verdict | What changed |
|---|---|---|
| 1a, state already published for a late AP | OPEN | §2.3: the freeze unregisters every launched AP outside the admitted set (`apic::unregister_lapic_id`, as the loop does for a rejected AP). This covers an AP that resumes and halts and one that never resumes. Nothing targets them afterwards; the window before the freeze is today's. §5: the late-AP test asserts the unregistration, with a control. |
| 1b, an AP that hangs in init | OPEN | §2.3: the claim is narrowed to instruction safety. A wedged initializer holding the allocator lock is CP-29's existing failure, which admission neither causes nor recovers; serialized bring-up and the ready masks stay as they are. |
| 2a, rows 7 and 10 with a fact change | OPEN | §2.5: one transaction per boot, the core transition plus the ordinary comparison's writes, in one record. Rows 1, 7 and 10 state it. Answers with no matching question write nothing. |
| 3, tests | OPEN | §5: composition KATs, answers with no question, a real torn-write cut test reusing `settings-core`'s model for six transitions, the late-AP test's registry assertion and its control, and a post-CAS delayed-AP test. |
| Everything else | CLOSED | No change. |

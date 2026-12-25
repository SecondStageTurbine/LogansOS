<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1036 — OT-126 HDA re-arm race, second re-check — jarvis

**Verdict: OPEN.** The relay-1031 loss schedule is fixed, and the matched model's bounded
results reproduce. The mask publication/read-back proof still holds. However, the two gates
can disagree at quarantine: three total interrupts suffice for either a re-enable when the
base would quarantine, or quarantine when the base would stay running. Extending the first
sequence with a late status publication gives **base 1, built fix 2**. Also, fresh product
builds contradict the note's claim that only three functions differ. I cannot give the
requested PR clearance with status handoff and the base's quarantine behavior unchanged.

Reviewed `claude/ot126-hda-rearm-race` at exactly `f4f4ec48a`, range
`30361ad4e..f4f4ec48a`: `2c24f3185` code and `f4f4ec48a` note. Fetched tip was the named
commit. Compared product code with PR #231 head `4834bae87`, and read both earlier Jarvis
RETURNs. This RETURN starts from `origin/main` at `9501021f2` and changes only this file.
References below are at `f4f4ec48a` unless marked otherwise. `hda.rs` and `hda_logic.rs`
mean files in `kernel/src/drivers/audio/`; `MODEL` is
`tools/audio-hda-logic-tests/src/rearm_model.rs`; `NOTE` is
`Plans/NOTE-2026-12-13-ot126-hda-rearm-race.md`.

## (d) Matched schedules — CLOSED for the old witness and bounded model; OPEN generally

The old witness now gives **base 1, reviewed fix 0, built fix 1**, through the actual atomics,
bit constants, `StormGate` and `abi_logic::Queue` (`MODEL:1023`). The new service clears the
shadow using the entry gate (`hda.rs:1329`, `hda.rs:1368`) rather than its mask re-arm verdict.
On the old witness's second pass, entry delta is zero, so the late OR survives for pass three.

The side-by-side method is sound for its stated abstraction. `Matched::explore` advances
one common handler/service/event step on both sides (`MODEL:805`); leaf reads and W1C are
common, while each side has its own shadow, delivered count and gates (`MODEL:668`,
`MODEL:725`, `MODEL:782`). Quiet terminal paths and later passes are included (`MODEL:832`).
The second handler is intentionally admitted without checking either side's INTCTL
(`MODEL:813`), so this is comparison under common supplied handler steps, not a claim that
both controllers generate the same subsequent interrupt sequence. Immediate INTCTL writes,
no progress and the absence of timing comparison are stated at `NOTE:407`.

I reproduced the exact comparison tallies:

| Policy | One-handler schedules | Worse / better | Two-handler schedules | Worse / better |
|---|---:|---:|---:|---:|
| Reviewed store-zero timing | 411,840 | 4,401 / 9,301 | 70,114,902,000 | 1,154,519,398 / 2,307,401,229 |
| Clear consumed bits | 411,840 | 2,313 / 3,665 | 70,114,902,000 | 669,552,025 / 1,165,731,733 |
| Built entry-gate timing | 411,840 | 0 / 0 | 70,114,902,000 | 0 / 0 |

The committed comparison only classifies exactly-one success: `MODEL:847` does not detect,
for example, a 0-versus-2 difference. I therefore ran a temporary strengthened copy that
also counts **every unequal delivery count**. That count is zero for the built policy with
one and two handlers. The stronger equality also follows inductively within these bounds:
no gate can reach its third fruitless nonzero delta, so the fix's entry gate follows the
base gate, and both sides clear the shadow on the same common service decisions. The
consumed-bits falsification is meaningful and reproduced; I accept the rejection of that
alternative.

Those results do not extend to arbitrary runs of the built driver. The following
three-entry sequence reaches the omitted gate divergence and a different delivery count.
It uses the concurrent-handler scope already explored by the seat, at most two handlers
active at once, plus the service on another CPU. It does not claim execution in today's
single-destination BSP topology.

### Concrete witness A: base quarantines; fix re-enables and later counts twice

Start Running, enabled, both counters and gates zero; stable playback position, no drain,
answer or capture progress throughout. All INTCTL writes can land immediately. H1 and H2's
saved summaries do not select playback, so their tails do not touch its status leaf.
Each entry starts while INTCTL is enabled in **both** variants.

1. H1 counts entry 1 and pauses before its mask. S1 loads entries=1, masks=0, consumes no
   FIFOE, and decides. Base returns Rearm; fixed mask gate returns Idle; fixed entry gate
   returns Rearm. Both controllers are enabled after S1.
2. H2 enters before H1 masks, counts entry 2, and pauses before its mask. H1 now masks,
   publishes mask 1 after its read-back, and finishes.
3. S2 loads entries=2, masks=1 and consumes nothing. Base's second fruitless entry pass
   returns Rearm. Fixed mask gate returns its first Rearm; entry gate returns its second
   Rearm. Both controllers are enabled again.
4. Raise the single FIFOE. H3 enters, counts entry 3, reads the playback summary selecting
   FIFOE, and pauses before masking. H2 masks, publishes mask 2, and finishes; its saved
   summary skips playback.
5. S3 loads entries=3, masks=2. Its playback consume reads FIFOE from hardware and counts
   **one** overrun in each variant. Before S3's decision, H3 masks, publishes mask 3,
   reads FIFOE, W1C-clears it, and ORs it into the shadow.
6. S3 decides using its saved deltas. Base's third consecutive fruitless entry delta
   returns **Quarantine**. Fixed mask gate has seen only two fruitless nonzero passes,
   so returns **Rearm**. Its entry gate returns **Quarantine**, but that result merely
   prevents the shadow clear (`hda.rs:1369`); it does not block INTCTL enable
   (`hda.rs:1375`, `hda.rs:1384`).
7. Base fails its stream and exits service after quarantine (`hda.rs:760`, `hda.rs:2101`,
   `hda.rs:1481`), retaining one overrun. Fixed S4 consumes H3's shadow publication before
   asking its gate (`hda.rs:1349`, `hda.rs:2198`, `hda.rs:2207`): **two** overruns. Its
   third mask delta then quarantines.

The actual gate inputs `(entry_delta, mask_delta)` are `(1,0), (1,1), (1,1), (0,1)`.
I replayed them using the included real `StormGate`, real atomic shadow operations and
`abi_logic::Queue`, including `Queue::fail` for base quarantine: **base=1, fix=2**.
This is an operation replay, not QEMU or silicon evidence. It establishes a difference
outside the two-total-interrupt model, not an audible defect in the current product routing.

## Mask race — CLOSED for publication liveness; OPEN for quarantine equivalence

The final handler mask precedes its flushed Release publication (`hda.rs:1275`,
`hda.rs:1284`, `hda.rs:1285`). An Acquire load of that count (`hda.rs:1323`) orders the
service's enable after the corresponding masks. A mask credit missed by a pass remains
for a later pass. With eventual service and the stated read-back ordering, no completed
final mask remains permanently masked while the controller stays Running and the mask
gate permits Rearm. Leaving the shadow clear at entry timing does not break that proof.
Stop and quarantine remain intentional masked outcomes. Both broken mask controls still
have stuck paths; see the reproduced model table below.

But the added entry gate does **not** enforce the base's quarantine decision. Witness A
shows a re-enable despite that decision. The reverse is also possible:

**Concrete witness B:** H1 and H2 both enter before S1 while enabled; H1 alone publishes
mask 1. S1 sees entries=2, masks=1: both gates Rearm once. After that enable, H3 enters
before H2 masks. H2 publishes mask 2; S2 sees entries=3, masks=2: both gates Rearm twice.
H3 then publishes mask 3. S3 sees entries=3, masks=3: entry delta is zero, so the base
returns **Idle** and resets fruitlessness; fixed mask delta is one, so its third fruitless
pass returns **Quarantine**. Both earlier enables exist in both variants, and at most two
handlers overlap. The real-gate replay confirms inputs `(2,1), (1,1), (0,1)` yield that result.

The gate implementation itself is unchanged (`hda_logic.rs:1245`), but its zero-delta reset
at `hda_logic.rs:1249` makes grouping into passes matter. Entry deltas and mask deltas are
not necessarily the same sequence shifted in time. `NOTE:101`'s "same deltas, later" claim
is therefore still incorrect in the concurrent scope. `hda.rs:1368` also skips updating
`entry_gate` when the mask gate quarantines. Direct tests of Rearm, Rearm, Quarantine
(`MODEL:477`) cannot establish equivalence between two differently fed gates.

## (4) Model corrections and exact scope — CLOSED within the narrowed abstraction

The latest statements at `NOTE:413` through `NOTE:430` accurately describe the reachable
bounded model, with eventual cleanup passes understood as `MODEL:370` specifies:

- No-error terminal paths are judged before the optional event successor is added
  (`MODEL:350`), and counted as `quiet` (`MODEL:395`).
- Both initial BCIS cases are explored (`MODEL:406`); summary selection can precede FIFOE
  (`MODEL:301`). BCIS is an abstract summary cause, not a complete moving playback model.
- FIFOE counts an overrun but never sets progress (`MODEL:237`); the driver likewise counts
  it separately from actual work (`hda.rs:2207`, `hda.rs:2266`, `hda.rs:1354`).
- The clear uses the entry gate at `MODEL:254`, matching the new product condition.
- INTCTL writes are queued per producer (`MODEL:340`), and read-back waits for that handler's
  writes (`MODEL:303`). W1C is immediate (`MODEL:314`).
- There is no modeled drain/answer/playback progress, stop protocol or EOI. The code contains
  a Quarantine transition, but with only two total entries from fresh gates it is unreachable.
  Thus the note's "no quarantine path" is exact for these explored runs. The separate gate
  sequence tests establish the real gate's rule, not integration beyond two entries.

I reproduced all latest tallies (`NOTE:432`):

| Form | Terminal paths | Quiet | Ending masked |
|---|---:|---:|---:|
| Fixed, serialized | 127,024,790 | 4,217,156 | 0 |
| Fixed, concurrent | 32,755,710,339,228 | 1,075,971,490,656 | 0 |
| Off, concurrent | 997,489,076,292,390 | 34,581,180,110,374 | 464,035,585,204,408 |
| No read-back, concurrent | 192,980,074,398,744 | 6,733,448,289,016 | 41,886,939,064,496 |

The broad module preamble (`MODEL:2`, `MODEL:25`) still reads like the older universal/own-rearm
account; the latest note is narrower and the actual transitions govern this review. In particular,
the model merges both count loads and the status consume into abstract steps. It is not a
one-to-one instruction interleaving proof. Nothing in these bounded claims discharges the
explicit gate-equivalence requirement or rules out witnesses A/B.

## (6) CP-124 wording — CLOSED

The table row now requires observing `left_masked` and then PASS `control=race_reproduced`
(`NOTE:106`), matching the actual off-cell branch (`kernel/src/test_harness.rs:32683`).
The previous contradictory FAIL contract is corrected. The deliberate product kill switch
remains expressly acknowledged (`NOTE:281`, `kernel/Cargo.toml:446`).

## Product text against 4834bae87 — off CLOSED; "nothing else" OPEN

Independently built six release product kernels with the pinned toolchain, fixed
`NEO_BUILD_ID=relay1036`, and, from `kernel/`,
`cargo rustc -Zjson-target-spec --release --locked --features <features> -- -Zlocation-detail=none`:
base, off and fixed, each for `audio-hda` and `audio-bringup-capture`.
Compared demangled disassembly per function, normalizing addresses, symbol hashes, RIP
relocation displacements, intra-function target offsets and alignment padding, while retaining
named atomic targets and real field offsets. No whole-image byte-equality claim is made.

| Configuration | Functions compared | Different functions |
|---|---:|---:|
| audio-hda, off | 1,138 | 0 |
| audio-bringup-capture, off | 1,178 | 0 |
| audio-hda, fixed | 1,138 | 8 |
| audio-bringup-capture, fixed | 1,178 | 9 |

The fixed builds do change `audio_hda_interrupt_body`, `hda::service_thread` and
`_kernel_start`, as claimed (`NOTE:451`). But both also change five other functions:
`Controller::discover_route` (`hda.rs:1643`), `Controller::identify` (`hda.rs:682`),
`Controller::quarantine` (`hda.rs:760`), `Controller::snapshot` (`hda.rs:803`) and
`Controller::verb` (`hda.rs:620`). The capture build additionally changes
`hda::capture::discover` (`kernel/src/drivers/audio/hda/capture.rs:191`).

Concrete discriminator: build `audio-bringup-capture` at both named commits. In
`Controller::identify`, the initialization of `identifying` (`hda.rs:691`) changes from
`movl $0x0,0x2c0(%rsi)` to `movl $0x0,0x2c8(%rsi)`; other accesses shift too. These are real
instruction operands, not addresses or trailing `int3`. The new fields at `hda.rs:592` and
`hda.rs:594` change controller layout, including offsets used by these other functions.
The analogous audio-only offset is `0x1e8` to `0x1f0`. The extra differences inspected are
layout effects, not evidence of additional intended driver behavior, but the note's exact
three-function text claim is false. The padding-only rflags difference is absent after
padding normalization.

Source inspection still finds no product changes outside HDA: the APIC/PCI helpers and
consumed-count marker are race-test gated; test features imply `neo-test`; defaults are
unchanged. The new controller fields and entry-gate operations compile out in off mode.

## (b) Earlier passes — retained except the gate claim above

- **Scenario crediting CLOSED:** unchanged harness requires `MASKS > entry_masks`
  (`kernel/src/test_harness.rs:32621`), then consumed count past that mark and enabled INTCTL
  (`:32633`), and every held leg credited (`:32703`). All handlers in this cell run serially
  on CPU 1 with IF clear, so a later handler cannot publish past the held handler's mark.
  Old-oracle false success still fails this witness: HELD advances before masking while
  INTCTL remains enabled, but neither its own mask publication nor its consumption exists.
  The late-mask cell requires the early enabled observation (`:32715`). The seam's hold
  remains time bounded (`hda.rs:2667`, `hda.rs:2673`); its extra-pass wait may time out, so
  three additional passes are requested, not guaranteed. I did not repeat QEMU.
- **ISR discipline CLOSED:** complete handler remains bounded, lock-free and print-free
  (`hda.rs:1259` through `hda.rs:1308`), with only the register read-back added in product.
  Host handler-discipline test passes. Retargeting's CTRL acquisition stays in test-thread
  context (`hda.rs:2687`).
- **Topology/emulator limitations CLOSED:** product MSI remains BSP-directed
  (`kernel/src/drivers/pci.rs:799`), service holds the interrupt-disabling CTRL lock
  (`hda.rs:1463`; `kernel/src/sync/irqsafe_mutex.rs:45`). There is no demonstrated audible
  product failure in that topology. The race cell requires MSI and CPU 1
  (`kernel/src/test_harness.rs:32573`), and emulator success cannot establish physical
  posted-write behavior, silicon latency, routing/firmware/codec behavior or audio quality.
- **Pitfall-bank section present:** `NOTE:93` supplies the required CP table and provenance
  for unlanded CP-122/123/124. Direct-register access, boot order, teardown serialization,
  removed stream bits staying removed, and no print/lock in the handler remain consistent
  with the earlier review. CP-124's wording closes. The CP-75 assertion that changing
  the count preserves the base's gate history is reopened by witnesses A/B above; the
  real gate's two-fruitless-rearms/third-quarantine rule itself remains correct.

## Validation and provenance

- Original host suite: **141 passed, 2 ignored**, including exact path/comparison tallies.
- Explicit ignored B-28 tests: **2 failed as documented**; both remain live known-failing
  properties, not silently disabled assertions.
- Temporary independent stronger comparison: **passed**, zero unequal delivery counts
  across the bounded one/two-handler matched space.
- Temporary real-gate/atomic/queue replays: **passed**, confirming both quarantine
  divergences and witness A's base=1/fix=2 delivery counts.
- Six release product builds and normalized disassembly comparisons: **completed**,
  results above. An initial disassembly command used the package name for the executable;
  corrected to the actual `kernel` executable before comparison.
- `git diff --check 30361ad4e f4f4ec48a`: passed.
- Semantic search unavailable; used direct reads and exact-symbol searches.
- No QEMU, physical-device, separate scenario-feature check or close-gate run. New QEMU
  cell/regression results at `NOTE:441` are Seat O's report, not my observations.
  Temporary probes did not modify tracked source on the reviewed branch.

Cleanup: removed relay-created `.relay-1036` and `.relay-1036-base` worktrees, temporary probes, disassembly, logs and build output after `cargo clean` in each; pruned worktree metadata. No pre-existing files or output were removed.

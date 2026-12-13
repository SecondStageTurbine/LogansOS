<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 706 — Janus: OT-132 implementation review

**Verdict: FAIL — changes required before landing.**

Reviewed only `0e9223e1d..7d101b326`, the 15 commits on
`claude/ot131-ot132-vtd-in-images` (34 files, +4360/-215). Seat K's cleared
scope work below that base is not being re-reviewed. All implementation
`file:line` references below are at **7d101b326**, not the RETURN branch's
main-based tree. The RETURN branch is `codex/ot132-impl-janus`, created from
`origin/main` (`bcfc12385`). No implementation changes, PR, or CI were made.

Read the dispatched OT-132 revision-3 design, the BE211 arena design, I-14
(`docs/complexity-governance.md:85`, `:280`), CP-77 (`docs/concurrency-pitfalls.md:123`),
and CP-118/119/120 (`:4949`, `:4966`, `:4983`). RAG health at :8404 was
connection-refused; discovery used the named files and exact-symbol searches.

## Findings

### F1 — P1: RTL8125 grants DMA after a failed fence, including unconfirmed cleanup

`kernel/src/drivers/net/rtl8125.rs:403` rejects every state other than Remapping,
but communicates that as the same `false` as an unavailable IOMMU. The caller
at `:425` feeds it to `rtl8125_logic::containment` (`rtl8125_logic.rs:856`).
With image A's opt-in (`tools/xtask/src/main.rs:9120`), `(arena=true, fenced=false,
opt_in=true)` becomes **ArenaOnly**, which `grant_bus_master` accepts without
consulting either isolation state or `iommu::grant_allowed` (`rtl8125.rs:436`).

Concrete sequence: a VT-d unit cannot turn off, so init records RemapFailed;
`main.rs:904` still calls RTL8125 init; fencing returns false; the opt-in selects
ArenaOnly; rings are programmed and `rtl8125.rs:1191` enables BME and then RX/TX.
Unreadable takes the same path. Alternatively, start in Remapping and fail both
a re-point round and cleanup: `iommu/mod.rs:1636` marks this SID unconfirmed,
but the exact same fallback grants BME while a stale identity translation may
remain. This violates design §§4.3/6, CP-118/119 and I-14. An actual-source host
probe returned `ArenaOnly, grant=true` for these containment inputs.

Require an allowed *machine state* for physical fallback, refuse a failed fence
on a driven IOMMU, and enforce the permanent unconfirmed mark at the grant.

### F2 — P1: `vtd=off` declares NotDriven without proving firmware translation off

`kernel/src/drivers/iommu/mod.rs:833` handles the command-line opt-out before
reading any unit. It calls `outcome(Dmar, Skipped(Disabled), &[])`, records
NotDriven, and returns (`:836`–`:844`). The empty readback vacuously bypasses
the check at `vtd_state_logic.rs:385`.

Concrete sequence: firmware leaves TES=1 with its own root; choose the generated
`vtd=off` entry (`tools/xtask/src/main.rs:13486`). Init never reads TES or disables
it, yet storage is admitted as physical and NVMe grants BME at
`kernel/src/drivers/block/nvme.rs:145`. New queue/buffer addresses run through
unowned firmware tables. PMRs are likewise not checked. The host outcome test
correctly refuses a supplied TES=1 readback (`tools/vtd-state-logic-tests/src/lib.rs:309`);
this caller supplies none. Preserve the opt-out, but run the disable/proven-off
path first, recording RemapFailed if it cannot establish physical DMA.

### F3 — P1: a checksum-valid DMAR that fails the detailed parse leaves Remapping set

`dma_isolation::init` stores Remapping from the table signature/build decision
(`kernel/src/drivers/dma_isolation.rs:35`–`:42`; `dma_isolation_logic.rs:92`, `:131`).
The detailed parser can reject a checksum-valid DMAR with no usable DRHD
(`acpi/dmar.rs:122`; `acpi/mod.rs:268`). The new hardware-outcome path then
returns on missing cached DMAR (`iommu/mod.rs:848`–`:856`) without recording
any outcome or refining isolation.

Concrete sequence: an intact DMAR header with no complete DRHD passes the
table-presence classification, fails `DmarInfo::parse`, and reaches block init
with `state()==Remapping`, `iommu::enabled()==false`, and no readback proof.
`refuses_all_dma` accepts it (`dma_isolation.rs:162`); block drivers start.
This is a false hardware state, even independently of F1. A DMAR-present parse
failure must be a refusing state; do not leave the provisional table decision
as the final hardware decision. This finding concerns the new outcome wiring,
not the cleared scope parser's path-walking implementation.

### F4 — P1: production fencing never consumes the DRHD coverage decision

The new `covering_unit` handles named scopes, segment 0, unresolved scopes and
no covering unit (`kernel/src/acpi/dmar_scope_logic.rs:38`), but has no kernel
caller. Init clones only DRHD bases/HAW/flags (`iommu/mod.rs:848`), builds every
segment-0 function into a shared table (`:1058`), and fence/re-point never
checks that any unit covers the SID (`:1189`, `:1559`). The segment refusal in
`rmrr_preflight` concerns **RMRRs**, not DRHDs. Raw DRHD bytes are retained only
under audio-hda (`acpi/dmar.rs:49`, `:93`); audio's separate topology check does
not protect USB or RTL8125.

Concrete sequence: a DMAR has one compatible, translating DRHD scoped to the
display function, with no INCLUDE_PCI_ALL and no scope covering the xHCI.
`fence_source_id(xhci_sid)` updates that SID in the shared table and returns
true after successful invalidations. xHCI is granted BME as "fenced", although
that unit does not intercept its requests. A segment-1-only DRHD gives the
same false proof for segment-0 devices. Wire coverage/segment validation into
preflight and admission; table bytes alone are not evidence of interception.

### F5 — P1: the new blocked domain is not published to non-coherent units

`alloc_zeroed_frame` zeros through the CPU mapping without flushing the frame
(`kernel/src/drivers/iommu/mod.rs:153`–`:161`). `block_source_id` uses that frame
as the empty second-level root (`:1445`–`:1465`). No slot in that root is ever
passed to `write_slot`, so its conditional CLFLUSH (`:166`) never publishes
the zeros. The subsequent fences and invalidations do not write back the
root's dirty CPU cache lines.

Concrete sequence: a compatible unit has ECAP.C=0; an allocated frame's RAM
still contains a present mapping, while the CPU holds its zeroed replacement
in cache; the quiesced unbound xHCI is pointed at this "empty" root. After BME
is re-enabled, a non-snooping walk can use the old mapping instead of faulting.
Flush the complete newly zeroed table before publishing its parent pointer.
The other sparse tables need the same scrutiny: flushing only populated slots
does not establish zero in untouched cache lines. This is newly security-critical
in the blocked-domain construction, regardless of the helper's older origin.

Authority: Intel's [VT-d specification, revision 5.0](https://cdrdv2-public.intel.com/831418/vt-directed-io-spec.pdf),
§3.10 and its root/context snoop table, permits non-snooped walks when ECAP.C=0;
the design's §3.1 expressly promises publication for that case.

### F6 — P1: D4 overlooks that EHCI's existing early path now runs late

The new early quiesce explicitly skips EHCI (`kernel/src/drivers/usb/quiesce.rs:132`).
Its justification says E11 clears BME before VT-d, but the actual order is
`main.rs:833` VT-d init → `:863` USB init → `usb/mod.rs:362` EHCI init →
`ehci.rs:417` defer → `:479` clear EHCI/companion BME. There is no earlier
caller of that defer path.

Concrete sequence: boot a VT-d + usb-ehci image with firmware's EHCI schedule
running and BME=1. Q1–Q5 never run for it; VT-d disables firmware TE and
programs/enables the new tables while EHCI can still DMA. Only afterwards does
the old defer path clear BME. If the hardware outcome is refusing, EHCI returns
at `ehci.rs:407` before even that cleanup. Avoiding a second quiesce is sound;
omitting the first is not. Relocate/extend the existing path to the new early
phase, including the halt/handoff/readback contract. EHCI is optional in image
A (`tools/xtask/src/main.rs:9246`), so this is a real supported feature path.

### F7 — P1: an incomplete xHCI capability walk is recorded as a successful quiesce

`kernel/src/drivers/usb/quiesce.rs:257` consumes `caps.legacy` and ignores
`caps.stop`. `walk_ext_caps` explicitly reports LeftWindow/TooMany
(`xhci_silicon_logic.rs:99`–`:110`). No discovered legacy capability therefore
means NoLegacyCap even when the walk never established its absence.

Concrete sequence: HCCPARAMS1 points to a legacy capability beyond the mapped
64 KiB window. The walker returns `legacy=None, stop=LeftWindow`; Q2 and Q3
are skipped; halt and Q5 succeed; `quiesce_logic::outcome` reports Quiesced
(`:103`–`:116`). The controller can bind, its RMRR can be retired, and an
unchosen controller can be blocked despite never proving ownership/SMIs off.
Also, Q4 accepts USBSTS=0xffffffff as HCH=1 (`quiesce.rs:286`), so loss of MMIO
readability after Q1 can falsely prove a halt. Treat incomplete/unreadable
evidence as a failed step and still run Q5.

### F8 — P2: a failed chosen xHCI has no bind-failure cleanup

`block_unbound` excludes the chosen controller before bring-up (`xhci.rs:615`,
`:2746`), and `xhci::init` only logs a bring-up error (`:620`–`:625`).

Concrete sequences: (a) the chosen controller quiesces but reset times out at
`:705`; it remains unbound in identity, rather than blocked; (b) fence and the
D1 grant succeed at `:715`–`:717`, then ring allocation fails at `:746` or
`:755`; the function returns without clearing BME or moving the now-unbound
controller to blocked. A run timeout at `:785` also drops controller-owned local
buffers without a new halt/BME-off cleanup. Successful remapping still limits
DMA to the fence, so D1 itself does not open a successful-path out-of-fence
window; the failure path nevertheless violates the stated refused/unbound
postconditions. Add a common cleanup path, with truthful readbacks and buffer
retention if the controller cannot be stopped.

### F9 — P2: allocation still occurs under the IOMMU state lock

Design §4.3 requires domain construction outside the state lock. The cold
xHCI fence takes STATE at `iommu/mod.rs:1190`, then allocates its whole domain
at `:1200` via the interrupt-masking frame allocator (`mm/mod.rs:461`). Graphics
does likewise at `:1246`/`:1258`; audio at `:1361`/`:1396`. The new `repoint`
can allocate a context frame (`:1570`), and its new invalidation rounds allocate
Vecs (`:485`–`:486`), while STATE remains held. These are concrete violations
of the agreed lock scope, including on a late call before the refusal is
reached. Move construction and scratch allocation outside the lock, then
re-check under it. No deadlock is claimed from this inspection.

### F10 — P2: the kill-switch recipe is not an image-A function-equivalence proof

The actual recipe **passes** for this range: 1,638 functions on each side,
zero normalized differences, identical .rodata. Independently extracting raw
.text also gave identical bytes (1,565,680 bytes, SHA-256
`b2ec1d1d54b055fa0ddd5629f9b5c62f01c35b0998795b974a256ad3e91e06c8`).

However, `scripts/ot132-killswitch-recipe.sh:27` builds **release**. Image A
uses dev with opt-level 3, one codegen unit, assertions/overflow checks retained,
and `-Zub-checks=no` (`tools/xtask/src/main.rs:9193`, `:9214`, `:9256`, `:12516`).
The script does not reproduce that configuration. Its normalizer also erases
*every* hexadecimal immediate/displacement (`script:45`), not just relocations.
Using its exact Python functions on two assembled functions, `mov $1,%eax; ret`
and `mov $2,%eax; ret`, with identical rodata, returned equal hashes for both.
That is a concrete false-positive equivalence result. .data and requests are
not compared either; these builds' raw .data hashes differ (this alone is not
a demonstrated functional regression). Keep semantic constants and compare
relocations symbolically; use the actual product build configuration.

I independently built **both** revisions without vtd using image A's dev
settings, the same toolchain and fixed `NEO_BUILD_ID=ot132-review`:
`CARGO_PROFILE_DEV_OPT_LEVEL=3`, `CARGO_PROFILE_DEV_CODEGEN_UNITS=1`, and
`CARGO_TARGET_X86_64_NEOPLUTARCH_RUSTFLAGS=-Zub-checks=no`, with the recipe's
extraction of image A's feature list minus vtd. Both builds passed. Their raw
.text (1,612,293 bytes) and .rodata (195,632 bytes) are byte-identical, and the
recipe's function extraction finds 1,903 functions per side, zero differences.
The raw .text SHA-256 is
`c00ade1406f2571c8611319e60abf0da30124462f9a2fad1ee61d8aae7dd8c2f`.
Thus the requested **function-for-function rollback matches in this review's
actual product-shaped builds**; the finding is that the supplied recipe alone
cannot prove it. Raw .requests also matches; .data differs in 106 bytes,
including source-location line/column records, so whole-image byte equality
is a stronger claim than this result.

### F11 — P2: the newly advertised VT-d host configuration has a failing test

`cargo test -p dma-isolation-logic-tests --features vtd` fails
`codes_round_trip_and_unknown_bytes_are_unknown` at
`tools/dma-isolation-logic-tests/src/lib.rs:177`: expected Unknown, got
RemapFailed for code 5. This range adds that host-crate feature and adds the
code-5 enum variant, but does not update the test or include the variant in
its round-trip/allowed-mode sweeps. This is a test expectation defect, not a
claim that the new state encoding is wrong. Update and run the vtd-enabled
configuration before landing.

## The eight requested checks

| Check | Result | Evidence and limits |
|---|---|---|
| 1. Boot order and grants | **FAIL overall; ordinary call order PASS** | `main.rs:768` ACPI → `:779` table isolation → `:816` xHCI early quiesce → `:833` VT-d/outcome → `:839` BSP APIC → `:848` block → `:861` net → `:863` USB → `:897` deferred EHCI → `:904` RTL8125 → `:914` audio → `:931` graphics arm → `:955` AI/accel → `:963` AP phase flag → `:964` AP bring-up. `ai/mod.rs:131` calls accel init. Storage BME sites are virtio-blk `:285`, AHCI `:149`, NVMe `:145`; virtio-net `:177`. Their ordinary probes are after VT-d and identity-context construction (`iommu/mod.rs:1064`). xHCI grants after its checked fence (`xhci.rs:715`), audio after admission (`hda.rs:761`, `:793`), graphics after armed check (`accel_intel.rs:384`, `:412`). F1–F4 invalidate the universal grant claim; F6 leaves firmware EHCI active through the transition. Physical fallback on a proven-off/absent IOMMU is the design's deliberate exception to "translation on before every grant". |
| 2. Init §§3/3.1/3.2 | **FAIL overall; normal register sequence PASS** | Reads every unit's VER/CAP/ECAP/GSTS/PMEN at `iommu/mod.rs:867` before the first unit write at `:924`. Firmware TE then QIE are turned off with bounded status polls (`:930`, `:935`). `vtd_state_logic.rs:167` intersects SAGAW, requires 39-bit walk, 1 GiB pages and MGAW ≥39, chooses flushing unless all coherent, and rejects VER≥6 without QI. `enable_all` programs root/SRTP (`:1094`), queue where needed (`:1105`), a checked round (`:1109`), TE on every unit (`:1115`), then PMR clear (`:1122`). Ordinary failures run `failure_path` at `:1009`; two TES reads ≥1 ms apart, shadow/status and PMR checks feed `outcome` (`:533`; state logic `:217`, `:375`). Proven-off failures legitimately become NotDriven, not automatically RemapFailed; any unproven unit becomes RemapFailed. F2/F3 bypass the intended final decision; F4 omits topology enforcement; F5 breaks non-coherent publication. |
| 3. Checked updates, audio, stale caches | **FAIL overall; common update algorithm PASS** | All live context writers funnel into `repoint`: fence `:1213`, graphics `:1271`, audio `:1418`, blocked `:1465`, identity `:1549`. `set_context` is only the initial, TE-off construction (`:1064`). `:1592` clears P and fences → round 1 → high then low/P=1 → round 2; failures clear P and run cleanup (`:1614`). Only a failed **cleanup** marks the requester unconfirmed (`:1629`), as design §4.3 requires; an earlier failed round with successful cleanup is a confirmed refusal. Tables are not freed. Register predicates check actual global granularity (`vtd_state_logic.rs:434`, `:446`); queued completion needs the unique wait status and clean IQE/ICE/ITE (`iommu/mod.rs:405`; state logic `:459`). F1 lets a stale identity cache survive a failed cleanup *and still be used by a granted requester*. F5 concerns table visibility even when invalidations report complete. |
| 4. Late re-point/D3 | **PASS for a non-neo-test product kernel** | AP-start flag is published at `main.rs:963`; `late_repoint_refused` reads it at `iommu/mod.rs:1181`. `repoint` checks before touching root/context entries (`:1560`). Thus an unarmed late product re-point returns false with both context words unchanged. `neo-test-vtd-late-repoint-product` compiles the arming bypass out (`:1174`); its scenario never arms it (`test_harness.rs:51998`). The ordinary scenario arms the switch at `:52022`. Product feature/reachability qualification is below. A refusal line rather than a debug panic is acceptable for D3. |
| 5. USB Q1–Q5, D1, blocked controllers | **FAIL** | Q1 decode/BAR/readability `quiesce.rs:244`; Q2 request, bounded 500 ms wait, force+readback `:261`; Q3 SMI clear+readback `:271`; Q4 halt/interrupt masking+bounded 50 ms wait `:283`; Q5 is unconditional config cleanup+readback `:225`. `quiesce_logic.rs:110` gives Uncontained priority over prior failures, otherwise Failed(step), otherwise Quiesced; logging and partial census are `quiesce.rs:159`, `:179`. Bind rejects every recorded non-Quiesced outcome (`xhci.rs:2780`); silicon selection filters eligibility (`xhci_silicon.rs:139`). Those decisions are sound given truthful inputs, which F7 disproves. In the successful Remapping path D1 grants after the checked arena fence and reset, before ERSTBA (`xhci.rs:697`, `:715`, `:717`, `:766`), so even an early DMA is confined to the arena, subject to F4/F5. F8 breaks failure/unbound postconditions; F6 breaks D4. |
| 6. Cross-CPU, locks, waits | **FAIL as stated; phase/ISR checks PASS** | Product context updates occur before `main.rs:963`; harness updates run after APs at `:1094`. STATE is one SwitchMutex (`iommu/mod.rs:148`; implementation `sync/switch_mutex.rs:180`) serializing queue tail/sequence, register invalidations and context publication. Init uses its local units on the BSP before publishing STATE. No ISR calls an IOMMU-locking API: FECTL MSI stays masked (`:1095`); fault polling is process context. Post-AP product shutdown snapshots at `drivers/quiesce.rs:65`; the parked-CPU K6 path uses copied MMIO handles without STATE (`iommu/mod.rs:1706`). No sleeping/parking/yielding wait under STATE was found. The literal "no lock across a wait" is false: re-point holds STATE through bounded hardware polls (`:1596`, `:1606`, `:1617`; register loops `:370`, `:391`; queue loop `:436`), and `disable` through `wait_status` (`:1724`, `:1731`). That polling serialization is inherent in the agreed checked-round design; do not fix it by allowing concurrent queue writers. F9 is the additional, explicit violation of the agreed no-allocation lock scope. |
| 7. Kill-switch | **PASS function-for-function in independent product-shaped builds; FAIL recipe as a sufficient proof** | F10 gives both build results, independent raw-section checks and the comparator false-positive example. The vtd-off source paths are guarded in `main.rs:815`, `xhci.rs:637`, USB module `:70`, PCI `:1359`, block `:796`, net `:46`, and DMAR `:64`. Product/desktop Cargo roots do not pull in vtd; xtask's image-A list adds it at `:9102`, preserving a removable switch. The recipe still needs the real image settings and a sound comparator. |
| 8. Test seams unreachable in product | **PASS for the shipped image-A feature closure; no universal mixed-feature guarantee** | Transitive Cargo expansion, including defaults, found image A has 72 features, vtd present and **zero neo-test features**; desktop has 36 and product 13, neither pulling vtd or neo-test. Every `neo-test-vtd-*` root implies neo-test (`kernel/Cargo.toml:2361`, `:2548`–`:2561`). The kernel test-harness module/call are neo-test-gated (`main.rs:127`, `:1093`); no injection symbols were found in the built product ELF. Detailed seam inventory follows. |

The VT-d state lock does not establish requester quiescence: that remains a
per-device precondition. xHCI's reset and audio's explicit quiesce enforce it
on their successful paths (`xhci.rs:697`; `hda.rs:758`). The new queue descriptor
path uses sequential submissions and a fresh sequence number; this review
does **not** claim that the post-success error-injection cell proves real
hardware queue-error recovery (`iommu/mod.rs:449`–`:467`). Intel §6.5.2/§6.5.2.11
distinguishes fetched/pending descriptors from queue emptiness. That recovery
deserves a hardware/register-model test, rather than treating D5 as one.

## Deviations and seam inventory

- **D1:** acceptable for successful, proven Remapping: fence before grant before
  ERSTBA confines early fetches. Add the F8 failure cleanup. Arena-only boots
  intentionally have no hardware outside-arena guarantee (I-14's relaxation).
- **D2:** acceptable conservative refusal. `iommu/mod.rs:702` treats *all* usable
  overlap as allocated, giving Unreadable/rmrr-conflict. It loses availability
  on free usable RMRRs but grants no extra memory. It should be reflected in
  the design rather than pretending the reserve-free-frames branch is used.
- **D3:** acceptable product guard implementation. ENFORCE_LATE_REPOINT exists
  only under neo-test (`iommu/mod.rs:1166`), and its read is absent in a normal
  product kernel and in the product-shaped late-refusal cell (`:1174`). **It
  can be reached in an explicitly mixed product+neo-test build:** Cargo has
  additive features and no exclusion; xtask even accepts extra features for
  `iso --product-kernel` (`tools/xtask/src/main.rs:12699`, `:12724`). Thus "any
  product build" cannot mean every build carrying a product label. The shipped
  image-A build excludes the seam; an explicitly test-enabled product-shaped
  kernel generally bypasses the guard unless armed. The special product cell
  removes that bypass, as requested.
- **D4:** **rejected**, F6: the existing EHCI path was not moved with the boot
  phase, so there is no pre-VT-d EHCI quiesce to avoid repeating.
- **D5:** honest coverage limitation. The three-unit-position KAT exercises the
  pure reducer (`tools/vtd-state-logic-tests/src/lib.rs:377`), not MMIO init or
  routing. The forced-QI cell chooses QI when advertised (`iommu/mod.rs:887`)
  but injects a failed result only **after** the real invalidation finishes
  (`:490`–`:505`). Its harness fixes INJECT_UNIT=0 (`test_harness.rs:51949`). It
  cannot exercise a genuinely wedged queue, multi-unit partial enable, or F4.

Seams checked individually:

| Seam | Compile boundary / product result |
|---|---|
| `neo-test-vtd-fence` | Harness-only scenario; neo-test root at Cargo `:2361`. |
| `neo-test-vtd-usb-fence` | Harness scenario plus `test_point_erst_at`, gated by both vtd and neo-test (`xhci.rs:2729`). |
| `neo-test-vtd-invalidate-timeout`, `-qi` | INJECT_ROUND/UNIT/KIND under neo-test (`iommu/mod.rs:476`); result override at `:497`; forced interface only under the `-qi` feature (`:887`). |
| `neo-test-vtd-not-driven` | Capability mutation only under that exact feature (`iommu/mod.rs:877`). |
| `neo-test-vtd-remap-failed` | Failure-path skip and forced PMR-step failure only under that exact feature (`iommu/mod.rs:537`, `:999`). |
| `neo-test-vtd-unreadable-active-storage` | Main's firmware-TE call and harness implementation exactly gated (`main.rs:776`; `test_harness.rs:51728`); DMAR checksum seam exactly gated (`acpi/mod.rs:346`). |
| `neo-test-vtd-unreadable-units-off` | Same exactly gated checksum seam, no firmware-TE call. |
| `neo-test-vtd-quiesce-fail-bme`, `-bar` | Early BME pre-set/failure arming only under these features (`quiesce.rs:100`); injection atomics/calls separately neo-test-gated (`:213`, `:240`, `:279`). |
| `neo-test-vtd-unbound-usb-blocked` | Deliberate blocked-controller DMA and assertions live in the gated harness (`test_harness.rs:52083`); no product caller. |
| `neo-test-vtd-late-repoint`, `-product` | Harness at `test_harness.rs:51997`, `:52014`; arming qualification above. |
| `neo-test-vtd-stale-iotlb` | NVMe SQ witness only under that feature (`nvme.rs:242`, `:1123`); destructive re-point/poke only in the harness (`test_harness.rs:52133`). |

## Verification performed

- `cargo xtask image-kernel-build`: **PASS**, actual image-A feature list,
  dev opt-level 3/one codegen unit/UB checks setting; normal compiler warnings.
- `cargo test -p vtd-state-logic-tests -p dma-isolation-logic-tests -p ehci-logic-tests`:
  **PASS**, 14 + 8 + 66 tests.
- The same command with `--features vtd`: **FAIL**, F11. Independently running
  `cargo test -p ehci-logic-tests --features vtd`: **PASS**, 66 tests.
- `cargo test -p xtask vtd_`: **PASS**, the two VT-d menu/image-list tests.
- `bash scripts/ot132-killswitch-recipe.sh 0e9223e1d /tmp/ot132-killswitch-janus`:
  **PASS** on its own criterion. Independent vtd-off builds at image A's actual
  dev settings also **PASS** raw .text/.rodata equality and the 1,903-function
  comparison. The comparator counterexample in F10 nevertheless demonstrates
  that the recipe is insufficient as a general equivalence oracle.
- `git diff --check 0e9223e1d..7d101b326`: **PASS**.
- QEMU integration and silicon were **not run**: this worker has neither
  `qemu-system-x86_64` nor `xorriso`. No CI or hardware success is inferred
  from the host results. In particular, Zenbook §8 remains unproven here.

The central checked-update algorithm and the non-neo-test late refusal are
substantial improvements. They do not clear the implementation while a
production grant can bypass their failure result or while scope/publication
evidence is missing.

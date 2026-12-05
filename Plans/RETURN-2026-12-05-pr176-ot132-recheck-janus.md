<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 529 — #176 OT-132 design re-check (Janus)

Reviewed **`a4faca54eaccc1bee2d5a1395d7aabdffbd9a860`**: OT-132 revision 2 and
the BE211 arena note revision 3, read from that commit, not from a moving PR head.
Dispatch: `Plans/DISPATCH-2026-12-05-relays-529-530-pr176-rev-recheck.md`, Section 529.
Branch: `codex/pr176-ot132-recheck-janus`, based on `origin/main`
`b96628dac8b432c7ad4d98d045ea195507a866e2`.

**Verdict: FAIL — further design revision required before implementation.** The storage disagreement
fails the dispatch's explicit criterion. The quiesce failure path and checked-update contract also
retain concrete gaps. This is a design review; proposed gates below have not been implemented or run.

Here `OT` means `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`; `Arena` means
`docs/DESIGN-2026-12-05-be211-dma-arena.md`. The ten items are those of my relay-519 RETURN,
`Plans/RETURN-2026-12-05-pr176-ot132-design-janus.md`.

| Relay-519 item | Status / result | Sections and disposition |
|---|---|---|
| 1. Boot order | **Closed / PASS** | OT §2 step 4 explicitly precedes `init_bsp_apic` and `drivers::block::init`, including virtio-blk, AHCI and NVMe, and publishes the isolation outcome before binds. This closes the requested storage insertion clarification. |
| 2. xHCI hand-over | **Partly closed / FAIL** | OT §§4.1–4.2 adds ownership and SMI read-backs, halt before BME clear, interrupt disable, reset completion and fence before the sole BME grant. Forced ownership is now a separately justified recovery, not BIOS acknowledgement. But failure before Q5 can leave firmware BME on: see F2. |
| 3. Isolation state / units | **Closed / PASS for the state predicate** | OT §§3–3.2 requires all-unit TES, capability intersection, conservative cache flushing, pre-write capability rejection and an explicit failed-rollback state. `[1,0]` is never `Remapping`. This does not approve storage actions in that state (item 4), nor establish successful invalidation from busy-bit clearance alone (item 9). |
| 4. Failure behaviour | **Partly closed / FAIL** | OT §§3,6 preserves absent/unreadable/undriven distinctions, the settled USB/EHCI arena-with-notice fallback, the RTL8125 opt-in and its state consumer, and the BE211 policy. Storage on `RemapFailed` explicitly remains unsafe; see F1. “No partial enable survives” in §3 is contradicted by its own `RemapFailed` row if read as a hardware guarantee. |
| 5. Identity census / blocked step | **Partly closed / FAIL** | OT §§6–7 supplies q35 inventory/options, an explicit virtio exception, runtime census, and a staged quiesce before blocking unbound USB. USB4/Bluetooth's remaining identity reach is acknowledged. However §4.1's class/subclass selector also matches the §7 USB4 routers; see F3. Successfully quiesced unbound xHCI can safely be blocked; failed quiesce is not covered by that argument (F2). |
| 6. RMRRs | **Partly closed / FAIL** | OT §5 moves scopes/segments and reservation into OT-132, excludes arenas and allocated governance memory, and handles shared scopes per function. I accept retirement of a USB RMRR after successful quiesce instead of mapping it into shared `DID_FENCE`; see disagreement A. Inclusive-range validation is still misstated; see F4. |
| 7. Zenbook proof run | **Partly closed / FAIL** | OT §8 now names the no-serial runbook, screen holds, pre-enable unit breadcrumbs, framebuffer preflight, next-boot comparison, allocation lines and a counted fault-poll hold. The internal-disk restriction remains sound. V10 cannot promise the screen is reached while storage runs under unknown surviving translation (F1). V6's “no owner, then firmware” is also not conclusive: a malformed OS descriptor can target an address never allocated to USB. Preserve “unattributed” until phase/descriptor evidence distinguishes it. |
| 8. Kill-switch | **Closed / PASS as a design recipe** | OT §9 puts `vtd` in the image feature list rather than `desktop`, defines previous layer and rollback features, pins build inputs/ID, and supplies structural, binary and behavioural comparisons. The stated panic-location allowance makes this an explicitly qualified equality check, not literal byte equality. No rollback build or equality proof was performed in this review. |
| 9. Invalidation / CPUs / pitfall bank | **Partly closed / FAIL** | OT §§4.3,10 names writers, lock/boot phase, noncoherent publication, present-last ordering, all-unit `Result`s, timeout/stale-cache gates and pitfall rows. But post-publication failure handling is internally inconsistent (F5), and the completion predicate omits invalidation rejection (F6). Requester quiescence remains necessary even with the BSP-only rule. |
| 10. Prior art / licences / dates | **Partly closed / FAIL** | OT §11 now has revisions, licences, dates and a source-to-trap map, with principle-only use stated. The Intel register citation is wrong for the actual cited download; corrected sections and verification limits are below. Linux's named RMRR helper supports a conditional relaxation, not an unconditional guarantee about every firmware implementation. |

## The two disagreements, decided

**A. USB RMRRs — accept the revised choice, with its stated prerequisite.** My original item 6
allowed a documented retirement/refusal path as well as scoped preservation. A controller successfully
handed off or recovered, with legacy SMIs disabled, halted and BME read back off, can retire legacy
USB firmware DMA before receiving an arena-only or blocked domain. An RMRR outside that arena need
not be added to every connectivity device's shared domain. A shared USB/non-USB RMRR remains mapped
for the other function, and its frames remain reserved; relaxing USB's mapping does not free them.
The pinned [Linux helper](https://github.com/torvalds/linux/blob/28a23309c8e4/drivers/iommu/intel/iommu.c)
expressly treats USB RMRRs as conditionally relaxable. This supports the design principle, not proof
that a particular controller passed quiesce. No relaxation or containment claim follows from a failed
quiesce. F2 and F4 must still be resolved; preserving the RMRR in `DID_FENCE` is not the requested fix.

**B. Storage on `RemapFailed` — reject.** OT §6 explicitly says a unit may still translate and
storage will run under whatever it walks. That fails Section 529 verbatim in substance. I-14's scope
does not make an unknown DMA address space safe for storage or guarantee useful diagnostics.

Storage can run through a deliberately constructed, validated identity domain on a successful
`Remapping` path. On an aborted startup, the conservative physical fallback requires **every unit
proven `TES = 0`**, no outstanding transition, and applicable PMR restrictions cleared or otherwise
shown compatible with its buffers. OT §3 guarantees all-off only for its relevant `NotDriven` rows;
it explicitly does **not** guarantee it on `RemapFailed`. Firmware tables that could not be disabled
are not adopted or validated (§3.2). The revision therefore supplies no safe storage exception for
that state. Refuse storage DMA there and display/hold the failure before block init, or establish and
verify an equally explicit safe hardware state before admitting storage. Reaching the framebuffer
does not require executing AHCI/NVMe Identify first.

## Concrete remaining cases and required corrections

**F1 — surviving translation, OT §§3.2,6,8 V10 and §10 `vtd_remap_failed`.** Firmware leaves unit B
translating storage with tables the kernel neither owns nor validates. Disabling B times out. The
state becomes `RemapFailed`, yet block init grants BME and submits Identify using new physical buffer
addresses. B may reject or translate them elsewhere. Alternatively, an OS enable fails after only
some tables/units were installed and rollback cannot clear B. Neither case is the advertised physical
path. The gate “unit left TES=1; storage still boots” must become a refusal gate or prove the precise
safe mapping and ownership conditions, not merely set TES and observe one successful boot.

**F2 — early quiesce refusal is not a shutdown, OT §4.1.** Start with firmware BME=1. BAR mapping,
SMI-disable read-back, or halt fails at Q1/Q3/Q4; Q5 is never reached. The note only promises BME off
“if Q5 got that far” and never binding. This controller can keep firmware DMA into identity memory;
the blocked-domain promise covers quiesced unbound controllers, not this function. Yet §6's failure
row says halted/BME off and §7 broadly claims USB containment. Specify bounded cleanup after every
early error, read back the surviving state, and explicitly report/quarantine or stop for an
uncontained function. Do not relax its RMRR or count it as successfully quiesced. Add an injected
pre-Q5 failure with firmware BME set to the design gates.

**F3 — selector conflicts with the census, OT §§4.1,7.** `0x0C/0x03/0x40` satisfies the literal
class/subclass loop, but §7 says those USB4 routers are untouched identity devices pending a later
quiesce design. Applying xHCI operational-register accesses to that interface is not justified.
Specify supported programming interfaces (EHCI `0x20`, xHCI `0x30`) and explicit skip/report treatment
for USB4 `0x40` and unsupported UHCI/OHCI. A class-only “every USB controller” predicate is too broad.

**F4 — inclusive RMRR bounds, OT §5 preflight.** `[0x1000,0x1fff]` is a valid page-sized inclusive
range, but its limit is not page-aligned. “Page-aligned at both ends” rejects or ignores it; for a
non-USB device it incorrectly forces `NotDriven`. Require aligned base and aligned checked
`limit + 1`, ordered bounds, and overflow-safe reservation/coverage arithmetic. Include this valid
case, reversed bounds, and overflowing limits in the byte/preflight oracle. The pinned Linux
`rmrr_sanity_check` actually checks the exclusive end, not the inclusive limit's alignment.

**F5 — the second invalidation can fail after Present was restored, OT §4.3.** Step 3 writes P=1;
step 4 can then time out. Step 1 alone cannot imply the final entry is P=0. Explicitly clear Present
and publish that cleanup on every post-publication error. Do not promise all subsequent DMA faults
when an invalidation itself failed: a cache may still retain a translation. Keeping BME off prevents
the driver's new DMA; it does not prove that cache empty. Retain all potentially referenced tables
and arena memory, prohibit a later BME grant, and test timeouts in both invalidation rounds on each
unit. Arena §5 step 7 inherits this contract and needs the same correction.

**F6 — busy cleared is not the whole completion contract, OT §§3.1,4.3,10.** The proposed success
test checks only ICC/IVT clearance. It must also reject an invalidation reported as ignored/error,
and preflight the chosen interface. Otherwise a device can be granted BME after commands cleared
without invalidating an old identity mapping. Require successful actual granularity for the global
requests and an error-result KAT, alongside timeout injection. Also specify supported drain semantics
for re-pointing an already used requester; a CPU fence is not a device/fabric drain.

## Specification check and validation

Successfully fetched [Intel document 671081](https://cdrdv2-public.intel.com/671081/vt-directed-io-spec.pdf):
the delivered PDF is **revision 4.0, June 2022, D51397-015**, SHA-256
`e55c50169100cb9a13b719349204c6da92e9d3e75cb24f9e4a23097516b11784`.
Chapter 6 (caching/invalidation) and chapter 9 (translation structures) are correct. Registers are
**§11.4**, not §10.4; chapter 10 concerns performance monitoring. Relevant anchors: §§6.5.1,
6.5.3.3, 6.5.4; §§11.4.6.1 and 11.4.6.3 (completion/granularity and interface restrictions);
§11.4.8.1 (PMEN). Register invalidations are rejected on major-version-6-or-newer hardware.
PMR disable after valid translation is a sound success-path order; PRS must complete, and PMR blocks
are not recorded as remapping faults. Thus V9 cannot rely on a fault record to diagnose every PMR
failure. A PMR failure must not silently permit an unrestricted physical fallback.

Also fetched and checked Intel's [xHCI 1.2 specification](https://www.intel.com.br/content/dam/www/public/us/en/documents/technical-specifications/extensible-host-controler-interface-usb-xhci.pdf):
§4.22.1 covers handoff, §4.21.2 halt before BME clear, and §§4.23.1/5.4.1 support the stated reset
boundaries. These section citations are correct. Forced ownership remains a recovery policy rather
than the specification's normal BIOS-release protocol.

Read both complete design notes at the pinned head, the prior ten-item RETURN, repository AGENTS,
the named runbook, and the existing invalidation helpers. Checked the pinned Linux source's
relaxation/alignment helpers directly. External documents accessed 2026-12-05; paraphrase only,
no borrowed implementation. Linux/FreeBSD last-commit dates and the entire prior-art survey were not
independently re-audited. Known paths were read directly; no semantic discovery was needed.
No kernel edits, hardware/QEMU runs, build-equality result or CI result are claimed. RETURN-only
validation: `git diff --cached --check` before commit.

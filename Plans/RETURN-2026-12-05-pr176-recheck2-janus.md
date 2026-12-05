<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 539 — #176 narrow second re-check (Janus)

Reviewed **`91cb615e60765d1afdffee81ea699b59d88f4bb1`**, OT-132 revision 3 and
BE211 arena revision 4, read from that commit. Dispatch:
`Plans/DISPATCH-2026-12-05-relays-529-530-pr176-rev-recheck.md`, Section 529,
as narrowed and updated by relay 539. This RETURN is on
`codex/pr176-recheck2-janus`, based on `origin/main`
`e342253db92ddcc1e6294955ff4dfc9f40a5affd`, using relay 539's explicit branch and filename.

**Verdict: the requested relay-529 corrections are CLOSED at the design level.
Storage on `Unreadable` remains OPEN / FAIL as a guaranteed-safe DMA policy.**
The latter is explicitly an unresolved exception in the revised note; it does not reopen the
now-correct `RemapFailed` refusal. No OT-132 implementation or runtime result is being approved.

`OT` below is `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`; `Arena` is
`docs/DESIGN-2026-12-05-be211-dma-arena.md`. Findings are from my relay-529 RETURN,
`Plans/RETURN-2026-12-05-pr176-ot132-recheck-janus.md`.

| Finding | Result | Section and reason |
|---|---|---|
| F1: storage under surviving firmware or partial OS translation | **CLOSED / PASS** | OT §§3, 3.2, 6; §8.4 V10; §10 `vtd_remap_failed`. An unproven-off unit means `RemapFailed`; storage is refused and the failure held before block init. A successful Identify is no longer the safety oracle. |
| F2: early USB quiesce failure leaves firmware BME on | **CLOSED / PASS, with the explicit partial-isolation qualification** | OT §4.1 always runs config-space Q5 after Q1–Q4 failure and reads back BME. A failed quiesce never binds, retires its RMRR, or enters the blocked domain. BME that will not clear, including all-ones reads, is explicitly `uncontained`, named on screen, and excluded from the containment claim (§7). §10 injects both Q4 and Q1 failures with firmware BME set. This satisfies the requested cleanup/reporting alternative; it does not prove containment of an uncontained controller. |
| F3: class-only selector catches USB4 | **CLOSED / PASS** | OT §4.1 selects xHCI progif `0x30` and EHCI `0x20`; USB4 `0x40` and other unsupported interfaces are skipped and reported. §§6–7 retain USB4's identity/unrestricted status pending its own design. |
| F4: inclusive RMRR bounds | **CLOSED / PASS** | OT §5 requires ordered bounds, aligned base and checked aligned exclusive end `limit + 1`; all coverage/reservation/overlap arithmetic uses that checked end. The oracle includes valid `[0x1000,0x1fff]`, reversed bounds and `u64::MAX` overflow. |
| F5: round-2 failure after Present restored | **CLOSED / PASS** | OT §4.3 clears and publishes `P = 0` after either round fails, then checks cleanup on every unit. Successful cleanup refuses the bind; failed cleanup marks `vtd-unconfirmed`, permanently denies a later grant, retains every possibly referenced table and arena, and makes no empty-cache claim. Arena §5 step 7 and its failure table inherit exactly that split. OT §10 covers both rounds and cleanup failures per unit. |
| F6: busy-clear alone accepted as completion; interface and drain unspecified | **CLOSED / PASS** | OT §4.4 preflights `VER`/`ECAP.QI`, requires queued invalidation from major version 6, checks register busy-clear plus actual global granularity, or the queued wait status plus no `IQE`/`ITE`/`ICE`. Ignored/error results fail. Drain requests follow `DRD`/`DWD`; requester quiescence remains mandatory, and a CPU fence is not presented as a fabric drain. §§4.3, 10 require error-result and timeout gates. |
| Storage refusal on `RemapFailed` (disagreement B) | **CLOSED / PASS** | OT §§3, 3.2, 6 explicitly require refusal, including virtio-blk, AHCI and NVMe; every DMA consumer must refuse this state. For the DMAR + built-`vtd` physical fallback, every unit must be proven off: two `TES = 0` reads at least 1 ms apart, requested command/status agreement with no outstanding command, and PMR `PRS = 0`. The note now guarantees that condition on its DMAR `NotDriven` paths and refuses when it cannot establish it. |
| §11 VT-d register citation | **CLOSED / PASS** | OT §11 now pins revision 4.0, June 2022, D51397-015 and cites §11.4 for registers, §§11.4.6.1/11.4.6.3 for completion and §11.4.8.1 for PMEN. Chapter 10 is performance monitoring. These match the fetched document. Correcting existing driver comments is explicitly deferred to implementation. |

USB RMRR disagreement A stays **closed**: OT §§4.1, 5 require a passing, read-back quiesce,
retain the reserved frames, and preserve the mapping for any other scoped function. Early failure
cannot satisfy that prerequisite. The other relay-529 wording residuals are also corrected:
OT §3 says partial enable is never *reported* as working; §8.4 V6 keeps an ownerless address
`unattributed`; V9 and §11 T5 distinguish PMR blocks from remapping fault records.

## Open PR question: may storage keep running on `Unreadable`?

**Not safely on the guarantees this note supplies.** OT §3 says unreadable/ambiguous tables do not
run unit initialization; OT §6 acknowledges that the units are unknown but nevertheless admits
physical storage DMA. Absence of a usable DMAR description is not evidence that hardware translation
is disabled. The same note's §3.2 expressly allows firmware to leave translation enabled, with
firmware tables the OS neither owns nor validates. “As today” describes compatibility, not a safety
proof. The connectivity-only scope of I-14 does not make a misdirected storage transfer safe.

**Concrete failing case:** firmware enables a DRHD covering an AHCI or NVMe requester, then the DMAR
checksum or structure is damaged. Classification is `Unreadable`; `iommu::init` does not discover or
disable that unit. Block init sets BME and submits Identify to a newly allocated physical buffer.
The live firmware translation can reject that address or translate it into a different frame.
Neither outcome is the promised physical path, and the latter can corrupt live kernel memory.
An allocator/RMRR conflict is another reason for `Unreadable` (§§3, 5); it supplies no blanket
permission to resume storage either.

Before storage DMA is admitted, one of these must hold for its complete requester path:

- A trustworthy independent discovery/hand-off establishes every applicable unit is off, with no
  pending transition and PMRs cleared or otherwise proven compatible with all storage buffers.
  The note's all-unit “proven off” rule is the conservative sufficient condition.
- The OS owns and validates the active mappings, requester coverage and required invalidations,
  and can prove every storage DMA address reaches the intended buffer (the successful
  `Remapping` route).
- Independent platform evidence establishes there is no applicable translation/protection unit.
  A damaged table alone cannot establish this.

Do **not** probe MMIO addresses from rejected DMAR bytes to manufacture the first proof. If none of
these conditions can be established, refuse new storage DMA on `Unreadable`, keep BME off before
bind/Identify, and show the diagnostic on the storage-independent framebuffer path. Preserve the
`Unreadable` classification and its reason; refusal need not relabel it `RemapFailed`. Firmware-left
BME that cannot be cleared must be reported as uncontained, rather than described as a successful
shutdown. This denies newly started storage DMA; it does not itself recall firmware DMA already
posted.

For closure, add a design gate with unreadable DMAR **and** firmware-left active storage translation:
expect no storage bind, no BME grant and no Identify, with the reason held before block init. Include
an unreadable-table case with units actually off: compatibility may be restored only by the stated
independent proof, not by treating every `Unreadable` machine as physical. The present note supplies
none of those independent proofs, so its current exception remains open.

## Verification and limits

Read the pinned OT sections above, Arena §5's inherited failure contract, and the prior relay-529
RETURN. Known paths were read directly; semantic discovery was unnecessary. Re-fetched the
[Intel VT-d specification](https://cdrdv2-public.intel.com/671081/vt-directed-io-spec.pdf),
SHA-256 `e55c50169100cb9a13b719349204c6da92e9d3e75cb24f9e4a23097516b11784`, and checked its contents,
§§6.5.1, 6.5.2.8, 6.5.4, 11.4.6.1, 11.4.6.3 and 11.4.8.1 against the corrected claims.
The download matches relay 529's revision/hash. No wider prior-art re-audit, kernel change,
build, hardware/QEMU run or implementation gate pass is claimed. RETURN-only validation:
`git diff --cached --check` before commit.

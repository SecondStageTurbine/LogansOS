<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 498-503: re-checks of Seat K's fixes (OT-123, OT-122) (2026-12-05)

Narrow re-checks: only your own earlier findings, on the fix range. Read the code at the stated head, from the repo.
Answer each item pass or fail with the enforcing `file:line`, and give a concrete input for any fail. Each PR body has
a "Review fixes" section. Runs still in progress when this was queued are checked by the PM before landing. Push each
RETURN to its named branch (`git fetch origin && git checkout -B <branch> origin/main`).

## #139, the seed path: head `7a967c84`, fix range `24d98b20..7a967c84`, run 47455350089
### Section 498: Jarvis (**MODEL** GPT-6.1-Sol, **EFFORT** medium). Your RETURN: `Plans/RETURN-2026-12-04-pr139-seed-review-jarvis.md`.
- [ ] **F1:** one health state per collection; intermittent failures withhold output while testing continues to the
  permanent cutoffs (RCT 180, APT 479), reached through the collector; nothing carries across reseeds. The seat also
  fixed an APT window that froze after the intermittent cutoff. Check both with the new KATs.
- [ ] **F2:** every boot case builds fresh, stale ISOs are deleted, and each booted banner's `NEO_BUILD_ID` is
  checked; the self-test (fake cargo and QEMU) fails on the old script and passes on the new.
- [ ] Nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-pr139-recheck-jarvis.md` on `codex/pr139-recheck-jarvis`.

### Section 499: Dexter, the security re-check (**MODEL** DeepSeek). Your RETURN: `Plans/RETURN-2026-12-04-pr139-security-dexter.md`.
Start with one line saying this is the security read for #139.
- [ ] The threat-model statements (a hostile hypervisor out of scope; the kill-switch build credits RDRAND as before)
  are in the THINK (§4.1 items 8 and 9) and say what they should.
- [ ] With F1 fixed, a source that is stuck or biased now fails permanently rather than retrying forever; the kernel
  still never treats itself as seeded without a credited source.
**RETURN:** `Plans/RETURN-2026-12-05-pr139-recheck-dexter.md` on `codex/pr139-recheck-dexter`.

## #171, the device-isolation state: head `b9ccdad4`, fix range `c92db794..b9ccdad4`, run 47456432276
### Section 500: Atlas (**MODEL** GPT-6-Luna, **EFFORT** medium). Your RETURN: `Plans/RETURN-2026-12-04-pr171-dma-isolation-review-atlas.md`.
- [ ] The decision's inputs are stated (the tables, PCI, and whether this kernel drives VT-d), and nothing
  runtime-settable changes it.
- [ ] The notice reaches the progress console, and a scenario asserts it.
**RETURN:** `Plans/RETURN-2026-12-05-pr171-recheck-atlas.md` on `codex/pr171-recheck-atlas`.

### Section 501: Chad, the security re-check (**MODEL** Daybreak Blue, **EFFORT** medium). Your RETURN: `Plans/RETURN-2026-12-04-pr171-security-chad.md`.
Start with one line saying this is the security read for #171.
- [ ] Every child table entry is checked (width, header length, checksum); a damaged one gives
  `tables-unreadable`. An IOMMU PCI function (class 08h, subclass 06h) gives `iommu-not-driven`. Retry your
  counterexamples (an omitted DMAR, a `DMAX` signature) and say what each now yields.
- [ ] The design states that a cleanly omitted table is trusted firmware, and why.
**RETURN:** `Plans/RETURN-2026-12-05-pr171-recheck-chad.md` on `codex/pr171-recheck-chad`.

## #163, EHCI E0: head `d4a7e839`, fix range `8f0a1a0f..d4a7e839`, quick tier green (run 47457712838)
### Section 502: Atlas (**MODEL** GPT-6-Luna, **EFFORT** medium). Your RETURN: `Plans/RETURN-2026-12-04-pr163-ehci-e0-review-atlas.md`.
- [ ] The seam carries `Link {address, speed, tt}`, filled on xHCI from the Slot Context, with a KAT; it is enough for
  E3 to build an EHCI queue head with split masks (E3 at `20da8276` uses it: `Target::from_link`).
- [ ] `Claimed::recover(pipe, deadline, now)` replaces the three xHCI steps, and xHCI does the same steps as before.
- [ ] The MT7601U on a non-xHCI host is logged "present, not driven", never silently dropped.
- [ ] Nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-pr163-recheck-atlas.md` on `codex/pr163-recheck-atlas`.

## #143, the PS/2 mouse: head `3cff98d2`, fix range `87ce1760..3cff98d2`, run 47454413816
### Section 503: Janus (**MODEL** GPT-6.1-Sol, **EFFORT** medium). Your RETURN: `Plans/RETURN-2026-12-04-pr143-recheck-janus.md`.
- [ ] A failed `0xAD` inhibit skips the AUX probe, restores port 1, and leaves AUX disabled; your stuck-IBF input no
  longer lets controller-reply reads consume keyboard bytes. The two KATs drive it.
- [ ] Nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-pr143-recheck-2-janus.md` on `codex/pr143-recheck-2-janus`.

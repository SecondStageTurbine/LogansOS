<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 768: CCP TRNG narrow re-check

Jarvis, 2026-12-07. Reviewed `origin/claude/ot123-ccp-trng` at
`cc52b6a24`, range `a7b00b56d..cc52b6a24` (one commit). The dispatch was
fetched and read. The range changes six files; outside `Plans/` and `docs/`,
the `kernel/src/drivers/pci.rs` diff is comment-only, and the other source
changes are comment-only as well. No functional code change is present.

**Verdict: CLOSED on every requested item.** The code review of the CCP source
is cleared, subject to the shared PCI fix on
`claude/pci-cap-extent-check` (`f2e5daba9`) landing first.

## 1. Item 1a — CLOSED, conditional on the shared PCI fix

The wording now states the supported claim: the BAR and COMMAND are restored;
STATUS's write-one-to-clear bits may be cleared by the COMMAND write, as by
every COMMAND write today; and “no persistent configuration change” depends on
the true halfword write fix. THINK section 3 says this at
`docs/THINK-2026-12-07-ccp-trng.md:47-50`, and section 3.3 gives the full
qualification at `docs/THINK-2026-12-07-ccp-trng.md:115-121`.

The same dependency and interim wording are carried into
`kernel/src/rng/ccp.rs:13-19`, `kernel/src/rng/ccp.rs:252-255`,
`kernel/src/rng/ccp_logic.rs:11-16`, and the `memory_bar_size` documentation at
`kernel/src/drivers/pci.rs:669-674`. The cited shared fix is explicitly named
as `f2e5daba9`; until it lands, the W1C qualification remains the claim.

## 2. Item 1b — CLOSED

THINK section 3.3 states that restoration holds on every returning path. It
also states the boundary: a fatal exception or machine check mid-sizing leaves
decode off and the BAR at its sizing value, and that ends the boot, at
`docs/THINK-2026-12-07-ccp-trng.md:122-125`.

## 3. Item 3 — CLOSED

THINK section 7 now says the equality claim is between the two sides built in
one environment, and that the listed hashes are values from that one
environment, at `docs/THINK-2026-12-07-ccp-trng.md:188-202`.

## 4. Dexter's two comments — CLOSED

The feature comment in `kernel/Cargo.toml:466-470` says the CCP is “mixed into
reseeds (never the seed on its own).” The product image feature-list comment in
`tools/xtask/src/main.rs:9557-9559` says the same.

## 5. Previously closed items — CLOSED

The prior relay-747 closed items remain closed: the calibrated-time/no-spin
boundary and no-clock refusal remain documented at
`docs/THINK-2026-12-07-ccp-trng.md:53-60` and `:156-162`; the PMCSR/read-only
precondition remains at `kernel/src/rng/ccp.rs:239-255`; and the additive,
fail-closed policy remains at `kernel/src/rng/ccp_logic.rs:18-21` and
`docs/THINK-2026-12-07-ccp-trng.md:69-78,215-227`.

No close-gate run or disk reclaim was performed; this was the requested narrow
docs/comments re-check.

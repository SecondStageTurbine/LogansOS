<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 579-581: the isolation notice for iommu-not-driven, and EHCI E1's re-checks

Seat K's (Claude-authored) branches, no PR yet:
- Notice: `claude/ot123-isolation-notice-not-driven` @ `8af0c5651ea389abe5604073a1ab4f08adef7667`, range
  `19fe8fc98..8af0c5651` (1 commit, 5 files). It makes the platform raise its plain notice on `iommu-not-driven`, per
  J.c.'s 2026-12-05 rule (`CLAUDE.md`, I-14).
- E1 (#168's EHCI driver, rebased): `claude/ot123-ehci-e1-isolation-wip` @ `91774ef66420e1cee3477ef4e19654f1824eac02`,
  stacked on the notice; its own commits are `8af0c5651..91774ef66` (10 commits: #168's 1/n-8/n, a const-assert fix,
  and 9/n, which reads the isolation state before bus mastering).

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`, then
fetch the branch in your section. The earlier E1 reviews are relays 507 (Atlas) and 508 (Depak); their RETURNs are on
main. RAG: `http://127.0.0.1:8404/health`; if it's down, note it. Answer pass/fail (or closed/open) with `file:line`,
and a concrete input for any fail. Push your RETURN (docs-only: no close-gate run, no disk reclaim).

## Relay 579: the notice (Chad, GPT-6-Luna, high)

BRANCH: `codex/isolation-notice-chad`. RETURN: `Plans/RETURN-2026-12-06-isolation-notice-chad.md`. Review
`19fe8fc98..8af0c5651` only.

1. `iommu-not-driven` now needs the notice exactly as `no-iommu` does, and `tables-unreadable` still refuses.
2. The notice is raised once, by the platform, before any driver admits DMA under it.
3. The host tests cover each isolation state's notice decision, and would fail if `NotDriven` were dropped from it.
4. Nothing else in `dma_isolation` changed, and no test was weakened.

## Relay 580: E1 code re-check (Atlas, GPT-6.1-Sol, medium)

BRANCH: `codex/ehci-e1-recheck-atlas`. RETURN: `Plans/RETURN-2026-12-06-ehci-e1-recheck-atlas.md`. Review
`8af0c5651..91774ef66`.

1. Your relay-507 FAIL 1: a schedule-start timeout now halts the controller before returning.
2. Your relay-507 FAIL 2: the trap bank has the async-advance doorbell row, with a discriminator.
3. The const-assert fix is correct and changes no layout.

## Relay 581: E1 containment re-check (Depak, DeepSeek, high)

BRANCH: `codex/ehci-e1-recheck-depak`. RETURN: `Plans/RETURN-2026-12-06-ehci-e1-recheck-depak.md`. Same range as 580.

1. qTD page pointers can no longer reach past the fenced span.
2. Host-system-error is read, and the controller is halted on every failure path.
3. A linked queue head is never freed while the controller can still see it, including the hub case on the 80E3.
4. The device-isolation state is read before bus mastering is enabled (9/n), and admission follows the I-14 rule:
   admitted with the c2 proof when remapping; arena plus notice on `no-iommu` and `iommu-not-driven`; refused on
   `tables-unreadable`. The unreadable leg is covered by a KAT only (forcing it would need a build flag I-14 forbids):
   say whether that KAT is enough.

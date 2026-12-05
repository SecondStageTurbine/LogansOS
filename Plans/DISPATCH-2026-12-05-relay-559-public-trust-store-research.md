<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 559 (Prometheus, J.c.'s local Qwen model): the public trust store and how it stays current (research only, no code)

MODEL: J.c.'s local Qwen, run in OpenCode on his PC.
WORKTREE: `E:\AI Automation\workers\prometheus`.
BRANCH:   `prometheus/trust-store-research` (`git fetch origin && git checkout -B prometheus/trust-store-research origin/main`)
READ:     `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-05-relay-559-public-trust-store-research.md`

## Why
LogansOS can make TLS connections (rustls, `userland/libneo/src/tls.rs`, `userland/fetch-broker/src/tls.rs`), but the
only trusted root is a test root (`PHASE4_TEST_ROOTS`), so it can't verify any real server. Your mail and news
research (§5.1) found this blocks both the feed panel and mail, and the browser too. Adding a root list is a small
build. The hard part is what happens after: an OS with no update service still has to drop a distrusted root, notice
an expired one, and handle a revoked certificate. This research answers that before the build is dispatched.

## Read first
- `docs/RESEARCH-2026-12-05-mail-news-FINDINGS.md` §5.1 (your own finding).
- `Plans/DECISION-2026-12-04-ot129-post-quantum.md` and `docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md` (TLS policy;
  OT-129 rung 1 is where the store would land).
- `userland/libneo/src/tls.rs`, `userland/fetch-broker/src/tls.rs` and `src/main.rs` (what exists).
- `CLAUDE.md`: the prior-art survey rule (licences, last commit dates) and the byte-oracle rule.

## Deliver
`docs/RESEARCH-2026-12-05-trust-store-FINDINGS.md`, first line `<!-- SPDX-License-Identifier: CC-BY-4.0 -->`. Mark each
claim's source as before.
1. **Which root list.** Mozilla's NSS store, `webpki-roots`, `webpki-root-certs`, the platform stores of other OSes:
   what each contains, its licence (the data's and the crate's, separately), how it's built from Mozilla's data,
   update cadence, last release and commit. Which roots are trusted for server auth only, and which carry
   distrust-after dates that a plain list loses.
2. **Keeping it current without an updater.** How often roots are added and distrusted in practice (count the events
   in the last few years from Mozilla's own records). What happens to an OS image that is a year old. Options: a
   signed store file updated separately from the OS, an expiry date on the store itself, a refusal mode when it's too
   old. What other small or offline systems do.
3. **Revocation.** OCSP, OCSP stapling, CRLs, CRLite and Mozilla's intermediate preloading, short-lived certificates:
   which of these rustls supports, what each costs (network calls, size, privacy), and what browsers actually enforce
   today.
4. **Distrust and partial trust.** How to carry Mozilla's distrust-after dates and name constraints into a rustls
   verifier; whether `rustls-platform-verifier` or `webpki` already does.
5. **The owner's control.** Adding a private root (a home server), removing one, and showing what's trusted; where
   that state lives and who may change it (the vault, a capability, the owner's yes).
6. **A ladder** in our units (cycles, dependencies, gates): the minimal store first, then updates, then revocation.
7. **The validation clock.** Both TLS helpers check certificate dates against a fixed 2026-05-30 time
   (`FIXED_TIME_2026_05_30` in `userland/libneo/src/tls.rs` and `userland/fetch-broker/src/tls.rs`), a first-build
   placeholder. Say what a trusted wall clock needs to be before it replaces that (the realtime clock and its
   confirm/status calls, `SYS_CLOCK_CONFIRM_REALTIME`, `SYS_CLOCK_REALTIME_STATUS`), and what TLS should do when the
   clock isn't trusted yet. Relay 558's fact-check raised this.
8. **Recommendation** and what would prove it wrong.

## Rules
Research only: no code, no dependency changes. Exact bytes, hashes or certificate data come from raw sources fetched
with curl or git, never a summarizing fetch. No names or personal details. No model identifiers. Commit and push
after each section.

## RETURN
Commit the findings on your branch, push, and reply with the commit SHA.

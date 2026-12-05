<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 510 (Prometheus, J.c.'s local Qwen model): mail and news built into the OS, research (backlog B-1, B-2; research only, no code)

MODEL: J.c.'s local Qwen (35B, mixture of experts), run in OpenCode on his PC.
WORKTREE: `E:\AI Automation\workers\prometheus`.
BRANCH:   `prometheus/mail-news-research` (`git fetch origin && git checkout -B prometheus/mail-news-research origin/main`)
READ:     `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-05-relay-510-mail-news-research.md`

## Why
J.c. wants mail and news built into the OS (backlog B-1 and B-2 in `docs/BACKLOG.md`), not as web pages: a plain,
fast mail view, a feed panel, and Arthur able to read what's new and draft a reply when asked. Nothing is built yet.
This research says what it would take.

## Read first
- `docs/BACKLOG.md` (B-1, B-2), `CLAUDE.md` (the prior-art survey rule, I-15 capabilities, the byte-oracle rule).
- `docs/THINK-2026-10-29-ot88-app-model.md` (how an app gets authority), `docs/ADR-075-cap-bounded-password-vault.md`
  (where account passwords would live), `Plans/DECISION-2026-12-04-ot129-post-quantum.md` (TLS policy),
  `docs/THINK-2026-12-04-arthur-acts.md` (how Arthur acts for the owner, with permission).
- The interface ladder's docked side panel: `docs/THINK-2026-12-04-interface-gap-and-ladder.md` §6a.

## Deliver
`docs/RESEARCH-2026-12-05-mail-news-FINDINGS.md`, first line `<!-- SPDX-License-Identifier: CC-BY-4.0 -->`. Mark each
claim's source as before.
1. **Mail protocols:** IMAP (with IDLE), SMTP submission, JMAP; OAuth 2.0 sign-in for the big providers versus app
   passwords; what each provider requires today. What the smallest useful client needs.
2. **Feeds:** RSS and Atom first; then whether ActivityPub (read-only following) and Matrix are worth it later.
3. **Libraries:** Rust crates for each protocol, MIME parsing, HTML-to-text for mail bodies, and feed parsing; one
   row each with licence, last commit date, `no_std` or `std` needs, and maintenance state.
4. **Security and permission:** mail and feeds are untrusted input. How the OS keeps a hostile message from doing
   anything (no scripts; how images and links are handled; how the parser is isolated). How a mail account's
   credentials stay in the vault. What network permission the mail app gets (one server, not the internet). What
   Arthur may do with mail, and what always needs the owner's yes (sending, deleting).
5. **Dependencies on our stack:** TLS, DNS, the network broker, the vault, the side panel. What exists, what's
   missing.
6. **A ladder:** a read-only feed panel first, then read-only mail, then sending; each rung with its gate and cost in
   our units.
7. **Recommendation** and what would prove it wrong.

## Rules
Research only: no code, no dependency changes. No names or personal details, no account names or addresses. No model
identifiers. Commit and push after each section.

## RETURN
Commit the findings on your branch, push, and reply with the commit SHA.

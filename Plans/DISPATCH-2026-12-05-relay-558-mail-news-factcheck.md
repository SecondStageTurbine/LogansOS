<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 558: fact-check of the mail and news research (Chad, GPT-6-Luna, high)

MODEL: GPT-6-Luna, EFFORT: high. A cross-family check (Codex against Qwen) of a ~1,600-line research document that
will shape an app lane; no kernel or SMP code is involved.

BRANCH: `codex/mail-news-factcheck-chad` (`git fetch origin && git checkout -B codex/mail-news-factcheck-chad origin/main`).
RETURN: `Plans/RETURN-2026-12-05-mail-news-factcheck-chad.md`.

Read with:
```
git fetch origin
git show origin/main:Plans/DISPATCH-2026-12-05-relay-558-mail-news-factcheck.md
git show origin/main:docs/RESEARCH-2026-12-05-mail-news-FINDINGS.md
git show origin/main:Plans/DISPATCH-2026-12-05-relay-510-mail-news-research.md   # what was asked
```

The document is Prometheus's (local Qwen) answer to relay 510: a mail and news (feeds) app for LogansOS. Seven
sections: mail protocols, feeds, a Rust library survey, security and permissions, dependencies on our stack, a ladder,
and a recommendation. Pull any exact byte, RFC text or licence file from the raw source, never a summarizing fetch.
RAG: `http://127.0.0.1:8404/health`; if it's down, note it.

## Checklist (pass/fail with the document's line and your source; a correction for every fail)

1. The protocol claims in §1-§2 (IMAP4rev1/rev2 and the extensions named, SMTP submission and its auth, JMAP, RSS 2.0,
   Atom, JSON Feed, conditional GET) match the RFCs and specs they cite, with the right RFC numbers.
2. §3's library table: every crate's licence, last-commit date and maintenance state are correct (give the SHA and
   date you checked), and no GPL/LGPL/AGPL or unlicensed crate is proposed for vendoring.
3. §4's threat model covers hostile HTML and MIME, remote content and tracking pixels, held credentials, and TLS
   certificate checking; name any serious gap.
4. §5's claims about our own stack (TLS and the root store, DNS, sockets, the browser's rendering boundary) match
   the code on main; cite files.
5. §6 uses cycles, dependencies and gates, not human calendar time.
6. §7's recommendation follows from the evidence, and its "what would prove it wrong" tests are real tests.
7. Anything a mail and news lane would need that the document misses.

RETURN is docs-only: no close-gate run and no disk reclaim.

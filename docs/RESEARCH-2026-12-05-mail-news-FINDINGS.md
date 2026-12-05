<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Mail and news built into the OS: findings

**Status:** section 1 of 7 delivered; sections 2-7 follow.

**Scope:** research only, per relay 510. This document says what it would take to
build mail (backlog B-1) and feeds (B-2) into the OS as first-class views rather
than web pages, and what each protocol, provider, library, and permission decision
costs. No code and no dependency changes are made here.

**Claim marks:** [S] means read verbatim in a primary source during this dispatch
(the RFC text, the provider's own help page, or the library's own repository);
[SM] means indirect - a conclusion drawn from primary sources or from a summary;
[U] means unverified. Citation style is `[S: <source-id>]`, where the source id is
the RFC number or the provider/crate path. Each section ends with the full URLs it
used.

## 0. Method and the shape of the answer

Three questions decide the whole design, and they are answered in this order:

1. **What does the wire look like?** Mail is IMAP plus SMTP submission, with JMAP
   as a newer alternative; feeds are RSS, Atom, and JSON Feed, with ActivityPub and
   Matrix as later candidates. Section 1 and section 2 answer this.
2. **What can we build it with?** A Rust crate for each protocol, MIME parsing,
   HTML-to-text, and feed parsing, each with its licence and last commit date.
   Section 3 is the survey the project's unfamiliar-feature rule requires.
3. **What may it touch?** Mail and feeds are untrusted input and credentialed
   accounts. Section 4 answers the permission and isolation questions, section 5
   maps the dependencies onto what the OS already has, section 6 is the ladder, and
   section 7 is the recommendation with its falsifiers.

Two framing decisions are made here, not later:

- **The client is not a browser.** The OS already has a web path (`fetch-broker`);
  the mail and feed work reuses the network stack and TLS but never renders remote
  HTML as a page. A message body is parsed to text and drawn by our own view code.
- **Credentials never enter the app.** The vault (ADR-075) holds the account secret
  and performs the authenticated operation, or hands the app a one-shot grant. The
  mail app never holds the password. Section 4 works out which of those two shapes
  is buildable.

## 1. Mail protocols: IMAP, SMTP submission, and JMAP

### 1.1 The three candidate wires

A mail client needs two directions: read the mailbox, and submit a message. There
are three serious ways to get them, and they are not interchangeable:

| Wire | Read | Send | Shape | Where it is offered |
|---|---|---|---|---|
| IMAP + SMTP submission | IMAP4rev1/rev2 | SMTP submission | Text protocol, server-side mailbox, per-message fetch | Nearly every provider and self-hosted server |
| JMAP | JMAP core + mail | JMAP submission | JSON over HTTPS, batched calls, server-side query | A minority of servers; Fastmail is the reference |
| Provider HTTP API | Vendor API | Vendor API | JSON, vendor-specific | Gmail, Microsoft Graph, and others, each different |

POP3 is deliberately excluded. It downloads and often deletes from the server, has
no flag or folder model, and no useful incremental sync; a mail view built on POP3
would be a different product. [S: RFC 1939, read only enough to exclude it]

The smallest useful client therefore means **IMAP for reading plus SMTP submission
for sending**, with JMAP as an alternative for servers that offer it and provider
APIs out of scope for the first build. That is the same conclusion Thunderbird,
Apple Mail, and every small client reaches; the rest of this section is about what
"smallest" has to include to be correct rather than demo-grade.

### 1.2 IMAP: the parts a real client needs

IMAP4rev1 is RFC 3501 (March 2003). IMAP4rev2 is RFC 9051 (August 2021) and
obsoletes rev1. In practice rev2 is an extension set that servers adopt selectively;
a client should implement rev1 plus the extensions it needs, and treat rev2 as
available when `CAPABILITY` says so. [S: RFC 3501, RFC 9051]

**The minimum command set.** A read-only mail view can start with:

- `CAPABILITY` - discover extensions before choosing an auth mechanism.
- `AUTHENTICATE` (or `LOGIN` when the server offers nothing better) - over TLS only.
- `SELECT` or `EXAMINE` - open a mailbox; `EXAMINE` is read-only and is the right
  default for a view that must not mark messages seen.
- `UID FETCH ... (ENVELOPE FLAGS INTERNALDATE RFC822.SIZE BODYSTRUCTURE)` - the list
  view, without message bodies.
- `UID FETCH ... BODY.PEEK[]` - one body on demand, without setting `\Seen`.
- `UID STORE ... +FLAGS (\Seen)` - set state explicitly when the user opens a message.
- `UID SEARCH` - at least the date and flag queries; full-text search can wait.
- `IDLE` - new-mail notification while the account is open.

Sending adds `APPEND` (to file the sent copy) and the SMTP session in 1.3.

**Extensions that are worth their weight, in order:**

- `IDLE` (RFC 2177) - server push without polling. One connection parked in IDLE;
  the server sends `* n EXISTS` and `* n RECENT` when the mailbox changes. [S: RFC 2177]
- `UIDPLUS` (RFC 4315) - `UID EXPUNGE`, `APPENDUID`, and `COPYUID`, so a client can
  delete exactly the messages it means to and learn the UID of what it appended.
  Without it, `EXPUNGE` can delete messages another client marked. [S: RFC 4315]
- `MOVE` (RFC 6851) - atomic move, useful for "archive" and "junk". [S: RFC 6851]
- `SPECIAL-USE` (RFC 6154) - the server labels `\Sent`, `\Drafts`, `\Trash`,
  `\Junk`, and `\Archive`, so the client does not guess folder names by string.
  This is the correct fix for the "Sent folder is called Sent Items / Sent Mail /
  Sent" trap. [S: RFC 6154]
- `CONDSTORE` / `QRESYNC` (RFC 7162) - `HIGHESTMODSEQ` and `VANISHED` let a client
  resync flags and deletions after a disconnect without refetching the mailbox.
  Without it, resync is a full flag fetch. [S: RFC 7162]
- `COMPRESS=DEFLATE` (RFC 4978) - worth it on metered or slow links; not required.
- `SASL-IR` (RFC 4959) and `LITERAL+` (RFC 2088) - one round trip saved each; cheap
  to support once the parser handles continuations.

**Authentication.** Over TLS, the options in order of preference are `OAUTHBEARER`
(RFC 7628), the de-facto `XOAUTH2` that Gmail and Microsoft document, `PLAIN` or
`LOGIN` with an app password, and `SCRAM-SHA-256` where offered. `STARTTLS`
(RFC 2595, updated by RFC 8314) upgrades a plaintext port; implicit TLS on 993 is the
better default because it cannot be stripped by an attacker who blocks the upgrade.
[S: RFC 7628, RFC 8314]

**What IMAP actually hands you is not text.** `BODYSTRUCTURE` describes MIME parts,
encodings, and charsets; the client must transfer-decode (base64, quoted-printable),
convert the charset to UTF-8, and for HTML choose a rendering policy. That work is
section 3's MIME and HTML-to-text survey; it is not optional, because a "plain mail
view" that shows raw base64 is not a mail view.

### 1.3 SMTP submission

Sending is a separate protocol with a separate port and its own traps.

- **Transport:** RFC 5321. **Submission:** RFC 6409 (STD 72), which defines port 587
  as the authenticated submission port; implicit TLS on 465 is also common. Port 25
  is for relay and is blocked by many access networks, so a client should default to
  submission. [S: RFC 5321, RFC 6409]
- **Minimum session:** `EHLO`, `STARTTLS` (or implicit TLS), `AUTH`, `MAIL FROM`,
  `RCPT TO`, `DATA`, `.`, `QUIT`. Dot-stuffing, the 998-octet line limit, and the
  `250`/`354`/`354` continuation handling are the parts a hand-written client gets
  wrong first.
- **Extensions worth having:** `SIZE` (refuse over the server's limit before
  sending), `8BITMIME` (RFC 6152) for UTF-8 bodies, `SMTPUTF8` (RFC 6531) for
  internationalised addresses, `CHUNKING`/`BDAT` (RFC 3030) for large messages, and
  `DSN` (RFC 3461) for delivery reports.
- **Submission does not file a copy.** SMTP delivers to the recipient; it does not
  append to the sender's `Sent` mailbox. The client must `APPEND` the message to the
  `\Sent` mailbox itself (or rely on the provider doing it, which not all do). A
  client that forgets shows an empty Sent folder and a duplicate on the next sync if
  it guesses wrong. This is a classic trap and belongs in the ladder's acceptance
  test. [S: RFC 6409 does not define a Sent copy; the requirement follows from the
  protocol's scope, [SM]]
- **Bounces are asynchronous mail.** A `250` at `DATA` means the server accepted the
  message, not that it was delivered. Delivery failures come back later as DSN
  messages, which the client must show as ordinary mail and ideally recognise.
- **SPF, DKIM, and DMARC are not the client's job.** The sending domain's policy is
  enforced by the receiving side; a client that submits through a provider inherits
  the provider's signing. A self-hosted account must configure its own, and that is
  outside the mail-view build. [SM]

### 1.4 JMAP

JMAP is the modern alternative, and it is genuinely simpler to implement correctly
than IMAP:

- **Core:** RFC 8620 (2019). **Mail:** RFC 8621 (2019). **Push over WebSocket:**
  RFC 8887. **Blob management:** RFC 9404. [S: RFC 8620, RFC 8621, RFC 8887]
- **Shape:** JSON over HTTPS, with batched method calls (`Email/query`,
  `Email/get`, `Email/set`, `Mailbox/get`, ...), server-side sort and filter, and a
  push channel instead of `IDLE`. A client sends one request for a whole screen
  rather than a FETCH per message. [S: RFC 8620 section 3, RFC 8621]
- **Auth:** OAuth 2.0 bearer tokens or HTTP basic. Fastmail, the reference
  implementation, offers OAuth for distributed apps and API tokens for personal use.
  [S: fastmail.com/dev]
- **Adoption is the problem.** Fastmail documents JMAP as its native protocol; a
  minority of other servers implement it. Gmail and Microsoft do not offer JMAP;
  they offer IMAP plus their own HTTP APIs. [S: fastmail.com/dev; the absence at the
  other two is [SM] from their own developer documentation]

The strategic reading: JMAP is the better protocol and the worse bet as a first
target, because it covers the smallest number of accounts. It is the right second
path once the IMAP client exists, and it is the right first path if the target
account is Fastmail.

### 1.5 OAuth 2.0 versus app passwords, provider by provider

This is the single biggest schedule risk in the whole feature, because it is
controlled by providers, not by us. The state as read:

| Provider | What IMAP/SMTP authentication requires today | OAuth 2.0 | App password | Note |
|---|---|---|---|---|
| Google (Gmail, Workspace) | OAuth 2.0 (`XOAUTH2`); app passwords for apps that cannot use it | Yes | Only with 2-Step Verification | Google's admin help is titled "Transition from less secure apps to OAuth"; the user help says an app password is available when 2-Step Verification is on |
| Microsoft (Exchange Online, Microsoft 365) | OAuth 2.0 only for IMAP/POP/SMTP AUTH | Yes | Prevented for apps that do not support two-step verification | Basic authentication is disabled in all tenants; OAuth 2.0 support for IMAP/POP/SMTP AUTH dates from 2020 |
| Yahoo | Third-party app password | Not verified here | Yes | Yahoo's help says third-party mail apps that do not use Yahoo's sign-in page need a generated app password |
| Apple iCloud | App-specific password | Not verified here | Yes | Apple's help: app-specific passwords let non-Apple apps sign in for mail, contacts, calendars |
| Fastmail | OAuth 2.0 for distributed apps; app password otherwise | Yes | Yes | JMAP also accepts an API token |
| Proton | Via Proton Mail Bridge only | Bridge session | Bridge generates local credentials | Bridge is a desktop app that speaks IMAP/SMTP locally and keeps the account encrypted end to end |
| Self-hosted (Dovecot, etc.) | SASL PLAIN/LOGIN over TLS, or SCRAM | Server-dependent | Not applicable | The easiest target for a first end-to-end test |

**What this means for the smallest client.** A client that supports only
username-plus-password can reach Yahoo, iCloud, Fastmail, Proton-through-Bridge, and
self-hosted accounts, but not Gmail or Microsoft 365. Those two are the accounts most
users will try first, so "app passwords only" is a demo, not a product. Conversely,
OAuth 2.0 is not one integration: each provider has its own app registration, client
id, redirect policy, scope strings, and token endpoint, and the client must hold
refresh tokens in the vault and handle expiry mid-session.

**The OAuth shape for a desktop OS.** The relevant standards are RFC 8252 (OAuth 2.0
for native apps, which prefers an external user-agent and a loopback redirect) and
RFC 7636 (PKCE, which removes the client secret from public clients). A native client
opens the system browser to the provider's consent page, receives the redirect on a
loopback listener or a custom URI scheme, exchanges the code with PKCE, and stores
the refresh token. An embedded web view is explicitly discouraged by RFC 8252 because
the app can read the password. [S: RFC 8252, RFC 7636]

That shape has two consequences for this OS. First, the consent step needs a browser
or a minimal consent window, and the redirect needs either a loopback listener (a
network-permission question) or a URI-scheme handoff (an app-model question). Second,
the refresh token is a long-lived secret and belongs in the vault under the same
rules as a password (ADR-075). Neither is free; section 4 and section 5 price them.

### 1.6 The smallest useful client, in dependency order

The smallest client that is correct rather than a demo:

1. **A validated TLS connection** to one host (993 for IMAP, 587 or 465 for
   submission), with certificate and name checking. Section 5 maps this to the
   existing TLS code.
2. **SASL authentication**, starting with `PLAIN`/`LOGIN` over TLS for app-password
   providers, then `OAUTHBEARER`/`XOAUTH2` for the two that require it.
3. **An IMAP parser** that handles tags, untagged responses, literals, continuation
   requests, and `OK`/`NO`/`BAD`; this is the part that eats iterations.
4. **Mailbox and message sync:** `SELECT`, `UID FETCH` for the list, `BODY.PEEK[]` for
   a body, `STORE \Seen`, and a local cache keyed by `UIDVALIDITY` plus `UID`.
5. **MIME decoding:** transfer encodings, charsets, multipart, and a policy for HTML
   (section 3 and section 4).
6. **SMTP submission**, including `APPEND` to the `\Sent` mailbox.
7. **`IDLE`** for new mail, with re-issue on timeout; polling is an acceptable first
   rung.

Deferred without loss for the first rung: `CONDSTORE`/`QRESYNC`, server-side full-text
search, Sieve filters, S/MIME or PGP, calendar and contacts, and push for more than
the inbox.

### 1.7 The protocol traps that decide the ladder

Each of these has bitten a real client, and each is a discriminator the gate can
test:

- **`UIDVALIDITY` changed.** The server may rebuild a mailbox and invalidate every
  cached UID. A client that keeps its cache shows wrong messages. Discriminator: after
  a server-side rebuild, the client must detect the new `UIDVALIDITY` and drop the
  cache. [S: RFC 3501 section 2.3.1.1]
- **`BODY[]` marks the message seen.** A list view that fetches full bodies with
  `BODY[]` instead of `BODY.PEEK[]` silently marks everything read. [S: RFC 3501
  section 6.4.5]
- **`IDLE` is not forever.** The server may time the connection out (RFC 2177
  suggests re-issuing at least every 29 minutes) and may limit concurrent
  connections per account. A client that holds one IDLE connection per folder will
  hit the limit. [S: RFC 2177 section 3]
- **Literals are length-prefixed and interact with continuation.** A parser that
  reads lines cannot parse `{123}` literals; it must switch to counted reads. [S:
  RFC 3501 section 4.3]
- **Gmail labels are folders over one message.** A message can appear in several
  IMAP folders at once; a folder-per-message cache duplicates it. The client needs a
  message identity beyond "the folder I found it in". [SM from the IMAP model plus
  Gmail's documented label behaviour]
- **The Sent copy is the client's job** (1.3), and a retry after a timeout can
  duplicate it. Deduplicate on `Message-ID` plus the account, and make `APPEND`
  idempotent where `UIDPLUS` gives an `APPENDUID`. [S: RFC 4315]
- **Charset and 8-bit data.** The world is not UTF-8 on the wire; headers can be
  RFC 2047 encoded-words and bodies can be any charset the MIME part names. Decode
  before display and never pass raw bytes to the text view. [S: RFC 2047]
- **OAuth token expiry mid-session.** The server starts returning `NO [AUTHENTICATIONFAILED]`
  or an `EXPUNGE`-adjacent error; the client must refresh and retry once, not drop
  the mailbox. [SM from the OAuth model and provider documentation]
- **Provider rate limits.** Gmail and Microsoft throttle aggressively; a client that
  fetches a body per message on a first sync will be throttled. Batch and back off.
  [SM]

### 1.8 Sources for this section

- RFC 3501 (IMAP4rev1): `https://www.rfc-editor.org/rfc/rfc3501.txt`
- RFC 9051 (IMAP4rev2): `https://www.rfc-editor.org/rfc/rfc9051.txt`
- RFC 2177 (IDLE): `https://www.rfc-editor.org/rfc/rfc2177.txt`
- RFC 4315 (UIDPLUS): `https://www.rfc-editor.org/rfc/rfc4315.txt`
- RFC 6851 (MOVE): `https://www.rfc-editor.org/rfc/rfc6851.txt`
- RFC 6154 (SPECIAL-USE): `https://www.rfc-editor.org/rfc/rfc6154.txt`
- RFC 7162 (CONDSTORE/QRESYNC): `https://www.rfc-editor.org/rfc/rfc7162.txt`
- RFC 7628 (OAUTHBEARER): `https://www.rfc-editor.org/rfc/rfc7628.txt`
- RFC 8314 (cleartext considered obsolete): `https://www.rfc-editor.org/rfc/rfc8314.txt`
- RFC 5321 (SMTP): `https://www.rfc-editor.org/rfc/rfc5321.txt`
- RFC 6409 (submission): `https://www.rfc-editor.org/rfc/rfc6409.txt`
- RFC 3030 (CHUNKING): `https://www.rfc-editor.org/rfc/rfc3030.txt`
- RFC 6531 (SMTPUTF8): `https://www.rfc-editor.org/rfc/rfc6531.txt`
- RFC 8620 (JMAP core): `https://www.rfc-editor.org/rfc/rfc8620.txt`
- RFC 8621 (JMAP mail): `https://www.rfc-editor.org/rfc/rfc8621.txt`
- RFC 8887 (JMAP over WebSocket): `https://www.rfc-editor.org/rfc/rfc8887.txt`
- RFC 8252 (OAuth for native apps): `https://www.rfc-editor.org/rfc/rfc8252.txt`
- RFC 7636 (PKCE): `https://www.rfc-editor.org/rfc/rfc7636.txt`
- Google app passwords: `https://support.google.com/accounts/answer/185833`
- Google less-secure-apps transition: `https://knowledge.workspace.google.com/admin/sync/transition-from-less-secure-apps-to-oauth`
- Microsoft basic-auth deprecation: `https://learn.microsoft.com/en-us/exchange/clients-and-mobile-in-exchange-online/deprecation-of-basic-authentication-exchange-online`
- Yahoo app passwords: `https://help.yahoo.com/kb/SLN15241.html`
- Apple app-specific passwords: `https://support.apple.com/en-us/102654`
- Fastmail developer protocols: `https://www.fastmail.com/dev/`
- Proton Bridge / IMAP setup: `https://proton.me/support/imap-smtp-and-pop3-setup`

<!-- APPEND-HERE -->

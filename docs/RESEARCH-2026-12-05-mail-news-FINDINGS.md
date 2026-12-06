<!-- SPDX-License-Identifier: CC-BY-4.0 -->

> **Read with its fact-check (2026-12-05).** Relay 558 (`Plans/RETURN-2026-12-05-mail-news-factcheck-chad.md`) found
> that the TLS helpers check certificate dates against a fixed 2026-05-30 time (so rung 0 also needs the trusted wall
> clock), that the first mail rung does put the password in the app's hands during SASL, and that cache privacy,
> quotas and purge are missing. Its corrections and its §7 list win where they differ. Any mail or news build
> dispatch cites both.
# Mail and news built into the OS: findings

**Status:** all 7 sections delivered.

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

## 2. Feeds: RSS, Atom, JSON Feed, and the later candidates

### 2.0 What a feed panel actually needs

A feed panel is smaller than a mail client but shares the same three layers: fetch,
parse, and draw. Its job is:

- keep a set of feed URLs with the last fetch state (`ETag`, `Last-Modified`, last
  poll, last error);
- fetch each one with a conditional request, on a schedule, with backoff;
- parse RSS, Atom, or JSON Feed into one item model (`id`, `title`, `link`,
  `published`, `content`, `source`);
- deduplicate by the format's id, falling back to a stable hash when the feed omits
  one;
- and draw the items as text, opening a link in the browser when the owner asks.

That is the whole product. The candidates differ in how much rope they give a
malformed publisher, and that is the decision this section has to make.

### 2.1 RSS 2.0

RSS 2.0 is the most widely deployed feed format. It is a dialect of XML 1.0: the
document is a `<rss>` element with a mandatory `version` attribute ("2.0"), and a
single `<channel>` under it. [S: rssboard.org/rss-specification]

**What a parser can rely on.** The channel requires `title`, `link`, and
`description`. An item's elements are all optional, but "at least one of title or
description must be present". The item's `guid` is an opaque string with no syntax
rules - the feed is responsible for its uniqueness - and `isPermaLink` defaults to
true, which means a reader may treat the guid as a URL unless the feed says
otherwise. Dates (`pubDate`, `lastBuildDate`) use the RFC 822 date-time format, with
the exception that the year may be two or four characters (four preferred). [S:
rssboard.org/rss-specification]

**What it does not give you.** There is no required update time, no required author,
no standard content type, and no required unique id. Feeds in the wild:

- omit `guid` entirely, so the reader must synthesise an id from `link` (and then
  `title`, and then the description hash);
- put HTML in `description` as entity-encoded text (the spec explicitly allows
  this), so the reader must decode and sanitise it;
- use ISO 8601 dates instead of RFC 822, or omit the timezone, or emit dates in the
  future;
- use relative links, which need a base URL;
- publish the same item twice with different guids after an edit.

Each of those is a real RSS 2.0 feed, not a broken one. The format's flexibility is
why it won, and why every reader carries a pile of fallbacks.

### 2.2 Atom

Atom (RFC 4287, December 2005) is the better-specified format and the one to prefer
when a publisher offers both. [S: RFC 4287]

- A feed must contain exactly one `atom:id`; it also requires `title` and `updated`.
  Entries follow the same shape: exactly one `id`, one `title`, one `updated`.
  [S: RFC 4287 sections 4.1.1-4.1.2]
- Content is typed: `type="text"`, `"html"`, or `"xhtml"`, with `src` for out-of-line
  content. That is a real improvement over RSS's "description might be HTML".
- Links are explicit (`rel="alternate"`, `rel="self"`, `rel="enclosure"`), and
  `xml:base` gives relative-URI resolution a defined answer.
- Dates are RFC 3339.
- Atom is extensible by namespace, so foreign elements are legal and must be ignored,
  not rejected.

The cost is that Atom is stricter about what it emits and therefore a little more
work to produce; the benefit is that a conforming Atom feed needs far fewer
fallbacks than a conforming RSS 2.0 feed.

### 2.3 JSON Feed 1.1

JSON Feed is the newest of the three and the easiest to parse safely, because it is
JSON rather than XML. [S: jsonfeed.org/version/1.1]

- The document has a `version` URL, `title`, and `items`.
- Each item needs an `id` ("unique for that item for that feed over time"), and
  `content_html` and `content_text` are each optional but "one or both must be
  present". `date_published` is RFC 3339. [S: jsonfeed.org/version/1.1]
- The format explicitly says the only place HTML is allowed is `content_html`, which
  makes the sanitisation boundary clearer than RSS's.

JSON Feed is a good third parser and a cheap one: if the OS already has a JSON
parser (it does), adding JSON Feed is a data-model mapping rather than a new parser
family. It has no XML entity surface at all.

### 2.4 RSS 1.0 and the also-rans

RSS 1.0 is RDF/XML, with Dublin Core metadata; it is a different parser and a
different data model from RSS 2.0 despite the shared name. It survives in a minority
of feeds. Recommendation: not in the first parser set; add it only if a target feed
requires it. [SM from the RSS 1.0 specification's RDF structure]

RSS 0.91 and 0.92 are historical; RSS 2.0 parsers usually accept them because the
element set is a subset. Atom 0.3 is pre-standard and should be treated as Atom 1.0
with a different namespace, or dropped. [SM]

### 2.5 Polling, caching, and push

**Conditional GET is mandatory.** RFC 7232 defines `ETag`/`If-None-Match` and
`Last-Modified`/`If-Modified-Since`; a reader that re-downloads every feed on every
poll wastes bandwidth and gets rate-limited. The feed panel should store both
validators per feed and treat `304 Not Modified` as success. [S: RFC 7232]

**Polling is the right first rung.** A desktop OS behind NAT cannot receive a push
callback without an inbound listener, so WebSub (W3C Recommendation, 2026) is a later
option, not a first one: it needs a public callback URL, a hub, and a subscription
lifecycle. [S: w3.org/TR/websub]

**Autodiscovery** is a nicety: an HTML page can advertise a feed with
`<link rel="alternate" type="application/rss+xml" href="...">`. Supporting it means
fetching and parsing the page's head, which the browser path already does; it is not
required if the owner pastes the feed URL.

**Backoff matters.** A feed that returns 500, or a host that returns 429, must not be
retried on the normal schedule. Exponential backoff with a cap, and a visible "last
error" per feed, is the honest behaviour.

### 2.6 ActivityPub: read-only following

ActivityPub is a W3C Recommendation (23 January 2018) built on ActivityStreams 2.0.
It defines a client-to-server API for creating content and a federated
server-to-server API for delivering it. An actor has an `outbox`; reading someone's
outbox is a `GET`, "or at least the ones you're authorized to see". [S:
w3.org/TR/activitypub]

That last clause is the whole problem. Read-only following looks like a feed: fetch
the actor, fetch its outbox pages, parse the `Create`/`Note` objects. But:

- **Authorization is not standardised away.** Many instances run "authorized fetch"
  (secure mode), which requires HTTP Signatures on `GET` requests too, not just on
  delivery. A reader without an actor identity and a signing key is refused. [SM:
  the ActivityPub specification leaves authorization to the server, and the secure
  mode behaviour is an implementation convention]
- **There is no polling contract.** Outboxes are paginated collections without a
  standard "since" parameter or conditional-GET semantics, so a reader polls pages
  and diffs them, which is exactly what RSS avoids.
- **Receiving new posts properly means running an inbox.** That is a public HTTPS
  endpoint, a key pair, signature verification, and the federation failure modes
  (retries, blocked instances). It is a server, not a panel.
- **The payload is JSON-LD.** It needs context handling, and the content is often
  HTML that must be sanitised.

Verdict: not worth it for the first feed panel. It becomes worth revisiting only if
the OS has a public identity and an inbox, which is a different product decision.

### 2.7 Matrix

Matrix's client-server API is authenticated: a client logs in, receives an access
token, and calls `/sync` to receive room events. The API is designed for clients that
either lazy-load state or keep a full local copy. [S: spec.matrix.org client-server
API]

It is not a feed protocol. There is no item model, no unread-count contract beyond
read receipts, and public read-only following effectively requires joining a room
with an account. End-to-end encryption, where enabled, means the client must decrypt
room events, which is a large cryptographic dependency of its own.

Verdict: no for feeds. It might be a later chat integration, and it should not be
confused with news.

### 2.8 The feed traps

- **XML entity attacks.** XML 1.0 permits DTDs and entity declarations, which is
  enough for external-entity (XXE) and entity-expansion attacks. A feed parser must
  disable DTD processing and external entity resolution, not merely "not use" them.
  [S: OWASP XML External Entity Prevention Cheat Sheet; the XML feature that enables
  it is in the XML 1.0 specification]
- **Date formats.** RSS 822 dates with missing zones, two-digit years, or an ISO 8601
  string in a `pubDate` field. Parse leniently, store UTC, and show "unknown" rather
  than a wrong date.
- **Missing or reused guids.** Synthesise a stable id from the link, then title, then
  content hash; keep it stable across polls so an item is not re-shown as new.
- **Relative URLs and `xml:base`.** Resolve against the feed URL, then the site URL.
- **HTML in content.** Sanitise to a small allowlist before display; never fetch
  remote images automatically (a tracking pixel is a read receipt). Section 4 sets
  the policy.
- **Encoding.** The XML declaration, the HTTP `Content-Type`, and a BOM can disagree;
  prefer the transport charset and fall back to the declaration, then UTF-8.
- **Malformed XML.** Real feeds are broken. A strict parser turns one bad byte into
  an empty panel, so the parser needs a recoverable mode and a per-feed error state.
- **Huge feeds.** Some feeds publish everything ever written. Cap the parsed items
  per fetch (for example the newest few hundred) and keep the rest out of memory.
- **Redirects and loops.** Follow a small number of redirects, and cap the response
  size before parsing.

### 2.9 The smallest feed panel, in dependency order

1. **A conditional HTTP GET** with TLS, a redirect cap, and a size cap. This is the
   same fetch primitive the mail client needs.
2. **A safe XML parser** with DTD and external entities disabled, plus a JSON parser
   (already present).
3. **Three format adapters** - RSS 2.0, Atom, JSON Feed - into one item model. RSS 1.0
   is optional.
4. **A store** keyed by feed URL and item id, with `ETag`, `Last-Modified`, last poll,
   and last error per feed.
5. **A scheduler** with backoff, and no polling while the machine is asleep.
6. **A text-first renderer** with an explicit "open in browser" action, and a
   sanitisation policy for the item detail.
7. **Optional later:** autodiscovery, WebSub, podcast enclosures, RSS 1.0,
   ActivityPub-read, Matrix.

### 2.10 Sources for this section

- RSS 2.0 specification: `https://www.rssboard.org/rss-specification`
- RSS 1.0 specification: `https://web.resource.org/rss/1.0/spec`
- RFC 4287 (Atom): `https://www.rfc-editor.org/rfc/rfc4287.txt`
- JSON Feed 1.1: `https://www.jsonfeed.org/version/1.1/`
- RFC 7232 (conditional requests): `https://www.rfc-editor.org/rfc/rfc7232.txt`
- WebSub (W3C Recommendation): `https://www.w3.org/TR/websub/`
- ActivityPub (W3C Recommendation): `https://www.w3.org/TR/activitypub/`
- Matrix client-server API: `https://spec.matrix.org/latest/client-server-api/`
- OWASP XXE prevention: `https://cheatsheetseries.owasp.org/cheatsheets/XML_External_Entity_Prevention_Cheat_Sheet.html`

## 3. Libraries: the Rust prior-art survey

### 3.0 Method and selection rule

The project's unfamiliar-feature rule requires a survey before anything is built:
for every candidate, what it does, how it fits, what we would take, its licence, and
its last commit date with the commit SHA. This section does that for the mail and
feed layers. [S: CLAUDE.md, the unfamiliar-feature rule]

Three selection rules are applied:

- **Licence.** Code may be vendored only under a licence compatible with the
  MPL-2.0 tree: MIT, Apache-2.0, BSD, ISC, 0BSD, MPL-2.0, zlib, CC0/Unlicense.
  GPL, LGPL, and AGPL code is read for principle only. [S: CLAUDE.md]
- **Shape.** Prefer crates that do no I/O. A parser or codec fits the capability
  model: our code owns the socket, the parser only turns bytes into values. A crate
  that opens sockets itself or requires an async runtime is a worse fit, because the
  network permission lives in the broker.
- **Size of dependency tree.** A mail client that pulls in a full HTTP stack, a
  second TLS implementation, and an async runtime is a supply-chain and
  attack-surface cost, not just a build-time one.

`no_std` is not a selection criterion here: mail and feeds are userland apps, and
every candidate below builds for `std`. The target column records that, and notes
where a crate's own manifest is the only evidence (the table's `[SM]` rows), because
`no_std` support was not tested by building anything in this dispatch.

**Data provenance.** Versions, licences, and release dates are from the crates.io API
on 2026-12-05. Last commits and archived status are from the GitHub API on the same
day. The unauthenticated GitHub limit was reached while fetching the last four rows
(`jmap-client`, `mail-builder`, `mail-send`, `jmap-mail-types`); those rows carry the
crates.io release date and are marked with an asterisk instead of a fabricated SHA.
[SM]

### 3.1 The table

| Layer | Crate | Version | Licence | Last commit (SHA) | Target | Maintenance | Take |
|---|---|---|---|---|---|---|---|
| IMAP | `imap-codec` | 2.0.0-alpha.10 | MIT OR Apache-2.0 | 2026-12-05 (`50ccea4b81`) | std | Active; alpha API | Codec: parse/serialise, we own the socket |
| IMAP | `async-imap` | 0.12.0 | MIT OR Apache-2.0 | 2026-11-12 (`9b343baaee`) | std + tokio | Active | Design; tokio-coupled client |
| IMAP | `imap` | 3.0.0-alpha.15 | Apache-2.0 OR MIT | 2026-08-08 (`9af11c9493`) | std | Slow; alpha since 2023 | Nothing |
| SMTP | `lettre` | 0.11.25 | MIT | 2026-12-04 (`386f1ba312`) | std; async optional | Very active | Code: submission + builders |
| SMTP | `async-smtp` | 0.10.2 | MIT OR Apache-2.0 | 2025-05-20 (`b5c3785f38`) | std + tokio | Quiet since 2025-05 | Nothing over `lettre` |
| SMTP | `mail-send` | 0.7.0 | Apache-2.0 OR MIT | release 2026-11-01 * | std | Active | Code, if DKIM signing is wanted |
| MIME | `mail-parser` | 1.0.4 | Apache-2.0 OR MIT | 2026-12-03 (`e296401e8a`) | std | Very active | Code: parse messages |
| MIME | `mailparse` | 0.19.0 | 0BSD | 2026-11-21 (`bcc67e090f`) | std | Active | Code: smaller fallback |
| MIME | `mail-builder` | 2.0.1 | Apache-2.0 OR MIT | release 2026-11-02 * | std | Active | Code: compose multipart |
| HTML | `html2text` | 0.17.4 | MIT | 2026-10-18 (`3164eb0d30`) | std | Active | Code: HTML to text |
| HTML | `htmd` | 0.7.0 | Apache-2.0 | 2026-12-04 (`24b9e34e6a`) | std | Active | Nothing (Markdown, not text) |
| Feeds | `feed-rs` | 3.1.0 | MIT | 2026-11-26 (`a18d8cdfdf`) | std | Very active | Code: RSS + Atom + JSON Feed |
| Feeds | `rss` | 2.1.2 | MIT/Apache-2.0 | 2026-11-10 (`53bc3ca0eb`) | std | Active | Design: typed model |
| Feeds | `atom_syndication` | 0.12.10 | MIT/Apache-2.0 | 2026-11-16 (`ef78ce2953`) | std | Active | Design: typed model |
| Feeds | `quick-xml` | 0.42.0 | MIT | 2026-12-05 (`10d7cdad13`) | std | Very active | Code: XML base if rolling our own |
| JMAP | `jmap-client` | 0.4.5 | Apache-2.0 OR MIT | release 2026-11-29 * | std | Active, small user base | Evaluate first |
| JMAP | `jmap` | 0.0.5 | MIT | archived; last push 2022-08-17 | std | Dead | Nothing |
| AP | `plastron` | 0.4.3 | MPL-2.0 | release 2026-12-05 * | std | Very new | Design only, if the rung is taken |
| AP | `activitystreams` | 0.7.0-alpha.25 | GPL-3.0 | 2023-07-06 | std | Stale | Nothing: licence excludes it |
| Matrix | `matrix-sdk` | 0.20.0 | Apache-2.0 | 2026-12-04 (`190527d7f3`) | std + tokio | Very active | Nothing for feeds |
| OAuth | `oauth2` | 5.0.0 | MIT OR Apache-2.0 | 2026-02-22 (`72ce74401c`) | std + HTTP client | Active, slow | Evaluate; may be heavier than a hand-rolled PKCE flow |
| TLS | `rustls` | 0.23.34 in tree | Apache-2.0 OR ISC OR MIT | 2026-12-04 (`1a35084b8b`) | std | Very active | Already the house TLS stack |

### 3.2 IMAP: a codec beats a client here

`imap-codec` is a parser and serialiser for IMAP4rev1: it turns bytes into command
and response types and back, and does no I/O. The workspace also contains
`imap-types`. It is actively maintained and currently alpha, which is the one risk.
[S: imap-codec README; crates.io metadata]

`async-imap` is a full client built on tokio. It is active and well used, but it owns
the connection, which means the app would hand a socket to a crate rather than to the
broker. [S: crates.io metadata; README shape inferred from the crate's role, [SM]]

`imap` (the crate named `imap`, repository `rust-imap`) is a third option and the
weakest: it has been in alpha for a long time and its commit cadence is the slowest
of the three. [S: crates.io metadata]

**Recommendation:** start with `imap-codec` and write the transport in our own code.
The parser is the expensive part; the socket handling is the part we want to own
anyway, because that is where the network permission applies. If the alpha API proves
too unstable, `async-imap` is the fallback, but only if the userland already has a
runtime it wants to keep.

### 3.3 SMTP submission

`lettre` is the obvious choice: MIT, very active, synchronous by default with optional
async, message builders, and SMTP transport with TLS and authentication. It covers
submission (`MAIL FROM`/`RCPT TO`/`DATA`), which is all we need. [S: lettre README,
crates.io metadata]

`mail-send` is the alternative if DKIM signing is ever needed (it advertises SMTP and
DKIM). `async-smtp` has been quiet since 2025-05 and adds nothing over `lettre`.
[SM]

**Recommendation:** `lettre` for submission; `mail-builder` only if the builder in
`lettre` is insufficient for a specific MIME shape (it usually is not).

### 3.4 MIME parsing

`mail-parser` is RFC-oriented and very actively maintained; it parses messages,
headers, multipart bodies, and encodings, and it is the crate the same ecosystem uses
for its server. `mailparse` is 0BSD, smaller, and also active; it is a good fallback
when a smaller dependency tree matters more than full RFC coverage. [S: crates.io
metadata; the roles are from the crates' own descriptions]

**Recommendation:** `mail-parser` as the parser. Neither crate renders anything: the
output still goes through the charset and HTML policy in section 4.

### 3.5 HTML to text

`html2text` renders HTML to readable text with wrapping, and is MIT. `htmd` converts
HTML to Markdown, which is the wrong output for a plain mail view unless the view
itself renders Markdown. [S: crates.io metadata and the crates' descriptions]

**Recommendation:** `html2text` for the body. The important caveat is that
HTML-to-text is a *display* transform, not a *sanitiser*: it does not neutralise
tracking pixels, remote images, or hostile markup, and it must not be used as an
excuse to hand the original HTML to a web view. Section 4 owns that policy.

### 3.6 Feeds

`feed-rs` parses RSS, Atom, and JSON Feed into one model. That is exactly the
three-parser job from section 2 in one crate, it is MIT, and it is very active.
[S: feed-rs README; crates.io metadata]

The typed alternatives (`rss`, `atom_syndication`) are both active and permissively
licensed, but they split the job across two crates and still leave JSON Feed to us.
`quick-xml` is the XML base if we ever roll our own parser; its DTD/entity settings
are the security-relevant knobs from 2.8.

**Recommendation:** `feed-rs` first. Keep `quick-xml` in mind only if `feed-rs`'
error recovery proves too strict for real feeds.

### 3.7 JMAP, ActivityPub, and Matrix

- **JMAP:** the old `jmap` crate is archived and dead. `jmap-client` (Apache-2.0 OR
  MIT, release 2026-11-29) is a maintained client and the first thing to evaluate.
  If it does not fit, JMAP is small enough to hand-roll: JSON, a session resource, and
  a handful of methods. [S: crates.io metadata; the protocol's shape from RFC 8620]
- **ActivityPub:** `activitystreams` is GPL-3.0 and therefore excluded from code use.
  `plastron` is MPL-2.0 and very new (release 2026-12-05), so it is design reading at
  best. This matches section 2's conclusion that ActivityPub is not a first-rung
  feature. [S: crates.io metadata]
- **Matrix:** `matrix-sdk` is Apache-2.0 and very active, but it is a large,
  tokio-coupled stack for a protocol we are not using for feeds. [S: crates.io
  metadata]

### 3.8 OAuth 2.0 and TLS

`oauth2` is MIT/Apache-2.0 and the standard Rust OAuth client, but its documented
path assumes an HTTP client and its last commit is 2026-02. Our stack's HTTP client is
the broker, not `reqwest`, so the crate would need to be used with a custom transport
or replaced by a small PKCE flow of our own: the authorization URL, the token
exchange, refresh, and revocation are four requests and a JSON body. [SM; the
requests are from RFC 6749/7636]

TLS is not a new dependency: `libneo` and `fetch-broker` already use `rustls` 0.23.34
with the `rustls-rustcrypto` provider, and `rustls` is Apache-2.0 OR ISC OR MIT.
[S: `userland/libneo/Cargo.toml:25-26`, `userland/fetch-broker/Cargo.toml:39-40`]

### 3.9 What the survey decides

1. **Prefer the sans-IO crates.** `imap-codec`, `mail-parser`, `feed-rs`, and
   `html2text` are parsers/converters. They fit the capability model because they
   never open a socket, and they keep the network permission in one place.
2. **Avoid tokio-coupled clients unless the userland adopts a runtime.** `async-imap`,
   `matrix-sdk`, and the async paths of `lettre` all assume one. The browser tree
   vendors tokio, but the mail app should not inherit it by accident.
3. **Two gaps remain.** There is one maintained JMAP client (worth a spike, not yet a
   commitment), and no licence-compatible ActivityPub reader with a track record -
   which is fine, because section 2 already defers that rung.
4. **Every recommended crate is licence-compatible.** MIT, Apache-2.0, 0BSD, ISC, and
   MPL-2.0 are all on the allow-list; the only GPL-3.0 candidate is excluded by the
   rule, not by preference.
5. **The parsers are the long pole.** The survey does not remove the need to test
   against real-world mail and feeds; it only says which code to test first.

### 3.10 Sources for this section

- crates.io API (versions, licences, release dates): `https://crates.io/api/v1/crates/<name>`
- `imap-codec`: `https://github.com/duesee/imap-codec`
- `async-imap`: `https://github.com/async-email/async-imap`
- `imap`: `https://github.com/jonhoo/rust-imap`
- `lettre`: `https://github.com/lettre/lettre`
- `async-smtp`: `https://github.com/async-email/async-smtp`
- `mail-send`: `https://crates.io/crates/mail-send`
- `mail-parser`: `https://github.com/stalwartlabs/mail-parser`
- `mailparse`: `https://github.com/staktrace/mailparse`
- `mail-builder`: `https://crates.io/crates/mail-builder`
- `html2text`: `https://github.com/jugglerchris/rust-html2text`
- `htmd`: `https://github.com/letmutex/htmd`
- `feed-rs`: `https://github.com/feed-rs/feed-rs`
- `rss`: `https://github.com/rust-syndication/rss`
- `atom_syndication`: `https://github.com/rust-syndication/atom`
- `quick-xml`: `https://github.com/tafia/quick-xml`
- `jmap-client`: `https://crates.io/crates/jmap-client`
- `jmap`: `https://github.com/robn/jmap-rs` (archived)
- `plastron`: `https://crates.io/crates/plastron`
- `activitystreams`: `https://crates.io/crates/activitystreams`
- `matrix-sdk`: `https://github.com/matrix-org/matrix-rust-sdk`
- `oauth2`: `https://github.com/ramosbugs/oauth2-rs`
- `rustls`: `https://github.com/rustls/rustls`
- house TLS wiring: `userland/libneo/Cargo.toml`, `userland/fetch-broker/Cargo.toml`

## 4. Security and permission: hostile mail, held credentials, one wire

### 4.0 The threat model

**Assets.** The account secret (password, app password, or OAuth refresh token); the
message and feed content; the owner's identity and attention; the network capability;
the vault; and the action log.

**Adversaries.**

- A hostile sender: crafted MIME, HTML, headers, filenames, charsets, and huge or
  deeply nested messages.
- A hostile feed publisher: malformed XML/JSON, entity attacks, tracking pixels,
  hostile links, and enormous documents.
- A network attacker: TLS stripping, downgrade, and certificate substitution. The
  house TLS stack (rustls with certificate validation) is the answer, and it is
  already in the tree.
- A compromised or hostile provider: it can inject any message into the mailbox. Mail
  authenticity is not a client property; the client can show what the server said,
  not prove the sender. This is out of scope except as a UI honesty rule.
- A compromised mail app: the capability model must mean it can only do what its
  manifest granted.
- Arthur being fooled by content: a message is the same class of input as a web page,
  and the plan/quarantine split in the Arthur safety rules applies.

Out of scope: a compromised kernel, physical memory access, malicious firmware or DMA
outside I-14, and provider account takeover.

**The claim to design against:** a hostile message can consume a bounded amount of
CPU, memory, and disk, and it can display misleading text; it cannot execute code,
reach the network, read another account, or cause an irreversible act (send, delete)
without the owner's confirmation.

### 4.1 No scripts: the rendering boundary

The mail view is our own view code, and the message body is never handed to the web
engine. The pipeline is: bytes -> MIME parser -> text parts or HTML-to-text ->
our own text layout. There is no DOM, no JavaScript, no CSS, no remote document, and
no navigation inside a message. [S: the app model's rule that an app draws its own
surface, `docs/THINK-2026-10-29-ot88-app-model.md:97-107`]

That rule is the single most important security decision in the feature. The browser
engine is a large attack surface and a page is a thing that can navigate, submit, and
load; a mail body must be none of those. A "rich mail" rung that renders HTML would
have to render a sanitised subset in our own layout, never in the browser.

HTML-to-text is therefore a **display** transform, not a sanitiser. It removes markup
but it does not neutralise tracking pixels, remote images, or hostile text, and it
must not be used as an excuse to pass the original HTML to any web-capable component.
[SM; the distinction follows from what a text converter can and cannot see]

Feeds use the same boundary: `content_html` and RSS `description` are converted to
text or a small sanitised subset, never rendered as a page. There is no XSLT, no
script, and no remote stylesheet.

### 4.2 Images, links, and attachments

**Remote images are not loaded by default.** A remote image is a read receipt, an IP
address leak, and a tracking pixel in one. The default view shows a placeholder and
the number of blocked images; loading them is an explicit per-message action, and
because images usually come from a different host than the mail server, that action
is also a network-permission decision (4.5). The first rung does not load them at
all. [SM, from the behaviour of every privacy-respecting mail client and the
capability model]

**Inline images** (`cid:` parts carried inside the message) may be decoded and shown
if they are within size and dimension limits, with a decoder that fails closed on a
decompression bomb. The MIME part's declared type is a hint; the decoder sniffs the
content.

**Links are data, not actions.** The view shows the target host next to the link text,
displays internationalised hostnames in their punycode form where the two differ, and
refuses `javascript:`, `data:`, and `file:` schemes. Opening a link hands the URL to
the browser, which has its own network grant; the mail app never follows it itself.
A link whose visible text names one host and whose href names another is marked.

**Attachments are never opened automatically.** Saving one requires a directory grant
chosen by the owner, and the filename is sanitised (path separators, control
characters, reserved names, trailing dots and spaces, length caps). The displayed type
comes from the content, not the filename. There is no preview and no execution in the
first rung; a future preview is a new parser with its own isolation, not a shell-out.

**Control and bidirectional characters are stripped or marked** in displayed headers,
because a subject or display name can otherwise reorder text to spoof a domain or an
extension. [SM; this is the display-layer version of the Trojan Source class]

### 4.3 Parser isolation and resource limits

The app model already gives every app its own process, so a parser panic kills the
mail view and not the session (`docs/THINK-2026-10-29-ot88-app-model.md:105-106`).
That is the baseline, and it is enough for a first rung.

The stronger rung is a separate parse worker, modelled on the vault:

- spawned with pipes only, no network cap, no directory cap, no handles except the
  request channel;
- a memory cap and a wall-clock cap, killed on timeout;
- a small output schema (headers, part list, text, links, attachment metadata) so the
  worker cannot smuggle authority or a handle back to the app;
- a crash or a timeout is a parse failure, not an app failure.

If the worker is compromised, it has no authority to abuse. That is the same argument
as the vault's no-network invariant (`docs/ADR-075-cap-bounded-password-vault.md:48-50`),
and it is the shape to copy.

**Limits, all enforced before allocation:** maximum message size, maximum number of
MIME parts, maximum nesting depth, maximum header count and header-line length,
maximum decoded body size, maximum attachment count and size, and a parse timeout.
The Rust parsers are memory-safe, so the residual risk is CPU and memory exhaustion
and parser logic bugs, not remote code execution; the limits are what turn "safe" into
"survivable".

For feeds, the XML parser must disable DTD processing and external entity resolution
(section 2.8), and the response size and item count are capped before parsing.

### 4.4 Credentials: where the secret lives and who sees it

**At rest, the vault.** ADR-075 defines a userland vault that holds the master key and
the encrypted store, is spawned with an operation channel and storage caps and **no
network capability**, and authorises operations by channel possession plus attenuated
rights. The verbs are `UNLOCK`, `LOCK`, `STORE`, and `RETRIEVE`; secrets cross only
through one-shot least-rights grants, and a `secret_id` is a non-secret selector that
cannot authorise anything. [S: `docs/ADR-075-cap-bounded-password-vault.md:14-20`,
`:111-142`]

The mail account's secret is therefore a vault record, and the mail app never opens
the store. That much is settled. What is not settled is what happens at connection
time, and there are three shapes with materially different exposure:

| Shape | What the app holds while connected | What the vault protects | Cost |
|---|---|---|---|
| App password + SASL PLAIN | The password-equivalent (the base64 SASL blob is the secret) | The secret at rest and from other apps | Low |
| OAuth 2.0 | A short-lived access token; never the refresh token | The refresh token, and the client registration | Medium: token service + consent flow |
| Session proxy | Nothing; an auth service owns the connection | Everything, including from the mail app | High: an IMAP proxy |

The honest reading of the first row: for `PLAIN` or `LOGIN`, the client must compute
`base64(authzid NUL authcid NUL password)`. Even if the vault computes the blob, the
blob **is** the password for that server, and the app holds it in memory for the
duration of the authentication. The vault protects the secret at rest and from other
applications; it does not protect it from the mail app. Any claim stronger than that
is false.

The second row is the better boundary and the one to aim for. The long-lived secret is
the OAuth refresh token; the access token is short-lived and revocable. The mail app
can hold the access token and never see the refresh token.

**The no-network invariant forces a split.** The vault cannot perform the OAuth token
exchange, because that is an HTTPS POST and the vault has no network capability. So
the design has two viable forms:

1. **Token service (keeps the invariant).** A small `mail-auth` service holds a
   `NetDialCap` for the provider's token endpoint only, receives the refresh token
   from the vault through a one-shot `RETRIEVE`, keeps it in zeroized memory while
   unlocked, and mints access tokens to the mail app over a capability channel. The
   refresh token lives in one trusted process, never in the app.
2. **Vault exception (changes the invariant).** Give the vault a network cap to the
   token endpoint. This is a relaxation of ADR-075's no-network invariant and is the
   owner's decision, not a research finding.

Recommendation: form 1. It costs one small process and keeps the invariant that makes
the vault trustworthy.

**Token handling rules** for either form: zeroize on drop; never log the token, the
code, or the refresh token; collapse authentication failures to one public
`AUTH_FAILED` class; refresh once on expiry and retry once; record issuance (not the
token) in the action log; and revoke on account removal. [S: the vault's status
discipline, `docs/ADR-075-cap-bounded-password-vault.md:142`]

### 4.5 Network permission: one server, not the internet

The OS's network confinement is `NetDialCap`: a capability with an immutable
`(host, port)` scope, where derivation can only attenuate, and `SYS_NET_DIAL` is the
gated call. Under the `net-dial-cap` feature the ambient egress syscalls are removed
(`ENOSYS`), so a program without a matching cap cannot open a connection at all. The
feature is default-off today (a kill-switch), and `net-dial-public-only` is the
stricter variant. [S: `userland/libneo/src/lib.rs:734`, `:2038`;
`kernel/src/sched/net_dial_cap_logic.rs:14-21`; `kernel/Cargo.toml:287-291`]

What the mail app should be granted:

- **One cap per server:** the IMAP host on 993, and the submission host on 465 or 587.
  No wildcard host, no "any port".
- **OAuth adds the token endpoint host** for the token service, and nothing else. The
  consent page is the browser's own grant, not the mail app's.
- **Each feed gets its own cap**, granted when the owner adds the feed URL, revocable
  individually. A redirect to a different host is refused unless that host is also in
  scope; a grant must never widen because a server said so.
- **Remote images would need a cap per image host**, which is one more reason the
  first rung does not load them.
- **No listening.** The mail and feed apps have no reason to accept inbound
  connections; `SYS_NET_LISTEN` is not in their manifest.

The consequence is a UX question, not a security one: subscribing to twenty feeds
means twenty grants. The honest options are a per-feed grant list the owner can see
and revoke, or a feed-fetch service that holds the caps and serves the panel. The
first is more transparent; the second is more convenient. Section 6 prices both.

### 4.6 Arthur: read, draft, send, delete

The Arthur safety rules already state the shape
(`docs/THINK-2026-12-04-arthur-acts.md:595-643`): every tool is a capability the owner
grants and can revoke; consequential acts confirm on a channel the model cannot forge;
every action is recorded in the NAL1 log; and nothing Arthur reads can grant it
authority. Applied to mail:

- **Reading** is allowed for accounts the owner has admitted, through a read cap. The
  task's plan is fixed from the owner's request, and message content cannot add a
  tool, a host, or a recipient to that plan.
- **Drafting** is allowed: a draft is a local record and changes nothing outside the
  machine. Drafting is not sending.
- **Sending always confirms.** The confirm is WM-drawn and shows the account, the
  recipients, the subject, and the attachment names - the structured act, not Arthur's
  summary of it. No standing grant covers sending. Even when the owner said "send it",
  the matcher decides, and the confirm still shows the act.
- **Deleting always confirms**, with the count for a bulk delete. Moving to a folder
  that is not Trash may be confirm-free if it is reversible; emptying Trash is a
  delete.
- **Marking read, labelling, and archiving** are reversible and may proceed without a
  confirm, within the granted cap.
- **Credentials are never Arthur's.** It can ask the mail service to send; it cannot
  read the vault record, and it cannot unlock the vault.
- **Subscribing or unsubscribing a feed** changes the owner's configuration, so it
  confirms.
- **Every send, delete, and credential use is logged** with the intent that caused it;
  bodies are not logged.

### 4.7 The permission matrix

| Action | Capability | Owner's yes | Logged |
|---|---|---|---|
| Read a mailbox | Per-account read cap | No (granted once) | Access only |
| Fetch a body | Same cap | No | No |
| Mark read / label | Per-account write-flag cap | No | No |
| Draft | Local write cap | No | Yes |
| Send | Send cap + WM confirm | Always | Yes |
| Delete / empty Trash | Delete cap + WM confirm | Always | Yes |
| Archive / move | Move cap | No if reversible | Yes |
| Add a feed | Per-host `NetDialCap` | Yes (the add action) | Yes |
| Remove a feed | Revoke the cap | Yes | Yes |
| Load remote images | One-shot per-message cap | Yes (per message) | Yes |
| Open a link | Browser's own cap | No | Yes, in the browser log |
| Arthur reads mail | Read cap, plan-fixed | No (standing grant) | Yes |
| Arthur sends | Send cap + WM confirm | Always | Yes |
| Arthur deletes | Delete cap + WM confirm | Always | Yes |

### 4.8 What a hostile message can and cannot do

**Cannot:** execute code; load remote content; follow a link by itself; open an
attachment; read another account; reach another host; change a grant; impersonate the
confirm dialog; grant Arthur a new tool or host; or persist anything outside the mail
app's own directory.

**Can:** consume bounded CPU, memory, and disk; display misleading text, a spoofed
display name, or a misleading link label; and attempt a phishing or injection
narrative. Those are handled by display honesty (host shown, bidi stripped), the
confirm channel, and the plan/quarantine split - not by claiming the content is safe.

If the parser has a bug, the failure is a crash or a timeout of the mail view, not an
escalation, as long as the parse worker has no caps and the app's own caps are the
minimum in 4.5.

### 4.9 Sources for this section

- App model (per-app process, no ambient authority):
  `docs/THINK-2026-10-29-ot88-app-model.md:97-107`, `:338-350`
- Arthur safety rules: `docs/THINK-2026-12-04-arthur-acts.md:595-643`
- Vault (no network, capability protocol, statuses):
  `docs/ADR-075-cap-bounded-password-vault.md:14-20`, `:48-50`, `:111-142`
- Side panel and the communications item:
  `docs/THINK-2026-12-04-interface-gap-and-ladder.md:359-360`
- NetDialCap: `userland/libneo/src/lib.rs:734`, `:2038`;
  `kernel/src/sched/net_dial_cap_logic.rs:14-21`; `kernel/Cargo.toml:287-291`
- OWASP XXE prevention:
  `https://cheatsheetseries.owasp.org/cheatsheets/XML_External_Entity_Prevention_Cheat_Sheet.html`
- RFC 8252 / RFC 7636 (OAuth native apps): `https://www.rfc-editor.org/rfc/rfc8252.txt`,
  `https://www.rfc-editor.org/rfc/rfc7636.txt`

## 5. Dependencies on our stack: what exists and what is missing

### 5.0 The dependency map

| Dependency | What exists | Where | What is missing | Blocks |
|---|---|---|---|---|
| TLS client | rustls 0.23.34 + rustls-rustcrypto; TLS 1.3 in `libneo`, TLS 1.3/1.2 in the broker; SNI from the host name | `userland/libneo/src/tls.rs`, `userland/fetch-broker/src/tls.rs` | A public root store (only the phase-4 test root is compiled in) | Mail and feeds, on real servers |
| DNS | Kernel resolver, dial by name inside the gated path | `kernel/src/net/dns.rs` | SRV/autoconfig discovery (a nicety) | Nothing essential |
| Network capability | `NetDialCap` with immutable host:port, monotone derivation, revocation; default-off kill-switch; public-only variant | `userland/libneo/src/lib.rs`, `kernel/src/sched/net_dial_cap_logic.rs` | Nothing for mail; per-feed grant UX is unsolved | Nothing essential |
| Network broker | HTTPS GET/HEAD, per-request derived cap, redirect re-check, 16 MiB body cap, one request at a time | `userland/fetch-broker` | Non-HTTP protocols (IMAP/SMTP), POST for OAuth, and ports 993/465/587 (they are in its bad-port list) | Mail; OAuth |
| Vault | Phase A `no_std` core: Argon2id, ChaCha20-Poly1305, record v1, protocol, session | `userland/vault-core` | Phase B process (IPC, storage, `sys_getrandom`, no-network proof); refresh-token/token-service role | Credential storage |
| App model | Design B: one binary per app, module ids, manifest in `neo-init`, WM client table | `neo-init`, `docs/THINK-2026-10-29-ot88-app-model.md` | Mail and feed module ids, manifest entries, Home intents, client slots | Shipping |
| Side panel | WM-owned Lens regions; the docked WM panel is a planned rung | WM, `docs/THINK-2026-12-04-interface-gap-and-ladder.md` | A communications panel; the app is a window first | Nothing essential |
| Storage | NeoFS with directory caps, `.system/` writable, write-back | kernel NeoFS | A mail cache and index format | Offline reading |
| Scheduling | Threads (`SYS_THREAD_CREATE`), futex wait with an absolute deadline, a 10 ms clock | `userland/libneo/src/lib.rs` | A sleep primitive (build it from a futex deadline); an event loop pattern for apps | Polling, IDLE re-issue |
| Text and surfaces | `neo-text`, WM surfaces, list and scroll in Files and the terminal | userland | A list view with selection is app work, not a dependency | Nothing |

### 5.1 TLS: present, with one hard gap

The house TLS stack is rustls 0.23.34 with the RustCrypto provider, used in two
places. `libneo` provides client and server helpers and drives an unbuffered
connection over the kernel's TCP socket; it is TLS 1.3. The fetch broker has its own
313-line client that accepts TLS 1.3 and 1.2, sets ALPN to `http/1.1`, and uses no
client certificate. [S: `userland/libneo/src/tls.rs:1-32`,
`userland/fetch-broker/src/tls.rs:106-121`]

For mail, the broker's configuration is the closer fit because many IMAP and SMTP
servers still negotiate TLS 1.2, and IMAP/SMTP have no ALPN requirement. The
primitives are there; the policy is not.

**The hard gap is the trust store.** The only compiled-in anchor is the phase-4 test
root (`PHASE4_TEST_ROOTS`), and the broker's own comment says "this first build serves
the hermetic fixture only; the Mozilla store replaces this list."
`userland/libneo/src/tls.rs:27`, `userland/fetch-broker/src/main.rs:53-55`. [S]

A mail or feed client that cannot verify a public server certificate cannot connect
to anything real. The public root store is therefore a shared prerequisite for both
B-1 and B-2, and it is not a mail-specific build. It should be its own small rung:
vendor the Mozilla root store (or `webpki-roots`), load it into a `RootCertStore`,
and add a test that a well-known public host verifies. The PQ decision's TLS work
(OT-129 rung 1) is the natural place to put it.

Two smaller notes. Client certificates are not supported, which is fine for consumer
accounts and a gap for some enterprise IMAP; and the hybrid post-quantum key exchange
is not in place yet, so mail rides classical TLS until OT-129 rung 1 lands, and should
say so in its labels.

### 5.2 DNS and the network capability

The kernel has a resolver (`kernel/src/net/dns.rs`) and a `SYS_NET_RESOLVE` call, and
under the `net-dial-cap` feature the ambient resolve and connect paths are removed:
the dial itself resolves the name inside the gated call, with the `(host, port)` scope
checked first. `NetDialCap` derivation is monotone and revocable, and the public-only
variant refuses private, loopback, and link-local addresses after resolution as well
as before it. [S: `userland/libneo/src/lib.rs:734`, `:2038`;
`kernel/src/sched/net_dial_cap_logic.rs:14-21`; `kernel/Cargo.toml:287-291`]

Nothing is missing here for mail. The one design question is discovery: users expect
to type an address and have the client find the servers. Autoconfig (a well-known
HTTPS document), Autodiscover, and DNS SRV are three different mechanisms; all are
optional, and the first rung can ask for the server names directly.

### 5.3 The network broker: reusable in shape, not in protocol

The fetch broker is the OS's existing answer to "who holds the network capability."
It is one process that holds the root dial cap; a content process sends `FETCH`
messages; the broker checks the URL, derives a cap for exactly that host and port,
dials, runs TLS in user space, sends `GET`, follows up to 20 redirects with every hop
re-checked, streams `HEAD`/`BODY`/`END` back, and revokes the cap when the connection
ends. It refuses non-HTTPS URLs, userinfo, bad ports, non-public addresses, ambiguous
numeric hosts, and HTTP response-splitting cases. [S:
`userland/fetch-broker/src/main.rs:1-16`, `:158-244`;
`userland/fetch-proto/src/policy.rs:1-56`]

It cannot be reused as-is for mail, for four reasons:

1. **Methods.** `fetch_proto::wire::Method` is `Get` or `Head` only. OAuth token
   exchange is a `POST`. [S: `userland/fetch-proto/src/wire.rs:51-56`]
2. **Port policy.** The Fetch standard's bad-port list is built in, and it includes
   993, 995, 465, 587, and 25 - the mail ports. The broker would refuse an IMAP
   connection by design. [S: `userland/fetch-proto/src/policy.rs:24-33`]
3. **Protocol shape.** HTTP is request, response, done. IMAP is a tagged
   conversation with server-initiated untagged responses and `IDLE`, and SMTP is a
   multi-step command sequence. The broker's one-shot `exchange` does not model
   either. [S: the broker's request loop, `userland/fetch-broker/src/main.rs:158-178`]
4. **Concurrency.** The broker serves one request at a time and caps bodies at
   16 MiB. A mailbox sync and an `IDLE` connection are long-lived and concurrent.
   [S: `userland/fetch-broker/src/main.rs:16`, `:47-48`]

Three shapes are possible:

- **A. Generalise the broker** into a network service with a protocol field
  (`Http`, `Imap`, `Smtp`), per-protocol policy, and per-service caps. One place
  holds network authority, which is the current architecture's strength. The cost is
  that the broker grows into three protocol drivers and a multiplexer.
- **B. A separate `mail-net` service**, with its own caps collected at spawn and the
  same per-request derive/revoke discipline. Reuses `libneo::tls` and `NetDialCap`,
  not the broker's HTTP code. The cost is a second network-holding process.
- **C. The mail app holds its own `NetDialCap`** for the two servers and speaks
  IMAP/SMTP itself. The simplest, and defensible because the app is first-party and
  the untrusted parser is a separate worker with no caps. The cost is that the app
  is now a network-authority holder, which is a larger trusted computing base than
  the broker model.

**Recommendation:** C for the first rung, B once the parser worker exists and the
token service is needed, A only if the project decides it wants a single network
service. The deciding question is not security theatre; it is how many processes are
allowed to hold a dial cap, and the answer should be written down before the first
line of mail code.

For OAuth, none of the three is enough today: the token exchange is a `POST`, and the
broker has no `POST`. A token service (4.4) must either extend the broker or hold its
own cap and use `libneo::tls` directly.

### 5.4 The vault: the core exists, the process does not

`userland/vault-core` is the Phase A core: `no_std`, no I/O, no ambient authority,
with the record format v1, the Argon2id KDF, ChaCha20-Poly1305 sealing, the 24-byte
protocol envelope, and the session state machine - 1,400 lines in five files.
[S: `userland/vault-core/src/lib.rs:1-21`, `src/record.rs`, `src/session.rs`]

What does not exist is Phase B: the process that binds the core to `sys_getrandom`,
IPC, storage, and the I-14/QEMU proofs. The ADR names that as the next step
(`docs/ADR-075-cap-bounded-password-vault.md:172`). Until it exists, the mail app
cannot store an account secret anywhere the design intends.

Two consequences for the ladder:

- **The credential rung depends on the vault process, not just the core.** It is a
  dependency of the mail feature, not something mail can work around.
- **The no-network invariant forces the token-service split** described in 4.4. If the
  vault is built first without that in mind, the OAuth path will need a second
  design pass.

Account metadata (server names, ports, the user name) is not secret in the vault's
sense, but it is personal. The recommendation is to keep it in the mail app's own
capability-scoped directory, and put only the secret in the vault. That keeps the
vault's record count small and its audit simple.

### 5.5 The app model and the side panel

The app model is settled as Design B: one binary per app, a static manifest in
`neo-init` mapping a module id to the binary, the caps handed at spawn, the surface
role and size, and whether the app takes focus. The existing ids are
`MODULE_TERMINAL = 4`, `MODULE_FILES = 9` (the THINK first said 5, which went to the browser), and `MODULE_SETTINGS = 6`, and the WM's
client table is sized for six clients. [S:
`docs/THINK-2026-10-29-ot88-app-model.md:126-142`, `:214-216`]

Mail and feeds would be two more modules (ids 7 and 8, or one app with two roles, which
Design C rejects for good reasons). That means: two workspace members, two boot-module
lines, two manifest entries with their caps (`NetDialCap` per server, a directory cap
for the cache, a channel to the parser worker, a channel to the vault), two Home
intents, and two more WM client slots. None of that is research; it is the ordinary
cost of a new app in this model, and it is the reason the feature should be one app
first (mail) rather than two at once.

The side panel is **not** available to apps. The Lens docks beside the frame, and the
docked panel for WM-owned views is a planned interface rung (I1a); the communications
item in the mock-up is explicitly "not on the ladder yet", and when it exists it is an
app or a Workfield member, with Home at most showing a plain "3 new" row.
[S: `docs/THINK-2026-12-04-interface-gap-and-ladder.md:359-360`]

So the first rung is a normal app window. The panel is a later interface decision, not
a mail dependency, and the Home row can arrive before the panel does.

### 5.6 Storage, scheduling, and the event loop

**Storage.** There is no database in the tree, and the feature does not need one. A
mail cache is an append-only record per message plus a small index keyed by account,
`UIDVALIDITY`, and `UID`; NeoFS files under a directory cap are enough. The design
question is the index: a linear scan of a few thousand records is fine, and a sorted
in-memory index rebuilt at startup is simpler than adding a storage engine. The cache
must be disposable (the server is the source of truth), which also makes corruption
recoverable.

**Scheduling.** There is no `sleep` syscall. There are threads, and `sys_futex_wait`
takes an absolute deadline, so a timer is a futex wait on a word nobody wakes, or a
clock-polling thread with a backoff. The clock has 10 ms resolution.
[S: `userland/libneo/src/lib.rs:194-202`, `:2505-2510`, and the futex helper]

For mail, `IDLE` blocks on the TCP receive, so the app can be event-driven without a
timer; the timer is needed for feed polling, for `IDLE` re-issue every ~25 minutes, and
for token refresh. A single-threaded event loop is the lower-risk shape, given the
project's concurrency rules; if a network thread is used, the concurrency pitfall bank
must be consulted first. [S: CLAUDE.md, the concurrency pitfall-bank rule]

**The app's own structure.** The fetch broker is the model: one loop, a channel, and a
state machine per connection. The mail app can be the same shape, with a second
channel to the parser worker and a third to the vault.

### 5.7 What is missing, ranked

1. **A public TLS root store.** Blocks every real connection for both features, and
   is shared with the browser. It is the first thing to build.
2. **An IMAP/SMTP transport path.** Blocks mail. Either extend the broker or add
   `mail-net`; do not reuse the HTTP policy layer.
3. **A `POST` path or a token service for OAuth.** Blocks Gmail and Microsoft 365,
   which are the accounts most users will try first.
4. **Vault Phase B.** Blocks credential storage; the core is ready.
5. **A mail cache and index format.** Blocks offline reading and a fast list view;
   small to design, easy to get wrong.
6. **App manifest, module ids, Home intents, and client slots.** Blocks shipping,
   mechanical once the shape is chosen.
7. **A parser worker.** Hardening, not required for the first rung; it becomes
   required before the feature is called safe against hostile mail.
8. **A feed poller and backoff.** Small, but needs the timer pattern.
9. **The side panel and the Home "3 new" row.** Interface work, not a dependency.
10. **Autoconfig/SRV discovery.** A nicety; ask for server names in the first rung.

### 5.8 Sources for this section

- TLS helpers: `userland/libneo/src/tls.rs:1-32`, `userland/fetch-broker/src/tls.rs:106-121`
- Trust store state: `userland/libneo/src/tls.rs:27`, `userland/fetch-broker/src/main.rs:53-55`
- Fetch protocol and policy: `userland/fetch-proto/src/wire.rs:51-56`,
  `userland/fetch-proto/src/policy.rs:24-56`
- Broker loop and limits: `userland/fetch-broker/src/main.rs:1-16`, `:47-48`, `:158-244`
- Vault core: `userland/vault-core/src/lib.rs:1-21`; ADR-075
- App model: `docs/THINK-2026-10-29-ot88-app-model.md:126-142`, `:214-216`
- Interface ladder: `docs/THINK-2026-12-04-interface-gap-and-ladder.md:359-360`
- NetDialCap: `userland/libneo/src/lib.rs:734`, `:2038`;
  `kernel/src/sched/net_dial_cap_logic.rs:14-21`; `kernel/Cargo.toml:287-291`
- Threads, futex, clock: `userland/libneo/src/lib.rs:194-202`, `:2505-2510`
- DNS: `kernel/src/net/dns.rs`

## 6. The ladder: a feed panel, then read-only mail, then sending

### 6.0 Units and ordering rule

The units are the project's: **dependency depth** (the longest prerequisite chain),
**cycles** (build, gate, diagnose loops, not a schedule), **gates** (host, QEMU,
close-gate, four-shard where kernel-touching, and bare-metal where the claim needs
it), **uncertainty** (low, medium, high, with the named unknown), and
**parallelism** (what can run at once). No human-labour time is used. [S: CLAUDE.md,
the no-human-time rule]

The ladder is ordered by **risk retired per cycle**, not by user-visible value. Feeds
come first because they need no credentials, no vault, and no interactive session:
they exercise the shared network floor and the parser boundary with the least
authority at stake. Read-only mail comes next because it adds authentication, the
vault, and a stateful protocol. Sending comes last because it is the first
irreversible act and the first thing the owner must confirm.

### 6.1 Rung 0 - the shared network floor

**What it delivers.** A public trust store loaded into rustls; a TLS client that
speaks 1.3 and 1.2 with SNI and hostname verification; a timer built from a futex
deadline or a clock-polling thread; and a hermetic HTTPS fixture for the gate. This
rung is shared by feeds, mail, and the browser, and it is the only one that must
happen before anything else. [S: the test-root-only state in 5.1]

**Why it is first.** Without a public root store, neither feature can connect to a
real server, and no amount of mail code changes that. It is also small and testable
without credentials.

- Dependency depth: 0.
- Cycles: 1 to 2 (the root store and the fixture; the TIMER is the only design
  choice).
- Gates: host tests (a known public certificate verifies; a wrong host name does
  not); the QEMU hermetic fixture; the close-gate.
- Uncertainty: low to medium. The unknown is the root-store package and its licence
  and size, not the mechanism.
- Parallelism: blocks rungs 1, 2, and 4; can run beside the vault's Phase B work.
- Hardware: none.

### 6.2 Rung 1 - the read-only feed panel

**What it delivers.** A feed list the owner can add to; conditional GET with `ETag`
and `Last-Modified`; RSS 2.0, Atom, and JSON Feed parsing into one item model;
deduplication by id with a stable fallback; a text-first list and detail view; links
that open in the browser; and per-host `NetDialCap`s granted when a feed is added.
[S: sections 2.9 and 4.5]

**Why it is second.** It is the smallest end-to-end exercise of the network floor, the
parser boundary, and the app model with no credentials and no irreversible act. If the
panel cannot be made pleasant and safe, mail will not be either.

- Dependency depth: 1.
- Cycles: 2 to 4. Real feeds are malformed in creative ways; the parser corpus is the
  cost, and `feed-rs` removes most of the format work.
- Gates: host parser tests over a corpus of real and hostile feeds; the QEMU fixture
  with a local feed server; the close-gate. No kernel change, so no four-shard gate
  unless the app model changes.
- Uncertainty: low to medium. The unknown is the per-feed grant UX (one prompt per
  host) and how bad real feeds are.
- Parallelism: after rung 0; independent of the vault and mail work.
- Hardware: none.

**What it proves:** the network floor, the parser boundary, the panel, and the
per-host grant model. **What it does not prove:** authentication, the vault, IMAP, or
sending.

### 6.3 Rung 2 - read-only mail for app-password accounts

**What it delivers.** An IMAP client (codec plus our transport), a mailbox list and
message list, a body view through MIME and HTML-to-text, a local cache keyed by
`UIDVALIDITY` and `UID`, `IDLE` for new mail, and an account secret held in the vault.
The first accounts are the app-password providers (Yahoo, iCloud, Fastmail, Proton
through Bridge, self-hosted), not Gmail or Microsoft 365. [S: sections 1.5 and 1.6]

**Why it is here.** It is the first rung that needs a long-lived secret, a stateful
protocol, and the vault. It is also the rung where the parser handles the most hostile
input, so the limits from 4.3 are mandatory even before the parser worker exists.

**Prerequisites:** rung 0, the vault's Phase B process (5.4), and the app manifest,
module id, and Home intent for mail (5.5). The vault is the one that can slip
independently.

- Dependency depth: 3 (rung 0, vault Phase B, app model).
- Cycles: 4 to 8. `imap-codec` is alpha; literals, continuations, and server quirks
  will cost loops. The cache design will cost one or two.
- Gates: host byte-oracles for the command/response encoding; a hermetic IMAP fixture
  in QEMU; the close-gate; a manual real-provider read test outside the gate (the
  first evidence that the wire works against a real server).
- Uncertainty: high. The named unknowns are the alpha codec, the vault's Phase B
  schedule, and the first real server's quirks.
- Parallelism: after rung 0 and the vault; can run beside rung 1's parser work.
- Hardware: none for the gate; a real account for the manual test.

**What it proves:** reading mail without giving the app ambient authority and without
holding the secret longer than the authentication. **What it does not prove:** sending,
Gmail/Microsoft, or Arthur.

### 6.4 Rung 3 - sending, with the owner's yes

**What it delivers.** SMTP submission with TLS and authentication; message
composition with a MIME builder; `APPEND` to the `\Sent` mailbox; the WM-drawn
confirmation showing the account, recipients, subject, and attachment names; and a
NAL1 record for every send. [S: sections 1.3 and 4.6]

**Why it is after read-only mail.** Sending is the first irreversible act. It needs
the compose path, the confirm channel, and the Sent-folder behaviour, and it is the
rung where a bug is visible to other people.

- Dependency depth: 4 (rung 2 plus the WM confirm path).
- Cycles: 3 to 5. The traps are the Sent copy, duplicate submission on retry, and the
  confirm UI.
- Gates: host tests for the SMTP conversation and the MIME builder; a hermetic
  submission fixture in QEMU; a scenario that asserts the confirm shows the structured
  act and that a forged answer from Arthur's channel is ignored; the close-gate.
- Uncertainty: medium to high. The unknown is the confirm flow's availability in the
  WM and the Sent-folder variance between providers.
- Parallelism: after rung 2; the confirm UI can be built in parallel.
- Hardware: none for the gate; a real account for the manual test.

**What it proves:** sending under confirmation, with a copy in Sent and a log entry.
**What it does not prove:** Gmail/Microsoft accounts, Arthur drafting, or the panel.

### 6.5 Rung 4 - OAuth 2.0 for the two big providers

**What it delivers.** The consent flow in the system browser with PKCE; a token
service with a `NetDialCap` for the provider's token endpoint; refresh-token storage
in the vault; access-token minting to the mail app; and revocation on account
removal. [S: sections 1.5, 4.4, and 5.3]

**Why it is its own rung.** It is a per-provider integration, not a protocol feature,
and it is the only way to reach the accounts most users will try first. It also
depends on the vault's Phase B and on a `POST`-capable network path, neither of which
read-only mail needs.

- Dependency depth: 3 (rung 0, vault Phase B, a token transport).
- Cycles: 3 to 6, dominated by provider registration and redirect handling.
- Gates: host byte-oracles for the PKCE and token requests; a hermetic token fixture
  in QEMU; a manual consent test against each provider, which is the only real
  evidence.
- Uncertainty: high. Provider consoles, redirect policies, and provider-side changes
  are outside our control; the named unknown is whether a loopback redirect is
  accepted for a desktop app under each provider's current rules.
- Parallelism: after rung 0 and the vault; independent of rungs 1-3 except for the
  account model.
- Hardware: none.

**What it proves:** Gmail and Microsoft 365 accounts are reachable without an app
password. **What it does not prove:** anything about sending or Arthur.

### 6.6 Rung 5 - the parser worker and hostile-message hardening

**What it delivers.** A separate parse process with no caps, a memory and time cap, a
small output schema, and a corpus of hostile messages (deep MIME nesting, huge
headers, entity attacks in feeds, decompression bombs, bidi spoofing, malformed
charsets). [S: sections 4.1-4.3]

**Why it can lag.** The first rung's app process is already isolated by the app model,
and the Rust parsers are memory-safe; the worker buys CPU/memory containment and a
clean crash boundary, not a fix for a known exploit. It becomes mandatory before the
feature is called safe against hostile mail.

- Dependency depth: 2 (rung 1 or 2, plus the process and channel model).
- Cycles: 2 to 4.
- Gates: host fuzz and limit tests; a QEMU scenario that feeds the hostile corpus and
  asserts the app survives and the worker dies; a security AAG read.
- Uncertainty: medium. The unknown is how much the parsers' own limits already cover.
- Parallelism: can start after rung 1.
- Hardware: none.

### 6.7 Rung 6 - Arthur reads and drafts, and the panel/Home row

**What it delivers.** A read cap for Arthur scoped to admitted accounts and feeds; a
draft store; NAL1 records for reads, drafts, and sends; and the Home "3 new" row (and
the panel only if the WM opens the slot). [S: sections 4.6 and 5.5]

**Why it is last.** It is composition, not new protocol. It needs the read and send
paths to exist, and it is where the plan/quarantine split is exercised against real
mail.

- Dependency depth: 5 (rungs 2 and 3, plus the Arthur grant model).
- Cycles: 2 to 4.
- Gates: scenario tests for the injection battery (a message that asks Arthur to
  forward, delete, or reveal), the revoke-mid-task test, and the AAG.
- Uncertainty: medium. The unknown is the WM's readiness for the confirm and the row.
- Parallelism: last.
- Hardware: none.

### 6.8 Deliberately off the ladder

- **JMAP.** A better protocol and a smaller audience. It is the second read path, not
  the first, and only if a JMAP account is a real target.
- **ActivityPub.** Needs an identity, signed fetches, and either polling outboxes or a
  public inbox; it is a server, not a panel (section 2.6).
- **Matrix.** A chat protocol with a large dependency and E2EE; not news.
- **Rich HTML mail.** The rendering boundary in 4.1 is the reason the feature is safe;
  a sanitised rich-text subset is a later, separate decision.
- **Calendar, contacts, Sieve, PGP/S-MIME.** Each is its own protocol and product.

### 6.9 Cost summary

| Rung | Depends on | Depth | Cycles | Gates | Uncertainty | Hardware |
|---|---|---|---|---|---|---|
| 0 - network floor | - | 0 | 1-2 | host, QEMU, close-gate | Low-medium | none |
| 1 - feed panel | 0 | 1 | 2-4 | host, QEMU, close-gate | Low-medium | none |
| 2 - read-only mail | 0, vault B, app model | 3 | 4-8 | host, QEMU, close-gate, real provider | High | none |
| 3 - sending | 2, WM confirm | 4 | 3-5 | host, QEMU, confirm scenario | Medium-high | none |
| 4 - OAuth | 0, vault B, POST path | 3 | 3-6 | host, QEMU, real consent | High | none |
| 5 - parser worker | 1 or 2 | 2 | 2-4 | host, QEMU, AAG | Medium | none |
| 6 - Arthur and panel | 2, 3 | 5 | 2-4 | host, QEMU, AAG | Medium | none |

**The critical path** is 0 -> 2 -> 3 -> 6, with the vault's Phase B as an external
dependency on rung 2 and OAuth (rung 4) as a parallel branch that unlocks the big two
providers. Rung 1 is the cheapest proof that the whole shape works and should not be
skipped: it is where the network floor, the parser boundary, and the app model are
tested together for the first time.

**What the ladder does not include.** It does not include a mail server, a relay, or
an outbound queue. The OS is a client; delivery, spam filtering, and DKIM signing stay
with the provider. It also does not include a calendar or contacts store, which is
what a real personal-information client would grow into.

## 7. Recommendation, and what would prove it wrong

### 7.1 The recommendation

**Build the network floor and the feed panel first, then read-only mail, then
sending; run OAuth as a parallel branch; and do not call any of it safe until the
parser worker exists.** Concretely:

1. **Rung 0 first, and as its own small build.** The public root store, the TLS
   1.2/1.3 client, and the timer are shared with the browser and are the only
   prerequisite that blocks both features. Nothing else can be tested against a real
   server until this lands. [S: section 5.1]
2. **Then the feed panel (rung 1).** It is the cheapest end-to-end proof of the
   network floor, the parser boundary, the app model, and the per-host grant model,
   with no credentials and no irreversible act. If the panel cannot be made pleasant
   and safe, mail will not be either. [S: sections 2.9, 4.5]
3. **Then read-only mail for app-password accounts (rung 2), gated on the vault's
   Phase B.** The big two providers are not in this rung; they are rung 4. Starting
   with Gmail or Microsoft forces OAuth into the critical path before the reading path
   exists, which is the wrong order.
4. **Then sending (rung 3), with the WM confirm and the Sent copy.** Sending is the
   first irreversible act; it should arrive after reading works and after the confirm
   path is known to be available.
5. **OAuth (rung 4) in parallel after rungs 0 and the vault.** It is the only path to
   Gmail and Microsoft 365, and it is independent of the reading path except for the
   account model. Doing it in parallel keeps it from blocking the app-password
   accounts.
6. **The parser worker (rung 5) before the feature is called safe.** The app model
   already isolates a crash; the worker buys resource containment and a clean crash
   boundary, and it is what turns "Rust is memory-safe" into "a hostile message
   cannot take the app down."
7. **Arthur reads and drafts (rung 6) last.** It is composition over the read and send
   paths, and it is where the plan/quarantine split is exercised against real mail.

**What not to do.** Do not build a mail server, a relay, or a spam filter; the OS is a
client. Do not render HTML in the browser engine. Do not build JMAP, ActivityPub, or
Matrix in the first lane; they are later, separate decisions. Do not add a credential
workaround (a plaintext config file) to unblock mail while the vault's Phase B is
missing; that would contradict the design that makes the feature trustworthy.

**The single biggest enabler** is the public root store, because both features and the
browser depend on it. **The single biggest risk** is the vault's Phase B, because two
rungs wait on it and it is a separate build. **The second risk** is OAuth provider
policy, because it is outside our control.

### 7.2 What would prove the recommendation wrong

Each item is a named test with an observable outcome, so the plan can fail rather than
be reinterpreted after the fact.

**Falsifier 1 - the root store cannot be shipped.** If the public trust store cannot be
vendored under a compatible licence, or cannot be built into the image within the
size budget, then rung 0 is not deliverable and neither feature can reach a real
server. *Test:* build the store into the image, verify a known public chain, and check
the licence and size. If it fails, the recommendation to start with rung 0 is wrong
and the trust model has to change (for example, a curated pinning store, which is a
different product decision).

**Falsifier 2 - the vault's Phase B slips.** If Phase B is not green when rung 1
closes, rung 2 cannot start without a credential workaround that the design forbids.
*Test:* the rung-2 entry gate is a working vault process. If it is missing, mail moves
to a later lane; the correct response is to wait, not to store the secret in a file.

**Falsifier 3 - the IMAP codec cannot be stabilised.** If `imap-codec`'s alpha API
costs more cycles than the rung's budget, or it cannot parse the responses two real
servers send, the reading path is not as cheap as estimated. *Test:* implement the
1.6 minimal set against two real servers; if more than a few cycles are lost to the
codec, switch to `async-imap` and accept the runtime decision it forces. [S: section
3.2]

**Falsifier 4 - OAuth consent cannot complete in the system browser.** If a target
provider rejects a loopback redirect (or requires an embedded web view, which RFC 8252
discourages), that provider is app-password-only or out of scope. *Test:* a real
consent flow against each target provider. If the redirect is rejected, rung 4's
scope shrinks; it does not silently become an embedded browser. [S: RFC 8252]

**Falsifier 5 - the per-feed grant UX is unusable.** If adding twenty feeds produces
twenty prompts and the owner will not do it, the "one cap per feed in the app" choice
is wrong. *Test:* a scenario that adds twenty feeds and counts prompts. If the count
is unacceptable, move to a feed-fetch service that holds the caps and serves the
panel; that is a scope change, not a security failure. [S: section 4.5]

**Falsifier 6 - a hostile message can still take the app down.** If the 4.3 corpus
finds a parse that hangs or exhausts memory despite the limits, the parser worker is a
prerequisite of rung 2, not a later hardening rung. *Test:* the hostile corpus with
the limits on, measuring app liveness and memory. If it fails, promote rung 5 and
re-estimate rung 2.

**Falsifier 7 - the confirm cannot be drawn.** If the WM cannot show the structured
send confirmation (account, recipients, subject, attachments) on a channel Arthur
cannot forge, sending waits. *Test:* the rung-3 confirm scenario. If the WM is not
ready, the recommendation's ordering still holds; only sending's date moves.

**Falsifier 8 - the Sent copy cannot be made reliable.** If `APPEND` semantics differ
enough between providers that a message is duplicated or lost, the client needs a
per-provider policy and an explicit "not filed" state. *Test:* send through two
providers and inspect Sent. If the outcomes differ irreconcilably, document the policy
rather than pretending one rule fits all.

**Falsifier 9 - text-only mail is not readable enough.** If a sample of real messages
loses essential content (tables, links, structure) when converted to text beyond a
stated threshold, a sanitised rich-text renderer becomes a rung. *Test:* sample a
hundred messages and measure. The renderer must still be our own layout, never the
browser engine; the rendering boundary in 4.1 is not negotiable.

### 7.3 What this research does not settle

- **Provider app registration.** Each provider's console, redirect rules, and scope
  strings are outside this dispatch; they are the first thing rung 4 must read. [U]
- **The public root store's package and licence.** The mechanism is clear; the
  vendorable artefact is not chosen here. [U]
- **The IMAP codec's API stability.** Alpha today; the spike decides. [U]
- **The vault's Phase B schedule.** It is a separate build with its own gate; this
  document treats it as a dependency, not a deliverable. [SM]
- **The mail cache and index format.** A design decision for the build, not a research
  finding.
- **Whether the WM confirm and the Home row are ready.** Read from the interface
  documents; not verified against the current WM code. [SM]
- **How common ActivityPub's authorised-fetch mode is.** The specification leaves
  authorisation to servers; the deployed share is not measured here. [SM]
- **Provider policy evolution.** Gmail and Microsoft could change or remove IMAP
  access; that risk is real and outside our control. [U]

### 7.4 One-paragraph summary

Mail and feeds are two products sharing one network floor. Feeds are the cheap first
proof: no credentials, three formats, one parser crate, and a panel that exercises the
capability model. Mail is the expensive one: IMAP is a stateful text protocol,
credentials force the vault's Phase B process, and the two biggest providers force
OAuth. The OS already has the hard security primitives - `NetDialCap`, the vault core,
the app model, and rustls - but it lacks the public root store, a non-HTTP network
path, and the vault process itself. The recommendation is therefore staged: the
network floor and the feed panel first, read-only mail for app-password accounts next,
sending after that, OAuth in parallel, and the parser worker before the feature is
called safe. The design rule that makes it safe is simple: no scripts, no remote
content, no ambient authority, and no irreversible act without the owner's yes.

<!-- APPEND-HERE -->

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 462 — #155 OT-88 F1b code and wording review — Chad

Reviewed **`c0f7c10744b9c0aca8dd355a088d1f619db5d096`**, detached from
`claude/f1b-files-app`, against merge base `67c76df8cfbbfc47ffe9d5928c632a161a03ea60`.
This RETURN is on `codex/pr155-f1b-review-chad`, based on `origin/main`, as dispatched.
All source line references below are at the reviewed head, not at the RETURN branch.

**Verdict: FAIL / changes requested.** The important behavior defect is the silent
replacement of a stale folder by a different folder at its old path. There is also
no propagation of a failed file lend into the open-with result. Several requested
oracles are incomplete, and four wording rows need changes under this dispatch's
requirement to explain both the outcome and the owner's next action.

## Part A — the code

### 1. Adapter — PASS, with the retry exception assessed below

- `userland/neo-worker/src/files_app.rs:589` opens a directory; `:646`, `:666`,
  `:673`, `:680`, `:692`, `:708`, and `:720` map stat, mkdir, unlink, rename,
  file open, read, and replace to their F0 calls. Close methods are at `:724`
  and `:728`. Negative results reach `FsError::from_errno` at `:578`, through
  `errno` at `:562` or the open/read error branches. The readdir retry is an
  explicit exception to “one call per method,” not a literal one-call mapping.
- The launch gives Files one directory authority at handle 2:
  `userland/neo-init/src/desktop_session.rs:3915` opens `/neofs` as a scope,
  `:3932` spawns with `[session, placeholder, root]`, and `:3933` closes the WM's
  copy. Root, rights and index are defined at
  `userland/libneo/src/atrium_launch.rs:364`, `:366`, and `:368`.
- `userland/neo-worker/src/files_app.rs:529` constructs opens below that root.
  Core navigation cannot pop above it (`userland/files-core/src/files.rs:479`),
  and input names are checked before rename (`:515`). “One directory capability”
  means one granted root authority: Files also opens a current-directory handle
  through `open_dir`, and temporarily two during the stale retry. It does not
  literally hold only one directory handle for its whole lifetime.
- There is an intentional negative `/boot` open at
  `userland/neo-worker/src/files_app.rs:501`; it must be refused, and the
  scenario checks that at `tools/xtask/src/main.rs:26575`. Thus “never opens
  above root” is true for successful opens, not for attempted probes.

### 2. Three corrections — scope PASS; read boundary PASS; stale identity FAIL

**Scope: PASS.** `userland/neo-worker/src/files_app.rs:591` uses `OPEN_SCOPE_DIR`
with the requested rights. The kernel explicitly requires WRITE on the directory
handle for mutations (`kernel/src/fs/mod.rs:664`, `:684`), while the directory's
underlying OpenFile has no WRITE. Using a scope is the correct adapter choice.

**Read boundary: PASS.** The adapter caps each read at 4096
(`userland/neo-worker/src/files_app.rs:711`). Core reads into `bytes[len..]`,
increments `len` by the returned count, and stops on zero
(`userland/files-core/src/files.rs:650`, `:654`). The kernel advances the file
offset only after successful delivery (`kernel/src/fs/mod.rs:508`, `:513`).
For lengths 4095, 4096 and 4097 the successful counts are respectively
`4095,0`, `4096,0`, and `4096,1,0`; neither side repeats or skips the boundary
byte. At 32768, the last one-byte capacity is an EOF/growth probe; a 32769th byte
is refused as too big before a destination is made (`files.rs:658`, `:668`).
This is source tracing, not a new on-target boundary run.

**Stale retry boundedness: PASS.** `userland/neo-worker/src/files_app.rs:608`
has one `if`, one reopen and one additional readdir (`:614`), with no recursive
call or retry loop. A second stale result propagates at `:621`. A moved folder
whose old path is absent leaves the original ESTALE intact (`:616`) and reaches
core's nearest-ancestor recovery (`userland/files-core/src/files.rs:339`, `:401`).

**Stale identity/notification: FAIL, P1.** At
`userland/neo-worker/src/files_app.rs:610`, success reopening the *path* is treated
as success reopening the *same folder*. The old handle is closed at `:612`, the
new one installed at `:613`, and its listing returned without any owner message.
There is no identity comparison. Kernel readdir's generation check is what first
reports stale (`kernel/src/fs/mod.rs:747`, `:418`); discarding it discards the
only signal core would use to notify the owner.

Concrete input: Files is in `/neofs/a/b`, showing `old.txt`. While it is out of
front, another process renames `a/b` to `a/c`, creates a new `a/b`, and creates
`a/b/other.txt`. On return/F5, the old handle reports ESTALE, the reopen succeeds
on the replacement `a/b`, and Files shows `other.txt` at the unchanged location
without saying that the old folder moved. The existing scenario only renames
`stale` to `moved`; it never fills the old path, so it cannot distinguish this.

**Does it belong in files-core?** The 4096-byte limit and scope flags belong in
the adapter. The raw backend retry can also stay there, but the policy about a
changed/replaced folder and its owner notification belongs in the core contract
and its tests, in a separate small PR as the build dispatch requires. Moving
this exact silent retry into core would not fix it. Indeed, core already permits
path rebinding during an operation: the test at
`userland/files-core/src/tests.rs:1067` explicitly deletes the replacement
folder's same-named file at `:1083`. This review does not claim F1a guaranteed
stable inode identity; relay 462 asks for the stronger notification condition,
which the integration does not meet. Resolve that contract explicitly, add a
replacement-path discriminator, and preserve stale notification rather than
equating path existence with identity. No `files-core` file changes in #155
(`git diff` for that directory is empty).

### 3. Window — behavior PASS; requested host frame oracles FAIL

**PASS** for the implemented mappings and layout:

- `userland/neo-files/src/keys.rs:58` maps the browsing keys, naming field and
  confirmation to core Input; Ctrl+W closes. C/V are plain letters, as the PR
  says; Ctrl+C is deliberately ignored. Pointer selection/double-click is at
  `userland/neo-files/src/window.rs:110`; wheel moves selection at `:127`.
- `window.rs:175` follows the selected row and clamps the top after a shorter
  listing. `userland/neo-files/src/paint.rs:136` skips `top`, takes 12 rows and
  uses viewport-relative y. `paint.rs:62` clears the whole frame before drawing;
  the empty-folder footer is drawn at `:88`. A 30-row listing scrolled to its
  end has top 18 and rows 18–29 at y 36–275; an empty folder has no selected
  band and its footer at y 282. There is no obvious residual-row or off-by-one
  defect in these paths. The scrolling KAT is `tests.rs:315`.

**FAIL, coverage:** The host painter KAT at
`userland/neo-files/src/tests.rs:379` paints twice and compares those generated
frames, then checks a few margin colors and the presence of ink. It does not
have a hand-worked expected frame. It paints neither a scrolled long listing nor
an empty folder. `tests.rs:420` is a hand-written *row-text* expectation, not a
frame oracle. The independent hand-laid pixel regions at
`tools/xtask/src/main.rs:26839` and `:26896` are real scenario checks, but do not
make those missing host tests exist.

Concrete untested inputs: paint a 30-file folder after End (`top=18`), then
navigate to an empty folder. A painter that ignores `top`, or omits the empty
footer, can pass the current host suite. Add independent expected pixel/text
placements for those two frames; do not generate expectations with `paint()`.

### 4. Wire — decoding PASS; full open-with reply oracle FAIL

**PASS** for the 64-byte request oracle, opcode and status values:
`tools/atrium-logic-tests/src/lib.rs:1321` uses the independently laid common
header/identity and literal payload bytes; `:1375` pins 40–44, 47 and `R`.
`userland/libneo/src/atrium_protocol.rs:702` rejects a wrong packet length;
`:851` rejects zero/oversized names, zero/oversized rights and reserved bytes.
The name is a separate message: its actual byte count and UTF-8 are checked in
`userland/neo-init/src/desktop_session.rs:4902`, before copying or granting.
For example a 63-byte request is BadLength; `name_len=48` is BadField; a declared
one-byte name followed by `ff` returns status 42. The UTF-8 rejection belongs to
the broker's name receive, not to `decode_request`, which has no name bytes.

**Correction to the dispatch:** the reply is **56 bytes**, not 64
(`userland/libneo/src/atrium_protocol.rs:13`); it is the existing 24-byte header
plus 32-byte reply payload. Changing it to 64 would break the existing protocol.

**FAIL, coverage:** `tools/atrium-logic-tests/src/lib.rs:1377` only checks the
open-with reply's opcode and status slices (`:1383`, `:1384`). The independent
complete reply fixture at `:734` is for CREATE, not OPEN_WITH. There is no full
56-byte OPEN_WITH reply fixture decoded and compared in both directions.
Concrete discriminator: encode the existing test's OP_OPEN_WITH/status-41 reply
and accidentally zero its request id or identity only for opcode 14; the new
slice assertions and the generic CREATE reply oracle both still pass. Add the
complete hand-laid 56-byte fixture. This is an oracle gap, not evidence that
today's generic encoder writes a bad reply.

### 5. Broker order — PASS; “every step uses DISCARD_NS” FAIL as stated

The enforced order in `userland/neo-init/src/desktop_session.rs` is:

1. Files' actual client-table slot is checked at `:4244`; another client gets
   status 7 at `:4257`. No sender-written module/identity field grants that role.
2. Name first, including length/UTF-8: `:4900`, `:4902`.
3. Manifest judge: `:4916`; already-running/reaping refusal: `:4918`.
4. Ready byte: `:4921`; USE | GRANT plus judged-rights ceiling: `:4925`;
   receive: `:4929`.
5. Handle kind/rights/meta check: `:4937`; invalid received handle closed:
   `:4955`. The pure mask/check is at
   `userland/libneo/src/atrium_launch.rs:401` and `:409`.
6. Accepted grant staged at `:4250`; all client turns finish and dying clients
   are reaped before launch at `:4303`, `:4308`.
7. File/name stage at `:4984`, `:4988`; open at `:4999`; unconditional remaining
   stage cleanup at `:5007`; final Files reply at `:4310`.

**Bounded operation PASS:** take uses a shared `Link::within(DISCARD_NS)` at
`:4897`. `Link::retry` checks the clock and yields at `:1456`; it never parks
the WM in a blocking channel call. Lend uses a one-second deadline at `:3890`;
handoff uses one at `:4576`. Files closes its own offered file at
`userland/neo-worker/src/files_app.rs:424`, including refusals.

**FAIL for the exact deadline claim:** the editor handshake uses **2 s**
`HANDSHAKE_NS` (`desktop_session.rs:3192`, `:4104`), and the final reply uses
try/pending retry with **5 s** `REPLY_NS` (`:3195`, `:4203`, `:4499`). These
are bounded, but are not DISCARD_NS. Concrete inputs: an editor stalls its
handshake for 1.5 s, or Files does not receive the final reply for 1.5 s; neither
is expired by the claimed one-second bound. Correct the PR wording to name the
actual three budgets; there is no need to weaken an existing timeout.

The handle check establishes `HandleKind::File` and exact rights, rather than
matching the descriptive filename to an object. The name is not authority.
`HandleKind::File` is also not, by itself, an inode-kind test for “regular”; that
distinction should be checked in the separate security read.

### 6. CP review rows — cleanup PASS; status 43 ordering PASS; failed-lend outcome FAIL

**PASS: no staged WM file survives a failed launch.** Spawn failure closes it at
`userland/neo-init/src/desktop_session.rs:3834`; handshake failure closes it at
`:4131`. Lend atomically takes the staged slot at `:3849` and closes its local
handle after either result at `:3895`, including a dead editor/EPIPE before the
lend completes. `open_with::launch` closes any remaining file/note before
propagating `opened?` (`:5007`). The swap sentinel makes these cleanups
idempotent. The file is lent after connect succeeds (`:4107`, `:4110`), never
inherited as a directory or plain file at spawn (`:3817`).

**PASS: status 43 precedes the grant.** The busy snapshot includes both live and
dying editor slots (`:4185`), and `:4918` returns 43 before `:4921` sends `R`.
There is no status-43 broker scenario. **Yes, add a host test** of the real
broker decision/IO sequence: live editor and reaping editor each consume the
name, return 43, and make zero ready-send/grant-receive calls. The UI status-to-
message test (`userland/neo-files/src/tests.rs:340`) does not exercise that rule.
Keep it separate from the already-covered module/rights judge.

**FAIL, P2: a failed lend can still return successful open-with.**
`desktop_session.rs:3847` returns `()`; its lend result only chooses a log line
at `:3897`. `open` continues to first motion and switch (`:4110`), and returns
0 at `:4128`; the new broker translates that to success at `:5009`.

Concrete fault input: after completing its handshake, delay the editor before
its first session receive until the one-second offer/lend deadline expires;
then let it receive the motion note and acknowledge `K`/`D`. The staged handle
has been closed, the editor starts with no file, and Files receives status 0.
An editor failing its discard can likewise be ended and fall back through
`:4596` while `open` still returns 0. The happy-path scenario's “file lent” log
does not test either fault. Propagate lend/handoff failure to the new broker as
44, retaining cleanup. This failure propagation is required by app-model THINK
`docs/THINK-2026-10-29-ot88-app-model.md:517`, although the void lend helper
predates this PR.

### 7. Scenarios can fail — PASS, with a copy-content observation

- Both run `require_files_pass` (`tools/xtask/src/main.rs:26558`). The first
  checks ordered operation results, stale return to `/`, the message, and no
  accidental following to `/moved` (`:26604`, `:26623`, `:26630`). It checks
  two captures (`:26633`) against logged frame hashes and independently laid
  pixel regions (`:26858`, `:26896`). Without recovery, the serial script waits
  for the missing stale message (`:913`) and the witness also fails.
- Both read back the disk using `files_volume_tree` (`:26594`), requiring two
  independent filesystem readers/hash verification (`:26749`). The first
  requires moved/copied entries, original size, and absence of the old/new
  temporary names (`:26637`). The second checks saved size and extracts and
  compares **all** saved bytes (`:26727`, `:26735`); editor and refreshed Files
  captures are required at `:26718` and `:26726`.
- Refusals 41 and 40 must precede the successful grant (`:26661`). The check
  requires exactly one `FILES open-with ready` (`:26702`); if either refusal
  reaches the grant, the count or the required third-grant sequence fails.

Observation: the copy leg only checks `/moved/notes.txt`'s **size**, not its
literal bytes (`:26640`). A copy writing 14 incorrect bytes with valid filesystem
hashes passes that disk-content assertion. Extend the extractor to the nested
path and compare with `EDITOR_NOTES`; this is distinct from the successful
literal saved-byte assertion in the editor scenario. Neither scenario covers the
replacement-folder or failed-lend fault inputs above.

### 8. Kill-switch — functional PASS; literal exclusion/byte identity qualified

**PASS** for disabling the new runtime feature paths and keeping them out of
product images. Gates include `userland/neo-worker/src/main.rs:121` and `:477`,
`userland/neo-init/src/desktop_session.rs:3912`, `:4243`, `:4868`, and
`userland/libneo/src/atrium_protocol.rs:156`. Optional app dependencies/features
are in `userland/neo-worker/Cargo.toml:80`; the WM implication chain is in
`userland/neo-init/Cargo.toml:120`. The new test hooks are selected only for the
two scenario builders (`tools/xtask/src/main.rs:9656`, `:9828`); the product WM
list at `:9552` and kernel list at `:8501` do not enable them. Arthur's unavailable
list remains files/settings when off (`userland/neo-arthur/src/launcher_logic.rs:12`).

**FAIL if “none of the new code compiles in” is taken literally:** the new
`opens_files` helper at `userland/neo-arthur/src/launcher_logic.rs:23` is not
cfg-excluded (only allowed dead code when off), and the staged-file sentinel
condition at `userland/neo-init/src/desktop_session.rs:4093` changes compiled
editor code even without open-with. Concrete configuration: Arthur's old
`atrium-launcher` without `atrium-files` still compiles that helper; an editor
build without Files still compiles that condition. Neither enables Files, and
dead-code elimination may remove the helper. Describe the switch as exclusion
of the app/protocol paths rather than exclusion of every added source item.

**Panic-location explanation: holds as a mechanism, not a byte-identity proof.**
Line insertions before existing bounds checks/panic sites in shared libneo/WM
source change Rust's retained panic location data even when cfg removes the new
feature bodies. For example protocol decoding now at
`userland/libneo/src/atrium_protocol.rs:705` indexes the input after the checked
length; those sites move in this diff. Thus nonidentical binaries need not imply
enabled Files behavior. I did not build/normalize and compare two product
images, so cannot certify that *every* binary difference is only a panic line.
The build dispatch's strict bit-for-bit artifact requirement remains unproven;
the PR honestly states that it is not achieved.

### 9. Decisions — PASS with explicit scope limits

- **MODULE_FILES=9: confirm.** Defined at
  `userland/libneo/src/atrium_launch.rs:351`; browser already occupies 5 (`:41`),
  editor 7 (`:251`), and probe app 8 (`:37`). The uniqueness/root KAT is at
  `tools/atrium-logic-tests/src/lib.rs:1709`. Settings' reserved 6 is not reused.
- **No editor Spine chip: confirm as a stated scope decision.**
  `userland/neo-init/src/desktop_session.rs:4374` maps the existing Files chip
  to Files; the editor remains reachable through Arthur's `open editor`
  (`userland/neo-arthur/src/main.rs:1293`). This does not fulfill the older
  build dispatch's literal “own chip” wording, but does preserve the existing
  layout and provide the no-file route. PM should accept that deviation
  explicitly. Non-test `for_launch` remains None
  (`userland/neo-init/src/desktop_session/editor_launch.rs:85`, `:89`).
- **English until language propagation: confirm the stated limitation.**
  `userland/neo-worker/src/files_app.rs:224` explicitly selects `Lang::En`.
  Both catalog languages exist; `userland/neo-files/src/window.rs:143` uses
  the core's language, so a later session-language note has a usable seam.
  This does not claim that switching the session to Spanish switches Files today.

### 10. Nothing weakened / prior art — PASS within the inspected diff

The base-to-head diff adds tests/scenarios and feature wiring; it removes no
existing assertion, guard, timeout or budget. The editor scenario expectation
functions are unchanged. `files-core` behavior/source is unchanged. The old
editor preparation only gets bypassed when a file has actually been staged
(`userland/neo-init/src/desktop_session.rs:4092`). The failures above concern
new integration promises and missing tests, not relaxed existing tests.

The PR has a prior-art section, expressly applies THINK §9.2 and calls Cmdr and
Shuffle **unchecked and unused**. That matches their “not verified yet” status
at `docs/THINK-2026-10-29-ot88-app-model.md:738`. The new window reuses in-tree
editor/text/click code (`userland/neo-files/Cargo.toml:20`,
`userland/neo-files/src/window.rs:17`), and Cargo.lock introduces no new external
package. Its handle-only editor handoff matches the powerbox principle recorded
at THINK `:731`. Nothing in this diff imports either survey candidate or claims
their license was verified. This is verification of the PR's disclosed reuse
against the repository, not a fresh external survey of those projects or an
independent verification of the THINK's historical third-party commit dates.

## Part B — five F1b wording rows

The current Spanish reads naturally, uses the same informal imperatives and
“app” as F1a (`userland/i18n-core/src/lib.rs:581`, `:593`, `:601`, `:614`), and
contains none of handle/cap/manifest/broker. The English “with those rights” is
implementation language the owner cannot act on. More broadly, a refusal alone
does not satisfy this relay's requirement that **each** row give a next action.
Translation notes mark all five F1b (`TRANSLATION-NOTES.md:209`).

| Row and enforcing source | English | Spanish | Reason / replacement |
|---|---|---|---|
| `FilesOpenNotAnApp`, `userland/i18n-core/src/lib.rs:618` | FAIL | FAIL | Explains the refusal but gives no next action. EN: **“That app can't open files. Try opening a text file.”** ES: **“Esa app no puede abrir archivos. Prueba con un archivo de texto.”** This uses the actual supported text-to-editor route, without inventing an app chooser. |
| `FilesOpenRights`, `userland/i18n-core/src/lib.rs:621` | FAIL | FAIL | The owner cannot choose “those rights”; neither row gives a recovery action. EN: **“That app isn't allowed to open this file. Try another file.”** ES: **“Esa app no tiene permiso para abrir este archivo. Prueba con otro.”** “Permiso” is ordinary user language; no manifest or capability detail is exposed. |
| `FilesOpenHandle`, `userland/i18n-core/src/lib.rs:624` | FAIL | FAIL | The failure/outcome is clear, but no action follows it. EN: **“The file couldn't be opened in the app. Try again.”** ES: **“No se pudo abrir el archivo en la app. Inténtalo de nuevo.”** |
| `FilesOpenRunning`, `userland/i18n-core/src/lib.rs:627` | FAIL | FAIL | Good for a live editor, inaccurate when only `apps.dying` is occupied: the visible editor may already be closed. Concrete input: request another file while the prior editor is awaiting reap (`desktop_session.rs:4185`). EN: **“The editor is busy. Close it if open, wait a moment, then try again.”** ES: **“El editor está ocupado. Ciérralo si está abierto, espera un momento y prueba otra vez.”** |
| `FilesOpenLaunch`, `userland/i18n-core/src/lib.rs:630` | PASS | PASS | States the outcome and gives a simple next action. “No pudo iniciarse / Inténtalo de nuevo” is natural and consistent with F1a's retry row. |

These are proposed replacements, not code edits. When applied, update the
English fixture, translation notes, scenario literal expectations at
`tools/xtask/src/main.rs:26686` / `:26689`, and run the existing glyph/width/drift
checks. The present i18n test measures the card (`files_tests.rs:123`), not the
Files window's single-line width; window-width coverage would be useful too.

## Validation and remaining observations

Executed at the exact reviewed head:

- `cargo test -p neo-files -p files-core -p atrium-logic-tests -p i18n-core --features i18n-core/files`:
  **9 + 45 + 168 + 13 passed**, three deliberate i18n reporting/fixture tests
  ignored, no failures.
- `cargo test -p arthur-logic-tests launcher_tests`: **3 passed**.
- `cargo check -p libneo --no-default-features --features atrium-launch --target x86_64-unknown-none`:
  **passed**, with the new Files/open-with features disabled.
- Measured all eight proposed replacement strings with Inter at the actual
  `neo_editor::layer::FONT_PX` (15 px). Widths range from **343.1 to 609.8 px**,
  within the **624 px** available from message x=16 to its clip at x=640.
  The temporary host measurement example was removed after use.
- The supplied CI run was independently read through GitHub's API:
  [47344782715](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47344782715)
  is completed/success at the full reviewed SHA. This review did not rerun QEMU
  or the full four-shard gate; scenario conclusions above come from inspecting
  their actual witness and fault conditions.
- The local RAG health endpoint refused the connection; known source paths and
  exact-symbol searches were used. No code changes were needed for this review.

One additional localization observation: new Arthur responses are raw visible
byte strings, `“I opened Files.”` / `“I could not open Files.”`, at
`userland/neo-arthur/src/main.rs:1591` and `:1595`. They do not go through
i18n-core. The stray scan neither includes this file nor treats byte strings as
visible (`userland/i18n-core/src/stray.rs:10`, `:278`), so a passing scan does not
establish the build dispatch's “every new user-visible string” promise. Input:
type `files` at Home in a Spanish session, then return to Arthur. Move the new
answers into the catalog and extend coverage for this sink. The app's stated
English-only limitation does not account for uncatalogued new Arthur strings.

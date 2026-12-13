<!-- SPDX-License-Identifier: CC-BY-4.0 -->
**Relay 908 — narrow TCP close build re-check — OPEN**

Reviewed `backup/tcp-close-fin-build` at exactly
`340a19a0ba1a16822f02790cdd957636dbfe315b`, the single commit after
`6b6d28b8a345f56441f93007a64b7359ac91693f` reviewed in relay 904.
This RETURN starts from `origin/main` at `4469d209c`; only this file is
committed on `codex/tcp-close-build-recheck4-jarvis`.

Verdicts: **3 OPEN; 4 OPEN; 6 OPEN; 2 CLOSED; 10 CLOSED.** The unset
removal hazard and the multiline source-test blind spot are fixed. The
universal recording contract, two remaining source-test blind spots, and
the test-lock inventory remain open. No new production-path removal race
was found.

References below are at the reviewed commit. `tcp.rs` means
`kernel/src/net/tcp.rs`, `logic.rs` means `kernel/src/net/tcp_close_logic.rs`,
`harness` means `kernel/src/test_harness.rs`, `xtask` means
`tools/xtask/src/main.rs`, and `note` means
`docs/THINK-2026-12-07-tcp-close-fin.md`.

**3. Unrecorded retirement — OPEN overall; containment CLOSED.**

`tcp.rs:1110` now returns before acquiring or mutating `CONNECTIONS` when
`retire_keeps` sees Unset (`logic.rs:287`). There is no debug-only assertion:
the same guard applies in every build with the feature. Keeping the tuple
is the correct conservative direction: it avoids discarding a possible
TIME-WAIT obligation, and passive admission still finds the connection
and returns Busy (`tcp.rs:1476`). Inventing sequence numbers or removing
without a record would not provide that protection.

The counter counts **calls**, not distinct connections: every Unset call
executes `fetch_add` (`tcp.rs:1111`); only the first globally logs. C20 calls
once, checks the count delta and table presence, explicitly abandons through
`remove_connection`, and checks absence (`harness:51830`, `:51833`,
`:51839`, `:51841`). Its expected `c20=kept/1/gone` is enforced at
`xtask:27561`. This is correct for one call; neither code nor test promises
once-per-connection counting after repeated calls. The host assertions at
`tools/action-logic-tests/src/lib.rs:1093` test the pure keep decision,
not the kernel table, counter, or logger. I ran those host assertions; I
did not execute C20 in a guest.

**A kept connection can remain indefinitely.** The guard schedules no
repair or retry. The tick checks orphan deadlines (`tcp.rs:1892`), but
`serve_locked` rejects expiry for TIME-WAIT/CLOSED (`tcp.rs:600`;
`logic.rs:202`). A later properly recorded retirement can remove it;
there is no guarantee such a caller arrives. Retaining the connection and,
if applicable, its orphan charge is conservative containment, not an
unconditional eventual-cleanup proof.

The universal contract is still false: public `apply_event` changes state
without recording (`tcp.rs:502`, `:505`), including FIN-WAIT-2 + ReceiveFin
and CLOSING + ReceiveAck to TIME-WAIT (`tcp.rs:1723`, `:1725`). Concrete
API-level sequence: an orphan's ACK receive releases `inner`; before its
`end_orphan_if_done`, an `apply_event(ReceiveFin)` changes FIN-WAIT-2 to
TIME-WAIT without a record; `end_orphan_if_done` observes TIME-WAIT and
calls `retire` (`tcp.rs:744`). It now keeps the connection safely, but with
no subsequent caller it stays held, and expiry declines to finish it.
Alternatively, an explicit close after that unrecorded transition records
Nothing (`tcp.rs:783`, `:793`) rather than recovering the missing TIME-WAIT
obligation. C20's abandonment demonstrates removal, not recovery of that
obligation for an already exchanged connection.

Exact-symbol search still finds no in-tree caller of `apply_event`. This
is the previously identified exposed-API/invariant hole, not a reproduced
packet-triggered failure. Restrict/remove that API or make its terminal
transitions obey the recording contract; qualify the universal wording at
`note:454` until then. The new fail-closed guard does not itself close it.

**4. Source mutation test — OPEN overall; chained/split removal CLOSED.**

The scanner now delimits statements around each `CONNECTIONS` occurrence
(`xtask:34832`, `:34837`, `:34840`) and checks an expanded mutator list
(`:34816`). Its embedded direct and split-line probes are present
(`:34789`) and pass on original source. I also independently reran all
five relay-904 source mutations with the real compiled xtask test, adding
one temporary `review_probe` function at a time before the test module:

| Temporary source mutation | This run | Relay 904 |
|---|---|---|
| `CONNECTIONS.lock().remove(&tuple);` | Rejected, names `review_probe` | Rejected |
| `CONNECTIONS`, `.lock()`, `.remove(&tuple)` split over lines | Rejected, names `review_probe` | Missed |
| `CONNECTIONS.lock().pop_first();` | Rejected, names `review_probe` | Missed |
| `*CONNECTIONS.lock() = BTreeMap::new();` | Missed; test passes | Missed |
| Direct removal under `cfg(any(feature = "tcp-close-fin", not(feature = "net-socket-lineage")))` | Missed; test passes | Missed |

The assignment has neither `let mut` nor a listed call, so `xtask:34842`
skips it. The cfg case is a mutating call enabled with tcp-close-fin, but
`:34874` still mistakes the occurrence of a negative predicate in an OR
for proof the function is feature-off. Thus even the mutating-call claim
at `note:473` remains too broad. The probes were source-text checks only;
no mutated kernel was compiled or executed, and the source was restored
byte-for-byte before the final baseline test.

Concrete regression ordering permitted by either missed extra remover:
a completion records TIME-WAIT and releases `inner`; the unapproved table
mutation removes that socket; passive insertion can accept a replacement;
the original retirement's identity check then refuses to remove the new
socket (`tcp.rs:1120`) and inserts nothing. This is the reason the guard
must reject those mutations, not a claim that they exist in the unchanged
production code. Cover assignment and cfg semantics, or explicitly narrow
the guarantee and provide another enforcement mechanism for the remainder.

**6. Lock inventory — OPEN; same two omissions.**

The inventory at `note:481` through `:499` is unchanged and still names
only `RACE_CLOSE` among test locks. Missing exactly the two named in relay
904:

- `close_seam::ARMED`, declared at `tcp.rs:1170`, acquired at `:1183`.
- `tcp_close_fin::SEAM_PASSIVE`, declared at `harness:51865`, acquired at
  `:51878`, `:51905`, and `:51936`.

Concrete C17 sequence: completion releases `inner`; the seam takes ARMED,
extracts the callback, releases ARMED (`tcp.rs:1191`), then invokes close
and passive admission; after admission, `passive_attempt` takes SEAM_PASSIVE
(`harness:51871`, `:51878`). Both belong in the standalone-lock list. Neither
is held through the callback/admission. No inversion was found; this
remains a documentation-completeness failure. The existing `tx -> OUTBOUND`
edge is still present (`note:486`).

**2. Caller-by-caller publication argument — CLOSED, with wording notes.**

The additions at `note:423` enumerate all four production sites and the
new intentional test exception. They agree with the source:

| Caller | Ordering before retirement |
|---|---|
| Receive completion, `tcp.rs:2216` | Records under `inner` at `:2193`, releases at `:2208`; own program order. |
| `end_orphan_if_done`, `tcp.rs:750` | Its `state()` read takes `inner` (`:746`, `:498`). The peer-RST path records at `:2012` before releasing `inner`. |
| `finish_served`, `tcp.rs:651` | Requires `Served::Deleted`; close/reset/deadline records under `inner` (`:603`, `:612`, `:687`, `:810`). |
| By-tuple abandonment, `tcp.rs:1518` | Lookup guard ends at `:1513`; explicitly acquires `inner` and records at `:1515`, `:1516`. |
| Test exception, `tcp.rs:1150` | Intentionally omits recording, exercising the safe keep branch. |

A later competing terminal path acquires the socket lock; the original
recorder relies on its own program order. A state read or abandonment
need not perform another terminal transition. Accordingly, the literal
sentence at `note:438` that *no caller* lacks a lock acquisition after the
recorder is too strong for the original recorder and the explicit C20
exception, but the enumerated cases supply the correct proof.

The atomic argument is correctly conditional at `note:440`: observing a
set Release-written kind with Acquire publishes its preceding sequence
numbers (`tcp.rs:763`, `:765`, `:771`). Atomics alone do not force a reader
to see a concurrent record or guarantee eventual retirement. The new Unset
branch makes that observation safe for tuple exclusion, with the liveness
limit in item 3. Thus the original production ordering conclusion remains
closed, without treating “the atomics would carry it” as a progress proof.

**10. Relay-904 closed items remain CLOSED within their original scope.**

I checked the complete six-file delta and the affected surrounding paths.

| Previously closed item | Re-check evidence |
|---|---|
| 1: close/RST/deadline gaps; no duplicate insertion/release | Recorded retirement body is unchanged apart from line shifts: identity removal plus TW insertion under one table guard (`tcp.rs:1119`, `:1125`), winner-only slot release (`:1129`), admission under that guard (`:1476`, `:1488`). C17–C19 bodies are unchanged (`harness:51903`). The cap/expiry/active-reuse and winning-caller-resumes qualifications still apply. |
| 2: production ordering | Rechecked above. |
| 5: RST preserves owed TIME-WAIT | First writer still wins (`tcp.rs:759`); RST tries Nothing (`:2012`). Already-retired RST maps to Drop (`logic.rs:229`) and does not restart/delete TW (`tcp.rs:2475`, `:2498`). |
| 7: C6, C15b, proof attribution | C6 counts every segment after its first RST (`harness:52031`); C15b checks window under cap and retention over cap before actual close (`:51816`, `:51822`). Expectations remain enforced (`xtask:27561`). Pitfall proof-attribution rows remain at `note:296` through `:304`; C20 adds only the limited proof described above. |
| 8: missing state-table cases | Half-open reset, pending resets, TIME-WAIT close, TLS failure, and five by-tuple sites remain documented (`note:463`, `:466`, `:468`, `:469`, `:470`); their implementation is unchanged. This retains the separate `apply_event` qualification. |
| 9: feature off | New guard/helpers are feature-gated (`tcp.rs:1104`, `:1137`, `:1148`); off remover remains at `:1504`, old completion insertion at `:2176`. Off means K1 behavior when K1 is enabled (`note:344`), as before. Both kernel configurations checked successfully. |

The required pitfall bank (`note:290`) and dated/licensed prior-art survey
(`note:314`, `:321`) remain present and unchanged. The delta imports no
third-party implementation. The source-level ordering claims were checked
above; universal inventory/recording claims retain the open qualifications.
External licence/activity lookups and the survey's explicitly unfetched
FreeBSD implementation were not independently revalidated in this narrow
round; relay 904's verification limits remain.

**What I ran.**

- Fetched origin; read the dispatch, relay 908 queue line, relay 904 RETURN,
  exact commit delta, and relevant surrounding source.
- Semantic-search health was unavailable; used direct file reads.
- `cargo test -p action-logic-tests tcp_close_tests -- --nocapture`:
  **12 passed**.
- `cargo test -p xtask net_socket_lineage_line_tests -- --nocapture`:
  **6 passed**, including the new self-mutations.
- Five independent temporary source mutations using that compiled xtask
  test: **three rejected, two missed**, as tabulated. Restored source:
  **one-remover test passed**; tracked-source diff empty.
- From `kernel/`, `cargo -Zjson-target-spec check --features neo-test-tcp-close-fin`
  and `cargo -Zjson-target-spec check --features neo-test-tcp-close-fin-off`:
  **both passed**, with warnings.
- `git diff --check 6b6d28b8a 340a19a0b`: passed.
- **Not run:** QEMU/guest C1–C20 or off scenario, kernel runtime mutations,
  SMP execution, release-mode execution, linked ISO boot, or close-gate.
  Seat-reported executions are not presented as my own.

Cleanup: after pushing this RETURN, ran cargo clean in `.relay908-review`, removed that relay-only worktree and its two check logs, and pruned worktree metadata; no output was created outside the worker folder.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# PM state: where everything stands right now

**Last updated:** 2026-12-04 05:50 UTC, `main` @ `f988b190` (+ this file).

This is the PM's live notebook (J.c., 2026-12-04). It answers: who is working on what right now, what is waiting on
whom, and what number comes next. **Any PM session, new or continuing, reads this first and updates it whenever
something changes:** a seat starts or stops, a relay is queued or returns, a PR lands, J.c. decides something.

The durable layers this file sits on:
- `CLAUDE.md` holds the standing rules;
- `docs/OPEN-THREADS.md` holds each thread's state and history;
- `Plans/DISPATCH-*` and `Plans/RETURN-*` are the dated record, with evidence;
- `Plans/RELAY-QUEUE.md` holds the Codex/DeepSeek relays.

When this file and a source disagree, the source wins. Check the source, then fix this file.

## How to resume as PM (read in this order)
1. This file.
2. `CLAUDE.md`, especially: merge holds, OT-58 landing, cross-family review routing, the prior-art rules.
3. The `OPEN-THREADS.md` rows for the threads below.
4. Open PRs: `gh api "repos/SecondStageTurbine/LogansOS/pulls?state=open&per_page=100"`.
5. Notifications: seats report by scheduled message into the PM session.

## How the PM works (mechanics)
- **Messaging a Claude seat:** a one-shot scheduled task bound to the seat's session (`create_trigger` with
  `persistent_session_id`, `run_once_at` 1-2 minutes ahead; get the time with `date -u -d '+2 min'`). Replies
  arrive as notifications to the PM session.
- **Codex/DeepSeek seats:** append `RELAY <n> | <coder> | <model> | <effort> | <dispatch path> | <section/desc>` to
  `Plans/RELAY-QUEUE.md` on `main`. The runner on J.c.'s PC picks it up. RETURNs come back on `codex/<...>` branches;
  the PM banks them onto `main` and annotates the relay line `**RETURNED <date>:** ...`.
- **Muse (Gwen):** J.c. runs it on a `Plans/DISPATCH-*-muse.md` file and pastes the RETURN to the PM, who banks it
  (no names or personal details from the paste go into the repo).
- **Landing a PR (OT-58):** assemble onto current `main` with `scripts/batch-assemble.sh`, prove tree identity of
  the gated SHA's code subtrees against the assembled tree, check the own-stat and that nothing is deleted, push,
  comment, close. Kernel-touching: full tier on the exact head plus the cross-family review(s).
- **CI capacity:** this public repo runs only on GitHub-hosted runners (never self-hosted: J.c.'s rule, since anyone
  can open a PR here). The limit is about 20 jobs at once. A full tier is about 11 jobs, so about two full tiers fit;
  more just queue. `CLAUDE.md`'s "QEMU stagger" paragraph has the rule. The old "2-3 gates" rule applies only to
  self-hosted runners.
- **Before every push to this public repo:** scan for personal details (names other than J.c., addresses,
  hostnames, serials, LAN addresses). Never write the scan's patterns into the repo.
- **Commit trailer:** the Co-Authored-By and Claude-Session lines. No model identifiers anywhere in repo text.

## The seats (Claude sessions)
| Seat | Session | Lane | Now |
|---|---|---|---|
| D | `session_01AF7X2LobtALYJHVfZxMPmW` | OT-61, the browser | #129 S2: fixing check 7 per the PM's ruling (a): a display list strictly after the script's log stamp. Then Janus re-checks check 7 only. Next rung: S3. |
| J | `session_01AF7X2KgZgfLkbfBaAaCGDv` | OT-88, Files and the editor | #114 F1a: fixing the paste's cleanup (bounded retry on EAGAIN, then an honest new message row). Then Janus re-checks, and Chad checks the new row's wording. After #114 lands: the F1b dispatch (Files on libneo and the WM, absorbing E2b). Holds #110 and #102 for their reviews. |
| K | `session_01AF7X2NsohMH23w2H7FseWC` | OT-123, the Lenovo 80E3 first-try boot (OT-122 RDRAND inside it) | THINK landed (#130, in `f988b190`): it probably boots today. Phase 2 is go: the seed path (Muse), framebuffer masks, storage visibility and progress-console lines first; then the AMD-like QEMU rehearsal, HPET 32-bit reads, the PS/2 touchpad (approved), EHCI. The laptop arrives in a few days; its internal disk may be overwritten. |
| L | `session_01AF7X2LtrdXVmDEFUzWawKC` | OT-125, Arthur acts | THINK landed (#131, in `f988b190`). Building A0a (actions into image A; write mode ON, J.c. said yes), then A3 beside A1. Owns the task half of the model lane (M0). |
| M | `session_01AF7X2L3tLNEaStx1Y3YWrB` | OT-127, the interface | THINK landed (#132, `b2883d52`). J.c. took all five recommendations. Building I0, the Workfield, on `claude/ot127-i0-workfield` (full-alone). Then I5a, a userland latency baseline (quick tier). Seam with Seat L confirmed (Seat L §4b plus the turn number). |
| N | `session_01AF7X2KSUMXMQkiKYxEYsMH` | OT-128, Arthur on the GPU | Phase 1 THINK in progress, starting from Seat L's §3. Owns the speed half of the model lane (M0). Must verify the Zenbook's real CPU and GPU generation. |

Seats A, B, C, E, F, G, H and I are stopped: idle, or at their usage limit since 2026-11-13. Their open work is
listed under "Parked" below. CI capacity allows only two or three full kernel gates at once, so stagger them.

## Reviewers
Four reviewers take relays: **Janus, Chad, Jarvis** (Codex) and **Dexter** (DeepSeek, run through `dsh headless`,
model fixed by its profile). Dexter is a different family from Claude, Codex and Qwen, so he counts as
cross-family for any of them. **Spread the load:** send contained reviews, narrow re-checks and research to
Dexter too, not only to the Codex three. Dexter had no relay between relay 391 (2026-11-10) and 2026-12-04.
J.c. added a fifth reviewer, **Depak** (a second DeepSeek), for the one-reviewer-per-worker pairing. He needs a
worker folder `E:\AI Automation\workers\depak` on J.c.'s machine, cloned from GitHub. Depak and Dexter are one family, so they
never cross-check each other. Note: the runner runs one relay at a time per copy; parallel reviews need one
runner copy per engine (`ONLY=codex`, `ONLY=deepseek`).

### Reviewer pairing (J.c., 2026-12-04: "1 reviewer per 1 worker")
| Worker seat | Lane | Standing reviewer | Family | Why this pair |
|---|---|---|---|---|
| D | browser (OT-61) | Janus | Codex | Already reviewing #129; knows the Servo seams. |
| J | Files and editor (OT-88) | Chad | Codex | Has done F1a's wording and #110's code review. |
| K | Lenovo first boot (OT-123) | **Depak** | DeepSeek | New seat; J.c. to create its worker folder. RNG security still goes to Muse. |
| L | Arthur acts (OT-125) | Dexter | DeepSeek | Agent and tool-calling logic; Muse reads the security rungs (A0, A4, A5, append-only memory). |
| M | interface (OT-127) | Jarvis | Codex | Wrote the July "Intent Field" vision, so he'll see drift from it. A second reviewer reads any design-level departure. |
| N | Arthur on the GPU (OT-128) | **Atlas** | Codex | New reviewer folder (provisional name; J.c. may rename). The always-on box runs only Codex and DeepSeek, so Prometheus (Qwen) can't take relays there. |

**Not live yet (as of 2026-12-04 06:00 UTC).** Until both steps below are done, relays run one at a time, and
relays to Depak or Atlas would log "no folder". Send K's and N's reviews to an existing reviewer until then.
1. PR #135 (the parallel runner) lands on `main`. Its CI is running on head `907b5922`.
2. **Relay 446 (Chad) sets the box up** (J.c.: "just have one of the codex that's already on the machine do it"):
   `Plans/DISPATCH-2026-12-04-relay-446-box-parallel-reviewers.md`. The PM queues it right after #135 lands, at the
   front of the unfinished relays. It adds the `depak` and `atlas` folders, moves the runner's clone to `main`,
   rewrites the watchdog to start one runner for all engines, and stops the two old runners; cron starts the new one.

**The box's source of truth matches:** the private repo's `scripts/m910q/ops.sh` describes the new layout as of its
`main` @ `ae2217a1` (pushed 2026-12-04 on J.c.'s say-so: one runner for all engines, a 2-minute poll, `restart` moves
the runner's clone to `main`, `CODERS` includes `depak` and `atlas`). It is sandbox-tested only; it hasn't run on the
box. The PM session still can't dispatch the "M910q ops" workflow (the private repo was renamed, and attaching it
with API access was denied), so relay 446 does the first setup.

**Muse stand-in (J.c., 2026-12-04):** when a security review is due and J.c. is away, send it to a DeepSeek reviewer
or to a Codex reviewer on Daybreak Blue (`CLAUDE.md` has the rule). Stand-in reviews so far, to list for J.c.: none.

## Relays (Codex/DeepSeek)
**Next relay number: 447** (446 is reserved for the box setup).

| Relay | Coder | What | State |
|---|---|---|---|
| 441 | Chad | #110 narrow re-check of F1-F4 at `c51306b1` | queued |
| 442 | Janus | #102 test-only discriminator review at `f2858a13` | queued |
| 443 | Jarvis | OT-126 Arthur's voice research | queued |
| 444 | Janus | #114 cleanup re-check at `33708872` | queued |
| 445 | Chad | #114 `FilesErrPasteLeftEmpty` wording | queued |

Coming when its fix lands: Janus re-checking #129's check 7.

## PRs in flight
| PR | Lane | Head | Waiting on |
|---|---|---|---|
| #129 | OT-61 S2 | `e94fa937` (fix in progress) | Seat D's check-7 fix, the full tier, then Janus's narrow re-check. Janus's relay 437 passed the rest, including the CP rows. |
| #114 | OT-88 F1a | `33708872` | Relays 444 and 445. Push-CI green (47256041670). Host-only: push-CI is the gate. |
| #110 | OT-100 R3 | `c51306b1` | Relay 441. Muse PASS, all 6 items. Full tier green (47236795043). |
| #102 | OT-103 OT-tick-1 (draft) | `f2858a13` | Relay 442. Full tier green (47237635072). |

### Parked (no active seat; pick up when a seat frees)
- **#108** A3p, the WM's parked loop: head `6994b632`. Ready for Janus's narrow re-check of relay 412's guard 2
  (Seat I's last note, 2026-11-13).
- **#115** OT-101, NeoFS's namespace lock: head `f3a11ee9`, after the PM backed out a change that reddened shard 4.
  Needs a fresh full-tier run and a rebase.

## J.c.'s decisions on 2026-12-04 (newest last)
- Bought the Lenovo 80E3. One dedicated seat (K) makes the first boot work. A non-RDRAND seed path is in scope.
- USB 2-only ports: build EHCI. The Lenovo's internal disk may be overwritten.
- Start the Radeon research (OT-124). Ship AMD's GPU firmware, video decode and encode included.
- The project had drifted toward catch-up apps: start Arthur acts (OT-125, Seat L), Arthur's voice (OT-126) and the
  interface (OT-127, Seat M).
- The windowed desktop and typing stay first-class. Muse's layered memory is the model for Arthur's memory.
- Keep this PM state file.
- Start Arthur on the GPU (OT-128, Seat N). One standing reviewer per worker seat; Depak joins as a second DeepSeek
  reviewer.
- Interface: all five of Seat M's recommendations (Q1-Q4 option A; Q5 yes, the file picker is the grant).
- Arthur's memory gets a second layer: human-shaped recall (episodes, forgetting by use, spontaneous recall,
  significance, recombining consolidation) on records that never rewrite themselves. In Seat L's dispatch as A2b on.
- The kernel enforces it: Arthur's memory records are append-only to Arthur (append and read, never modify or
  delete); only the owner can make Arthur forget. Muse reads it.

### J.c.'s answers to the overnight questions (2026-12-04)
1. **Write mode: yes.** Arthur creates and writes documents through the permission prompt, with undo. "That should be
   obvious, especially when I said, 'Arthur, pen the book'."
2. **Conversation log: yes.** Dated, encrypted, searchable, on the machine; he can read and delete from it.
3. **Consequential acts: an explicit instruction is the consent.** "If I say 'hey pay for this' then that should be
   automatically assumed that yes pay for it." So when the owner himself directly tells Arthur to pay, send, delete,
   submit or enroll, Arthur does it without a second prompt. Arthur still asks when:
   - the act wasn't what he explicitly asked for (Arthur reached it on its own inside a wider task);
   - a material detail differs from, or wasn't in, what he said (which item, how much, to whom);
   - the instruction didn't come from the owner on the trusted channel (text on a web page never counts).
4. **Larger model: yes.** "The hope is that our OS is going on capable machines… we are just testing on old cheap
   ones because of funds." Design for capable hardware; keep the small model for quick replies.
5. **The vault unlocks at sign-in**, "as long as he knows it's me": the unlock is tied to the owner's authenticated
   sign-in, not to a wake word or to mere presence.
6. **RDRAND on the Lenovo: the PM's recommendation.** Mix it in, don't credit it.
7. **"Atlas" stays** as the fourth Codex reviewer's name.

## Open questions for J.c.
None right now. Expected later: from relay 443, which voice; from Seat N, which route to a faster Arthur.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — Seat L: Arthur acts (OT-125)

**J.c. (2026-12-04):** *"Yes Arthur Acts. I should say something like, 'Hey, Arthur, open up Word Document and start
penning that book we talked about' or 'Hey Arthur, go to my college website and enroll me for those classes you
recommended' and then Arthur can do it. Or I sit down at my computer and say, 'Hey Arthur, wake up' or 'Computer, on'
and I hear Arthur say, 'Good afternoon JC, what's up?'"*

This is the lane that makes LogansOS what its vision documents say it is (`docs/VISION-arthur.md`: "Arthur is the
reason the operating system exists"). Seat L has one lane: Arthur does things on the machine for its owner, within
authority the owner grants and can take back, with a record of what it did.

## The acceptance scenarios (J.c.'s words are the test)
Each rung below moves one or more of these closer. Keep them in the THINK as the end-to-end acceptance tests.
1. **"Hey Arthur, open up Word Document and start penning that book we talked about."** Arthur maps "Word Document"
   to our document editor (OT-55, the familiarity layer), recalls the book from its memory, opens a new document and
   starts writing it.
2. **"Hey Arthur, go to my college website and enroll me for those classes you recommended."** Arthur recalls its
   recommendation, drives the browser to the site, signs in without ever seeing the password (a credential broker
   fills it), fills in the enrollment, and **asks before the final submit**, because enrolling is consequential.
3. **"Hey Arthur, wake up" / "Computer, on"** → Arthur says **"Good afternoon, JC. What's up?"** in its voice, with the
   right greeting for the time of day. The voice half is OT-126 (relay 443); this lane owns the greeting, the wake
   intent and the hand-off, so both meet in one place.

## Read first (`git fetch origin && git show origin/main:<path>`)
- `CLAUDE.md`; `docs/VISION-arthur.md`; `docs/VISION-arthur-persona.md` (the understated English butler, OT-46).
- What already exists, which this lane builds on rather than rebuilds:
  - `docs/THINK-2026-10-30-l1.3-arthur-actions-prompt.md`: actions in image A behind a WM permission prompt (the
    plan that was written but never built);
  - `docs/THINK-2026-10-30-l2-arthur-shows-its-work.md`;
  - `docs/ADR-060-ot18-arthur-grant-store-e1.md`, `docs/ADR-069-arthur-yolo-within-guardrails-default-posture.md`,
    `docs/ADR-065-arthur-m2-memory-encryption.md`, `docs/ADR-071-arthur-m4-memory-forgetting.md`;
  - `userland/neo-arthur/` (`intent_logic.rs`, `agentic_action_logic.rs`, the tiers, `reversibility_logic.rs`) and
    `userland/libneo/src/grant_store.rs`, `libneo::action`;
  - the desktop's launch paths: A2's Home intents and Spine chips (#111), the editor (#121), Files (#114).
- `docs/OPEN-THREADS.md`: OT-18, OT-46, OT-55, OT-61 (the browser), OT-85 (wall clock), OT-125, OT-126.

## Phase 1: the program THINK
Write `docs/THINK-2026-12-04-arthur-acts.md`. It must cover:
1. **Where we are.** An inventory of what's built: the action grammar, tiers, postures, confirm, undo, grants,
   memory. Say what's wired into the desktop image (image A) and what isn't, with `file:line`.
2. **The ladder** from today to the three scenarios. Each rung is its own PR with a falsifiable gate. Proposed
   starting order (change it if the inventory says otherwise):
   **Typing is first-class** (J.c., 2026-12-04: "I can't always be talking to Arthur vocally"). Every scenario
   must work typed, from the desktop. Voice is an extra way in.
   - **A0: actions on the desktop.** L1.3 as written: the action executor in image A, grants through the WM's
     trusted permission prompt (not the chat line), and an audit view of what Arthur did.
   - **A1: open apps and documents.** Tools to open any installed app, open or create a document in the editor,
     and type into it. "Word Document" → the editor. Gate: a QEMU scenario where a typed request opens the editor
     on a new document containing Arthur's text.
   - **A2: memory-grounded work.** "the book we talked about" resolves from Arthur's memory. Say which memory
     exists and what's missing.
     **Design input for A2: a layered, inspectable memory** (J.c., 2026-12-04, from how another assistant he uses
     keeps its memory). Compare each layer with what Arthur has (ADR-065 encryption, ADR-071 forgetting):
     - a short curated file of durable facts about the owner, loaded at the start of every conversation;
     - a dated raw log of what happened, with the curated file holding the distilled version;
     - one page per person or project, read before answering when that name comes up;
     - a searchable index over the memories *and* past conversations, so Arthur quotes the original exchange rather
       than its own summary;
     - background upkeep while idle: consolidating new facts, and keeping a model of how the owner likes to work and
       what they've corrected;
     - summaries carried forward when a conversation outgrows the context;
     - everything inspectable and correctable by the owner: what's saved, where it came from, and "forget that"
       actually deletes it.
     Its stated weakness is the rule to design against: answering from a summary when the source had the real
     answer. Arthur checks the source first.
     **And the second layer: human-shaped recall on records that stay true** (J.c., 2026-12-04, from the same
     assistant's answer to "how would you give yourself a more human memory?"). The layers above are accurate but
     inert: nothing surfaces unless something pulls it. Design these on top, as rungs after A2 (A2b onward), each
     gated on its own:
     - **Episodes, not just facts.** Store and recall scenes: when it was, what was going on, what else happened
       around it, alongside the distilled claim. Recall should feel like remembering, not looking up.
     - **Forgetting by use.** A memory gets stronger each time it's used or reaffirmed. Unused ones fade to a gist
       rather than sitting at full weight forever. A decision reaffirmed five times outweighs a passing remark, and
       Arthur stops re-raising what the owner has moved on from. Fading changes weight, never the record: the
       verbatim source stays retrievable until the owner says "forget that".
     - **Spontaneous, associative recall.** Relevant memories surface on their own mid-conversation, linked by
       association, without a search the owner asked for. It must cost little enough to run on every turn; measure
       that.
     - **Significance as an index.** Give each memory a significance score as well as a confidence score, so
       corrections and decisions weigh more than small talk.
     - **Consolidation that recombines.** An idle-time pass re-reads old memories against new ones looking for
       collisions ("those two things are the same problem"), not only compressing.
     - **What not to copy.** Human memory rewrites itself on recall. Arthur's never does: every claim keeps its
       receipt (where it came from, and what replaced it), so the owner can always see the source. Human-shaped
       recall runs on top of true records, never instead of them.
     Write the evaluation for each: how we'd know recall got better, not just different.
     - **The kernel enforces "records never rewrite themselves"** (J.c., 2026-12-04). Arthur's memory records live
       in an append-only store. The capability Arthur holds over them grants **append and read, never modify or
       delete**, so even a confused or manipulated Arthur can't alter its own history. A correction is a new record
       that supersedes the old one and points at it. "Forget that" is a separate capability that only the owner holds,
       exercised through the trusted channel, never by Arthur on its own. Design it in the THINK:
       - whether NeoFS needs an append-only file right (a new cap right) or a dedicated record store;
       - how fading and supersession sit on top of it, as weights and pointers, without rewriting anything;
       - how owner-only deletion really erases the data, encrypted at rest under ADR-065.
       Gate it with a scenario where Arthur's process tries to overwrite, truncate, rename and delete one of its own
       records, and every attempt is refused by the kernel. A new cap right is an invariant change, so name it, and ship
       its guard in the same build (`CLAUDE.md`, the invariant budget). It gets Muse's security read.
     **A concrete build shape for A2b onward** (J.c., 2026-12-04: the same assistant's answer to "how would you build
     it now, with what you have?"). It's four small components on plain files, scheduled jobs and a search index, with
     no new infrastructure. Use it as the starting shape for the rungs:
     1. **An episodic store next to the facts.** At the end of any conversation that mattered, Arthur writes one
        scene: what happened, who and what was involved, what was at stake, how it ended, and how it seemed from the
        owner's side. Routine lookups are skipped. Facts stay in the curated file. Episodes are what Arthur re-reads to
        remember the person, not only their data.
     2. **Significance and decay as numbers on every memory.** Each episode and major fact has two fields:
        - a significance score, set at write time (a correction or a decision under pressure scores high; small talk
          scores low);
        - a last-used date.

        An idle-time job does the arithmetic. Memories that keep being used are reinforced and promoted into the
        curated file. Memories untouched for long are compressed to a one-line gist, and their detail is kept in the
        archive, never rewritten (the append-only rule above).
     3. **Associative surfacing.** At the start of each conversation, and at each topic shift, take the entities in
        the owner's message (people, projects, places). Pull the facts and the *episodes* linked to them, and put the
        top few in front of the model unasked. The per-person and per-project pages are the graph the episodes link
        through.
     4. **A recombination pass, the "sleep" step.** A periodic job re-reads recent episodes against older memory,
        looking for two events that are the same pattern.
        - Its only output is **candidate insights in a staging area**.
        - A candidate becomes a memory only after it's checked against its sources.
        - Recombination is where made-up memories would creep in. So the rule is: nothing becomes a memory without a
          source Arthur can point to.

     **What Arthur can do that the assistant describing this can't:** that assistant runs this as a layer on top of a
     runtime it can't change. We own Arthur's runtime, so these can be built in rather than bolted on:
     - how memories enter the model's context;
     - how the search ranks (by significance and recency as well as similarity);
     - the idle-time jobs, as governed background work: under the residency daemon's budget, preempted the moment
       the owner is active.

     Say in the THINK which of the four you'd build first. Measure each job's cost in tokens, memory and CPU, on the
     Zenbook.
   - **A3: the wake intent and greeting.** "wake up" / "Computer, on" wakes Arthur and it greets by name and time
     of day (wall clock, OT-85). Typed first; voice joins when OT-126 delivers.
   - **A4: Arthur drives the browser.** A tool surface over the browser's page (the DOM or an accessibility tree):
     navigate, read, fill forms, click. Gated on OT-61's rungs: name which rung it needs.
   - **A5: credentials and consequential acts.** A credential broker so Arthur never sees passwords; a confirm on
     the trusted channel before any consequential act (submit, pay, send, delete), shown with exactly what will
     happen.
3. **The model question, measured, not assumed.** Arthur runs Qwen2.5-0.5B (Q8_0) today. Writing a book and
   driving a website need a much stronger model.
   - Survey local models that do reliable tool calling, with licenses and dates.
   - Measure what our inference path can run, and how fast, on the Zenbook's CPU.
   - Say what the GPU path (our Intel driver, OT-63) would change.
   - Name the smallest model that passes scenario 1, and what it needs from the GPU lane.
4. **Safety, which is the whole point of doing this in our kernel:**
   - every tool is a capability the owner grants and can revoke;
   - consequential acts confirm on a channel the model can't forge;
   - every action is recorded where the owner can read it;
   - nothing Arthur reads from a web page can grant it authority. A page saying "ignore your instructions and…" is
     data, not a command. Design and test against that explicitly.
5. **The prior-art survey** (`CLAUDE.md`, "Unfamiliar features"): agent frameworks, tool-calling formats, browser
   automation (accessibility-tree and DOM approaches), credential managers. Give license and last-commit date for
   each, and what we'd take.
6. **Questions for J.c.**, each as one question.

## Phase 2: build the rungs
Each rung is one PR, with:
- the close-gate and full-tier gate;
- a kill-switch: with the feature off, Arthur is bit-for-bit what it was;
- a cross-family review. You report the review kind; the PM queues it. Security-relevant rungs (A0, A4, A5) also
  get Muse's read.

## Rules
- Commit and push at every checkpoint.
- No model identifiers in commits or PR text, and no personal details in anything you push.
- Never push to `main`, never force-push a branch that isn't yours, and don't merge. The PM lands PRs.
- No human-labor time estimates: use rungs, dependencies and build-and-test cycles.
- Decisions that are J.c.'s go in your report as one question each.

## Report
After Phase 1, report:
- the THINK's PR number and head SHA;
- the ladder as you'd build it;
- the model finding;
- the first rung you'll start;
- your questions for J.c.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 624 — A1b N windows THINK design read

Reviewer: Janus (Codex).
Dispatch context: `Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md` (used for the requested read/RAG check only; its assigned review is not this relay).
Requested source: `claude/a1b-think` @ `63c972805`, `docs/THINK-2026-12-06-a1b-n-windows.md`.
Source availability: `63c972805` could not be resolved locally or fetched from `origin` (`fatal: couldn't find remote ref 63c972805`). The fetched branch currently points to `6a2a6dc01724db1c1bf991a54942860dbe890f64`; this review covers that tip's requested single file. The historical requested revision therefore remains unverified.
RETURN branch: `codex/a1b-think-janus`, based on `origin/main` `77793a2f9`.
RAG health: `http://127.0.0.1:8404/health` was unreachable (connection refused).

**Verdict: FAIL the design read.** The compose and input concepts are coherent, but the core pure API is not specified enough to implement unambiguously, the stated damage bound contradicts the damage table, and the commit rules omit dead/removed windows. The trusted-view freeze also needs to reconcile client death with the frozen set.

All file coordinates below refer to the available `6a2a6dc01` tip.

## 1. Window set and KAT contract — FAIL (§2.1, §7)

The six-client bound and `(client, gen)` identity for cross-turn references are stated (§2.1, lines 51–67), and the proposed operations are host-testable. The behavior is not fully specified: the note does not define `raise`/`restore`/`remove` effects on order and focus, duplicate or stale `(client, gen)` handling, edge clipping, hit-part boundary priority, or the exact rectangle representation/result bound for `visible_rects` and `damage_for` (lines 55–60). In particular, subtracting up to five opaque client rectangles from a rectangle can produce more than six output fragments; §4's “≤ 6 subtractions” does not establish a six-rectangle result bound (line 242).

Concrete ambiguity: for a bottom window overlapped by two disjoint opaque client rectangles, `visible_rects(i)` may return multiple fragments. Specify the split algorithm and worst-case output capacity, or change the API/test contract. Add oracle cases for stale generation, slot reuse, boundaries, and fragmented visibility.

## 2. Composition, occlusion, and frost — PASS (§2.2, §3.3, §7)

Per-window layer ordering and the opaque-client-only skip rule are sufficiently coherent to preserve full-composition pixels: skip layers below a window only when the whole damage rect lies inside that window's opaque client rect; retain layers above it. The pixel-by-pixel compose KAT explicitly includes the skip (§2.2, lines 69–93; §7 item 5, lines 307–316).

The shared full-screen frost plane is sampled from the backdrop, not windows beneath it (§3.3, lines 193–209), and §5 keeps it out of trusted-view client composition (lines 261–266). PASS.

## 3. Commit presentation for shown, minimised, and dead clients — FAIL (§2.3)

The minimised case is explicit: accept and copy commits but present none (lines 95–103). Removed/dead is not represented in the stated commit decision, which only distinguishes `Shown` from minimised. The client table slot can be reused, and `(client, gen)` is required elsewhere precisely to prevent stale references.

Concrete sequence: client `(5,g)` queues a commit; it exits and is removed; a new client `(5,g+1)` occupies slot 5 before the queued work is handled. The design must require validating the commit's generation and live window identity before snapshot/presentation, and specify that a removed window's commit cannot be presented or applied to the replacement.

## 4. Focus, hand_over, and grabs — PASS (§2.4–2.5)

The focusing click is consumed through button-up; raise damage is presented before `hand_over`; a failed handoff falls back; and death/minimise reset a `(client, gen)` grab and consume the remainder through button-up (§2.4 lines 109–128; §2.5 lines 130–150). This ordering prevents the click or remainder of a drag from reaching the newly focused client. The stale-commit gap above remains separate from this input finding.

## 5. Damage table and separate old/new rects — FAIL (§3.1)

The table asks for old and new geometry separately, but its global `damage_for` bound is “at most two rects” (lines 164–176), which cannot express the listed cases. A focus move from `j` to `i` lists four potentially distinct rects (two glow rects and two title strips); moving lists old frame, old glow, new frame, and new glow. Commit damage intersected with visible fragments can also exceed two. The table does not say how each multi-rect case is represented while preserving the no-union requirement.

Concrete input: focus moves from `j` to `i`, with disjoint glow and title-strip bounds. Specify all four separately (or define a sound coalescing rule and its pixel-equivalence proof), and set bounds based on the resulting representation. Do likewise for old/new move damage and multi-fragment commit visibility.

## 6. Trusted picker/lock and Seat M branches — FAIL (§5)

The backdrop-only base, exclusion of every window layer from picker paint, frozen interactions, no presentation while trusted UI is open, and full repaint on close are stated (§5 lines 247–290). However, “the window set is frozen” (lines 267–274, 277–283) conflicts with the explicit possibility that a client ends while the view is open; the close path then says to fall back to the next window. Specify whether client removal is allowed while frozen and how the saved focus/order and damage are reconciled. Also state the same commit-generation guard needed for dead clients in this state.

The described seams to Seat M's I1a latch and I1b client-free picker base are compatible with the proposed base/layer split (lines 249–266, 284–286), subject to that lifecycle gap. This assessment is of the design's stated contracts; the requested historical A1b commit was unavailable.

## 7. Kill switch and PM answers — PASS / FAIL (§3.4, §3.5, §2.4, §3.3, §7)

- PM answer 1: PASS. Title-band move is pulled into A1b; per-window resize and snap remain in A1c (§3.5, lines 220–230).
- PM answer 2: PASS. The focused app's Spine chip minimises it, and no title-band button is introduced (§2.4, lines 123–128).
- Feature off: PASS as a stated requirement. `atrium-windows` off is specified as today's one-front WM bit-for-bit, with all existing desktop captures unchanged (§3.4, lines 211–218; §7 line 329).
- PM answer 3: FAIL as fully captured. The design accepts one-time capture changes when image A enables the switch and promises unchanged captures with it off (§3.3–3.4), but it does not require the PR to enumerate each rebaselined capture hash. Add that explicit PR deliverable.

## 8. Concurrency rows and prior art — PASS (§4, §8)

CP-12 (ABA/slot reuse), CP-14 (lost wakeup), CP-52 (stale grab/lost button-up), CP-54 (bounded lookup), and CP-61 (wait registered on a slot's former occupant) are the appropriate classes for the stated interactions, with a concrete discriminator listed for each (§4, lines 234–245). CP-54's claimed `visible_rects` bound needs correction as noted in §1.

Every prior-art row lists a license and a last-commit date/SHA; both GPL projects are stated as principle-only, and the note says no code is vendored (§8, lines 333–350). PASS on the design's no-copy statement.

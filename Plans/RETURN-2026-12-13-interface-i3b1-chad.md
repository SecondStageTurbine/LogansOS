<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 890 — I3b-1 code review — FAIL

Reviewed `claude/ot127-i3b1-decode-counter` at exactly `41c80dc4777491a382470ea5a8f85fab94a0994f`,
range `025644103..41c80dc47`, stacked on I3b-0. Read the fetched standing dispatch and relay 890.
Compared against the cleared design at `832786935596204e280f13fb9aa9c357ec852633`.
Source references below mean the reviewed head; design references mean
`832786935:docs/THINK-2026-12-13-interface-i3b-presence-live.md`. RETURN branch starts at
`origin/main` (`aeeb9f885`). Only this RETURN is submitted.

The release blockers are incomplete phase instrumentation, a held light that can remain above waiting
after the measured rate reaches zero, and scenarios that do not discriminate the advertised behavior.

1. **PASS — record layout and compatibility.** `kernel/src/arch/x86_64/syscall.rs:9306` accepts exactly
   68 or 88 bytes, rejects other lengths with `EINVAL`, and validates precisely the selected output range.
   The old `ProcessSnapshotV1` definition and its layout assertions remain at `:597` and `:620`.
   `:9328` zero-fills the name before copying its bounded prefix; `:9332` fills every v1 field from the
   same snapshot sources as before; `:9344` uses the original v1 copying function for 68-byte requests.
   The 88-byte path changes only the version in the v1 prefix, then explicitly initializes `_align`,
   `decoded`, `infer_phase`, and `_pad` (`:9350`). Offsets 68/72/80/84 and total size 88 are asserted
   at `:658`. There is no implicit interior or tail padding: 68 + 4 + 8 + 4 + 4 covers all 88 bytes.
   `write_user` copies exactly the record size (`:1853`); no unwritten byte is exposed. Checked the
   corresponding library record and offsets at `userland/libneo/src/lib.rs:488` and `:507`.
   An existing valid 68-byte caller keeps its version, contents, authorization and errors.

2. **PASS — independent byte oracle; a flipped byte fails compilation.**
   `userland/libneo/src/inspect_v2_oracle.rs:39` and `:54` contain hand-laid 68/88-byte literals,
   including the differing version and the distinguishable little-endian counter bytes. They are not
   produced by an encoder. The const block at `:80` compares every byte with the actual `repr(C)`
   representations. The library includes it at `userland/libneo/src/lib.rs:529`; the kernel includes
   the same oracle against its own types at `kernel/src/arch/x86_64/syscall.rs:652`.
   I compiled isolated extractions of both actual record definitions with this oracle: both passed.
   Changing the v1 literal's first byte from 1 to 2, and separately v2's from 2 to 3, failed compilation
   for **both** definitions with the respective oracle assertion. This checks representation, not the
   syscall's runtime choice of values; the missing runtime off witness remains item 7.

3. **FAIL — token hooks are covered, but phase hooks and exit ownership are incomplete.**
   The atomics are feature-gated process fields (`kernel/src/sched/process.rs:538`), initialized to zero
   in both constructors (`:781`, `:817`). After initialization, the only direct stores/increments are
   `kernel/src/ai/progress.rs:38` and `:46`. Token increments cover inventory greedy (`syscall.rs:4814`),
   generic generation (`kernel/src/ai/generate.rs:85`), constrained (`syscall.rs:5402`) and masked
   (`:5600`, after successful output copy), including selected EOS tokens. Inventory prefill/decode
   transitions are at `:4774`/`:4778`; generic generation declares its re-prefill loop decode at
   `generate.rs:72`.

   **Concrete inputs/interleavings:**
   - Run a valid multi-token `SYS_GENERATE_CONSTRAINED` with progress enabled. Its loop at
     `syscall.rs:5375` increments decoded but never calls `progress::phase`; an inspector sees idle
     throughout. A valid `SYS_GENERATE_MASKED` has the same missing active phase (`:5577`).
   - In a process with two threads, A is in a long greedy decode; B issues `SYS_GENERATE` with an
     invalid model handle and otherwise valid arguments. B returns an error and unconditionally
     stores idle at `:1687`, overwriting A's phase. Thus the phase is not written only by the active
     generating thread. Serialization of the forward stack does not serialize this early error.
   - Kill A after it has stored decode. Terminate removes its process from `PROCESSES` and retains
     it in `DYING` (`process.rs:6453`). The protected inference arm unwinds, but the idle helper
     relooks up only `PROCESSES` (`progress.rs:39`; `process.rs:3081`), so its reset does nothing.
     The retained process object exits still carrying decode. This is a failure of the requested
     every-exit reset, not evidence of a stale phase being exposed after death: the public reader
     then fails or supplies the completed-process zero tail.

   The wrapper correctly reaches the reset after ordinary success and early returned errors, before
   its kill boundary exit (`syscall.rs:1683`, `:1695`). It needs ownership of the generating operation
   and a retained process reference for cleanup, rather than an unconditional registry lookup/store.
   Forward-only graph inference never sets a phase and bypasses this wrapper (`:4315`); it must not
   be advertised as having a reset on every inference-syscall exit.

   **Ordering itself passes.** Writes and reads are Relaxed (`progress.rs:40`, `:48`;
   `process.rs:4507`). Count is telemetry, publishes no other memory, and atomic coherence is enough
   for successive reads of one live process. Phase is advisory; the actual WM ignores it and uses
   only decoded (`userland/neo-init/src/desktop_session/presence.rs:97`). There is no correctness
   dependency on a consistent count/phase pair. Stronger ordering would not fix the ownership bugs,
   and Relaxed does not promise a one-frame freshness bound.

4. **PASS — authority unchanged; length and timing disclosure is real.**
   `syscall.rs:9318` uses exactly v1's `process_handle_lookup_pinned(..., INSPECT, true)`.
   The lookup uses the caller's handle table and requires a Process handle with both meta `USE`
   and semantic `INSPECT` (`:6927`); missing/wrong handles give `EBADF`, insufficient rights `EPERM`.
   This is not arbitrary-PID inspection or a special WM privilege: any holder of those rights can
   inspect that handle's target. Spawn's full process rights include INSPECT (`process.rs:301`).
   A holder can now infer whether and when generation starts, prefill duration, decoding throughput,
   pauses, completion, and cumulative generated length across that process's calls. Counts can include
   work whose output was truncated or later failed, not merely text returned to its caller. It cannot
   read token IDs, text, prompts or logits through these fields: the increment is one per selected
   token regardless of its value. Length/timing can nevertheless fingerprint known response choices
   or suggest content; this is not a confidentiality guarantee against such inference. The added
   telemetry is deliberately available to every existing INSPECT holder.

5. **FAIL to the literal “record and syscall unchanged from main” requirement; the cleared off-mode
   contract itself passes source inspection.** With `inference-progress` absent, the fields and all
   new inference-path hooks compile out (`process.rs:538`; `kernel/src/ai/mod.rs:127`;
   `syscall.rs:1686`, `:4774`, `:4815`, `:5404`, `:5605`; `generate.rs:74`, `:87`). The old v1
   record/path remains intact and `process.rs:4512` supplies `(0, 0)` for the new tail.
   However, the v2 record and size negotiation are unconditional (`syscall.rs:632`, `:9306`).
   **Concrete input:** a valid INSPECT handle and writable 88-byte output buffer on a feature-off
   kernel now succeed with version 2 and zero progress. At fetched main, `syscall.rs:9246` rejects
   that same request with `EINVAL`. This is an intentional ABI extension explicitly required by
   design lines 165–170, not a reason to remove off-mode v2 support. Reconcile the dispatch wording
   to “v1 unchanged; v2 returns a zero tail”; literal whole-syscall equivalence cannot hold as well.

6. **FAIL — measurement and zero-input equality pass; holding can defeat the measured-only rule.**
   The WM samples with its own `monotonic_ns`
   (`userland/neo-init/src/desktop_session/presence.rs:193`, `:219`) and computes count delta over elapsed nanoseconds in
   `userland/neo-atrium/src/presence.rs:431`, with saturation and backwards-input recovery.
   `wm_target` at `:380` takes the maximum of waiting (63) and rate brightness while working;
   it produces zero when not working, at Home or with Reduce Motion. `hold_target` at `:471`
   ignores small target changes. I ran `presence_progress_off_is_i3b0`
   (`userland/neo-atrium/src/presence_tests.rs:544`): it passes, comparing the actual held-target
   path against I3b-0's `advance` frame for frame over the sampled eight-frame input sequences.
   It is a spread sample, not the exhaustive enumeration suggested by its comment.

   **Concrete input:** remain working in the window view. Start with held waiting 63. Meter reads
   `(decoded, ns)` of `(0,0)`, `(2,250000000)`, `(5,1250000000)`, `(5,1500000000)` produce
   rates 0, 8, 3, 0. Raw targets are 63, 127, 78, 63. The hold adopts 127, then 78, then rejects
   the fall to 63 because 15 < HOLD_STEP 24. Continue reading 5 forever: the held target and
   settled light remain 78 indefinitely with rate zero. I reproduced this with the actual extracted
   meter/hold functions. This violates the paused-generation waiting requirement (design lines
   184–188). Treat loss of measured activity separately from rate jitter and test that transition.
   The WM also never reads `infer_phase` (`presence.rs:97`), so the design's phase-specific prefill
   behavior/logging is not implemented.

7. **FAIL — the scenarios are registered correctly, but are not sufficient discriminators.**
   Both use the same `desktop-presence-rate-boot-test` WM (`tools/xtask/src/main.rs:5123`, `:5132`).
   Only the on scenario enables the kernel counter (`kernel/Cargo.toml:1361`, `:1362`).
   `check_presence_rate` rejects a backwards counter, zero counter throughout, an unmeasured rise,
   and nonzero off telemetry (`xtask:17658`, `:17666`, `:17673`, `:17679`). Removing the increment
   from the exercised path is therefore caught when reads succeed.

   **Concrete missing-behavior inputs/mutations:**
   - Keep decoded growing but disconnect rate from brightness. For each answer log working frames
     with `level=63 lit_px=9`, first `decoded=0 per_s=0`, then `decoded=40 per_s=0` (second answer
     40 then 80), followed by the normal emblem-ended/rest lines. Both actual extracted checkers
     accept this trace. Neither a positive measured rate nor any level above waiting is required.
     The growth test merely requires one working sample greater than zero, not a within-turn delta.
   - Remove v2 handling on the off kernel so every read returns `EINVAL`. The WM's `.ok()` at
     `userland/neo-init/src/desktop_session/presence.rs:93` silently converts failure into rate zero
     at `:101`; its decoded log remains default zero. The off scenario can still pass. It never
     asserts successful v2 reads, `infer_phase`, `_align`, `_pad`, or before/after v1 byte equality.
     Changing only those unused tail fields likewise escapes the off checker. Its level <=63 check
     is not an end-to-end comparison of the I3b-0 sequence.
   - The new scenarios call only the light/rate checkers (`xtask:24724`); the inherited frame-pace
     and captured-light checks are restricted to `desktop_presence_boot` (`:24730`). Inserting
     `max_overslept_ms=500` into their rest lines is not rejected by these new checks.

   **The off scenario is not enough to replace `inspect_progress_off`.** The required standalone
   witness (design lines 167–170) generates at least four tokens, explicitly verifies successful
   zero-tail v2 reads, and compares v1 bytes around the generation. Add those assertions to the
   end-to-end scenario, or retain the named kernel boot test. Also require observed positive rate
   and above-waiting brightness on the on leg, plus a held-done/stopped-counter leg that exposes
   item 6. Existing base desktop checks remain, but they do not supply these missing assertions.

8. **FAIL — the three new tuning values are not stated as provisional.**
   `userland/neo-atrium/src/presence.rs:411`, `:413`, `:462` introduce RATE_WINDOW_NS=250 ms,
   RATE_STALE_NS=1 s, HOLD_STEP=24. Their comments explain their roles but never label these as
   first values awaiting measurement/tuning. **Concrete review input:** read these three definitions
   and their added documentation; none states that qualification. The older TOKENS_FULL comment
   at `:26` does so only for that different constant. Add the same explicit status and tuning basis
   for the new three. No existing oracle, contrast threshold, timeout or base-scenario assertion is
   weakened in this range; the inherited CP-14 change is already in the I3b-0 baseline, not newly
   introduced here. Missing coverage in the new scenarios is item 7, not a weakened old threshold.

9. **FAIL — sections exist, but the pitfall claims/discriminators do not cover the delivered slice.**
   The cleared design has a relevant prior-art table (lines 218–237): Apple glow (proprietary),
   llama.cpp timing (MIT), Linux process counters (GPL-2.0), all ideas only, with a check date and
   explicit missing commit-date qualifications. No new third-party code/dependency is introduced;
   the measurement and per-process observer principles fit this slice. Those are the design's
   survey statements, not an independent external provenance/date verification by this reviewer.

   CP-11/13/14/66 are explicitly mapped at design lines 140–147, and the implementation explains
   Relaxed telemetry at `kernel/src/ai/progress.rs:12`. The ordering argument holds, but the
   promised million-increment reader/writer host test is absent from this range, the phase-within-
   two-frames scenario cannot operate because phase is neither consumed nor logged, and the
   “every inference syscall” reset claim at `progress.rs:21` is false for item 3's kill/other routes.
   **Concrete counterexamples:** item 3's constrained-call/kill sequences, and item 7's overslept
   rest trace accepted by the new scenarios. The CP-66 design row also overstates dead-handle
   failure: `kernel/src/sched/process.rs:4562` can return a completed exit snapshot; a failed read
   supplies rate zero, not level zero (`presence.rs:101` then `:222`). Update the table to match
   actual liveness and observation behavior, and deliver its named discriminators. The relevant
   bank rules are `docs/concurrency-pitfalls.md:453`, `:584`, and its CP-65/66 index rows at `:111`.

Validation: `cargo test -p neo-atrium --lib --offline presence` at the reviewed head: 28 passed,
one preview ignored. `cargo check -p libneo --lib --offline` at the reviewed head passed.
`cargo test -p libneo --lib --offline` could not compile its host test because its allocation-error
handler conflicts with std; this was not a passing test. The isolated actual-record/oracle compiles,
four flipped-byte compile failures, extracted-checker acceptance traces and meter/hold reproduction
described above all ran. An additional libneo check on the RETURN baseline passed but is not evidence
for the reviewed change. `git diff --check 025644103 41c80dc47` passed. I did not run a kernel build,
QEMU, the full gate, visual capture or a performance measurement; no seat-reported run is claimed as
mine. Semantic search was unavailable; direct source reads used.

Cleanup: removed the relay's temporary review worktree, extracted probes and temporary metadata; cleaned and removed all build output created for this relay, including the separate baseline-check output; pruned worktrees. Pre-existing content left alone.

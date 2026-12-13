<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 905 — I3b-1 narrow re-check — OPEN

Reviewed exactly `1e36db079b64add9571419194526eb854eef6b7e` on
`claude/ot127-i3b1-decode-counter`, range `41c80dc47..1e36db079`. Read the fetched
standing dispatch and queue line 905. Did not re-review I3b-0's merged `c558e971e`.
Design references below mean `a405578db:docs/THINK-2026-12-13-interface-i3b-presence-live.md`.
PR-body references mean the committed draft at
`deecaadda:Plans/DRAFT-PR-2026-12-13-ot127-i3b1.md` on
`claude/ot127-i3b-pr-body`; this is a draft-body review, not verification of a published PR.
Other source references mean the reviewed code head. RETURN starts from
`origin/main` at `85d3fef65`; only this file is submitted.

The indefinite held-light failure is fixed. One bounded timing defect remains:
the meter can postpone its one-second stale deadline by treating an unchanged
sub-window count as new movement. Items 6 and 9 describe the same defect.

3. **CLOSED — packed phase ownership and syscall cleanup.**
   `kernel/src/sched/process.rs:540` puts owner and phase in one `AtomicU64`;
   `kernel/src/ai/progress.rs:49` packs them, and `:59` stores them together.
   `:69` clears with a compare-exchange loop only while the loaded owner equals
   the current thread. If A loads its phase, B replaces it, then A attempts its
   clear, the compare-exchange fails and A stops on B's owner: B's live phase
   survives. An early-error sibling that never owned the phase cannot clear it.
   `kernel/src/arch/x86_64/syscall.rs:1673` retains the entry process reference;
   `:1683` receives the arm's result and `:1691` clears through that reference
   before dropping it or taking the kill exit at `:1703`. Success, returned
   errors and cooperative cancellation converge there; deregistration does not
   defeat this clear. `kernel/Cargo.toml:503` makes progress imply inference-stack,
   so the unwrapped fallback at `syscall.rs:1707` cannot run with progress on.
   The three generate dispatch arms are wrapped at `:1363`, `:1373`, `:1383`;
   inventory inference is wrapped at `:4309`. Constrained decode now sets phase
   at `:5380`, masked decode at `:5587`; existing inventory transitions at
   `:4780`/`:4784` and generic decode at `kernel/src/ai/generate.rs:75` remain.
   The graph route at `syscall.rs:4320` never sets a phase, as design `:68`,
   draft body `:25`, and `progress.rs:25` say. Found no syscall exit retaining
   its own phase and no other-thread clear that can wipe a live owner. This is
   source validation, not a newly executed kernel kill test.

5. **CLOSED — precise off-mode contract.** Design `:165` and `:186`, and draft
   body `:33`, say v1 unchanged; v2 returns a zero tail. This matches
   `kernel/src/arch/x86_64/syscall.rs:9355` (original v1 writer), `:9358`
   (v2 progress), and `:9366`/`:9369` (explicit zero padding), together with
   the feature-off `(0, 0)` at `kernel/src/sched/process.rs:4515`.
   The intentional unconditional 88-byte ABI extension is no longer described
   as whole-syscall equivalence to old main. The WM's witness checks successful
   reads, every tail field and v1 equality at
   `userland/neo-init/src/desktop_session/presence.rs:115`; the off checker
   enforces these at `tools/xtask/src/main.rs:17716` and `:17724`.

6. **OPEN — quiet-window retention and zero-rate release work, but the stale
   clock is refreshed without fresh movement.**
   `userland/neo-atrium/src/presence.rs:452` compares the observed count with
   the last *measurement* count, not the previous observed count. Until the
   next measurement commits at `:466`, repeated identical observations take
   `:461` and refresh `moved_ns`. This violates the one-second no-movement
   deadline, including design `:154`'s explicit within-`RATE_STALE_NS` claim.

   **Concrete input, reproduced against the actual meter:** successive
   `(decoded, monotonic_ns)` observations
   `(0, 0), (2, 250000000), (3, 300000000), (3, 400000000),
   (3, 500000000), (3, 1300000000)` return `0, 8, 8, 8, 4, 4`.
   The last counter movement was at 300 ms; at 1300 ms the rate must be zero
   under the stated deadline, but it remains 4. The unchanged 400/500 ms reads
   falsely refresh movement. It expires at 1500 ms instead. Keep the previous
   observed count separately from the measurement baseline, and test a stop
   inside a measurement window. This is a bounded delay, not the old
   indefinite stuck target.

   The other requested parts close: `presence.rs:459` holds the last measured
   rate through quiet windows; `:480`/`:502` impose a time hold, with the
   documented immediate out/on/zero exceptions at `:501`. A zero measured
   rate immediately adopts waiting, and decay reaches it (`:396`). Starting
   without a measurement cannot raise the target above waiting (`:443`,
   `:380`); after generation stops it cannot remain above waiting indefinitely.
   The actual `(0, 8, 3, 0)` test at
   `userland/neo-atrium/src/presence_tests.rs:685` passes. Removing only
   `|| per_s == 0` makes that test fail at `:702` with held target 78 instead
   of 63. The stopped-counter composition test at `:715` also passes, but its
   final assertion at `:739` is after ten seconds and misses this deadline bug.

7. **CLOSED — independent scenario assertions; stated transition limit is acceptable.**
   `tools/xtask/src/main.rs:17716` checks read success, `:17719` v1 equality,
   `:17724` the off contract, `:17737` monotonicity, `:17746` an unmeasured
   rise, `:17754` an actual above-waiting measured light, `:17765` growth in
   each answer split on working edges (including repeated turn 0), `:17789`
   an active phase, and `:17795`/`:17800` a waiting/rate-zero/idle sample in
   each hold. The host test at `:33110` passes and separately breaks the
   requirements: read/equality/backwards/rise/brightness/flat answer, including
   repeated turn 0/no phase/no hold/stuck hold, and the off-mode requirements
   (`:33146` through `:33225`). Both scenarios now also invoke the inherited
   light and oversleep checks at `:24857` and `:24861`.
   Arthur's real-answer hold is at `userland/neo-arthur/src/main.rs:1499`.
   Accept the seat's stated limitation: a run already at waiting when its hold
   begins proves waiting during the hold, not a fall from above waiting. The
   latter transition is exercised by host tests `presence_tests.rs:685` and
   `:715`. Do not advertise the seat's scenario runs as proving that fall.
   The strict stale-deadline gap is item 6; it does not undo these added
   scenario discriminators. I did not execute the scenarios myself.

8. **CLOSED — all three constants explicitly provisional.**
   `userland/neo-atrium/src/presence.rs:410`, `:413`, and `:476` label
   `RATE_WINDOW_NS`, `RATE_STALE_NS` and `HOLD_NS` provisional and name measured
   rate as the tuning basis. Design `:167` and draft body `:39` repeat the
   values and status. The removed level-step hold is accurately identified.

9. **OPEN — disclosure and most pitfall corrections close; the CP-66 time
   bound still overstates the built meter.** Design `:151` drops the unbuilt
   million-increment test, `:152` describes the packed word and logged-only
   phase, `:153` describes the oversleep check, and `:154` acknowledges
   waiting rather than zero, completed-process inspection, and the missing
   live-light kill scenario. The ordering rationale is sound: separate
   telemetry atomics publish no payload, and the light uses only measured
   decoded deltas. The disclosure is present in design `:161` and draft body
   `:76`; token IDs/text are not exposed directly, but timing/length inference
   is disclosed. The ideas-only prior-art survey with licences and qualified
   dates remains at design `:241`; no new third-party code is introduced.

   **Concrete OPEN input:** item 6's six observations leave rate 4 at 1300 ms,
   one second after the last movement, contradicting design `:154`'s frozen
   counter bound. Fix that meter behavior and its test to close this row too.
   No additional blocking Arthur-death scenario is needed for this narrow
   re-check: failed reads reset the meter at
   `userland/neo-init/src/desktop_session/presence.rs:103`, stopped counters
   take the host-tested path, and the retained-reference owner clear is
   covered by item 3's source reasoning. A later integrated kill-with-light-on
   scenario would usefully check those pieces together, including phase idle;
   the existing inference-kill test is not claimed to observe the light/phase.
   Minor documentation note: `kernel/src/ai/progress.rs:15` still says phase
   picks the light's level, although the corrected design and WM do not.

10. **CLOSED — relay 890's passes 1, 2 and 4 still hold.** ABI definitions,
    offsets and hand-laid oracle are unchanged in this range:
    `kernel/src/arch/x86_64/syscall.rs:597`, `:632`, `:652`, `:658`;
    `userland/libneo/src/lib.rs:494`, `:507`, `:529`; and
    `userland/libneo/src/inspect_v2_oracle.rs:39`, `:53`, `:79`.
    The size-selected writer still initializes all bytes (`syscall.rs:9323`,
    `:9339`, `:9355`, `:9361`). Authorization still requires the caller's
    Process handle with USE and INSPECT (`:9329`, `:6938`); wrong/missing
    handles and insufficient rights retain EBADF/EPERM. Counter increments
    still reveal timing/length rather than token values (`progress.rs:87`).
    The library check compiles the oracle successfully. Prior flipped-byte
    results belong to relay 890; I did not rerun those mutations here.

Validation run at the reviewed head: `cargo test -p neo-atrium --lib --offline
presence` (31 passed, one preview ignored); `cargo test -p xtask --offline
presence_rate_follows_only_the_kernel_counter` (one passed, including its
negative traces); `cargo check -p libneo --lib --offline` (passed);
`git diff --check 41c80dc47 1e36db079` (passed). The temporary lost-rate-clause
mutation failed its intended test with 78 versus 63, then was restored.
A temporary focused test for item 6's exact observations failed with 4 versus
0, then was removed. No kernel build, QEMU, full gate, visual capture or
performance measurement was run. Seat-reported scenario behavior is not my
own execution evidence. Semantic search was unavailable; direct source reads used.

Cleanup: removed the relay's temporary review worktree and PR-query metadata, cleaned its build output, and pruned worktrees; no build output was created outside the worker folder; pre-existing content left alone.

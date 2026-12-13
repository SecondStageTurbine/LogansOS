<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 756: PR #115 stalled-kill report, round 5 (Jarvis)

**Verdict: CLOSED for this narrow re-check. A–E are closed.** Relay 740's timestamp, suppressed-event and starvation defects are addressed under the explicitly revised contract: a persistent stalled park receives a report; an observed stalled park that wakes unreported contributes to the count carried by the next report. Earlier items 4, 6 and 7 remain closed with their existing qualifications. The absence of a guest scenario with two simultaneous stalled threads is **acceptable, not a blocker** for this report-only change.

Reviewed `claude/ot101-entries-lock-rebased` at **`a4f506ad910728205b19b1a3c09a6ad23ba0bdc4`**, whose parent is `f7d4f318447f48c457b6e66f9535fe6c8e38e759`: exactly one commit, no rebase. All source line references below refer to that head. RETURN branch: `codex/pr115-stall-report-r5-jarvis`, based on the reviewed head.

Ran the requested fetch/show of `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`. That document names relays 579–581, not 756; as explicitly instructed, this queue line supplies the task, branch and RETURN filename. Followed the dispatch's docs-only requirement: no close gate or disk reclaim. Read the relay-740 RETURN on main and [Seat Q's latest reasoning/test table](https://github.com/SecondStageTurbine/LogansOS/pull/115#issuecomment-7471064612). RAG health at `127.0.0.1:8404` returned connection refused; used direct source reads and exact-symbol searches.

## A — CLOSED: the time belongs to the stabilized park

`kernel/src/sched/stalled_kill_logic.rs:66`, `:96`, `:106` take a clock; their readings are at `:74`, `:98`, `:107`. The production callback at `kernel/src/sched/scheduler.rs:1994` loads the live tick, not a captured pass timestamp. The only production decision call sites are:

- `observe`, `scheduler.rs:2130`: inside the owning scheduler guard acquired at `:2110`, operating on that scheduler's token slot at `:2112`; state is copied back before releasing the guard.
- `mark`, `scheduler.rs:2194`: inside the owning guard acquired at `:2182`, iterating its token table. Repeated marking does not restart a running clock.
- `woken`, `scheduler.rs:2039`: reached through `prepare_woken_thread` (`:3060`). For a timed token park, `wake_thread_token` takes the owning scheduler lock at `:2934`, removes the token at `:2935`, prepares at `:2937`, and publishes ready under the same guard. No wake/repark can intervene in that decision.

**Qualification to “every call site holds that lock”:** the common preparation helper is also called before locking by direct Box wakes (`scheduler.rs:2790`, `:2806`, `:2843`; `:2925` delegates). Those calls do not reach the `woken` decision for current reachable states: `stop_kill_deferred_clock` returns immediately for a zero clock at `:2035`. All constructors initialize it to zero (`kernel/src/sched/thread.rs:397`, `:467`, `:600`, `:686`); only the token-table marking/observation paths start it. A token-table thread can resume only through the token wake, which resets it before ready publication. The other token removal (`scheduler.rs:1391`, `:3031`) zombifies, and normally excludes holders (`:1397`, `:1652`, `:1666`). Direct Box wakes additionally have exclusive ownership. Thus every reachable nonzero-clock wake decision holds the required lock; it would be inaccurate to claim every preparation-helper invocation itself holds one. The signature does not mechanically enforce locking or prevent a future caller passing a stale-valued closure; the audited callers establish those properties.

`pass_tick` at `scheduler.rs:2089` is used only for the comparison and next-check store at `:2090`/`:2093`. It never stamps or ages a park or drives the report limiter.

Relay 740 interleaving A is eliminated: pass throttle reads 100; wake resets the old park at 101; H reparks; checker then locks H's scheduler. Its `observe` reads at least 101, not 100. At 1100 the new park is at most 999 ticks old and cannot report. If observation wins the lock before the wake, it describes the old park, which is legitimate. The committed host test (`tools/stalled-kill-logic-tests/src/tests.rs:128`) checks the analogous 100/120/150 sequence and threshold 1150; `:172` covers marking.

## B — CLOSED: suppressed completed parks are counted, with the narrower promise

`stalled_kill_logic.rs:107` identifies a nonzero, unreported clock at least a bound old, then `:108` clears clock and latch. `scheduler.rs:2040` atomically increments `STALLED_KILLS_SUPPRESSED`; `:2160` atomically swaps it to zero, and `:2162` prints the captured count. A reported park cannot also count at wake because its latch was set under the same lock. A short park contributes neither. Sticky lifetime accounting is not reset by wake.

For the old B schedule: A and B are observed at tick 1; A reports at 1001, closing the limiter until 1251. B wakes at 1100, unreported and 1099 ticks old, so it adds one before clearing. B may finish/free; that does not erase the global count. The next actual report prints one. An increment ordered before the swap belongs to that report; one ordered after remains for the following report. The atomic operations cannot lose an increment through a read/clear race. The test at `tools/stalled-kill-logic-tests/src/tests.rs:266` covers three suppressed wakes and the next report's count/reset.

The production bound is 1000 (`scheduler.rs:1971`) and the scenario uses 40 (`kernel/src/test_harness.rs:34976`); `stalled_kill_logic.rs:89` gives gaps 250 and 10 respectively. These give at most four report selections per bound-length half-open interval, and the scan permits at most one per pass. The generic helper floors other bounds, so this is a statement about the actual configured bounds, not a proof for arbitrary nonmultiples of four.

The module contract (`stalled_kill_logic.rs:19`), scheduler comment (`scheduler.rs:2070`), ParkMutex comment (`kernel/src/sync/park_mutex.rs:45`) and CP-114 (`docs/concurrency-pitfalls.md:4967`, `:4974`) now agree on the limit and replace the old per-park-line guarantee. Read “every one without a line is in a printed number” with its immediately preceding **next-report** condition: there is no independent flush deadline or promise of a line if no further report ever occurs. Likewise timing starts at first observation, not actual park entry. Those limits are explicit in the surrounding contract and acceptable for this requested scope; this closes B by the authorized counted-summary contract, not by claiming an owed-report queue exists.

## C — CLOSED: the segmented scan matches the flat model

`stalled_kill_logic.rs:90` advances to one past the selected position modulo the full table size. `segment` (`:117`) divides a rotation into the starting CPU's suffix, all intervening CPUs, then the starting CPU's prefix. `scheduler.rs:2096` uses `MAX_CPUS * TOKEN_PARKED_SLOTS`; `:2104` iterates exactly `0..=cpus`; `:2105` calls that same helper; `:2133` supplies the matching flat position `cpu * TOKEN_PARKED_SLOTS + slot`. Missing schedulers are skipped as empty table segments. The inner break at `:2148` and outer break at `:2152` enforce one report per pass. Cursor and limiter are saved at `:2156`; only the BSP reaper calls this checker (`:3424`).

**The mapping matches the real scan.** The test at `tools/stalled-kill-logic-tests/src/tests.rs:329` compares the concatenated segments with modular flat order for every cursor, and checks the single-CPU split. The real loop takes and releases one scheduler lock per segment, including reacquiring the initial CPU for its prefix; it does not hold two locks or restart each CPU at slot zero. No global snapshot is required: a continuously parked victim remains in its slot, and each report advances the cursor toward it. Once eligible, at most the finite number of other positions ahead can win before the scan reaches it. A winner that wakes/reparks behind the cursor cannot overtake that victim without the scan first crossing the victim. Wakes between segments can change other candidates but cannot move a victim that stays parked.

The recurring-earlier-holder test at `tests.rs:239` reports the persistent later victim once; the deliberately pinned-cursor control at `:253` starves it. Both pass. Independently reran the suite with its flat scan loop replaced in a temporary copy by `segment()` concatenation over two CPUs: all 11 tests pass, including both fairness/control cases. This checks ordering composition, not actual parallel execution or hardware locks.

## D — CLOSED: tests mount the kernel's actual decision file

`kernel/src/sched/mod.rs:32` declares `stalled_kill_logic`; `scheduler.rs:51` imports it and uses its three decisions and segment helper at the sites above. `tools/stalled-kill-logic-tests/src/lib.rs:7` mounts exactly `../../../kernel/src/sched/stalled_kill_logic.rs` using `#[path]`. The kernel adapter copies thread fields into/out of `ParkClock` (`scheduler.rs:2012`, `:2019`), maintains the sticky count, holds locks and prints; it does not duplicate the age, report eligibility, rate limit, reset or cursor decisions. The host model supplies storage/clock/output bookkeeping, not a second decision implementation.

## E — CLOSED: earlier closures retained; guest gap acceptable

- **Earlier item 4 stays closed for audited callers.** `scheduler.rs:2025` sets/increments the sticky mark only once; wake resets only park timing; `:2046` clears/decrements once at free (`kernel/src/sched/thread.rs:301`). Constructor initialization remains intact. The unrelated hold-count `saturating_sub` at `scheduler.rs:1960` still can conceal misuse; the earlier pre-initialization guard limitation is unchanged and is not being recast as checked accounting. Current ParkMutex and virtio hold ownership paths are unchanged by this commit.
- **Earlier item 6 stays closed.** The scenario file is unchanged from the reviewed parent: eight half-bound parks still assert the prior report baseline (`kernel/src/test_harness.rs:35076`, `:35099`), and two separate long parks assert their cumulative counts after each (`:35139`, `:35141`). The prior wake-reset-removal discriminator evidence remains applicable; this round independently passes the same-module host progress and two-stall tests (`tests.rs:93`, `:106`). No new guest or reset-removal run is claimed here.
- **Earlier item 7 stays closed.** CP-114 retains the scoped common-interface/virtio deadline/cancellation limitation and explicitly acknowledges AHCI/NVMe bounded waits (`docs/concurrency-pitfalls.md:4954`, `:4956`); the underlying driver files did not change in this commit.
- **No two-stalled-thread guest scenario: acceptable, not a blocker.** Unlike relay 740, the multi-victim failures now have executable tests against the production decisions, a starvation control, a verified scan mapping and a source audit of lock/atomic integration. That is sufficient for this narrow diagnostic change. Actual SMP timing, IRQ/context-switch behavior and the process-anchored late-park guest path remain coverage limits. Seat Q reports guest passes on the reviewed SHA; its close-gate result is on a different rebased SHA and is not treated as validation of this exact head here.

## Executed validation

- `cargo test -p stalled-kill-logic-tests`: **11 passed, 0 failed**; doc tests also passed.
- Temporary segmented-model variant, compiled with `rustc --edition=2024 --test`: **11 passed, 0 failed**. Files remain under `/tmp/jarvis-r756`; no tracked test or implementation edits.
- From `kernel/`, `cargo check -Zjson-target-spec --features neo-test-phase3-virtio-blk-abandoned-io-no-leak`: **passed**, 13 compiler warnings plus profile-package warnings.
- `git diff f7d4f3184 a4f506ad9 --check`: **passed**; verified exact parent and one-commit range.
- QEMU is unavailable here. No independent guest run, full close gate, CI, or actual SMP stress run is claimed.

No open item or remaining concrete failing interleaving was found within A–E and the stated contract. RETURN only; no implementation changes.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 688: first cross-family review of #115 (Jarvis)

**Verdict: FAIL against the requested checks.** The parking protocol and rebased CP-113 fix pass source review, including an executed negative control against the actual pre-fix throttle. The universal acquisition-context claim is false: a test path takes `drain` under `metadata`, and the installer syscall reaches the locks with IF=0. The stronger holder-kill guarantee also fails on the explicitly recorded, inherited virtio completion hazard. These are distinguished below; the virtio defect is not a new driver regression.

Reviewed `origin/claude/ot101-entries-lock-rebased` at **`bc20a33d854fecc1a15e4c2e45292214f9bcdb3f`**, five commits over **`d99720b60`**, 16 files, +957/-31. I did not review the PR's stale `f3a11ee99` head as the implementation. Read `Plans/DISPATCH-2026-11-12-seat-e-ot101-entries-lock.md`, the PR body/acquisition inventory/CP table, and the bank's CP-1, CP-14, CP-16, CP-30, CP-63, CP-82, CP-113 and CP-114 entries. All implementation line numbers below refer to **bc20a33d8**. RETURN branch: `codex/pr115-review-jarvis`, based on fetched main `7f5663541`.

## Findings and concrete executions

### F1 — P2: `drain` can park while its caller holds the `metadata` spin lock

`kernel/src/fs/neofs/inode.rs:1404` takes `entries`; `:1406` takes `metadata`; **`:1414` calls `cache.drain_all()` without releasing `metadata`**. That reaches the new parking acquire at `kernel/src/fs/neofs/cache.rs:527`. The function is `debug_inject_gc_before_superblock`, gated by `neo-test-phase3-neofs-3c`. This contradicts the no-spinning-lock precondition in `kernel/src/sync/park_mutex.rs:10` and the PR's universal acquisition claim. The new parking scenario itself enables this GC feature (`kernel/Cargo.toml:2232`).

Concrete interleaving: the writeback worker acquires `drain` (`cache.rs:635`) and waits for a device completion. The GC injection thread acquires `entries`, then `metadata`, then parks behind that worker at `drain_all`. A third thread asking for the mount generation (`inode.rs:374`, exposed by `fs/mod.rs:1883`) spins on `metadata` for the entire device wait, plus the injection thread's eventual drain. Thus the long spin-lock hold survives despite converting the other two locks. This is a context/CP-63 failure, not an ABBA claim. The call shape was inherited; making `drain` a `ParkMutex` newly subjects it to that primitive's stated precondition.

Release `metadata` before entering the drain, then take it for the GC state update (or supply a separately justified protocol). Correct the inventory to include this exception. The existing quiescent-GC helper already drains before taking `metadata` (`inode.rs:1393`, `:1395`).

### F2 — P2: the installer is a production IF=0 acquisition path

SYSCALL masks IF (`kernel/src/arch/x86_64/syscall.rs:725`); neither entry stub enables it before dispatch. `SYS_INSTALL_RUN` dispatches directly at `:1516`, and `sys_install_run_impl` calls `installer_ui::run` at **`:10507`**, without `vfs_body_if_on`. That calls `installer::install` at `kernel/src/installer_ui.rs:183`; `kernel/src/installer.rs:547` runs the install without an IF-on wrapper.

Its W4/W5 calls are `installer.rs:818` (`grow`), `:819`/`:845` (`sync`), `:832` (`create_directory`), and `:837` (`create_file_from_bytes`). These reach `entries` at `inode.rs:760`, `:1093`, `:698`, `:510`, respectively; sync reaches `drain` at `cache.rs:527`, and an over-threshold mutation reaches `:560`. With USB persistence, direct large-write I/O also reaches `:915`. Driver-local IF-on windows restore their caller's IF; they do not make the surrounding installer IF-on (`drivers/block/virtio_blk.rs:803`).

Concrete interleaving: an installer has staged files on its W5 mount; its writeback worker owns `drain` and is awaiting completion. The installer, still in `SYS_INSTALL_RUN` with IF=0, calls `fs.sync()`, acquires `entries` at `inode.rs:1093`, and contends/parks on `drain` at `cache.rs:527`. The ParkMutex park protocol can still switch safely, but this execution disproves the requested IF-enabled acquisition condition. No lost wakeup is inferred from IF=0 alone. The caller's IF discipline is inherited, and was missed by the PR's “installer” classification.

Wrap the synchronous installer work in an appropriate IF-on body after user/handle validation, or revise and justify the lock's actual context contract. Separately, the deliberate `neo-test-vfs-syscall-if-off-control` reaches file-body acquisitions at IF=0 (`syscall.rs:7548`); that is a test control, not another production finding.

### F3 — P1 residual, pre-existing: protecting waiters does not protect holders parked for I/O

`kernel/src/sync/park_mutex.rs:165` sets `park_owns_state` only in `lock_slow`; **`:205` clears it immediately after acquisition**. The fast path (`:129`) never sets it. The guard contains no ownership marker and its `Drop` only unlocks (`:248`). Therefore the marker protects a mutex waiter, including a thread holding `entries` while waiting for `drain`, but does not cover the subsequent device-completion park while holding either mutex.

Concrete interleaving: A acquires `entries` at `inode.rs:428` and misses the cache while loading a non-root parent (`:429`, `:1142`; `cache.rs:260`). A acquires the device `io_gate` (`drivers/block/virtio_blk.rs:803`) and token-parks at **`:914`** with `park_owns_state=false`. B force-terminates A's process. The token scan accepts A because `kill_protected` is false (`sched/scheduler.rs:1396`, `:1651`) and zombifies it (`:2709`). Reaping discards its stack bytes (`sched/thread.rs:269`), so neither guard's `Drop` runs. The late completion finds a gone/stale token; `entries` and `io_gate` remain held. A later entries waiter parks forever, retaining its caller-owned state; a later device submitter yields forever at the gate. A killed foreground drainer similarly strands `drain` (`cache.rs:527`, `:1288`).

This fails requested check (5), even though direct ParkMutex waiters are protected. The driver park, raw-stack-reap policy, and existing NeoFS lock ownership across that park are inherited; I am not attributing their origin to OT-101. Commit `41b88ab78` and CP-114 explicitly leave this seam open. “The holder always finishes” (`park_mutex.rs:31`) is consequently not a valid unconditional premise. An ownership-aware completion/teardown design and a kill-then-next-request discriminator are still required for the stronger guarantee; merely changing the abandonment scenario's expected zombification would not prove cleanup.

## Requested checks

| Check | Result | Evidence / qualification |
|---|---|---|
| 1. Check/park wake race, waiter lifetime, unlock semantics | **PASS, source review** | Shared waiter guard and release-on-switch; generation-qualified scheduler tokens; wake-one competition, not ownership handoff. Detailed proof below. |
| 2. Every acquisition in a permitted context | **FAIL** | F1: `metadata` held at `inode.rs:1414`; F2: installer IF=0 call chain. No direct IRQ acquisition, acquisition under `root`, cache `inner`, or `MOUNTS`, or separate preemption-disable region found in the audited paths. The test IF-off control is an explicit additional exception. |
| 3. Acyclic order across the five locks | **PASS, source review** | Order below includes the omitted test-only `metadata -> drain` edge. Acyclicity does not make F1's sleep-under-spin-lock safe. |
| 4. Throttle releases entries; every pass uses `pass_locked`; pre-fix guard fails | **PASS** | `inode.rs:1068`; `cache.rs:560`, `:561`, `:652`. Executed actual pre-fix negative control failed with the expected caller list. |
| 5. Kill while waiting or holding leaves usable locks and leaks nothing | **FAIL overall; waiter-only protection passes source review** | F3. Direct mutex waiters are skipped by kill scans, then resume and drop state normally if their holder survives. Holder completion parks remain exposed. The observer is not an executed kill/cleanup test. |
| 6. Virtio completion unchanged and leak inherited | **PASS** | Identical full-file blob IDs on base and reviewed head; see below. This does not change check (5)'s result. |
| 7. Kill-switch / feature-off claim | **PASS under dispatch's correctness-fix exception** | PR explicitly says no production switch. Test-feature off is not main bit-for-bit: locks, thread layout, kill predicate and scheduler availability still change. No production feature-off equivalence is promised. |
| 8. Coverage excludes a throttling writer across a flip | **CONFIRMED GAP** | Both flip scenarios omit `neofs-cache-evict`; the new parking scenario enables eviction but omits `usb-persistence`. The source guard closes the recorded bypass, not the runtime coverage gap. |

### ParkMutex wake and lifetime proof

The failed initial CAS is only a hint. A waiter disables interrupts, takes the waiter queue guard, then checks again (`park_mutex.rs:168`, `:169`, `:170`). If unlock won first, that check can acquire. If it still observes a holder, `try_block_current_with_token_and_guard` obtains the scheduler lock, installs the thread in a token slot and publishes that token in the guarded queue (`sched/scheduler.rs:2392`, `:2427`, `:2428`). Both guards are released by the context-switch shim on the new stack (`:2438`, `:2447`). Unlock cannot enter the check-to-install interval, because it must take the same queue guard (`park_mutex.rs:214`). A fast-path barger can win the cleared atomic, but its eventual unlock supplies another wake; the awakened loser rechecks/requeues.

The mutex stores tokens, not pointers into waiter stacks. Tokens carry CPU/slot/generation; a reused slot increments its 64-bit generation (`sched/scheduler.rs:1361`), and taking by token checks that generation before extracting the Box (`:1377`, `:1381`, `:1384`). Empty slots return Gone; mismatches return Stale. `wake_thread_token` performs that lookup under the owning scheduler lock (`:2612`). Thus an old mutex token does not dereference a freed waiter or wake a replacement slot occupant (subject to the existing practically unreachable 64-bit wrap assumption).

Unlock releases the atomic and pops under the queue lock (`park_mutex.rs:215`, `:216`), drops that lock, and wakes the first live token (`:223`), skipping Gone/Stale (`:226`). This agrees with the documented competitive wake-one policy (`:26`), not a reserved handoff or FIFO acquisition guarantee. Its “free lock never leaves a waiter parked” sentence describes a pending wake opportunity, not a guarantee that all waiters are runnable whenever `locked=false`, nor freedom from starvation. Full-table and already-killed-thread retries install no queue entry (`sched/scheduler.rs:2395`, `:2400`); the caller drops its guard and yields (`park_mutex.rs:187`, `:202`).

### Complete entries acquisition inventory

Locations are `kernel/src/fs/neofs/inode.rs` unless otherwise stated. “IF-on” below refers to normal file syscall wrappers, boot or kthread context; installer and control exceptions are F2. `pause_worker` returns a counter-owning guard, not a held `inner` spin lock (`cache.rs:706`).

| Acquirer | Context | Device wait while entries held? |
|---|---|---|
| `:289` `switch_read_only` | Persistence switch, thread context; `fs/mod.rs:1374` clones/drops `PERSIST_MOUNT` before calling | Yes: final drain/flip |
| `:384` `resolve_path` | File lookup/current-generation validation, boot | No: clone's temporary guard ends before `:391` reads |
| `:428` `create_regular` | File-create syscall, scenario kthread | Yes: parent-chain cache miss |
| `:510` `create_file_from_bytes` | Large-write API/installer | Yes: parent chain, direct data/pointer writes/flush; installer IF exception |
| `:698` `create_directory` | Installer | Yes: parent chain; installer IF exception |
| `:760` `grow` | Installer | May wait during publish/cache merging; installer IF exception |
| `:949` `debug_cold_cache`; `:961` `debug_drain_all` | Scenario threads | Yes: drain |
| `:1093` `fsync_regular` | File fsync, installer sync | Yes: drain; installer IF exception |
| `:1175` `commit_child_update` | File write/truncate/replace | Yes: parent/current-child reads |
| `:1338` `debug_hold_entries_yielding` | Scenario holder thread | Explicit IF-on yield window at `:1341` |
| `:1392` `debug_run_quiescent_gc` | Scenario thread | Yes: drain, raw GC reads |
| `:1404` `debug_inject_gc_before_superblock` | Scenario thread | Yes: drain under `metadata` (F1), raw GC reads |
| `:1474` `debug_inject_create_before_superblock`; `:1529` `debug_inject_overwrite_before_superblock` | Scenario threads | Cache reads/partial merges can wait |
| `:2180` root `readdir_at` | File readdir | No: clone one in-memory entry |
| `inode/dir_ops.rs:100`, `:106` `after_reads` | F0 mkdir/unlink/rename/stat, scenarios | Reads remain outside entries; post-read commit keeps pinned superblocks and 8-try EAGAIN protocol |

Normal syscall IF-on evidence: `arch/x86_64/syscall.rs:7485` (open), `:7598` (read), `:7696` (readdir), `:7879` (write), `:7986` (fsync), `:7999` (truncate), `:8072` (replace), `:8158`/`:8178`/`:8223`/`:8257` (F0), via `:7543`. Inode-local `record`/`inode_block` guards are snapshot temporaries released before state calls (`inode.rs:2174`, `:2203`, `:2216`, `:2220`; fsync's condition ends before `:2122`). Boot enables interrupts before filesystem/scenario work (`main.rs:688`, `:1052`). No direct IRQ entry into these acquisitions was found; block IRQ completion touches driver state instead.

### Complete drain acquisition inventory

All locations are `kernel/src/fs/neofs/cache.rs`.

| Acquirer | Context / locks already held |
|---|---|
| `:527` `drain_all` | Fsync/debug/installer/worker-stop; may hold entries; F1 additionally holds metadata |
| `:560` `drain_while_over_throttle` | Mutating thread before its namespace lock; installer IF exception possible |
| `:586` `shutdown_drain` | Shutdown kthread (`acpi/shutdown.rs:210`); mount table snapshot released first (`fs/mod.rs:870`, `:880`) |
| `:635` `drain_worker_cycle` (`try_lock`) | Writeback kthread; preceding `inner` scope ends at `:633` |
| `:685` `debug_drain_to_barrier` | Scenario thread; pause guard owns a counter, not inner |
| `:845` `lose_to_failure` | Writeback kthread after the failing cycle returned/dropped drain (`:812`, `:815`) |
| `:859` `lose_by_user` | Switch thread under entries (`inode.rs:289`) |
| `:915` `with_io` (`usb-persistence` + large write) | Large-write thread under entries; metadata run-allocation temporary ends at `inode.rs:525` |

`MOUNTS` is released before lookup/create (`fs/mod.rs:1168`, `:1179`, `:1181`, `:1183`), before debug helper calls (`:1693`), and before shutdown (`:877`). No entries/drain acquisition under `root` or cache `inner` was found. The worker's idle park transfers/releases `inner` but acquires neither mutex (`cache.rs:721`, `:727`). No explicit preemption-disable region beyond the IF-off paths identified above was found around an acquisition; the mutex's own short IF-off waiter protocol is intentional.

### Actual lock order (CP-1)

The held-lock graph is acyclic. One valid topological order including test paths is **entries -> metadata -> root -> drain -> inner**; root is a leaf here and need not be ordered relative to drain/inner. This is an ordering of acquisitions, not a claim that all five are held together.

| Held-lock edge | Establishing file:line(s) |
|---|---|
| entries -> metadata | `inode.rs:760`, `:761`; also `:428` -> reservation at `:436`/`:1592`, and root commit at `:1740` |
| entries -> root | `inode.rs:428`, `:429` -> `:1125` -> `:378`; root publication at `:1751` |
| metadata -> root | `inode.rs:1740` remains live when `:1751` takes root |
| entries -> drain | `inode.rs:1093`, `:1094` -> `cache.rs:527`; switch at `inode.rs:289`, `:290` -> `cache.rs:859`; large write at `inode.rs:510`, `:535`, `:653` -> `cache.rs:915` |
| metadata -> drain (test-only, F1) | `inode.rs:1406`, `:1414` -> `cache.rs:527` |
| entries -> inner | `inode.rs:949`, `:951` -> `cache.rs:473`; mutation staging also reaches `cache.rs:337` under entries |
| metadata -> inner | `inode.rs:1740`, `:1746` -> `:1852` -> `:3608` -> `cache.rs:337` |
| drain -> inner | `cache.rs:527`, `:528` -> `:661` -> `:1240`; user-flip path `:859`, `:866`; failure reporting `:889` -> `:612` |

`pause_worker` takes/drops inner before returning (`cache.rs:706`); its lifetime is not an inner -> entries/drain edge. `root_snapshot` drops root before any subsequent read (`inode.rs:378`), and the old-root clone at `:1761` drops its guard before `:1762` reserves blocks. No reverse edge from inner/drain/root to metadata or entries was found. The PR's abbreviated order omits metadata -> drain in the GC injection path. ParkMutex additionally introduces waiter-queue -> scheduler on park, releasing both on switch; unlock wakes after dropping the waiter guard (CP-16).

## Throttle, persistence, switch, and coverage

`throttle_dirty` takes no entries lock (`inode.rs:1068`). Mutation calls precede both namespace acquisition and writeback pause, e.g. `:426` before `:427`/`:428` and `inode/dir_ops.rs:134` before `:135`/`:136`. Its drain pauses the worker, bounds each pass to 64 steps, and takes drain before `pass_locked` (`cache.rs:551`, `:560`, `:561`). `pass_locked` checks loss after acquisition (`:657`), invokes the sole raw `drain_pass` call (`:661`), and latches errors under that same hold (`:669`). Worker, fsync, throttle, shutdown, barrier debug and user-flip passes all route through it. Direct large-write chunks/flushes use `with_io` (`:915`, `:917`, `:922`). CP-113's post-flip rule is preserved by this source structure.

The commit-logic/barrier code itself is unchanged: drain still orders non-superblock data, flush, superblock, then durability flush (`cache.rs:1239`, `:1271`, `:1288`); dirty clearing revalidates role and bytes (`:1299`). The PR's CP-82 row conflates writeback ordering with the bank's actual CP-82 (blocking lazy `Once` initialization). No new Once initializer is introduced; changing the stop threshold does not replace the shared barrier algorithm. F0's after-read version validation, pinned-superblock setup and retry limit remain intact (`inode/dir_ops.rs:50`, `:100`, `:106`, `:107`; `inode.rs:362`). I did not rerun F0's QEMU scenarios.

The full `kernel/src/drivers/block/virtio_blk.rs` blob is **`a04713780b8bb5318b3564ac71ec9ed3bacebc90`** at both d99720b60 and bc20a33d8; `git diff` for that path is empty. This verifies `41b88ab78`'s reverted-marker claim more strongly than comparing only the park hunk. The inherited abandonment scenario kills/reaps and checks DMA/token cleanup (`test_harness.rs:34682`, `:34704`, `:34730`), then exits (`:34752`); it submits no next I/O and cannot detect the leaked gate. CP-114 records that limitation (`docs/concurrency-pitfalls.md:4931`).

The PR explicitly chooses **no production kill-switch**, permitted by the dispatch for an existing correctness defect. Disabling `neo-test-phase3-neofs-entries-park` removes only the scenario/hooks, not ParkMutex or scheduler/thread changes (`sync/mod.rs:9`, `inode.rs:132`, `cache.rs:170`, `sched/thread.rs:177`). The runtime spin control is a test falsifier, not a feature-off bit-identical product build.

The two flip features (`kernel/Cargo.toml:2480`, `:2481`) include USB persistence and large writes, but not eviction. A transitive feature-closure check confirms `neofs-cache-evict` absent; dirty throttling is consequently disabled (`cache.rs:58`, `:699`). Conversely, the entries-park feature (`Cargo.toml:2227`) enables eviction but not USB persistence. Its observer asks `kill_protected` about a parked token (`test_harness.rs:35800`); it does not kill a process or verify guard/Arc reclamation. The held-read/held-throttle tests also do not force the precise unlock-between-check-and-park race, token reuse, table exhaustion, or a killed holder. A healthy-device throttling writer held across both user and failure flips, with writes/flushes-after-flip counted, remains missing. The textual guard detects the recorded direct-call defect but is not a parser or runtime race proof.

## Executed validation and limits

- `cargo test -p neofs-commit-logic-tests`: **12 passed**, including crash/barrier/deferred-reuse checks and the new source guard; 41.26 seconds.
- Actual pre-fix negative control: temporarily substituted only `kernel/src/fs/neofs/cache.rs` from `41b88ab78` in the detached review worktree and ran the current `every_drain_pass_goes_through_pass_locked` test. **Failed as required**, exit 101 at `tools/neofs-commit-logic-tests/src/tests.rs:411`: actual callers `["drain_while_over_throttle", "pass_locked"]`, expected `["pass_locked"]`. Restored bc20a33d8 in a `finally` block; reran guard: **passed**. Review worktree has no tracked changes afterward.
- From `kernel/`: `cargo check -Zjson-target-spec --features neo-test-phase3-neofs-entries-park,usb-persistence`: **passed**, with 35 warnings; this was a compile check, not clippy or a scenario execution.
- Compared virtio file blob identities and ran `git diff --check`: **passed**.
- Local RAG health endpoint refused connection; source discovery used direct reads/exact-symbol searches. No implementation files changed on the RETURN branch. No QEMU, four-shard full-alone gate or author close-gate was rerun, and no green gate is asserted for bc20a33d8 by this review.

**Return to Seat Q / PM:** correct the two acquisition-context exceptions and their inventory, retain the proven CP-113 fix/negative guard, and treat holder-kill cleanup as the explicitly inherited open prerequisite rather than claiming all ParkMutex owners survive termination. The dispatch's narrower waiting-lock repair has good source evidence; the relay's unconditional context and no-leak holder guarantees are not established.

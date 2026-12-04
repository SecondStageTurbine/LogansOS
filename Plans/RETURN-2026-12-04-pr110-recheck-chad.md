<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 441, Chad, #110 OT-100 R3 narrow re-check

**Verdict: PASS.** Relay 411's F1–F4 are fixed at
`c51306b13ae020323070f25bdf48937fd407d79e` on
`claude/ot100-r3-area-mount`. Reviewed the two-commit fix range
`a72bf825^..c51306b1`, against the earlier findings in
`Plans/RETURN-2026-11-12-pr110-review-chad.md`.

Dispatch: Section 441 of
`Plans/DISPATCH-2026-12-04-relays-441-442-pr110-pr102.md`.
Return branch: `codex/pr110-recheck-chad`, based on the reviewed head.
All source line references below are at that head.

## F1 — PASS: the loss transition and every drain serialize

`kernel/src/fs/neofs/cache.rs:514` takes `drain` before the foreground
`pass_locked`; the worker does the same with `try_lock` at `:595`, then calls
the same helper at `:598`. Shutdown uses it under `drain` at `:546`; the
test-only barrier drain does too at `:645`. The raw `drain_pass` has just one
caller, `pass_locked` at `:621`. Its loss check is now inside the locked
region, at `:618`, before any device write or flush. That covers superblocks:
the shared pass submits blocks at `:1246`, including the superblock role
handled at `:1248`, and flushes at `:1231`.

The failure transition takes `drain` at `:805`; errors inside a pass latch
loss before releasing it at `:630`. The user's switch takes the namespace
`entries` lock at `kernel/src/fs/neofs/inode.rs:260`, then pauses the worker
and takes `drain` at `cache.rs:818` and `:819`. Its final drain and loss
transition (`:821`, `:836`) share that single hold. The sole loss CAS is
`cache.rs:844`, AcqRel from zero; readers use Acquire at `:787`. The lock
order is `entries` (when needed), then `drain`, then short cache `inner`
sections. The worker releases its preliminary `inner` guard before trying
`drain` (`:588`–`:595`); no new reverse `drain` → `entries` acquisition occurs.

Relay 411's four-step execution is closed. If CPU A is suspended after the
create entry check (`inode.rs:387`) but before acquiring `entries` (`:399`),
CPU B can complete the switch. A may subsequently stage cached metadata,
including superblocks, but every later drain acquires `drain` and refuses at
`cache.rs:618`. If A already owns `entries`, B waits for its staging to finish
and drains before flipping. A foreground drain queued behind a failed pass
also checks loss only after acquiring `drain`, so recovery of the device
cannot make that queued drain write again. The worker's redundant failure
notification at `cache.rs:775` cannot reset or replace the first reason.

**Discriminators:** `usb_persist_flip_race_user` and
`usb_persist_flip_race_failure`. Both run with four CPUs
(`tools/xtask/src/persist_scenarios.rs:84`). The admission hooks are after the
small and large create checks (`inode.rs:391`, `:470`), before namespace
locking. The harness waits for both admitted creators at
`kernel/src/test_harness.rs:18087`, flips by user switch at `:18104` or a
faulted foreground sync at `:18097`, snapshots submissions at `:18113`, and
releases them at `:18114`. It joins both, gives the worker opportunities,
and fails on any additional submission or successful later sync at `:18139`
and `:18142`. Partition write and flush submissions are counted before
forwarding (`kernel/src/drivers/block/partition.rs:207`, `:173`, `:231`).
The host additionally requires `writes_after_flip=0 sync_after=refused` and
exactly one loss report (`persist_scenarios.rs:443`, `:450`).

These scenarios exercise the original held-create schedules on a healthy
device. They do not independently force a foreground drain to queue behind
a failing worker, or stop a large writer between chunks; those cases are
covered here by tracing their shared locked helpers, not by claiming extra
runtime coverage. The small creator is held at create admission; its later
write and sync are attempted after release, not separately held at their own
admission points.

## F2 — PASS: direct large writes obey the same rule

Data runs use `with_io` at `kernel/src/fs/neofs/inode.rs:623`, pointer blocks
at `:638`, and the direct flush at `:642`. With persistence enabled,
`kernel/src/fs/neofs/cache.rs:875` takes `drain`, `:877` checks loss, and
`:883` latches any error before unlocking. Thus relay 411's healthy-stick
128 KiB create, suspended after admission until the flip completes, cannot
submit even its first data run. If failure flips between runs, remaining
runs, pointer blocks and the flush refuse. A run already executing holds
the lock, so the flip waits for it; it cannot overlap the published loss.
The large creator in both discriminator scenarios uses 128 KiB
(`kernel/src/test_harness.rs:18078`).

## F3 — PASS: fatal foreground and direct errors latch loss

`pass_locked` saves the result and calls `lose_locked` on error while still
holding `drain` (`kernel/src/fs/neofs/cache.rs:621`, `:630`), including
foreground fsync and shutdown. `with_io` does the same at `:880` and `:883`
for direct writes and flushes. Classification comes from the partition's
recorded failure (`cache.rs:791`; `kernel/src/drivers/block/partition.rs:99`).
Returning a driver error and subsequently recovering no longer leaves the
mount writable. The failure scenario holds the worker and dirties a trigger
file (`kernel/src/test_harness.rs:18052`), injects Io during foreground sync,
clears the fault immediately afterwards (`:18097`–`:18099`), then requires
loss, non-writability and refusal without new submissions (`:18107`,
`:18139`, `:18142`).

## F4 — PASS: non-USB volumes no longer bypass boot identification

`kernel/src/persist_logic.rs:162` rejects unidentified or different boot
devices before the non-USB acceptance at `:170`. Partition selection uses
this result to choose RW versus RO at `kernel/src/fs/mod.rs:1532`.
The whole-device fallback separately enforces the same boot identity rule
at `:1573`, choosing RO at `:1588` on refusal. The USB write-probe remains
restricted to the identified, enabled, exactly armed boot partition at
`:1521`.

Relay 411's USB A plus valid, sealed, armed internal NeoFS B now mounts B
read-only when A is the identified boot device, including with `persist=off`.
The tightened production-code KAT checks non-boot internal refusal and
unidentified-boot refusal (`tools/persist-logic-tests/src/lib.rs:223`, `:231`).
An installed system may still write its own identified internal boot device
(`:240`); that is the explicit rule, not the former exemption for every
non-USB device.

## CP-113 — PASS: the row states the enforced I/O guarantee

`docs/concurrency-pitfalls.md:158` now attributes the guarantee to shared
serialization, not merely Acquire/Release or worker exit. The full entry
at `:4888` requires locked loss checks for drains and direct I/O, failure
latching under that same hold, and zero mount writes or flushes after the
flip returns (`:4899`). It permits admitted operations to stage uncommitted
cache blocks (`:4901`), matching the code above. Its namespace-drain statement
at `:4897` applies to mutations already holding the namespace lock; passing
the entry check alone does not ensure their staging precedes the user flip.

## #106 directory operations — PASS

`kernel/src/fs/neofs/inode/dir_ops.rs:122` (mkdir), `:165` (unlink), and
`:228` (rename) now call `is_writable()` and return `ReadOnly`, matching
create at `kernel/src/fs/neofs/inode.rs:387`. `is_writable` checks the loss
latch at `:241`. Operations admitted before loss retain the same cache-only
staging possibility as create; the common drain guard prevents persistence.

## Nothing weakened — PASS

The two-commit diff retains the eight original persistence scenarios and
their oracles, adding two (`tools/xtask/src/persist_scenarios.rs:61`, `:433`;
registration at `tools/xtask/src/main.rs:6524` and `:6532`). No existing
scenario assertion, timeout or budget is relaxed. The one changed old KAT
is the non-USB bypass expectation: it is replaced by the stricter boot-only
cases at `tools/persist-logic-tests/src/lib.rs:208` plus the legitimate
internal-boot case at `:240`. This removes the defective expectation from
F4, while increasing refusal coverage; it does not loosen a safety check.
The classifier and other reviewed R3 KATs remain.

Read the current [PR body](https://github.com/SecondStageTurbine/LogansOS/pull/110),
whose head matches the reviewed SHA. It names the lint allows at
`tools/persist-logic-tests/src/lib.rs:6` and `kernel/src/main.rs:105`, `:113`.
**None hides a path that should be live in this R3.** The host crate imports
the production pure module at `lib.rs:8`; its tests exercise parser,
identification, RW decision and classifier. The kernel uses boot identity,
command-line parsing and RW decision at `kernel/src/fs/mod.rs:1443`, `:1460`,
`:1532`, and the live loss path uses the classifier at `cache.rs:796`.
Installer-only builds use `boot_medium`'s kernel-file/GUID accessors
(`kernel/src/installer.rs:156`), while persistence uses its command-line
accessors too. Reason-code helpers split across these consumers and the
host tests justify the partial-module lint suppression. The future setup
Try button and shell status caller are explicitly deferred in the PR body.
These allows suppress warnings; they do not remove checks or gate execution.

## Verification and limits

- Ran `cargo test -p persist-logic-tests -p block-guard-logic-tests -p
  limine-file-logic-tests -p xtask`: **12 + 70 + 5 + 225 passed**, zero
  failures; one xtask test ignored. Doc-tests also passed.
- `git diff --check a72bf825^ c51306b1` passed.
- QEMU and xorriso are unavailable in this environment. I did not rerun the
  kernel scenarios, image builds, or the dispatch's reported green four-shard
  run 47236795043. The race conclusions above combine source inspection and
  examination of the discriminator code, not a claimed local kernel run.
- Scope is the requested F1–F4 fix re-check and related checklist, not a new
  full R3 review. No implementation or test changes are included in this RETURN.

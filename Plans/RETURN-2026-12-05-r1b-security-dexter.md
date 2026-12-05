<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 551 — audio R1B capability and security read (Dexter)

**MODEL:** DeepSeek. **EFFORT:** high. **This is the cross-family capability/security read for R1B
(Seat O's Claude-authored audio work); Dexter (DeepSeek) stands in for Muse under the 2026-12-04
rule. The PM should list it for J.c. for a later Muse re-read.**

- **Reviewed head:** `ce1bea20f` on `claude/ot126-audio-r1b`, range
  `c6507c622175f485bac0b289207cd9b6240ec5e7..ce1bea20f` (the dispatch's R1A base + R1B).
- **Dispatch:** `Plans/DISPATCH-2026-12-05-relays-550-551-audio-r1b.md`, Section 551.
- **RETURN base:** `origin/main` at `ebcb82920e254460db72850ce715ee22cdb6ae90`, on the requested
  branch `codex/r1b-security-dexter`. All source line numbers below are the reviewed head's.
- **Method:** read the whole R1B diff and the full head of `abi_logic.rs`, `stream.rs`, `hda.rs`,
  `hda_logic.rs`, the syscall audio module, `process.rs`'s cap-graph/handle/revoke paths, the
  kernel test harness, the neo-init/neo-worker fixtures, the feature wiring and the new CP-117.
  No file on the PR branch was changed.
- **RAG:** `http://127.0.0.1:8404/health` refused (connection refused). Used direct reads and
  exact-symbol search; the RAG is a convenience, not a blocker.
- **No QEMU and no cargo run:** this relay is docs-only per the dispatch (no close-gate, no disk
  reclaim). I did not execute the `audio_hda_*` cells or the WAV oracle; the claims below are
  code reads. Relay 550 (Chad) owns the code/syscall checklist.
- **Worktree:** `/home/logans/workers/dexter` (this RETURN's branch). An unrelated untracked
  `pr59-review/` directory was already present and was not touched or committed.

## Verdict

**Six checklist items PASS. Two items FAIL: F1 (no `SYS_CLOSE` path for either audio kind) and
F2 (the 100 ms revoke-teardown bound is not enforced or gated). No authority widening, no
user-address-to-DMA, and no DMA escape was found.** F1 should be fixed (or the design's close
promise withdrawn) before this ABI opens a PR; F2 needs either enforcement or an honest restated
bound plus a gate.

| # | Item | Verdict |
|---|---|---|
| 1 | Only the kernel mints `AudioPlayback`; no syscall creates one or widens its rights | **PASS** |
| 2 | Stream rights are the cap/mask intersection; SUBMIT/CONTROL/QUERY enforced per call | **PASS** |
| 3 | Revoking the cap or an ancestor reaches every stream, including an in-flight write | **PASS** — the publish window is correct; the in-flight race is not gated (F5) |
| 4 | Teardown after revoke stops DMA within the design's 100 ms budget; no reachable PCM | **FAIL — F2** — containment is right; the 100 ms *bound* is not enforced or gated |
| 5 | Every PCM/BDL span is arena-fenced; no user address reaches a DMA register | **PASS** |
| 6 | Locking: `AUDIO_STREAM` above `AUDIO_DRIVER`; no hardware under `CAP_GRAPH`; lock-free ISR | **PASS** — with F3: there is no `AUDIO_STREAM` lock; the actual guard is the CP-117 atomic window |
| 7 | no-iommu / iommu-not-driven playback follows note-5 and claims no isolation | **PASS** — code path correct; no playback WAV cell in arena-only mode (F4) |
| 8 | Anything a malicious stream holder can do beyond playing audio | **FAIL — F1** — plus the bounded list below |

## Findings

### F1 (must fix before the ABI/PR opens) — `SYS_CLOSE` refuses both audio kinds, so a holder cannot relinquish a stream or the cap

The design says `SYS_CLOSE` is the close path for audio streams (`docs/THINK-2026-12-04-audio-rung0-hda-design.md`
§3.2, "Closing uses existing handle close; grant/revoke use existing syscalls") and that closing the
last stream handle stops it (§3.1). The implementation never adds either audio kind to the close
accept list:

- `kernel/src/arch/x86_64/syscall.rs:7869-7881` accepts `File`, `Channel`, `NetDial` and `Pipe`, then
  falls through to `closes_object(other)`.
- `closes_object` accepts only `Buffer`/`InputFocus`/`Process`
  (`syscall.rs:7905-7919`), or nothing at all when `close-object-handles` is off
  (`syscall.rs:7921-7924`). Neither arm includes `Handle::AudioPlayback` or `Handle::AudioStream`
  (`kernel/src/sched/process.rs:1114-1124`).

Concrete input: open a stream, then `sys_close(stream)`. It returns **EBADF** and the stream is
still open. The same cap's next `sys_audio_open` returns **EBUSY** (`hda.rs:1523-1526`), because
the only stream slot is still alive, until the process exits. A granted stream with
`meta = USE|DERIVE` (no `REVOKE`) — exactly the handle the fixture gives its worker
(`userland/neo-init/src/main.rs:11569-11579`) — cannot close *or* revoke itself; it is pinned until
process exit. The cap itself is in the same position: a derived `AudioPlayback` without `REVOKE`
cannot be dropped either.

The gate cannot see this because the fixture ends the stream with `SYS_REVOKE`
(`userland/neo-init/src/main.rs:11555-11557`), not `SYS_CLOSE`, and the worker only exits. The
cross-process leg revokes the cap, which also bypasses close.

Fix: accept both variants in `closes_object` (or the `sys_close` closure) and add a fixture leg
that closes a stream and re-opens it on the same cap, and one that closes a derived stream with
no `REVOKE`. If close is deliberately deferred to a later rung, the design/ABI must say so and
the "closing uses existing handle close" sentence must come out; the current text promises a
path that returns EBADF.

### F2 (bound not enforced) — the only DMA stopper after a revoke is the service thread; the 100 ms budget is nominal, not structural, and no gate measures the revoke residual

`AudioStream::kill` clears `ALIVE` and waits out a writer's publish window, then returns
(`kernel/src/drivers/audio/stream.rs:71-81`). It deliberately does **not** touch the hardware; the
only stop is the service thread's next pass:

- the service sleeps `SERVICE_TICKS = 1` (`hda.rs:108-109`) and calls `service_pass` →
  `playback_pass` → `playback_step`; `playback_step` sees `!alive` and calls `teardown`
  (`hda.rs:1419-1426`);
- `teardown` calls `hw_stop` (`hda.rs:1375-1396`); `hw_stop` does the stream reset
  (`hda_logic.rs:1096-1109`, `STREAM_RESET_DEADLINE_US = 10_000`) and then **mute verbs**
  (`hda.rs:1334-1339`, `:1359-1371`), each verb bounded by `VERB_DEADLINE_US = 100_000`
  (`hda_logic.rs:134`). A codec that stalls the mute path can therefore add ~100 ms per amp
  *after* the stream stop, and a starved `hda-service` thread delays the whole teardown before it
  starts.

Concrete inputs: (a) `hda::debug_stall_service(20)` (20 ticks ≈ 200 ms, the injection already in
the recovery build: `hda.rs:1083-1090`) immediately before revoking a playing stream — the
converter keeps fetching for ~200 ms; (b) a codec whose mute verbs time out — `hw_stop` exceeds
100 ms even with a prompt service pass. The gate tolerates this: the playback harness waits up to
50 ticks (`kernel/src/test_harness.rs:4557-4565`) and the recovery harness up to 100 ticks
(`test_harness.rs:4631-4641`), and the WAV cells check the **STOP** residual (B's prefix) and D's exit prefix, not a
revoke-mid-play residual against the 100 ms bound. The design's §3.3 bound is therefore asserted, not measured.

The safe half passes: on a successful stop, staging is cleared and the PCM ring is zeroed
(`hda.rs:1379-1384`), so no PCM is fetchable after `RUN` reads back clear; on a failed stop,
`quarantine` masks, disables MSI, stops every engine and clears Bus Master Enable
(`hda.rs:623-647`, `:650-665`), and keeps the spans (`QUARANTINED_PAGES`), so nothing is released
under a live engine.

Fix: either (i) state the bound as a nominal target for a running service and add a gate that
measures the revoke residual with a stalled service and a stalled-verb seam, or (ii) provide a
bounded stop path that does not depend on the service thread. Do not add a `CTRL` lock in the
release path to do (ii): that is the CP-37 trap the CP-117 design intentionally avoids.

## Item 1 — PASS: only the kernel mints `AudioPlayback`; derive/grant/inherit only narrow or preserve

- The only constructor is `process::root_audio_playback_cap()` (`process.rs:1606-1619`), installed
  only by `root_inherited_caps` under `audio-playback-root` (`kernel/src/main.rs:1236-1245`), which
  only the two neo-test fixture features pull (`kernel/Cargo.toml:1032,1038`); no product feature
  enables it and no syscall reaches it.
- `with_cap` can only reproduce the same variant with a new `cap_id` (`process.rs:1317-1416`), so
  no other handle kind can be turned into `AudioPlayback`.
- `sys_derive` refuses unless the parent has `DERIVE` and the child rights are a subset
  (`process.rs:3823-3829`); `complete_grant` intersects source ∩ offered ∩ recipient-max
  (`process.rs:4327-4335`); `sys_spawn` inheritance requires `GRANT` meta (`syscall.rs:2178-2192`).
- `audio_open` installs the stream as a child of the cap's `cap_id` (`syscall.rs:10813-10824`),
  so ancestry is recorded, not given away.

**PASS.** The root has `USE|DERIVE|GRANT|REVOKE` / `SUBMIT|CONTROL|QUERY` (`process.rs:1614-1617`),
which is the intended fixture authority; it is not ambient (no cap-less open path).

## Item 2 — PASS: the stream gets `cap_semantic & ALL`, and each call checks the right it needs

- `abi_logic::stream_rights(cap_semantic) = cap_semantic & rights::ALL`
  (`kernel/src/drivers/audio/abi_logic.rs:477-481`); `open` builds the handle with
  `CapRights::new(cap_rights.meta, stream_rights(...))` (`syscall.rs:10813-10817`), so the stream
  can never exceed the cap's semantic bits.
- `playback_cap` requires `USE` + `SUBMIT` (`syscall.rs:10745-10762`); `stream` requires `USE` +
  the call's bit (`:10764-10778`); `write` passes `SUBMIT` (`:10827-10829`), `control` passes
  `CONTROL` (`:10866-10869`), `query` passes `QUERY` (`:10877-10880`).
- The fixture proves the negative: a derived cap with only `QUERY` cannot open
  (`userland/neo-init/src/main.rs:11431-11439`), and a derived stream without `CONTROL` cannot
  START/STOP (`:11468-11478`).

One note, not a fail: the zero-frame `write` path calls `hda::query(&obj, QUERY_STATE)` as a
liveness check (`syscall.rs:10846-10853`). It discards the value and returns 0, so it discloses no
state and needs no `QUERY` right — it is the design's "zero frames returns zero after
authority/direction validation". If the PM wants the internal query to be visibly independent of
`QUERY`, a dedicated `alive` check would make that explicit.

## Item 3 — PASS: the revoke walk reaches every copy; a writer that has not entered the publish window loses

- `revoke_handle` holds `CAP_GRAPH` from the root removal through the transitive edge walk and the
  removal in every process (`process.rs:3931-3977`), so a grant/derive/install cannot land between
  the walk and the removal (CP-87). The walk is over `proc.derivations` edges, not over one
  process's handle table, so a stream granted to another process is removed there too.
- `HandleTable::remove_cap_ids` returns the removed handles in a `Detached`; `Detached::release`
  calls `release_audio` (`process.rs:2095-2104`), which calls `stream.release()`
  (`process.rs:2341-2346`); the last table entry calls `kill` (`stream.rs:64-81`).
- `kill` is linearized against a writer through the `state` atomic: it clears `ALIVE` and waits
  while a publish is in its window (`stream.rs:73-81`); `publish` starts only while `ALIVE` and
  counts itself with the CAS (`stream.rs:85-107`). A copy that starts after the clear returns
  `None` (`hda::write` maps that to `Gone`, `hda.rs:1590-1595`); a copy already in its window
  finishes before `kill` returns. The user copy happens before the window
  (`syscall.rs:10855-10863`), so a revoke during the copy wins.
- The fixture's cross-process leg (`userland/neo-init/src/main.rs:11561-11596`, worker at
  `userland/neo-worker/src/main.rs:3282-3328`) checks the removed stream's `query`/`write` are
  EBADF in both processes.

Two limits, not fails on this item: the race itself is not gated (F5), and the service's
`fill_period` can still move bytes that were staged *before* the revoke into the PCM after `kill`
returns (the service checks `!alive` only at the top of `playback_step`, `hda.rs:1419-1426`).
Those bytes are the design's allowed 40 ms queued residual; no post-revoke writer can add more.

## Item 4 — FAIL (F2): containment is right; the 100 ms bound is not

The detailed case is in F2. The enforcing lines: the kill is authority-only
(`stream.rs:71-81`); the stop is the service pass (`hda.rs:1080-1103`, `:1419-1426`) →
`teardown`/`hw_stop` (`:1375-1396`, `:1359-1371`); the mute verbs are individually 100 ms
(`hda_logic.rs:134`); the harness settles for 50/100 ticks (`test_harness.rs:4557-4565`,
`:4631-4641`). The successful-stop path zeroes staging and the PCM ring (`hda.rs:1379-1384`);
the failed-stop path quarantines with MSI off and Bus Master Enable clear (`hda.rs:623-647`,
`:650-665`). **No PCM is reachable after a successful stop and no span is freed under a failed
one; the fail is solely the declared time bound.**

## Item 5 — PASS: the PCM and BDL are arena allocations, fenced whole, and no user address reaches a DMA register

- The PCM ring is `DmaBuffer::alloc_in_arena(PCM_BYTES)` and `fence_span(&pcm, PCM_BYTES)`
  (`hda.rs:825-842`), together with the CORB/RIRB/BDL; the BDL span is re-fenced as a whole at
  program time (`hda.rs:1291-1307`, `dma_arena::fence(bdl.phys(), list_bytes)`), which closes
  Depak's R1A note 1.
- The four descriptors are computed only from `pcm.phys()` + `i * 1920`
  (`hda.rs:1165-1187`); `bdl_geometry` checks alignment, whole frames, overlap, 32-bit range and
  total (`hda_logic.rs:956-1005`), and `stream_program` accepts only a `FencedDmaAddr`
  (`hda_logic.rs:1041-1054`).
- User PCM is copied to a 1920-byte stack buffer (`syscall.rs:10855-10863`) and then into the
  driver's `ByteRing` staging (`hda.rs:1573-1597`); only `fill_period` writes the PCM, from the
  staging ring (`hda.rs:1310-1332`). No user pointer or user-derived address is ever stored in a
  descriptor or a DMA base register.

## Item 6 — PASS: no lock inversion; the named `AUDIO_STREAM` lock does not exist, and the real guard is CP-117

The checklist's premise is not the implementation: there is **no** `AUDIO_STREAM` lock in
`kernel/src/sync/mod.rs` or anywhere else at the head (the only audio lock is
`AUDIO_DRIVER = 29`, `sync/mod.rs:69-74`; `CTRL` is ordered at it, `hda.rs:529-530`). The stream
authority is the lock-free `AudioStream::{state, refs}` window (`stream.rs:59-107`). So the
stated "`AUDIO_STREAM` above `AUDIO_DRIVER`" ordering cannot be violated — there is no second
lock to order — but the PM should either add the lock to the design or drop the line from the
checklist. This is F3 (informational).

What the change does touch, and its guard:

| Pitfall | Touched by | Guarded? |
|---|---|---|
| **CP-117** (authority checked at lookup, used after revoke) | the stream handle's transient `Arc` in `syscall.rs:10764-10778`; `hda::write` after the lookup | **Yes** — table-entry `refs` + `ALIVE`/publish window (`stream.rs:59-107`); release runs after `CAP_GRAPH` (`process.rs:2095-2104`), takes no lock and no hardware |
| **CP-87** (revoke walk vs concurrent install) | `install_cap(parent=cap_id)` for the stream | **Yes** — `CAP_GRAPH` spans the parent check and install (`process.rs:3694-3703`, `:3726-3755`), and the revoke walk/removal (`process.rs:3931-3977`) |
| **CP-88** (laundering by close/exit) | stream/cap close and process exit | **Yes** — `retire_one`/`teardown` re-parent children to the nearest ancestor (`process.rs:3595-3617`, `:3311-3316`); note F1 means audio close is currently refused, not laundering |
| **CP-37** (non-IRQ-safe lock in IF=0) | `release_audio` → `kill` runs in the revoke's IF=0 section | **Yes** — `kill` spins on an atomic only, takes no lock and touches no hardware (`stream.rs:73-81`); the publisher is in an IF=0 window, so it cannot be preempted on the same CPU |
| **CP-116** (service thread from a boot probe) | `hda::init` at `main.rs:876`, `start_service` at `:937` | **Yes** — probe publishes, service starts after `sched::init_bsp`; R1A's guard is unchanged |
| **CP-81** (nap whose timed path is compiled out) | `service_thread`'s `nap` | **Yes** — `audio-hda` pulls `tick-sleep` (`kernel/Cargo.toml:425`), and `nap` calls `sleep_ticks` (`hda.rs:1024-1028`) |
| **CP-80** (delay counted in loop iterations) | controller/codec/stream reset waits | **Yes** — 4× margins (`hda_logic.rs:119-126`) and 100 µs poll steps; R1A's guard is unchanged |
| **CP-99** (user copy without fault recovery) | config/PCM copies | **Yes** — the audio module uses `validate_user_buf` + `user_copy` (`syscall.rs:10785-10801`, `:10855-10863`), the same CP-99-repaired seam |

No hardware is touched under `CAP_GRAPH`: the cap-graph section only installs/removes handles and
edges; the hardware stop happens in the service under `AUDIO_DRIVER`, after the graph guard is
gone. The ISR takes no lock (`hda.rs:990-1022`), matching R1A.

## Item 7 — PASS: arena-only playback is the note-5 ruling, and no isolation is claimed

`admit` maps `NoIommu` → `ArenaOnlyNoIommu` and `NotDriven` → `ArenaOnlyNotDriven`
(`hda.rs:399-437`), keeps `domain_id = 0`/`domain_root = 0`, and the driver prints
`dma=arena-only (...)`; the platform notice is raised and stored by `dma_isolation::init`
(`kernel/src/drivers/dma_isolation.rs:68-103`, `dma_isolation_logic.rs:147-154`). `open` runs
whenever the controller is `Running` (`hda.rs:1515-1520`), so playback is reachable in those
modes, exactly as note-5 permits; nothing in the audio path claims c2 in that mode (the
`DmaMode` docs and the `dma=` line say c1 only).

Gate note, not a fail (F4): the new WAV cells run under `vtd`
(`neo-test-audio-hda-playback` / `-recovery` both include `vtd`, `kernel/Cargo.toml:1032,1038`),
and the arena-only cells are R1A's bring-up/codec cells, not a playback tone. The code path is
mode-independent, but a no-IOMMU playback WAV cell would make note-5's extension a measured fact
rather than an inference.

## Item 8 — FAIL (F1) plus the bounded list: what a stream holder can do beyond playing audio

With **F1** as the material case, a holder can:

1. **Pin the only stream slot indefinitely** by not closing it: `SYS_CLOSE` returns EBADF for
   `AudioStream` (F1), the slot stays alive, and every other `audio_open` on the cap returns
   EBUSY (`hda.rs:1523-1526`) until the holder exits. A granted stream without `REVOKE` has no
   self-release at all. In rung 1B only the trusted fixture holds the cap, so this is latent
   rather than an exploit; it becomes reachable as soon as a product process gets a cap.
2. **Churn START/STOP with `CONTROL`**: each STOP resets the stream and sends mute verbs
   (`hda.rs:1622-1628`, `:1359-1371`) under `AUDIO_DRIVER`, blocking other audio syscalls and
   consuming MMIO/codec work. Bounded per call, but unbounded in aggregate; a STOP that a codec
   stalls can also drive the controller to quarantine, which is a controller-wide audio DoS
   (spans retained, `hda.rs:650-665`). No arbitrary verb, controller reset, MMIO or DMA address
   is reachable.
3. **Fill the staging queue and choose the samples** within the granted `SUBMIT` authority
   (7680 bytes; `abi_logic.rs:554-557`); no read of another stream, no loopback, no capture
   (there is no capture path in 1B).
4. **Probe liveness without `QUERY`** through zero-frame `write` (item 2 note); it returns 0/EBADF,
   not the state value.
5. **Outlive the opener's exit**: a granted stream is kept alive by its own table entry; the
   opener's exit re-parents its edge (`process.rs:3595-3617`) and does not revoke the grant. An
   explicit ancestor revoke still reaches it; a kill/exit of the opener is not a revoke. This is a
   capability-transfer property, not a widening, but it should be stated in the ABI.
6. **Consume the 7.7 KB staging object and a `Box` per open**: `hda::open` allocates the
   `ByteRing` before the handle is installed (`hda.rs:1535-1541`); the `obj_weights` charge is
   `STAGING_BYTES` (`process.rs:2022-2028`) only when `obj-quota` is built. A failed install
   frees it via `abandon`, so the churn is bounded; a heap exhaustion would abort rather than
   return ENOMEM (a robustness note for a later rung).

No path reads kernel memory, writes outside the arena, raises its rights, mints a playback cap,
or reaches another process's stream (single slot, `Arc::as_ptr` identity check at
`hda.rs:1496-1505` and `:1636-1643`).

## Additional notes (not checklist fails)

- **F3 (checklist/design mismatch):** item 6 names `AUDIO_STREAM`, which does not exist; the real
  guard is CP-117's atomic window (item 6 above).
- **F4 (gate coverage):** no playback WAV cell in no-iommu / iommu-not-driven mode (item 7).
- **F5 (race not gated):** CP-117's discriminator in the fixture is sequential — write, then
  revoke, then observe EBADF (`userland/neo-init/src/main.rs:11561-11596`). Nothing drives a
  write concurrent with a revoke on two CPUs, so the publish window's loss path is reasoned, not
  executed. A two-CPU cell with a test-only barrier in `publish` (after the CAS, before the
  `staging.push`) would pin it.
- **ABI nit:** `audio_open` maps every `install_cap` failure to EBADF (`syscall.rs:10819-10824`),
  including the `Quota` case, which the approved ABI calls ENOMEM. `hda::open`'s `Box::new` would
  abort on allocation failure rather than return ENOMEM. Minor for a fixture-only rung, but the
  ABI table should not promise ENOMEM if the path cannot produce it.

## What I did not run

No QEMU cell, no `cargo` test, no WAV oracle run. The dispatch is docs-only, and this environment
has no QEMU. I read the cells, the oracle wiring and the host-test names; the gate's own run
remains the evidence for CI. The RAG was down (noted above).

## Verdict

- **F1 (close path):** blocking for the ABI/PR as written, because the design and the handle
  model promise `SYS_CLOSE` and the implementation returns EBADF; the fix is small and testable.
- **F2 (teardown bound):** the safe containment is correct; the 100 ms claim is not enforced or
  gated. Either make it measurable (stalled service + stalled-verb seam) or restate it as a
  nominal target for a running service.
- **Everything else on the capability/security checklist passes.** No authority is widened, no
  user address reaches a DMA register, and the revoke walk reaches every granted copy.

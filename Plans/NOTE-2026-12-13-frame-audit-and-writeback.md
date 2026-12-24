<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: the frame audit after neo-init exits can count writeback's I/O buffers (Seat Q)

Asked for by the PM after rung 2b.1a's scenario found the audit one to three frames above its baseline. Run on
`claude/ot129-pq-2b-1a`; the probe was temporary and is not in the branch.

## The finding

**The frames are virtio-blk's DMA buffers for block requests still in flight. They are not leaked, and they are
not held past the request.**

- A virtio-blk request allocates its buffers from the frame allocator, one frame each: a 16-byte header, a
  1-byte status, and for a read or write the data block (`BlkRequest::new_read`/`new_write`/`new_flush`,
  `kernel/src/drivers/block/virtio_blk.rs`; `DmaBuffer::alloc_zeroed`, `kernel/src/drivers/block/dma.rs`). So a
  flush in flight holds 2 frames and a write holds 3. Each is freed when the request's buffers drop.
- When userland leaves NeoFS blocks dirty and exits, NeoFS's writeback worker (a kernel thread) is still writing
  them. The audit in `kernel/src/main.rs` reads the frame count once, as soon as neo-init is reaped, and requires
  exactly the count from before neo-init started. If a request is in flight at that instant, it reads high.

## The measurement

`trust_store_private`, with neo-init's final `fsync` removed, and a probe at the audit that prints the frame
count and the driver's live-buffer counter (`dma::debug_live_buffers`), then samples the frame count over 50,000
scheduler yields. Three runs:

| Run | At the audit: frames above baseline | Live DMA buffers above their own baseline | Samples at +1, +2, +3 frames, of about 50,000 | After the samples |
|---|---|---|---|---|
| 1 | 3 | 3 | 10, 53, 64 | frames at baseline, live buffers at baseline |
| 2 | 1 | 1 | 7, 16, 104 | the same |
| 3 | 3 | 3 | 7, 2, 182 | the same |

In every run the extra frames at the audit equal the extra live DMA buffers, the excess never passes 3 (one
request), it is present in well under 1% of the samples, and both counts return to their baselines on their own
with no drain asked for.

**What this does not show:** which request was in flight each time (a write and a flush are not told apart beyond
the 3 and 2), and behaviour on a device other than virtio-blk.

## What it means

- **No memory defect.** Writeback does not hold frames indefinitely; nothing is lost.
- **A flaky-gate hazard on `main`.** Any scenario whose userland leaves NeoFS blocks dirty when neo-init exits can
  fail the audit by timing, with a "frame leak" panic that is not a leak. `mount_authority` and `arthur_store_gate`
  did not show it in my runs. Rung 2b.1a's scenario avoids it by having neo-init `fsync` before it exits.
- **Two ways to make the audit mean what it says.** Either wait for the block layer to be idle before reading the
  count (drain the mounted volume, or wait until the live-buffer counter is back at its own baseline), or compare
  frames minus the frames the live DMA buffers hold. The first is simpler and keeps the audit exact. The PM chose the first
  (2026-12-13). It is built on `claude/frame-audit-block-idle`: see below.

## The fix (branch `claude/frame-audit-block-idle`)

**What changed.** Under `neo-test`, the audit in `kernel/src/main.rs` no longer reads the frame count once. It
calls `frames_after_block_idle`, which reads the count only at a moment when:
- no frame-backed DMA buffer is being allocated or freed, and
- **no frame-backed DMA buffer allocated since the baseline is still live** (by identity: see "After relay 853").

`drivers::block::dma::debug_frames_when_quiet` gives that read. Each allocation and free of a frame-backed buffer
raises a "running" count and a "started" count before it touches a frame; the reader takes the frame count between
two reads of both and discards it if either moved. So the count it returns had no request's buffers in it, on one
CPU or several. **The audit stays exact:** the count is still compared with the baseline for equality.

**The bound.** 3,000 timer ticks (30 s at the nominal 100 Hz), printed on every run:
`[ kernel ] frame: block layer idle after N passes, T ticks (bound 3000 ticks)`. Past it the kernel panics with
`block layer not idle: ... a request still in flight, or a buffer never released. The frame audit was not run.`
It does not say "frame leak".

**Only buffers that hold frames are counted.** A buffer in the connectivity or graphics arena takes no frame from
the allocator (its region is reserved for the kernel's lifetime), so a driver that keeps one across the audit does
not hold the audit up. Counting every DMA buffer would have made such a scenario wait out the bound and fail.

**The scenario, `frame_audit_dirty_exit`.** The kernel mounts NeoFS read-write and holds writeback. neo-init
writes eight files of 32 KiB and exits without `fsync`. Just before the audit the kernel releases writeback and
returns as soon as a virtio-blk request is in flight; the audit follows with nothing in between. It fails unless
blocks were dirty at exit, a request was in flight, and the audit reported its wait. Measured, two runs: 579 blocks
dirty at exit, a request with 3 DMA buffers in flight, idle after 501 and 568 passes (109 and 152 ticks), audit
clean at baseline 1032.

**The control, run by hand** (`NEO_TEST_EXTRA_FEATURES=neo-test-frame-audit-dirty-exit-control`): the audit reads
once, at once, as it did before. Sixteen attempts over four runs of the first version: every one panicked `frame
leak`, with delta +3 (seven times) or +4 (nine times). The fourth frame is attributed below.

**Kill-switch: why none applies.** This changes when a test-only audit reads its number, not what any product
path does. Every added line is under `#[cfg(feature = "neo-test")]` or one of the scenario's two features, so a
kernel without `neo-test` compiles the same tokens as before (the one read, at once). Under `neo-test` the control
feature is the old behaviour.

**Other block drivers (from reading the code, not from a run).** Every block request carries its data in
`Arc<DmaBuffer>`s the caller allocates; NeoFS allocates them with `alloc_zeroed` (`fs/neofs/inode.rs`), which
takes frames. So an in-flight request holds its data buffer's frames on **every** driver.
- **virtio-blk** adds two of its own per request (header and status), one frame each.
- **NVMe** allocates its queues and PRP list at probe and nothing per read, write or flush: it points PRPs at the
  caller's buffer (`build_prps`).
- **AHCI** allocates its command list, FIS area and command table at probe and nothing per request: it writes the
  caller's buffers into the PRDT (`write_prdt`).
- **USB mass storage** takes its bounce buffers from the connectivity arena, which holds no allocator frame.
The wait reads the DMA layer, not a driver, so it covers all of them. Only virtio-blk has been run.

**Not covered.** A kernel thread that holds frames by some means other than a DMA buffer while neo-init is gone
would still read as a leak. I know of none.

## After relay 853 (Janus): items 1, 4 and 8, and the fourth frame

### Item 1: a count stood in for identity

The first version waited until no more frame-backed buffers were live than at the baseline. The reviewer's case:
a buffer that was live at the baseline is freed, and a new one is allocated and never released. The live count is
back where it was, the freed frame makes room for the kept one, and the frame comparison passes. The wait had
hidden a leaked DMA buffer.

**Now by identity.** Each frame-backed buffer gets a serial number when it is allocated. The baseline sets a mark
at the newest serial. The audit reads its frame count only when the number of buffers **allocated after the
mark** and still live is zero (allocations since the mark, minus frees of buffers whose serial is above the mark).
- A new buffer that is kept: that number never reaches zero. The wait runs out and the kernel panics `block layer
  not idle: N frame-backed DMA buffers allocated since the baseline are still live ...`. It is named, and it is
  not hidden.
- A buffer from before the mark that is freed: it does not count toward that number, so nothing cancels. The
  frame count comes back below the baseline and the equality fails.
- The reviewer's case is both at once: the kept buffer alone stops the wait from ending.

The mark is set while no buffer is changing (the same check the read uses), so a free racing the mark cannot be
counted on the wrong side of it.

**Tested since relay 867.** `frame_audit_dirty_exit` ends with the sequence itself, on real buffers: allocate
one, set the mark, allocate a second, free the first. The frame count is back at its value at the mark (1033) and
the count of buffers allocated since the mark is 1, so a quiet read is not a zero and the audit would not take
it. Free the second: the count is 0 and the frames are one fewer. Control, run and reverted: with frees counted
whatever their serial, the leg fails (`replacement_hidden_by_a_freed_old_buffer`).

**The panic names the bound that ran out** (relay 867, item 9): `3000 timer ticks`, or `2000000000 passes (the
timer tick did not reach its bound)`.

### Item 4: the scenario now proves the audit waited

The first version returned to the audit "as soon as a request is in flight". On more than one CPU that request
could complete before the audit's first read, and the scenario accepted zero passes.

**Now the request is held.** Before it releases writeback the scenario holds virtio-blk's completions (the
existing `debug_set_completion_hold`). The request it then sees in flight cannot complete, on one CPU or several.
The audit's first read therefore finds the block layer busy every time; on that first busy pass the audit calls
back, the hold is released and the completion is taken. **The scenario fails if the audit reports zero passes.**
Measured, two runs: 579 blocks dirty, a request in flight, idle after 672 passes (85 ticks) and after 1 pass (2
ticks), audit clean at 1032 both times. The short one found a moment between two requests: the read is exact
whenever no buffer allocated since the baseline is live, and writeback need not have finished.

### The fourth frame

With the request held, the control's read is of a still system, and it now prints what it finds:
`4 frames above the baseline; 4 frame-backed DMA buffers allocated since it are live (a quiet read: every extra
frame is one of those buffers)`. **All four are DMA buffers; the wait covers all four.**

A temporary probe (run once, not committed) recorded where each live buffer was allocated:

| Buffer | Allocated at | What it is |
|---|---|---|
| 1 | `kernel/src/fs/neofs/inode.rs`, the sector write | NeoFS's data buffer for the block it is writing |
| 2 | `kernel/src/drivers/block/mod.rs`, `GuardedDevice`'s read | The block write guard's read buffer: before the first write to a device it reads the device to judge it |
| 3, 4 | `kernel/src/drivers/block/virtio_blk.rs`, the request's header and status | virtio-blk's own two buffers for the guard's read |

So the request in flight at that moment is the write guard's judging read (three buffers), with NeoFS's write
waiting behind it holding its own data buffer (one). That is the +4. The +3 of the other runs is an ordinary
write in flight after the guard has judged: NeoFS's data buffer and virtio-blk's header and status.

### Item 8: the prior-art sections

**Concurrency pitfall bank** (`docs/concurrency-pitfalls.md`). The change adds atomic counters on the DMA
allocation and free paths, read from another thread, and a wait loop.

| Class | Introduce, guard or not applicable | Discriminator |
|---|---|---|
| CP-13, a torn multi-word read | **Guarded.** The audit needs the frame count and the buffer count from one moment. The read takes "changes started" and "changes running" before and after the frame count and discards the pair if either moved or any change was running | `frame_audit_dirty_exit` passes with a request in flight on entry; its control reads without the check and fails |
| CP-12, ABA on a reused slot (here: a count that returns to its old value) | **Guarded since relay 853.** Buffers are counted by serial against a mark, not as a total | The replacement leg of `frame_audit_dirty_exit`, and its control |
| CP-9 and CP-11, store-to-load reordering and a wrong `Ordering` | **Guarded.** Every counter update is an atomic read-modify-write and every load is `SeqCst`. A writer raises "running" and "started" before it touches a frame, so a reader that sees neither move read no partial change | By reading: `dma.rs`, `BufferChange` and `debug_frames_when_quiet` |
| CP-3 and CP-37, a lock held across a wait, or taken at both `IF=0` and `IF=1` | **Not applicable.** No lock is added. `DmaBuffer`'s drop can run in any context, and it now does two more atomic operations | By reading |
| CP-80, a wait counted in spins | **Guarded.** The bound is 3,000 timer ticks | The bound is printed on every run |
| CP-69, trusting a tick that never arrives | **Guarded.** The wait also ends after 2,000,000,000 passes | By reading |
| CP-59 and CP-81, a hidden spinner | **Introduced, bounded, test-only.** The wait yields in a loop. It runs once, after neo-init has exited, in `neo-test` kernels only | The pass count is printed |
| CP-18, a single in-flight device request | **Used, not changed.** The scenario holds completions with the driver's existing test hook and takes the held completion with `handle_interrupt`, as `phase3_virtio_blk_abandoned_io_no_leak` does | The scenario |
| CP-32, a leak hidden by a whole-process audit | **This is the audit.** Item 1 is the case where the wait could have hidden one | Item 1 |

**Open-source survey for the read** (a value read consistently while writers run). Read at the raw file host on
2026-12-13; commit dates are not obtainable from that host in this session, so each row gives the file's SHA-256
prefix as read.

| Project, file | Licence | What it does | What we take |
|---|---|---|---|
| Linux, `include/linux/seqlock.h` (`c7892b55297870f7`) | GPL-2.0 (principle only, nothing copied) | A sequence counter: the writer makes it odd, writes, makes it even; a reader retries if it was odd or changed | The retry-if-changed read |
| crossbeam-utils, `src/atomic/seq_lock.rs` (`ae0369d9d120bd13`) | MIT OR Apache-2.0 | The same for `AtomicCell`: `optimistic_read` returns a stamp, `validate_read` checks it; one writer at a time, by a lock bit in the stamp | The shape of the read |
| Amanieu's `seqlock`, `src/lib.rs` (`214cd96f9c204607`; version 0.2.0) | Apache-2.0 OR MIT | A sequence lock around a `Copy` value, writers serialised by a mutex | Nothing |

**Why none is used as it is.** A sequence lock has one writer at a time. Here any number of threads allocate and
free buffers at once, and serialising them would put a lock on the DMA paths for the sake of a test-only audit. So
there are two counters where a sequence lock has one: "running" (how many changes are in progress, which stands
for the odd state with many writers) and "started" (which stands for the sequence). It is twenty lines of
atomics, under `neo-test`, and nothing is vendored.

### What was run in this round

`frame_audit_dirty_exit`: pass, twice (672 passes and 85 ticks; 1 pass and 2 ticks). Its control: four attempts, each `frame leak ... +4`, with
the attribution line above. Kernel clippy `-D warnings`: clean. `mount_authority`: pass, "idle after 0 passes".

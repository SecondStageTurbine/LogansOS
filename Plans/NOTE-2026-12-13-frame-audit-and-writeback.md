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
- no more of them are live than before neo-init started.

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
once, at once, as it did before. Sixteen attempts over four runs: every one panicked `frame leak`, with delta +3
(seven times) or +4 (nine times). I did not record the live-buffer count in the control, so the fourth frame is
not attributed.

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

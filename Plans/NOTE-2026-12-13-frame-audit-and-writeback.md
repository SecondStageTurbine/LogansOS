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
  frames minus the frames the live DMA buffers hold. The first is simpler and keeps the audit exact. I have built
  neither: the audit is on every scenario's path, so it is a change for its own PR.

// SPDX-License-Identifier: MPL-2.0
//! S3a check 11's predicate (CP-111), pure so xtask's host tests can include
//! it (`#[path]`, the `*_logic.rs` precedent) without WebRender.
//!
//! `render::draw` fills a [`Teardown`] for each frame's WebRender instance
//! after `RenderApi::shut_down(true)` and `deinit`. The instance runs three
//! kinds of thread (`renderer/init.rs`, `create_webrender_instance`): the scene
//! builder, the render backend, and the worker pool. A low-priority scene
//! builder runs only with `support_low_priority_transactions` (off here), and
//! the SW compositor's thread only with a native compositor (not configured
//! here).
//!
//! What it proves for the workers is exactly this: every worker of the pool
//! (its full size, read when the pool is built) ran its start handler and its
//! exit handler. The exit handler is the last of our code a worker runs; after
//! it, a worker runs only the pool's own return path, and that holds nothing
//! of the renderer, the GL context or the framebuffer (render.rs says why,
//! with the lines). The pool gives no join, and dropping it only asks the
//! workers to stop (rayon-core 1.13.0 `thread_pool/mod.rs:399-402`), so the
//! OS thread's own end is not observed.

use std::time::Duration;

/// What one instance's threads did by the time `draw` returned.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Teardown {
    /// The scene builder's loop ended (`SceneBuilderHooks::deregister`).
    pub scene_builder_ended: bool,
    /// The render backend's loop ended (`RenderNotifier::shut_down`).
    pub backend_ended: bool,
    /// Every clone of the notifier and the hooks was dropped: the backend's
    /// and the scene builder's thread closures have returned.
    pub released: bool,
    /// The pool's size, read when it was built (`current_num_threads`).
    pub workers_total: usize,
    /// Workers that ran the start handler, and the exit handler.
    pub workers_started: usize,
    pub workers_exited: usize,
    /// How long after `deinit` the last of these was seen.
    pub waited: Duration,
}

impl Teardown {
    /// Both loops ended, their threads dropped what they owned, and every
    /// worker of the pool, counted against its size, ran its exit handler.
    pub fn all_ended(&self) -> bool {
        self.scene_builder_ended
            && self.backend_ended
            && self.released
            && self.workers_total > 0
            && self.workers_started == self.workers_total
            && self.workers_exited == self.workers_total
    }
}

/// Check 11: both frames' instances were torn down.
pub fn both_ended(frames: &[Option<Teardown>; 2]) -> bool {
    frames.iter().all(|t| t.is_some_and(|t| t.all_ended()))
}

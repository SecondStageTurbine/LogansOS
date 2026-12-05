// SPDX-License-Identifier: MPL-2.0
//! OT-61 S3: draw one display list the script thread's layout sent, with
//! WebRender 0.70 on SWGL into a caller-owned 800 x 600 buffer (S4a: any size,
//! `draw_sized`). This is L3's
//! recipe (`userland/layout-smoke/src/l3.rs`, #25's `webrender-smoke`),
//! taking the list from the host's kept receivers instead of
//! `neo-static-page`. One renderer per frame, as L3 does: the frames are
//! independent, and a renderer that outlived one would be a second thing
//! the oracle depends on.
//!
//! Each instance is shut down before `draw` returns (CP-111): `shut_down(true)`
//! stops the scene builder and the render backend, then `deinit`, and `draw`
//! waits until both of its loops have ended and every worker of its pool has
//! run its exit handler ([`Teardown`]).

use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use gleam::gl;
use webrender::api::units::DeviceIntSize;
use webrender::api::{
    ColorF, DocumentId, FramePublishId, FrameReadyParams, RenderNotifier, RenderReasons,
};
use webrender::{
    PipelineInfo, SceneBuilderHooks, Transaction, WebRenderOptions, create_webrender_instance,
};
use webrender_api::{BuiltDisplayList, DisplayListPayload};

use crate::host::KeptList;
use crate::teardown_logic::Teardown;

pub const W: usize = 800;
pub const H: usize = 600;
const STRIDE: usize = W * 4;

/// The pixel at CSS (`x`, `y`). SWGL's buffer is in GL row order (bottom
/// row first), as L3 found.
pub fn pixel(buf: &[u8], x: usize, y: usize) -> [u8; 4] {
    let at = (H - 1 - y) * STRIDE + x * 4;
    [buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]
}

/// FNV-1a over the frame's bytes (S3's frame hash). It guards what the
/// probes proved; it is not the oracle.
pub fn fnv1a(buf: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in buf {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Wakes the waiting thread when WebRender has a frame ready, and records the
/// render backend's end: WebRender calls `shut_down` once, after the backend's
/// loop has ended (`render_backend.rs`, `RenderBackend::run`).
#[derive(Clone)]
struct Notifier {
    ready: Arc<(Mutex<bool>, Condvar)>,
    backend_ended: Arc<AtomicBool>,
}

impl RenderNotifier for Notifier {
    fn clone(&self) -> Box<dyn RenderNotifier> {
        Box::new(Clone::clone(self))
    }
    fn wake_up(&self, _composite_needed: bool) {}
    fn new_frame_ready(&self, _: DocumentId, _: FramePublishId, _: &FrameReadyParams) {
        let (m, cv) = &*self.ready;
        *m.lock().unwrap() = true;
        cv.notify_all();
    }
    fn shut_down(&self) {
        self.backend_ended.store(true, Ordering::SeqCst);
    }
}

impl Notifier {
    fn wait(&self) {
        let (m, cv) = &*self.ready;
        let mut ready = m.lock().unwrap();
        while !*ready {
            ready = cv.wait(ready).unwrap();
        }
        *ready = false;
    }
}

/// The scene builder's hooks. WebRender calls `deregister` once, as the scene
/// builder's loop ends (`scene_builder_thread.rs`, `SceneBuilderThread::run`);
/// the hooks are owned by that thread, so the `alive` count drops when its
/// closure returns.
struct Hooks {
    ended: Arc<AtomicBool>,
    _alive: Arc<()>,
}

impl SceneBuilderHooks for Hooks {
    fn register(&self) {}
    fn pre_scene_build(&self) {}
    fn pre_scene_swap(&self) {}
    fn post_scene_swap(&self, _: &Vec<DocumentId>, _: PipelineInfo, _: bool) {}
    fn post_resource_update(&self, _: &Vec<DocumentId>) {}
    fn post_empty_scene_build(&self) {}
    fn poke(&self) {}
    fn deregister(&self) {
        self.ended.store(true, Ordering::SeqCst);
    }
}

/// How long `draw` waits, after `deinit`, for the instance's threads to end.
/// A miss is reported, not retried.
const TEARDOWN_BOUND: Duration = Duration::from_secs(5);

/// Read a kept list's info and data (they follow `SendDisplayList`) and
/// rebuild it as WebRender takes it (`BuiltDisplayList::from_data`, as Servo's
/// paint thread does), then draw it into a fresh buffer pre-filled with
/// `0x5A`, so a pixel nothing wrote shows. The instance is shut down before
/// this returns, and the [`Teardown`] says whether its threads ended.
pub fn draw(list: KeptList) -> Result<(Vec<u8>, Teardown), String> {
    draw_sized(list, W, H)
}

/// [`draw`] into a `w` × `h` buffer (OT-61 S4a: the browser app's 640 × 400
/// window). The buffer is in GL row order, bottom row first, `w * 4` bytes a
/// row.
pub fn draw_sized(list: KeptList, w: usize, h: usize) -> Result<(Vec<u8>, Teardown), String> {
    let stride = w * 4;
    let (_sent, descriptor, info, data) = list;
    let info = info
        .recv()
        .map_err(|e| format!("display list info: {e:?}"))?;
    let data = data
        .recv()
        .map_err(|e| format!("display list data: {e:?}"))?;
    let payload = DisplayListPayload {
        items_data: data.items_data,
        spatial_tree: data.spatial_tree,
    };
    let built = BuiltDisplayList::from_data(payload, descriptor);

    let mut fb = vec![0x5Au8; stride * h];
    let ctx = swgl::Context::create();
    ctx.make_current();
    ctx.init_default_framebuffer(
        0,
        0,
        w as i32,
        h as i32,
        stride as i32,
        fb.as_mut_ptr().cast::<c_void>(),
    );
    let gl: Rc<dyn gl::Gl> = Rc::new(ctx);
    let notifier = Notifier {
        ready: Arc::new((Mutex::new(false), Condvar::new())),
        backend_ended: Arc::new(AtomicBool::new(false)),
    };
    let scene_builder_ended = Arc::new(AtomicBool::new(false));
    let hooks_alive = Arc::new(());
    let hooks = Hooks {
        ended: scene_builder_ended.clone(),
        _alive: hooks_alive.clone(),
    };
    // The worker pool WebRender would build itself (`renderer/init.rs`), with
    // handlers that count its threads in and out, and its size, so a worker
    // that hasn't reached its start handler yet still counts as running.
    //
    // What a worker holds once its exit handler has run: rayon spawns each
    // worker as `|| thread.run()` (rayon-core 1.13.0 `registry.rs:95`), whose
    // `ThreadBuilder` is a name, a stack size, the worker's own deque and
    // stealer, the registry and an index (`registry.rs:21-28`). Before the
    // exit handler the worker has waited until it was told to stop, with no
    // job left in its queue (`registry.rs:819-830`, `:929`); after it,
    // `main_loop` returns (`:935-939`). The registry's handlers are the two
    // closures below, which capture only the two counters. The GL context
    // (`gl`, an `Rc`, which can't leave this thread) and the framebuffer
    // (`fb`, a local of `draw`) are this thread's, never a worker's.
    let started = Arc::new(AtomicUsize::new(0));
    let exited = Arc::new(AtomicUsize::new(0));
    let workers = {
        let (started, exited) = (started.clone(), exited.clone());
        rayon::ThreadPoolBuilder::new()
            .thread_name(|idx| format!("WRWorker#{idx}"))
            .start_handler(move |_| {
                started.fetch_add(1, Ordering::SeqCst);
            })
            .exit_handler(move |_| {
                exited.fetch_add(1, Ordering::SeqCst);
            })
            .build()
            .map_err(|e| format!("the worker pool: {e:?}"))?
    };
    let workers_total = workers.current_num_threads();
    let opts = WebRenderOptions {
        clear_color: ColorF::WHITE,
        panic_on_gl_error: true,
        // As in #25 and L3: SWGL rasterizes only LESS/LEQUAL depth tests, so
        // the Intel clear-with-quads workaround stays off.
        clear_caches_with_quads: false,
        workers: Some(Arc::new(workers)),
        scene_builder_hooks: Some(Box::new(hooks)),
        ..WebRenderOptions::default()
    };
    let (mut renderer, sender) =
        create_webrender_instance(gl.clone(), Box::new(Clone::clone(&notifier)), opts, None)
            .map_err(|e| format!("create_webrender_instance: {e:?}"))?;

    let mut api = sender.create_api();
    let size = DeviceIntSize::new(w as i32, h as i32);
    let doc = api.add_document(size);
    let mut txn = Transaction::new();
    // S3's page has no text, so no fonts are added (S2's check 8 covers
    // fonts; L4 adds them for a page that has text).
    txn.set_display_list(info.epoch.into(), (info.pipeline_id, built));
    txn.set_root_pipeline(info.pipeline_id);
    txn.generate_frame(0, true, false, RenderReasons::empty());
    api.send_transaction(doc, txn);
    notifier.wait();
    renderer.update();
    let rendered = renderer.render(size, 0);

    // SWGL queues draws; asking for the colour buffer with `flush` runs them
    // into our buffer (as webrender-smoke does before its read).
    let (ptr, got_w, got_h, got_stride) = ctx.get_color_buffer(0, true);
    let ours = ptr == fb.as_mut_ptr().cast::<c_void>()
        && (got_w, got_h, got_stride) == (w as i32, h as i32, stride as i32);

    // Shut the instance down before anything returns (CP-111). `shut_down(true)`
    // returns once the render backend has left its loop; then the renderer.
    api.shut_down(true);
    drop(api);
    drop(sender);
    renderer.deinit();
    let teardown = wait_for_teardown(
        &notifier,
        &scene_builder_ended,
        hooks_alive,
        workers_total,
        &started,
        &exited,
    );

    rendered.map_err(|e| format!("render: {e:?}"))?;
    if !ours {
        return Err(format!(
            "the colour buffer is {ptr:?} {got_w}x{got_h} stride {got_stride}, not ours"
        ));
    }
    Ok((fb, teardown))
}

/// Wait, up to [`TEARDOWN_BOUND`], until the instance is torn down:
/// both loops said so, the backend's notifier clones and the scene builder's
/// hooks are dropped (only ours are left), and every one of the pool's
/// `workers_total` workers has run its start and exit handlers.
fn wait_for_teardown(
    notifier: &Notifier,
    scene_builder_ended: &AtomicBool,
    hooks_alive: Arc<()>,
    workers_total: usize,
    started: &AtomicUsize,
    exited: &AtomicUsize,
) -> Teardown {
    let from = Instant::now();
    loop {
        let t = Teardown {
            scene_builder_ended: scene_builder_ended.load(Ordering::SeqCst),
            backend_ended: notifier.backend_ended.load(Ordering::SeqCst),
            released: Arc::strong_count(&notifier.ready) == 1
                && Arc::strong_count(&hooks_alive) == 1,
            workers_total,
            workers_started: started.load(Ordering::SeqCst),
            workers_exited: exited.load(Ordering::SeqCst),
            waited: from.elapsed(),
        };
        if t.all_ended() || t.waited >= TEARDOWN_BOUND {
            return t;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

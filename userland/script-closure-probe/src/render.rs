// SPDX-License-Identifier: MPL-2.0
//! OT-61 S3: draw one display list the script thread's layout sent, with
//! WebRender 0.70 on SWGL into a caller-owned 800 x 600 buffer. This is L3's
//! recipe (`userland/layout-smoke/src/l3.rs`, #25's `webrender-smoke`),
//! taking the list from the host's kept receivers instead of
//! `neo-static-page`. One renderer per frame, as L3 does: the frames are
//! independent, and a renderer that outlived one would be a second thing
//! the oracle depends on.

use std::ffi::c_void;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};

use gleam::gl;
use webrender::api::units::DeviceIntSize;
use webrender::api::{
    ColorF, DocumentId, FramePublishId, FrameReadyParams, RenderNotifier, RenderReasons,
};
use webrender::{Transaction, WebRenderOptions, create_webrender_instance};
use webrender_api::{BuiltDisplayList, DisplayListPayload};

use crate::host::KeptList;

pub const W: usize = 800;
pub const H: usize = 600;
const STRIDE: usize = W * 4;

/// BGRA bytes of an opaque colour (SWGL's memory order).
pub const fn bgra(r: u8, g: u8, b: u8) -> [u8; 4] {
    [b, g, r, 0xFF]
}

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

/// Wakes the waiting thread when WebRender has a frame ready.
#[derive(Clone)]
struct Notifier(Arc<(Mutex<bool>, Condvar)>);

impl RenderNotifier for Notifier {
    fn clone(&self) -> Box<dyn RenderNotifier> {
        Box::new(Clone::clone(self))
    }
    fn wake_up(&self, _composite_needed: bool) {}
    fn new_frame_ready(&self, _: DocumentId, _: FramePublishId, _: &FrameReadyParams) {
        let (m, cv) = &*self.0;
        *m.lock().unwrap() = true;
        cv.notify_all();
    }
}

impl Notifier {
    fn wait(&self) {
        let (m, cv) = &*self.0;
        let mut ready = m.lock().unwrap();
        while !*ready {
            ready = cv.wait(ready).unwrap();
        }
        *ready = false;
    }
}

/// Read a kept list's info and data (they follow `SendDisplayList`) and
/// rebuild it as WebRender takes it (`BuiltDisplayList::from_data`, as Servo's
/// paint thread does), then draw it into a fresh buffer pre-filled with
/// `0x5A`, so a pixel nothing wrote shows.
pub fn draw(list: KeptList) -> Result<Vec<u8>, String> {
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

    let mut fb = vec![0x5Au8; STRIDE * H];
    let ctx = swgl::Context::create();
    ctx.make_current();
    ctx.init_default_framebuffer(
        0,
        0,
        W as i32,
        H as i32,
        STRIDE as i32,
        fb.as_mut_ptr().cast::<c_void>(),
    );
    let gl: Rc<dyn gl::Gl> = Rc::new(ctx);
    let notifier = Notifier(Arc::new((Mutex::new(false), Condvar::new())));
    let opts = WebRenderOptions {
        clear_color: ColorF::WHITE,
        panic_on_gl_error: true,
        // As in #25 and L3: SWGL rasterizes only LESS/LEQUAL depth tests, so
        // the Intel clear-with-quads workaround stays off.
        clear_caches_with_quads: false,
        ..WebRenderOptions::default()
    };
    let (mut renderer, sender) =
        create_webrender_instance(gl.clone(), Box::new(Clone::clone(&notifier)), opts, None)
            .map_err(|e| format!("create_webrender_instance: {e:?}"))?;

    let mut api = sender.create_api();
    let size = DeviceIntSize::new(W as i32, H as i32);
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
        && (got_w, got_h, got_stride) == (W as i32, H as i32, STRIDE as i32);
    drop(api);
    renderer.deinit();

    rendered.map_err(|e| format!("render: {e:?}"))?;
    if !ours {
        return Err(format!(
            "the colour buffer is {ptr:?} {got_w}x{got_h} stride {got_stride}, not ours"
        ));
    }
    Ok(fb)
}

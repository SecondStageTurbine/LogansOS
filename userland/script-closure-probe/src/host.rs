// SPDX-License-Identifier: MPL-2.0
//! The in-process host for Servo's `ScriptThread` (OT-61 S1, shared with S2).
//!
//! It answers every input of `ScriptThread::create` in process or with a stub
//! that refuses (docs/THINK-2026-12-02-ot61-s1-script-thread.md §3), plays the
//! constellation and the embedder for one pipeline, logging every message the
//! script thread sends (the run's discriminator), and stands in for paint:
//! it hands out WebRender keys and records what layout sends
//! (docs/THINK-2026-12-03-ot61-s2-script-drives-layout.md §5).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use background_hang_monitor_api::{
    BackgroundHangMonitor, BackgroundHangMonitorClone, BackgroundHangMonitorExitSignal,
    BackgroundHangMonitorRegister, HangAnnotation, MonitoredComponentId,
};
use crossbeam_channel::Receiver;
use embedder_traits::{EmbedderMsg, LoadStatus, ScriptToEmbedderChan, Theme, ViewportDetails};
use euclid::{Scale, Size2D};
use layout_api::ScriptThreadFactory;
use net_traits::image_cache::{
    FontResolver, Image, ImageCache, ImageCacheFactory, ImageCacheResponseCallback,
    ImageCacheResult, ImageLoadListener, PendingImageId, RasterizationResult, VectorImageId,
};
use net_traits::request::CorsSettings;
use net_traits::{CoreResourceMsg, FetchResponseMsg, ResourceThreads};
use paint_api::display_list::PaintDisplayListInfo;
use paint_api::{CrossProcessPaintApi, PaintMessage, SerializableDisplayListPayload};
use pixels::RasterImage;
use profile_traits::mem::Report;
use script_traits::{
    DocumentActivity, InitialScriptState, NewPipelineInfo, ScriptThreadMessage, WebViewState,
};
use servo_base::generic_channel::{self, GenericCallback, GenericReceiver, GenericSender};
use servo_base::id::{
    PipelineId, PipelineNamespaceId, PipelineNamespaceRequest, ScriptEventLoopId,
    TEST_BROWSING_CONTEXT_ID, TEST_PIPELINE_ID, TEST_WEBVIEW_ID, WebViewId,
};
use servo_constellation_traits::{
    LoadData, LoadOrigin, ScriptToConstellationMessage, TargetSnapshotParams,
};
use servo_malloc_size_of::MallocSizeOfOps;
use servo_url::{ImmutableOrigin, MutableOrigin, ServoUrl};
use storage_traits::StorageThreads;
use uuid::Uuid;
use webrender_api::units::DeviceIntSize;
use webrender_api::{BuiltDisplayListDescriptor, FontInstanceKey, FontKey, IdNamespace, ImageKey};

/// Print one numbered check; a failed one ends the process with its number.
pub fn check(tag: &str, code: i32, what: &str, ok: bool) {
    if ok {
        println!("{tag} ok({code}) {what}");
    } else {
        println!("{tag} FAIL({code}) {what}");
        std::process::exit(code);
    }
}

/// getrandom 0.4's custom backend, as in the closure probe.
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(
    dest: *mut u8,
    len: usize,
) -> Result<(), getrandom04::Error> {
    use std::random::{DefaultRandomSource, RandomSource};
    if len != 0 {
        DefaultRandomSource.fill_bytes(unsafe { std::slice::from_raw_parts_mut(dest, len) });
    }
    Ok(())
}

/// Run `body` on a thread with a 15 MiB stack and exit with its code.
///
/// The first S1 QEMU run faulted ~205 KiB below the initial stack's top, the
/// same rip every attempt: the boot thread's stack is too small for Servo's
/// set-up in a debug build. Servo's script thread asks for 8 MiB; the kernel
/// caps one stack at MAX_MAP_REGION_SIZE, 16 MiB, and 64 MiB was refused with
/// EINVAL.
pub fn run_on_big_stack(name: &str, body: fn() -> i32) -> ! {
    let host = std::thread::Builder::new()
        .name(name.into())
        .stack_size(15 << 20)
        .spawn(body)
        .expect("the host thread");
    let code = host.join().unwrap_or(101);
    std::process::exit(code)
}

// ── Stubs (S1 THINK §3) ─────────────────────────────────────────────────────

/// The image cache of a page with no images: every request fails.
struct NoImages;

impl ImageCache for NoImages {
    fn memory_reports(&self, _prefix: &str, _ops: &mut MallocSizeOfOps) -> Vec<Report> {
        Vec::new()
    }
    fn get_image_key(&self) -> Option<ImageKey> {
        None
    }
    fn get_image(
        &self,
        _url: ServoUrl,
        _origin: ImmutableOrigin,
        _cors_setting: Option<CorsSettings>,
    ) -> Option<Image> {
        None
    }
    fn get_cached_image_status(
        &self,
        _url: ServoUrl,
        _origin: &ImmutableOrigin,
        _cors_setting: Option<CorsSettings>,
    ) -> ImageCacheResult {
        ImageCacheResult::FailedToLoadOrDecode
    }
    fn rasterize_vector_image(
        &self,
        _image_id: VectorImageId,
        _size: DeviceIntSize,
        _svg_id: Option<Uuid>,
    ) -> RasterizationResult {
        RasterizationResult::InvalidSvgParameters
    }
    fn add_rasterization_complete_listener(
        &self,
        _pipeline_id: PipelineId,
        _image_id: VectorImageId,
        _size: DeviceIntSize,
        _callback: ImageCacheResponseCallback,
    ) {
    }
    fn evict_rasterized_image(&self, _svg_id: &Uuid) {}
    fn evict_completed_image(
        &self,
        _url: &ServoUrl,
        _origin: &ImmutableOrigin,
        _cors_setting: &Option<CorsSettings>,
    ) {
    }
    fn get_broken_image_icon(&self) -> Option<Arc<RasterImage>> {
        None
    }
    fn add_listener(&self, _listener: ImageLoadListener) {}
    fn notify_pending_response(&self, _id: PendingImageId, _action: FetchResponseMsg) {}
    fn dispatch_fill_key_cache_with_batch_of_keys(&self, _image_keys: Vec<ImageKey>) {}
    fn clear(&self) {}
}

struct NoImagesFactory;

impl ImageCacheFactory for NoImagesFactory {
    fn create(
        &self,
        _webview_id: WebViewId,
        _pipeline_id: PipelineId,
        _paint_api: &CrossProcessPaintApi,
        _font_resolver: Arc<dyn FontResolver>,
    ) -> Arc<dyn ImageCache> {
        Arc::new(NoImages)
    }
}

/// Hang monitoring off.
#[derive(Clone)]
struct NoHangMonitor;

impl BackgroundHangMonitorClone for NoHangMonitor {
    fn clone_box(&self) -> Box<dyn BackgroundHangMonitorRegister> {
        Box::new(NoHangMonitor)
    }
}

impl BackgroundHangMonitorRegister for NoHangMonitor {
    fn register_component(
        &self,
        _component: MonitoredComponentId,
        _transient_hang_timeout: Duration,
        _permanent_hang_timeout: Duration,
        _exit_signal: Box<dyn BackgroundHangMonitorExitSignal>,
    ) -> Box<dyn BackgroundHangMonitor> {
        Box::new(NoHangMonitor)
    }
}

impl BackgroundHangMonitor for NoHangMonitor {
    fn notify_activity(&self, _annotation: HangAnnotation) {}
    fn notify_wait(&self) {}
    fn unregister(&self) {}
}

/// The embedder channel's waker. `ScriptToEmbedderChan`'s callback sends the
/// message and then calls `wake`, both on the sending thread during the send
/// (in-process `GenericCallback`), so each wake stamps when its message was
/// sent. The host pairs the n-th stamp with the n-th message it receives
/// (one channel, FIFO; the page has no workers, so the script thread is its
/// only sender). The paint host stamps display lists the same way, so the two
/// are in the script thread's own order, not the order the host polls them
/// (S2 check 7, Janus's review of #129).
#[derive(Clone)]
struct StampWaker(Arc<Mutex<Vec<Instant>>>);

impl embedder_traits::EventLoopWaker for StampWaker {
    fn clone_box(&self) -> Box<dyn embedder_traits::EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        if let Ok(mut sent) = self.0.lock() {
            sent.push(Instant::now());
        }
    }
}

// ── Paint ───────────────────────────────────────────────────────────────────

/// A font layout added for paint: the bundled name it was added by, or `None`
/// for raw bytes (`AddFont`, a web font's form).
pub struct AddedFont {
    pub key: FontKey,
    pub name: Option<String>,
    /// Whether `neo-font-store` has a font by that name.
    pub bundled: bool,
}

/// One display list layout sent, as S3 keeps it: its send stamp, its
/// descriptor, and the two receivers its info and data arrive on.
pub type KeptList = (
    Instant,
    BuiltDisplayListDescriptor,
    GenericReceiver<PaintDisplayListInfo>,
    GenericReceiver<SerializableDisplayListPayload>,
);

/// What layout sent to paint, recorded by the paint host (S2). S1 records the
/// same and doesn't look at it.
#[derive(Default)]
pub struct PaintLog {
    /// When each `SendDisplayList` arrived.
    pub display_lists: Vec<Instant>,
    /// Whether to keep each display list's descriptor and receivers for
    /// drawing (S3). Off, they are dropped, as S1's and S2's hosts do.
    pub keep_lists: bool,
    /// The kept display lists, oldest first, each with its send stamp. The
    /// info and data arrive on the receivers after `SendDisplayList`'s send
    /// returns, so they are read later, outside the paint callback (L3's
    /// rule, `neo-static-page` `lib.rs:54`).
    pub kept: Vec<KeptList>,
    pub fonts: Vec<AddedFont>,
    /// Each font instance: its font's key and its size in px.
    pub instances: Vec<(FontKey, f32)>,
    /// Every message kind seen, in order of first sight (T3's discriminator).
    pub kinds: Vec<&'static str>,
}

impl PaintLog {
    /// The name a font key was added by, if any.
    pub fn font_name(&self, key: FontKey) -> Option<&str> {
        self.fonts
            .iter()
            .find(|f| f.key == key)
            .and_then(|f| f.name.as_deref())
    }
}

fn kind(msg: &PaintMessage) -> &'static str {
    match msg {
        PaintMessage::GenerateFontKeys(..) => "GenerateFontKeys",
        PaintMessage::GenerateImageKey(..) => "GenerateImageKey",
        PaintMessage::SendDisplayList { .. } => "SendDisplayList",
        PaintMessage::AddFont(..) => "AddFont",
        PaintMessage::AddSystemFont(..) => "AddSystemFont",
        PaintMessage::AddFontInstance(..) => "AddFontInstance",
        PaintMessage::UpdateEpoch { .. } => "UpdateEpoch",
        PaintMessage::SendInitialTransaction(..) => "SendInitialTransaction",
        PaintMessage::GenerateFrame(..) => "GenerateFrame",
        PaintMessage::Viewport(..) => "Viewport",
        _ => "other",
    }
}

/// Paint for one pipeline: fresh keys from one namespace answer every request
/// that carries a reply (paint blocks on them: S1's fifth run, after the
/// oracle passed, panicked on dropped `GenerateFontKeys` replies); everything
/// else is recorded and dropped.
fn paint_api(log: Arc<Mutex<PaintLog>>) -> CrossProcessPaintApi {
    let mut next_key = 0u32;
    CrossProcessPaintApi::new(
        GenericCallback::new(move |msg| {
            const NAMESPACE: IdNamespace = IdNamespace(1);
            let mut key = || {
                next_key += 1;
                next_key
            };
            let Ok(msg) = msg else { return };
            let mut log = log.lock().expect("the paint log");
            let k = kind(&msg);
            if !log.kinds.contains(&k) {
                log.kinds.push(k);
            }
            match msg {
                PaintMessage::GenerateFontKeys(fonts, instances, reply, _painter) => {
                    let f = (0..fonts).map(|_| FontKey::new(NAMESPACE, key())).collect();
                    let i = (0..instances)
                        .map(|_| FontInstanceKey::new(NAMESPACE, key()))
                        .collect();
                    let _ = reply.send((f, i));
                }
                PaintMessage::GenerateImageKey(_webview, reply) => {
                    let _ = reply.send(ImageKey::new(NAMESPACE, key()));
                }
                // The display list's info and data arrive on the two
                // receivers after this message. S1 and S2 drop them (how S1's
                // host has always answered); S3 keeps them to draw.
                PaintMessage::SendDisplayList {
                    display_list_descriptor,
                    display_list_info_receiver,
                    display_list_data_receiver,
                    ..
                } => {
                    let now = Instant::now();
                    log.display_lists.push(now);
                    if log.keep_lists {
                        log.kept.push((
                            now,
                            display_list_descriptor,
                            display_list_info_receiver,
                            display_list_data_receiver,
                        ));
                    }
                }
                // A bundled font arrives by its `neo-font-store` name (our
                // `LocalFontIdentifier::native_font_handle`).
                PaintMessage::AddSystemFont(_painter, key, handle) => {
                    let name = handle.path.to_string_lossy().into_owned();
                    let bundled = neo_font_store::bytes(&name).is_some();
                    log.fonts.push(AddedFont {
                        key,
                        name: Some(name),
                        bundled,
                    });
                }
                PaintMessage::AddFont(_painter, key, _data, _index) => log.fonts.push(AddedFont {
                    key,
                    name: None,
                    bundled: false,
                }),
                PaintMessage::AddFontInstance(_painter, _key, font_key, size, ..) => {
                    log.instances.push((font_key, size));
                }
                _ => {}
            }
        })
        .expect("an in-process callback"),
    )
}

// ── The host ────────────────────────────────────────────────────────────────

/// OT-61 N1: something that answers the resource channel in place of the
/// refusing stub (the fetch shim, `fetch_shim.rs`). Without one, the host
/// logs each request and answers nothing, as S1-S3's always has.
pub trait ResourceHook {
    /// One message from the script thread's resource channel.
    fn request(&mut self, msg: CoreResourceMsg);
    /// One pass of the hook's own work (the broker's replies), on the pump.
    fn poll(&mut self);
}

/// What the host has seen from the script thread so far.
#[derive(Default)]
pub struct Observed {
    /// Every `console.*` text, in order.
    pub console: Vec<String>,
    /// When the script thread sent the first `console.*` message (its
    /// embedder send's stamp). S2's script logs right after its mutation, so
    /// this is check 7's anchor.
    pub console_at: Option<Instant>,
    /// Every console message's send stamp, in the order of `console`.
    pub console_stamps: Vec<Instant>,
    /// When the host sent the script thread anything after `SpawnPipeline`
    /// (S3's CP-58 discriminator: with none, only the script thread's own
    /// timer can have asked for a rendering update).
    pub sent_to_script: Vec<Instant>,
    /// When the script thread sent `LoadStatus::Complete` (its embedder
    /// send's stamp, not when the host polled it).
    pub complete_at: Option<Instant>,
    pub statuses: Vec<LoadStatus>,
    /// Requests that reached the refusing resource stub.
    pub requests: Vec<String>,
}

/// One script thread, one pipeline, and the host's ends of its channels.
pub struct Host {
    tag: &'static str,
    to_script: GenericSender<ScriptThreadMessage>,
    handle: JoinHandle<()>,
    font_proxy: fonts::SystemFontServiceProxy,
    constellation_port: GenericReceiver<(WebViewId, PipelineId, ScriptToConstellationMessage)>,
    core_resource_port: GenericReceiver<CoreResourceMsg>,
    namespace_port: GenericReceiver<PipelineNamespaceRequest>,
    embedder_port: Receiver<EmbedderMsg>,
    /// When each embedder message was sent, in order (`StampWaker`).
    embedder_sent: Arc<Mutex<Vec<Instant>>>,
    /// How many embedder messages the host has taken.
    embedder_taken: usize,
    pub paint: Arc<Mutex<PaintLog>>,
    pub seen: Observed,
    /// N1: answers the resource channel, and with it the host answers
    /// `JointSessionHistoryLength` (one entry: N1 never navigates twice).
    hook: Option<Box<dyn ResourceHook>>,
}

impl Host {
    /// `ScriptThread::create` with S1 THINK §3's answers. SpiderMonkey must
    /// already be initialized (`script::init`), as Servo's embedder does once.
    pub fn create(tag: &'static str) -> Host {
        let paint = Arc::new(Mutex::new(PaintLog::default()));
        let paint_api = paint_api(paint.clone());
        let (memory_sender, _memory_port) = generic_channel::channel().expect("a channel");
        let memory_profiler = profile_traits::mem::ProfilerChan(memory_sender);
        let font_service =
            fonts::SystemFontService::spawn(paint_api.clone(), memory_profiler.clone());
        // The host keeps a proxy so it can stop the service, as Servo's
        // constellation does at shutdown. Without it the service thread panics
        // on a dropped channel while the process exits (S1's sixth QEMU run,
        // exit 134).
        let font_proxy = font_service.to_proxy();

        // Stubs that refuse: nobody answers these channels (S1 THINK §3).
        let (core_resource, core_resource_port) = generic_channel::channel().expect("a channel");
        let (client_storage, _p1) = generic_channel::channel().expect("a channel");
        let (idb, _p2) = generic_channel::channel().expect("a channel");
        let (web_storage, _p3) = generic_channel::channel().expect("a channel");
        let (cache_storage, _p4) = generic_channel::channel().expect("a channel");
        let (namespace_sender, namespace_port) = generic_channel::channel().expect("a channel");

        let (to_script, script_port) = generic_channel::channel().expect("a channel");
        let (to_constellation, constellation_port) = generic_channel::channel().expect("a channel");
        let (embedder_sender, embedder_port) = crossbeam_channel::unbounded();
        let embedder_sent = Arc::new(Mutex::new(Vec::new()));

        let state = InitialScriptState {
            id: ScriptEventLoopId::new(),
            namespace_request_sender: namespace_sender,
            constellation_to_script_sender: to_script.clone(),
            constellation_to_script_receiver: script_port,
            script_to_constellation_sender: to_constellation,
            script_to_embedder_sender: ScriptToEmbedderChan::new(
                embedder_sender,
                Box::new(StampWaker(embedder_sent.clone())),
            ),
            system_font_service: font_service,
            resource_threads: ResourceThreads::new(core_resource),
            storage_threads: StorageThreads::new(client_storage, idb, web_storage, cache_storage),
            time_profiler_sender: profile_traits::time::ProfilerChan(None),
            memory_profiler_sender: memory_profiler,
            pipeline_namespace_id: PipelineNamespaceId(1),
            webxr_registry: None,
            cross_process_paint_api: paint_api,
            player_context: media::WindowGLContext::inactive(),
            privileged_urls: Vec::new(),
            user_contents_for_manager_id: Default::default(),
            online: false,
        };

        let handle = script::ScriptThread::create(
            state,
            Arc::new(layout::LayoutFactoryImpl()),
            Arc::new(NoImagesFactory),
            Box::new(NoHangMonitor),
        );
        Host {
            tag,
            to_script,
            handle,
            font_proxy,
            constellation_port,
            core_resource_port,
            namespace_port,
            embedder_port,
            embedder_sent,
            embedder_taken: 0,
            paint,
            seen: Observed::default(),
            hook: None,
        }
    }

    /// OT-61 N1: hand the resource channel to `hook` from now on.
    pub fn attach(&mut self, hook: Box<dyn ResourceHook>) {
        self.hook = Some(hook);
    }

    /// OT-61 N1: `SpawnPipeline` with a top-level load of `url`, which the
    /// script thread fetches itself (`pre_page_load`), in the same 800 × 600
    /// viewport as [`Host::spawn`]. Whether the message was sent.
    pub fn spawn_url(&self, url: &str) -> bool {
        let Ok(url) = ServoUrl::parse(url) else {
            return false;
        };
        let load_data = LoadData::new_for_new_unrelated_webview(url);
        let viewport = ViewportDetails {
            size: Size2D::new(800.0, 600.0),
            hidpi_scale_factor: Scale::new(1.0),
            device_size: Size2D::new(800.0, 600.0),
        };
        let info = NewPipelineInfo {
            webview_state: WebViewState {
                id: TEST_WEBVIEW_ID,
                theme: std::cell::Cell::new(Theme::Light),
                has_system_focus: std::cell::Cell::new(true),
            },
            parent_info: None,
            new_pipeline_id: TEST_PIPELINE_ID,
            browsing_context_id: TEST_BROWSING_CONTEXT_ID,
            opener: None,
            load_data,
            viewport_details: viewport,
            user_content_manager_id: None,
            target_snapshot_params: TargetSnapshotParams::default(),
            frame_name: None,
        };
        self.to_script
            .send(ScriptThreadMessage::SpawnPipeline(info))
            .is_ok()
    }

    /// Send `SpawnPipeline` with `page` as `about:srcdoc`, in an 800 × 600
    /// viewport at scale 1. Whether the message was sent.
    pub fn spawn(&self, page: String) -> bool {
        self.spawn_sized(page, 800.0, 600.0)
    }

    /// [`Host::spawn`] in a `width` × `height` viewport (OT-61 S4a: the
    /// browser app's 640 × 400 window).
    pub fn spawn_sized(&self, page: String, width: f32, height: f32) -> bool {
        let mut load_data =
            LoadData::new_for_new_unrelated_webview(ServoUrl::parse("about:srcdoc").expect("url"));
        load_data.srcdoc = page;
        // HTML asserts about:srcdoc has a source origin (`navigation.rs:303`,
        // S1's third QEMU run's panic). Ours embeds in nothing, so the load
        // carries an opaque one: the page is same-origin with nothing.
        load_data.load_origin =
            LoadOrigin::Script(MutableOrigin::new(ImmutableOrigin::new_opaque()).snapshot());
        // And an about base URL, which a srcdoc document takes from its parent
        // (`document.rs:1292`, S1's fourth run's panic). The page has no
        // relative URL, so about:blank: it resolves nothing anywhere.
        load_data.about_base_url = Some(ServoUrl::parse("about:blank").expect("url"));
        let viewport = ViewportDetails {
            size: Size2D::new(width, height),
            hidpi_scale_factor: Scale::new(1.0),
            device_size: Size2D::new(width, height),
        };
        let info = NewPipelineInfo {
            webview_state: WebViewState {
                id: TEST_WEBVIEW_ID,
                theme: std::cell::Cell::new(Theme::Light),
                has_system_focus: std::cell::Cell::new(true),
            },
            parent_info: None,
            new_pipeline_id: TEST_PIPELINE_ID,
            browsing_context_id: TEST_BROWSING_CONTEXT_ID,
            opener: None,
            load_data,
            viewport_details: viewport,
            user_content_manager_id: None,
            target_snapshot_params: TargetSnapshotParams::default(),
            frame_name: None,
        };
        self.to_script
            .send(ScriptThreadMessage::SpawnPipeline(info))
            .is_ok()
    }

    /// Play the constellation and the embedder for the one pipeline, logging
    /// every message, until `done` holds or `timeout` passes.
    pub fn pump(&mut self, timeout: Duration, done: impl Fn(&Observed, &PaintLog) -> bool) {
        let tag = self.tag;
        let deadline = Instant::now() + timeout;
        loop {
            {
                let paint = self.paint.lock().expect("the paint log");
                if done(&self.seen, &paint) || Instant::now() >= deadline {
                    return;
                }
            }
            while let Ok(msg) = self.constellation_port.try_recv() {
                let (_webview, pipeline, msg) = msg;
                println!("{tag} script->constellation: {msg:?}");
                // N1: `history.length` waits on this answer
                // (`history.rs:353-372`). One entry: the probe's one load.
                if self.hook.is_some()
                    && let ScriptToConstellationMessage::JointSessionHistoryLength(reply) = &msg
                {
                    let sent = reply.send(1).is_ok();
                    println!(
                        "{tag} constellation->script: JointSessionHistoryLength = 1 (sent: {sent})"
                    );
                    continue;
                }
                // The constellation's answer to ActivateDocument: the document
                // becomes the active one and is told it is fully active
                // (`change_session_history` -> `update_activity` ->
                // SetDocumentActivity). Until then the script thread holds
                // back the document's queued tasks, the load event among them
                // (S1's eighth QEMU run: statuses [Started, HeadParsed], no
                // fetches).
                if matches!(msg, ScriptToConstellationMessage::ActivateDocument) {
                    let _ = self
                        .to_script
                        .send(ScriptThreadMessage::SetDocumentActivity(
                            pipeline,
                            DocumentActivity::FullyActive,
                        ));
                    self.seen.sent_to_script.push(Instant::now());
                    println!("{tag} constellation->script: SetDocumentActivity(FullyActive)");
                }
            }
            while let Ok(msg) = self.core_resource_port.try_recv() {
                let mut m = format!("{msg:?}");
                m.truncate(240);
                println!("{tag} resource request: {m}");
                self.seen.requests.push(m);
                if let Some(hook) = self.hook.as_mut() {
                    hook.request(msg);
                }
            }
            if let Some(hook) = self.hook.as_mut() {
                hook.poll();
            }
            while let Ok(msg) = self.namespace_port.try_recv() {
                println!("{tag} namespace request: {msg:?}");
            }
            while let Ok(msg) = self.embedder_port.try_recv() {
                // The message's send stamp. Its wake runs right after the
                // send, so the host can take the message a moment before the
                // stamp is pushed: wait for it (bounded) rather than stamp it
                // late with the host's own clock.
                let sent = self.send_stamp(self.embedder_taken);
                self.embedder_taken += 1;
                match msg {
                    EmbedderMsg::ShowConsoleApiMessage(_, level, text) => {
                        println!("{tag} console.{level:?}: {text}");
                        self.seen.console.push(text);
                        self.seen.console_stamps.push(sent);
                        if self.seen.console_at.is_none() {
                            self.seen.console_at = Some(sent);
                        }
                    }
                    EmbedderMsg::NotifyLoadStatusChanged(_, status) => {
                        println!("{tag} script->embedder: NotifyLoadStatusChanged({status:?})");
                        if status == LoadStatus::Complete && self.seen.complete_at.is_none() {
                            self.seen.complete_at = Some(sent);
                        }
                        self.seen.statuses.push(status);
                    }
                    other => println!("{tag} script->embedder: {other:?}"),
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// OT-61 S3b: play the compositor for one input event at CSS (`x`, `y`)
    /// of the one pipeline. Its hit test is that viewport point, at scale 1
    /// with no scroll, as a compositor's is for a page with no iframes:
    /// script takes only `point_in_viewport` from it and runs its own element
    /// hit test there (`window.rs`, `hit_test_from_input_event`). `pressed` is
    /// the button state after the event, as the constellation sets it (Servo's
    /// own tap: `Primary` for the press, empty for the release,
    /// `document_event_handler.rs`, `synthesize_compatibility_mouse_events`).
    /// Whether the message was sent.
    pub fn send_input(
        &mut self,
        event: embedder_traits::InputEvent,
        x: f32,
        y: f32,
        pressed: script_traits::MouseButtons,
    ) -> bool {
        let hit = embedder_traits::PaintHitTestResult {
            pipeline_id: TEST_PIPELINE_ID,
            point_in_viewport: euclid::Point2D::new(x, y),
            external_scroll_id: TEST_PIPELINE_ID.root_scroll_id(),
        };
        let event = script_traits::ConstellationInputEvent {
            hit_test_result: Some(hit),
            pressed_mouse_buttons: pressed,
            active_keyboard_modifiers: keyboard_types::Modifiers::empty(),
            event: event.into(),
        };
        let sent = self
            .to_script
            .send(ScriptThreadMessage::SendInputEvent(
                TEST_WEBVIEW_ID,
                TEST_PIPELINE_ID,
                event,
            ))
            .is_ok();
        self.seen.sent_to_script.push(Instant::now());
        sent
    }

    /// The send stamp of the `n`-th embedder message, waiting up to 1 s for
    /// its wake; the host's own clock only if it never comes (which would be
    /// printed).
    fn send_stamp(&self, n: usize) -> Instant {
        let until = Instant::now() + Duration::from_secs(1);
        loop {
            if let Some(t) = self
                .embedder_sent
                .lock()
                .ok()
                .and_then(|s| s.get(n).copied())
            {
                return t;
            }
            if Instant::now() >= until {
                println!("{} embedder message {n} had no send stamp", self.tag);
                return Instant::now();
            }
            std::thread::yield_now();
        }
    }

    /// Print the load statuses and the refused requests (check 5's
    /// discriminator in S1). Printed after the wait, so a kernel trace dump
    /// during it can't push them out of the log.
    pub fn print_load_log(&self) {
        let tag = self.tag;
        println!("{tag} load statuses: {:?}", self.seen.statuses);
        println!("{tag} resource requests: {}", self.seen.requests.len());
        for r in &self.seen.requests {
            println!("{tag}   {r}");
        }
    }

    /// `ExitScriptThread`, then the font service, last, as the constellation
    /// does: `exit` sends Exit and waits for the service's reply. Whether the
    /// script thread joined.
    pub fn exit(self) -> bool {
        let _ = self.to_script.send(ScriptThreadMessage::ExitScriptThread);
        let joined = self.handle.join().is_ok();
        self.font_proxy.exit();
        joined
    }
}

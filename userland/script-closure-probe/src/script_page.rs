// SPDX-License-Identifier: MPL-2.0
//! OT-61 S1: Servo's own `ScriptThread` runs one inline script
//! in our process, with no layout (docs/THINK-2026-12-02-ot61-s1-script-thread.md).
//!
//! The page arrives as `about:srcdoc` inside the one `SpawnPipeline` message
//! (loaded synchronously; nothing is fetched). Every other input of
//! `ScriptThread::create` is answered in process or by a stub that refuses
//! (THINK §3). The host plays the constellation for this one pipeline only:
//! it logs every message the script thread sends, which is the run's
//! discriminator. The oracle is the `console.log` text the page's script sends
//! to the embedder, compared byte for byte with a hand-derived serialization
//! (THINK §4).
#![no_main]
#![feature(random)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use background_hang_monitor_api::{
    BackgroundHangMonitor, BackgroundHangMonitorClone, BackgroundHangMonitorExitSignal,
    BackgroundHangMonitorRegister, HangAnnotation, MonitoredComponentId,
};
use embedder_traits::{EmbedderMsg, LoadStatus, ScriptToEmbedderChan, Theme, ViewportDetails};
use euclid::{Scale, Size2D};
use layout_api::ScriptThreadFactory;
use net_traits::image_cache::{
    FontResolver, Image, ImageCache, ImageCacheFactory, ImageCacheResponseCallback,
    ImageCacheResult, ImageLoadListener, PendingImageId, RasterizationResult, VectorImageId,
};
use net_traits::request::CorsSettings;
use net_traits::{FetchResponseMsg, ResourceThreads};
use paint_api::{CrossProcessPaintApi, PaintMessage};
use pixels::RasterImage;
use profile_traits::mem::Report;
use script_traits::{
    DocumentActivity, InitialScriptState, NewPipelineInfo, ScriptThreadMessage, WebViewState,
};
use servo_base::generic_channel::{self, GenericCallback};
use servo_base::id::{
    PipelineId, PipelineNamespaceId, ScriptEventLoopId, TEST_BROWSING_CONTEXT_ID, TEST_PIPELINE_ID,
    TEST_WEBVIEW_ID,
};
use servo_constellation_traits::{
    LoadData, LoadOrigin, ScriptToConstellationMessage, TargetSnapshotParams,
};
use servo_malloc_size_of::MallocSizeOfOps;
use servo_url::{ImmutableOrigin, MutableOrigin, ServoUrl};
use storage_traits::StorageThreads;
use uuid::Uuid;
use webrender_api::units::DeviceIntSize;
use webrender_api::{FontInstanceKey, FontKey, IdNamespace, ImageKey};

const TAG: &str = "[ script-page ]";

/// The page's one script, `S` in THINK §4.
const SCRIPT: &str = r#"const p=document.createElement("p");p.id="b";p.textContent="two";document.body.appendChild(p);document.getElementById("a").setAttribute("class","x");console.log(document.documentElement.outerHTML)"#;

fn page() -> String {
    format!(
        "<!doctype html><html><head></head><body><p id=a>one</p><script>{SCRIPT}</script></body></html>"
    )
}

/// THINK §4's expected string, derived by hand from HTML's serialization.
/// One fixed literal, script text spelled out: it shares nothing with
/// `SCRIPT` or `page()`, so an edit to the page can't carry the oracle along.
const EXPECTED: &str = r#"<html><head></head><body><p id="a" class="x">one</p><script>const p=document.createElement("p");p.id="b";p.textContent="two";document.body.appendChild(p);document.getElementById("a").setAttribute("class","x");console.log(document.documentElement.outerHTML)</script><p id="b">two</p></body></html>"#;

/// Whether `n` occurs in `h` at byte `at`, at compile time.
const fn occurs_at(h: &[u8], at: usize, n: &[u8]) -> bool {
    if at + n.len() > h.len() {
        return false;
    }
    let mut j = 0;
    while j < n.len() {
        if h[at + j] != n[j] {
            return false;
        }
        j += 1;
    }
    true
}

/// Whether `hay` contains `<script>`, then `body`, then `</script>`, with
/// nothing between them, at compile time.
const fn contains_script(hay: &str, body: &str) -> bool {
    let (h, b) = (hay.as_bytes(), body.as_bytes());
    let (open, close) = (b"<script>".as_slice(), b"</script>".as_slice());
    let mut i = 0;
    while i < h.len() {
        if occurs_at(h, i, open)
            && occurs_at(h, i + open.len(), b)
            && occurs_at(h, i + open.len() + b.len(), close)
        {
            return true;
        }
        i += 1;
    }
    false
}

// A script edit must fail the build here, not be followed by the oracle:
// whoever changes `SCRIPT` re-derives `EXPECTED` by hand. The script element
// must hold exactly `SCRIPT` (OT-61 S1b: a substring match alone would pass
// with SCRIPT somewhere else in the page).
const _: () = assert!(
    contains_script(EXPECTED, SCRIPT),
    "EXPECTED no longer has <script>SCRIPT</script> verbatim: re-derive it by hand (THINK §4)"
);

fn check(code: i32, what: &str, ok: bool) {
    if ok {
        println!("{TAG} ok({code}) {what}");
    } else {
        println!("{TAG} FAIL({code}) {what}");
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

// ── Stubs (THINK §3) ────────────────────────────────────────────────────────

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
        _webview_id: servo_base::id::WebViewId,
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

struct NoWaker;

impl embedder_traits::EventLoopWaker for NoWaker {
    fn clone_box(&self) -> Box<dyn embedder_traits::EventLoopWaker> {
        Box::new(NoWaker)
    }
    fn wake(&self) {}
}

// ── The run ─────────────────────────────────────────────────────────────────

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    neo_crt::init();
    println!("{TAG} start: servo-script 0.8.0's ScriptThread, one srcdoc page, no layout");
    // The first QEMU run faulted ~205 KiB below the initial stack's top, the
    // same rip every attempt: the boot thread's stack is too small for
    // Servo's set-up in a debug build. The host runs on a thread with a
    // 15 MiB stack instead (Servo's script thread asks for 8 MiB; the kernel
    // caps one stack at MAX_MAP_REGION_SIZE, 16 MiB, and 64 MiB was refused
    // with EINVAL).
    let host = std::thread::Builder::new()
        .name("script-page-host".into())
        .stack_size(15 << 20)
        .spawn(host)
        .expect("the host thread");
    let code = host.join().unwrap_or(101);
    std::process::exit(code)
}

fn host() -> i32 {
    // SpiderMonkey for this process, kept alive for the run (Servo's embedder
    // does the same once).
    let _js = script::init();

    // Paint: S1 paints nothing, but the font service and the image cache ask
    // paint for keys and block on the reply (`paint-api` `lib.rs:507`; the
    // fifth run's panic, after the oracle passed, came from dropping those
    // replies). Fresh keys answer them, as L2's paint host does; everything
    // else is dropped.
    let mut next_key = 0u32;
    let paint_api = CrossProcessPaintApi::new(
        GenericCallback::new(move |msg| {
            const NAMESPACE: IdNamespace = IdNamespace(1);
            let mut key = || {
                next_key += 1;
                next_key
            };
            match msg {
                Ok(PaintMessage::GenerateFontKeys(fonts, instances, reply, _painter)) => {
                    let f = (0..fonts).map(|_| FontKey::new(NAMESPACE, key())).collect();
                    let i = (0..instances)
                        .map(|_| FontInstanceKey::new(NAMESPACE, key()))
                        .collect();
                    let _ = reply.send((f, i));
                }
                Ok(PaintMessage::GenerateImageKey(_webview, reply)) => {
                    let _ = reply.send(ImageKey::new(NAMESPACE, key()));
                }
                _ => {}
            }
        })
        .expect("an in-process callback"),
    );
    let (memory_sender, _memory_port) = generic_channel::channel().expect("a channel");
    let memory_profiler = profile_traits::mem::ProfilerChan(memory_sender);
    let font_service = fonts::SystemFontService::spawn(paint_api.clone(), memory_profiler.clone());
    // The host keeps a proxy so it can stop the service, as Servo's
    // constellation does at shutdown. Without it the service thread panics on a
    // dropped channel while the process exits (the sixth QEMU run, exit 134).
    let font_proxy = font_service.to_proxy();

    // Stubs that refuse: nobody answers these channels (THINK §3).
    let (core_resource, core_resource_port) = generic_channel::channel().expect("a channel");
    let (client_storage, _p1) = generic_channel::channel().expect("a channel");
    let (idb, _p2) = generic_channel::channel().expect("a channel");
    let (web_storage, _p3) = generic_channel::channel().expect("a channel");
    let (cache_storage, _p4) = generic_channel::channel().expect("a channel");
    let (namespace_sender, namespace_port) = generic_channel::channel().expect("a channel");

    let (to_script, script_port) = generic_channel::channel().expect("a channel");
    let (to_constellation, constellation_port) = generic_channel::channel().expect("a channel");
    let (embedder_sender, embedder_port) = crossbeam_channel::unbounded();

    let state = InitialScriptState {
        id: ScriptEventLoopId::new(),
        namespace_request_sender: namespace_sender,
        constellation_to_script_sender: to_script.clone(),
        constellation_to_script_receiver: script_port,
        script_to_constellation_sender: to_constellation,
        script_to_embedder_sender: ScriptToEmbedderChan::new(embedder_sender, Box::new(NoWaker)),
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
    check(1, "ScriptThread::create returned", true);

    let mut load_data =
        LoadData::new_for_new_unrelated_webview(ServoUrl::parse("about:srcdoc").expect("url"));
    load_data.srcdoc = page();
    // HTML asserts about:srcdoc has a source origin (`navigation.rs:303`, the
    // third QEMU run's panic). Ours embeds in nothing, so the load carries an
    // opaque one: the page is same-origin with nothing.
    load_data.load_origin =
        LoadOrigin::Script(MutableOrigin::new(ImmutableOrigin::new_opaque()).snapshot());
    // And an about base URL, which a srcdoc document takes from its parent
    // (`document.rs:1292`, the fourth run's panic). The page has no relative
    // URL, so about:blank: it resolves nothing anywhere.
    load_data.about_base_url = Some(ServoUrl::parse("about:blank").expect("url"));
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
    let sent = to_script
        .send(ScriptThreadMessage::SpawnPipeline(info))
        .is_ok();
    check(2, "SpawnPipeline with the srcdoc page was sent", sent);

    // Play the constellation and the embedder for one pipeline, logging every
    // message, until the console line and the load's completion arrive (or
    // 60 s pass).
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut console = None;
    let mut complete = false;
    // Check 5's discriminator: every load status, and every request that
    // reached the refusing resource stub (a fetch nobody answers would block
    // the load event). Printed again after the wait, so a kernel trace dump
    // during it can't push them out of the log.
    let mut statuses = Vec::new();
    let mut requests: Vec<String> = Vec::new();
    while Instant::now() < deadline && (console.is_none() || !complete) {
        while let Ok(msg) = constellation_port.try_recv() {
            let (_webview, pipeline, msg) = msg;
            println!("{TAG} script->constellation: {msg:?}");
            // The constellation's answer to ActivateDocument: the document
            // becomes the active one and is told it is fully active
            // (`change_session_history` -> `update_activity` ->
            // SetDocumentActivity). Until then the script thread holds back
            // the document's queued tasks, the load event among them (the
            // eighth QEMU run: statuses [Started, HeadParsed], no fetches).
            if matches!(msg, ScriptToConstellationMessage::ActivateDocument) {
                let _ = to_script.send(ScriptThreadMessage::SetDocumentActivity(
                    pipeline,
                    DocumentActivity::FullyActive,
                ));
                println!("{TAG} constellation->script: SetDocumentActivity(FullyActive)");
            }
        }
        while let Ok(msg) = core_resource_port.try_recv() {
            let mut m = format!("{msg:?}");
            m.truncate(240);
            println!("{TAG} resource request: {m}");
            requests.push(m);
        }
        while let Ok(msg) = namespace_port.try_recv() {
            println!("{TAG} namespace request: {msg:?}");
        }
        while let Ok(msg) = embedder_port.try_recv() {
            match msg {
                EmbedderMsg::ShowConsoleApiMessage(_, level, text) => {
                    println!("{TAG} console.{level:?}: {text}");
                    console = Some(text);
                }
                EmbedderMsg::NotifyLoadStatusChanged(_, status) => {
                    println!("{TAG} script->embedder: NotifyLoadStatusChanged({status:?})");
                    complete |= status == LoadStatus::Complete;
                    statuses.push(status);
                }
                other => println!("{TAG} script->embedder: {other:?}"),
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    check(
        3,
        "the page's console.log arrived on the embedder channel",
        console.is_some(),
    );
    let got = console.unwrap_or_default();
    let want = EXPECTED;
    if got != want {
        println!("{TAG} want: {want}");
        println!("{TAG} got:  {got}");
    }
    check(
        4,
        "outerHTML == the hand-derived serialization (byte for byte)",
        got == want,
    );

    println!("{TAG} load statuses: {statuses:?}");
    println!("{TAG} resource requests: {}", requests.len());
    for r in &requests {
        println!("{TAG}   {r}");
    }
    check(5, "the load completed (LoadStatus::Complete)", complete);

    let _ = to_script.send(ScriptThreadMessage::ExitScriptThread);
    let joined = handle.join().is_ok();
    // Then the font service, last, as the constellation does: `exit` sends
    // Exit and waits for the service's reply.
    font_proxy.exit();
    check(
        6,
        "ExitScriptThread: the script thread joined, then the font service exited",
        joined,
    );
    println!("{TAG} done");
    0
}

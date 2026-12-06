// SPDX-License-Identifier: MPL-2.0
//! OT-88 F1b: the Files window (`docs/THINK-2026-10-29-ot88-app-model.md`
//! §2.4, §4.3; `Plans/DISPATCH-2026-12-04-seat-j-f1b-files-app.md`),
//! `neo-worker` built with `files-app`.
//!
//! The WM spawns it with its session channel (`MAIN`, handle 0), a
//! placeholder at 1 (file I/O reserves index 1 for stdout) and **one
//! directory cap, its root**, at [`FILES_ROOT_HANDLE`]: a K1b scope on
//! [`FILES_ROOT`] with READ, WRITE, LOOKUP and READDIR. Every open it makes
//! is a root-form path at or beneath that root ([`Volume`]), so the kernel
//! refuses anything else; it never forms a path above it.
//!
//! It runs the same ADR-073 handshake as the editor, then serves turns:
//! keys and pointer events into [`neo_files::window::FilesWindow`] (over
//! `files-core`, F1a), a repaint and one commit after each batch. Each turn
//! in front starts with a fresh listing, so a change another app made (the
//! editor's save, a rename) shows.
//!
//! **"Open with" (THINK §4.3, E2b):** for a file `files-core` maps to the
//! editor, it opens the name from its own root with the rights the editor's
//! manifest names, sends `OP_OPEN_WITH {module, name_len, rights}` and the
//! name on its surface channel, and, when the broker answers `R`, grants
//! that one handle. The broker's reply is shown in the window. Files closes
//! its own copy either way, and never grants its directory.
//!
//! Single-threaded: no lock, no atomic shared with another thread.

use alloc::string::String;
use alloc::vec::Vec;
use files_core::fs::{DirEntry, Fs, FsError, Kind, Rights, Stat};
use files_core::{Files, OpenRequest};
use libneo::atrium_launch::{
    FILES_BUFFER_PROVENANCE, FILES_NAMESPACE, FILES_ROOT, FILES_ROOT_HANDLE,
};
use libneo::atrium_protocol::{
    CommitDamage, CreateSurface, FOCUS_REASON_USER_ACTIVATION, FocusRequest, Identity,
    ImportAttachBuffer, OP_COMMIT_DAMAGE, OP_CREATE_SURFACE, OP_FOCUS_REQUEST,
    OP_IMPORT_ATTACH_BUFFER, OP_OPEN_WITH, OPEN_WITH_READY, OpenWith, REPLY_LEN, ROLE_TEXT,
    Request, decode_reply, encode_request,
};
use libneo::handle_info::HandleKind;
use libneo::wait_abi::{WAIT_KIND_INPUT, WaitItem};
use libneo::{
    ATRIUM_FOCUS_ACTIVATE, ATRIUM_MAP_READ, ATRIUM_PRESENT, ATRIUM_QUERY, CLOCK_MONOTONIC,
    CapRights, EAGAIN, EPERM, EPIPE, FORMAT_XRGB8888_LE, FileHandle, FileRights, Handle,
    INPUT_EVENT_V1_LEN, encode_buffer_desc, encode_damage_rect, meta_rights,
    sys_buffer_commit_damage, sys_buffer_create, sys_buffer_map, sys_clock_gettime, sys_grant,
    sys_handle_info, sys_input_focus_create, sys_input_focus_mint_activator, sys_input_focus_recv,
    sys_recv, sys_send, sys_try_recv, sys_wait_any,
};
use neo_files::paint::{self, HEIGHT, WIDTH};
use neo_files::window::{self, FilesWindow, Outcome};

// The broker's answers neo-files names are libneo's; and the rights it
// asks the editor's file with are the editor's manifest's.
const _: () = {
    use libneo::atrium_protocol as p;
    assert!(window::STATUS_MODULE == p::STATUS_OPEN_WITH_MODULE);
    assert!(window::STATUS_RIGHTS == p::STATUS_OPEN_WITH_RIGHTS);
    assert!(window::STATUS_HANDLE == p::STATUS_OPEN_WITH_HANDLE);
    assert!(window::STATUS_RUNNING == p::STATUS_OPEN_WITH_RUNNING);
    assert!(window::STATUS_LAUNCH == p::STATUS_OPEN_WITH_LAUNCH);
    assert!(files_core::open_with::MODULE_EDITOR as u32 == libneo::atrium_launch::MODULE_EDITOR);
    assert!(Rights::READ.0 == FileRights::READ.0);
    assert!(Rights::WRITE.0 == FileRights::WRITE.0);
    assert!(Rights::LOOKUP.0 == FileRights::LOOKUP.0);
    assert!(Rights::READDIR.0 == FileRights::READDIR.0);
    assert!(paint::WIDTH == neo_editor::view::WIDTH);
};

const MAIN: Handle = Handle(0);

/// The buffer the WM imports: the window's own size, or, for a WM with
/// `desktop-resize`, the largest client a resize can configure, with the
/// window at its top left (as the editor's).
#[cfg(not(feature = "files-desktop-resize"))]
const BUFFER_W: usize = WIDTH;
#[cfg(not(feature = "files-desktop-resize"))]
const BUFFER_H: usize = HEIGHT;
#[cfg(feature = "files-desktop-resize")]
const BUFFER_W: usize = 1280;
#[cfg(feature = "files-desktop-resize")]
const BUFFER_H: usize = 800;
const STRIDE_BYTES: usize = BUFFER_W * 4;
const BUFFER_BYTES: u64 = (BUFFER_W * BUFFER_H * 4) as u64;
const BUFFER_PROVENANCE: u64 = FILES_BUFFER_PROVENANCE;

/// Focus events served per pass (a focus queue holds at most 64).
const EVENTS_PER_PASS: usize = 64;
/// One `readdir` call's buffer: a whole folder's dirents fit (64 of at most
/// 16 + 47 bytes).
const READDIR_BUF: usize = 64 * 64;
/// The most one `sys_read` takes (the kernel's `MAX_FILE_IO`).
const READ_MAX: usize = 4096;

pub fn run() -> i32 {
    // The root: one directory cap, or Files has nothing to show.
    match sys_handle_info(FILES_ROOT_HANDLE) {
        Ok(info) if info.kind == HandleKind::File => {}
        _ => return 60,
    }
    let mut request_id = 0u64;
    let mut next_id = || {
        request_id += 1;
        request_id
    };

    let create_id = next_id();
    if !send_request(
        MAIN,
        create_id,
        Request::Create(CreateSurface {
            identity: Identity {
                namespace_id: FILES_NAMESPACE,
                surface_id: 0,
                surface_cap_provenance: 0,
            },
            role: ROLE_TEXT,
            width: WIDTH as u32,
            height: HEIGHT as u32,
            client_tag: u64::from(b'F'),
        }),
    ) {
        return 10;
    }
    let identity = match recv_reply(MAIN, OP_CREATE_SURFACE, create_id) {
        Ok(identity) => identity,
        Err(code) => return 11 + code,
    };
    let surface = match recv_grant(MAIN) {
        Ok(surface) => surface,
        Err(code) => return 15 + code,
    };
    // The byte the WM reads where Arthur proves his scanout bypass refused.
    if sys_send(MAIN, b"B") != 1 {
        return 20;
    }

    let desc = encode_buffer_desc(
        BUFFER_W as u32,
        BUFFER_H as u32,
        STRIDE_BYTES as u32,
        FORMAT_XRGB8888_LE,
        BUFFER_BYTES,
    );
    let Ok(buffer) = sys_buffer_create(&desc) else {
        return 21;
    };
    let Ok(mapping) = sys_buffer_map(buffer, 0) else {
        return 22;
    };
    // SAFETY: this process's RW view of a buffer whose descriptor is exactly
    // BUFFER_W x BUFFER_H tightly packed XRGB8888 pixels; never unmapped while
    // the process lives, and only this thread writes it.
    let pixels =
        unsafe { core::slice::from_raw_parts_mut(mapping as *mut u32, BUFFER_W * BUFFER_H) };
    for row in pixels.chunks_mut(BUFFER_W).take(HEIGHT) {
        row[..WIDTH].fill(neo_editor::view::BG);
    }

    let import_id = next_id();
    if !send_request(
        surface,
        import_id,
        Request::ImportAttach(ImportAttachBuffer {
            identity,
            transfer_id: 1,
            buffer_cap_provenance: BUFFER_PROVENANCE,
        }),
    ) {
        return 24;
    }
    let mut ready = [0u8; 1];
    if sys_recv(surface, &mut ready) != 1 || ready[0] != b'R' {
        return 25;
    }
    let compositor = CapRights::new(
        meta_rights::USE,
        ATRIUM_MAP_READ | ATRIUM_QUERY | ATRIUM_PRESENT,
    );
    if sys_grant(surface, buffer, compositor) != 0
        || recv_reply(surface, OP_IMPORT_ATTACH_BUFFER, import_id).is_err()
    {
        return 26;
    }
    let mut serial = 1u64;
    if commit(surface, buffer, identity, next_id(), serial).is_err() {
        return 27;
    }

    let Ok(focus) = sys_input_focus_create() else {
        return 28;
    };
    let Ok(activator) = sys_input_focus_mint_activator(focus) else {
        return 29;
    };
    let focus_id = next_id();
    if !send_request(
        surface,
        focus_id,
        Request::Focus(FocusRequest {
            identity,
            reason: FOCUS_REASON_USER_ACTIVATION,
            request_serial: 1,
        }),
    ) || recv_reply(surface, OP_FOCUS_REQUEST, focus_id).is_err()
    {
        return 30;
    }
    if sys_grant(
        MAIN,
        activator,
        CapRights::new(meta_rights::USE, ATRIUM_FOCUS_ACTIVATE),
    ) != 0
    {
        return 31;
    }
    log(b"FILES handshake done");

    // The text layer and the window (whose first listing reads the volume)
    // are made at the first turn, after the `D`: the WM's handoff gives the
    // `K` and `D` one `DISCARD_NS` (1 s), and work done before Files
    // receives would spend it (the editor makes its own state there too).
    let mut ui: Option<(neo_editor::layer::T0Layer, FilesWindow<Volume>)> = None;
    let mut in_front = false;
    let mut turns = 0u64;
    let mut dumped: Vec<Vec<u8>> = Vec::new();
    let mut opens = 0u32;
    // The session language, from the WM's note (English until one comes).
    let mut lang = i18n_core::Lang::En;
    loop {
        if !in_front {
            let mut byte = [0u8; 1];
            match sys_recv(MAIN, &mut byte) {
                1 if byte[0] == b'K' => {
                    let mut event = [0u8; INPUT_EVENT_V1_LEN];
                    let mut discarded = 0u64;
                    while discarded < 256 && sys_input_focus_recv(focus, &mut event) == 0 {
                        discarded += 1;
                    }
                    if sys_send(MAIN, b"D") != 1 {
                        return 32;
                    }
                    turns += 1;
                    in_front = true;
                    if ui.is_none() {
                        probe_above_root();
                        let Some(layer) = neo_editor::layer::T0Layer::new() else {
                            return 40;
                        };
                        let files = Files::new(Volume::new(), lang);
                        ui = Some((layer, FilesWindow::new(files)));
                    }
                    let Some((layer, window)) = ui.as_mut() else {
                        return 40;
                    };
                    log_pair(b"FILES turn n=", turns, b" discarded=", discarded);
                    // Another app may have changed the folder (the editor's
                    // save, a rename): list it afresh.
                    window.refresh();
                    if window.files_mut().fs_mut().take_changed() {
                        window.folder_changed();
                    }
                    if show(layer, window, pixels, &mut dumped) {
                        serial += 1;
                        if commit(surface, buffer, identity, next_id(), serial).is_err() {
                            return 41;
                        }
                        log_hex(b"FILES shown fnv1a64=", frame_fnv1a64(pixels));
                    }
                }
                // The WM's Reduce Motion note: Files has no motion to reduce.
                1 if byte[0] == b'M' || byte[0] == b'm' => continue,
                // The session language: the catalog Files speaks from now on
                // (drawn at its next frame, in front).
                1 if libneo::atrium_launch::read_lang_note(byte[0]).is_some() => {
                    lang = set_lang(byte[0], &mut ui);
                    continue;
                }
                1 => return 33,
                EPIPE => return 0,
                _ => return 34,
            }
        }

        // In front only after a turn, which made them.
        let Some((layer, window)) = ui.as_mut() else {
            return 40;
        };
        let items = [WaitItem {
            handle: focus.0,
            kind: WAIT_KIND_INPUT,
        }];
        let _ = sys_wait_any(&items, 0);
        libneo::sys_sched_yield();

        let mut changed = false;
        let mut exit = false;
        for _ in 0..EVENTS_PER_PASS {
            let mut event = [0u8; INPUT_EVENT_V1_LEN];
            let outcome = match sys_input_focus_recv(focus, &mut event) {
                0 if event[0] == libneo::INPUT_EVENT_KEY && event[1] & 1 != 0 => {
                    let code = u16::from_le_bytes([event[2], event[3]]);
                    match u8::try_from(code) {
                        Ok(usage) => window.key(usage, event[4]),
                        Err(_) => Outcome::None,
                    }
                }
                0 if event[0] == libneo::INPUT_EVENT_POINTER_ABS => {
                    let phase = u16::from_le_bytes([event[2], event[3]]);
                    let x = i16::from_le_bytes([event[4], event[5]]);
                    let y = i16::from_le_bytes([event[6], event[7]]);
                    window.pointer(phase, i32::from(x), i32::from(y), now_ms())
                }
                0 if event[0] == libneo::INPUT_EVENT_POINTER_WHEEL => {
                    window.wheel(i16::from_le_bytes([event[2], event[3]]))
                }
                0 => Outcome::None,
                EAGAIN => break,
                // Another client is in front, or the session is locked.
                EPERM => {
                    in_front = false;
                    break;
                }
                _ => return 35,
            };
            changed = true;
            match outcome {
                Outcome::None => {}
                Outcome::Close => {
                    exit = true;
                    break;
                }
                Outcome::Open(request) => {
                    opens += 1;
                    let id = next_id();
                    match open_with(window, surface, identity, id, &request, opens) {
                        Ok(status) => window.answered(status),
                        Err(e) => window.open_failed(e),
                    }
                    // The editor is in front now, or the answer is shown:
                    // either way, draw it before reading on.
                    break;
                }
            }
        }
        if exit {
            log(b"FILES exit");
            return 0;
        }
        if window.files_mut().fs_mut().take_changed() {
            window.folder_changed();
            changed = true;
        }
        if changed && show(layer, window, pixels, &mut dumped) {
            serial += 1;
            if commit(surface, buffer, identity, next_id(), serial).is_err() {
                return 36;
            }
            log_hex(b"FILES shown fnv1a64=", frame_fnv1a64(pixels));
        }
        let mut note = [0u8; 1];
        match sys_try_recv(MAIN, &mut note) {
            EPIPE => return 0,
            // The language changed while Files is in front: redraw in it.
            1 if libneo::atrium_launch::read_lang_note(note[0]).is_some() => {
                lang = set_lang(note[0], &mut ui);
                if let Some((layer, window)) = ui.as_mut()
                    && show(layer, window, pixels, &mut dumped)
                {
                    serial += 1;
                    if commit(surface, buffer, identity, next_id(), serial).is_err() {
                        return 36;
                    }
                    log_hex(b"FILES shown fnv1a64=", frame_fnv1a64(pixels));
                }
            }
            _ => {}
        }
    }
}

/// The WM's language note (`atrium_launch::read_lang_note`): the language it
/// names (English for an index the catalog lacks), applied to the window if
/// Files has one yet, and logged.
fn set_lang<L>(note: u8, ui: &mut Option<(L, FilesWindow<Volume>)>) -> i18n_core::Lang {
    let index = libneo::atrium_launch::read_lang_note(note).unwrap_or(0);
    let lang = i18n_core::Lang::from_index(usize::from(index)).unwrap_or_default();
    if let Some((_, window)) = ui.as_mut() {
        window.files_mut().set_lang(lang);
    }
    let mut line: Vec<u8> = Vec::from(&b"FILES lang="[..]);
    line.extend_from_slice(lang.tag().as_bytes());
    log(&line);
    lang
}

/// Paint the window and log what changed in it: its location, rows,
/// footer, message and dialog (the scenarios' read-back). Returns whether
/// anything did (and so the frame is worth committing).
fn show(
    layer: &mut neo_editor::layer::T0Layer,
    window: &FilesWindow<Volume>,
    pixels: &mut [u32],
    dumped: &mut Vec<Vec<u8>>,
) -> bool {
    let view = window.view();
    // Every name escaped to printable ASCII (relay 495), by the window
    // crate's builder, which its host KATs check.
    let lines = neo_files::log::view_lines(&view, window.top());
    if lines == *dumped {
        return false;
    }
    if paint::paint(layer, &view, window.top(), pixels, BUFFER_W).is_none() {
        return false;
    }
    for line in &lines {
        if !dumped.contains(line) {
            log(line);
        }
    }
    // Every line, once, after a change: the oracle reads the last block.
    log(b"FILES view end");
    *dumped = lines;
    true
}

/// "Open with": open the name from Files' root with the request's rights,
/// ask the broker, grant the one handle when it is ready for it, and return
/// its answer. Files' own copy of the handle is closed either way.
fn open_with(
    window: &mut FilesWindow<Volume>,
    surface: Handle,
    identity: Identity,
    request_id: u64,
    request: &OpenRequest,
    attempt: u32,
) -> Result<u32, FsError> {
    let mut name = request.path.last().cloned().unwrap_or_default();
    let (module_id, rights, test) = test_request(request, attempt);
    if let Some(bad) = test.name {
        name = String::from(core::str::from_utf8(bad).unwrap_or_default());
    }
    // The file opens with the manifest's rights only (READ | WRITE for the
    // editor), never the directory's.
    let file = window
        .files_mut()
        .fs_mut()
        .open_file(&request.path, false, request.rights)?;
    let mut line: Vec<u8> = Vec::from(&b"FILES open-with name="[..]);
    // Escaped: a name may hold any byte NeoFS allows, and the log is lines.
    libneo::atrium_launch::log_escape(name.as_bytes(), |piece| line.extend_from_slice(piece));
    line.extend_from_slice(b" module=");
    push_dec(&mut line, u64::from(module_id));
    line.extend_from_slice(b" rights=");
    push_dec(&mut line, u64::from(rights));
    log(&line);
    // The refusal test's fourth ask grants a scope on Files' root folder in
    // place of the file (a fresh one: a grant moves the handle, and Files
    // keeps its own root): the broker must see a directory, whatever rights
    // the handle carries.
    let scope = if test.grant_root {
        libneo::sys_open(
            FILES_ROOT,
            libneo::OPEN_SCOPE_DIR,
            FileRights(request.rights.0),
        )
        .ok()
    } else {
        None
    };
    let status = ask(
        surface,
        identity,
        request_id,
        module_id,
        rights,
        &name,
        scope.unwrap_or(file),
    );
    if let Some(scope) = scope {
        let _ = libneo::sys_close(scope);
    }
    let _ = libneo::sys_close(file);
    let mut line: Vec<u8> = Vec::from(&b"FILES open-with status="[..]);
    push_dec(&mut line, u64::from(status));
    log(&line);
    Ok(status)
}

/// The exchange on the surface channel: the request, the name, then the
/// broker's `R` (grant the file, then read the reply) or its reply at once.
fn ask(
    surface: Handle,
    identity: Identity,
    request_id: u64,
    module_id: u16,
    rights: u32,
    name: &str,
    file: FileHandle,
) -> u32 {
    let request = Request::OpenWith(OpenWith {
        identity,
        module_id,
        name_len: name.len() as u16,
        rights,
    });
    if !send_request(surface, request_id, request)
        || sys_send(surface, name.as_bytes()) != name.len() as i64
    {
        return window::STATUS_HANDLE;
    }
    let mut bytes = [0u8; REPLY_LEN];
    let mut got = sys_recv(surface, &mut bytes);
    if got == 1 && bytes[0] == OPEN_WITH_READY {
        log(b"FILES open-with ready");
        // GRANT too, so the broker can lend it on to the app; never more
        // file rights than the request named.
        let offered = CapRights::new(meta_rights::USE | meta_rights::GRANT, rights as u8);
        let granted = sys_grant(surface, Handle(file.0), offered);
        if granted != 0 {
            let mut line: Vec<u8> = Vec::from(&b"FILES open-with grant errno=-"[..]);
            push_dec(&mut line, granted.unsigned_abs());
            log(&line);
            return window::STATUS_HANDLE;
        }
        got = sys_recv(surface, &mut bytes);
    }
    if got != REPLY_LEN as i64 {
        return window::STATUS_HANDLE;
    }
    match decode_reply(&bytes) {
        Ok(reply) if reply.opcode == OP_OPEN_WITH && reply.request_id == request_id => reply.status,
        _ => window::STATUS_HANDLE,
    }
}

/// The module and rights an "open with" names: the request's, except in the
/// refusal scenario, whose first try asks for rights beyond the editor's
/// manifest and whose second names an app that takes no file.
fn test_request(request: &OpenRequest, attempt: u32) -> (u16, u32, TestAsk) {
    let plain = TestAsk {
        name: None,
        grant_root: false,
    };
    #[cfg(feature = "files-open-with-refusal-test")]
    match attempt {
        1 => {
            return (
                request.module_id,
                request.rights.0 | Rights::LOOKUP.0,
                plain,
            );
        }
        2 => {
            return (
                libneo::atrium_launch::MODULE_TERMINAL as u16,
                request.rights.0,
                plain,
            );
        }
        // A name with a control character (relay 463 item 4).
        3 => {
            return (
                request.module_id,
                request.rights.0,
                TestAsk {
                    name: Some(b"notes\n.txt"),
                    grant_root: false,
                },
            );
        }
        // A directory scope in place of the file (relay 463 items 3, 5).
        4 => {
            return (
                request.module_id,
                request.rights.0,
                TestAsk {
                    name: None,
                    grant_root: true,
                },
            );
        }
        _ => {}
    }
    let _ = attempt;
    (request.module_id, request.rights.0, plain)
}

/// What the refusal test changes in one ask (nothing, outside it).
struct TestAsk {
    /// A test name (bytes: a fixture, not text for the owner).
    name: Option<&'static [u8]>,
    grant_root: bool,
}

/// App-model THINK §2.4: Files holds one directory, its root. A root-form
/// open of anything else (the boot modules) is refused by the kernel.
fn probe_above_root() {
    // Arthur's private tree (relay 463 item 6): outside Files' scope, so the
    // kernel refuses it, though the file is there (the scenario's WM put it).
    let mut line: Vec<u8> = Vec::from(&b"FILES private open errno="[..]);
    match libneo::sys_open(
        "/neofs/.arthur/memory/files-probe.txt",
        libneo::OPEN_ROOT_TEMPORARY,
        FileRights::READ,
    ) {
        Ok(h) => {
            let _ = libneo::sys_close(h);
            line.extend_from_slice(b"0 (opened)");
        }
        Err(e) => {
            line.push(b'-');
            push_dec(&mut line, e.unsigned_abs());
        }
    }
    log(&line);
    let mut line: Vec<u8> = Vec::from(&b"FILES above-root open errno="[..]);
    match libneo::sys_open("/boot", libneo::OPEN_ROOT_TEMPORARY, FileRights::LOOKUP) {
        Ok(h) => {
            let _ = libneo::sys_close(h);
            line.extend_from_slice(b"0 (opened)");
        }
        Err(e) => {
            line.push(b'-');
            push_dec(&mut line, e.unsigned_abs());
        }
    }
    log(&line);
}

/// `files-core`'s `Fs` over F0's calls: one call per method, errnos through
/// `FsError::from_errno`. Paths are the components below [`FILES_ROOT`],
/// joined onto it; nothing above the root is ever named.
pub struct Volume {
    path: String,
    /// Files' own creates by path so far (see [`Dir`]).
    creates: u64,
    /// The names Files created by path, each with its folder's path, not yet
    /// checked by a listing of that folder (relay 490 item 3).
    created: Vec<(String, String)>,
    /// A listing reopened a folder another app changed (see [`Dir`]).
    changed: bool,
}

impl Volume {
    fn new() -> Self {
        Self {
            path: String::new(),
            creates: 0,
            created: Vec::new(),
            changed: false,
        }
    }

    /// Whether a listing since the last call reopened a folder another app
    /// had changed (the window then says so).
    pub fn take_changed(&mut self) -> bool {
        core::mem::take(&mut self.changed)
    }

    /// `FILES_ROOT`, then `/name` per component.
    fn at(&mut self, path: &[String]) -> &str {
        self.path.clear();
        self.path.push_str(FILES_ROOT);
        for part in path {
            self.path.push('/');
            self.path.push_str(part);
        }
        &self.path
    }
}

/// A folder's handle, with the path and rights it was opened with.
///
/// F0's `readdir` is `ESTALE` once the folder changed by any path but this
/// handle. Files' own paste is one: it creates the copy by path (there's no
/// create through a directory handle). So after Files' own create, the next
/// listing reopens the folder by its path first (`seen` behind
/// `Volume::creates`).
///
/// That reopen is checked too (relay 490 item 3): the reopened listing must
/// hold exactly the names the handle last listed plus the names Files created
/// in the folder since (`files_core::fs::same_after_own_creates`). Otherwise
/// another app replaced or changed the folder between the create and the
/// listing, and the window says so, as below.
///
/// An `ESTALE` with no own create behind it means another app changed the
/// folder: the editor saving a file in it is enough. The listing reopens the
/// folder by its path once. That may be a different folder now at the old
/// path, and nothing here can tell (no inode identity crosses F0), so the
/// window says the folder changed (`Volume::take_changed`, relay 462 P1).
/// A folder gone from its path fails the reopen and is `Stale`: `files-core`
/// opens the nearest folder above and says it moved.
pub struct Dir {
    fd: core::cell::Cell<u32>,
    path: String,
    rights: Rights,
    seen: core::cell::Cell<u64>,
    /// The names of this handle's last complete listing.
    listed: core::cell::RefCell<Vec<String>>,
    /// The listing under way, and (after an own-create reopen) the names it
    /// must hold.
    listing: core::cell::RefCell<Vec<String>>,
    expect: core::cell::RefCell<Option<Vec<String>>>,
}

impl Dir {
    fn handle(&self) -> FileHandle {
        FileHandle(self.fd.get())
    }
}

fn rights(r: Rights) -> FileRights {
    FileRights(r.0)
}

fn errno(op: &[u8], ret: i64) -> Result<(), FsError> {
    if ret < 0 {
        Err(failed(op, ret))
    } else {
        Ok(())
    }
}

/// A failed F0 call, logged with its errno (the scenarios' diagnostic: the
/// window shows `files-core`'s message, the log says which call and why).
fn failed(op: &[u8], ret: i64) -> FsError {
    let mut line: Vec<u8> = Vec::from(&b"FILES fs "[..]);
    line.extend_from_slice(op);
    line.extend_from_slice(b" errno=-");
    push_dec(&mut line, ret.unsigned_abs());
    log(&line);
    FsError::from_errno(ret)
}

impl Fs for Volume {
    type Dir = Dir;
    type File = FileHandle;

    /// A folder opens as a K1b scope (`OPEN_SCOPE_DIR`): only a scope's
    /// handle carries WRITE, which F0's mutations check on the directory
    /// handle (a plain open of a directory with WRITE is `TypeForbidden`).
    /// The kernel bounds it by Files' root scope, as every open.
    fn open_dir(&mut self, path: &[String], r: Rights) -> Result<Dir, FsError> {
        let at = String::from(self.at(path));
        let fd = libneo::sys_open(&at, libneo::OPEN_SCOPE_DIR, rights(r))
            .map_err(|e| failed(b"open_dir", e))?;
        Ok(Dir {
            fd: core::cell::Cell::new(fd.0),
            path: at,
            rights: r,
            seen: core::cell::Cell::new(self.creates),
            listed: core::cell::RefCell::new(Vec::new()),
            listing: core::cell::RefCell::new(Vec::new()),
            expect: core::cell::RefCell::new(None),
        })
    }

    fn readdir(
        &mut self,
        dir: &Dir,
        cursor: &mut u64,
        out: &mut Vec<DirEntry>,
    ) -> Result<usize, FsError> {
        let mut buf = alloc::vec![0u8; READDIR_BUF];
        if *cursor == 0 {
            dir.listing.borrow_mut().clear();
        }
        if *cursor == 0 && dir.seen.get() != self.creates {
            // Files created in a folder by path since this handle last
            // listed: the handle is stale by Files' own change.
            log(b"FILES fs readdir after own create; reopening by path");
            dir.seen.set(self.creates);
            let fresh = libneo::sys_open(&dir.path, libneo::OPEN_SCOPE_DIR, rights(dir.rights))
                .map_err(|e| {
                    // Gone from its path: the folder moved, as files-core
                    // reads a stale listing.
                    let _ = failed(b"reopen", e);
                    FsError::Stale
                })?;
            let _ = libneo::sys_close(dir.handle());
            dir.fd.set(fresh.0);
            // What the reopened folder must list: the last listing, plus
            // what Files created in it (relay 490 item 3).
            let mut mine = Vec::new();
            self.created.retain(|(at, name)| {
                if *at == dir.path {
                    mine.push(name.clone());
                    false
                } else {
                    true
                }
            });
            let mut want = dir.listed.borrow().clone();
            want.append(&mut mine);
            *dir.expect.borrow_mut() = Some(want);
        }
        let mut n = libneo::sys_readdir(dir.handle(), &mut buf, cursor);
        if n == libneo::ESTALE && *cursor == 0 {
            log(b"FILES fs readdir stale; reopening by path");
            let fresh = libneo::sys_open(&dir.path, libneo::OPEN_SCOPE_DIR, rights(dir.rights))
                .map_err(|e| {
                    let _ = failed(b"reopen", e);
                    FsError::Stale
                })?;
            let _ = libneo::sys_close(dir.handle());
            dir.fd.set(fresh.0);
            self.changed = true;
            n = libneo::sys_readdir(dir.handle(), &mut buf, cursor);
        }
        if n < 0 {
            return Err(failed(b"readdir", n));
        }
        if n == 0 {
            // The listing is complete: check an own-create reopen, and keep
            // the names for the next one.
            let now = core::mem::take(&mut *dir.listing.borrow_mut());
            if let Some(want) = dir.expect.borrow_mut().take()
                && !files_core::fs::same_after_own_creates(&want, &[], &now)
            {
                log(b"FILES fs reopen after own create: the folder differs");
                self.changed = true;
            }
            *dir.listed.borrow_mut() = now;
            return Ok(0);
        }
        let mut off = 0usize;
        let mut added = 0usize;
        while off < n as usize {
            let Ok(entry) = libneo::parse_dirent_v1(&buf[off..n as usize]) else {
                return Err(FsError::Io);
            };
            off += entry.record_len as usize;
            let (Some(kind), Ok(name)) = (
                Kind::from_raw(u32::from(entry.kind)),
                core::str::from_utf8(entry.name),
            ) else {
                continue;
            };
            dir.listing.borrow_mut().push(String::from(name));
            out.push(DirEntry {
                name: String::from(name),
                kind,
            });
            added += 1;
        }
        Ok(added)
    }

    fn stat_at(&mut self, dir: &Dir, name: &str) -> Result<Stat, FsError> {
        use libneo::stat_at::{self, StatAt};
        let mut out = [0u8; stat_at::LEN];
        errno(
            b"stat_at",
            libneo::sys_stat_at(dir.handle(), name.as_bytes(), &mut out),
        )?;
        let s = StatAt::decode(&out).ok_or(FsError::Io)?;
        Ok(Stat {
            kind: match s.kind {
                stat_at::Kind::Directory => Kind::Directory,
                stat_at::Kind::Regular => Kind::Regular,
                stat_at::Kind::Symlink => Kind::Symlink,
                stat_at::Kind::Model => Kind::Model,
            },
            empty_directory: s.empty_directory,
            size: s.size,
        })
    }

    fn mkdir_at(&mut self, dir: &Dir, name: &str) -> Result<(), FsError> {
        errno(
            b"mkdir_at",
            libneo::sys_mkdir_at(dir.handle(), name.as_bytes()),
        )
    }

    fn unlink_at(&mut self, dir: &Dir, name: &str) -> Result<(), FsError> {
        errno(
            b"unlink_at",
            libneo::sys_unlink_at(dir.handle(), name.as_bytes()),
        )
    }

    fn rename_at(&mut self, dir: &Dir, name: &str, to: &Dir, to_name: &str) -> Result<(), FsError> {
        errno(
            b"rename_at",
            libneo::sys_rename_at(
                dir.handle(),
                name.as_bytes(),
                to.handle(),
                to_name.as_bytes(),
            ),
        )
    }

    fn open_file(
        &mut self,
        path: &[String],
        create: bool,
        r: Rights,
    ) -> Result<FileHandle, FsError> {
        let flags = if create {
            libneo::OPEN_CREATE_REGULAR
        } else {
            libneo::OPEN_ROOT_TEMPORARY
        };
        let at = self.at(path);
        let op: &[u8] = if create { b"create" } else { b"open_file" };
        let file = libneo::sys_open(at, flags, rights(r)).map_err(|e| failed(op, e))?;
        if create {
            self.creates += 1;
            if let Some((name, parent)) = path.split_last() {
                let folder = String::from(self.at(parent));
                self.created.push((folder, name.clone()));
            }
        }
        Ok(file)
    }

    fn read(&mut self, file: &FileHandle, buf: &mut [u8]) -> Result<usize, FsError> {
        // The kernel reads at most READ_MAX bytes a call (`MAX_FILE_IO`;
        // more is EINVAL); files-core reads on until 0.
        let take = buf.len().min(READ_MAX);
        let n = libneo::sys_read(*file, &mut buf[..take]);
        if n < 0 {
            Err(failed(b"read", n))
        } else {
            Ok(n as usize)
        }
    }

    fn replace(&mut self, file: &FileHandle, bytes: &[u8]) -> Result<(), FsError> {
        errno(b"replace", libneo::sys_file_replace(*file, bytes))
    }

    fn close_dir(&mut self, dir: Dir) {
        let _ = libneo::sys_close(dir.handle());
    }

    fn close_file(&mut self, file: FileHandle) {
        let _ = libneo::sys_close(file);
    }
}

/// The client's pixels as the WM holds them: FNV-1a 64 over the window's
/// rect, as the editor's (the scenario hashes the screendump's).
fn frame_fnv1a64(pixels: &[u32]) -> u64 {
    neo_editor::view::frame_fnv1a64(pixels, BUFFER_W)
}

fn now_ms() -> u64 {
    sys_clock_gettime(CLOCK_MONOTONIC).unwrap_or(0) / 1_000_000
}

/// The whole window, committed as one band.
fn commit(
    surface: Handle,
    buffer: Handle,
    identity: Identity,
    request_id: u64,
    serial: u64,
) -> Result<(), ()> {
    let damage = encode_damage_rect(0, 0, WIDTH as u16, HEIGHT as u16);
    if sys_buffer_commit_damage(buffer, &damage) != 0 {
        return Err(());
    }
    let request = Request::CommitDamage(CommitDamage {
        identity,
        client_serial: serial,
        x: 0,
        y: 0,
        width: WIDTH as u16,
        height: HEIGHT as u16,
    });
    if !send_request(surface, request_id, request) {
        return Err(());
    }
    recv_reply(surface, OP_COMMIT_DAMAGE, request_id)
        .map(|_| ())
        .map_err(|_| ())
}

fn send_request(channel: Handle, request_id: u64, request: Request) -> bool {
    let (bytes, len) = encode_request(request_id, request);
    sys_send(channel, &bytes[..len]) == len as i64
}

fn recv_reply(channel: Handle, opcode: u16, request_id: u64) -> Result<Identity, i32> {
    let mut bytes = [0u8; REPLY_LEN];
    if sys_recv(channel, &mut bytes) != REPLY_LEN as i64 {
        return Err(1);
    }
    let reply = decode_reply(&bytes).map_err(|_| 2)?;
    if reply.opcode != opcode || reply.request_id != request_id || reply.status != 0 {
        return Err(3);
    }
    Ok(reply.identity)
}

/// The broker grants a channel over `chan` (O / R / grant / A).
fn recv_grant(chan: Handle) -> Result<Handle, i32> {
    let mut byte = [0u8; 1];
    if sys_recv(chan, &mut byte) != 1 || byte[0] != b'O' {
        return Err(1);
    }
    if sys_send(chan, b"R") != 1 {
        return Err(2);
    }
    let granted = libneo::sys_recv_grant(chan, libneo::FULL_CHANNEL_RIGHTS).map_err(|_| 3)?;
    if sys_send(chan, b"A") != 1 {
        return Err(4);
    }
    Ok(granted)
}

fn push_dec(out: &mut Vec<u8>, mut value: u64) {
    let mut digits = [0u8; 20];
    let mut n = 0;
    loop {
        digits[n] = b'0' + (value % 10) as u8;
        n += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    out.extend(digits[..n].iter().rev());
}

fn push_hex(out: &mut Vec<u8>, value: u64) {
    for i in (0..16).rev() {
        out.push(b"0123456789abcdef"[((value >> (i * 4)) & 0xf) as usize]);
    }
}

fn log_pair(prefix: &[u8], a: u64, middle: &[u8], b: u64) {
    let mut line: Vec<u8> = Vec::from(prefix);
    push_dec(&mut line, a);
    line.extend_from_slice(middle);
    push_dec(&mut line, b);
    log(&line);
}

fn log_hex(prefix: &[u8], value: u64) {
    let mut line: Vec<u8> = Vec::from(prefix);
    push_hex(&mut line, value);
    log(&line);
}

/// One serial line (the scenarios' oracle), with its newline.
fn log(bytes: &[u8]) {
    let mut line: Vec<u8> = Vec::with_capacity(bytes.len() + 1);
    line.extend_from_slice(bytes);
    line.push(b'\n');
    let _ = libneo::sys_write(1, line.as_ptr(), line.len());
}

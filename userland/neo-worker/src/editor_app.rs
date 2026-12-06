// SPDX-License-Identifier: MPL-2.0
//! OT-67 E2: the text editor window (`docs/THINK-2026-10-29-ot67-editor.md`
//! §2-§5, §7's E2 row), `neo-worker` built with `editor-app`.
//!
//! The WM (neo-init's client table) spawns it with its session channel
//! (`MAIN`) and, for a file, a read-only note with the file's name
//! ([`EDITOR_NAME_HANDLE`]). The file itself is lent to it over `MAIN` right
//! after the handshake (`O`, `R`, the grant, `A`; a spawn inherits no plain
//! file): the one file it edits, with READ and, unless it is a read-only
//! view (D6), WRITE. It holds no directory (app-model THINK §2.4): that
//! handle is all it can open or save.
//!
//! Today the WM opens both itself, for the scenarios' launches from Arthur
//! (`apps::open`'s path). E2b replaces that seam with Files' "open with"
//! (THINK §4.3: Files opens the name and the broker grants the handle) and
//! the Spine chip (a launch with no file: the window says so).
//!
//! It runs the same ADR-073 handshake as the terminal, with a first frame of
//! the bare window, and parks in its session receive for the WM's `K`. Only
//! on its first turn in front does it read the file (up to the 4 MiB cap, so a
//! big file never holds up the handshake or the handoff), then it serves
//! turns: keys and pointer events into [`neo_editor::view::Editor`], a save
//! through W1 (`SYS_FILE_REPLACE`: the whole file in one commit, never
//! `ftruncate` plus `write`, §5.2.2), and a commit of the bands that changed.
//! Out of front (its focus answers `EPERM`) it parks for its next turn. Ctrl+W
//! (or the prompt's Don't save, or a Save that worked) ends it: it exits 0.
//! When its session ends (`EPIPE` on `MAIN`) it exits 0 too, without saving.
//!
//! Single-threaded: no lock, no atomic shared with another thread (THINK §9).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use libneo::atrium_launch::{
    EDITOR_BUFFER_PROVENANCE, EDITOR_NAME_HANDLE, EDITOR_NAMESPACE, NAME_NOTE_BYTES,
    decode_name_note, read_motion_note,
};
use libneo::atrium_protocol::{
    CommitDamage, CreateSurface, FOCUS_REASON_USER_ACTIVATION, FocusRequest, Identity,
    ImportAttachBuffer, OP_COMMIT_DAMAGE, OP_CREATE_SURFACE, OP_FOCUS_REQUEST,
    OP_IMPORT_ATTACH_BUFFER, REPLY_LEN, ROLE_TEXT, Request, decode_reply, encode_request,
};
use libneo::handle_info::HandleKind;
use libneo::wait_abi::{WAIT_KIND_INPUT, WaitItem};
use libneo::{
    ATRIUM_FOCUS_ACTIVATE, ATRIUM_MAP_READ, ATRIUM_PRESENT, ATRIUM_QUERY, CLOCK_MONOTONIC,
    CapRights, EAGAIN, EPERM, EPIPE, FORMAT_XRGB8888_LE, FileHandle, Handle, INPUT_EVENT_V1_LEN,
    encode_buffer_desc, encode_damage_rect, meta_rights, sys_buffer_commit_damage,
    sys_buffer_create, sys_buffer_map, sys_clock_gettime, sys_file_replace, sys_grant,
    sys_handle_info, sys_input_focus_create, sys_input_focus_mint_activator, sys_input_focus_recv,
    sys_read, sys_recv, sys_send, sys_try_recv, sys_wait_any,
};
use neo_edit_core::MAX_FILE_BYTES;
use neo_editor::editor_logic::{self, Refusal};
use neo_editor::view::{self, Editor, Effect};

// The save errnos the editor's messages name are libneo's.
const _: () = {
    assert!(editor_logic::EACCES == libneo::EACCES);
    assert!(editor_logic::EINVAL == libneo::EINVAL);
    assert!(editor_logic::EIO == libneo::EIO);
    assert!(editor_logic::ESTALE == libneo::ESTALE);
    assert!(editor_logic::EISDIR == libneo::EISDIR);
    assert!(editor_logic::RIGHT_READ == libneo::FileRights::READ.bits());
    assert!(editor_logic::RIGHT_WRITE == libneo::FileRights::WRITE.bits());
    assert!(view::PHASE_DOWN == 1 && view::PHASE_MOVE == 2 && view::PHASE_UP == 3);
};

const MAIN: Handle = Handle(0);

/// The WM's client size (neo-init's `CLIENT_W` x `CLIENT_H`).
const WIDTH: usize = view::WIDTH;
const HEIGHT: usize = view::HEIGHT;
/// The buffer the WM imports: the window's own size, or, for a WM with
/// `desktop-resize` (the product's), the largest client a resize can
/// configure, with the window at its top left (as the terminal's).
#[cfg(not(feature = "editor-desktop-resize"))]
const BUFFER_W: usize = WIDTH;
#[cfg(not(feature = "editor-desktop-resize"))]
const BUFFER_H: usize = HEIGHT;
#[cfg(feature = "editor-desktop-resize")]
const BUFFER_W: usize = 1280;
#[cfg(feature = "editor-desktop-resize")]
const BUFFER_H: usize = 800;
const STRIDE_BYTES: usize = BUFFER_W * 4;
const BUFFER_BYTES: u64 = (BUFFER_W * BUFFER_H * 4) as u64;

/// Focus events served per pass (a focus queue holds at most 64).
const EVENTS_PER_PASS: usize = 64;
/// A file is read in chunks of this (the kernel's most for one `SYS_READ`,
/// `MAX_FILE_IO`), up to one byte past the cap.
const READ_CHUNK: usize = 4096;

pub fn run() -> i32 {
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
                namespace_id: EDITOR_NAMESPACE,
                surface_id: 0,
                surface_cap_provenance: 0,
            },
            role: ROLE_TEXT,
            width: WIDTH as u32,
            height: HEIGHT as u32,
            client_tag: u64::from(b'E'),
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
    // The byte the WM reads where Arthur proves his scanout bypass refused;
    // the editor holds no scanout authority to prove.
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
    // The first frame: the bare window, until the file is read (on the first
    // turn in front).
    for row in pixels.chunks_mut(BUFFER_W).take(HEIGHT) {
        row[..WIDTH].fill(view::BG);
    }

    let import_id = next_id();
    if !send_request(
        surface,
        import_id,
        Request::ImportAttach(ImportAttachBuffer {
            identity,
            transfer_id: 1,
            buffer_cap_provenance: EDITOR_BUFFER_PROVENANCE,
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
    if commit(
        surface,
        buffer,
        identity,
        next_id(),
        serial,
        (0, HEIGHT as u16),
    )
    .is_err()
    {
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
    log_line(b"EDIT handshake done\n");

    let mut editor: Option<Editor> = None;
    // The file the WM lends, if it lends one.
    let mut file: Option<FileHandle> = None;
    let mut in_front = false;
    let mut turns = 0u64;
    let mut dumped: Vec<Option<String>> = vec![None; view::ROWS];
    // THINK §4.2: the caret as last committed, and how many of its blink
    // commits have been logged (the scenarios' oracle: each logged frame hash
    // is one the window may show).
    let mut caret_drawn = true;
    let mut blinks_logged = 0u32;
    // #121 item 2: Reduce Motion as the WM last said (`M`/`m` on MAIN, once
    // after the lend and on every change): on, the caret holds steady.
    let mut reduce_motion = false;
    loop {
        if !in_front {
            let mut byte = [0u8; 1];
            match sys_recv(MAIN, &mut byte) {
                1 if byte[0] == b'K' => {
                    // Discard what the queue kept from before the turn
                    // (bounded: a focus queue holds at most 64 events).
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
                    log_pair(b"EDIT turn n=", turns, b" discarded=", discarded);
                }
                // The WM lends the file (once, before the first turn).
                1 if byte[0] == b'O' && file.is_none() => match take_grant(MAIN) {
                    Ok(h) => {
                        file = Some(FileHandle(h.0));
                        log_line(b"EDIT file lent\n");
                        // Still out of front: park for the handoff's `K`.
                        continue;
                    }
                    Err(code) => return 50 + code,
                },
                // Reduce Motion's state (before the first turn, or while
                // another client is in front).
                1 if read_motion_note(byte[0]).is_some() => {
                    reduce_motion = byte[0] == libneo::atrium_launch::MOTION_REDUCED;
                    if let Some(ed) = editor.as_mut() {
                        ed.set_reduce_motion(reduce_motion);
                    }
                    log_motion(reduce_motion);
                    continue;
                }
                // The session language: logged. The editor's strings have
                // no catalog yet (English only), so nothing else changes.
                1 if libneo::atrium_launch::read_lang_note(byte[0]).is_some() => {
                    log_lang(byte[0]);
                    continue;
                }
                1 => return 33,
                EPIPE => return 0,
                _ => return 34,
            }
        }

        // The first turn in front: read the file and draw the document.
        if editor.is_none() {
            let Some(mut opened) = open_editor(file) else {
                return 40;
            };
            // The blink runs on the monotonic clock the WM animates with,
            // and holds steady under Reduce Motion (the WM's note).
            opened.set_time(now_ns() / 1_000_000);
            opened.set_reduce_motion(reduce_motion);
            if let Some(band) = opened.render(pixels, BUFFER_W) {
                serial += 1;
                if commit(surface, buffer, identity, next_id(), serial, band).is_err() {
                    return 41;
                }
            }
            dump_rows(&opened, &mut dumped);
            // The window as the WM now holds it: the scenario hashes the
            // screendump's client rect and compares.
            log_hex(
                b"EDIT shown fnv1a64=",
                view::frame_fnv1a64(pixels, BUFFER_W),
            );
            editor = Some(opened);
        }
        let Some(ed) = editor.as_mut() else {
            return 40;
        };

        ed.set_time(now_ns() / 1_000_000);
        // Poll the focus, as the terminal does beside a WM that spins.
        let items = [WaitItem {
            handle: focus.0,
            kind: WAIT_KIND_INPUT,
        }];
        let _ = sys_wait_any(&items, 0);
        libneo::sys_sched_yield();

        let mut exit = false;
        for _ in 0..EVENTS_PER_PASS {
            let mut event = [0u8; INPUT_EVENT_V1_LEN];
            let effect = match sys_input_focus_recv(focus, &mut event) {
                0 if event[0] == libneo::INPUT_EVENT_KEY && event[1] & 1 != 0 => {
                    let code = u16::from_le_bytes([event[2], event[3]]);
                    match u8::try_from(code) {
                        Ok(usage) => ed.key(usage, event[4]),
                        Err(_) => Effect::None,
                    }
                }
                0 if event[0] == libneo::INPUT_EVENT_POINTER_ABS => {
                    let phase = u16::from_le_bytes([event[2], event[3]]);
                    let x = i16::from_le_bytes([event[4], event[5]]);
                    let y = i16::from_le_bytes([event[6], event[7]]);
                    let now_ms = now_ns() / 1_000_000;
                    ed.pointer(event[1], phase, i32::from(x), i32::from(y), now_ms)
                }
                0 if event[0] == libneo::INPUT_EVENT_POINTER_WHEEL => {
                    ed.wheel(i16::from_le_bytes([event[2], event[3]]));
                    Effect::None
                }
                // A release, or anything else: nothing to do.
                0 => Effect::None,
                EAGAIN => break,
                // The keyboard is another client's, or the session is
                // locked: park for the next turn.
                EPERM => {
                    in_front = false;
                    break;
                }
                _ => return 35,
            };
            let effect = match effect {
                Effect::Save(bytes) => {
                    // W1: the file's whole content, in one commit. (A view
                    // with no file never asks: it is read-only.)
                    let ret = match file {
                        Some(file) => sys_file_replace(file, &bytes),
                        None => libneo::EBADF,
                    };
                    log_saved(ret, &bytes);
                    ed.save_done(ret)
                }
                other => other,
            };
            if effect == Effect::Exit {
                exit = true;
                break;
            }
        }
        for line in ed.take_log() {
            let mut out: Vec<u8> = Vec::with_capacity(line.len() + 6);
            out.extend_from_slice(b"EDIT ");
            out.extend_from_slice(line.as_bytes());
            out.push(b'\n');
            log_line(&out);
        }
        if exit {
            log_line(b"EDIT exit\n");
            return 0;
        }

        ed.set_time(now_ns() / 1_000_000);
        if let Some(band) = ed.render(pixels, BUFFER_W) {
            serial += 1;
            if commit(surface, buffer, identity, next_id(), serial, band).is_err() {
                return 36;
            }
            let shown = ed.caret_visible();
            if shown != caret_drawn {
                caret_drawn = shown;
                if blinks_logged < 6 {
                    blinks_logged += 1;
                    let mut line: Vec<u8> = Vec::from(&b"EDIT caret on="[..]);
                    line.push(if shown { b'1' } else { b'0' });
                    line.extend_from_slice(b" fnv1a64=");
                    push_hex(&mut line, view::frame_fnv1a64(pixels, BUFFER_W));
                    line.push(b'\n');
                    log_line(&line);
                }
            }
            if ed.prompt_shown() {
                log_line(b"EDIT prompt drawn\n");
            }
            dump_rows(ed, &mut dumped);
        }

        // The session ending closes MAIN (EPIPE). (The WM's Reduce Motion
        // note is try-only, so it meets this editor parked out of front, in
        // the `recv` above; one that a waiting sender ever brings here is
        // applied too.)
        let mut note = [0u8; 1];
        match sys_try_recv(MAIN, &mut note) {
            EPIPE => return 0,
            1 => {
                if let Some(on) = read_motion_note(note[0]) {
                    reduce_motion = on;
                    ed.set_reduce_motion(on);
                    log_motion(on);
                } else if libneo::atrium_launch::read_lang_note(note[0]).is_some() {
                    log_lang(note[0]);
                }
            }
            _ => {}
        }
    }
}

/// The window for the file it was given: D6 from the handle's rights, the
/// bytes up to one past the cap (§3.3: a bigger file is refused, never
/// partly loaded), and the name from its note.
fn open_editor(file: Option<FileHandle>) -> Option<Editor> {
    let name = read_name().unwrap_or_else(|| String::from("Untitled"));
    let info = file.and_then(|f| sys_handle_info(f.0).ok());
    let (access, bytes) = match (file, info) {
        (Some(file), Some(info)) if info.kind == HandleKind::File => {
            let access = editor_logic::access(info.file_rights);
            let bytes = match access {
                Some(_) => read_file(file),
                None => Err(Refusal::Unreadable),
            };
            (access, bytes)
        }
        // Launched with no file (E2b's Spine chip): the window says so.
        _ => (Some(editor_logic::Access::ReadOnly), Err(Refusal::NoFile)),
    };
    let mut line: Vec<u8> = Vec::new();
    line.extend_from_slice(b"EDIT ready name=");
    // Escaped: the name comes from Files' note, and the log is lines.
    libneo::atrium_launch::log_escape(name.as_bytes(), |piece| line.extend_from_slice(piece));
    line.extend_from_slice(match access {
        Some(editor_logic::Access::ReadWrite) => b" access=read-write",
        Some(editor_logic::Access::ReadOnly) => b" access=read-only",
        None => b" access=none",
    });
    if let Ok(b) = &bytes {
        line.extend_from_slice(b" bytes=");
        push_dec(&mut line, b.len() as u64);
        line.extend_from_slice(b" fnv1a64=");
        push_hex(&mut line, view::bytes_fnv1a64(b));
    }
    let editor = Editor::open(&name, access, bytes.as_deref().map_err(|r| *r))?;
    if let Some(r) = editor.refusal() {
        line.extend_from_slice(b" refused=");
        line.extend_from_slice(r.reason().as_bytes());
    } else {
        let doc = editor.document();
        line.extend_from_slice(b" lines=");
        push_dec(&mut line, doc.lines().count() as u64);
        line.extend_from_slice(match doc.format().ending {
            neo_edit_core::LineEnding::Crlf => b" ending=crlf",
            neo_edit_core::LineEnding::Lf => b" ending=lf",
        });
    }
    line.push(b'\n');
    log_line(&line);
    // App-model THINK §2.4: the editor holds no directory. Under K1b
    // (`cap-rooted-open`, the product's) it was spawned with no RootDirCap,
    // so a root-form open of its own file is refused; the lent handle is all
    // it can reach.
    let mut probe: Vec<u8> = Vec::from(&b"EDIT ambient open errno="[..]);
    match libneo::sys_open(
        "/neofs/notes.txt",
        libneo::OPEN_ROOT_TEMPORARY,
        libneo::FileRights::READ,
    ) {
        Ok(h) => {
            let _ = libneo::sys_close(h);
            probe.extend_from_slice(b"0 (opened)");
        }
        Err(e) => {
            probe.push(b'-');
            push_dec(&mut probe, e.unsigned_abs());
        }
    }
    probe.push(b'\n');
    log_line(&probe);
    Some(editor)
}

/// The whole file through its handle, refused past the cap.
fn read_file(file: FileHandle) -> Result<Vec<u8>, Refusal> {
    let mut out: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; READ_CHUNK];
    loop {
        match sys_read(file, &mut chunk) {
            0 => return Ok(out),
            n if n > 0 => {
                out.extend_from_slice(&chunk[..n as usize]);
                if out.len() > MAX_FILE_BYTES {
                    return Err(Refusal::TooLarge);
                }
            }
            errno => {
                let mut line: Vec<u8> = Vec::from(&b"EDIT read failed errno=-"[..]);
                push_dec(&mut line, errno.unsigned_abs());
                line.extend_from_slice(b" at=");
                push_dec(&mut line, out.len() as u64);
                line.push(b'\n');
                log_line(&line);
                return Err(Refusal::Unreadable);
            }
        }
    }
}

/// The file's name, from the read-only note the WM handed with it.
fn read_name() -> Option<String> {
    let info = sys_handle_info(EDITOR_NAME_HANDLE).ok()?;
    if info.kind != HandleKind::Buffer {
        return None;
    }
    // The compositor role: a read-only mapping (the note has MAP_READ only).
    let ptr = sys_buffer_map(Handle(EDITOR_NAME_HANDLE), 1).ok()?;
    // SAFETY: a read-only mapping of the WM's note buffer, at least one page
    // (NAME_NOTE_BYTES <= 4096); the WM never writes it after the spawn.
    let note = unsafe { core::slice::from_raw_parts(ptr as *const u8, NAME_NOTE_BYTES) };
    decode_name_note(note).map(String::from)
}

/// The rows whose text changed, as `EDIT row=N |text|` (the scenarios'
/// read-back of what the window shows).
fn dump_rows(ed: &Editor, dumped: &mut [Option<String>]) {
    let rows: Vec<&str> = ed.rows_text().collect();
    for (i, slot) in dumped.iter_mut().enumerate() {
        let now = rows.get(i).copied();
        if slot.as_deref() == now {
            continue;
        }
        *slot = now.map(String::from);
        let mut line: Vec<u8> = Vec::new();
        line.extend_from_slice(b"EDIT row=");
        push_dec(&mut line, i as u64);
        line.extend_from_slice(b" |");
        for c in now.unwrap_or("").chars() {
            let mut buf = [0u8; 4];
            let c = if c.is_control() { '?' } else { c };
            line.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
        line.extend_from_slice(b"|\n");
        log_line(&line);
    }
}

fn log_saved(ret: i64, bytes: &[u8]) {
    let mut line: Vec<u8> = Vec::new();
    line.extend_from_slice(b"EDIT saved ret=");
    if ret < 0 {
        line.push(b'-');
    }
    push_dec(&mut line, ret.unsigned_abs());
    line.extend_from_slice(b" bytes=");
    push_dec(&mut line, bytes.len() as u64);
    line.extend_from_slice(b" fnv1a64=");
    push_hex(&mut line, view::bytes_fnv1a64(bytes));
    line.push(b'\n');
    log_line(&line);
}

fn now_ns() -> u64 {
    sys_clock_gettime(CLOCK_MONOTONIC).unwrap_or(0)
}

fn commit(
    surface: Handle,
    buffer: Handle,
    identity: Identity,
    request_id: u64,
    serial: u64,
    (y, height): (u16, u16),
) -> Result<(), ()> {
    let damage = encode_damage_rect(0, y, WIDTH as u16, height);
    if sys_buffer_commit_damage(buffer, &damage) != 0 {
        return Err(());
    }
    let request = Request::CommitDamage(CommitDamage {
        identity,
        client_serial: serial,
        x: 0,
        y,
        width: WIDTH as u16,
        height,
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
    take_grant(chan)
}

/// The rest of a grant once its `O` is in: `R`, the grant, `A`.
fn take_grant(chan: Handle) -> Result<Handle, i32> {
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
    let mut line: Vec<u8> = Vec::new();
    line.extend_from_slice(prefix);
    push_dec(&mut line, a);
    line.extend_from_slice(middle);
    push_dec(&mut line, b);
    line.push(b'\n');
    log_line(&line);
}

fn log_hex(prefix: &[u8], value: u64) {
    let mut line: Vec<u8> = Vec::new();
    line.extend_from_slice(prefix);
    push_hex(&mut line, value);
    line.push(b'\n');
    log_line(&line);
}

/// `EDIT lang=<index>`: the language note the WM sent (the scenarios'
/// witness that the editor got it).
fn log_lang(note: u8) {
    let mut line: Vec<u8> = Vec::from(&b"EDIT lang="[..]);
    push_dec(
        &mut line,
        u64::from(libneo::atrium_launch::read_lang_note(note).unwrap_or(0)),
    );
    line.push(b'\n');
    log_line(&line);
}

/// #121 item 2: the note as the editor applied it (the scenarios' check).
fn log_motion(reduce: bool) {
    log_line(if reduce {
        b"EDIT motion reduce=1\n"
    } else {
        b"EDIT motion reduce=0\n"
    });
}

fn log_line(bytes: &[u8]) {
    let _ = libneo::sys_write(1, bytes.as_ptr(), bytes.len());
}

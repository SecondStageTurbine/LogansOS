// SPDX-License-Identifier: MPL-2.0
//! L1.3a (`desktop-actions`; THINK-2026-10-30-l1.3): Arthur's actions on the
//! desktop. Arthur holds no file grant of its own: for each action it asks
//! the WM (`OP_PERMISSION`), which answers from its record or its prompt and
//! lends a cap for that one action; Arthur acts through that cap alone, then
//! reports (`OP_PERMISSION_DONE`) and the WM revokes it.

use crate::desktop_action_logic::{DesktopAction, LIST, READ, UNDO};
use crate::showcase_surface::ArthurSurface;
use alloc::vec::Vec;
use libneo::atrium_protocol::{
    STATUS_PERMISSION_DENIED, STATUS_PERMISSION_GIVEN_UP, STATUS_PERMISSION_GRANTED_ALWAYS,
    STATUS_PERMISSION_NOTHING_TO_UNDO, STATUS_PERMISSION_PATH, STATUS_PERMISSION_READ_ONLY,
    STATUS_PERMISSION_UNDONE,
};
use libneo::{CapRights, FileHandle, FileRights, meta_rights};

/// The most a read shows, and a listing's buffer.
const READ_MAX: usize = 256;
const LIST_BUF: usize = 1024;

fn rights(kind: u16) -> CapRights {
    let file = match kind {
        READ => FileRights::READ,
        LIST => FileRights::LOOKUP.union(FileRights::READDIR),
        _ => FileRights::READ.union(FileRights::WRITE),
    };
    CapRights::new(meta_rights::USE, (file.bits() & 0x7f) as u8)
}

fn verb(kind: u16) -> &'static [u8] {
    match kind {
        READ => b"read",
        LIST => b"list",
        UNDO => b"undo",
        _ => b"change",
    }
}

fn push_num(reply: &mut Vec<u8>, mut v: u64) {
    let mut digits = [0u8; 20];
    let mut n = 0;
    loop {
        digits[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    reply.extend(digits[..n].iter().rev());
}

/// Do `action` through the WM: the reply line goes into `reply`. `Err`: the
/// session channel failed.
pub fn respond(
    surface: &mut ArthurSurface,
    action: DesktopAction<'_>,
    intent: &str,
    reply: &mut Vec<u8>,
) -> Result<(), i32> {
    let (kind, asked) = (action.kind(), action.path());
    reply.clear();
    let (status, lent) = surface.permission(kind, asked, intent, rights(kind))?;
    log_answer(kind, asked, status);
    // A0a: an undo lends nothing; the WM did it (or had nothing to undo).
    if action == DesktopAction::Undo {
        reply.extend_from_slice(match status {
            STATUS_PERMISSION_UNDONE => &b"Very good. I've put back what I last changed."[..],
            STATUS_PERMISSION_NOTHING_TO_UNDO => b"There's nothing of mine to undo.",
            STATUS_PERMISSION_READ_ONLY => b"I can only read for now, so there's nothing to undo.",
            STATUS_PERMISSION_DENIED => b"Not while the screen is locked.",
            _ => b"I couldn't undo that.",
        });
        return Ok(());
    }
    let Some((cap, picked)) = lent else {
        let path = asked;
        reply.extend_from_slice(match status {
            STATUS_PERMISSION_READ_ONLY => b"I can only read for now, so I didn't change ",
            STATUS_PERMISSION_DENIED => b"You didn't allow that, so I left ",
            // The WM gave the request up (Arthur's side was too slow): the
            // owner allowed it, but nothing was lent.
            STATUS_PERMISSION_GIVEN_UP => b"That took me too long, so I didn't touch ",
            STATUS_PERMISSION_PATH => b"I can't use ",
            _ => b"I couldn't get access to ",
        });
        reply.extend_from_slice(path.as_bytes());
        reply.push(b'.');
        return Ok(());
    };
    // A0a: the owner picked the file in the WM's picker; it may not be the
    // one asked for, and it is the one acted on and named in the reply.
    let path = picked.as_str();
    if path != asked {
        crate::stage_b_log_bytes(b"DESKTOP arthur picked other path=");
        crate::stage_b_log_bytes(path.as_bytes());
        crate::stage_b_log_newline();
    }
    let file = FileHandle(cap.0);
    let outcome = match action {
        DesktopAction::Read { .. } => {
            let mut buf = [0u8; READ_MAX];
            let n = libneo::sys_read(file, &mut buf);
            if n >= 0 {
                reply.extend_from_slice(path.as_bytes());
                reply.extend_from_slice(b": ");
                reply.extend(
                    buf[..n as usize]
                        .iter()
                        .map(|&b| if (0x20..0x7f).contains(&b) { b } else { b' ' }),
                );
            }
            n
        }
        DesktopAction::List { .. } => {
            let mut buf = [0u8; LIST_BUF];
            let mut cursor = 0u64;
            let n = libneo::sys_readdir(file, &mut buf, &mut cursor);
            if n >= 0 {
                reply.extend_from_slice(path.as_bytes());
                reply.push(b':');
                let mut at = 0usize;
                while at < n as usize {
                    let Ok(entry) = libneo::parse_dirent_v1(&buf[at..n as usize]) else {
                        break;
                    };
                    reply.push(b' ');
                    reply.extend_from_slice(entry.name);
                    at += entry.record_len as usize;
                }
            }
            n
        }
        DesktopAction::Write { text, .. } => {
            let mut n = libneo::sys_write(file.0, text.as_ptr(), text.len());
            // "Replace the file with <text>": it ends where the text does.
            if n >= 0 {
                let cut = libneo::sys_ftruncate(file, n as u64);
                if cut < 0 {
                    n = cut;
                }
            }
            if n >= 0 {
                reply.extend_from_slice(b"Wrote ");
                push_num(reply, n as u64);
                reply.extend_from_slice(b" bytes to ");
                reply.extend_from_slice(path.as_bytes());
                reply.push(b'.');
            }
            n
        }
        // Answered above, before any cap.
        DesktopAction::Undo => 0,
    };
    crate::stage_b_log_bytes(b"DESKTOP arthur action outcome=");
    crate::stage_b_log_i64(outcome);
    crate::stage_b_log_newline();
    if outcome < 0 {
        reply.extend_from_slice(b"I couldn't ");
        reply.extend_from_slice(verb(kind));
        reply.push(b' ');
        reply.extend_from_slice(path.as_bytes());
        reply.extend_from_slice(b" (error ");
        push_num(reply, outcome.unsigned_abs());
        reply.extend_from_slice(b").");
    }
    let _ = surface.permission_done(outcome.min(0).unsigned_abs() as u32)?;
    // The boot test's proof that the WM revoked the lent cap: this copy no
    // longer reads.
    #[cfg(feature = "desktop-actions-probe")]
    {
        let mut byte = [0u8; 1];
        let after = libneo::sys_read(file, &mut byte);
        crate::stage_b_log_bytes(b"DESKTOP arthur lent cap after done read=");
        crate::stage_b_log_i64(after);
        crate::stage_b_log_newline();
    }
    let _ = libneo::sys_close(file);
    Ok(())
}

fn log_answer(kind: u16, path: &str, status: u32) {
    crate::stage_b_log_bytes(b"DESKTOP arthur permission action=");
    crate::stage_b_log_bytes(verb(kind));
    crate::stage_b_log_bytes(b" path=");
    crate::stage_b_log_bytes(path.as_bytes());
    crate::stage_b_log_bytes(b" status=");
    crate::stage_b_log_u64(u64::from(status));
    crate::stage_b_log_bytes(if status == STATUS_PERMISSION_GRANTED_ALWAYS {
        b" always"
    } else {
        b""
    });
    crate::stage_b_log_newline();
}

/// Boot test probes (`desktop-actions-probe`, #248 bounce): `stall` sends a
/// permission header and withholds its path (the WM must keep the lock
/// working and refuse it); `escapeprobe` asks, after 4 s (time for the
/// script's Super+Escape), to read `/neofs/escape.txt`, so the prompt comes
/// up while the keyboard is on the WM's own focus. Dexter 213: `intentstall`
/// sends the path and withholds the intent; `escapewait` holds the path 4 s
/// after the header (the Super+Escape lands while the WM waits for it);
/// `badidentity` names another surface (see [`bad_identity`]). `Some(0)`: handled (the
/// reply in `reply`); `Some(code)`: the channel failed; `None`: not a probe.
/// [`probe`]'s answer for `quithold`: the surface is destroyed, and Arthur
/// ends his session (exit 0).
#[cfg(feature = "desktop-actions-probe")]
pub const PROBE_QUIT: i32 = i32::MIN;

#[cfg(feature = "desktop-actions-probe")]
pub fn probe(surface: &mut ArthurSurface, line: &str, reply: &mut Vec<u8>) -> Option<i32> {
    reply.clear();
    let line = line.trim();
    match line {
        "stall" | "intentstall" => {
            let intent = line == "intentstall";
            let what: &[u8] = if intent { b"intent stall" } else { b"stall" };
            crate::stage_b_log_bytes(b"DESKTOP arthur permission ");
            crate::stage_b_log_bytes(what);
            crate::stage_b_log_bytes(b" sent");
            crate::stage_b_log_newline();
            match surface.permission_stall(intent) {
                Ok(status) => {
                    crate::stage_b_log_bytes(b"DESKTOP arthur permission ");
                    crate::stage_b_log_bytes(what);
                    crate::stage_b_log_bytes(b" status=");
                    crate::stage_b_log_u64(u64::from(status));
                    crate::stage_b_log_newline();
                    reply.extend_from_slice(b"(stall probe answered)");
                    Some(0)
                }
                Err(code) => Some(code),
            }
        }
        "escapeprobe" => {
            crate::stage_b_log_bytes(b"DESKTOP arthur escape probe armed");
            crate::stage_b_log_newline();
            let until = libneo::sys_clock_gettime(libneo::CLOCK_MONOTONIC)
                .unwrap_or(0)
                .saturating_add(4_000_000_000);
            while libneo::sys_clock_gettime(libneo::CLOCK_MONOTONIC).unwrap_or(u64::MAX) < until {
                libneo::sys_sched_yield();
            }
            let action = DesktopAction::Read {
                path: "/neofs/escape.txt",
            };
            match respond(surface, action, "escapeprobe", reply) {
                Ok(()) => Some(0),
                Err(code) => Some(code),
            }
        }
        // Dexter 213 item 2: Super+Escape pressed while the WM waits for the
        // path (held 4 s after the header).
        "escapewait" => {
            crate::stage_b_log_bytes(b"DESKTOP arthur escape wait armed");
            crate::stage_b_log_newline();
            crate::showcase_surface::HOLD_PATH_NS
                .store(4_000_000_000, core::sync::atomic::Ordering::Relaxed);
            let action = DesktopAction::Read {
                path: "/neofs/escape.txt",
            };
            match respond(surface, action, "escapewait", reply) {
                Ok(()) => Some(0),
                Err(code) => Some(code),
            }
        }
        // #138 review (Chad 5): read todo.txt (lent from the record, no
        // picker), keep the cap without sending DONE for 25 s (time for the
        // script's Super+L and unlock), then read through it: the WM must
        // have revoked it when the lock engaged.
        "lockhold" => match lock_hold(surface) {
            Ok(()) => {
                reply.extend_from_slice(b"(lock hold probe answered)");
                Some(0)
            }
            Err(code) => Some(code),
        },
        // #138 re-check (Chad 2): with a cap lent from the record and kept,
        // the owner's Super+L, then a request whose path isn't UTF-8 (byte
        // 0xff). The refusal must be recorded, and the kept cap dead.
        "lockqueue" => match lock_queue(surface) {
            Ok(()) => {
                reply.extend_from_slice(b"(lock queue probe answered)");
                Some(0)
            }
            Err(code) => Some(code),
        },
        // #138 re-check 2 (Dexter D3): after the owner's pick, Arthur holds
        // the lend until the lock takes the input route from him (the
        // script's Super+L), at most 4 s, inside the WM's 5 s bound. The WM's
        // decision must be `N`: nothing lent, Arthur's answer a denial.
        "holdready" => {
            crate::showcase_surface::HOLD_LEND_NS
                .store(4_000_000_000, core::sync::atomic::Ordering::Relaxed);
            let action = DesktopAction::Read {
                path: "/neofs/escape.txt",
            };
            match respond(surface, action, "holdready", reply) {
                Ok(()) => Some(0),
                Err(code) => Some(code),
            }
        }
        // #138 re-check 2 (Chad 5): a read of todo.txt (lent from the record)
        // whose reply Arthur doesn't take until the script's key, typed once
        // the WM has given it up and the lock is undone. The WM must keep the
        // lock live meanwhile, give the request up as undelivered, and owe
        // him the reply.
        "stallreply" => match surface.permission_unanswered("/neofs/todo.txt", "stallreply") {
            Ok(status) => {
                crate::stage_b_log_bytes(b"DESKTOP arthur reply stall done status=");
                crate::stage_b_log_u64(u64::from(status));
                crate::stage_b_log_newline();
                reply.extend_from_slice(b"(reply stall probe answered)");
                Some(0)
            }
            Err(code) => Some(code),
        },
        // Landing run 47735067681: a lend of todo.txt (from the record) that
        // Arthur holds, before the offer (`lateoffer`) or after it, before his
        // `R` (`lateready`), until the script's key, which it types once the
        // WM has given the lend up. Arthur must hear "given up" (status 36),
        // and his next request must work.
        // Janus 820: `lategrant` holds after `G`, before the grant receive,
        // past the WM's fast release phase; the slow phase must release him.
        "lateoffer" | "lateready" | "lategrant" => {
            use crate::showcase_surface::{
                HOLD_KEY, HOLD_KEY_GRANT, HOLD_KEY_OFFER, HOLD_KEY_READY,
            };
            let (at, leg): (u8, &[u8]) = match line {
                "lateoffer" => (HOLD_KEY_OFFER, b"offer"),
                "lateready" => (HOLD_KEY_READY, b"ready"),
                _ => (HOLD_KEY_GRANT, b"grant"),
            };
            HOLD_KEY.store(at, core::sync::atomic::Ordering::Relaxed);
            let read = DesktopAction::Read {
                path: "/neofs/todo.txt",
            };
            let late = respond(surface, read, line, reply);
            let next = late.and_then(|()| respond(surface, read, "latenext", reply));
            match next {
                Ok(()) => {
                    crate::stage_b_log_bytes(b"DESKTOP arthur late lend done leg=");
                    crate::stage_b_log_bytes(leg);
                    crate::stage_b_log_newline();
                    Some(0)
                }
                Err(code) => Some(code),
            }
        }
        // #138 re-check 3 (Chad): a done whose reply Arthur takes only after
        // 10 s. The WM must not wait on it: Super+L locks and draws meanwhile.
        "donestall" => match surface.permission_done_late(0, 10_000_000_000) {
            Ok(status) => {
                crate::stage_b_log_bytes(b"DESKTOP arthur done stall status=");
                crate::stage_b_log_u64(u64::from(status));
                crate::stage_b_log_newline();
                reply.extend_from_slice(b"(done stall probe answered)");
                Some(0)
            }
            Err(code) => Some(code),
        },
        // #138 re-check 4 (Dexter 515): the next yield (the script's Esc)
        // takes the WM's reply 4 s late (inside the WM's 5 s bound). The WM must
        // deliver it before Home's resume, serving the lock meanwhile.
        "yieldhold" => {
            crate::showcase_surface::HOLD_ACK_NS
                .store(4_000_000_000, core::sync::atomic::Ordering::Relaxed);
            crate::stage_b_log_bytes(b"DESKTOP arthur yield hold armed");
            crate::stage_b_log_newline();
            reply.extend_from_slice(b"(yield hold armed)");
            Some(0)
        }
        // The same for a destroy, sent now: Arthur takes its reply 4 s late,
        // then exits. The WM must deliver it before it waits for his exit.
        "quithold" => {
            crate::showcase_surface::HOLD_ACK_NS
                .store(4_000_000_000, core::sync::atomic::Ordering::Relaxed);
            Some(match surface.destroy() {
                Ok(()) => {
                    crate::stage_b_log_bytes(b"DESKTOP arthur destroy acked");
                    crate::stage_b_log_newline();
                    PROBE_QUIT
                }
                Err(code) => code,
            })
        }
        "badidentity" => match bad_identity(surface) {
            Ok(()) => {
                reply.extend_from_slice(b"(identity probe answered)");
                Some(0)
            }
            Err(code) => Some(code),
        },
        _ => None,
    }
}

#[cfg(feature = "desktop-actions-probe")]
fn lock_hold(surface: &mut ArthurSurface) -> Result<(), i32> {
    let path = "/neofs/todo.txt";
    let (status, lent) = surface.permission(READ, path, "lockhold", rights(READ))?;
    let Some((cap, _)) = lent else {
        crate::stage_b_log_bytes(b"DESKTOP arthur lock hold status=");
        crate::stage_b_log_u64(u64::from(status));
        crate::stage_b_log_newline();
        return Ok(());
    };
    crate::stage_b_log_bytes(b"DESKTOP arthur lock hold armed");
    crate::stage_b_log_newline();
    let now = || libneo::sys_clock_gettime(libneo::CLOCK_MONOTONIC).unwrap_or(u64::MAX);
    let until = now().saturating_add(25_000_000_000);
    while now() < until {
        libneo::sys_sched_yield();
    }
    let file = FileHandle(cap.0);
    let mut byte = [0u8; 1];
    let read = libneo::sys_read(file, &mut byte);
    crate::stage_b_log_bytes(b"DESKTOP arthur lock hold read=");
    crate::stage_b_log_i64(read);
    crate::stage_b_log_newline();
    let _ = surface.permission_done(0)?;
    let _ = libneo::sys_close(file);
    Ok(())
}

/// #138 re-check (Chad 2): a read of todo.txt lent from the record and
/// kept; `DESKTOP arthur lock queue armed`; 6 s for the script's Super+L;
/// then a read request for the one byte 0xff, sent behind the lock. Logs
/// `DESKTOP arthur lock queue status=S read=N`: the refusal's status, and the
/// kept cap's read (negative: the lock revoked it).
#[cfg(feature = "desktop-actions-probe")]
fn lock_queue(surface: &mut ArthurSurface) -> Result<(), i32> {
    let (status, lent) = surface.permission(READ, "/neofs/todo.txt", "lockqueue", rights(READ))?;
    let Some((cap, _)) = lent else {
        crate::stage_b_log_bytes(b"DESKTOP arthur lock queue lend status=");
        crate::stage_b_log_u64(u64::from(status));
        crate::stage_b_log_newline();
        return Ok(());
    };
    crate::stage_b_log_bytes(b"DESKTOP arthur lock queue armed");
    crate::stage_b_log_newline();
    let now = || libneo::sys_clock_gettime(libneo::CLOCK_MONOTONIC).unwrap_or(u64::MAX);
    let until = now().saturating_add(6_000_000_000);
    while now() < until {
        libneo::sys_sched_yield();
    }
    let status = surface.permission_raw(&[0xff])?;
    let file = FileHandle(cap.0);
    let mut byte = [0u8; 1];
    let read = libneo::sys_read(file, &mut byte);
    crate::stage_b_log_bytes(b"DESKTOP arthur lock queue status=");
    crate::stage_b_log_u64(u64::from(status));
    crate::stage_b_log_bytes(b" read=");
    crate::stage_b_log_i64(read);
    crate::stage_b_log_newline();
    let _ = libneo::sys_close(file);
    Ok(())
}

/// Dexter 213 item 4: a request, then a done, naming another surface. The
/// request is refused with nothing lent; with a cap lent (the recorded
/// todo.txt), a wrong done is refused and leaves it lent, and the right one
/// revokes it. Logs `DESKTOP arthur identity probe request=S` and
/// `... bad_done=S read=N good_done=S read=N`.
#[cfg(feature = "desktop-actions-probe")]
fn bad_identity(surface: &mut ArthurSurface) -> Result<(), i32> {
    use core::sync::atomic::Ordering;
    let flip = &crate::showcase_surface::FLIP_IDENTITY;
    let path = "/neofs/todo.txt";
    flip.store(true, Ordering::Relaxed);
    let (status, cap) = surface.permission(READ, path, "badidentity", rights(READ))?;
    crate::stage_b_log_bytes(b"DESKTOP arthur identity probe request=");
    crate::stage_b_log_u64(u64::from(status));
    crate::stage_b_log_bytes(if cap.is_some() { b" lent" } else { b"" });
    crate::stage_b_log_newline();
    let (status, cap) = surface.permission(READ, path, "badidentity", rights(READ))?;
    let Some((cap, _)) = cap else {
        crate::stage_b_log_bytes(b"DESKTOP arthur identity probe lend status=");
        crate::stage_b_log_u64(u64::from(status));
        crate::stage_b_log_newline();
        return Ok(());
    };
    let file = FileHandle(cap.0);
    let mut byte = [0u8; 1];
    flip.store(true, Ordering::Relaxed);
    let bad = surface.permission_done(0)?;
    let bad_read = libneo::sys_read(file, &mut byte);
    let good = surface.permission_done(0)?;
    let good_read = libneo::sys_read(file, &mut byte);
    let _ = libneo::sys_close(file);
    crate::stage_b_log_bytes(b"DESKTOP arthur identity probe bad_done=");
    crate::stage_b_log_u64(u64::from(bad));
    crate::stage_b_log_bytes(b" read=");
    crate::stage_b_log_i64(bad_read);
    crate::stage_b_log_bytes(b" good_done=");
    crate::stage_b_log_u64(u64::from(good));
    crate::stage_b_log_bytes(b" read=");
    crate::stage_b_log_i64(good_read);
    crate::stage_b_log_newline();
    Ok(())
}

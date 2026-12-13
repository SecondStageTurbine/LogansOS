// SPDX-License-Identifier: MPL-2.0
//! Secret pages (OT-131; `docs/DESIGN-2026-12-13-secret-pages.md`, cleared at
//! `beb205ddb`): the pure accounting core. No kernel dependencies, so
//! `tools/secret-pages-logic-tests` path-mods it and drives every move.
//!
//! - [`pages_for_request`]: `SYS_MAP_SECRET`'s size rule (§3.1).
//! - [`ProcessCount`]: the per-process secret count, capped at
//!   [`SECRET_PER_PROCESS_MAX`], reserved for a whole request before any page
//!   is allocated and returned one page at a time after that page's zero.
//! - [`Slots`]: the system-wide slots, by class (§3.2b step 1). The kernel
//!   holds one `Slots` under the queue's leaf lock and makes every class move
//!   through it, one move per locked section.
//! - [`Snapshot`]: one locked read of all five classes; the shutdown line.
//!
//! **The counts are of slots, not frames** (relay 995). A frame between the
//! worker's slot return ([`Slots::release_slot`]) and the allocator's free
//! holds no slot and is in no class: at most one such frame, already zeroed.

#![allow(dead_code)] // the host tests drive moves the kernel build gates off

/// The system-wide cap on slots: mapped plus retired-and-not-yet-returned
/// (4 MiB of 4 KiB pages). The retirement ring has this many entries, so a
/// push can never find it full.
pub const SECRET_PAGES_MAX: u32 = 1024;
/// The per-process cap.
pub const SECRET_PER_PROCESS_MAX: u32 = 64;
/// The most pages one `SYS_MAP_SECRET` call may ask for.
pub const SECRET_MAX_PAGES_PER_CALL: u64 = 16;
const PAGE: u64 = 4096;

/// Why a secret-page request or move was refused.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SecretError {
    /// The size is zero, not a page multiple, or more than 16 pages (`EINVAL`).
    BadSize,
    /// The process would hold more than 64 secret pages (`ENOMEM`).
    ProcessCap,
    /// The system-wide slots are exhausted (`ENOMEM`).
    NoSlots,
    /// Shutdown has closed admission (`EAGAIN`).
    Draining,
    /// A move that the class counts cannot support: a kernel bug. The kernel
    /// asserts on it; the counts are left unchanged.
    Bookkeeping,
}

/// `SYS_MAP_SECRET`'s size rule: a non-zero multiple of 4096, at most 16
/// pages. Returns the page count.
pub fn pages_for_request(size: u64) -> Result<u64, SecretError> {
    if size == 0 || !size.is_multiple_of(PAGE) {
        return Err(SecretError::BadSize);
    }
    let pages = size / PAGE;
    if pages > SECRET_MAX_PAGES_PER_CALL {
        return Err(SecretError::BadSize);
    }
    Ok(pages)
}

/// The per-process secret count. Reserved for a whole request before any
/// page exists; returned one page at a time, only after that page's zero
/// (the worker's locked step), so a sibling cannot refill the allowance
/// while pages still wait to be zeroed.
#[derive(Debug, Default)]
pub struct ProcessCount {
    held: u32,
}

impl ProcessCount {
    pub const fn new() -> Self {
        Self { held: 0 }
    }

    pub fn held(&self) -> u32 {
        self.held
    }

    /// Reserve `n` pages, all or nothing.
    pub fn reserve(&mut self, n: u32) -> Result<(), SecretError> {
        let next = self.held.checked_add(n).ok_or(SecretError::ProcessCap)?;
        if next > SECRET_PER_PROCESS_MAX {
            return Err(SecretError::ProcessCap);
        }
        self.held = next;
        Ok(())
    }

    /// Return `n` pages: the unused part of a reservation, or one page after
    /// its zero.
    pub fn release(&mut self, n: u32) -> Result<(), SecretError> {
        self.held = self.held.checked_sub(n).ok_or(SecretError::Bookkeeping)?;
        Ok(())
    }
}

/// The per-process rule as a pure step, for the kernel's lock-free count
/// (an atomic updated with this in a CAS loop): `held + n`, or refused.
pub fn process_reserve(held: u32, n: u32) -> Result<u32, SecretError> {
    let mut c = ProcessCount { held };
    c.reserve(n)?;
    Ok(c.held)
}

/// One locked read of all five classes (§3.2b step 4).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub struct Snapshot {
    pub mapped: u32,
    pub retiring: u32,
    pub queued: u32,
    pub worker: u32,
    pub zeroed: u32,
}

impl Snapshot {
    /// Every slot whose retirement began before this snapshot had been zeroed
    /// by it. Says nothing about `mapped`, and nothing about later retirement.
    pub fn complete(&self) -> bool {
        self.retiring == 0 && self.queued == 0 && self.worker == 0
    }

    /// Slots in use.
    pub fn total(&self) -> u32 {
        self.mapped + self.retiring + self.queued + self.worker + self.zeroed
    }
}

/// The system-wide slots by class. Every method is one move, made in one
/// section under the queue's leaf lock. `mapped` is derived, so no slot can be
/// in no class or in two.
#[derive(Debug, Default)]
pub struct Slots {
    total: u32,
    retiring: u32,
    queued: u32,
    worker: u32,
    zeroed: u32,
    draining: bool,
}

impl Slots {
    pub const fn new() -> Self {
        Self {
            total: 0,
            retiring: 0,
            queued: 0,
            worker: 0,
            zeroed: 0,
            draining: false,
        }
    }

    fn mapped(&self) -> u32 {
        self.total - self.retiring - self.queued - self.worker - self.zeroed
    }

    /// Reserve `n` slots for a new request (they enter `mapped`). Refused
    /// while draining or when the cap would be passed; all or nothing.
    pub fn reserve(&mut self, n: u32) -> Result<(), SecretError> {
        if self.draining {
            return Err(SecretError::Draining);
        }
        let next = self.total.checked_add(n).ok_or(SecretError::NoSlots)?;
        if next > SECRET_PAGES_MAX {
            return Err(SecretError::NoSlots);
        }
        self.total = next;
        Ok(())
    }

    /// Return `n` reserved slots whose pages were never published (the unused
    /// part of a request that failed part-way).
    pub fn unreserve(&mut self, n: u32) -> Result<(), SecretError> {
        if n > self.mapped() {
            return Err(SecretError::Bookkeeping);
        }
        self.total -= n;
        Ok(())
    }

    /// `mapped` → `retiring` for `n` slots: raised before their leaves are
    /// cleared (and only after the unmap's preflight), or for a teardown's
    /// collected batch before page-table storage is freed.
    pub fn begin_retire(&mut self, n: u32) -> Result<(), SecretError> {
        if n > self.mapped() {
            return Err(SecretError::Bookkeeping);
        }
        self.retiring += n;
        Ok(())
    }

    /// `retiring` → `queued`, at the push.
    pub fn push(&mut self) -> Result<(), SecretError> {
        if self.retiring == 0 || self.queued >= SECRET_PAGES_MAX {
            return Err(SecretError::Bookkeeping);
        }
        self.retiring -= 1;
        self.queued += 1;
        Ok(())
    }

    /// `queued` → `worker`, at the pop. `false` when nothing is queued.
    pub fn pop(&mut self) -> bool {
        if self.queued == 0 {
            return false;
        }
        self.queued -= 1;
        self.worker += 1;
        true
    }

    /// `worker` → `zeroed`, after the zero.
    pub fn zeroed_one(&mut self) -> Result<(), SecretError> {
        if self.worker == 0 {
            return Err(SecretError::Bookkeeping);
        }
        self.worker -= 1;
        self.zeroed += 1;
        Ok(())
    }

    /// `zeroed` → no slot: the worker's step 4, **before** the allocator's
    /// free. From here until the free, the frame is in no class.
    pub fn release_slot(&mut self) -> Result<(), SecretError> {
        if self.zeroed == 0 {
            return Err(SecretError::Bookkeeping);
        }
        self.zeroed -= 1;
        self.total -= 1;
        Ok(())
    }

    /// Close admission (shutdown step 2). Retirement keeps working.
    pub fn set_draining(&mut self) {
        self.draining = true;
    }

    pub fn draining(&self) -> bool {
        self.draining
    }

    /// The poll's predicate: slots still on their way to the zero.
    pub fn outstanding(&self) -> u32 {
        self.retiring + self.queued + self.worker
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            mapped: self.mapped(),
            retiring: self.retiring,
            queued: self.queued,
            worker: self.worker,
            zeroed: self.zeroed,
        }
    }
}

/// The shutdown line for a snapshot: `secret-pages: cutoff mapped=M
/// retiring=R queued=Q worker=W zeroed=Z complete=yes|no`. Written into
/// `out`; returns the length used. Fixed format, no allocation.
pub fn format_cutoff_line(s: &Snapshot, out: &mut [u8; 128]) -> usize {
    let mut w = Writer { buf: out, len: 0 };
    w.put(b"secret-pages: cutoff mapped=");
    w.num(s.mapped);
    w.put(b" retiring=");
    w.num(s.retiring);
    w.put(b" queued=");
    w.num(s.queued);
    w.put(b" worker=");
    w.num(s.worker);
    w.put(b" zeroed=");
    w.num(s.zeroed);
    w.put(if s.complete() {
        b" complete=yes".as_slice()
    } else {
        b" complete=no".as_slice()
    });
    w.len
}

struct Writer<'a> {
    buf: &'a mut [u8; 128],
    len: usize,
}

impl Writer<'_> {
    fn put(&mut self, s: &[u8]) {
        for &b in s {
            if self.len < self.buf.len() {
                self.buf[self.len] = b;
                self.len += 1;
            }
        }
    }

    fn num(&mut self, mut v: u32) {
        let mut digits = [0u8; 10];
        let mut n = 0;
        loop {
            digits[n] = b'0' + (v % 10) as u8;
            n += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        while n > 0 {
            n -= 1;
            let d = digits[n];
            self.put(&[d]);
        }
    }
}

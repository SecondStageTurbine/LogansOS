// SPDX-License-Identifier: MPL-2.0
//! The reporter (OT-134 note 22.3): what a fatal entry does with its
//! record. Four outcomes, decided in this order on the CPU's slot:
//!
//! | On entry | The CPU |
//! |---|---|
//! | no slot at all | counts itself and halts |
//! | `depth` already 2 or more | halts at once (the minimal tail) |
//! | `depth` 1 (already in the reporter) | nested path: publishes what it can, never calls the emitter |
//! | `depth` 0, wins the claim or already holds it | owner: reports, walks the slots twice, halts |
//! | `depth` 0, another CPU holds the claim | loser: publishes its record, halts |

use core::sync::atomic::AtomicU32;

use crate::cpu::{self, MAX_CPUS};
use crate::record::{self, Record};
use crate::screen::Band;
use crate::slots;
use crate::{Claim, test_tail, uart};

/// The kernel's words the reporter reads. Plain references: nothing here
/// is ever called.
pub struct Env<'a> {
    /// The claim word the panic shares (serial B0's or the progress
    /// console's `PANIC_CPU`), holding [`crate::NO_OWNER`] or an identity.
    pub claim: &'a AtomicU32,
    /// The registration table: each registered CPU's identity, by index.
    pub table: &'a [AtomicU32; MAX_CPUS],
}

/// Spins between the owner's two walks.
const WALK_DELAY_SPINS: u32 = 2_000_000;

/// The two outputs. Neither takes a lock and neither waits.
pub(crate) struct Out {
    band: Option<Band>,
}

impl Out {
    #[inline(never)]
    pub(crate) fn new() -> Out {
        Out { band: Band::load() }
    }

    #[inline(never)]
    pub(crate) fn put_byte(&mut self, byte: u8) {
        uart::put_byte(byte);
        if let Some(band) = self.band.as_mut() {
            band.put_byte(byte);
        }
    }

    /// Bytes of a string the kernel was built with.
    #[inline(never)]
    pub(crate) fn put_str(&mut self, s: &[u8]) {
        let mut i = 0;
        while i < s.len() {
            // SAFETY: `i < s.len()`.
            self.put_byte(unsafe { *s.as_ptr().add(i) });
            i += 1;
        }
    }

    /// Sixteen hexadecimal digits, most significant first.
    #[inline(never)]
    pub(crate) fn put_hex(&mut self, value: u64) {
        const DIGITS: [u8; 16] = *b"0123456789abcdef";
        let mut shift = 64;
        while shift != 0 {
            shift -= 4;
            self.put_byte(DIGITS[((value >> shift) & 15) as usize]);
        }
    }

    /// At most [`record::MAX_STRING`] bytes of a record's string; anything
    /// that is not printable ASCII is shown as `?`.
    #[inline(never)]
    fn put_record_string(&mut self, ptr: u64, len: u64) {
        let len = if len > record::MAX_STRING as u64 {
            record::MAX_STRING
        } else {
            len as usize
        };
        let mut i = 0;
        while i < len {
            // SAFETY: `ptr`/`len` are one `&'static str` (`Record::with_what`,
            // `with_name`); `i < len`.
            let byte = unsafe { *(ptr as *const u8).add(i) };
            self.put_byte(if (0x20..0x7f).contains(&byte) {
                byte
            } else {
                b'?'
            });
            i += 1;
        }
    }

    fn field(&mut self, label: &[u8], value: u64) {
        self.put_str(label);
        self.put_hex(value);
    }
}

/// The lines of one record.
#[inline(never)]
fn print_record(out: &mut Out, record: &Record, depth: u32) {
    let w = &record.words;
    let head = w[record::W_HEAD];
    out.put_str(b"[ fatal ] ");
    if w[record::W_WHAT_LEN] != 0 {
        out.put_record_string(w[record::W_WHAT_PTR], w[record::W_WHAT_LEN]);
    } else {
        out.put_str(record::kind_name(head as u8));
    }
    out.field(b" cpu=", w[record::W_CPU]);
    out.field(b" depth=", depth as u64);
    out.put_str(b"\n");
    test_tail::after_first_line();
    if head & record::FLAG_VECTOR != 0 {
        out.put_str(b"[ fatal ]");
        out.field(b" vector=", (head >> 16) & 0xff);
        if head & record::FLAG_ERROR_CODE != 0 {
            out.field(b" error=", w[record::W_ERROR]);
        }
        out.put_str(b"\n");
    }
    if head & (record::FLAG_FRAME | record::FLAG_LINK_RIP) != 0 {
        out.put_str(b"[ fatal ]");
        if head & record::FLAG_FRAME != 0 {
            out.field(b" rip=", w[record::W_RIP]);
        }
        if head & record::FLAG_LINK_RIP != 0 {
            out.field(b" link_rip=", w[record::W_LINK_RIP]);
        }
        if head & record::FLAG_FRAME != 0 {
            out.field(b" rsp=", w[record::W_RSP]);
        }
        out.put_str(b"\n");
    }
    if head & record::FLAG_FRAME != 0 {
        out.put_str(b"[ fatal ]");
        out.field(b" cs=", w[record::W_CS]);
        out.field(b" ss=", w[record::W_SS]);
        out.field(b" rflags=", w[record::W_RFLAGS]);
        out.put_str(b"\n");
    }
    if head & record::FLAG_CR2 != 0 {
        out.put_str(b"[ fatal ]");
        out.field(b" cr2=", w[record::W_CR2]);
        out.put_str(b"\n");
    }
    let first_label = record::extra_label(head as u8, 0);
    if head & record::FLAG_DETAIL != 0 || !first_label.is_empty() {
        out.put_str(b"[ fatal ]");
        if head & record::FLAG_DETAIL != 0 {
            out.field(b" detail=", w[record::W_DETAIL]);
        }
        let mut i = 0;
        while i < 4 {
            let label = record::extra_label(head as u8, i);
            if label.is_empty() {
                break;
            }
            out.field(label, w[(record::W_EXTRA + i) % record::WORDS]);
            i += 1;
        }
        out.put_str(b"\n");
    }
    if head as u8 == record::Kind::ThreadStackOverflow as u8 {
        // Derived from captured scalars; nothing is read from the stack that
        // overflowed. `detail`: site in bits 0..8 (0: at a context switch,
        // 1: in the timer interrupt), the damaged canary word's index in
        // bits 8..16, the stack's size in bits 16..48.
        let detail = w[record::W_DETAIL];
        let floor = w[record::W_EXTRA + 2];
        out.put_str(b"[ fatal ]");
        out.field(b" site=", detail & 0xff);
        out.field(b" word=", (detail >> 8) & 0xff);
        out.field(
            b" word_at=",
            floor.wrapping_add(((detail >> 8) & 0xff).wrapping_mul(16)),
        );
        out.field(b" top=", floor.wrapping_add((detail >> 16) & 0xffff_ffff));
        out.put_str(b"\n");
    }
    if w[record::W_NAME_LEN] != 0 {
        out.put_str(b"[ fatal ] name=");
        out.put_record_string(w[record::W_NAME_PTR], w[record::W_NAME_LEN]);
        out.put_str(b"\n");
    }
}

/// Which slots the owner has printed: each at most once, so a transcript
/// count has one meaning.
struct Printed([u64; 2]);

impl Printed {
    fn has(&self, slot: usize) -> bool {
        self.0[(slot >> 6) & 1] >> (slot & 63) & 1 == 1
    }
    fn set(&mut self, slot: usize) {
        self.0[(slot >> 6) & 1] |= 1 << (slot & 63);
    }
}

fn slot_header(out: &mut Out, slot: usize) {
    out.put_str(b"[ fatal ] second fatal, cpu ");
    if slot == slots::EARLY {
        out.field(b"unregistered id=", slots::early_owner_id() as u64);
    } else {
        out.put_hex(slot as u64);
    }
    out.field(b" depth=", slots::depth(slot) as u64);
}

fn slot_nested(out: &mut Out, slot: usize) {
    let nested = slots::nested(slot);
    if nested != 0 {
        out.put_str(b"[ fatal ]");
        out.field(b" nested=", nested);
        out.field(b" nested_more=", slots::nested_more(slot) as u64);
        out.put_str(b"\n");
    }
}

/// One walk over every slot. The first prints each `READY` slot; the last
/// also prints each slot still `WRITING` as incomplete. The record of a
/// slot that is not `READY` is never read.
#[inline(never)]
fn walk(out: &mut Out, printed: &mut Printed, last: bool) {
    let mut slot = 0;
    while slot < slots::SLOTS {
        if !printed.has(slot) {
            let state = slots::state(slot);
            if state == slots::READY {
                printed.set(slot);
                slot_header(out, slot);
                out.put_str(b":\n");
                let record = slots::read(slot);
                print_record(out, &record, slots::depth(slot));
                slot_nested(out, slot);
            } else if state == slots::WRITING && last {
                printed.set(slot);
                slot_header(out, slot);
                out.put_str(b": record incomplete\n");
                slot_nested(out, slot);
            }
        }
        slot += 1;
    }
}

#[inline(never)]
fn walks(out: &mut Out, quiet: bool) {
    // 22.7 group 3's control: no walk at all.
    if cfg!(feature = "walks-off") {
        return;
    }
    let mut printed = Printed([0; 2]);
    walk(out, &mut printed, false);
    let mut spins = 0;
    while spins < WALK_DELAY_SPINS {
        core::hint::spin_loop();
        spins += 1;
    }
    walk(out, &mut printed, true);
    // An ordinary panic's walks say nothing when there is nothing to say.
    if quiet && slots::unrecorded() == 0 {
        return;
    }
    out.put_str(b"[ fatal ]");
    out.field(b" unrecorded=", slots::unrecorded() as u64);
    out.field(b" uart_dropped=", uart::dropped() as u64);
    out.put_str(b"\n");
}

/// An ordinary panic that owns the claim, after its primary lines and
/// before its flush, its bar and any test exit: print the fatal entries
/// other CPUs published while it ran (22.3, 22.10 question 1).
#[inline(never)]
pub fn panic_walks() {
    let mut out = Out::new();
    walks(&mut out, true);
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn interrupts_off() {
    // SAFETY: masks maskable interrupts on this CPU, which never leaves the
    // reporter.
    unsafe { core::arch::asm!("cli", options(nomem, nostack)) };
}
#[cfg(not(target_arch = "x86_64"))]
fn interrupts_off() {}

/// One line of a record, as text, for the kernel's durable copy (an
/// ordinary CPU writes it to the log by the ordinary route; this is not on
/// a fatal path). Returns the bytes written to `buf`.
pub fn line_into(record: &Record, slot: usize, buf: &mut [u8]) -> usize {
    struct Line<'a> {
        buf: &'a mut [u8],
        len: usize,
    }
    impl Line<'_> {
        fn byte(&mut self, byte: u8) {
            if let Some(at) = self.buf.get_mut(self.len) {
                *at = byte;
                self.len += 1;
            }
        }
        fn str(&mut self, s: &[u8]) {
            for byte in s {
                self.byte(*byte);
            }
        }
        fn hex(&mut self, value: u64) {
            const DIGITS: [u8; 16] = *b"0123456789abcdef";
            let mut shift = 64;
            while shift != 0 {
                shift -= 4;
                self.byte(DIGITS[((value >> shift) & 15) as usize]);
            }
        }
    }
    let w = &record.words;
    let head = w[record::W_HEAD];
    let mut line = Line { buf, len: 0 };
    line.str(b"[ fatal ] logged from slot ");
    line.hex(slot as u64);
    line.str(b": ");
    if w[record::W_WHAT_LEN] != 0 {
        let len = (w[record::W_WHAT_LEN] as usize).min(record::MAX_STRING);
        let mut i = 0;
        while i < len {
            // SAFETY: one `&'static str` (`Record::with_what`); `i < len`.
            let byte = unsafe { *(w[record::W_WHAT_PTR] as *const u8).add(i) };
            line.byte(if (0x20..0x7f).contains(&byte) {
                byte
            } else {
                b'?'
            });
            i += 1;
        }
    } else {
        line.str(record::kind_name(head as u8));
    }
    line.str(b" cpu=");
    line.hex(w[record::W_CPU]);
    if head & record::FLAG_VECTOR != 0 {
        line.str(b" vector=");
        line.hex((head >> 16) & 0xff);
    }
    if head & record::FLAG_FRAME != 0 {
        line.str(b" rip=");
        line.hex(w[record::W_RIP]);
        line.str(b" rsp=");
        line.hex(w[record::W_RSP]);
    }
    if head & record::FLAG_LINK_RIP != 0 {
        line.str(b" link_rip=");
        line.hex(w[record::W_LINK_RIP]);
    }
    line.len
}

/// A fatal entry's one call. Never returns.
#[inline(never)]
pub fn report(record: &Record, env: &Env<'_>) -> ! {
    report_as(record, env, true)
}

/// The terminal NMI's call (note 22.3): **it halts one CPU and the machine
/// goes on**, so it does not claim the output. With no claim held it prints
/// its record through the lock-free outputs, publishes it to its own slot
/// (an owner that comes later prints it under "second fatal"; an ordinary
/// CPU copies it to the log) and halts. If another CPU already holds the
/// claim it publishes and halts without output, like any loser; if this CPU
/// holds it (an NMI on the panic's own CPU), it reports as the owner.
///
/// Stated limit: an unclaimed print can interleave on the UART with a live
/// writer on another CPU (CP-125's accepted shape, as F0a's NMI print had).
#[inline(never)]
pub fn report_local(record: &Record, env: &Env<'_>) -> ! {
    report_as(record, env, false)
}

#[inline(never)]
fn report_as(record: &Record, env: &Env<'_>, claims: bool) -> ! {
    interrupts_off();
    let id = cpu::apic_id();
    let Some(slot) = slots::slot_for(cpu::lookup(env.table, id), id) else {
        crate::halt();
    };
    let depth = slots::enter(slot);
    // (`no-depth-check` is 22.7 group 4a's control: a fault in the reporter
    // starts the report again.)
    let depth = if cfg!(feature = "no-depth-check") {
        0
    } else {
        depth
    };
    if depth >= 2 {
        // The minimal tail: no store, no output.
        crate::halt();
    }
    let mut record = *record;
    record.words[record::W_CPU] = id as u64;
    let w = &record.words;
    let nested_rip = if w[record::W_HEAD] & record::FLAG_LINK_RIP != 0 {
        w[record::W_LINK_RIP]
    } else {
        w[record::W_RIP]
    };
    if depth == 1 {
        // Already in the reporter on this CPU: never the emitter again.
        slots::publish(slot, &record, nested_rip);
        test_tail::reporter_fault(env, id, slot);
        crate::halt();
    }
    let claim = if claims {
        crate::claim(env.claim, id)
    } else {
        match env.claim.load(core::sync::atomic::Ordering::Acquire) {
            crate::NO_OWNER => {
                // Nobody owns the output and this entry does not take it.
                let mut out = Out::new();
                print_record(&mut out, &record, depth);
                slots::publish(slot, &record, nested_rip);
                test_tail::local_verdict(&mut out, &record, slot, env);
                crate::halt()
            }
            owner if owner == id => Claim::Held,
            _ => Claim::Lost,
        }
    };
    match claim {
        Claim::Won | Claim::Held => {
            let mut out = Out::new();
            print_record(&mut out, &record, depth);
            walks(&mut out, false);
            test_tail::verdict(&mut out, &record, slot);
            crate::halt()
        }
        Claim::Lost => {
            slots::publish(slot, &record, nested_rip);
            test_tail::loser_published();
            crate::halt()
        }
    }
}

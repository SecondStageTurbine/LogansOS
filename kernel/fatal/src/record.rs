// SPDX-License-Identifier: MPL-2.0
//! What a fatal entry hands over (OT-134 note 22.1): a fixed record of
//! plain words. No field is a call target: there is no `fmt::Arguments`, no
//! `&dyn`, no closure and no function pointer. The two strings are pointers
//! to bytes the kernel was built with; the emitter reads at most
//! [`MAX_STRING`] of them.

/// Words in a record.
pub const WORDS: usize = 20;
/// The most bytes read from a record's string.
pub const MAX_STRING: usize = 48;

/// What kind of fatal entry this is. The value is a table index.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Kind {
    /// A CPU exception in ring 0; `what` is its name.
    Exception = 0,
    Nmi = 1,
    MachineCheck = 2,
    /// The stack canary's stop (a software stop: no CPU frame).
    ThreadStackOverflow = 3,
    /// A double fault in an inference stack's guard.
    InferenceStackOverflow = 4,
    // Later rungs' halts (OT-134 P0b, R0, R1): named now so their records
    // need no new kind.
    SwitchAtDepth = 5,
    IrqStackOverflow = 6,
    IrqStackUnderflow = 7,
    FaultInIrqStack = 8,
    NestingCap = 9,
    /// OT-134 P0b: an interrupt tail read an action tag outside 0 to 4.
    BadTailAction = 10,
    /// OT-134 P0b (note 19.3): the interrupt flag was set inside a
    /// handler's body window; `what` says where it was seen.
    InterruptFlagInBody = 11,
}

/// The fixed label of each `extra` word, by kind. An empty label ends the
/// list.
const EXTRA_LABELS: [[&[u8]; 4]; 16] = {
    let none: [&[u8]; 4] = [b"", b"", b"", b""];
    let mut t = [none; 16];
    t[Kind::ThreadStackOverflow as usize] =
        [b" value_low=", b" value_high=", b" floor=", b" thread="];
    t[Kind::InferenceStackOverflow as usize] = [b" guard=", b"", b"", b""];
    t[Kind::SwitchAtDepth as usize] = [b" depth=", b"", b"", b""];
    t[Kind::NestingCap as usize] = [b" depth=", b"", b"", b""];
    t[Kind::BadTailAction as usize] = [b" action=", b"", b"", b""];
    t[Kind::InterruptFlagInBody as usize] = [b" depth=", b"", b"", b""];
    t
};

/// The kind's own name, used when the entry gave none.
const KIND_NAMES: [&[u8]; 16] = [
    b"CPU exception",
    b"NMI",
    b"MACHINE_CHECK",
    b"kernel thread stack overflow",
    b"inference stack overflow",
    b"switch at non-zero interrupt depth",
    b"interrupt stack overflow",
    b"interrupt stack underflow",
    b"fault inside the interrupt stack",
    b"interrupt nesting cap",
    b"bad interrupt tail action",
    b"interrupt flag set in a handler body",
    b"?",
    b"?",
    b"?",
    b"?",
];

pub(crate) fn kind_name(kind: u8) -> &'static [u8] {
    KIND_NAMES[(kind & 15) as usize]
}

pub(crate) fn extra_label(kind: u8, index: usize) -> &'static [u8] {
    EXTRA_LABELS[(kind & 15) as usize][index & 3]
}

// Word 0's fields.
pub(crate) const FLAG_FRAME: u64 = 1 << 8;
pub(crate) const FLAG_ERROR_CODE: u64 = 1 << 9;
pub(crate) const FLAG_CR2: u64 = 1 << 10;
pub(crate) const FLAG_LINK_RIP: u64 = 1 << 11;
pub(crate) const FLAG_VECTOR: u64 = 1 << 12;
pub(crate) const FLAG_DETAIL: u64 = 1 << 13;

// Word indices.
pub(crate) const W_HEAD: usize = 0;
pub(crate) const W_ERROR: usize = 1;
pub(crate) const W_RIP: usize = 2;
pub(crate) const W_CS: usize = 3;
pub(crate) const W_RFLAGS: usize = 4;
pub(crate) const W_RSP: usize = 5;
pub(crate) const W_SS: usize = 6;
pub(crate) const W_CR2: usize = 7;
pub(crate) const W_LINK_RIP: usize = 8;
pub(crate) const W_CPU: usize = 9;
pub(crate) const W_DETAIL: usize = 10;
pub(crate) const W_EXTRA: usize = 11;
pub(crate) const W_WHAT_PTR: usize = 15;
pub(crate) const W_WHAT_LEN: usize = 16;
pub(crate) const W_NAME_PTR: usize = 17;
pub(crate) const W_NAME_LEN: usize = 18;

/// A fatal entry's record. Built by value on the entry's stack; nothing in
/// it is read from the stack that faulted.
#[derive(Clone, Copy)]
pub struct Record {
    pub(crate) words: [u64; WORDS],
}

impl Record {
    /// A record of `kind` with nothing else set.
    #[inline(always)]
    pub const fn new(kind: Kind) -> Self {
        let mut words = [0; WORDS];
        words[W_HEAD] = kind as u64;
        Record { words }
    }

    /// The kind's byte.
    #[inline(always)]
    pub const fn kind(&self) -> u8 {
        self.words[W_HEAD] as u8
    }

    /// The vector, when one was given.
    #[inline(always)]
    pub const fn vector(&self) -> Option<u8> {
        if self.words[W_HEAD] & FLAG_VECTOR != 0 {
            Some((self.words[W_HEAD] >> 16) as u8)
        } else {
            None
        }
    }

    #[inline(always)]
    pub const fn with_vector(mut self, vector: u8) -> Self {
        self.words[W_HEAD] |= FLAG_VECTOR | (vector as u64) << 16;
        self
    }

    #[inline(always)]
    pub const fn with_error_code(mut self, error: u64) -> Self {
        self.words[W_HEAD] |= FLAG_ERROR_CODE;
        self.words[W_ERROR] = error;
        self
    }

    /// The CPU's five-word frame. A software stop has none and leaves this
    /// unset: nothing is fetched from the stack it left.
    #[inline(always)]
    pub const fn with_frame(mut self, rip: u64, cs: u64, rflags: u64, rsp: u64, ss: u64) -> Self {
        self.words[W_HEAD] |= FLAG_FRAME;
        self.words[W_RIP] = rip;
        self.words[W_CS] = cs;
        self.words[W_RFLAGS] = rflags;
        self.words[W_RSP] = rsp;
        self.words[W_SS] = ss;
        self
    }

    #[inline(always)]
    pub const fn with_cr2(mut self, cr2: u64) -> Self {
        self.words[W_HEAD] |= FLAG_CR2;
        self.words[W_CR2] = cr2;
        self
    }

    /// `rip` (or a return address the stop holds) with the load slide
    /// removed.
    #[inline(always)]
    pub const fn with_link_rip(mut self, link_rip: u64) -> Self {
        self.words[W_HEAD] |= FLAG_LINK_RIP;
        self.words[W_LINK_RIP] = link_rip;
        self
    }

    /// One word of small scalars whose packing is fixed per kind (the
    /// canary: site in bits 0 to 7, the damaged word's index in bits 8 to
    /// 15).
    #[inline(always)]
    pub const fn with_detail(mut self, detail: u64) -> Self {
        self.words[W_HEAD] |= FLAG_DETAIL;
        self.words[W_DETAIL] = detail;
        self
    }

    /// The kind's labelled words, in the kind's fixed order.
    #[inline(always)]
    pub const fn with_extra(mut self, extra: [u64; 4]) -> Self {
        self.words[W_EXTRA] = extra[0];
        self.words[W_EXTRA + 1] = extra[1];
        self.words[W_EXTRA + 2] = extra[2];
        self.words[W_EXTRA + 3] = extra[3];
        self
    }

    /// The trap's fixed name (a string the kernel was built with).
    #[inline(always)]
    pub fn with_what(mut self, what: &'static str) -> Self {
        self.words[W_WHAT_PTR] = what.as_ptr() as u64;
        self.words[W_WHAT_LEN] = what.len() as u64;
        self
    }

    /// A name the entry already holds (the thread's, for the canary).
    #[inline(always)]
    pub fn with_name(mut self, name: &'static str) -> Self {
        self.words[W_NAME_PTR] = name.as_ptr() as u64;
        self.words[W_NAME_LEN] = name.len() as u64;
        self
    }

    /// As [`Record::with_name`], from the parts the canary's register
    /// transfer carries.
    ///
    /// # Safety
    /// `ptr` and `len` are one `&'static str`.
    #[inline(always)]
    pub unsafe fn with_name_parts(mut self, ptr: *const u8, len: usize) -> Self {
        self.words[W_NAME_PTR] = ptr as u64;
        self.words[W_NAME_LEN] = len as u64;
        self
    }
}

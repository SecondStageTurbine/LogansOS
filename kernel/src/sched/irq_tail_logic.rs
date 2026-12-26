// SPDX-License-Identifier: MPL-2.0
//! OT-134 P0b: the interrupt tail's layout and its choice, with no kernel
//! dependency (host-tested by `tools/irq-tail-logic-tests`). The kernel side
//! is `irq_tail.rs`.

/// Action tags (note 19.1). The stub writes [`ACTION_NONE`]; only the
/// decision writes the rest, once.
pub const ACTION_NONE: u64 = 0;
pub const ACTION_SWITCH: u64 = 1;
/// A switch, then the one lock in `release[0]` released on the new stack.
/// No P0b producer: the layout reserves it for the hopping rungs.
pub const ACTION_SWITCH_RELEASE1: u64 = 2;
/// A switch, then `release[0]` and `release[1]`. No P0b producer either.
pub const ACTION_SWITCH_RELEASE2: u64 = 3;
pub const ACTION_EXIT: u64 = 4;

/// Request bits a body returns.
/// The quantum is up (the timer).
pub const REQ_TICK: u64 = 1;
/// Check for a forced exit (taken only if ring 3 was interrupted).
pub const REQ_EXIT_CHECK: u64 = 2;

/// The decision's result, in the stub's own frame (note 19.1). One layout in
/// every build: the assembly has one set of offsets.
#[repr(C)]
pub struct TailSlot {
    pub action: u64,
    pub prev_rsp_ptr: u64,
    pub next_rsp: u64,
    /// With `xsave-fpu`; otherwise written 0 and never read.
    pub prev_fpu: u64,
    pub next_fpu: u64,
    /// The lock addresses for actions 2 and 3; otherwise 0.
    pub release: [u64; 2],
}

/// What the stubs reserve: the slot, rounded up so the call stays 16-aligned.
pub const TAIL_SLOT_RESERVE: usize = 64;

/// Checked at compile time in every kernel build (with and without
/// `xsave-fpu`: the layout has no configured field) and by the host tests.
const _: () = {
    assert!(core::mem::size_of::<TailSlot>() == 56);
    assert!(core::mem::align_of::<TailSlot>() == 8);
    assert!(core::mem::size_of::<TailSlot>() <= TAIL_SLOT_RESERVE);
    assert!(TAIL_SLOT_RESERVE.is_multiple_of(16));
    assert!(core::mem::offset_of!(TailSlot, action) == 0);
    assert!(core::mem::offset_of!(TailSlot, prev_rsp_ptr) == 8);
    assert!(core::mem::offset_of!(TailSlot, next_rsp) == 16);
    assert!(core::mem::offset_of!(TailSlot, prev_fpu) == 24);
    assert!(core::mem::offset_of!(TailSlot, next_fpu) == 32);
    assert!(core::mem::offset_of!(TailSlot, release) == 40);
};

impl TailSlot {
    /// A slot as the stub leaves it before the body.
    pub const EMPTY: TailSlot = TailSlot {
        action: ACTION_NONE,
        prev_rsp_ptr: 0,
        next_rsp: 0,
        prev_fpu: 0,
        next_fpu: 0,
        release: [0; 2],
    };
}

/// What the outermost tail does with a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Nothing,
    /// The quantum is up: `on_tick`'s gates, then `rotate`.
    Tick,
    /// End the interrupted thread.
    Exit,
}

/// The outermost tail's choice (note 17.1, 18.1): the entry's own request
/// folded with what nested arrivals deferred; an exit only when ring 3 was
/// interrupted (`interrupted`'s low two bits), asked for, and wanted, and
/// then before any tick: the two are exclusive. `exit_wanted` is asked
/// only in that case.
pub fn choose(
    request: u64,
    pending: u64,
    interrupted: u64,
    exit_wanted: impl FnOnce() -> bool,
) -> Choice {
    let request = request | pending;
    if interrupted & 3 != 0 && request & REQ_EXIT_CHECK != 0 && exit_wanted() {
        Choice::Exit
    } else if request & REQ_TICK != 0 {
        Choice::Tick
    } else {
        Choice::Nothing
    }
}

// SPDX-License-Identifier: MPL-2.0
//! OT-129 rung 2b.3 (first half): the installer's signed-release check
//! (`docs/THINK-2026-12-13-ot129-2b3-install-admission.md`, 3.2 to 3.4, 4).
//!
//! An install medium carries a signed release manifest as a second boot
//! module (`/install/manifest`). Before anything is written (W0), the
//! installer checks, against the trust anchor this kernel was built with:
//!
//! 1. the anchor verifies under its own root pair;
//! 2. the manifest is admitted as a fresh install
//!    (`signed_manifest_core::fresh::admit_fresh_under`): both signatures,
//!    the release key the anchor names, the anchor's epoch, this product
//!    and platform, built against exactly this anchor, applied over nothing;
//! 3. the inventory matches in both directions
//!    (`signed_manifest_core::fresh::check_inventory`): everything the
//!    installer would install is in the manifest with its length and
//!    SHA-512, and the manifest names nothing else.
//!
//! Steps 1 and 2 are one signature check each. Each borrows the inference
//! stack through its own entry (`mm::inference_stack::try_run`): interrupts
//! on, the yielding lock, held for that one check. Nothing but the verifier
//! runs there, and no lock of the installer's is held across it. A caller
//! whose process was torn down while it waited gets `Cancelled`, which is
//! about the caller and is never cached.
//!
//! Step 3 hashes every file on the caller's own stack, inside an explicit
//! interrupts-on window: `SYS_INSTALL_LIST` reaches here with interrupts
//! off, and a model is hundreds of megabytes (CP-64, CP-74). The window
//! covers pure hashing over resident boot modules; no lock, claim or
//! user-access window is held across it. (`SYS_INSTALL_RUN` already runs
//! inside a window of its own; there this one changes nothing.)
//!
//! **This half verifies and cannot install.** With the feature on, the
//! installer's preflight refuses every medium before the first write, a
//! valid one included (`installer::Refused::VerifyOnly`): writing the trust
//! record is the second half, and an install without its record must not
//! exist.
//!
//! Not checked here: the manifest's expiry. The kernel has no confirmed
//! time at install, and an unconfirmed clock must not refuse a release
//! (rung 2a's rule), so `now` is `None`.

extern crate alloc;

use signed_manifest_core::Error;
use signed_manifest_core::admit::Refused as NotAdmitted;
use signed_manifest_core::fresh::{
    Fresh, InventoryError, Item, admit_fresh_under, check_inventory,
};
use signed_manifest_core::verify::TrustedRoot;

use crate::install_manifest_logic as logic;
use crate::mm::inference_stack;
use crate::serial_println;
use crate::sync::SwitchMutex;
use signed_manifest_core::StackBounds;

/// The trust anchor: the root metadata object this kernel was built
/// against. xtask names the file (`LOGANSOS_TRUST_ANCHOR`); gate images use
/// the test root, and a product image built against it is refused there.
pub static ANCHOR: &[u8] = include_bytes!(env!("LOGANSOS_TRUST_ANCHOR"));

const PRODUCT: [u8; 16] = label(logic::PRODUCT);
const PLATFORM: [u8; 16] = label(logic::PLATFORM);

/// A zero-padded label, at compile time.
const fn label(text: &str) -> [u8; 16] {
    let bytes = text.as_bytes();
    assert!(!bytes.is_empty() && bytes.len() <= 16);
    let mut out = [0u8; 16];
    let mut i = 0;
    while i < bytes.len() {
        out[i] = bytes[i];
        i += 1;
    }
    out
}

/// Why a medium is not a verified release.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unverified {
    /// The medium has no `/install/manifest` module.
    NoManifest,
    /// The medium's files could not be listed against the bundle's table.
    Medium(logic::ListError),
    /// This kernel's own anchor does not verify.
    Anchor(Error),
    /// The manifest is not admitted as a fresh install under the anchor.
    Manifest(NotAdmitted),
    /// What would be installed is not exactly what the manifest names.
    Inventory(InventoryError),
    /// The caller's process was torn down while it waited for the stack or
    /// during a check. A statement about the caller, not the medium.
    Cancelled,
}

/// A verified release, in the few facts the installer reports.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Verified {
    pub sequence: u64,
    pub artifacts: usize,
}

/// The whole check, on explicit inputs: `anchor`, the manifest object, and
/// everything that would be installed.
#[cfg(not(feature = "neo-test-signed-install-control"))]
pub fn check(anchor: &[u8], manifest: &[u8], items: &[Item<'_>]) -> Result<Verified, Unverified> {
    let stack = StackBounds::from_lowest_address(inference_stack::lowest_usable());
    check_under(anchor, manifest, items, stack)
}

/// [`check`], with the stack bound the verifier is told (the scenario also
/// passes one that leaves too little).
#[cfg(not(feature = "neo-test-signed-install-control"))]
pub(crate) fn check_under(
    anchor: &[u8],
    manifest: &[u8],
    items: &[Item<'_>],
    stack: StackBounds,
) -> Result<Verified, Unverified> {
    #[cfg(feature = "neo-test-signed-install")]
    witness::entered();
    let root = inference_stack::try_run(|| {
        #[cfg(feature = "neo-test-signed-install")]
        witness::inside_check();
        TrustedRoot::anchor(anchor, stack)
    });
    #[cfg(feature = "neo-test-signed-install")]
    witness::after_check();
    let root = root
        .ok_or(Unverified::Cancelled)?
        .map_err(Unverified::Anchor)?;
    // A holder finishes its check; teardown is looked at again before the
    // next one (relay 984).
    if inference_stack::cancel_requested() {
        return Err(Unverified::Cancelled);
    }
    let fresh = Fresh {
        anchor,
        manifest,
        product: &PRODUCT,
        platform: &PLATFORM,
        now: None,
    };
    let admitted = inference_stack::try_run(|| {
        #[cfg(feature = "neo-test-signed-install")]
        witness::inside_check();
        admit_fresh_under(&root, &fresh, stack)
    });
    #[cfg(feature = "neo-test-signed-install")]
    witness::after_check();
    let admitted = admitted
        .ok_or(Unverified::Cancelled)?
        .map_err(Unverified::Manifest)?;
    if inference_stack::cancel_requested() {
        return Err(Unverified::Cancelled);
    }
    hashing_window(|| {
        #[cfg(feature = "neo-test-signed-install")]
        {
            witness::inside_hashing();
            witness::measure_caller_stack(|| check_inventory(&admitted.release, items))
        }
        #[cfg(not(feature = "neo-test-signed-install"))]
        check_inventory(&admitted.release, items)
    })
    .map_err(Unverified::Inventory)?;
    let manifest = admitted.release.manifest();
    Ok(Verified {
        sequence: manifest.sequence,
        artifacts: manifest.artifacts.len(),
    })
}

/// The inventory's hashing, with interrupts on (see the module docs).
#[cfg(not(feature = "neo-test-signed-install-window-control"))]
fn hashing_window<R>(f: impl FnOnce() -> R) -> R {
    crate::arch::x86_64::with_interrupts_enabled(f)
}

/// The control: the window removed. Through `SYS_INSTALL_LIST` the hashing
/// then runs with interrupts off, and the scenario must fail.
#[cfg(feature = "neo-test-signed-install-window-control")]
fn hashing_window<R>(f: impl FnOnce() -> R) -> R {
    f()
}

/// What the scenarios read back: the interrupt state inside each signature
/// check, at its call site once it has returned, and inside the hashing;
/// and whether the calling thread carried the lifecycle marker.
#[cfg(feature = "neo-test-signed-install")]
pub mod witness {
    use core::sync::atomic::{AtomicU64, Ordering};

    /// Counts, each split by the state seen.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
    pub struct Seen {
        pub entered_marked: u64,
        pub entered_unmarked: u64,
        pub check_on: u64,
        pub check_off: u64,
        pub after_on: u64,
        pub after_off: u64,
        pub hashing_on: u64,
        pub hashing_off: u64,
    }

    static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

    fn count(on: bool, at: usize) {
        COUNTS[at + usize::from(!on)].fetch_add(1, Ordering::AcqRel);
    }

    pub(super) fn entered() {
        count(
            crate::sched::scheduler::current_kill_protection_for_test().inference_lifecycle,
            0,
        );
    }

    pub(super) fn inside_check() {
        count(crate::arch::x86_64::interrupts_enabled(), 2);
    }

    pub(super) fn after_check() {
        count(crate::arch::x86_64::interrupts_enabled(), 4);
    }

    pub(super) fn inside_hashing() {
        count(crate::arch::x86_64::interrupts_enabled(), 6);
    }

    /// The deepest the calling thread's own stack went across a hashing,
    /// in bytes from its top (the syscall's whole chain, and whatever
    /// interrupts arrived on it).
    static HASHING_DEPTH: AtomicU64 = AtomicU64::new(0);

    pub fn hashing_depth() -> u64 {
        HASHING_DEPTH.load(Ordering::Acquire)
    }

    /// Run `f` (the hashing) and record how deep the caller's stack went:
    /// the unused part below this frame is filled with a pattern first and
    /// scanned afterwards. A fill scan shows bytes written, not bytes
    /// reserved; the static bound is the other half.
    pub(super) fn measure_caller_stack<R>(f: impl FnOnce() -> R) -> R {
        const FILL: u8 = 0xA5;
        let Some((base, top)) = crate::sched::scheduler::current_stack_range_for_test() else {
            return f();
        };
        // The stack's lowest bytes are its canary (`sched::stack_canary`),
        // which the timer and every switch read: the fill starts above it.
        #[cfg(not(feature = "kthread-stack-unchecked"))]
        let base = base + crate::sched::stack_canary_logic::BYTES as u64;
        let rsp: u64;
        // SAFETY: reads the stack pointer.
        unsafe { core::arch::asm!("mov {}, rsp", out(reg) rsp, options(nomem, nostack)) };
        if rsp <= base + 4096 || rsp >= top {
            return f();
        }
        // Well below this frame and anything it has already pushed.
        let fill_end = rsp - 1024;
        // SAFETY: `[base, fill_end)` is this thread's own stack below every
        // live frame and above its canary; nothing reads it before writing it.
        unsafe { core::ptr::write_bytes(base as *mut u8, FILL, (fill_end - base) as usize) };
        let result = f();
        let mut lowest = base;
        // SAFETY: the same range, read back.
        while lowest < fill_end && unsafe { core::ptr::read_volatile(lowest as *const u8) } == FILL
        {
            lowest += 1;
        }
        HASHING_DEPTH.fetch_max(top - lowest, Ordering::AcqRel);
        result
    }

    pub fn seen() -> Seen {
        let at = |i: usize| COUNTS[i].load(Ordering::Acquire);
        Seen {
            entered_marked: at(0),
            entered_unmarked: at(1),
            check_on: at(2),
            check_off: at(3),
            after_on: at(4),
            after_off: at(5),
            hashing_on: at(6),
            hashing_off: at(7),
        }
    }

    pub fn reset() {
        for c in &COUNTS {
            c.store(0, Ordering::Release);
        }
    }
}

/// The scenario makes the next list or run check the medium again.
#[cfg(feature = "neo-test-signed-install")]
pub fn test_forget_verdict() {
    *VERDICT.lock() = None;
}

/// The scenario's control: no check at all. Every refusal the scenario
/// expects must then be missing, and it must fail.
#[cfg(feature = "neo-test-signed-install-control")]
pub fn check(_anchor: &[u8], _manifest: &[u8], items: &[Item<'_>]) -> Result<Verified, Unverified> {
    Ok(Verified {
        sequence: 0,
        artifacts: items.len(),
    })
}

/// The last verdict for the booted medium, and what it was a verdict on.
/// The medium's modules are immutable for the boot, so the same slices are
/// the same bytes: the installer lists every disk through the same
/// preflight, and the check (two signature checks and a SHA-512 of every
/// file, the model included) runs once.
static VERDICT: SwitchMutex<Option<Cached>> = SwitchMutex::new(None);

/// What a verdict was given on (`identity`), and the verdict.
type Cached = ([u8; 32], Result<Verified, Unverified>);

/// Which slices a verdict was given on: every item's kind, name, address
/// and length, and the manifest's.
fn identity(manifest: &[u8], items: &[Item<'_>]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    let mut slice = |bytes: &[u8]| {
        h.update(&(bytes.as_ptr() as u64).to_le_bytes());
        h.update(&(bytes.len() as u64).to_le_bytes());
    };
    slice(manifest);
    for item in items {
        slice(item.bytes);
    }
    for item in items {
        h.update(&[item.kind as u8, item.name.len() as u8]);
        h.update(item.name);
    }
    *h.finalize().as_bytes()
}

/// The check for the booted medium: its manifest module against `items`.
/// Process context, interrupts on.
pub fn check_medium(items: &[Item<'_>]) -> Result<Verified, Unverified> {
    let manifest = crate::boot_modules::find(logic::MANIFEST_MODULE);
    let Some(manifest) = manifest else {
        serial_println!("[ kernel ] install: manifest verdict=refused why=NoManifest");
        return Err(Unverified::NoManifest);
    };
    let key = identity(manifest, items);
    if let Some((cached, verdict)) = *VERDICT.lock()
        && cached == key
    {
        return verdict;
    }
    let verdict = check(ANCHOR, manifest, items);
    match &verdict {
        Ok(v) => {
            serial_println!(
                "[ kernel ] install: manifest verdict=verified bytes={} sequence={} artifacts={} items={}",
                manifest.len(),
                v.sequence,
                v.artifacts,
                items.len()
            );
        }
        Err(why) => {
            serial_println!(
                "[ kernel ] install: manifest verdict=refused bytes={} why={:?}",
                manifest.len(),
                why
            );
        }
    }
    // A cancellation says nothing about the medium: it is not remembered.
    if verdict != Err(Unverified::Cancelled) {
        *VERDICT.lock() = Some((key, verdict));
    }
    verdict
}

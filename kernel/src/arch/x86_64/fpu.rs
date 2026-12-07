// SPDX-License-Identifier: MPL-2.0
//! x86_64 FPU/SIMD state save policy.
//!
//! The `xsave-fpu` feature upgrades the scheduler/syscall/timer boundaries
//! from the legacy 512-byte FXSAVE image to an XSAVE image covering x87, SSE,
//! and AVX. Runtime CPUID decides whether XSAVE is active; unsupported CPUs
//! keep using the legacy FXSAVE/FXRSTOR helpers.

use alloc::boxed::Box;
use alloc::vec;
use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

use super::context::FXSAVE_INIT_IMAGE;

const FXSAVE_SIZE: usize = 512;
const XSAVE_ALIGN: usize = 64;

const XSTATE_X87: u64 = 1 << 0;
const XSTATE_SSE: u64 = 1 << 1;
const XSTATE_AVX: u64 = 1 << 2;
const REQUIRED_XSTATE_MASK: u64 = XSTATE_X87 | XSTATE_SSE | XSTATE_AVX;

const CR4_OSXSAVE: u64 = 1 << 18;

const CPUID_1_ECX_XSAVE: u32 = 1 << 26;
const CPUID_1_ECX_AVX: u32 = 1 << 28;

#[unsafe(no_mangle)]
pub static FPU_XSAVE_ENABLED: AtomicU8 = AtomicU8::new(0);
#[unsafe(no_mangle)]
pub static FPU_SAVE_AREA_SIZE: AtomicU64 = AtomicU64::new(FXSAVE_SIZE as u64);
#[unsafe(no_mangle)]
pub static FPU_XSTATE_MASK_LO: AtomicU32 = AtomicU32::new((XSTATE_X87 | XSTATE_SSE) as u32);
#[unsafe(no_mangle)]
pub static FPU_XSTATE_MASK_HI: AtomicU32 = AtomicU32::new(0);

/// The x87 pointer scrub the restore shim runs before every restore
/// (`fpu_logic::scrub_code`): 0 none, 1 FNINIT, 2 FLDENV. The boot CPU
/// decides it once ([`decide_pointer_scrub`]), before any scheduler or thread
/// exists, and it is never republished.
#[cfg(feature = "fpu-pointer-scrub")]
#[unsafe(no_mangle)]
pub static FPU_PTR_SCRUB: AtomicU8 = AtomicU8::new(0);

/// The environment the FLDENV scrub loads: every pointer field 0
/// (`fpu_logic::SCRUB_ENV`). Nothing writes it, but it is a `static mut` so it
/// lives in writable `.data`: QEMU 10.2's FLDENV asks for write access to its
/// operand (`helper_fldenv`, `MMU_DATA_STORE`), and a read-only page faults
/// there. FLDENV only reads it on silicon.
#[cfg(feature = "fpu-pointer-scrub")]
#[unsafe(no_mangle)]
pub static mut FPU_SCRUB_ENV: [u8; super::fpu_logic::FNSTENV_LEN] = super::fpu_logic::SCRUB_ENV;

// On AMD parts without XSaveErPtr a restore leaves the live x87 FIP/FDP/FOP
// alone unless the image's ES bit is set, so the previous thread's pointers
// would show through (`fpu_logic`, "the x87 error-pointer leak"). Overwrite
// them first. FNCLEX first drops any exception the outgoing thread left
// pending, so nothing in the scrub or after it raises one. Neither scrub sets
// a pointer to a kernel address: FNINIT zeroes them and FLDENV loads them,
// both control instructions. Only the x87 state and RFLAGS change.
#[cfg(feature = "fpu-pointer-scrub")]
macro_rules! restore_pointer_scrub {
    () => {
        r#"
    cmp byte ptr [rip + FPU_PTR_SCRUB], 0
    je 6f
    fnclex
    cmp byte ptr [rip + FPU_PTR_SCRUB], 1
    jne 4f
    fninit
    jmp 6f
4:
    fldenv [rip + FPU_SCRUB_ENV]
6:
"#
    };
}

#[cfg(not(feature = "fpu-pointer-scrub"))]
macro_rules! restore_pointer_scrub {
    () => {
        ""
    };
}

global_asm!(
    r#"
.global fpu_save_area_asm
.type fpu_save_area_asm, @function
fpu_save_area_asm:
    cmp byte ptr [rip + FPU_XSAVE_ENABLED], 0
    jne 1f
    fxsave [rdi]
    ret
1:
    # XSAVE does not overwrite every reserved byte in the save header. Clear
    # the CPUID-sized buffer first so later XRSTOR never sees stale stack data
    # in reserved header fields.
    mov rsi, rdi
    mov rcx, qword ptr [rip + FPU_SAVE_AREA_SIZE]
    shr rcx, 3
    xor eax, eax
    cld
    rep stosq
    mov rdi, rsi
    mov eax, dword ptr [rip + FPU_XSTATE_MASK_LO]
    mov edx, dword ptr [rip + FPU_XSTATE_MASK_HI]
    xsave [rdi]
    ret
.size fpu_save_area_asm, . - fpu_save_area_asm

.global fpu_restore_area_asm
.type fpu_restore_area_asm, @function
fpu_restore_area_asm:
"#,
    restore_pointer_scrub!(),
    r#"
    cmp byte ptr [rip + FPU_XSAVE_ENABLED], 0
    jne 2f
    fxrstor [rdi]
    ret
2:
    mov eax, dword ptr [rip + FPU_XSTATE_MASK_LO]
    mov edx, dword ptr [rip + FPU_XSTATE_MASK_HI]
    xrstor [rdi]
    ret
.size fpu_restore_area_asm, . - fpu_restore_area_asm
"#
);

unsafe extern "C" {
    /// Save the current x87/SSE(/AVX) processor state into `area`.
    ///
    /// SAFETY: `area` must point at a writable buffer of at least
    /// `save_area_size()` bytes. When XSAVE is active it must be 64-byte
    /// aligned; when fallback FXSAVE is active 16-byte alignment is sufficient.
    #[allow(dead_code)] // invoked from global_asm! switch/syscall/timer shims.
    pub fn fpu_save_area_asm(area: *mut u8);

    /// Restore the current x87/SSE(/AVX) processor state from `area`.
    ///
    /// SAFETY: `area` must point at a previously saved image with the same
    /// runtime save policy and at least `save_area_size()` readable bytes.
    /// When XSAVE is active it must be 64-byte aligned; when fallback FXSAVE
    /// is active 16-byte alignment is sufficient.
    #[allow(dead_code)] // invoked from global_asm! switch/syscall/timer shims.
    pub fn fpu_restore_area_asm(area: *const u8);
}

#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct FpuBlock([u8; XSAVE_ALIGN]);

impl FpuBlock {
    const ZERO: Self = Self([0; XSAVE_ALIGN]);
}

pub struct FpuState {
    blocks: Box<[FpuBlock]>,
}

impl FpuState {
    /// The image a new thread starts from, built entirely from constants: no
    /// byte comes from the creating context's live registers, which hold
    /// whatever kernel code last computed (hash state, pointers) and would
    /// reach ring 3 on the thread's first switch-in (CP-45).
    ///
    /// The legacy region is [`FXSAVE_INIT_IMAGE`]: FCW = `KERNEL_X87_FCW`,
    /// MXCSR = `KERNEL_MXCSR`, and zero everywhere else (FSW, abridged FTW =
    /// every register empty, FOP/FIP/FDP, ST0-7, xmm0-15). The XSAVE header is
    /// all zero. With XSAVE active, XSTATE_BV=0 makes XRSTOR put every enabled
    /// component in its init state (x87 FNINIT state, xmm and the YMM upper
    /// halves zero); XCOMP_BV=0 selects the standard form, and the header's
    /// reserved bytes must stay zero or XRSTOR faults. MXCSR is the exception:
    /// standard-form XRSTOR loads it from the legacy region whenever SSE or AVX
    /// is requested, whatever XSTATE_BV says, so it must be `KERNEL_MXCSR` there
    /// (zero would unmask every SIMD exception). With the FXRSTOR fallback the
    /// legacy region is the whole image. Either way a new thread never inherits
    /// a ring-3 MXCSR or x87 control word (CP-41).
    pub fn new_initial() -> Self {
        let mut blocks = vec![FpuBlock::ZERO; save_area_blocks()].into_boxed_slice();
        for (block, chunk) in blocks
            .iter_mut()
            .zip(FXSAVE_INIT_IMAGE.chunks_exact(XSAVE_ALIGN))
        {
            block.0.copy_from_slice(chunk);
        }
        Self { blocks }
    }

    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.blocks.as_mut_ptr().cast::<u8>()
    }
}

pub fn save_area_size() -> usize {
    FPU_SAVE_AREA_SIZE.load(Ordering::Relaxed) as usize
}

pub fn xsave_active() -> bool {
    FPU_XSAVE_ENABLED.load(Ordering::Relaxed) != 0
}

pub fn xstate_mask() -> u64 {
    u64::from(FPU_XSTATE_MASK_LO.load(Ordering::Relaxed))
        | (u64::from(FPU_XSTATE_MASK_HI.load(Ordering::Relaxed)) << 32)
}

#[cfg(any(
    feature = "neo-test-xsave-ymm-context-switch",
    feature = "neo-test-inference-preemptible-liveness"
))]
pub fn required_xstate_mask() -> u64 {
    REQUIRED_XSTATE_MASK
}

/// Set once the boot CPU has published the save policy (#52 review, item 1).
/// From then on the policy is immutable: an AP checks it (`check_ap`) and
/// never stores it, and one that cannot run under it stays offline.
static POLICY_PUBLISHED: AtomicU8 = AtomicU8::new(0);

fn policy_published() -> bool {
    POLICY_PUBLISHED.load(Ordering::Acquire) != 0
}

pub fn prepare_cr4_for_xsave(cr4: &mut u64) -> bool {
    if policy_published() {
        // An AP: CR4.OSXSAVE only when the policy saves with XSAVE (so ring 3
        // on this CPU sees AVX only when it is saved) and this CPU can.
        if xsave_active() && xsave_plan_supported() {
            *cr4 |= CR4_OSXSAVE;
            return true;
        }
        return false;
    }
    if xsave_plan_supported() {
        *cr4 |= CR4_OSXSAVE;
        true
    } else {
        publish_fxsave_fallback();
        false
    }
}

/// Finish this CPU's FPU save setup. The boot CPU publishes the policy; an
/// AP checks that it can run under it, and the verdict says whether it may
/// come online.
pub fn finish_xsave_init(requested: bool) -> super::fpu_logic::ApVerdict {
    if policy_published() {
        return check_ap(requested);
    }
    publish_policy(requested);
    #[cfg(feature = "neo-test-xsave-ap-policy")]
    POLICY_AREA_AT_PUBLISH.store(save_area_size() as u64, Ordering::Relaxed);
    POLICY_PUBLISHED.store(1, Ordering::Release);
    super::fpu_logic::ApVerdict::Admit
}

/// An AP against the published policy. Writes only this CPU's XCR0.
fn check_ap(requested: bool) -> super::fpu_logic::ApVerdict {
    use super::fpu_logic::{ApXsave, Policy, ap_verdict};

    let policy = Policy {
        xsave: xsave_active(),
        mask: xstate_mask(),
        area: save_area_size(),
    };
    if !policy.xsave {
        return ap_verdict(policy, no_xsave_ap());
    }
    let xcr0 = if requested {
        // SAFETY: `prepare_cr4_for_xsave` set CR4.OSXSAVE only after CPUID
        // reported XSAVE, AVX, leaf 0xD and x87|SSE|AVX, the policy's mask.
        unsafe { write_xcr0(policy.mask) };
        // SAFETY: CR4.OSXSAVE is set, so XGETBV(0) is legal.
        Some(unsafe { read_xcr0() })
    } else {
        None
    };
    let need = if requested {
        ap_test_need(xsave_area_size_quiet(policy.mask).0)
    } else {
        0
    };
    let ap = ApXsave {
        plan_supported: requested,
        xcr0,
        need,
    };
    // The revert-check: an AP republishes its own policy, as before.
    #[cfg(feature = "neo-test-xsave-ap-policy-control")]
    if requested {
        FPU_SAVE_AREA_SIZE.store(need as u64, Ordering::Relaxed);
        return super::fpu_logic::ApVerdict::Admit;
    }
    ap_verdict(policy, ap)
}

fn no_xsave_ap() -> super::fpu_logic::ApXsave {
    super::fpu_logic::ApXsave {
        plan_supported: false,
        xcr0: None,
        need: 0,
    }
}

/// `xsave_ap_policy`: the first AP checked needs 64 bytes more than the
/// policy holds (it must stay offline), the second 64 bytes less (it comes
/// online, and the policy must not shrink to it).
#[cfg(feature = "neo-test-xsave-ap-policy")]
fn ap_test_need(need: usize) -> usize {
    match AP_CHECKS.fetch_add(1, Ordering::AcqRel) {
        0 => need + XSAVE_ALIGN,
        1 => need - XSAVE_ALIGN,
        _ => need,
    }
}

#[cfg(not(feature = "neo-test-xsave-ap-policy"))]
fn ap_test_need(need: usize) -> usize {
    need
}

#[cfg(feature = "neo-test-xsave-ap-policy")]
static AP_CHECKS: AtomicU32 = AtomicU32::new(0);

/// `xsave_ap_policy`: the area the boot CPU published.
#[cfg(feature = "neo-test-xsave-ap-policy")]
static POLICY_AREA_AT_PUBLISH: AtomicU64 = AtomicU64::new(0);

/// `xsave_ap_policy`: (area published by the boot CPU, APs checked).
#[cfg(feature = "neo-test-xsave-ap-policy")]
pub fn ap_policy_for_test() -> (usize, u32) {
    (
        POLICY_AREA_AT_PUBLISH.load(Ordering::Relaxed) as usize,
        AP_CHECKS.load(Ordering::Acquire),
    )
}

/// The boot CPU's half: decide and publish the policy.
fn publish_policy(requested: bool) {
    if !requested {
        publish_fxsave_fallback();
        return;
    }

    // SAFETY: `prepare_cr4_for_xsave` only returns true when CPUID reports
    // XSAVE, AVX, leaf 0xD, and x87|SSE|AVX support. The caller has already
    // written CR4.OSXSAVE before reaching this point.
    unsafe { write_xcr0(REQUIRED_XSTATE_MASK) };

    // SAFETY: CR4.OSXSAVE was set above, so XGETBV(0) is legal.
    let xcr0 = unsafe { read_xcr0() };
    if xcr0 & REQUIRED_XSTATE_MASK != REQUIRED_XSTATE_MASK {
        publish_fxsave_fallback();
        return;
    }

    let size = xsave_area_size_for(REQUIRED_XSTATE_MASK);
    FPU_SAVE_AREA_SIZE.store(size as u64, Ordering::Relaxed);
    FPU_XSTATE_MASK_LO.store(REQUIRED_XSTATE_MASK as u32, Ordering::Relaxed);
    FPU_XSTATE_MASK_HI.store((REQUIRED_XSTATE_MASK >> 32) as u32, Ordering::Relaxed);
    FPU_XSAVE_ENABLED.store(1, Ordering::Release);
}

/// Whether CPUID.(0DH,0):EBX understated the XSAVE area (seen at init).
static EBX_UNDERSTATED: AtomicU8 = AtomicU8::new(0);

/// CPUID.(0DH,0):EBX as this boot read it, for the boot log.
static EBX_SEEN: AtomicU32 = AtomicU32::new(0);

/// The XSAVE area size for `mask` (already in XCR0): see `fpu_logic`. Not
/// CPUID.(0DH,0):EBX alone, which a hypervisor can get wrong (WHPX reported
/// x87|SSE's 576 with AVX enabled); every enabled component's offset plus
/// size bounds it from below.
fn xsave_area_size_for(mask: u64) -> usize {
    let (size, ebx) = xsave_area_size_quiet(mask);
    EBX_SEEN.store(ebx, Ordering::Relaxed);
    if super::fpu_logic::ebx_understated(ebx, size) {
        EBX_UNDERSTATED.store(1, Ordering::Relaxed);
    }
    size
}

/// `xsave_area_size_for` without recording anything: `(size, CPUID EBX)`.
fn xsave_area_size_quiet(mask: u64) -> (usize, u32) {
    use super::fpu_logic::Component;

    // `xsave_ebx_understated` test: answer EBX the way WHPX did, x87|SSE's
    // size, whatever XCR0 holds.
    #[cfg(not(feature = "test-xsave-ebx-576"))]
    let ebx = cpuid_count(0xD, 0).ebx;
    #[cfg(feature = "test-xsave-ebx-576")]
    let ebx = super::fpu_logic::XSAVE_LEGACY_AND_HEADER as u32;
    let components = (2..63u32).filter(|&i| mask & (1u64 << i) != 0).map(|i| {
        let leaf = cpuid_count(0xD, i);
        Component {
            size: leaf.eax,
            offset: leaf.ebx,
        }
    });
    #[cfg(not(feature = "test-xsave-ebx-trusted"))]
    let size = super::fpu_logic::xsave_area_size(ebx, components);
    // The revert-check: size the area from EBX alone, as before.
    #[cfg(feature = "test-xsave-ebx-trusted")]
    let size = {
        drop(components);
        align_up((ebx as usize).max(FXSAVE_SIZE), XSAVE_ALIGN)
    };
    (size, ebx)
}

/// CPUID.(0DH,0):EBX as read at init, and whether it understated the area
/// the enabled components need (the size used is then larger than EBX).
pub fn ebx_report() -> (u32, bool) {
    (
        EBX_SEEN.load(Ordering::Relaxed),
        EBX_UNDERSTATED.load(Ordering::Relaxed) != 0,
    )
}

fn xsave_plan_supported() -> bool {
    if cpuid_max_basic_leaf() < 0xD {
        return false;
    }

    let leaf1 = cpuid_count(1, 0);
    if leaf1.ecx & (CPUID_1_ECX_XSAVE | CPUID_1_ECX_AVX) != (CPUID_1_ECX_XSAVE | CPUID_1_ECX_AVX) {
        return false;
    }

    let leaf_d0 = cpuid_count(0xD, 0);
    let supported_mask = u64::from(leaf_d0.eax) | (u64::from(leaf_d0.edx) << 32);
    supported_mask & REQUIRED_XSTATE_MASK == REQUIRED_XSTATE_MASK
}

fn publish_fxsave_fallback() {
    FPU_XSAVE_ENABLED.store(0, Ordering::Release);
    FPU_SAVE_AREA_SIZE.store(FXSAVE_SIZE as u64, Ordering::Relaxed);
    FPU_XSTATE_MASK_LO.store((XSTATE_X87 | XSTATE_SSE) as u32, Ordering::Relaxed);
    FPU_XSTATE_MASK_HI.store(0, Ordering::Relaxed);
}

fn save_area_blocks() -> usize {
    align_up(save_area_size(), XSAVE_ALIGN) / XSAVE_ALIGN
}

fn align_up(value: usize, align: usize) -> usize {
    debug_assert!(align.is_power_of_two());
    (value + align - 1) & !(align - 1)
}

struct CpuidResult {
    eax: u32,
    ebx: u32,
    ecx: u32,
    edx: u32,
}

fn cpuid_max_basic_leaf() -> u32 {
    cpuid_count(0, 0).eax
}

fn cpuid_count(leaf: u32, subleaf: u32) -> CpuidResult {
    // `__cpuid_count`, not hand-written `push rbx; cpuid; mov {out:e}, ebx;
    // pop rbx`: with a `reg` output the allocator may pick rbx itself, and the
    // `pop` then discards CPUID's EBX (seen in the opt-level-3 product kernel,
    // #52 follow-up: an AP read CPUID.(0DH,2):EBX as a stack address).
    let r = core::arch::x86_64::__cpuid_count(leaf, subleaf);
    CpuidResult {
        eax: r.eax,
        ebx: r.ebx,
        ecx: r.ecx,
        edx: r.edx,
    }
}

/// Read XCR0.
///
/// SAFETY: the caller must ensure CR4.OSXSAVE is set before executing XGETBV,
/// otherwise the CPU raises #UD/#GP depending on platform state.
unsafe fn read_xcr0() -> u64 {
    let eax: u32;
    let edx: u32;
    // SAFETY: upheld by the function contract.
    unsafe {
        asm!(
            "xgetbv",
            in("ecx") 0_u32,
            lateout("eax") eax,
            lateout("edx") edx,
            options(nomem, nostack, preserves_flags)
        );
    }
    u64::from(eax) | (u64::from(edx) << 32)
}

/// Write XCR0.
///
/// SAFETY: the caller must ensure CR4.OSXSAVE is set and `value` contains only
/// CPUID.0xD-supported xstate bits with x87 enabled when any dependent state
/// is enabled. Invalid masks raise #GP.
unsafe fn write_xcr0(value: u64) {
    // SAFETY: upheld by the function contract.
    unsafe {
        asm!(
            "xsetbv",
            in("ecx") 0_u32,
            in("eax") value as u32,
            in("edx") (value >> 32) as u32,
            options(nomem, nostack, preserves_flags)
        );
    }
}

// ── The x87 pointer scrub: the boot CPU's self-test and decision ────────────

/// Set by the first caller of [`decide_pointer_scrub`], so the test runs once.
#[cfg(feature = "fpu-pointer-scrub")]
static SCRUB_CLAIMED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Set once the scrub is published.
#[cfg(feature = "fpu-pointer-scrub")]
static SCRUB_DECIDED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Whether the boot self-test saw the published scrub clear the pointers
/// (`fpu_logic::Decision::verified`), for the scenarios.
#[cfg(feature = "fpu-pointer-scrub")]
static SCRUB_VERIFIED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// [`SCRUB_VERIFIED`], once [`pointer_scrub_decided`].
#[cfg(feature = "neo-test-fpu-pointer-scrub")]
pub fn pointer_scrub_verified() -> bool {
    SCRUB_VERIFIED.load(Ordering::Acquire)
}

/// Whether the boot CPU has decided the scrub. Every per-CPU scheduler
/// asserts it before it exists (`sched::init_cpu_scheduler`), because the
/// self-test resets the x87 unit and borrows [`FPU_PTR_SCRUB`].
#[cfg(feature = "fpu-pointer-scrub")]
pub fn pointer_scrub_decided() -> bool {
    SCRUB_DECIDED.load(Ordering::Acquire)
}

/// The words the self-test loads: A and B (1.0 and 2.0), and THREE (3.0),
/// which A is divided by so the result is inexact.
#[cfg(feature = "fpu-pointer-scrub")]
static SELFTEST_MARK_A: u32 = 0x3f80_0000;
#[cfg(feature = "fpu-pointer-scrub")]
static SELFTEST_MARK_B: u32 = 0x4000_0000;
#[cfg(feature = "fpu-pointer-scrub")]
static SELFTEST_THREE: u32 = 0x4040_0000;

/// The self-test's save area: 64-byte aligned for XSAVE, and large enough for
/// any area this kernel enables (the restore half of the test is skipped if it
/// isn't). Static because the heap may not be up yet.
#[cfg(feature = "fpu-pointer-scrub")]
#[repr(C, align(64))]
struct SelftestArea([u8; 4096]);

#[cfg(feature = "fpu-pointer-scrub")]
static mut SELFTEST_AREA: SelftestArea = SelftestArea([0; 4096]);

/// The low 32 bits of FIP, then FOP, then the low 32 bits of FDP, through
/// FNSTENV (which stores them whatever ES says); then the control word
/// FNSTENV masked is put back. FNSTENV and FLDCW are control instructions, so
/// reading changes no pointer.
#[cfg(feature = "fpu-pointer-scrub")]
fn live_pointers() -> (u32, u16, u32) {
    let mut env = [0u8; super::fpu_logic::FNSTENV_LEN];
    // SAFETY: `env` is 28 writable bytes, the 32-bit FNSTENV image; FLDCW
    // reads its first word back. Neither touches anything else.
    unsafe {
        asm!(
            "fnstenv [{e}]",
            "fldcw word ptr [{e}]",
            e = in(reg) env.as_mut_ptr(),
            options(nostack),
        );
    }
    super::fpu_logic::env_pointers(&env)
}

/// FXSAVE64's 512-byte area, 16-byte aligned.
#[cfg(feature = "fpu-pointer-scrub")]
#[repr(C, align(16))]
struct Fxsave64Area([u8; 512]);

/// The full 64-bit FIP, FOP and FDP as ring 3 can read them: unmask every
/// exception, so a flag already set in FSW makes ES=1 (FLDCW, a control
/// instruction), and FXSAVE64 then stores the pointers even on an AMD part
/// without XSaveErPtr; then FNCLEX and the old control word back. It leaves
/// FSW's flags cleared. Only meaningful when a flag is set (the seed and the
/// clean image both set PE), and only trusted once validated against the
/// seed (`wide` in the report).
#[cfg(feature = "fpu-pointer-scrub")]
fn wide_pointers() -> (u64, u16, u64) {
    let mut area = Fxsave64Area([0; 512]);
    let mut cw = [0u16; 2];
    // SAFETY: `cw` is two writable words and `area` 512 writable bytes,
    // 16-byte aligned, as FXSAVE64 requires. FNSTCW/FLDCW/FNCLEX are control
    // instructions and FXSAVE64 raises no x87 exception, so the unmasked
    // pending exception is cleared (FNCLEX) before any waiting instruction.
    unsafe {
        asm!(
            "fnstcw word ptr [{cw}]",
            "mov {t:x}, word ptr [{cw}]",
            "and {t:x}, 0xffc0",
            "mov word ptr [{cw} + 2], {t:x}",
            "fldcw word ptr [{cw} + 2]",
            "fxsave64 [{a}]",
            "fnclex",
            "fldcw word ptr [{cw}]",
            cw = in(reg) cw.as_mut_ptr(),
            a = in(reg) area.0.as_mut_ptr(),
            t = out(reg) _,
            options(nostack),
        );
    }
    super::fpu_logic::fxsave64_pointers(&area.0)
}

/// Seed A: FNINIT; FLD [A]; FDIV [THREE]. FIP names the FDIV, FDP names
/// THREE, FOP is the FDIV's opcode where the part records it, and the
/// inexact quotient sets PE (masked, so ES stays 0).
#[cfg(feature = "fpu-pointer-scrub")]
fn seed_a() {
    // SAFETY: FNINIT resets the x87 unit, which kernel code never uses; the
    // loads read four bytes of two statics.
    unsafe {
        asm!(
            "fninit",
            "fld dword ptr [rip + {a}]",
            "fdiv dword ptr [rip + {t}]",
            a = sym SELFTEST_MARK_A,
            t = sym SELFTEST_THREE,
            options(nostack, readonly),
        );
    }
}

/// Seed B: FNINIT; FLD [B]. A different instruction and operand from seed A,
/// so every pointer differs.
#[cfg(feature = "fpu-pointer-scrub")]
fn seed_b() {
    // SAFETY: as `seed_a`.
    unsafe {
        asm!(
            "fninit",
            "fld dword ptr [rip + {b}]",
            b = sym SELFTEST_MARK_B,
            options(nostack, readonly),
        );
    }
}

#[cfg(feature = "fpu-pointer-scrub")]
fn addr(word: &u32) -> u64 {
    word as *const u32 as u64
}

/// Seed A, then run the real restore shim with scrub `code` on `area`, and
/// report whether the pointers all read 0 afterwards: through FNSTENV, and,
/// when `wide`, the full 64 bits through FXSAVE64 too.
///
/// # Safety
/// The boot CPU only, before any thread exists: it publishes `code` into
/// [`FPU_PTR_SCRUB`] for the call. `area` is a valid save image for the
/// current policy, with its pointer fields zeroed and PE set in its FSW.
#[cfg(feature = "fpu-pointer-scrub")]
unsafe fn scrub_clears(area: *mut u8, code: u8, wide: bool) -> bool {
    seed_a();
    FPU_PTR_SCRUB.store(code, Ordering::Release);
    // SAFETY: per this function's contract.
    unsafe { fpu_restore_area_asm(area) };
    FPU_PTR_SCRUB.store(0, Ordering::Release);
    let low_clear = live_pointers() == (0, 0, 0);
    low_clear && (!wide || wide_pointers() == (0, 0, 0))
}

/// The boot report, kept for the progress console, which starts after this
/// (`replay_scrub_report`).
#[cfg(feature = "fpu-pointer-scrub")]
static SCRUB_REPORT: spin::Mutex<Option<super::fpu_logic::ScrubReport>> = spin::Mutex::new(None);

/// The boot CPU's half of the pointer scrub, once, after the FPU save policy
/// is published and before any thread is switched: measure, decide, publish,
/// and print the report to the serial port and the log sink (the progress
/// console isn't up yet; `replay_scrub_report` draws it there). Later CPUs
/// do nothing (the same part; the published scrub applies, and is never
/// republished: CP-108).
///
/// **Contract (F3 of relay 689):** it runs on the boot CPU, from
/// `enable_sse`, before any scheduler or thread exists (every scheduler
/// asserts [`pointer_scrub_decided`]) and right before
/// `load_kernel_fp_control`. It does not preserve the x87 state it finds: it
/// leaves the unit reset, and the caller loads the kernel's control words
/// next.
///
/// The measurements, all through the restore shim a context switch uses
/// (under QEMU they describe QEMU, not the silicon):
/// - The seed (FLD; FDIV) sets FIP, FDP and, where the part records it, FOP.
///   FNSTENV works when FIP is non-zero and FDP names the FDIV's operand.
/// - The full-width observer works when, right after the seed, it reads the
///   operand's whole 64-bit address as FDP.
/// - The leak: save an image after a different seed, seed A, restore it with
///   no scrub, and any of A's FIP, FOP or FDP is still there.
/// - Each scrub clears: zero the image's pointer fields (and set PE in it, for
///   the observer), seed A, restore with that scrub, and FIP, FOP and FDP
///   read 0, in all 64 bits when the observer works. FLDENV is measured only
///   when FNINIT didn't verify on a part that needs a scrub.
///
/// It publishes a scrub when CPUID expects the leak or the test saw it, and
/// none otherwise ([`super::fpu_logic::choose_scrub`]).
#[cfg(feature = "fpu-pointer-scrub")]
pub fn decide_pointer_scrub() {
    use super::fpu_logic::{
        FSW_PE, FXSAVE_POINTERS, Scrub, ScrubReport, choose_scrub, pointer_leak_expected,
        scrub_code,
    };

    if SCRUB_CLAIMED.swap(true, Ordering::AcqRel) {
        return;
    }

    let leaf0 = cpuid_count(0, 0);
    let max_ext = cpuid_count(0x8000_0000, 0).eax;
    let ext8 = if max_ext >= 0x8000_0008 {
        cpuid_count(0x8000_0008, 0).ebx
    } else {
        0
    };
    let expected = pointer_leak_expected((leaf0.ebx, leaf0.edx, leaf0.ecx), max_ext, ext8);

    seed_a();
    let seeded = live_pointers();
    let wide_seed = wide_pointers();
    let fnstenv_ok = seeded.0 != 0 && seeded.2 == addr(&SELFTEST_THREE) as u32;
    let fop_seeded = fnstenv_ok && seeded.1 != 0;
    let wide = fnstenv_ok
        && wide_seed.2 == addr(&SELFTEST_THREE)
        && wide_seed.0 as u32 == seeded.0
        && wide_seed.0 >> 32 != 0;

    let area = core::ptr::addr_of_mut!(SELFTEST_AREA).cast::<u8>();
    let testable = fnstenv_ok && save_area_size() <= core::mem::size_of::<SelftestArea>();
    let (mut observed, mut fninit_clears) = (false, false);
    if testable {
        // SAFETY: only the boot CPU gets here, once (`SCRUB_CLAIMED`),
        // before any scheduler exists (every scheduler asserts
        // `SCRUB_DECIDED`, set below), so the static area and the borrowed
        // `FPU_PTR_SCRUB` are not shared; the area is 64-byte aligned and at
        // least `save_area_size()` bytes, as the shims require. A register
        // holds B when the image is saved, so its x87 component is not in
        // its init state and XRSTOR loads it rather than resetting it.
        unsafe {
            core::ptr::write_bytes(area, 0, core::mem::size_of::<SelftestArea>());
            seed_b();
            fpu_save_area_asm(area);
            seed_a();
            fpu_restore_area_asm(area);
            let after = live_pointers();
            observed =
                after.0 == seeded.0 || after.2 == seeded.2 || (fop_seeded && after.1 == seeded.1);

            core::ptr::write_bytes(area.add(FXSAVE_POINTERS.start), 0, FXSAVE_POINTERS.len());
            let fsw = u16::from_le_bytes([*area.add(2), *area.add(3)]) | FSW_PE;
            core::ptr::copy_nonoverlapping(fsw.to_le_bytes().as_ptr(), area.add(2), 2);
            fninit_clears = scrub_clears(area, scrub_code(Some(Scrub::Fninit)), wide);
        }
    }
    let needed = expected || observed;
    // FLDENV only when it would be chosen (or is forced for its scenario).
    let measure_fldenv =
        testable && (cfg!(feature = "test-fpu-scrub-fldenv") || (needed && !fninit_clears));
    // SAFETY: as above; the area still holds the clean image.
    let fldenv_clears = measure_fldenv
        .then(|| unsafe { scrub_clears(area, scrub_code(Some(Scrub::Fldenv)), wide) });

    // Leave the unit reset; the caller loads the kernel's control words next.
    // SAFETY: FNINIT only resets the x87 unit.
    unsafe { asm!("fninit", options(nomem, nostack)) };

    #[cfg(not(feature = "test-fpu-scrub-fldenv"))]
    let decision = choose_scrub(needed, fninit_clears, fldenv_clears.unwrap_or(false));
    // `fpu_pointer_scrub_fldenv`: QEMU verifies FNINIT, so force FLDENV to
    // run its path, verified only if the self-test saw it clear (QEMU v10.2's
    // FLDENV doesn't load the pointers, so there it is UNVERIFIED).
    #[cfg(feature = "test-fpu-scrub-fldenv")]
    let decision = {
        let _ = choose_scrub(needed, fninit_clears, fldenv_clears.unwrap_or(false));
        super::fpu_logic::Decision {
            scrub: Some(Scrub::Fldenv),
            verified: fldenv_clears.unwrap_or(false),
        }
    };
    FPU_PTR_SCRUB.store(scrub_code(decision.scrub), Ordering::Release);
    SCRUB_VERIFIED.store(decision.verified, Ordering::Release);
    SCRUB_DECIDED.store(true, Ordering::Release);

    let report = ScrubReport {
        expected,
        observed,
        fnstenv_ok,
        fop_seeded,
        wide,
        fninit_clears,
        fldenv_clears,
        decision,
    };
    crate::serial_println!("[ kernel ] {}", report);
    if let Some(w) = report.warning() {
        crate::serial_println!("[ kernel ] {}", w);
    }
    *SCRUB_REPORT.lock() = Some(report);
}

/// Whether the report reached the progress console, every glyph
/// ([`replay_scrub_report`]).
#[cfg(all(feature = "fpu-pointer-scrub", feature = "fb-progress-console"))]
static REPORT_ON_CONSOLE: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// Draw the boot report (and its warning line) on the progress console, which
/// starts after the decision: on a machine with no serial port (the 80E3) the
/// screen is the only place it shows. Called by `progress::start`, like the
/// `cpu:`/`fb:` identity lines. Records whether every glyph was drawn; a line
/// that wasn't says so on the serial port.
#[cfg(all(feature = "fpu-pointer-scrub", feature = "fb-progress-console"))]
pub fn replay_scrub_report() {
    use crate::drivers::fb::progress::write_fmt_drawn;
    const ATTEMPTS: u32 = 1_000_000;
    let Some(report) = *SCRUB_REPORT.lock() else {
        return;
    };
    let mut drawn = write_fmt_drawn(format_args!("[ kernel ] {}\n", report), ATTEMPTS);
    if let Some(w) = report.warning() {
        drawn &= write_fmt_drawn(format_args!("[ kernel ] {}\n", w), ATTEMPTS);
    }
    REPORT_ON_CONSOLE.store(drawn, Ordering::Release);
    if !drawn {
        crate::serial_println!(
            "[ kernel ] cpu: the x87 pointer report was not drawn on the progress console"
        );
    }
}

/// Whether [`replay_scrub_report`] drew every glyph of the report.
#[cfg(all(
    feature = "neo-test-fpu-pointer-scrub",
    feature = "fb-progress-console"
))]
pub fn scrub_report_on_console() -> bool {
    REPORT_ON_CONSOLE.load(Ordering::Acquire)
}

// SPDX-License-Identifier: MPL-2.0
//! OT-122 / OT-123: the seed policy and the jitter source's health tests.
//! Pure logic (no asm, no hardware); host-tested by `tools/rng-logic-tests`.
//!
//! Design: `docs/THINK-2026-12-04-lenovo-80e3-bringup.md` §4.1.
//!
//! - **Credit policy** ([`rdrand_credited`]) lives here and only here. RDRAND
//!   counts toward the seed on Intel and on AMD family 17h and later. On AMD
//!   families below 17h it is mixed in but not credited: Linux hides RDRAND on
//!   families 15h/16h (some firmware leaves it returning all-ones after a
//!   resume) and Rust's `getrandom` refuses it below 17h. J.c.'s answer on
//!   that question is a change to [`RDRAND_CREDIT_PRE_ZEN_AMD`] alone.
//! - **The jitter source** is our own port of the *design* of
//!   jitterentropy-library (smuellerDD, BSD-3-Clause side of its dual
//!   licence; commit `fbbe36ed`, 2026-11-22): CPU timing variation over a
//!   memory-access loop, a stuck test on the first three derivatives of the
//!   time delta, and the SP 800-90B section 4.4 repetition count test (RCT)
//!   and adaptive proportion test (APT). No code is copied; the constants
//!   below are restated from its raw `src/jitterentropy-health.c`,
//!   `src/jitterentropy-health.h`, `src/jitterentropy-internal.h` and
//!   `jitterentropy.h`.
//! - **Fail closed** ([`seed_decision`]): the DRBG is seeded only when at
//!   least one credited source delivered 256 bits. Otherwise the caller
//!   panics with [`FailClosed::reason`], which names the failed test.

/// J.c.'s open question (THINK §6). `false`: on AMD families below 17h RDRAND
/// is mixed into the seed but never credited. Flip to `true` to credit it.
pub const RDRAND_CREDIT_PRE_ZEN_AMD: bool = false;

/// The first AMD family whose RDRAND is credited by default (Zen, 17h).
pub const AMD_FIRST_TRUSTED_RDRAND_FAMILY: u32 = 0x17;

/// Oversampling rate: samples per credited bit. jitterentropy's minimum
/// (`JENT_MIN_OSR` = 3), i.e. an assumed entropy of 1/3 bit per sample.
pub const OSR: u32 = 3;

/// Good samples needed for one 256-bit seed:
/// `(DATA_SIZE_BITS + ENTROPY_SAFETY_FACTOR) * osr` = (256 + 65) × 3.
pub const SAMPLES_PER_SEED: u32 = (256 + 65) * OSR;

/// SP 800-90B section 4.4 start-up testing: samples run through the health
/// tests and then discarded before any output.
pub const STARTUP_SAMPLES: u32 = 1024;

/// RCT cutoffs, `C = ceil(-log2(alpha) / H)` with `H = 1/osr`:
/// intermittent at alpha = 2^-30 (`30 * osr`), permanent at 2^-60 (`60 * osr`).
pub const RCT_CUTOFF: u32 = 30 * OSR;
pub const RCT_CUTOFF_PERMANENT: u32 = 60 * OSR;

/// APT window (`JENT_APT_WINDOW_SIZE`).
pub const APT_WINDOW: u32 = 512;
/// APT cutoffs for osr = 3: `jent_apt_cutoff_lookup[2]` and
/// `jent_apt_cutoff_permanent_lookup[2]`
/// (`C = 2 + qbinom(1 - alpha, 511, 2^(-1/osr))`).
pub const APT_CUTOFF: u32 = 459;
pub const APT_CUTOFF_PERMANENT: u32 = 479;

/// A seed attempt that hits an intermittent failure is discarded and run
/// again, at most this many times in all. A permanent failure ends it at once.
pub const MAX_ATTEMPTS: u32 = 3;

/// One attempt may draw at most this many samples while collecting its
/// [`SAMPLES_PER_SEED`] good ones; past it the attempt is starved.
pub const SAMPLE_BUDGET: u32 = SAMPLES_PER_SEED * 8;

/// RDRAND self-test: this many draws, at least [`RDRAND_MIN_CHANGES`] of the
/// transitions between consecutive draws must change the value (after the
/// principle of Linux's `x86_init_rdrand`), and none may be all-ones.
pub const RDRAND_SELFTEST_DRAWS: usize = 8;
pub const RDRAND_MIN_CHANGES: usize = 5;

/// What the CPU reports, from CPUID leaves 0 and 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuInfo {
    pub vendor: Vendor,
    /// Display family (base + extended when base is 0xF).
    pub family: u32,
    /// CPUID.01H:ECX[30].
    pub rdrand: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Intel,
    Amd,
    Other,
}

impl Vendor {
    /// From CPUID.00H EBX, EDX, ECX (the 12-byte vendor string).
    pub fn from_cpuid0(ebx: u32, edx: u32, ecx: u32) -> Self {
        match (ebx, edx, ecx) {
            // "GenuineIntel"
            (0x756e_6547, 0x4965_6e69, 0x6c65_746e) => Vendor::Intel,
            // "AuthenticAMD"
            (0x6874_7541, 0x6974_6e65, 0x444d_4163) => Vendor::Amd,
            _ => Vendor::Other,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Vendor::Intel => "intel",
            Vendor::Amd => "amd",
            Vendor::Other => "other",
        }
    }
}

impl CpuInfo {
    /// From the raw CPUID words: leaf 0 (EAX = max leaf, EBX/EDX/ECX vendor)
    /// and, when the max leaf allows, leaf 1 EAX/ECX.
    pub fn from_cpuid(
        max_leaf: u32,
        ebx0: u32,
        edx0: u32,
        ecx0: u32,
        leaf1: Option<(u32, u32)>,
    ) -> Self {
        let vendor = Vendor::from_cpuid0(ebx0, edx0, ecx0);
        let (family, rdrand) = match leaf1 {
            Some((eax1, ecx1)) if max_leaf >= 1 => (display_family(eax1), ecx1 & (1 << 30) != 0),
            _ => (0, false),
        };
        CpuInfo {
            vendor,
            family,
            rdrand,
        }
    }
}

/// CPUID.01H:EAX display family: base family, plus extended family when the
/// base family is 0xF (Intel SDM and AMD APM agree on this).
pub fn display_family(eax1: u32) -> u32 {
    let base = (eax1 >> 8) & 0xf;
    if base == 0xf {
        base + ((eax1 >> 20) & 0xff)
    } else {
        base
    }
}

/// THE credit policy: does RDRAND (when present and self-tested) count toward
/// the 256 seed bits on this CPU?
pub fn rdrand_credited(cpu: &CpuInfo) -> bool {
    if !cpu.rdrand {
        return false;
    }
    match cpu.vendor {
        Vendor::Amd if cpu.family < AMD_FIRST_TRUSTED_RDRAND_FAMILY => RDRAND_CREDIT_PRE_ZEN_AMD,
        _ => true,
    }
}

/// Whether one RDRAND draw is usable: CF = 1 (a valid value; CF = 0 is an
/// underflow to retry) and not the all-ones value some AMD family 15h/16h
/// parts return with CF = 1 after a resume.
pub const fn rdrand_word_ok(cf: u8, value: u64) -> bool {
    cf == 1 && value != u64::MAX
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RdrandStatus {
    /// CPUID.01H:ECX[30] clear: never executed.
    Absent,
    /// A draw failed every retry, or returned all-ones.
    DrawFailed,
    /// The draws did not change often enough.
    Repeats { changes: usize },
    /// Present and self-tested.
    Ok,
}

impl RdrandStatus {
    pub fn name(self) -> &'static str {
        match self {
            RdrandStatus::Absent => "absent",
            RdrandStatus::DrawFailed => "draw-failed",
            RdrandStatus::Repeats { .. } => "repeats",
            RdrandStatus::Ok => "ok",
        }
    }
}

/// The RDRAND self-test over [`RDRAND_SELFTEST_DRAWS`] draws (each already
/// passed [`rdrand_word_ok`], or `None` if it didn't).
pub fn rdrand_selftest(draws: &[Option<u64>; RDRAND_SELFTEST_DRAWS]) -> RdrandStatus {
    let mut prev: Option<u64> = None;
    let mut changes = 0;
    for draw in draws {
        let Some(v) = *draw else {
            return RdrandStatus::DrawFailed;
        };
        if v == u64::MAX {
            return RdrandStatus::DrawFailed;
        }
        if prev.is_some_and(|p| p != v) {
            changes += 1;
        }
        prev = Some(v);
    }
    if changes < RDRAND_MIN_CHANGES {
        RdrandStatus::Repeats { changes }
    } else {
        RdrandStatus::Ok
    }
}

/// Greatest common divisor, for the timer's step size.
pub fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// A health-test failure. Intermittent ones restart the attempt; permanent
/// ones end the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthFailure {
    Rct { permanent: bool, count: u32 },
    Apt { permanent: bool, count: u32 },
}

impl HealthFailure {
    pub fn permanent(self) -> bool {
        match self {
            HealthFailure::Rct { permanent, .. } | HealthFailure::Apt { permanent, .. } => {
                permanent
            }
        }
    }

    pub fn test(self) -> &'static str {
        match self {
            HealthFailure::Rct {
                permanent: false, ..
            } => "rct",
            HealthFailure::Rct {
                permanent: true, ..
            } => "rct-permanent",
            HealthFailure::Apt {
                permanent: false, ..
            } => "apt",
            HealthFailure::Apt {
                permanent: true, ..
            } => "apt-permanent",
        }
    }

    pub fn count(self) -> u32 {
        match self {
            HealthFailure::Rct { count, .. } | HealthFailure::Apt { count, .. } => count,
        }
    }
}

/// What one time delta is worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sample {
    /// One of the first two deltas: only sets the derivative references.
    Prime,
    /// Delta, or its second or third derivative, is zero: not credited.
    Stuck,
    /// Credited toward the seed (it still goes into the hash either way).
    Good,
}

/// The stuck test, RCT and APT over a stream of (GCD-divided) time deltas.
#[derive(Clone, Debug)]
pub struct Health {
    prime: u32,
    last_delta: u64,
    last_delta2: u64,
    rct_count: u32,
    apt_base: Option<u64>,
    apt_count: u32,
    apt_observations: u32,
    /// Highest RCT run and APT count seen (for the boot log).
    pub rct_max: u32,
    pub apt_max: u32,
    pub stuck: u32,
}

impl Default for Health {
    fn default() -> Self {
        Self::new()
    }
}

impl Health {
    pub const fn new() -> Self {
        Health {
            prime: 2,
            last_delta: 0,
            last_delta2: 0,
            rct_count: 0,
            apt_base: None,
            apt_count: 0,
            apt_observations: 0,
            rct_max: 0,
            apt_max: 0,
            stuck: 0,
        }
    }

    /// Insert one delta. `Err` reports the first failure it caused.
    pub fn insert(&mut self, delta: u64) -> Result<Sample, HealthFailure> {
        // Stuck test: delta and its 2nd and 3rd derivatives must be non-zero.
        let delta2 = delta.wrapping_sub(self.last_delta);
        let delta3 = delta2.wrapping_sub(self.last_delta2);
        self.last_delta = delta;
        self.last_delta2 = delta2;
        let verdict = if self.prime > 0 {
            self.prime -= 1;
            Sample::Prime
        } else if delta == 0 || delta2 == 0 || delta3 == 0 {
            Sample::Stuck
        } else {
            Sample::Good
        };
        if verdict == Sample::Prime {
            return Ok(Sample::Prime);
        }

        // RCT (SP 800-90B 4.4.1), on the stuck verdict.
        if verdict == Sample::Stuck {
            self.stuck += 1;
            self.rct_count += 1;
            self.rct_max = self.rct_max.max(self.rct_count);
            if self.rct_count >= RCT_CUTOFF_PERMANENT {
                return Err(HealthFailure::Rct {
                    permanent: true,
                    count: self.rct_count,
                });
            }
            if self.rct_count >= RCT_CUTOFF {
                return Err(HealthFailure::Rct {
                    permanent: false,
                    count: self.rct_count,
                });
            }
        } else {
            self.rct_count = 0;
        }

        // APT (SP 800-90B 4.4.2), on the delta itself; the window's first
        // symbol is its base and counts as one occurrence.
        match self.apt_base {
            None => {
                self.apt_base = Some(delta);
                self.apt_count = 1;
                self.apt_observations = 1;
            }
            Some(base) => {
                // Every observation counts toward the window, a failing one
                // included: returning before counting it (the old order)
                // froze the window on repeats past the intermittent cutoff,
                // so a 9-in-10 bias crept up to the permanent one.
                let mut failure = None;
                if delta == base {
                    self.apt_count += 1;
                    self.apt_max = self.apt_max.max(self.apt_count);
                    if self.apt_count >= APT_CUTOFF_PERMANENT {
                        failure = Some(HealthFailure::Apt {
                            permanent: true,
                            count: self.apt_count,
                        });
                    } else if self.apt_count >= APT_CUTOFF {
                        failure = Some(HealthFailure::Apt {
                            permanent: false,
                            count: self.apt_count,
                        });
                    }
                }
                self.apt_observations += 1;
                if self.apt_observations >= APT_WINDOW {
                    self.apt_base = None;
                }
                if let Some(f) = failure {
                    return Err(f);
                }
            }
        }
        Ok(verdict)
    }
}

/// What the jitter collector reports for the boot log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JitterStats {
    pub gcd: u64,
    pub samples: u32,
    pub stuck: u32,
    pub rct_max: u32,
    pub apt_max: u32,
    pub attempts: u32,
}

/// What the collector hands its conditioner: a fresh hash per attempt, and
/// every raw collection delta of that attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Absorb {
    /// Start a new attempt's hash (the previous one is discarded).
    Begin,
    /// One raw collection delta, with its low bits.
    Raw(u64),
}

/// The jitter collector, minus the timer and the hash (host-tested).
///
/// `next` returns one raw timer delta (after the noise loop); `absorb` feeds
/// the conditioner. The verdict is `Ok` only when one attempt ran its
/// start-up test and collected [`SAMPLES_PER_SEED`] good samples with no
/// health failure; that attempt's hash is the one to keep.
///
/// **Health state across retries (review F1, #139).** One [`Health`] serves
/// every attempt of a collection. An intermittent failure (RCT 90, APT 459)
/// withholds that attempt's output, but testing continues on the same state
/// until the attempt's budget ends, so a source that stays bad reaches the
/// permanent cutoffs (RCT 180, APT 479) and stops the collection. Recreating
/// the state per attempt (the old code) made the permanent cutoffs
/// unreachable. **Across reseeds** nothing carries: each collection (boot
/// seed or reseed) starts a fresh `Health`. A permanent failure has already
/// failed closed by then (the DRBG halts), and a source that recovered
/// between reseeds is tested anew from its start-up test.
pub fn collect_jitter(
    mut next: impl FnMut() -> u64,
    mut absorb: impl FnMut(Absorb),
) -> (JitterStatus, JitterStats) {
    let mut stats = JitterStats::default();
    // The timer's step: GCD of the calibration deltas. A timer that never
    // moves gives no source at all.
    let mut g = 0u64;
    for _ in 0..STARTUP_SAMPLES {
        g = gcd(g, next());
    }
    stats.gcd = g;
    if g == 0 {
        return (JitterStatus::NoTimer, stats);
    }

    let mut health = Health::new();
    let mut last = JitterStatus::Disabled;
    for attempt in 1..=MAX_ATTEMPTS {
        stats.attempts = attempt;
        absorb(Absorb::Begin);
        // The first failure of this attempt; the attempt's output is withheld
        // once it is set, but every sample is still tested.
        let mut failed: Option<HealthFailure> = None;
        let mut permanent = None;
        // SP 800-90B start-up test: tested, then discarded.
        for _ in 0..STARTUP_SAMPLES {
            if let Err(f) = health.insert(next() / g) {
                failed.get_or_insert(f);
                if f.permanent() {
                    permanent = Some(f);
                    break;
                }
            }
        }
        let mut good = 0u32;
        let mut total = 0u32;
        if permanent.is_none() {
            while total < SAMPLE_BUDGET && (failed.is_some() || good < SAMPLES_PER_SEED) {
                let raw = next();
                total += 1;
                if failed.is_none() {
                    // Every delta is hashed (with its raw low bits); only
                    // good ones are credited.
                    absorb(Absorb::Raw(raw));
                }
                match health.insert(raw / g) {
                    Ok(Sample::Good) => good += 1,
                    Ok(_) => {}
                    Err(f) => {
                        failed.get_or_insert(f);
                        if f.permanent() {
                            permanent = Some(f);
                            break;
                        }
                    }
                }
            }
        }
        stats.samples = total;
        stats.stuck = health.stuck;
        stats.rct_max = health.rct_max;
        stats.apt_max = health.apt_max;
        if let Some(f) = permanent {
            return (JitterStatus::Failed(f), stats);
        }
        match failed {
            Some(f) => last = JitterStatus::Failed(f),
            None if good < SAMPLES_PER_SEED => last = JitterStatus::Starved { good, total },
            None => return (JitterStatus::Ok, stats),
        }
    }
    (last, stats)
}

/// How the jitter source ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JitterStatus {
    /// Not built (`rng-jitter-seed` off) or disabled for a test.
    Disabled,
    /// The timer never moved: no deltas to test.
    NoTimer,
    /// A health test failed on every attempt (the last failure).
    Failed(HealthFailure),
    /// The sample budget ran out before enough good samples (too many stuck
    /// samples, spread out so the RCT never tripped).
    Starved { good: u32, total: u32 },
    /// 256 bits credited.
    Ok,
}

/// The seed verdict: how the DRBG may be seeded, or why it may not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeedInputs {
    pub cpu: CpuInfo,
    pub rdrand: RdrandStatus,
    pub jitter: JitterStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Credited {
    pub rdrand: bool,
    pub jitter: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FailClosed {
    pub inputs: SeedInputs,
}

impl FailClosed {
    /// The one-line reason, for the progress console and the panic.
    pub fn reason(&self) -> FailReason {
        FailReason(self.inputs)
    }
}

/// `Display` for the fail-closed line: which source failed which test.
pub struct FailReason(pub SeedInputs);

impl core::fmt::Display for FailReason {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let i = self.0;
        write!(f, "no credited entropy source: jitter=")?;
        match i.jitter {
            JitterStatus::Disabled => write!(f, "disabled")?,
            JitterStatus::NoTimer => write!(f, "no-timer")?,
            JitterStatus::Failed(h) => write!(f, "FAIL {} count={}", h.test(), h.count())?,
            JitterStatus::Starved { good, total } => {
                write!(f, "FAIL starved good={} of {}", good, total)?
            }
            JitterStatus::Ok => write!(f, "ok")?,
        }
        write!(f, " rdrand={}", i.rdrand.name())?;
        if let RdrandStatus::Repeats { changes } = i.rdrand {
            write!(f, "(changes={})", changes)?;
        }
        if i.rdrand == RdrandStatus::Ok && !rdrand_credited(&i.cpu) {
            write!(f, ",not-credited")?;
        }
        write!(f, " cpu={} family={:#x}", i.cpu.vendor.name(), i.cpu.family)
    }
}

/// Fail closed unless at least one credited source delivered.
pub fn seed_decision(inputs: SeedInputs) -> Result<Credited, FailClosed> {
    let rdrand = inputs.rdrand == RdrandStatus::Ok && rdrand_credited(&inputs.cpu);
    let jitter = inputs.jitter == JitterStatus::Ok;
    if rdrand || jitter {
        Ok(Credited { rdrand, jitter })
    } else {
        Err(FailClosed { inputs })
    }
}

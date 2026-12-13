// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0a: the model tier rule (B-12), with no I/O.
//! `docs/NOTE-2026-12-07-ot128-t0-tier-picker.md` is the spec;
//! `docs/THINK-2026-12-04-arthur-on-the-gpu.md` §2.10 is where it comes from.
//!
//! Arthur always keeps Q, today's small model. [`propose`] says whether one
//! larger model file should run beside it; [`resolve`] settles the proposal
//! against the owner's [`Choice`] and the stored machine [`fingerprint`].
//! Everything is integer arithmetic on its arguments, so the same inputs
//! always give the same answer.

#![no_std]

pub mod facts;
pub mod words;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_facts;
#[cfg(test)]
mod tests_words;

/// A model tier (THINK §2.10). Q is always present; T1–T5 are size classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Tier {
    Q = 0,
    T1 = 1,
    T2 = 2,
    T3 = 3,
    T4 = 4,
    T5 = 5,
}

impl Tier {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Q),
            1 => Some(Self::T1),
            2 => Some(Self::T2),
            3 => Some(Self::T3),
            4 => Some(Self::T4),
            5 => Some(Self::T5),
            _ => None,
        }
    }
}

/// CPU features a model's kernels may need, as bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CpuFeatures(pub u32);

impl CpuFeatures {
    pub const AVX2: u32 = 1 << 0;
    pub const AVX_VNNI: u32 = 1 << 1;
    pub const AVX512_VNNI: u32 = 1 << 2;
    pub const AMX_INT8: u32 = 1 << 3;
    pub const ALL: u32 = Self::AVX2 | Self::AVX_VNNI | Self::AVX512_VNNI | Self::AMX_INT8;

    /// Whether every bit of `needed` is here.
    pub const fn covers(self, needed: CpuFeatures) -> bool {
        self.0 & needed.0 == needed.0
    }
}

/// What the kernel measured (T0b reports it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Machine {
    /// Total RAM, bytes.
    pub ram_bytes: u64,
    /// What models may use, after the system's reserve, bytes.
    pub model_budget_bytes: u64,
    pub cpu: CpuFeatures,
    /// Online CPUs.
    pub cores: u32,
    /// Streaming-read bandwidth, MB/s; 0 = not measured.
    pub bandwidth_mbps: u32,
    /// Memory of GPUs whose driver passed its logit oracle on this machine,
    /// bytes; 0 = none (every machine today).
    pub usable_gpu_bytes: u64,
    /// Free space on the model volume, bytes.
    pub volume_free_bytes: u64,
}

/// One pinned model file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub tier: Tier,
    /// The file's size, bytes.
    pub file_bytes: u64,
    /// Weights plus the KV budget it runs with, bytes.
    pub resident_bytes: u64,
    /// CPU features its kernels need.
    pub needs: CpuFeatures,
    /// The file is on the model volume (and passed its pin).
    pub present: bool,
}

/// Decode speed at or under this many ms per token passes (10 tokens/s).
pub const BAR_MS_PER_TOKEN: u32 = 100;
/// The smallest headroom left after both models, bytes.
pub const MIN_HEADROOM_BYTES: u64 = 2 << 30;
/// The headroom as a fraction of RAM: 1 / this.
pub const HEADROOM_RAM_DIVISOR: u64 = 8;

/// Memory left free after both models: max(2 GiB, RAM / 8).
pub const fn headroom(ram_bytes: u64) -> u64 {
    let share = ram_bytes / HEADROOM_RAM_DIVISOR;
    if share > MIN_HEADROOM_BYTES {
        share
    } else {
        MIN_HEADROOM_BYTES
    }
}

/// Why the proposal is Q.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyQ {
    /// No larger file is in the manifest.
    NoLarger,
    /// The machine lacks a CPU feature the larger file's kernels need.
    MissingFeature,
    /// Q, the larger model and the headroom don't fit the model budget.
    NoMemory,
    /// The larger file isn't on the volume, and the volume can't hold it.
    NoSpace,
    /// Measured slower than [`BAR_MS_PER_TOKEN`].
    TooSlow { ms_per_token: u32 },
}

/// The proposal: a tier and where it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proposal {
    /// Run Q alone.
    Q(WhyQ),
    /// The larger tier fits but its file isn't on the volume: the owner can
    /// fetch it (`file_bytes` to show first).
    NeedsFile { tier: Tier, file_bytes: u64 },
    /// The larger file is here and fits; time it before proposing it.
    NeedsMeasurement { tier: Tier },
    /// The larger tier, measured fast enough.
    Ready { tier: Tier, ms_per_token: u32 },
}

impl Proposal {
    /// The tier proposed (what the owner is shown).
    pub const fn tier(&self) -> Tier {
        match *self {
            Self::Q(_) => Tier::Q,
            Self::NeedsFile { tier, .. }
            | Self::NeedsMeasurement { tier }
            | Self::Ready { tier, .. } => tier,
        }
    }
}

/// Whether `larger` can run beside `q` on `m`: checks 2 and 3 of the NOTE.
fn fits(m: &Machine, q: &Candidate, larger: &Candidate) -> Result<(), WhyQ> {
    if !m.cpu.covers(larger.needs) {
        return Err(WhyQ::MissingFeature);
    }
    let need = q
        .resident_bytes
        .checked_add(larger.resident_bytes)
        .and_then(|b| b.checked_add(headroom(m.ram_bytes)));
    match need {
        Some(need) if need <= m.model_budget_bytes => Ok(()),
        _ => Err(WhyQ::NoMemory),
    }
}

/// Propose a tier (the NOTE's table, checks 1–6 in order).
/// `measured_ms_per_token` is the larger file's decode speed, once timed.
pub fn propose(
    m: &Machine,
    q: &Candidate,
    larger: Option<&Candidate>,
    measured_ms_per_token: Option<u32>,
) -> Proposal {
    let Some(larger) = larger else {
        return Proposal::Q(WhyQ::NoLarger);
    };
    if let Err(why) = fits(m, q, larger) {
        return Proposal::Q(why);
    }
    if !larger.present {
        return if larger.file_bytes <= m.volume_free_bytes {
            Proposal::NeedsFile {
                tier: larger.tier,
                file_bytes: larger.file_bytes,
            }
        } else {
            Proposal::Q(WhyQ::NoSpace)
        };
    }
    match measured_ms_per_token {
        None => Proposal::NeedsMeasurement { tier: larger.tier },
        Some(ms) if ms <= BAR_MS_PER_TOKEN => Proposal::Ready {
            tier: larger.tier,
            ms_per_token: ms,
        },
        Some(ms) => Proposal::Q(WhyQ::TooSlow { ms_per_token: ms }),
    }
}

/// The owner's choice, as the setting stores it: 0 is `Auto`, `1 + tier` is
/// a pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Auto,
    Pin(Tier),
}

impl Choice {
    pub const fn to_setting(self) -> u32 {
        match self {
            Self::Auto => 0,
            Self::Pin(t) => 1 + t as u32,
        }
    }

    /// `None` for a value no choice encodes (the setting then reads as
    /// absent, which is `Auto`).
    pub const fn from_setting(v: u32) -> Option<Self> {
        if v == 0 {
            return Some(Self::Auto);
        }
        if v > 6 {
            return None;
        }
        match Tier::from_u8((v - 1) as u8) {
            Some(t) => Some(Self::Pin(t)),
            None => None,
        }
    }
}

/// Why the owner is shown the proposal this boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// Nothing new: don't interrupt.
    No,
    /// No fingerprint stored: the first boot that runs the picker.
    FirstBoot,
    /// The machine's fingerprint changed.
    HardwareChanged,
    /// The pinned tier can't run here (Q runs; the setting is kept).
    PinUnavailable,
}

/// What runs this boot, and whether to show the owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    /// The larger tier to run beside Q, or `Tier::Q` for Q alone.
    pub run: Tier,
    pub show: Show,
    /// The fingerprint to store once the owner has seen the proposal.
    pub fingerprint: u32,
}

/// Settle `proposal` with the owner's `choice`. `stored_fingerprint` is 0 when
/// none is stored. `pinned` is the candidate file for a pinned tier above Q
/// (`None`: no such file in the manifest).
pub fn resolve(
    m: &Machine,
    q: &Candidate,
    proposal: &Proposal,
    choice: Choice,
    pinned: Option<&Candidate>,
    stored_fingerprint: u32,
) -> Decision {
    let fingerprint = fingerprint(m);
    let mut show = if stored_fingerprint == 0 {
        Show::FirstBoot
    } else if stored_fingerprint != fingerprint {
        Show::HardwareChanged
    } else {
        Show::No
    };
    let run = match choice {
        Choice::Auto => match *proposal {
            Proposal::Ready { tier, .. } => tier,
            _ => Tier::Q,
        },
        Choice::Pin(Tier::Q) => Tier::Q,
        Choice::Pin(tier) => match pinned {
            Some(c) if c.tier == tier && c.present && fits(m, q, c).is_ok() => tier,
            _ => {
                show = Show::PinUnavailable;
                Tier::Q
            }
        },
    };
    Decision {
        run,
        show,
        fingerprint,
    }
}

/// The machine's fingerprint: FNV-1a over the facts that don't move between
/// boots (RAM and usable GPU memory in whole GiB, the CPU feature bits, the
/// core count), little-endian, in that order. Never 0.
pub fn fingerprint(m: &Machine) -> u32 {
    const OFFSET: u32 = 0x811C_9DC5;
    const PRIME: u32 = 0x0100_0193;
    let mut h = OFFSET;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u32::from(b);
            h = h.wrapping_mul(PRIME);
        }
    };
    eat(&(m.ram_bytes >> 30).to_le_bytes());
    eat(&(m.cpu.0 & CpuFeatures::ALL).to_le_bytes());
    eat(&m.cores.to_le_bytes());
    eat(&(m.usable_gpu_bytes >> 30).to_le_bytes());
    if h == 0 { 1 } else { h }
}

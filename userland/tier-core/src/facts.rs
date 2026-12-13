// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0c: the machine's stored facts, what a boot does with them, and the
//! owner's core-count question. Pure: no clock, no I/O. The design, and the
//! table every transition here implements, is
//! `docs/THINK-2026-12-07-ot128-t0c-hardware-facts.md` §2.4-§2.5 and §3.4.
//!
//! - **Identity** is A (the CPUs the firmware reports), the features every
//!   admitted CPU has, and usable GPU memory in whole GiB. RAM is not identity
//!   (§2.6): it matters only through the fit, which `propose` checks.
//! - **A boot** is classified against the stored facts: first, changed (A
//!   differs), complete (B equals the stored maximum), refined (B above it) or
//!   degraded (B below it). Features count as identity only on a complete or
//!   refined boot.
//! - **Every boot produces one [`BootTx`]**: the [`CoreRun`] transition and the
//!   identity comparison's writes together, which the caller writes as one
//!   settings record.

/// Identity fields, as bits of [`Notice::fields`].
pub const FIELD_CORES: u32 = 1 << 0;
pub const FIELD_FEATURES: u32 = 1 << 1;
pub const FIELD_GPU: u32 = 1 << 2;
pub const FIELDS_ALL: u32 = FIELD_CORES | FIELD_FEATURES | FIELD_GPU;

/// Degraded boots at one count before the owner is asked (§2.5, "Why 3").
pub const QUESTION_AFTER: u8 = 3;

/// The stored facts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// A.
    pub cpus_reported: u32,
    /// The highest B a complete or refined boot has seen for this A.
    pub cpus_admitted_max: u32,
    /// The features every admitted CPU had on the last complete boot.
    pub features: u32,
    pub gpu_gib: u32,
}

/// This boot's frozen facts (`SYS_MACHINE_REPORT` v2, plus GPU memory).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Now {
    /// A.
    pub cpus_reported: u32,
    /// B.
    pub cpus_admitted: u32,
    pub features: u32,
    pub gpu_gib: u32,
}

/// How a boot relates to the stored facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Nothing stored.
    First,
    /// A differs: a hardware change.
    Changed,
    /// B equals the stored maximum.
    Complete,
    /// B above the stored maximum, same A.
    Refined,
    /// B below the stored maximum, same A.
    Degraded(u32),
}

pub fn classify(stored: Option<&Facts>, now: &Now) -> Class {
    match stored {
        None => Class::First,
        Some(s) if s.cpus_reported != now.cpus_reported => Class::Changed,
        Some(s) if now.cpus_admitted == s.cpus_admitted_max => Class::Complete,
        Some(s) if now.cpus_admitted > s.cpus_admitted_max => Class::Refined,
        Some(_) => Class::Degraded(now.cpus_admitted),
    }
}

/// The core-count question's state (§2.5): one `Raw32` settings key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreRun {
    Normal,
    /// `n` degraded boots at admitted count `b` in a row.
    Counting {
        b: u8,
        n: u8,
    },
    /// The owner is asked whether `b` is this machine's normal count.
    Asked {
        b: u8,
    },
}

impl CoreRun {
    /// Bits 0-1 the state, 8-15 `n`, 16-23 `b`.
    pub const fn to_raw(self) -> u32 {
        match self {
            Self::Normal => 0,
            Self::Counting { b, n } => 1 | (n as u32) << 8 | (b as u32) << 16,
            Self::Asked { b } => 2 | (b as u32) << 16,
        }
    }

    /// `None` for a value no state encodes; the caller reads it as `Normal`.
    pub const fn from_raw(v: u32) -> Option<Self> {
        let b = (v >> 16) as u8;
        let n = (v >> 8) as u8;
        if v >> 24 != 0 {
            return None;
        }
        match v & 0xFF {
            0 if v == 0 => Some(Self::Normal),
            1 if n < QUESTION_AFTER && b != 0 => Some(Self::Counting { b, n }),
            2 if n == 0 && b != 0 => Some(Self::Asked { b }),
            _ => None,
        }
    }
}

/// A pending notice (§3.4): the changed identity fields, and each one's value
/// before the change. Cleared only by the owner's acknowledgment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Notice {
    /// 0: none pending.
    pub fields: u32,
    pub from_cpus: u32,
    pub from_features: u32,
    pub from_gpu_gib: u32,
}

impl Notice {
    /// This notice merged with a change from `before` to `after`: the oldest
    /// "from" of each field, kept only where it differs from `after` (the net
    /// change). A change and its reversal leave nothing.
    pub fn merged(self, before: &Facts, after: &Facts) -> Self {
        let pending = |field: u32| self.fields & field != 0;
        let from_cpus = if pending(FIELD_CORES) {
            self.from_cpus
        } else {
            before.cpus_reported
        };
        let from_features = if pending(FIELD_FEATURES) {
            self.from_features
        } else {
            before.features
        };
        let from_gpu_gib = if pending(FIELD_GPU) {
            self.from_gpu_gib
        } else {
            before.gpu_gib
        };
        let mut fields = 0;
        if from_cpus != after.cpus_reported {
            fields |= FIELD_CORES;
        }
        if from_features != after.features {
            fields |= FIELD_FEATURES;
        }
        if from_gpu_gib != after.gpu_gib {
            fields |= FIELD_GPU;
        }
        if fields == 0 {
            return Self::default();
        }
        Self {
            fields,
            from_cpus,
            from_features,
            from_gpu_gib,
        }
    }
}

/// What one boot writes, as one settings record (§2.5's composition rule).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootTx {
    pub run: CoreRun,
    /// The facts to store; `None` leaves them as they are.
    pub facts: Option<Facts>,
    /// Write 0 to the measured speed.
    pub discard_speed: bool,
    pub notice: Notice,
    /// The first boot: the proposal is shown (T0a's first-boot case).
    pub first: bool,
    /// Show the health line: some cores didn't start this boot (§3.3).
    pub health: bool,
    /// The core question is pending this boot (§2.5, rows 5 and 8).
    pub ask: bool,
}

/// One boot, given the stored facts, the stored run and notice, and this
/// boot's frozen facts.
pub fn boot(stored: Option<&Facts>, run: CoreRun, notice: Notice, now: &Now) -> BootTx {
    let from_now = |max: u32| Facts {
        cpus_reported: now.cpus_reported,
        cpus_admitted_max: max,
        features: now.features,
        gpu_gib: now.gpu_gib,
    };
    let quiet = BootTx {
        run,
        facts: None,
        discard_speed: false,
        notice,
        first: false,
        health: false,
        ask: false,
    };
    match (classify(stored, now), stored) {
        (Class::First, _) | (_, None) => BootTx {
            run: CoreRun::Normal,
            facts: Some(from_now(now.cpus_admitted)),
            first: true,
            ..quiet
        },
        // Row 14: a hardware change resets the run and the baseline.
        (Class::Changed, Some(s)) => {
            let after = from_now(now.cpus_admitted);
            BootTx {
                run: CoreRun::Normal,
                facts: Some(after),
                discard_speed: true,
                notice: notice.merged(s, &after),
                ..quiet
            }
        }
        // Rows 1, 7 and 10 (and 2 when refined): the run ends; the ordinary
        // comparison's writes, in the same record.
        (Class::Complete, Some(s)) | (Class::Refined, Some(s)) => {
            let refined = now.cpus_admitted > s.cpus_admitted_max;
            let after = from_now(if refined {
                now.cpus_admitted
            } else {
                s.cpus_admitted_max
            });
            // A refined boot's wider or narrower feature set comes from more
            // CPUs, not new hardware: stored quietly (row 2). GPU memory is
            // identity either way.
            let before = if refined {
                Facts {
                    features: now.features,
                    ..*s
                }
            } else {
                *s
            };
            let changed = after != *s;
            BootTx {
                run: CoreRun::Normal,
                facts: if changed { Some(after) } else { None },
                discard_speed: changed,
                notice: if changed {
                    notice.merged(&before, &after)
                } else {
                    notice
                },
                ..quiet
            }
        }
        (Class::Degraded(b), Some(_)) => {
            let b8 = b.min(u8::MAX as u32) as u8;
            let (next, ask) = match run {
                CoreRun::Asked { b: a } if a == b8 => (run, true),
                CoreRun::Counting { b: c, n } if c == b8 => {
                    if n + 1 >= QUESTION_AFTER {
                        (CoreRun::Asked { b: b8 }, true)
                    } else {
                        (CoreRun::Counting { b: b8, n: n + 1 }, false)
                    }
                }
                // Rows 3, 6 and 9: a new run at this count.
                _ => (CoreRun::Counting { b: b8, n: 1 }, false),
            };
            BootTx {
                run: next,
                health: true,
                ask,
                ..quiet
            }
        }
    }
}

/// What an owner's answer writes (rows 11 and 13). `None`: no matching
/// question, nothing written (rows 12 and the stray answers of §2.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnswerTx {
    pub run: CoreRun,
    pub facts: Option<Facts>,
    pub discard_speed: bool,
}

pub fn answer(stored: &Facts, run: CoreRun, now: &Now, accept: bool) -> Option<AnswerTx> {
    let CoreRun::Asked { b } = run else {
        return None;
    };
    if b as u32 != now.cpus_admitted || stored.cpus_reported != now.cpus_reported {
        return None;
    }
    Some(if accept {
        AnswerTx {
            run: CoreRun::Normal,
            facts: Some(Facts {
                cpus_admitted_max: now.cpus_admitted,
                features: now.features,
                ..*stored
            }),
            discard_speed: true,
        }
    } else {
        AnswerTx {
            run: CoreRun::Counting { b, n: 0 },
            facts: None,
            discard_speed: false,
        }
    })
}

/// The load check of every boot, degraded ones included (§2.5): a build may run
/// only if this boot's frozen features have every feature it needs.
pub const fn may_run(required: u32, frozen_features: u32) -> bool {
    required & !frozen_features == 0
}

// ---- The settings keys (settings-core `tier-keys`, ids 9 to 15) ----
//
// A fits in 16 bits: machines above 64 CPUs are out of T0c's scope (THINK
// §2.1), and A ≤ 65,535 leaves room to spare.

/// `FactsCpus`: A in bits 0-15, the stored maximum B in bits 16-31.
pub const fn facts_cpus_key(f: &Facts) -> u32 {
    (f.cpus_reported & 0xFFFF) | (f.cpus_admitted_max & 0xFFFF) << 16
}

/// A stored value no boot writes (relay 882 item 4). The session treats it
/// as absent, logs it, and never trusts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Malformed {
    /// `FactsCpus` 0 with features or GPU memory stored.
    FactsStrayFields,
    /// A of 0 with a maximum B stored.
    FactsNoCpus,
    /// A maximum B of 0: every boot admits at least its boot CPU.
    FactsNoAdmitted,
    /// A maximum B above A.
    FactsAdmittedAboveReported,
    /// A feature bit no CPU reports.
    FactsUndefinedFeature,
    /// A notice bit outside the defined fields, or bits 8-15 set.
    NoticeUndefinedField,
    /// No field pending, but a "from" value stored.
    NoticeStrayFrom,
    /// The cores field pending with a "from" A of 0.
    NoticeNoFromCpus,
    /// A "from" feature bit no CPU reports.
    NoticeUndefinedFeature,
    /// A notice pending with no stored facts to compare it against.
    NoticeWithoutFacts,
    /// A field named as changed whose "from" equals the stored facts' value
    /// (relay 907 item 1: "graphics memory from none to none").
    NoticeUnchangedField,
}

/// The stored facts from `FactsCpus`, `FactsFeatures` and `FactsGpuGib`:
/// `Ok(None)` when nothing is stored (all three 0), and `Err` for any value
/// no boot writes.
pub const fn facts_from_keys(
    cpus: u32,
    features: u32,
    gpu_gib: u32,
) -> Result<Option<Facts>, Malformed> {
    if cpus == 0 {
        return if features == 0 && gpu_gib == 0 {
            Ok(None)
        } else {
            Err(Malformed::FactsStrayFields)
        };
    }
    let reported = cpus & 0xFFFF;
    let admitted_max = cpus >> 16;
    if reported == 0 {
        return Err(Malformed::FactsNoCpus);
    }
    if admitted_max == 0 {
        return Err(Malformed::FactsNoAdmitted);
    }
    if admitted_max > reported {
        return Err(Malformed::FactsAdmittedAboveReported);
    }
    if features & !crate::CpuFeatures::ALL != 0 {
        return Err(Malformed::FactsUndefinedFeature);
    }
    Ok(Some(Facts {
        cpus_reported: reported,
        cpus_admitted_max: admitted_max,
        features,
        gpu_gib,
    }))
}

/// `Notice`: the changed fields in bits 0-7, the "from" A in bits 16-31.
pub const fn notice_key(n: &Notice) -> u32 {
    (n.fields & FIELDS_ALL) | (n.from_cpus & 0xFFFF) << 16
}

/// The pending notice from `Notice`, `NoticeFromFeatures` and
/// `NoticeFromGpuGib`: none when all three are 0, and `Err` for any value no
/// boot writes (undefined bits are refused, not masked).
pub const fn notice_from_keys(
    n: u32,
    from_features: u32,
    from_gpu_gib: u32,
) -> Result<Notice, Malformed> {
    let fields = n & 0xFFFF;
    let from_cpus = n >> 16;
    if fields & !FIELDS_ALL != 0 {
        return Err(Malformed::NoticeUndefinedField);
    }
    if fields == 0 {
        return if n == 0 && from_features == 0 && from_gpu_gib == 0 {
            Ok(Notice {
                fields: 0,
                from_cpus: 0,
                from_features: 0,
                from_gpu_gib: 0,
            })
        } else {
            Err(Malformed::NoticeStrayFrom)
        };
    }
    if fields & FIELD_CORES != 0 && from_cpus == 0 {
        return Err(Malformed::NoticeNoFromCpus);
    }
    if from_features & !crate::CpuFeatures::ALL != 0 {
        return Err(Malformed::NoticeUndefinedFeature);
    }
    Ok(Notice {
        fields,
        from_cpus,
        from_features,
        from_gpu_gib,
    })
}

/// A parsed notice against the stored facts it describes a change to (relay
/// 907 item 1): every field it names must really differ from the facts' value
/// now, and a pending notice needs stored facts. Applied when the store is
/// read, after [`notice_from_keys`] and [`facts_from_keys`].
pub const fn notice_against_facts(n: Notice, f: Option<&Facts>) -> Result<Notice, Malformed> {
    if n.fields == 0 {
        return Ok(n);
    }
    let Some(f) = f else {
        return Err(Malformed::NoticeWithoutFacts);
    };
    if (n.fields & FIELD_CORES != 0 && n.from_cpus == f.cpus_reported)
        || (n.fields & FIELD_FEATURES != 0 && n.from_features == f.features)
        || (n.fields & FIELD_GPU != 0 && n.from_gpu_gib == f.gpu_gib)
    {
        return Err(Malformed::NoticeUnchangedField);
    }
    Ok(n)
}

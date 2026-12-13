// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0c-3c: what the owner is told, as text. Pure: each writer takes
//! the facts and a `core::fmt::Write`, so the same facts always give the same
//! words (`docs/THINK-2026-12-07-ot128-t0c-hardware-facts.md` §2.5, §3.3,
//! §3.4). The WM shows them on the boot summary rows and hands the notice to
//! Arthur; nothing here decides *when* they show.
//!
//! **English only for now.** These sentences, and the window manager's
//! machine-card and sign-in strings beside them (`neo-init`'s `tier.rs` and
//! `desktop_session.rs`), aren't in `i18n-core` yet; moving them there is
//! `docs/BACKLOG.md` B-19.

use crate::CpuFeatures;
use crate::facts::{FIELD_CORES, FIELD_FEATURES, FIELD_GPU, Facts, Notice, QUESTION_AFTER};
use core::fmt::{self, Write};

/// The health line (§3.3): `2 of 16 cores didn't start this boot.` Nothing
/// is written, and `false` returned, when every reported core started.
pub fn health(w: &mut impl Write, reported: u32, admitted: u32) -> Result<bool, fmt::Error> {
    if admitted >= reported {
        return Ok(false);
    }
    let missing = reported - admitted;
    write!(w, "{missing} of {reported} cores didn't start this boot.")?;
    Ok(true)
}

/// The pending notice (§3.4): every changed field, from its value before the
/// change to `now`'s. `This machine has changed: cores from 8 to 16, CPU
/// features from AVX2 to AVX2 and AVX-VNNI.` Nothing is written, and `false`
/// returned, when no notice is pending.
pub fn notice(w: &mut impl Write, n: &Notice, now: &Facts) -> Result<bool, fmt::Error> {
    if n.fields == 0 {
        return Ok(false);
    }
    w.write_str("This machine has changed: ")?;
    let mut first = true;
    let mut sep = |w: &mut dyn Write| -> fmt::Result {
        if !first {
            w.write_str(", ")?;
        }
        first = false;
        Ok(())
    };
    if n.fields & FIELD_CORES != 0 {
        sep(w)?;
        write!(w, "cores from {} to {}", n.from_cpus, now.cpus_reported)?;
    }
    if n.fields & FIELD_FEATURES != 0 {
        sep(w)?;
        w.write_str("CPU features from ")?;
        features(w, n.from_features)?;
        w.write_str(" to ")?;
        features(w, now.features)?;
    }
    if n.fields & FIELD_GPU != 0 {
        sep(w)?;
        w.write_str("graphics memory from ")?;
        gib(w, n.from_gpu_gib)?;
        w.write_str(" to ")?;
        gib(w, now.gpu_gib)?;
    }
    w.write_str(".")?;
    Ok(true)
}

/// The core question (§2.5, rows 5 and 11): `Only 14 of 16 cores have
/// started on the last 3 boots. Is 14 this machine's normal number of
/// cores?` A yes accepts `b` as the normal count.
pub fn question(w: &mut impl Write, b: u32, reported: u32) -> fmt::Result {
    write!(
        w,
        "Only {b} of {reported} cores have started on the last {QUESTION_AFTER} boots. \
         Is {b} this machine's normal number of cores?"
    )
}

/// The feature names in bit order, `AVX2, AVX-VNNI and AMX-INT8`; `none`
/// for an empty set.
fn features(w: &mut dyn Write, bits: u32) -> fmt::Result {
    const NAMES: [(u32, &str); 4] = [
        (CpuFeatures::AVX2, "AVX2"),
        (CpuFeatures::AVX_VNNI, "AVX-VNNI"),
        (CpuFeatures::AVX512_VNNI, "AVX512-VNNI"),
        (CpuFeatures::AMX_INT8, "AMX-INT8"),
    ];
    let total = NAMES.iter().filter(|(b, _)| bits & b != 0).count();
    if total == 0 {
        return w.write_str("none");
    }
    for (i, (_, name)) in NAMES.iter().filter(|(b, _)| bits & b != 0).enumerate() {
        if i > 0 {
            w.write_str(if i + 1 == total { " and " } else { ", " })?;
        }
        w.write_str(name)?;
    }
    Ok(())
}

/// Whole GiB, or `none` for 0 (no usable graphics processor).
fn gib(w: &mut dyn Write, g: u32) -> fmt::Result {
    if g == 0 {
        w.write_str("none")
    } else {
        write!(w, "{g} GiB")
    }
}

/// `text` cut at spaces into lines of at most `width` bytes, for a card that
/// doesn't wrap. A word longer than `width` stands on its own line, uncut.
pub fn wrap(text: &str, width: usize) -> impl Iterator<Item = &str> {
    let mut rest = text.trim();
    core::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let cut = if rest.len() <= width {
            rest.len()
        } else {
            match rest.as_bytes()[..=width.min(rest.len() - 1)]
                .iter()
                .rposition(|&b| b == b' ')
            {
                Some(0) | None => rest.find(' ').unwrap_or(rest.len()),
                Some(i) => i,
            }
        };
        let (line, tail) = rest.split_at(cut);
        rest = tail.trim_start();
        Some(line.trim_end())
    })
}

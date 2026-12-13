// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0c-3: the tier picker's WM side
//! (`docs/THINK-2026-12-07-ot128-t0c-hardware-facts.md`). The logic is
//! `tier-core::facts`'; this reads its inputs and writes its outputs:
//! - at session start, this boot's frozen facts (`SYS_MACHINE_REPORT` v2) and
//!   the stored facts, run, and notice go through `facts::boot`, and the
//!   resulting transaction is written as **one** settings record;
//! - the owner's answer to the core question, and the acknowledgment of a
//!   pending notice, each as one record write.
//!
//! The model choice is applied Q-only today (no larger build is installed),
//! so [`may_run`] is the check a later load goes through.

use super::{Line, settings};
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};
use settings_core::{Key, Settings};
use tier_core::facts::{self, CoreRun, Now};
use tier_core::words;

/// This boot's frozen facts, kept for the surfaces (T0c-3c): reported,
/// admitted, features, GPU GiB, and 1 once set.
static NOW: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];

/// The card's wrap width, in bytes (the Home field's width in text).
pub const CARD_COLS: usize = 56;

/// What the session knows after [`at_session_start`].
#[derive(Clone, Copy)]
pub struct State {
    pub now: Now,
    pub tx: facts::BootTx,
}

/// The stored facts, run and notice, from the settings in force. A stored
/// value no boot writes (relay 882 item 4) is logged and treated as absent:
/// facts as none stored (this boot classifies as first and writes fresh
/// ones), a notice as none pending (the boot's write clears it). Never
/// trusted.
fn stored(s: &Settings) -> (Option<facts::Facts>, CoreRun, facts::Notice) {
    let stored_facts = match facts::facts_from_keys(
        s.get(Key::FactsCpus),
        s.get(Key::FactsFeatures),
        s.get(Key::FactsGpuGib),
    ) {
        Ok(f) => f,
        Err(e) => {
            refused(b"facts", e);
            None
        }
    };
    let notice = match facts::notice_from_keys(
        s.get(Key::Notice),
        s.get(Key::NoticeFromFeatures),
        s.get(Key::NoticeFromGpuGib),
    ) {
        Ok(n) => n,
        Err(e) => {
            refused(b"notice", e);
            facts::Notice::default()
        }
    };
    // Relay 907 item 1: the notice against the facts it describes.
    let notice = match facts::notice_against_facts(notice, stored_facts.as_ref()) {
        Ok(n) => n,
        Err(e) => {
            refused(b"notice", e);
            facts::Notice::default()
        }
    };
    (
        stored_facts,
        CoreRun::from_raw(s.get(Key::CoreRun)).unwrap_or(CoreRun::Normal),
        notice,
    )
}

fn refused(what: &[u8], e: facts::Malformed) {
    Line::new()
        .s(b"TIER stored ")
        .s(what)
        .s(b" refused reason=")
        .n(e as u64)
        .s(b"\n")
        .emit();
}

/// `s` with a transaction's writes applied. Every value is in its key's
/// range, so `with` can't refuse one; a refusal leaves `s` unchanged.
fn apply(
    s: &Settings,
    run: CoreRun,
    new_facts: Option<facts::Facts>,
    discard_speed: bool,
    notice: Option<facts::Notice>,
) -> Settings {
    let mut next = s.with(Key::CoreRun.id(), run.to_raw()).unwrap_or(*s);
    if let Some(f) = new_facts {
        next = next
            .with(Key::FactsCpus.id(), facts::facts_cpus_key(&f))
            .and_then(|n| n.with(Key::FactsFeatures.id(), f.features))
            .and_then(|n| n.with(Key::FactsGpuGib.id(), f.gpu_gib))
            .unwrap_or(next);
    }
    if discard_speed {
        next = next.with(Key::MeasuredMsPerToken.id(), 0).unwrap_or(next);
    }
    if let Some(n) = notice {
        next = next
            .with(Key::Notice.id(), facts::notice_key(&n))
            .and_then(|x| x.with(Key::NoticeFromFeatures.id(), n.from_features))
            .and_then(|x| x.with(Key::NoticeFromGpuGib.id(), n.from_gpu_gib))
            .unwrap_or(next);
    }
    next
}

/// Session start: classify this boot and write its transaction (one record).
/// `None` on a kernel without `machine-report` v2, which changes nothing.
pub fn at_session_start() -> Option<State> {
    let (report, frozen) = match libneo::sys_machine_report_v2() {
        Ok(v) => v,
        Err(e) => {
            Line::new().s(b"TIER unavailable err=").i(e).s(b"\n").emit();
            return None;
        }
    };
    let now = Now {
        cpus_reported: frozen.cpus_reported,
        cpus_admitted: frozen.cpus_admitted,
        features: frozen.features,
        gpu_gib: (report.usable_gpu_bytes >> 30) as u32,
    };
    let before = settings::current();
    let (stored, run, notice) = stored(&before);
    let tx = facts::boot(stored.as_ref(), run, notice, &now);
    let next = apply(&before, tx.run, tx.facts, tx.discard_speed, Some(tx.notice));
    #[cfg(feature = "tier-fsync-fail-test")]
    settings::fail_next_write_after_landing();
    let written = next == before || settings::commit_tier(&next);
    Line::new()
        .s(b"TIER boot class=")
        .s(class_name(facts::classify(stored.as_ref(), &now)))
        .s(b" reported=")
        .n(u64::from(now.cpus_reported))
        .s(b" admitted=")
        .n(u64::from(now.cpus_admitted))
        .s(b" features=")
        .n(u64::from(now.features))
        .s(b" run=")
        .n(u64::from(tx.run.to_raw()))
        .s(b" notice=")
        .n(u64::from(tx.notice.fields))
        .s(b" health=")
        .n(u64::from(tx.health))
        .s(b" ask=")
        .n(u64::from(tx.ask))
        .s(b" first=")
        .n(u64::from(tx.first))
        .s(b" write=")
        .s(if next == before {
            b"none"
        } else if written {
            b"one"
        } else {
            b"failed"
        })
        .s(b"\n")
        .emit();
    for (slot, v) in NOW.iter().zip([
        now.cpus_reported,
        now.cpus_admitted,
        now.features,
        now.gpu_gib,
        1,
    ]) {
        slot.store(v, Ordering::Release);
    }
    Some(State { now, tx })
}

const fn class_name(c: facts::Class) -> &'static [u8] {
    match c {
        facts::Class::First => b"first",
        facts::Class::Changed => b"changed",
        facts::Class::Complete => b"complete",
        facts::Class::Refined => b"refined",
        facts::Class::Degraded(_) => b"degraded",
    }
}

/// The owner's answer to the core question (rows 11 and 13): one record
/// write, or nothing when no matching question is pending.
pub fn answer(now: &Now, accept: bool) -> bool {
    let before = settings::current();
    let (Some(stored), run, _) = stored(&before) else {
        return false;
    };
    let Some(a) = facts::answer(&stored, run, now, accept) else {
        Line::new()
            .s(b"TIER answer ignored accept=")
            .n(u64::from(accept))
            .s(b"\n")
            .emit();
        return false;
    };
    let next = apply(&before, a.run, a.facts, a.discard_speed, None);
    let ok = settings::commit_tier(&next);
    Line::new()
        .s(b"TIER answer accept=")
        .n(u64::from(accept))
        .s(b" run=")
        .n(u64::from(a.run.to_raw()))
        .s(b" write=")
        .s(if ok { b"one" } else { b"failed" })
        .s(b"\n")
        .emit();
    ok
}

/// The owner acknowledged the pending notice (§3.4): cleared, one write.
pub fn acknowledge() -> bool {
    let before = settings::current();
    let (_, run, notice) = stored(&before);
    if notice.fields == 0 {
        return false;
    }
    let next = apply(&before, run, None, false, Some(facts::Notice::default()));
    settings::commit_tier(&next)
}

/// The load check (§2.5): a build may run only with every feature it needs
/// in this boot's frozen features.
pub const fn may_run(state: &State, required_features: u32) -> bool {
    facts::may_run(required_features, state.now.features)
}

/// This boot's frozen facts, once [`at_session_start`] has read them.
pub fn now() -> Option<Now> {
    let v: [u32; 5] = core::array::from_fn(|i| NOW[i].load(Ordering::Acquire));
    (v[4] == 1).then_some(Now {
        cpus_reported: v[0],
        cpus_admitted: v[1],
        features: v[2],
        gpu_gib: v[3],
    })
}

/// What waits on the owner (T0c-3c): a pending notice, and the core
/// question's `b` while it is asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pending {
    pub notice: bool,
    pub ask: Option<u32>,
}

pub fn pending() -> Pending {
    let (_, run, notice) = stored(&settings::current());
    Pending {
        notice: notice.fields != 0,
        ask: match run {
            CoreRun::Asked { b } => Some(u32::from(b)),
            _ => None,
        },
    }
}

fn push_wrapped(rows: &mut Vec<String>, text: &str) {
    rows.extend(words::wrap(text, CARD_COLS).map(String::from));
}

/// The rows the owner is shown about this machine (the boot summary and
/// Home's machine card): the health line on a boot where cores didn't
/// start, the pending notice, and the core question, each wrapped. The text
/// is `tier-core::words`', as data; nothing here changes the store.
pub fn rows() -> Vec<String> {
    let mut rows = Vec::new();
    let Some(now) = now() else {
        return rows;
    };
    let mut text = String::new();
    if words::health(&mut text, now.cpus_reported, now.cpus_admitted) == Ok(true) {
        push_wrapped(&mut rows, &text);
    }
    if let Some(sentence) = notice_sentence() {
        push_wrapped(&mut rows, &sentence);
    }
    if let Some(b) = pending().ask {
        text.clear();
        if words::question(&mut text, b, now.cpus_reported).is_ok() {
            push_wrapped(&mut rows, &text);
        }
    }
    rows
}

/// The pending notice's sentence (`tier-core::words::notice`, against the
/// stored facts, which a changed boot has already written), or `None`.
pub fn notice_sentence() -> Option<String> {
    let s = settings::current();
    let (Some(stored_facts), _, notice) = stored(&s) else {
        return None;
    };
    let mut text = String::new();
    (words::notice(&mut text, &notice, &stored_facts) == Ok(true)).then_some(text)
}

/// The sign-in screen's rows: the health line, and a short pointer to Home
/// for a pending notice (the full sentence is the machine card's). English
/// only for now, like every tier string (`docs/BACKLOG.md` B-19).
pub fn sign_in_rows() -> Vec<String> {
    let mut rows = Vec::new();
    let Some(now) = now() else {
        return rows;
    };
    let mut text = String::new();
    if words::health(&mut text, now.cpus_reported, now.cpus_admitted) == Ok(true) {
        rows.push(text);
    }
    if pending().notice {
        rows.push(String::from("This machine has changed. Details on Home."));
    }
    rows
}

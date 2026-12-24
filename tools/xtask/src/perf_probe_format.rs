// SPDX-License-Identifier: MPL-2.0
//! OT-128 C0: the `perf_probe` serial lines' format
//! (`docs/NOTE-2026-12-07-ot128-c0-probe.md`). The Zenbook run is read from
//! these lines (console photos and the log sink), so the QEMU scenario checks
//! every one parses. QEMU's numbers mean nothing and aren't checked.

/// A value's shape.
#[derive(Copy, Clone)]
enum V {
    /// Decimal digits.
    Num,
    /// `0x` and hex digits.
    Hex,
    /// Decimal CPU ids joined by commas, at least one.
    Cpus,
    /// A core type: `P`, `E`, `?` or `other`.
    Type,
    /// A literal.
    Lit(&'static str),
    /// Lower-case letters, digits and `_`.
    Word,
    /// `0` or `1`.
    Bit,
    /// Decimal digits, or `na` (no TSC rate to compute it from).
    NumOrNa,
}

/// The line shapes: the kind words after `perf_probe`, then the keys in order.
/// A run's lines start `perf_probe run=N`; that prefix is checked first and
/// the shape is matched on the rest.
const SHAPES: &[(&str, &[(&str, V)])] = &[
    (
        "start",
        &[
            ("reported", V::Num),
            ("admitted_at_start", V::Num),
            ("admitted_cpus", V::Cpus),
            ("tsc_hz", V::Num),
            ("tsc_invariant", V::Bit),
            ("tsc_rate", V::Word),
        ],
    ),
    (
        "begin",
        &[("kernel", V::Word), ("targets", V::Cpus), ("size", V::Num)],
    ),
    (
        "",
        &[
            ("cpu", V::Num),
            ("type", V::Type),
            ("native", V::Hex),
            ("leaf1a", V::Bit),
            ("l3", V::Bit),
            ("hybrid", V::Bit),
            ("ran_on", V::Num),
        ],
    ),
    (
        "cpus",
        &[
            ("n", V::Num),
            ("identified", V::Num),
            ("ids", V::Num),
            ("steals", V::Num),
        ],
    ),
    (
        "bw buffer",
        &[("blocks", V::Num), ("of", V::Num), ("bytes", V::Num)],
    ),
    (
        "bw skip",
        &[
            ("reason", V::Word),
            ("got_blocks", V::Num),
            ("min_blocks", V::Num),
            ("block_bytes", V::Num),
        ],
    ),
    ("bw", &[("error", V::Word)]),
    (
        "bw",
        &[
            ("threads", V::Num),
            ("want", V::Num),
            ("bytes", V::Num),
            ("cycles", V::Num),
            ("centi_gbps", V::NumOrNa),
            ("ran_on", V::Cpus),
            ("moved", V::Num),
            ("steals", V::Num),
        ],
    ),
    (
        "bw",
        &[
            ("type", V::Type),
            ("native", V::Hex),
            ("cpu", V::Num),
            ("bytes", V::Num),
            ("cycles", V::Num),
            ("centi_gbps", V::NumOrNa),
            ("ran_on", V::Cpus),
            ("moved", V::Num),
            ("steals", V::Num),
        ],
    ),
    (
        "vnni",
        &[
            ("type", V::Type),
            ("native", V::Hex),
            ("cpu", V::Num),
            ("status", V::Word),
            ("iters", V::Num),
            ("cycles", V::Num),
            ("mmacs", V::NumOrNa),
            ("ran_on", V::Num),
            ("moved", V::Num),
            ("steals", V::Num),
        ],
    ),
    ("", &[("error", V::Word)]),
    ("done", &[("errors", V::Num)]),
    ("leg_targets", &[("cpus", V::Cpus), ("held", V::Num)]),
    ("legs", &[("steal", V::Word), ("busy", V::Word)]),
    (
        "grace",
        &[
            ("grace_cycles", V::Num),
            ("steal_decided_at", V::Num),
            ("spins", V::Num),
            ("spin_grace", V::Num),
        ],
    ),
    (
        "summary",
        &[
            ("done", V::Lit("true")),
            ("admitted_at_start", V::Num),
            ("identified", V::Num),
            ("ids", V::Num),
            ("bw_rows", V::Num),
            ("vnni_rows", V::Num),
            ("errors", V::Num),
        ],
    ),
];

fn value_ok(v: V, s: &str) -> bool {
    let num = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match v {
        V::Num => num(s),
        V::Hex => s
            .strip_prefix("0x")
            .is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit())),
        V::Cpus => s.split(',').all(num),
        V::Type => matches!(s, "P" | "E" | "?" | "other"),
        V::Lit(l) => s == l,
        V::Bit => s == "0" || s == "1",
        V::NumOrNa => s == "na" || num(s),
        V::Word => {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        }
    }
}

/// Whether one line (from `perf_probe` on) matches a shape. Returns its kind
/// (`run` for a run's own lines with an empty kind).
fn line_kind(line: &str) -> Option<&'static str> {
    let mut rest = line.strip_prefix("perf_probe ")?;
    let mut in_run = false;
    if let Some(r) = rest.strip_prefix("run=") {
        let (n, tail) = r.split_once(' ')?;
        if !value_ok(V::Num, n) {
            return None;
        }
        rest = tail;
        in_run = true;
    }
    'shape: for (kind, keys) in SHAPES {
        let fields = if kind.is_empty() {
            if !in_run {
                continue;
            }
            rest
        } else {
            let Some(f) = rest.strip_prefix(kind) else {
                continue;
            };
            if f.is_empty() {
                f
            } else if let Some(f) = f.strip_prefix(' ') {
                f
            } else {
                continue;
            }
        };
        let fields: Vec<&str> = if fields.is_empty() {
            Vec::new()
        } else {
            fields.split(' ').collect()
        };
        if fields.len() != keys.len() {
            continue;
        }
        for (field, (key, v)) in fields.iter().zip(keys.iter()) {
            match field.split_once('=') {
                Some((k, val)) if k == *key && value_ok(*v, val) => {}
                _ => continue 'shape,
            }
        }
        return Some(if kind.is_empty() { "run" } else { kind });
    }
    None
}

/// Check every `perf_probe` line in `serial`, and that the run started, printed
/// its CPUs, at least one row of each kind, and finished.
pub fn check(serial: &str) -> Result<(), String> {
    let mut kinds = Vec::new();
    for raw in serial.lines() {
        // A probe line starts the line or follows a space (a console prefix
        // such as `[serial] `); `name=perf_probe ` and the like are other lines.
        let Some(at) = raw
            .match_indices("perf_probe ")
            .map(|(i, _)| i)
            .find(|&i| i == 0 || raw.as_bytes()[i - 1] == b' ')
        else {
            continue;
        };
        let line = raw[at..].trim_end();
        match line_kind(line) {
            Some(kind) => kinds.push(kind),
            None => return Err(format!("perf_probe line has an unknown format: `{line}`")),
        }
    }
    for want in ["start", "begin", "run", "cpus", "bw", "vnni", "done"] {
        if !kinds.contains(&want) {
            return Err(format!("no `perf_probe {want}` line"));
        }
    }
    if kinds.first() != Some(&"start") {
        return Err("the first perf_probe line isn't `start`".into());
    }
    Ok(())
}

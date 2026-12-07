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
    /// Core types run together, one per CPU (`PPEE?`), `other` spelled out.
    Types,
    /// A literal.
    Lit(&'static str),
    /// Lower-case letters, digits and `_`.
    Word,
}

/// The line shapes: the kind words after `perf_probe`, then the keys in order.
const SHAPES: &[(&str, &[(&str, V)])] = &[
    ("start", &[("online", V::Num), ("tsc_hz", V::Num)]),
    (
        "cpus",
        &[("n", V::Num), ("types", V::Types), ("moved", V::Num)],
    ),
    ("cpus", &[("error", V::Lit("identify"))]),
    (
        "bw",
        &[
            ("threads", V::Num),
            ("want", V::Num),
            ("centi_gbps", V::Num),
            ("bytes", V::Num),
            ("cycles", V::Num),
            ("cpus", V::Cpus),
            ("moved", V::Num),
        ],
    ),
    (
        "bw",
        &[
            ("type", V::Type),
            ("native", V::Hex),
            ("cpu", V::Num),
            ("centi_gbps", V::Num),
            ("cycles", V::Num),
            ("ran_on", V::Cpus),
            ("moved", V::Num),
        ],
    ),
    ("bw reduced", &[("blocks", V::Num), ("of", V::Num)]),
    ("bw", &[("error", V::Lit("nomem"))]),
    ("bw", &[("error", V::Lit("nomem")), ("order", V::Num)]),
    ("bw", &[("threads", V::Num), ("error", V::Lit("run"))]),
    ("bw", &[("type", V::Type), ("error", V::Lit("run"))]),
    (
        "vnni",
        &[
            ("type", V::Type),
            ("native", V::Hex),
            ("cpu", V::Num),
            ("mmacs", V::Num),
            ("cycles", V::Num),
            ("ran_on", V::Num),
            ("moved", V::Num),
        ],
    ),
    (
        "vnni",
        &[
            ("type", V::Type),
            ("native", V::Hex),
            ("cpu", V::Num),
            ("vnni", V::Lit("absent")),
            ("bsp_reason", V::Word),
            ("bsp_leaf1_ecx", V::Hex),
            ("bsp_leaf7_1_eax", V::Hex),
            ("bsp_xcr0", V::Hex),
        ],
    ),
    ("vnni", &[("type", V::Type), ("error", V::Lit("run"))]),
    ("done", &[("errors", V::Num)]),
    (
        "summary",
        &[
            ("done", V::Lit("true")),
            ("online", V::Num),
            ("identified", V::Num),
            ("types", V::Num),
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
        V::Types => {
            let mut rest = s;
            if rest.is_empty() {
                return false;
            }
            while !rest.is_empty() {
                if let Some(r) = rest.strip_prefix("other") {
                    rest = r;
                } else if let Some(r) = rest
                    .strip_prefix('P')
                    .or_else(|| rest.strip_prefix('E'))
                    .or_else(|| rest.strip_prefix('?'))
                {
                    rest = r;
                } else {
                    return false;
                }
            }
            true
        }
        V::Lit(l) => s == l,
        V::Word => {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        }
    }
}

/// Whether one line (from `perf_probe` on) matches a shape. Returns its kind.
fn line_kind(line: &str) -> Option<&'static str> {
    let rest = line.strip_prefix("perf_probe ")?;
    'shape: for (kind, keys) in SHAPES {
        let Some(fields) = rest.strip_prefix(kind) else {
            continue;
        };
        let fields: Vec<&str> = if fields.is_empty() {
            Vec::new()
        } else if let Some(f) = fields.strip_prefix(' ') {
            f.split(' ').collect()
        } else {
            continue;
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
        return Some(kind);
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
    for want in ["start", "cpus", "bw", "vnni", "done"] {
        if !kinds.contains(&want) {
            return Err(format!("no `perf_probe {want}` line"));
        }
    }
    if kinds.first() != Some(&"start") {
        return Err("the first perf_probe line isn't `start`".into());
    }
    Ok(())
}

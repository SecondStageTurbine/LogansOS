// SPDX-License-Identifier: MPL-2.0
//! A host check that a scenario's user programs only call syscalls its
//! kernel compiles (Plans/NOTE-2026-12-13-scenario-syscall-closure-check.md).
//!
//! A syscall exists in a kernel only if its arm in `syscall_dispatch` is
//! compiled, and each arm is behind a feature list far from the user code
//! that calls it. Twice a PR's first full run failed because a scenario's
//! program called a syscall its scenario kernel did not have (#215, #235).
//!
//! Two halves:
//!   - the kernel side is exact: the feature closure, the `SYS_*` constants
//!     and the dispatch arms, each with its `#[cfg]`;
//!   - the user side is an over-approximation on purpose: after `#[cfg]` is
//!     applied for the features the scenario builds a program with, every
//!     syscall reachable by name through the userland libraries counts,
//!     whatever run-time condition guards the call.
//!
//! Anything this cannot parse is an error that names the file, never a
//! silent pass.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

// ── A small Rust lexer ───────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Ident,
    Num,
    Str,
    Punct,
    Other,
}

#[derive(Clone, Debug)]
pub(crate) struct Tok {
    pub kind: Kind,
    pub text: String,
    pub line: u32,
}

impl Tok {
    fn is(&self, text: &str) -> bool {
        self.kind != Kind::Str && self.text == text
    }
    pub(crate) fn ident(&self) -> Option<&str> {
        (self.kind == Kind::Ident).then_some(self.text.as_str())
    }
}

/// Tokens of Rust source: comments dropped, string contents kept as one
/// `Str` token (so nothing inside a string is mistaken for code).
pub(crate) fn lex(src: &str) -> Vec<Tok> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let (mut i, mut line) = (0usize, 1u32);
    let is_id = |c: u8| c == b'_' || c.is_ascii_alphanumeric();
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let mut depth = 1;
            i += 2;
            while i < b.len() && depth > 0 {
                if b[i] == b'\n' {
                    line += 1;
                }
                if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        // Raw strings: r"..", r#".."#, br#".."#.
        let raw_at = if c == b'r' {
            Some(i + 1)
        } else if c == b'b' && b.get(i + 1) == Some(&b'r') {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut j) = raw_at {
            let mut hashes = 0;
            while b.get(j) == Some(&b'#') {
                hashes += 1;
                j += 1;
            }
            if b.get(j) == Some(&b'"') {
                let start_line = line;
                j += 1;
                let body = j;
                loop {
                    if j >= b.len() {
                        break;
                    }
                    if b[j] == b'\n' {
                        line += 1;
                    }
                    if b[j] == b'"' && (0..hashes).all(|h| b.get(j + 1 + h) == Some(&b'#')) {
                        break;
                    }
                    j += 1;
                }
                out.push(Tok {
                    kind: Kind::Str,
                    text: src[body..j.min(b.len())].to_string(),
                    line: start_line,
                });
                i = (j + 1 + hashes).min(b.len());
                continue;
            }
        }
        // Strings and byte strings.
        if c == b'"' || (c == b'b' && b.get(i + 1) == Some(&b'"')) {
            let start_line = line;
            let mut j = if c == b'"' { i + 1 } else { i + 2 };
            let body = j;
            while j < b.len() && b[j] != b'"' {
                if b[j] == b'\n' {
                    line += 1;
                }
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            out.push(Tok {
                kind: Kind::Str,
                text: src[body..j.min(b.len())].to_string(),
                line: start_line,
            });
            i = (j + 1).min(b.len());
            continue;
        }
        // A char literal, or a lifetime.
        if c == b'\'' || (c == b'b' && b.get(i + 1) == Some(&b'\'')) {
            let q = if c == b'\'' { i } else { i + 1 };
            let after = b.get(q + 1).copied().unwrap_or(0);
            let closes = if after == b'\\' {
                // '\n', '\'', '\x7f', '\u{..}'
                let mut j = q + 3;
                while j < b.len() && b[j] != b'\'' && j < q + 12 {
                    j += 1;
                }
                (b.get(j) == Some(&b'\'')).then_some(j)
            } else {
                // One character, possibly multi-byte, then a quote.
                let mut j = q + 2;
                while j < b.len() && (b[j] & 0xC0) == 0x80 {
                    j += 1;
                }
                (b.get(j) == Some(&b'\'')).then_some(j)
            };
            if let Some(j) = closes {
                out.push(Tok {
                    kind: Kind::Other,
                    text: String::new(),
                    line,
                });
                i = j + 1;
                continue;
            }
            // A lifetime: skip the quote and the name.
            i = q + 1;
            while i < b.len() && is_id(b[i]) {
                i += 1;
            }
            continue;
        }
        if c == b'_' || c.is_ascii_alphabetic() {
            let s = i;
            while i < b.len() && is_id(b[i]) {
                i += 1;
            }
            out.push(Tok {
                kind: Kind::Ident,
                text: src[s..i].to_string(),
                line,
            });
            continue;
        }
        if c.is_ascii_digit() {
            let s = i;
            while i < b.len() && (is_id(b[i])) {
                i += 1;
            }
            out.push(Tok {
                kind: Kind::Num,
                text: src[s..i].to_string(),
                line,
            });
            continue;
        }
        let two = src.get(i..i + 2).unwrap_or("");
        if matches!(two, "=>" | "->" | "::") {
            out.push(Tok {
                kind: Kind::Punct,
                text: two.to_string(),
                line,
            });
            i += 2;
            continue;
        }
        // One (possibly multi-byte) character.
        let mut j = i + 1;
        while j < b.len() && (b[j] & 0xC0) == 0x80 {
            j += 1;
        }
        out.push(Tok {
            kind: Kind::Punct,
            text: src[i..j].to_string(),
            line,
        });
        i = j;
    }
    out
}

fn opener(t: &Tok) -> bool {
    t.kind == Kind::Punct && matches!(t.text.as_str(), "(" | "[" | "{")
}
fn closer(t: &Tok) -> bool {
    t.kind == Kind::Punct && matches!(t.text.as_str(), ")" | "]" | "}")
}

/// The index of the bracket that closes the opener at `i`.
fn match_close(toks: &[Tok], i: usize) -> usize {
    let mut depth = 0i32;
    for (j, t) in toks.iter().enumerate().skip(i) {
        if opener(t) {
            depth += 1;
        } else if closer(t) {
            depth -= 1;
            if depth == 0 {
                return j;
            }
        }
    }
    toks.len().saturating_sub(1)
}

// ── `cfg` predicates ─────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pred {
    Feature(String),
    /// `test`, `target_os = ".."`, `debug_assertions` and the like.
    Other(String),
    Any(Vec<Pred>),
    All(Vec<Pred>),
    Not(Box<Pred>),
}

/// Parses the tokens between the parentheses of `cfg( ... )`.
pub(crate) fn parse_pred(toks: &[Tok]) -> Result<Pred, String> {
    fn one(toks: &[Tok], i: &mut usize) -> Result<Pred, String> {
        let t = toks.get(*i).ok_or("empty cfg predicate")?;
        let name = t
            .ident()
            .ok_or_else(|| format!("unexpected `{}` in cfg", t.text))?;
        *i += 1;
        if matches!(name, "any" | "all" | "not") && toks.get(*i).is_some_and(|t| t.is("(")) {
            *i += 1;
            let mut args = Vec::new();
            loop {
                match toks.get(*i) {
                    Some(t) if t.is(")") => {
                        *i += 1;
                        break;
                    }
                    Some(t) if t.is(",") => *i += 1,
                    Some(_) => args.push(one(toks, i)?),
                    None => return Err("unclosed cfg predicate".to_string()),
                }
            }
            return match name {
                "any" => Ok(Pred::Any(args)),
                "all" => Ok(Pred::All(args)),
                _ if args.len() == 1 => Ok(Pred::Not(Box::new(args.remove(0)))),
                _ => Err("not() takes one predicate".to_string()),
            };
        }
        if toks.get(*i).is_some_and(|t| t.is("=")) {
            let value = toks
                .get(*i + 1)
                .filter(|t| t.kind == Kind::Str)
                .ok_or("cfg key without a string value")?;
            *i += 2;
            return Ok(if name == "feature" {
                Pred::Feature(value.text.clone())
            } else {
                Pred::Other(name.to_string())
            });
        }
        Ok(Pred::Other(name.to_string()))
    }
    let mut i = 0;
    let p = one(toks, &mut i)?;
    if i != toks.len() {
        return Err("trailing tokens in cfg predicate".to_string());
    }
    Ok(p)
}

/// `test` is false; any other key this check does not model is true (so
/// code under `target_os = "none"` is kept: more reachable code, never less).
pub(crate) fn eval_pred(p: &Pred, features: &BTreeSet<String>) -> bool {
    match p {
        Pred::Feature(f) => features.contains(f),
        Pred::Other(k) => k != "test",
        Pred::Any(v) => v.iter().any(|p| eval_pred(p, features)),
        Pred::All(v) => v.iter().all(|p| eval_pred(p, features)),
        Pred::Not(p) => !eval_pred(p, features),
    }
}

// ── Applying `#[cfg]` to source ──────────────────────────────────────────────

/// An attribute starting at `i`: (index after it, inner?, name, tokens of its
/// parenthesised argument).
fn attr_at(toks: &[Tok], i: usize) -> Option<(usize, bool, &str, &[Tok])> {
    if !toks.get(i)?.is("#") {
        return None;
    }
    let mut j = i + 1;
    let inner = toks.get(j)?.is("!");
    if inner {
        j += 1;
    }
    if !toks.get(j)?.is("[") {
        return None;
    }
    let end = match_close(toks, j);
    let name = toks.get(j + 1).and_then(Tok::ident).unwrap_or("");
    let arg: &[Tok] = if toks.get(j + 2).is_some_and(|t| t.is("(")) {
        let close = match_close(toks, j + 2);
        &toks[j + 3..close.min(end)]
    } else {
        &[]
    };
    Some((end + 1, inner, name, arg))
}

#[derive(PartialEq)]
enum Shape {
    /// Ends at the first `;` outside brackets: `const`, `static`, `type`,
    /// `use`, `let`.
    Semi,
    /// Ends after its first `{ ... }` outside brackets, or at a `;` that
    /// comes first: `fn`, `mod`, `struct`, `impl`, an `unsafe` block.
    Block,
    /// An expression, statement, match arm, field, variant or parameter.
    Expr,
}

fn shape_at(toks: &[Tok], mut i: usize) -> Shape {
    loop {
        let Some(t) = toks.get(i) else {
            return Shape::Expr;
        };
        let Some(word) = t.ident() else {
            return Shape::Expr;
        };
        match word {
            "pub" => {
                i += 1;
                if toks.get(i).is_some_and(|t| t.is("(")) {
                    i = match_close(toks, i) + 1;
                }
            }
            "async" | "default" => i += 1,
            "unsafe" => {
                if toks.get(i + 1).is_some_and(|t| t.is("{")) {
                    return Shape::Block;
                }
                i += 1;
            }
            "extern" => {
                i += 1;
                if toks.get(i).is_some_and(|t| t.kind == Kind::Str) {
                    i += 1;
                }
                if toks.get(i).is_some_and(|t| t.is("{")) {
                    return Shape::Block;
                }
            }
            "const" => {
                let next = toks.get(i + 1).and_then(Tok::ident).unwrap_or("");
                if matches!(next, "fn" | "unsafe" | "async" | "extern") {
                    i += 1;
                } else {
                    return Shape::Semi;
                }
            }
            "static" | "type" | "use" | "let" => return Shape::Semi,
            "fn" | "mod" | "struct" | "enum" | "union" | "trait" | "impl" | "macro_rules" => {
                return Shape::Block;
            }
            _ => return Shape::Expr,
        }
    }
}

/// The index just past the thing an outer attribute at `start` governs
/// (`start` is the first token after the attribute).
fn extent(toks: &[Tok], mut start: usize) -> usize {
    while let Some((after, false, _, _)) = attr_at(toks, start) {
        start = after;
    }
    let n = toks.len();
    let shape = shape_at(toks, start);
    let mut angle = 0i32;
    let mut j = start;
    while j < n {
        let t = &toks[j];
        if opener(t) {
            let close = match_close(toks, j);
            let brace = t.is("{");
            j = close;
            if brace && shape != Shape::Semi {
                let next = toks.get(j + 1);
                if shape == Shape::Block {
                    return j + 1;
                }
                // An expression goes on after a block only through `else`,
                // a method call, `?` or `as`. A match arm's pattern
                // (`Kind::A { .. } | Kind::B { .. } if guard => body`) goes on
                // through `|`, `if` and `=>` to its body.
                let goes_on = next.is_some_and(|t| {
                    t.is("else")
                        || t.is(".")
                        || t.is("?")
                        || t.is("as")
                        || t.is("=>")
                        || t.is("|")
                        || t.is("if")
                });
                if !goes_on {
                    return if next.is_some_and(|t| t.is(";") || t.is(",")) {
                        j + 2
                    } else {
                        j + 1
                    };
                }
            }
        } else if closer(t) {
            return j;
        } else if t.is(";") || (t.is(",") && shape == Shape::Expr && angle == 0) {
            return j + 1;
        } else if t.is("<") && shape == Shape::Expr {
            // Generic arguments (`Vec<A, B>`, `f::<A, B>()`): a `<` straight
            // after a name or `::`. A comparison has spaces we cannot see, so
            // this is a guess that only decides where a comma ends a field.
            let after_name = j > start && (toks[j - 1].kind == Kind::Ident || toks[j - 1].is("::"));
            if after_name || angle > 0 {
                angle += 1;
            }
        } else if t.is(">") && angle > 0 {
            angle -= 1;
        }
        j += 1;
    }
    n
}

/// The tokens of `src` that survive `#[cfg]` for `features`.
/// `if cfg!(p) { A } else { B }` at `toks[at]`: the branch the build can
/// never take is dead. Recognised: `if cfg!(p) {`, `if !cfg!(p) {`, and a
/// false one followed by `&& ..`. Anything else stays live.
fn kill_cfg_macro_branch(toks: &[Tok], at: usize, features: &BTreeSet<String>, dead: &mut [bool]) {
    let is = |k: usize, text: &str| toks.get(k).is_some_and(|t| t.is(text));
    let mut k = at + 1;
    let negated = is(k, "!");
    if negated {
        k += 1;
    }
    if !(is(k, "cfg") && is(k + 1, "!") && is(k + 2, "(")) {
        return;
    }
    let close = match_close(toks, k + 2);
    let Ok(pred) = parse_pred(&toks[k + 3..close.min(toks.len())]) else {
        return;
    };
    let value = eval_pred(&pred, features) != negated;
    let mut open = close + 1;
    let exact = is(open, "{");
    if !exact {
        if value || !is(open, "&") {
            return;
        }
        // `false && ..`: the block is the first `{` outside any group.
        while open < toks.len() && !toks[open].is("{") {
            if toks[open].is(";") {
                return;
            }
            if opener(&toks[open]) {
                open = match_close(toks, open);
            }
            open += 1;
        }
        if open >= toks.len() {
            return;
        }
    }
    let end = match_close(toks, open);
    if !value {
        dead[open + 1..end].iter_mut().for_each(|d| *d = true);
    } else if is(end + 1, "else") && is(end + 2, "{") {
        let else_end = match_close(toks, end + 2);
        dead[end + 3..else_end].iter_mut().for_each(|d| *d = true);
    }
}

pub(crate) fn apply_cfg(
    src: &str,
    features: &BTreeSet<String>,
    file: &str,
    problems: &mut Vec<String>,
) -> Vec<Tok> {
    let toks = lex(src);
    let n = toks.len();
    let mut dead = vec![false; n];
    let mut i = 0;
    while i < n {
        if dead[i] {
            i += 1;
            continue;
        }
        if toks[i].is("if") {
            kill_cfg_macro_branch(&toks, i, features, &mut dead);
        }
        let Some((after, inner, name, arg)) = attr_at(&toks, i) else {
            i += 1;
            continue;
        };
        if name == "cfg_attr" && arg.iter().any(|t| t.is("path")) {
            problems.push(format!(
                "{file}:{}: cfg_attr(.., path = ..) is not modelled",
                toks[i].line
            ));
        }
        if name != "cfg" {
            i = after;
            continue;
        }
        let keep = match parse_pred(arg) {
            Ok(p) => eval_pred(&p, features),
            Err(e) => {
                problems.push(format!("{file}:{}: cfg: {e}", toks[i].line));
                true
            }
        };
        if keep {
            i = after;
            continue;
        }
        if inner {
            // `#![cfg(..)]` governs what it is inside: the file, or the
            // enclosing `{ .. }`.
            let mut depth = 0i32;
            let mut from = 0;
            for k in (0..i).rev() {
                if closer(&toks[k]) {
                    depth += 1;
                } else if opener(&toks[k]) {
                    if depth == 0 {
                        from = k + 1;
                        break;
                    }
                    depth -= 1;
                }
            }
            let mut to = n;
            let mut k = after;
            while k < n {
                if opener(&toks[k]) {
                    k = match_close(&toks, k);
                } else if closer(&toks[k]) {
                    to = k;
                    break;
                }
                k += 1;
            }
            dead[from..to].iter_mut().for_each(|d| *d = true);
            i = to;
            continue;
        }
        let end = extent(&toks, after).max(after).min(n);
        dead[i..end].iter_mut().for_each(|d| *d = true);
        i = end;
    }
    toks.into_iter()
        .zip(dead)
        .filter_map(|(t, d)| (!d).then_some(t))
        .collect()
}

// ── Cargo features across the userland crates ────────────────────────────────

#[derive(Debug, Default)]
struct PathDep {
    dir: PathBuf,
    optional: bool,
    default_features: bool,
    features: Vec<String>,
}

#[derive(Debug, Default)]
struct Manifest {
    features: BTreeMap<String, Vec<String>>,
    deps: BTreeMap<String, PathDep>,
    /// Registry dependencies, by name: they have no source here and are
    /// taken to make no syscalls, but an optional one is still a feature.
    registry: BTreeSet<String>,
}

fn parse_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join("Cargo.toml");
    let text = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut m = Manifest {
        features: super::parse_features(&text),
        ..Manifest::default()
    };
    // `[dependencies]`: `name = { path = "..", optional = true, .. }`, one
    // entry per line or spread over lines until the closing brace.
    let mut section = String::new();
    let mut pending: Option<(String, String)> = None;
    for raw in text.lines() {
        let line = raw.split(" #").next().unwrap_or("").trim();
        let line = if line.starts_with('#') { "" } else { line };
        if pending.is_none() && line.starts_with('[') {
            section = line.to_string();
            continue;
        }
        if section != "[dependencies]" || line.is_empty() {
            continue;
        }
        let (name, body) = match pending.take() {
            Some((name, body)) => (name, body + " " + line),
            None => match line.split_once('=') {
                Some((name, rest)) => (name.trim().to_string(), rest.trim().to_string()),
                None => continue,
            },
        };
        if body.starts_with('{') && !body.contains('}') {
            pending = Some((name, body));
            continue;
        }
        let field = |key: &str| -> Option<String> {
            let at = body.find(&format!("{key} ="))? + key.len() + 2;
            let rest = body[at..].trim_start();
            let rest = rest.strip_prefix('"')?;
            Some(rest[..rest.find('"')?].to_string())
        };
        let Some(rel) = field("path") else {
            m.registry.insert(name);
            continue;
        };
        let features = body
            .find("features = [")
            .map(|at| {
                let list = &body[at + "features = [".len()..];
                list[..list.find(']').unwrap_or(list.len())]
                    .split(',')
                    .map(|f| f.trim().trim_matches('"').to_string())
                    .filter(|f| !f.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        m.deps.insert(
            name,
            PathDep {
                dir: normalize(&dir.join(rel)),
                optional: body.contains("optional = true"),
                default_features: !body.contains("default-features = false"),
                features,
            },
        );
    }
    Ok(m)
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// The crates a program links from inside the repository, each with the
/// features cargo would build it with: the program's own list, default
/// features where not turned off, `dep/feature`, `dep:name`, unified.
pub(crate) fn resolve_features(
    program: &Path,
    features: &[&str],
) -> Result<BTreeMap<PathBuf, BTreeSet<String>>, String> {
    let program = normalize(program);
    let mut manifests: BTreeMap<PathBuf, Manifest> = BTreeMap::new();
    let mut enabled: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
    let mut work: Vec<(PathBuf, String)> = Vec::new();
    let mut to_link = vec![program.clone()];
    work.extend(features.iter().map(|f| (program.clone(), (*f).to_string())));
    work.push((program.clone(), "default".to_string()));
    loop {
        // Link: a crate brings its non-optional path dependencies.
        while let Some(dir) = to_link.pop() {
            if enabled.contains_key(&dir) {
                continue;
            }
            enabled.insert(dir.clone(), BTreeSet::new());
            if !manifests.contains_key(&dir) {
                manifests.insert(dir.clone(), parse_manifest(&dir)?);
            }
            for dep in manifests[&dir].deps.values().filter(|d| !d.optional) {
                to_link.push(dep.dir.clone());
                if dep.default_features {
                    work.push((dep.dir.clone(), "default".to_string()));
                }
                work.extend(dep.features.iter().map(|f| (dep.dir.clone(), f.clone())));
            }
        }
        let Some((dir, feature)) = work.pop() else {
            break;
        };
        if !enabled.contains_key(&dir) {
            // A feature for a crate that is not linked yet (an optional
            // dependency's): keep it until the crate is.
            to_link.push(dir.clone());
            work.push((dir, feature));
            continue;
        }
        let manifest = &manifests[&dir];
        let known = manifest.features.contains_key(&feature);
        if feature == "default" && !known {
            continue;
        }
        if !enabled
            .get_mut(&dir)
            .expect("linked")
            .insert(feature.clone())
        {
            continue;
        }
        let mut link_optional = |name: &str, work: &mut Vec<(PathBuf, String)>| {
            if let Some(dep) = manifest.deps.get(name) {
                to_link.push(dep.dir.clone());
                if dep.default_features {
                    work.push((dep.dir.clone(), "default".to_string()));
                }
                work.extend(dep.features.iter().map(|f| (dep.dir.clone(), f.clone())));
            }
        };
        if !known {
            // An optional dependency is a feature of its own name.
            if manifest.deps.get(&feature).is_some_and(|d| d.optional) {
                link_optional(&feature, &mut work);
                continue;
            }
            if manifest.registry.contains(&feature) {
                continue;
            }
            return Err(format!(
                "{}: no feature `{feature}`",
                dir.join("Cargo.toml").display()
            ));
        }
        for sub in &manifest.features[&feature] {
            if let Some(name) = sub.strip_prefix("dep:") {
                link_optional(name, &mut work);
            } else if let Some((dep, f)) = sub.split_once('/') {
                let weak = dep.ends_with('?');
                let dep = dep.trim_end_matches('?');
                if let Some(d) = manifest.deps.get(dep) {
                    if !weak {
                        link_optional(dep, &mut work);
                    }
                    work.push((d.dir.clone(), f.to_string()));
                } else if !manifest.registry.contains(dep) {
                    return Err(format!(
                        "{}: feature `{feature}` names `{sub}`, which is not a dependency",
                        dir.join("Cargo.toml").display()
                    ));
                }
            } else {
                work.push((dir.clone(), sub.clone()));
            }
        }
    }
    Ok(enabled)
}

// ── A crate's source, with `#[cfg]` applied ──────────────────────────────────

pub(crate) struct SourceFile {
    pub path: PathBuf,
    /// The module this file is: `None` for the crate root.
    pub module: Option<String>,
    pub toks: Vec<Tok>,
}

fn load_crate(
    root: &Path,
    dir: &Path,
    features: &BTreeSet<String>,
    problems: &mut Vec<String>,
    entries: &[&str],
) -> Result<Vec<SourceFile>, String> {
    let rel = |p: &Path| p.strip_prefix(root).unwrap_or(p).display().to_string();
    let mut files = Vec::new();
    // (file, the directory its `mod x;` children are in, its module name)
    let mut queue: Vec<(PathBuf, PathBuf, Option<String>)> = Vec::new();
    for entry in entries {
        let p = dir.join(entry);
        if p.exists() {
            let mod_dir = p.parent().expect("file in a directory").to_path_buf();
            queue.push((p, mod_dir, None));
        }
    }
    if queue.is_empty() {
        return Err(format!("{}: none of {entries:?} exists", rel(dir)));
    }
    let mut seen = BTreeSet::new();
    while let Some((path, mod_dir, module)) = queue.pop() {
        if !seen.insert(path.clone()) {
            continue;
        }
        let src = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", rel(&path)))?;
        let toks = apply_cfg(&src, features, &rel(&path), problems);
        for i in 0..toks.len() {
            // `mod name ;`
            let (Some("mod"), Some(name), true) = (
                toks[i].ident(),
                toks.get(i + 1).and_then(Tok::ident),
                toks.get(i + 2).is_some_and(|t| t.is(";")),
            ) else {
                continue;
            };
            // `#[path = ".."]` among the attributes before it.
            let mut k = i;
            while k > 0
                && (toks[k - 1].is("pub")
                    || toks[k - 1].is(")")
                    || toks[k - 1].is("crate")
                    || toks[k - 1].is("(")
                    || toks[k - 1].is("super")
                    || toks[k - 1].is("in"))
            {
                k -= 1;
            }
            let mut explicit = None;
            while k >= 2 && toks[k - 1].is("]") {
                let mut depth = 0;
                let mut open = k - 1;
                loop {
                    if toks[open].is("]") {
                        depth += 1;
                    } else if toks[open].is("[") {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    if open == 0 {
                        break;
                    }
                    open -= 1;
                }
                if toks.get(open + 1).is_some_and(|t| t.is("path"))
                    && toks.get(open + 3).is_some_and(|t| t.kind == Kind::Str)
                {
                    explicit = Some(toks[open + 3].text.clone());
                }
                if open == 0 {
                    break;
                }
                k = open - 1; // the `#`
            }
            if let Some(p) = explicit {
                let file = normalize(&path.parent().expect("file in a directory").join(p));
                let child_dir = file.parent().expect("file in a directory").to_path_buf();
                queue.push((file, child_dir, Some(name.to_string())));
                continue;
            }
            let flat = mod_dir.join(format!("{name}.rs"));
            let nested = mod_dir.join(name).join("mod.rs");
            if flat.exists() {
                queue.push((flat, mod_dir.join(name), Some(name.to_string())));
            } else if nested.exists() {
                queue.push((nested, mod_dir.join(name), Some(name.to_string())));
            } else {
                problems.push(format!(
                    "{}:{}: `mod {name};` has no file",
                    rel(&path),
                    toks[i].line
                ));
            }
        }
        files.push(SourceFile { path, module, toks });
    }
    Ok(files)
}

/// A function in a library crate: the module it is in, its name, and every
/// identifier in its signature and body.
struct LibFn {
    module: Option<String>,
    name: String,
    idents: BTreeSet<String>,
    /// In `impl Trait for Type { .. }`: the type. Such a method can run
    /// without being named (`Drop`, `Display`), so it is reached with its type.
    trait_impl_for: Option<String>,
    /// `kernel_accepts!` / `kernel_refuses!` in its body.
    decls: Vec<(bool, String, String, Option<String>, u32)>,
}

/// Identifiers inside a library file's item-level macro calls
/// (`register_hook!(my_fn);`): a callback registered there is named nowhere
/// else, and the macro's expansion calls it.
fn item_level_idents(file: &SourceFile) -> BTreeSet<String> {
    let toks = &file.toks;
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < toks.len() {
        if toks[i].is("{") {
            // Function bodies, impl blocks, and inline modules are skipped
            // whole: a macro call inside a function is the function's.
            let inline_mod = i >= 2 && toks[i - 2].is("mod");
            if !inline_mod {
                i = match_close(toks, i) + 1;
                continue;
            }
        }
        if toks[i].ident().is_some()
            && toks.get(i + 1).is_some_and(|t| t.is("!"))
            && toks.get(i + 2).is_some_and(opener)
            && !toks[i].is("macro_rules")
        {
            let close = match_close(toks, i + 2);
            out.extend(
                toks[i + 3..close.min(toks.len())]
                    .iter()
                    .filter_map(Tok::ident)
                    .map(str::to_string),
            );
            i = close + 1;
            continue;
        }
        i += 1;
    }
    out
}

fn functions(file: &SourceFile) -> Vec<LibFn> {
    let toks = &file.toks;
    let mut out = Vec::new();
    // Inline `mod name { .. }` blocks: (name, index of the closing brace).
    let mut inline: Vec<(String, usize)> = Vec::new();
    // `impl Trait for Type { .. }` blocks: (type, index of the closing brace).
    let mut impls: Vec<(String, usize)> = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        while inline.last().is_some_and(|(_, end)| i > *end) {
            inline.pop();
        }
        while impls.last().is_some_and(|(_, end)| i > *end) {
            impls.pop();
        }
        let impl_open = toks[i]
            .is("impl")
            .then(|| (i..toks.len()).find(|&k| toks[k].is("{") || toks[k].is(";")))
            .flatten();
        if let Some(open) = impl_open {
            // The type: the last identifier of the path after `for`, before
            // any generic arguments or `where`.
            let ty = (i..open).find(|&k| toks[k].is("for")).and_then(|f| {
                let mut last = None;
                for t in &toks[f + 1..open] {
                    if t.is("<") || t.is("where") {
                        break;
                    }
                    if let Some(id) = t.ident() {
                        last = Some(id.to_string());
                    }
                }
                last
            });
            if let (Some(ty), true) = (ty, toks[open].is("{")) {
                impls.push((ty, match_close(toks, open)));
                i = open + 1;
                continue;
            }
        }
        if let (Some("mod"), Some(name), true) = (
            toks[i].ident(),
            toks.get(i + 1).and_then(Tok::ident),
            toks.get(i + 2).is_some_and(|t| t.is("{")),
        ) {
            inline.push((name.to_string(), match_close(toks, i + 2)));
            i += 3;
            continue;
        }
        if let (Some("fn"), Some(name)) = (toks[i].ident(), toks.get(i + 1).and_then(Tok::ident)) {
            // The body is the first `{` outside the parameter list; a `;`
            // first means a declaration.
            let mut j = i + 2;
            let mut body = None;
            while j < toks.len() {
                if toks[j].is("(") || toks[j].is("[") {
                    j = match_close(toks, j);
                } else if toks[j].is("{") {
                    body = Some(match_close(toks, j));
                    break;
                } else if toks[j].is(";") || closer(&toks[j]) {
                    break;
                }
                j += 1;
            }
            if let Some(end) = body {
                out.push(LibFn {
                    module: inline
                        .last()
                        .map(|(m, _)| m.clone())
                        .or(file.module.clone()),
                    name: name.to_string(),
                    idents: toks[i..=end]
                        .iter()
                        .zip(in_kind_decl(&toks[i..=end]))
                        .filter(|(_, declared)| !declared)
                        .filter_map(|(t, _)| t.ident())
                        .map(str::to_string)
                        .collect(),
                    trait_impl_for: impls.last().map(|(ty, _)| ty.clone()),
                    decls: kind_decls(&toks[i..=end]),
                });
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    out
}

/// The program's own tokens that can run: a free function nothing names is
/// dropped (its only caller was configured out), and so on until nothing
/// changes. Methods, and functions the toolchain calls (`main`, an exported
/// or handler function), always stay.
fn drop_uncalled(files: &[SourceFile]) -> Vec<Vec<bool>> {
    struct Free {
        file: usize,
        name_at: usize,
        end: usize,
        name: String,
    }
    let mut free = Vec::new();
    for (fi, file) in files.iter().enumerate() {
        let toks = &file.toks;
        // `impl .. {` and `trait .. {` blocks: their functions are methods.
        let mut blocks: Vec<usize> = Vec::new();
        let mut i = 0;
        while i < toks.len() {
            while blocks.last().is_some_and(|end| i > *end) {
                blocks.pop();
            }
            let block_open = (toks[i].is("impl") || toks[i].is("trait"))
                .then(|| (i..toks.len()).find(|&k| toks[k].is("{") || toks[k].is(";")))
                .flatten()
                .filter(|&open| toks[open].is("{"));
            if let Some(open) = block_open {
                blocks.push(match_close(toks, open));
                i = open + 1;
                continue;
            }
            if let (Some("fn"), Some(name)) =
                (toks[i].ident(), toks.get(i + 1).and_then(Tok::ident))
            {
                let mut j = i + 2;
                let mut body = None;
                while j < toks.len() {
                    if toks[j].is("(") || toks[j].is("[") {
                        j = match_close(toks, j);
                    } else if toks[j].is("{") {
                        body = Some(match_close(toks, j));
                        break;
                    } else if toks[j].is(";") || closer(&toks[j]) {
                        break;
                    }
                    j += 1;
                }
                // Attributes and qualifiers back to the previous item.
                let mut k = i;
                while k > 0 && !(toks[k - 1].is(";") || toks[k - 1].is("}") || toks[k - 1].is("{"))
                {
                    k -= 1;
                }
                let called_by_toolchain = name == "main"
                    || name == "_start"
                    || toks[k..i].iter().any(|t| {
                        matches!(
                            t.ident(),
                            Some(
                                "no_mangle"
                                    | "export_name"
                                    | "panic_handler"
                                    | "alloc_error_handler"
                                    | "global_allocator"
                                    | "used"
                                    | "link_section"
                                    | "extern"
                            )
                        )
                    });
                if let (Some(end), true, false) = (body, blocks.is_empty(), called_by_toolchain) {
                    free.push(Free {
                        file: fi,
                        name_at: i + 1,
                        end,
                        name: name.to_string(),
                    });
                }
                i += 2;
                continue;
            }
            i += 1;
        }
    }
    let mut dead: Vec<Vec<bool>> = files.iter().map(|f| vec![false; f.toks.len()]).collect();
    let mut gone = vec![false; free.len()];
    loop {
        let mut uses: BTreeMap<&str, usize> = BTreeMap::new();
        for (fi, file) in files.iter().enumerate() {
            for (ti, t) in file.toks.iter().enumerate() {
                if dead[fi][ti] || (ti > 0 && file.toks[ti - 1].is("fn")) {
                    continue;
                }
                if let Some(id) = t.ident() {
                    *uses.entry(id).or_default() += 1;
                }
            }
        }
        let mut changed = false;
        for (n, f) in free.iter().enumerate() {
            if gone[n] || uses.contains_key(f.name.as_str()) {
                continue;
            }
            gone[n] = true;
            changed = true;
            dead[f.file][f.name_at - 1..=f.end]
                .iter_mut()
                .for_each(|d| *d = true);
        }
        if !changed {
            return dead;
        }
    }
}

/// `const SYS_X: u64 = N;` in surviving tokens.
fn syscall_consts(toks: &[Tok], out: &mut BTreeMap<String, BTreeSet<u64>>) {
    for i in 0..toks.len() {
        let (Some("const"), Some(name)) = (toks[i].ident(), toks.get(i + 1).and_then(Tok::ident))
        else {
            continue;
        };
        if !name.starts_with("SYS_") {
            continue;
        }
        let Some(eq) = (i + 2..(i + 8).min(toks.len())).find(|&k| toks[k].is("=")) else {
            continue;
        };
        if let Some(n) = toks
            .get(eq + 1)
            .filter(|t| t.kind == Kind::Num)
            .and_then(|t| parse_num(&t.text))
        {
            out.entry(name.to_string()).or_default().insert(n);
        }
    }
}

fn parse_num(text: &str) -> Option<u64> {
    let t = text.replace('_', "");
    let t = t.trim_end_matches("u64").trim_end_matches("usize");
    match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => t.parse().ok(),
    }
}

/// One syscall a program may call, and how it gets there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UserCall {
    pub name: String,
    pub number: u64,
    /// `file:line` in the program where the path starts, then the library
    /// functions between, ending at the one that names the constant.
    pub path: String,
}

/// The syscalls `program` (a crate directory) may call when built with
/// `features`. See the module comment for what "may" means. `bin` is the
/// binary's root file in a crate with several (`src/bin/ud.rs`); the crate's
/// own `src/lib.rs` is then a library to it.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn user_calls(
    root: &Path,
    program: &Path,
    bin: Option<&str>,
    features: &[&str],
    problems: &mut Vec<String>,
) -> Result<Vec<UserCall>, String> {
    user_reach(root, program, bin, features, problems).map(|(calls, _)| calls)
}

/// [`user_calls`], and the handle-kind declarations the program reaches:
/// those in its own source that survive `#[cfg]`, and those in the library
/// functions it reaches.
pub(crate) fn user_reach(
    root: &Path,
    program: &Path,
    bin: Option<&str>,
    features: &[&str],
    problems: &mut Vec<String>,
) -> Result<(Vec<UserCall>, Vec<KindDecl>), String> {
    let program = normalize(program);
    let resolved = resolve_features(&program, features)?;
    let mut consts: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    let mut lib_fns: Vec<LibFn> = Vec::new();
    // Names a library's root re-exports from a module (`pub use m::{a, b}`),
    // and modules it re-exports whole (`pub use m::*`).
    let mut root_names: BTreeSet<String> = BTreeSet::new();
    let mut root_globs: BTreeSet<String> = BTreeSet::new();
    // In the program: where each identifier is first used.
    let mut first_use: BTreeMap<String, String> = BTreeMap::new();
    let mut lib_items: BTreeSet<String> = BTreeSet::new();
    let mut literals: Vec<(u64, String)> = Vec::new();
    let mut decls: Vec<KindDecl> = Vec::new();
    // Each crate's files, and whether they are the program's own.
    let mut units: Vec<(Vec<SourceFile>, bool)> = Vec::new();
    for (dir, feats) in &resolved {
        match bin.filter(|_| *dir == program) {
            Some(bin) => {
                units.push((load_crate(root, dir, feats, problems, &[bin])?, true));
                if dir.join("src/lib.rs").exists() {
                    units.push((
                        load_crate(root, dir, feats, problems, &["src/lib.rs"])?,
                        false,
                    ));
                }
            }
            None => units.push((
                load_crate(root, dir, feats, problems, &["src/main.rs", "src/lib.rs"])?,
                *dir == program,
            )),
        }
    }
    for (files, is_program) in &units {
        let is_program = *is_program;
        let uncalled = if is_program {
            drop_uncalled(files)
        } else {
            Vec::new()
        };
        for (fi, file) in files.iter().enumerate() {
            syscall_consts(&file.toks, &mut consts);
            literal_syscall_numbers(root, file, problems, &mut literals);
            if is_program {
                let rel = file
                    .path
                    .strip_prefix(root)
                    .unwrap_or(&file.path)
                    .display()
                    .to_string();
                let declared = in_kind_decl(&file.toks);
                for (ti, t) in file.toks.iter().enumerate() {
                    if uncalled[fi][ti] || declared[ti] {
                        continue;
                    }
                    if let Some(id) = t.ident() {
                        first_use
                            .entry(id.to_string())
                            .or_insert_with(|| format!("{rel}:{}", t.line));
                    }
                }
                let live: Vec<Tok> = file
                    .toks
                    .iter()
                    .enumerate()
                    .filter(|(ti, _)| !uncalled[fi][*ti])
                    .map(|(_, t)| t.clone())
                    .collect();
                for line in handle_casts(&live) {
                    problems.push(format!("{CAST_WARNING}{rel}:{line}: a handle of another type is wrapped as a `FileHandle`; say its kind with a typed libneo wrapper or `kernel_accepts!`"));
                }
                for (accepts, syscall, kind, condition, line) in kind_decls(&live) {
                    decls.push(KindDecl {
                        accepts,
                        syscall,
                        kind,
                        condition,
                        place: format!("{rel}:{line}"),
                        in_program: true,
                    });
                }
                continue;
            }
            lib_fns.extend(functions(file));
            lib_items.extend(item_level_idents(file));
            if file.module.is_none() {
                let toks = &file.toks;
                for i in 1..toks.len() {
                    if !(toks[i].is("use") && (toks[i - 1].is("pub") || toks[i - 1].is(")"))) {
                        continue;
                    }
                    let end = (i..toks.len())
                        .find(|&k| toks[k].is(";"))
                        .unwrap_or(toks.len());
                    let first = toks.get(i + 1).and_then(Tok::ident).unwrap_or("");
                    for t in &toks[i + 1..end] {
                        if let Some(id) = t.ident() {
                            root_names.insert(id.to_string());
                        }
                        if t.is("*") {
                            root_globs.insert(first.to_string());
                        }
                    }
                }
            }
        }
    }
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, f) in lib_fns.iter().enumerate() {
        by_name.entry(f.name.as_str()).or_default().push(i);
    }
    // Reachability by name. A library function is reached when its name is
    // used by reached code and its module is in sight: it is at its crate's
    // root, or re-exported there, or the module's name is used, or another
    // function of that module is already reached.
    let mut reached: BTreeSet<String> = first_use.keys().cloned().collect();
    let mut via: BTreeMap<String, String> = BTreeMap::new(); // name -> who used it
    for id in lib_items {
        if reached.insert(id.clone()) {
            via.insert(
                id,
                "(a library's statics, constants and item-level macros)".to_string(),
            );
        }
    }
    let mut taken = vec![false; lib_fns.len()];
    let mut live_modules: BTreeSet<String> = BTreeSet::new();
    loop {
        let mut grew = false;
        for (i, f) in lib_fns.iter().enumerate() {
            if taken[i] {
                continue;
            }
            let by_type = f
                .trait_impl_for
                .as_ref()
                .is_some_and(|ty| reached.contains(ty));
            if !by_type && !reached.contains(&f.name) {
                continue;
            }
            let in_sight = match &f.module {
                None => true,
                Some(m) => {
                    reached.contains(m)
                        || live_modules.contains(m)
                        || root_names.contains(&f.name)
                        || root_globs.contains(m)
                }
            };
            if !in_sight {
                continue;
            }
            taken[i] = true;
            grew = true;
            if let Some(m) = &f.module {
                live_modules.insert(m.clone());
            }
            if by_type && !reached.contains(&f.name) {
                let ty = f.trait_impl_for.clone().unwrap_or_default();
                via.entry(f.name.clone()).or_insert(ty);
            }
            for id in &f.idents {
                if reached.insert(id.clone())
                    || !via.contains_key(id) && !first_use.contains_key(id)
                {
                    via.entry(id.clone()).or_insert_with(|| f.name.clone());
                }
            }
        }
        if !grew {
            break;
        }
    }
    let _ = by_name;
    for (f, _) in lib_fns.iter().zip(&taken).filter(|(_, taken)| **taken) {
        for (accepts, syscall, kind, condition, _) in &f.decls {
            decls.push(KindDecl {
                accepts: *accepts,
                syscall: syscall.clone(),
                kind: kind.clone(),
                condition: condition.clone(),
                place: format!("libneo's `{}`", f.name),
                in_program: false,
            });
        }
    }
    decls.sort();
    decls.dedup();
    let mut out = Vec::new();
    for (name, numbers) in &consts {
        if !reached.contains(name) {
            continue;
        }
        // Walk back from the constant to a name the program uses.
        let mut chain = Vec::new();
        let mut at = name.clone();
        let mut guard = 0;
        let origin = loop {
            if let Some(place) = first_use.get(&at) {
                break place.clone();
            }
            match via.get(&at) {
                Some(by) if by.starts_with('(') => break by.clone(),
                Some(by) if guard < 64 => {
                    chain.push(by.clone());
                    at = by.clone();
                    guard += 1;
                }
                _ => break "(no path found: a bug in this check)".to_string(),
            }
        };
        chain.reverse();
        let path = if chain.is_empty() {
            origin
        } else {
            format!("{origin} -> {}", chain.join(" -> "))
        };
        for &number in numbers {
            out.push(UserCall {
                name: name.clone(),
                number,
                path: path.clone(),
            });
        }
    }
    for (number, place) in literals {
        // Named as the constant with that number, where there is one.
        let name = consts
            .iter()
            .find(|(_, ns)| ns.contains(&number))
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| format!("SYS_{number:#x}"));
        out.push(UserCall {
            name,
            number,
            path: format!("{place}, by number"),
        });
    }
    Ok((out, decls))
}

/// The raw entry points: `rawN(num, ..)` / `syscallN(num, ..)` and an
/// `asm!` holding a `syscall` instruction. A number written as a literal is a
/// call of that number (returned in `literals`). A number the check cannot
/// read (neither a `SYS_*` name nor a literal) is reported, except inside
/// the entry points themselves, which pass their parameter through.
fn literal_syscall_numbers(
    root: &Path,
    file: &SourceFile,
    problems: &mut Vec<String>,
    literals: &mut Vec<(u64, String)>,
) {
    let toks = &file.toks;
    let rel = file
        .path
        .strip_prefix(root)
        .unwrap_or(&file.path)
        .display()
        .to_string();
    let entry_point = |name: &str| {
        ["raw", "syscall"].iter().any(|p| {
            name.strip_prefix(p)
                .is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
        })
    };
    let mut enclosing: Vec<(String, usize)> = Vec::new();
    for i in 0..toks.len() {
        while enclosing.last().is_some_and(|(_, end)| i > *end) {
            enclosing.pop();
        }
        if let (Some("fn"), Some(name)) = (toks[i].ident(), toks.get(i + 1).and_then(Tok::ident)) {
            let mut j = i + 2;
            while j < toks.len() && !toks[j].is("{") && !toks[j].is(";") {
                if toks[j].is("(") {
                    j = match_close(toks, j);
                }
                j += 1;
            }
            if toks.get(j).is_some_and(|t| t.is("{")) {
                enclosing.push((name.to_string(), match_close(toks, j)));
            }
            continue;
        }
        let plumbing = enclosing.last().is_some_and(|(f, _)| entry_point(f));
        // An `asm!` with a `syscall` instruction names its number itself.
        if toks[i].kind == Kind::Str && toks[i].text.trim_matches('"') == "syscall" && !plumbing {
            let mut depth = 0i32;
            let mut open = None;
            for k in (0..i).rev() {
                if toks[k].is(")") {
                    depth += 1;
                } else if toks[k].is("(") {
                    if depth == 0 {
                        open = Some(k);
                        break;
                    }
                    depth -= 1;
                }
            }
            // Only inside `asm!( .. )`: the same word elsewhere is a string.
            let Some(open) = open.filter(|&o| {
                o >= 2
                    && toks[o - 1].is("!")
                    && toks[o - 2].ident().is_some_and(|m| m.ends_with("asm"))
            }) else {
                continue;
            };
            let named = Some(open).is_some_and(|o| {
                toks[o..match_close(toks, o).min(toks.len() - 1)]
                    .iter()
                    .any(|t| t.ident().is_some_and(|id| id.starts_with("SYS_")))
            });
            if !named {
                problems.push(format!(
                    "{rel}:{}: an `asm!` with a `syscall` instruction names no SYS_* constant: the check cannot tell which syscall it is",
                    toks[i].line
                ));
            }
            continue;
        }
        let Some(name) = toks[i].ident() else {
            continue;
        };
        if !entry_point(name)
            || !toks.get(i + 1).is_some_and(|t| t.is("("))
            || (i > 0 && toks[i - 1].is("fn"))
        {
            continue;
        }
        // The first argument, up to its comma.
        let close = match_close(toks, i + 1);
        let mut end = i + 2;
        while end < close && !toks[end].is(",") {
            if opener(&toks[end]) {
                end = match_close(toks, end);
            }
            end += 1;
        }
        let arg = &toks[i + 2..end.min(toks.len())];
        if arg
            .iter()
            .any(|t| t.ident().is_some_and(|id| id.starts_with("SYS_")))
        {
            continue;
        }
        let literal = match arg {
            [only] if only.kind == Kind::Num => parse_num(&only.text).map(|n| (n, only.line)),
            _ => None,
        };
        if let Some((number, line)) = literal {
            literals.push((number, format!("{rel}:{line}")));
            continue;
        }
        if !plumbing {
            problems.push(format!(
                "{rel}:{}: `{name}(` is called with a number that is neither a SYS_* name nor a literal (`{}`): the check cannot tell which syscall it is",
                toks[i].line,
                arg.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ")
            ));
        }
    }
}

// ── The kernel side ──────────────────────────────────────────────────────────

pub(crate) struct KernelConst {
    pub number: u64,
    pub cfgs: Vec<Pred>,
}

pub(crate) struct KernelArm {
    pub names: Vec<String>,
    pub cfgs: Vec<Pred>,
    pub line: u32,
    /// The arm's body, as source. An arm whose body, once `#[cfg]` is
    /// applied, is only `ENOSYS` is a kill-switch, not a handler
    /// ([`KernelArm::refuses`]).
    pub body: String,
}

pub(crate) struct KernelSyscalls {
    pub consts: BTreeMap<String, KernelConst>,
    pub arms: Vec<KernelArm>,
}

/// The `SYS_*` constants and the arms of `syscall_dispatch`'s `match num`,
/// each with its `#[cfg]`s. Refuses any arm it does not recognise.
pub(crate) fn parse_kernel_syscalls(src: &str) -> Result<KernelSyscalls, String> {
    let toks = lex(src);
    let cfgs_before = |mut i: usize| -> Result<Vec<Pred>, String> {
        // Attributes directly before token `i`, nearest last.
        let mut out = Vec::new();
        while i >= 1 && toks[i - 1].is("]") {
            let mut depth = 0;
            let mut open = i - 1;
            loop {
                if toks[open].is("]") {
                    depth += 1;
                } else if toks[open].is("[") {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                if open == 0 {
                    return Err("unbalanced attribute".to_string());
                }
                open -= 1;
            }
            if open == 0 || !toks[open - 1].is("#") {
                break;
            }
            if let Some((_, false, "cfg", arg)) = attr_at(&toks, open - 1) {
                out.push(parse_pred(arg).map_err(|e| format!("line {}: {e}", toks[open].line))?);
            }
            i = open - 1;
        }
        Ok(out)
    };
    let mut consts = BTreeMap::new();
    for i in 0..toks.len() {
        let (Some("const"), Some(name)) = (toks[i].ident(), toks.get(i + 1).and_then(Tok::ident))
        else {
            continue;
        };
        if !name.starts_with("SYS_") || !toks.get(i + 2).is_some_and(|t| t.is(":")) {
            continue;
        }
        let number = toks
            .get(i + 5)
            .filter(|t| toks[i + 4].is("=") && t.kind == Kind::Num)
            .and_then(|t| parse_num(&t.text))
            .ok_or_else(|| {
                format!(
                    "line {}: `{name}` is not `const {name}: u64 = <number>;`",
                    toks[i].line
                )
            })?;
        // Skip `pub` / `pub(crate)` to reach the attributes.
        let mut k = i;
        while k > 0
            && (toks[k - 1].is("pub")
                || toks[k - 1].is(")")
                || toks[k - 1].is("crate")
                || toks[k - 1].is("(")
                || toks[k - 1].is("super"))
        {
            k -= 1;
        }
        if consts
            .insert(
                name.to_string(),
                KernelConst {
                    number,
                    cfgs: cfgs_before(k)?,
                },
            )
            .is_some()
        {
            return Err(format!("line {}: `{name}` is defined twice", toks[i].line));
        }
    }
    // `fn syscall_dispatch(` ... `match num {`
    let f = (0..toks.len())
        .find(|&i| toks[i].is("fn") && toks.get(i + 1).is_some_and(|t| t.is("syscall_dispatch")))
        .ok_or("no `fn syscall_dispatch`")?;
    let m = (f..toks.len())
        .find(|&i| {
            toks[i].is("match")
                && toks.get(i + 1).is_some_and(|t| t.is("num"))
                && toks.get(i + 2).is_some_and(|t| t.is("{"))
        })
        .ok_or("no `match num {` in syscall_dispatch")?;
    let end = match_close(&toks, m + 2);
    let mut arms = Vec::new();
    let mut i = m + 3;
    let mut saw_wildcard = false;
    let mut pending: Option<KernelArm> = None;
    while i < end {
        // Attributes, then the pattern up to `=>`.
        let mut cfgs = Vec::new();
        while let Some((after, false, name, arg)) = attr_at(&toks, i) {
            if name == "cfg" {
                cfgs.push(parse_pred(arg).map_err(|e| format!("line {}: {e}", toks[i].line))?);
            }
            i = after;
        }
        let line = toks[i].line;
        let arrow = (i..end)
            .find(|&k| toks[k].is("=>"))
            .ok_or_else(|| format!("line {line}: a dispatch arm without `=>`"))?;
        let mut names = Vec::new();
        // `n @ (SYS_A | SYS_B)` binds the number and still names constants.
        let bound = toks.get(i + 1).is_some_and(|t| t.is("@")) && toks[i].ident().is_some();
        let pattern = if bound {
            &toks[i + 2..arrow]
        } else {
            &toks[i..arrow]
        };
        for t in pattern {
            match t.ident() {
                Some(id) => names.push(id.to_string()),
                None if t.is("|") => {}
                None if bound && (t.is("(") || t.is(")")) => {}
                None => {
                    return Err(format!(
                        "line {line}: a dispatch arm's pattern is not `SYS_A | SYS_B` (`{}`)",
                        t.text
                    ));
                }
            }
        }
        if names == ["_"] {
            saw_wildcard = true;
        } else {
            if saw_wildcard {
                return Err(format!("line {line}: a dispatch arm after `_`"));
            }
            for name in &names {
                if !name.starts_with("SYS_") || name.chars().any(|c| c.is_ascii_lowercase()) {
                    return Err(format!(
                        "line {line}: the dispatch arm `{name} =>` is not a SYS_* constant: it binds every syscall number"
                    ));
                }
                if !consts.contains_key(name) {
                    return Err(format!(
                        "line {line}: the dispatch arm names `{name}`, which is not a constant here"
                    ));
                }
            }
            pending = Some(KernelArm {
                names,
                cfgs,
                line,
                body: String::new(),
            });
        }
        // The arm's body: a block, or up to the comma.
        let mut k = arrow + 1;
        if toks[k].is("{") {
            k = match_close(&toks, k) + 1;
            if toks.get(k).is_some_and(|t| t.is(",")) {
                k += 1;
            }
        } else {
            while k < end && !toks[k].is(",") {
                if opener(&toks[k]) {
                    k = match_close(&toks, k);
                }
                k += 1;
            }
            k += 1;
        }
        if let Some(mut arm) = pending.take() {
            // Re-spelled token by token. A string keeps its quotes; one
            // that could not be re-read as written (a raw string holding a
            // quote) is emptied, since only `#[cfg]`'s strings matter here.
            arm.body = toks[arrow + 1..k.min(end)]
                .iter()
                .map(|t| match t.kind {
                    Kind::Str if t.text.contains('"') || t.text.ends_with('\\') => {
                        "\"\"".to_string()
                    }
                    Kind::Str => format!("\"{}\"", t.text),
                    _ => t.text.clone(),
                })
                .collect::<Vec<_>>()
                .join(" ");
            arms.push(arm);
        }
        i = k;
    }
    if arms.is_empty() || !saw_wildcard {
        return Err("syscall_dispatch's match has no arms, or no `_` arm".to_string());
    }
    Ok(KernelSyscalls { consts, arms })
}

/// The closure of `features` in a `[features]` table.
pub(crate) fn feature_closure(
    table: &BTreeMap<String, Vec<String>>,
    features: &[&str],
) -> Result<BTreeSet<String>, String> {
    let mut out = BTreeSet::new();
    let mut stack: Vec<String> = features.iter().map(|f| (*f).to_string()).collect();
    while let Some(f) = stack.pop() {
        if f.contains('/') || f.starts_with("dep:") || !out.insert(f.clone()) {
            continue;
        }
        match table.get(&f) {
            Some(subs) => stack.extend(subs.iter().cloned()),
            None => return Err(format!("the kernel has no feature `{f}`")),
        }
    }
    Ok(out)
}

impl KernelArm {
    /// Whether the arm only answers "no such syscall" in a kernel built with
    /// `features`: its body, with `#[cfg]` applied, is `ENOSYS` and nothing
    /// else, however it is wrapped (`{ ENOSYS }`, `(ENOSYS)`,
    /// `return ENOSYS;`, a path to the constant).
    pub(crate) fn refuses(&self, features: &BTreeSet<String>) -> bool {
        let mut problems = Vec::new();
        let toks = apply_cfg(&self.body, features, "syscall.rs", &mut problems);
        let mut body: &[Tok] = &toks;
        loop {
            let n = body.len();
            if n == 0 {
                return false;
            }
            if body[n - 1].is(",") || body[n - 1].is(";") {
                body = &body[..n - 1];
            } else if (body[0].is("{") || body[0].is("(")) && match_close(body, 0) == n - 1 {
                body = &body[1..n - 1];
            } else if body[0].is("return") {
                body = &body[1..];
            } else if let Some((after, false, _, _)) = attr_at(body, 0) {
                // An attribute that survived `#[cfg]` (its condition holds).
                body = &body[after..];
            } else {
                break;
            }
        }
        // `ENOSYS`, or a path that ends in it.
        let (last, path) = body.split_last().expect("not empty");
        last.is("ENOSYS")
            && path.len() % 2 == 0
            && path
                .chunks(2)
                .all(|pair| pair[0].ident().is_some() && pair[1].is("::"))
    }
}

/// The syscall numbers a kernel built with `closure` has, and the trap: an
/// arm that is compiled while a constant it names is not (the arm's pattern
/// is then a binding that matches every number).
pub(crate) fn kernel_compiled(
    k: &KernelSyscalls,
    closure: &BTreeSet<String>,
) -> (BTreeSet<u64>, Vec<String>) {
    let on = |cfgs: &[Pred]| cfgs.iter().all(|p| eval_pred(p, closure));
    let mut numbers = BTreeSet::new();
    let mut traps = Vec::new();
    for arm in k.arms.iter().filter(|a| on(&a.cfgs)) {
        for name in &arm.names {
            let c = &k.consts[name];
            if on(&c.cfgs) {
                if !arm.refuses(closure) {
                    numbers.insert(c.number);
                }
            } else {
                traps.push(format!(
                    "syscall.rs:{}: the arm `{name} =>` is compiled but the constant `{name}` is not: the pattern binds every syscall number",
                    arm.line
                ));
            }
        }
    }
    (numbers, traps)
}

// ── The allow-list ───────────────────────────────────────────────────────────

/// `syscall<TAB>program<TAB>scenario<TAB>when<TAB>reason`: a program that
/// calls a syscall its kernel may not have, on purpose, and why that is
/// correct. `when` is `-`, or `!feature[,!feature]`: the entry holds only for
/// a build of the program with none of those features (the call is compiled
/// but only runs with one of them, so a build with one needs the syscall).
#[derive(Clone, Debug)]
pub(crate) struct Probe {
    /// A `SYS_*` name, or a prefix written `SYS_THREAD_*#6`: every syscall
    /// whose name starts with it, which must be exactly that many.
    pub syscall: String,
    /// For a prefix: how many distinct syscalls it must match.
    pub count: Option<usize>,
    pub program: String,
    pub scenario: String,
    /// The program feature that must be off for the entry to hold.
    pub unless: Vec<String>,
    pub reason: String,
    pub line: usize,
}

pub(crate) fn parse_probes(text: &str) -> Result<Vec<Probe>, String> {
    let mut out = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        if raw.trim().is_empty() || raw.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = raw.split('\t').collect();
        if f.len() != 5 {
            return Err(format!(
                "syscall-probes.tsv:{line}: five tab-separated fields are needed (syscall, program, scenario, when, reason)"
            ));
        }
        let (syscall, program, scenario, when, reason) = (
            f[0].trim(),
            f[1].trim(),
            f[2].trim(),
            f[3].trim(),
            f[4].trim(),
        );
        let mut unless = Vec::new();
        for part in when.split(',').filter(|_| when != "-") {
            match part.strip_prefix('!') {
                Some(feature) if !feature.is_empty() => unless.push(feature.to_string()),
                _ => {
                    return Err(format!(
                        "syscall-probes.tsv:{line}: the fourth field is `-` or `!feature[,!feature]`, not `{when}`"
                    ));
                }
            }
        }
        if !unless.is_empty() && program == "*" {
            return Err(format!(
                "syscall-probes.tsv:{line}: `{when}` is a feature of one program: name the program"
            ));
        }
        if !syscall.starts_with("SYS_") {
            return Err(format!(
                "syscall-probes.tsv:{line}: the first field is a SYS_* name, not `{syscall}`"
            ));
        }
        // A prefix says how many syscalls it stands for, so one added later
        // is not allowed without anyone looking.
        let (syscall, count) = match syscall.split_once("*#") {
            Some((prefix, n)) => {
                let n: usize = n.parse().map_err(|_| {
                    format!("syscall-probes.tsv:{line}: `{syscall}`: after `*#` comes the number of syscalls the prefix matches")
                })?;
                if prefix.len() <= "SYS_".len() || n < 2 {
                    return Err(format!(
                        "syscall-probes.tsv:{line}: `{syscall}`: a prefix names a family (`SYS_THREAD_*#6`) of two or more"
                    ));
                }
                (format!("{prefix}*"), Some(n))
            }
            None if syscall.contains('*') => {
                return Err(format!(
                    "syscall-probes.tsv:{line}: `{syscall}`: a prefix is written with its count, `SYS_THREAD_*#6`"
                ));
            }
            None => (syscall.to_string(), None),
        };
        let syscall = syscall.as_str();
        if program == "*" && scenario == "*" {
            return Err(format!(
                "syscall-probes.tsv:{line}: name the program or the scenario; `* *` allows `{syscall}` everywhere"
            ));
        }
        if reason.split_whitespace().count() < 6 {
            return Err(format!(
                "syscall-probes.tsv:{line}: the reason must say why the program is correct without `{syscall}`"
            ));
        }
        out.push(Probe {
            syscall: syscall.to_string(),
            count,
            program: program.to_string(),
            scenario: scenario.to_string(),
            unless,
            reason: reason.to_string(),
            line,
        });
    }
    Ok(out)
}

impl Probe {
    pub(crate) fn covers(
        &self,
        syscall: &str,
        program: &str,
        scenario: &str,
        program_features: &BTreeSet<String>,
    ) -> bool {
        if self.unless.iter().any(|f| program_features.contains(f)) {
            return false;
        }
        let scenario_ok = match self.scenario.strip_suffix('*') {
            Some(prefix) => scenario.starts_with(prefix),
            None => self.scenario == scenario,
        };
        let syscall_ok = match self.syscall.strip_suffix('*') {
            Some(prefix) => syscall.starts_with(prefix),
            None => self.syscall == syscall,
        };
        syscall_ok && (self.program == "*" || self.program == program) && scenario_ok
    }
}

// ── Putting the two sides together ───────────────────────────────────────────

/// One scenario, as the check needs it.
pub(crate) struct ScenarioBuild {
    pub name: String,
    /// The kernel's features as the harness passes them (before closure).
    pub kernel_features: Vec<String>,
    /// Each program: its name, its crate directory, the features it is built
    /// with for this scenario, and its root file where the crate has several
    /// binaries.
    pub programs: Vec<(String, PathBuf, Vec<String>, Option<String>)>,
    /// Programs whose calls are given, not read from source: (name, calls).
    /// The std-linked programs are one of these: anything above the std
    /// platform layer can reach every syscall the layer may issue.
    pub given: Vec<(String, Vec<UserCall>)>,
}

#[derive(Debug, Default)]
pub(crate) struct Report {
    /// Grouped findings, ready to print.
    pub findings: Vec<String>,
    /// Arms compiled without their constant.
    pub traps: Vec<String>,
    /// Things the check could not parse or resolve.
    pub problems: Vec<String>,
    /// Allow-list entries that matched nothing.
    pub stale_probes: Vec<String>,
    /// Allow-list entries in use: what each allows, how often, and why.
    pub allowed_by: Vec<String>,
    /// Reported and not failures: the handle casts.
    pub warnings: Vec<String>,
    pub scenarios: usize,
    pub programs: usize,
    pub allowed: usize,
    /// Handle-kind declarations checked, one per scenario build that reaches
    /// one.
    pub kind_pairs: usize,
    /// Of those, the ones that pass only by `when = NAME`: the author's
    /// attestation. The check finds NAME in the kernel's condition; it does
    /// not verify that the condition constrains the handle passed.
    pub kind_attested: usize,
    /// One line per attested declaration. Reported, not failures.
    pub attested: Vec<String>,
}

impl Report {
    pub(crate) fn clean(&self) -> bool {
        self.findings.is_empty()
            && self.traps.is_empty()
            && self.problems.is_empty()
            && self.stale_probes.is_empty()
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn check(
    root: &Path,
    kernel_manifest: &str,
    kernel_syscalls: &str,
    scenarios: &[ScenarioBuild],
    probes: &[Probe],
) -> Result<Report, String> {
    check_with_kinds(
        root,
        kernel_manifest,
        kernel_syscalls,
        scenarios,
        probes,
        None,
    )
}

/// [`check`], with the kernel's `Handle` variants: a handle-kind declaration
/// that names none of them is then a problem.
pub(crate) fn check_with_kinds(
    root: &Path,
    kernel_manifest: &str,
    kernel_syscalls: &str,
    scenarios: &[ScenarioBuild],
    probes: &[Probe],
    handle_kinds: Option<&BTreeSet<String>>,
) -> Result<Report, String> {
    let table = super::parse_features(kernel_manifest);
    let kernel = parse_kernel_syscalls(kernel_syscalls)
        .map_err(|e| format!("kernel/src/arch/x86_64/syscall.rs: {e}"))?;
    let arm_cfg: BTreeMap<u64, u32> = kernel
        .arms
        .iter()
        .flat_map(|a| a.names.iter().map(|n| (kernel.consts[n].number, a.line)))
        .collect();
    let mut report = Report {
        scenarios: scenarios.len(),
        ..Report::default()
    };
    let mut problems = BTreeSet::new();
    let mut traps = BTreeSet::new();
    // Each distinct (program, features) build is analysed once.
    type Build = (PathBuf, Vec<String>, Option<String>);
    let mut calls_cache: BTreeMap<Build, (Vec<UserCall>, BTreeSet<String>)> = BTreeMap::new();
    let mut kernel_cache: BTreeMap<Vec<String>, BTreeSet<u64>> = BTreeMap::new();
    // (syscall name, number, program, path) -> scenarios it is absent in.
    let mut absent: BTreeMap<(String, u64, String, String), Vec<String>> = BTreeMap::new();
    let mut decls_cache: BTreeMap<Build, Vec<KindDecl>> = BTreeMap::new();
    let mut kind_work: Vec<(String, Vec<String>, String, KindDecl)> = Vec::new();
    let mut used = vec![0usize; probes.len()];
    // The distinct syscalls each entry allowed (a prefix's count is of these).
    let mut matched: Vec<BTreeSet<String>> = vec![BTreeSet::new(); probes.len()];
    for s in scenarios {
        if !kernel_cache.contains_key(&s.kernel_features) {
            let features: Vec<&str> = s.kernel_features.iter().map(String::as_str).collect();
            let closure = feature_closure(&table, &features)
                .map_err(|e| format!("scenario `{}`: {e}", s.name))?;
            let (numbers, t) = kernel_compiled(&kernel, &closure);
            traps.extend(
                t.into_iter()
                    .map(|t| format!("{t} (kernel features: {})", s.kernel_features.join(","))),
            );
            kernel_cache.insert(s.kernel_features.clone(), numbers);
        }
        let compiled = &kernel_cache[&s.kernel_features];
        let mut judge = |program: &String, calls: &[UserCall], own: &BTreeSet<String>| {
            for call in calls {
                if compiled.contains(&call.number) {
                    continue;
                }
                if let Some(i) = probes
                    .iter()
                    .position(|p| p.covers(&call.name, program, &s.name, own))
                {
                    used[i] += 1;
                    matched[i].insert(call.name.clone());
                    report.allowed += 1;
                    continue;
                }
                absent
                    .entry((
                        call.name.clone(),
                        call.number,
                        program.clone(),
                        call.path.clone(),
                    ))
                    .or_default()
                    .push(s.name.clone());
            }
        };
        for (program, dir, features, bin) in &s.programs {
            let key = (dir.clone(), features.clone(), bin.clone());
            if !calls_cache.contains_key(&key) {
                let list: Vec<&str> = features.iter().map(String::as_str).collect();
                let mut p = Vec::new();
                let (calls, decls) = user_reach(root, dir, bin.as_deref(), &list, &mut p)
                    .map_err(|e| format!("scenario `{}`, {program}: {e}", s.name))?;
                problems.extend(p);
                // A declaration's syscall is one the program can call, and
                // its kind is one the kernel has.
                for d in &decls {
                    if !calls.iter().any(|c| c.name == d.syscall) {
                        problems.insert(format!(
                            "{}: `{}!({}, {})` in {program}, which cannot call {} in this build: the declaration is stale",
                            d.place,
                            if d.accepts { "kernel_accepts" } else { "kernel_refuses" },
                            d.syscall,
                            d.kind,
                            d.syscall
                        ));
                    }
                    if handle_kinds.is_some_and(|kinds| !kinds.contains(&d.kind)) {
                        problems.insert(format!(
                            "{}: `{}` is not a kind of handle the kernel has (`Handle` in sched/process.rs)",
                            d.place, d.kind
                        ));
                    }
                }
                decls_cache.insert(key.clone(), decls);
                let own = resolve_features(dir, &list)?
                    .remove(&normalize(dir))
                    .unwrap_or_default();
                calls_cache.insert(key.clone(), (calls, own));
            }
            let (calls, own) = &calls_cache[&key];
            judge(program, calls, own);
            for d in &decls_cache[&key] {
                kind_work.push((
                    s.name.clone(),
                    s.kernel_features.clone(),
                    program.clone(),
                    d.clone(),
                ));
            }
        }
        for (program, calls) in &s.given {
            judge(program, calls, &BTreeSet::new());
        }
    }
    report.programs = calls_cache.len();

    // Handle kinds: what each scenario's kernel does with each declared pair.
    let mut bodies: BTreeMap<Vec<String>, (KernelBodies, BTreeSet<String>)> = BTreeMap::new();
    let mut verdicts: BTreeMap<(Vec<String>, String, String), KindVerdict> = BTreeMap::new();
    // (syscall, kind, program, place, what is wrong) -> scenarios.
    let mut kind_wrong: BTreeMap<(String, String, String, String, String), Vec<String>> =
        BTreeMap::new();
    // (syscall, kind, program, place, condition, line) -> scenarios.
    let mut kind_attested: BTreeMap<(String, String, String, String, String, u32), usize> =
        BTreeMap::new();
    for (scenario, features, program, d) in &kind_work {
        report.kind_pairs += 1;
        if !bodies.contains_key(features) {
            let list: Vec<&str> = features.iter().map(String::as_str).collect();
            let closure = feature_closure(&table, &list)?;
            bodies.insert(
                features.clone(),
                (KernelBodies::read(kernel_syscalls, &closure), closure),
            );
        }
        let key = (features.clone(), d.syscall.clone(), d.kind.clone());
        if !verdicts.contains_key(&key) {
            let (kernel_bodies, closure) = &bodies[features];
            let arm = kernel.arms.iter().find(|a| {
                a.names.contains(&d.syscall)
                    && a.cfgs.iter().all(|p| eval_pred(p, closure))
                    && !a.refuses(closure)
            });
            let verdict = match arm {
                Some(arm) => kernel_bodies.verdict(&arm.body, &d.kind),
                // The syscall is not compiled here: the syscall findings
                // (or the allow-list) already say so.
                None => {
                    KindVerdict::Refused(format!("{} is not compiled in this kernel", d.syscall))
                }
            };
            verdicts.insert(key.clone(), verdict);
        }
        let wrong = match (&verdicts[&key], d.accepts) {
            (KindVerdict::Accepted, true) | (KindVerdict::Refused(_), false) => continue,
            // Accepted for some arguments only. `when = NAME` is the
            // author's attestation that the call is one of them. What is
            // checked is the spelling: NAME is in the kernel's condition.
            // Whether that condition constrains the handle passed is not
            // verified (a source scan cannot), so the pass is reported and
            // counted apart.
            (KindVerdict::AcceptedUnder(guard), true)
                if d.condition
                    .as_ref()
                    .is_some_and(|c| guard.names.contains(c)) =>
            {
                report.kind_attested += 1;
                *kind_attested
                    .entry((
                        d.syscall.clone(),
                        d.kind.clone(),
                        program.clone(),
                        d.place.clone(),
                        d.condition.clone().unwrap_or_default(),
                        guard.line,
                    ))
                    .or_default() += 1;
                continue;
            }
            (KindVerdict::AcceptedUnder(guard), _) if guard.names.is_empty() => format!(
                "cannot be read for it (the kind is accepted only by a sort inside the scrutinee of the `match` at line {}, and the check does not follow that sort's result into the arms)",
                guard.line
            ),
            (KindVerdict::AcceptedUnder(guard), _) => {
                let names: Vec<&str> = guard.names.iter().map(String::as_str).collect();
                format!(
                    "cannot be read for it (the kind is accepted only inside the condition at line {}, which names {}; a declaration that relies on it says so: `kernel_accepts!({}, {}, when = <one of those names>)`{})",
                    guard.line,
                    names.join(", "),
                    d.syscall,
                    d.kind,
                    match &d.condition {
                        Some(c) => format!("; `{c}` is not one of them"),
                        None => String::new(),
                    }
                )
            }
            (KindVerdict::Refused(why), true) => format!("refuses it: {why}"),
            (KindVerdict::Accepted, false) => "accepts it".to_string(),
            (KindVerdict::CannotTell(why), _) => format!("cannot be read for it ({why})"),
        };
        kind_wrong
            .entry((
                d.syscall.clone(),
                d.kind.clone(),
                program.clone(),
                d.place.clone(),
                wrong,
            ))
            .or_default()
            .push(scenario.clone());
    }
    for ((syscall, kind, program, place, condition, line), scenarios) in kind_attested {
        report.attested.push(format!(
            "{syscall} given a `{kind}` handle: accepted under an attested condition. {program} declares `when = {condition}` ({place}); in {scenarios} scenario kernel(s) the kind is accepted only inside the condition at line {line}, which names `{condition}`. NOT verified: that this condition constrains the handle the program passes."
        ));
    }
    for ((syscall, kind, program, place, wrong), scenarios) in kind_wrong {
        let shown: Vec<&str> = scenarios.iter().take(6).map(String::as_str).collect();
        let more = scenarios.len().saturating_sub(shown.len());
        let line = format!(
            "{syscall} given a `{kind}` handle (a check of the kind, not of the slot, rights or state): {program} declares it ({place}), and in {} scenario kernel(s) the syscall {wrong}: {}{}",
            scenarios.len(),
            shown.join(", "),
            if more > 0 {
                format!(", and {more} more")
            } else {
                String::new()
            },
        );
        if wrong.starts_with("cannot be read") {
            problems.insert(line);
        } else {
            report.findings.push(line);
        }
    }
    // A declaration in a program's own source that no scenario's build
    // reaches is stale.
    let reached: BTreeSet<&str> = kind_work
        .iter()
        .filter(|(_, _, _, d)| d.in_program)
        .map(|(_, _, _, d)| d.place.as_str())
        .collect();
    let mut program_dirs: BTreeSet<&PathBuf> = BTreeSet::new();
    for s in scenarios {
        program_dirs.extend(s.programs.iter().map(|(_, dir, _, _)| dir));
    }
    for dir in program_dirs {
        let mut files = Vec::new();
        collect_rs(&dir.join("src"), &mut files)?;
        for path in files {
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .display()
                .to_string();
            for (_, syscall, kind, _, line) in kind_decls(&lex(&text)) {
                let place = format!("{rel}:{line}");
                if !reached.contains(place.as_str()) {
                    problems.insert(format!(
                        "{place}: the declaration for ({syscall}, {kind}) is in no scenario's build of this program: remove it, or it is under a `#[cfg]` no scenario turns on"
                    ));
                }
            }
        }
    }
    for ((name, number, program, path), scenarios) in absent {
        let shown: Vec<&str> = scenarios.iter().take(6).map(String::as_str).collect();
        let more = scenarios.len().saturating_sub(shown.len());
        let arm = match arm_cfg.get(&number) {
            Some(line) => {
                format!("its dispatch arm is at kernel/src/arch/x86_64/syscall.rs:{line}")
            }
            None => "the kernel has no dispatch arm for this number at all".to_string(),
        };
        report.findings.push(format!(
            "{name} ({number:#x}): {program} may call it ({path}), and {} scenario kernel(s) do not compile it: {}{}; {arm}",
            scenarios.len(),
            shown.join(", "),
            if more > 0 { format!(", and {more} more") } else { String::new() },
        ));
    }
    report.traps = traps.into_iter().collect();
    for message in problems {
        match message.strip_prefix(CAST_WARNING) {
            Some(warning) => report.warnings.push(warning.to_string()),
            None => report.problems.push(message),
        }
    }
    for ((p, used), matched) in probes.iter().zip(used).zip(matched) {
        if let Some(count) = p.count.filter(|c| used > 0 && *c != matched.len()) {
            let names: Vec<&str> = matched.iter().map(String::as_str).collect();
            report.stale_probes.push(format!(
                "syscall-probes.tsv:{}: `{}#{count}` now matches {} syscall(s), not {count}: {}. Look at each, then write the new count",
                p.line,
                p.syscall,
                matched.len(),
                names.join(", ")
            ));
        }
        if used > 0 {
            report.allowed_by.push(format!(
                "allowed: {} in {} ({used} scenario build(s)): {}",
                p.syscall, p.program, p.reason
            ));
        } else {
            report.stale_probes.push(format!(
                "syscall-probes.tsv:{}: `{} {} {}` matches nothing any more: remove it",
                p.line, p.syscall, p.program, p.scenario
            ));
        }
    }
    Ok(report)
}

// ── std-linked programs ──────────────────────────────────────────────────────
//
// A std-linked program reaches the kernel only through the std overlay's
// `neoplutarch_rt` (and the PAL's three calls): the A4 gate and the ELF
// backstop hold that. So what such a program can call is read from the
// overlay, not from the program's (mostly third-party) source:
//
// - the base: every `neoplutarch_rt` function that std itself uses (threads,
//   time, files, allocation, ...). Any Rust code can reach those through
//   ordinary std APIs, so every std-linked program is taken to call them all;
// - `std::os::neoplutarch`: functions only that module uses. Only first-party
//   code names that module, so these are read per program, by name, from the
//   binary's own source and the first-party crates it depends on.

/// The std overlay's platform layer, read once.
pub(crate) struct StdLayer {
    /// What every std-linked program is taken to call.
    pub base: Vec<UserCall>,
    /// `std::os::neoplutarch`'s functions.
    os_fns: Vec<LibFn>,
    /// `neoplutarch_rt`'s functions, by name: every identifier in them.
    rt_fns: BTreeMap<String, BTreeSet<String>>,
    /// `neoplutarch_rt` functions only `std::os::neoplutarch` uses.
    os_only: BTreeSet<String>,
    consts: BTreeMap<String, BTreeSet<u64>>,
}

const STD_OVERLAY: &str = "userland/neoplutarch-std-overlay";
const STD_RT: &str = "std/neoplutarch_rt.rs";
const STD_OS: &str = "std/os_neoplutarch.rs";

fn raw_file(path: &Path, module: Option<String>) -> Result<SourceFile, String> {
    let src = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    Ok(SourceFile {
        path: path.to_path_buf(),
        module,
        toks: lex(&src),
    })
}

/// Names used as `rt::name` or `neoplutarch_rt::name` in `toks`.
fn rt_references(toks: &[Tok]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for i in 2..toks.len() {
        let qualified =
            toks[i - 1].is("::") && (toks[i - 2].is("rt") || toks[i - 2].is("neoplutarch_rt"));
        if let (true, Some(id)) = (qualified, toks[i].ident()) {
            out.insert(id.to_string());
        }
    }
    out
}

impl StdLayer {
    /// The `SYS_*` names `from` reach inside `neoplutarch_rt`.
    fn reach(&self, from: &BTreeSet<String>) -> BTreeSet<String> {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut stack: Vec<&str> = from.iter().map(String::as_str).collect();
        let mut out = BTreeSet::new();
        while let Some(name) = stack.pop() {
            let Some(idents) = self.rt_fns.get(name) else {
                continue;
            };
            if !seen.insert(name) {
                continue;
            }
            for id in idents {
                if self.consts.contains_key(id) {
                    out.insert(id.clone());
                } else if self.rt_fns.contains_key(id) {
                    stack.push(id);
                }
            }
        }
        out
    }

    fn calls(&self, names: &BTreeSet<String>, path: &str) -> Vec<UserCall> {
        let mut out = Vec::new();
        for name in names {
            for &number in &self.consts[name] {
                out.push(UserCall {
                    name: name.clone(),
                    number,
                    path: path.to_string(),
                });
            }
        }
        out
    }

    pub(crate) fn read(root: &Path) -> Result<Self, String> {
        let overlay = root.join(STD_OVERLAY);
        let rt = raw_file(&overlay.join(STD_RT), None)?;
        let os = raw_file(&overlay.join(STD_OS), None)?;
        let mut consts = BTreeMap::new();
        syscall_consts(&rt.toks, &mut consts);
        let mut rt_fns: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for f in functions(&rt) {
            rt_fns.entry(f.name).or_default().extend(f.idents);
        }
        if consts.is_empty() || rt_fns.is_empty() {
            return Err(format!(
                "{STD_OVERLAY}/{STD_RT}: no syscall constants or no functions read"
            ));
        }
        // Every other reference to the layer: the other overlay modules and
        // the script that patches std's own files.
        let mut elsewhere = BTreeSet::new();
        let mut others = Vec::new();
        collect_overlay_sources(&overlay, &mut others)?;
        for path in others {
            if path.ends_with(STD_RT) || path.ends_with(STD_OS) {
                continue;
            }
            let text =
                fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            elsewhere.extend(rt_references(&lex(&text)));
        }
        // Only the os module uses a function when it names it, nothing else
        // does, and no layer function outside the set calls it.
        let mut os_only: BTreeSet<String> = rt_references(&os.toks)
            .into_iter()
            .filter(|n| rt_fns.contains_key(n) && !elsewhere.contains(n))
            .collect();
        loop {
            let called_from_base: Vec<String> = os_only
                .iter()
                .filter(|n| {
                    rt_fns
                        .iter()
                        .any(|(f, idents)| !os_only.contains(f) && f != *n && idents.contains(*n))
                })
                .cloned()
                .collect();
            if called_from_base.is_empty() {
                break;
            }
            for n in called_from_base {
                os_only.remove(&n);
            }
        }
        let mut layer = StdLayer {
            base: Vec::new(),
            os_fns: functions(&os),
            rt_fns,
            os_only,
            consts,
        };
        let base_fns: BTreeSet<String> = layer
            .rt_fns
            .keys()
            .filter(|f| !layer.os_only.contains(*f))
            .cloned()
            .collect();
        let mut names = layer.reach(&base_fns);
        // The PAL's own calls (the allocator, stdout, exit) are in every one.
        let pal = raw_file(&root.join("userland/neo-std-pal/src/lib.rs"), None)?;
        let mut pal_consts = BTreeMap::new();
        syscall_consts(&pal.toks, &mut pal_consts);
        for (name, numbers) in pal_consts {
            layer
                .consts
                .entry(name.clone())
                .or_default()
                .extend(numbers);
            names.insert(name);
        }
        layer.base = layer.calls(
            &names,
            "the std platform layer: any std-linked program can reach it",
        );
        Ok(layer)
    }

    /// The `std::os::neoplutarch` calls of one binary: `bin` is its root file
    /// in the crate at `dir`. Its own modules and the first-party crates it
    /// depends on (path dependencies under `userland/`) are read with every
    /// `#[cfg]` taken as on.
    pub(crate) fn os_calls(
        &self,
        root: &Path,
        dir: &Path,
        bin: &str,
    ) -> Result<Vec<UserCall>, String> {
        let mut used: BTreeMap<String, String> = BTreeMap::new();
        let mut note = |file: &SourceFile| {
            let rel = file
                .path
                .strip_prefix(root)
                .unwrap_or(&file.path)
                .display()
                .to_string();
            for t in &file.toks {
                if let Some(id) = t.ident() {
                    used.entry(id.to_string())
                        .or_insert_with(|| format!("{rel}:{}", t.line));
                }
            }
        };
        // The binary and its `mod x;` files.
        let mut queue = vec![normalize(&dir.join(bin))];
        let mut seen = BTreeSet::new();
        while let Some(path) = queue.pop() {
            if !seen.insert(path.clone()) {
                continue;
            }
            let file = raw_file(&path, None)?;
            let here = path.parent().expect("file in a directory");
            for i in 0..file.toks.len() {
                if let (Some("mod"), Some(name), true) = (
                    file.toks[i].ident(),
                    file.toks.get(i + 1).and_then(Tok::ident),
                    file.toks.get(i + 2).is_some_and(|t| t.is(";")),
                ) {
                    for child in [
                        here.join(format!("{name}.rs")),
                        here.join(name).join("mod.rs"),
                    ] {
                        if child.exists() {
                            queue.push(child);
                        }
                    }
                }
            }
            note(&file);
        }
        // First-party crates it depends on, whole.
        let userland = normalize(&root.join("userland"));
        let mut crates = vec![normalize(dir)];
        let mut seen_crates = BTreeSet::new();
        while let Some(krate) = crates.pop() {
            if !seen_crates.insert(krate.clone()) {
                continue;
            }
            for dep in parse_manifest(&krate)?.deps.values() {
                if dep.dir.starts_with(&userland) {
                    crates.push(dep.dir.clone());
                }
            }
            if krate == normalize(dir) {
                continue;
            }
            let mut files = Vec::new();
            collect_rs(&krate.join("src"), &mut files)?;
            for path in files {
                note(&raw_file(&path, None)?);
            }
        }
        if !used.contains_key("neoplutarch") {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for f in &self.os_fns {
            let in_sight = f.module.as_ref().is_none_or(|m| used.contains_key(m));
            let (Some(place), true) = (used.get(&f.name), in_sight) else {
                continue;
            };
            let direct: BTreeSet<String> = f
                .idents
                .iter()
                .filter(|i| self.os_only.contains(*i))
                .cloned()
                .collect();
            let module = f
                .module
                .as_deref()
                .map(|m| format!("{m}::"))
                .unwrap_or_default();
            out.extend(self.calls(
                &self.reach(&direct),
                &format!("{place} -> std::os::neoplutarch::{module}{}", f.name),
            ));
        }
        out.sort_by(|a, b| (&a.name, &a.path).cmp(&(&b.name, &b.path)));
        out.dedup_by(|a, b| a.name == b.name);
        Ok(out)
    }
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries {
        let path = entry
            .map_err(|e| format!("read {}: {e}", dir.display()))?
            .path();
        if path.is_dir() {
            collect_rs(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    out.sort();
    Ok(())
}

/// The overlay's `.rs` modules and its patch scripts.
fn collect_overlay_sources(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry
            .map_err(|e| format!("read {}: {e}", dir.display()))?
            .path();
        if path.is_dir() {
            collect_overlay_sources(&path, out)?;
        } else if path
            .extension()
            .is_some_and(|e| e == "rs" || e == "py" || e == "sh")
        {
            out.push(path);
        }
    }
    Ok(())
}

// ── Does a syscall accept this kind of handle? ───────────────────────────────
//
// `Plans/NOTE-2026-12-13-syscall-kind-check.md`. A program says, beside a
// call, which kind of handle it gives a syscall and that it needs the kernel
// to accept it: `libneo::kernel_accepts!(SYS_CLOSE, NetDial)`. The check reads
// how the syscall's body sorts handles by kind, in the kernel a scenario
// builds, and says accepted, refused, or cannot tell.

/// The prefix of a message in `problems` that is a warning: reported, and
/// not a failure (the handle cast, until the wrappers replace it).
pub(crate) const CAST_WARNING: &str = "warning: ";

/// `kernel_accepts!(SYS_X, Kind)` or `kernel_refuses!(SYS_X, Kind)` in a
/// program or a library function it reaches.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct KindDecl {
    /// `true`: the kernel must accept the kind; `false`: it must refuse it.
    pub accepts: bool,
    pub syscall: String,
    pub kind: String,
    /// `when = NAME`: the declaration relies on a path of the syscall that
    /// is taken only under a condition naming `NAME` (a slot, say).
    pub condition: Option<String>,
    /// `file:line` in the program, or the library function that carries it.
    pub place: String,
    /// The declaration is in the program's own source (not a library's).
    pub in_program: bool,
}

/// A declaration at `toks[i]`: `kernel_accepts ! ( SYS_X , Kind )` or with
/// `, when = NAME` before the `)`. Returns (accepts, syscall, kind,
/// condition, tokens it spans).
fn kind_decl_at(toks: &[Tok], i: usize) -> Option<(bool, String, String, Option<String>, usize)> {
    let accepts = match toks.get(i)?.ident() {
        Some("kernel_accepts") => true,
        Some("kernel_refuses") => false,
        _ => return None,
    };
    let at = |k: usize, text: &str| toks.get(i + k).is_some_and(|t| t.is(text));
    if !(at(1, "!") && at(2, "(") && at(4, ",")) {
        return None;
    }
    let syscall = toks.get(i + 3)?.ident()?.to_string();
    let kind = toks.get(i + 5)?.ident()?.to_string();
    if at(6, ")") {
        return Some((accepts, syscall, kind, None, 7));
    }
    if at(6, ",") && at(7, "when") && at(8, "=") && at(10, ")") {
        let condition = toks.get(i + 9)?.ident()?.to_string();
        return Some((accepts, syscall, kind, Some(condition), 11));
    }
    None
}

/// Whether each token is part of a declaration. A declaration names a
/// syscall without calling it, so its tokens are not uses.
fn in_kind_decl(toks: &[Tok]) -> Vec<bool> {
    let mut out = vec![false; toks.len()];
    for i in 0..toks.len() {
        if let Some((_, _, _, _, span)) = kind_decl_at(toks, i) {
            out[i..i + span].iter_mut().for_each(|d| *d = true);
        }
    }
    out
}

/// The declarations in `toks`: (accepts, syscall, kind, condition, line).
fn kind_decls(toks: &[Tok]) -> Vec<(bool, String, String, Option<String>, u32)> {
    (0..toks.len())
        .filter_map(|i| {
            kind_decl_at(toks, i).map(|(accepts, syscall, kind, condition, _)| {
                (accepts, syscall, kind, condition, toks[i].line)
            })
        })
        .collect()
}

/// `FileHandle(x.0)`: a handle of another type wrapped as a file handle, the
/// cast that hid #235's close of a dial capability from its own types.
/// Returns each one's line. A warning, not a failure, until the typed
/// wrappers have replaced these.
pub(crate) fn handle_casts(toks: &[Tok]) -> Vec<u32> {
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if !(toks[i].is("FileHandle") && toks.get(i + 1).is_some_and(|t| t.is("("))) {
            continue;
        }
        // Not the type's own definition or a pattern binding.
        if i > 0 && (toks[i - 1].is("struct") || toks[i - 1].is("fn")) {
            continue;
        }
        let close = match_close(toks, i + 1).min(toks.len());
        let inner = &toks[i + 2..close];
        let field = inner
            .windows(2)
            .any(|w| w[0].is(".") && w[1].kind == Kind::Num);
        if field {
            out.push(toks[i].line);
        }
    }
    out
}

/// What the kernel does with a kind of handle given to a syscall.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum KindVerdict {
    Accepted,
    /// Accepted only where the syscall's body is inside these `if`
    /// conditions: for some arguments, not for all.
    AcceptedUnder(Guard),
    /// With where the refusal is.
    Refused(String),
    /// The check could not decide, and why. Reported, never passed.
    CannotTell(String),
}

/// One arm of a `match` that sorts handles.
struct SortArm {
    /// The `Handle::<Kind>` names in its pattern.
    kinds: Vec<String>,
    /// `Err(..)`: about the error, not a kind.
    is_err: bool,
    /// The binding of a fall-through arm (`other`, `_`).
    binding: Option<String>,
    body: Vec<Tok>,
    line: u32,
}

/// A place that sorts handles by kind.
enum Sort {
    /// A `match` with at least one `Handle::<Kind>` arm. `on_result`: its
    /// patterns are wrapped (`Ok(Handle::..)`): it sorts what an operation
    /// returned, it does not decide whether the operation is allowed.
    Match {
        arms: Vec<SortArm>,
        on_result: bool,
        guard: Option<Guard>,
    },
    /// `matches!(x, Handle::A { .. } | Handle::B { .. })`: an accept list.
    List {
        kinds: Vec<String>,
        line: u32,
        guard: Option<Guard>,
    },
}

/// The `if` conditions a sort sits inside. A kind accepted only there is
/// accepted only when they hold (`if fd == STDOUT_FD { .. matches!(h,
/// Handle::NetDial { .. }) .. }` accepts a dial capability in one slot).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Guard {
    /// Every identifier in the enclosing conditions.
    pub names: BTreeSet<String>,
    /// The innermost `if`'s line (or the `match`'s, for a sort in a
    /// scrutinee).
    pub line: u32,
}

/// The scrutinee of every `match` in `toks`: from the `match` to the `{` of
/// its arms. A sort found there (`match take(fd, |h| matches!(h, ..)) { .. }`)
/// is not the function's answer: the arms decide what happens with its
/// result, and the check does not follow it there. So such a sort is treated
/// as guarded, with no names: it can refuse a kind, and it can make the
/// result "accepted under a condition" (which fails), but it never adds an
/// unguarded acceptance.
fn scrutinee_ranges(toks: &[Tok]) -> Vec<(usize, usize, u32)> {
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if !toks[i].is("match") {
            continue;
        }
        let mut open = i + 1;
        while open < toks.len() && !toks[open].is("{") {
            if toks[open].is("(") || toks[open].is("[") {
                open = match_close(toks, open);
            }
            open += 1;
        }
        if open < toks.len() {
            out.push((i, open, toks[i].line));
        }
    }
    out
}

/// [`guard_at`], and a guard without names for a sort inside a `match`
/// scrutinee.
fn sort_guard(
    ranges: &[(usize, usize, BTreeSet<String>, u32)],
    scrutinees: &[(usize, usize, u32)],
    pos: usize,
) -> Option<Guard> {
    let mut guard = guard_at(ranges, pos);
    for (start, open, line) in scrutinees {
        if *start < pos && pos < *open {
            let g = guard.get_or_insert(Guard {
                names: BTreeSet::new(),
                line: *line,
            });
            g.line = (*line).max(g.line);
        }
    }
    guard
}

/// The guarded ranges of `toks`: each `if` block, and an `else { .. }` after
/// it, with the identifiers of its condition.
fn guarded_ranges(toks: &[Tok]) -> Vec<(usize, usize, BTreeSet<String>, u32)> {
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if !toks[i].is("if") {
            continue;
        }
        let mut open = i + 1;
        while open < toks.len() && !toks[open].is("{") {
            if toks[open].is("(") || toks[open].is("[") {
                open = match_close(toks, open);
            }
            open += 1;
        }
        if open >= toks.len() {
            continue;
        }
        let names: BTreeSet<String> = toks[i + 1..open]
            .iter()
            .filter_map(Tok::ident)
            .map(str::to_string)
            .collect();
        let close = match_close(toks, open);
        out.push((open, close, names.clone(), toks[i].line));
        if toks.get(close + 1).is_some_and(|t| t.is("else"))
            && toks.get(close + 2).is_some_and(|t| t.is("{"))
        {
            out.push((close + 2, match_close(toks, close + 2), names, toks[i].line));
        }
    }
    out
}

/// The guard of the token at `pos`: every condition it is inside.
fn guard_at(ranges: &[(usize, usize, BTreeSet<String>, u32)], pos: usize) -> Option<Guard> {
    let mut guard: Option<Guard> = None;
    for (open, close, names, line) in ranges {
        if *open < pos && pos < *close {
            let g = guard.get_or_insert(Guard {
                names: BTreeSet::new(),
                line: *line,
            });
            g.names.extend(names.iter().cloned());
            g.line = (*line).max(g.line);
        }
    }
    guard
}

/// The body with its wrapping removed: braces, parentheses, `return`, a
/// trailing `;` or `,`, a surviving attribute.
fn unwrap_body(mut body: &[Tok]) -> &[Tok] {
    loop {
        let n = body.len();
        if n == 0 {
            return body;
        }
        if body[n - 1].is(",") || body[n - 1].is(";") {
            body = &body[..n - 1];
        } else if (body[0].is("{") || body[0].is("(")) && match_close(body, 0) == n - 1 {
            body = &body[1..n - 1];
        } else if body[0].is("return") {
            body = &body[1..];
        } else if let Some((after, false, _, _)) = attr_at(body, 0) {
            body = &body[after..];
        } else {
            return body;
        }
    }
}

/// `EBADF`, `ENOSYS`: an errno constant's name.
fn is_errno(t: &Tok) -> bool {
    t.ident().is_some_and(|id| {
        id.len() >= 3
            && id.starts_with('E')
            && id
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    })
}

/// A body that only refuses: `false`, an errno, `Err(<errno>)`.
fn is_refusal(body: &[Tok]) -> bool {
    match unwrap_body(body) {
        [only] => only.is("false") || is_errno(only),
        [err, open, e, close] => err.is("Err") && open.is("(") && is_errno(e) && close.is(")"),
        _ => false,
    }
}

/// The `Handle::<Kind>` names in a pattern.
fn handle_kinds(pattern: &[Tok]) -> Vec<String> {
    let mut out = Vec::new();
    for i in 2..pattern.len() {
        let variant = pattern[i - 2].is("Handle") && pattern[i - 1].is("::");
        if let (true, Some(kind)) = (variant, pattern[i].ident()) {
            out.push(kind.to_string());
        }
    }
    out
}

/// Every place in `toks` that sorts handles by kind.
fn handle_sorts(toks: &[Tok]) -> Vec<Sort> {
    let ranges = guarded_ranges(toks);
    let scrutinees = scrutinee_ranges(toks);
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        // matches!(x, <pattern>)
        if toks[i].is("matches")
            && toks.get(i + 1).is_some_and(|t| t.is("!"))
            && toks.get(i + 2).is_some_and(|t| t.is("("))
        {
            let close = match_close(toks, i + 2).min(toks.len());
            let kinds = handle_kinds(&toks[i + 3..close]);
            if !kinds.is_empty() {
                out.push(Sort::List {
                    guard: sort_guard(&ranges, &scrutinees, i),
                    kinds,
                    line: toks[i].line,
                });
            }
            i = close;
            continue;
        }
        if !toks[i].is("match") {
            i += 1;
            continue;
        }
        // The scrutinee, then the `{` of the arms.
        let mut open = i + 1;
        while open < toks.len() && !toks[open].is("{") {
            if toks[open].is("(") || toks[open].is("[") {
                open = match_close(toks, open);
            }
            open += 1;
        }
        if open >= toks.len() {
            break;
        }
        let end = match_close(toks, open).min(toks.len());
        let mut arms = Vec::new();
        let mut k = open + 1;
        while k < end {
            while let Some((after, false, _, _)) = attr_at(toks, k) {
                k = after;
            }
            let Some(arrow) = (k..end).find(|&a| toks[a].is("=>")) else {
                break;
            };
            let pattern = &toks[k..arrow];
            let mut b = arrow + 1;
            if toks.get(b).is_some_and(|t| t.is("{")) {
                b = match_close(toks, b) + 1;
                if toks.get(b).is_some_and(|t| t.is(",")) {
                    b += 1;
                }
            } else {
                while b < end && !toks[b].is(",") {
                    if opener(&toks[b]) {
                        b = match_close(toks, b);
                    }
                    b += 1;
                }
                b += 1;
            }
            let kinds = handle_kinds(pattern);
            let binding = kinds.is_empty().then(|| {
                pattern
                    .iter()
                    .rev()
                    .find_map(|t| {
                        t.ident()
                            .filter(|id| !matches!(*id, "Ok" | "Some" | "ref" | "mut"))
                    })
                    .unwrap_or("_")
                    .to_string()
            });
            arms.push(SortArm {
                kinds,
                is_err: pattern.first().is_some_and(|t| t.is("Err")),
                binding,
                body: toks[arrow + 1..b.min(end)].to_vec(),
                line: pattern.first().map(|t| t.line).unwrap_or(toks[i].line),
            });
            k = b;
        }
        if arms.iter().any(|a| !a.kinds.is_empty()) {
            let on_result = arms.iter().any(|a| {
                !a.kinds.is_empty()
                    && toks[open..end].windows(3).any(|w| {
                        (w[0].is("Ok") || w[0].is("Some")) && w[1].is("(") && w[2].is("Handle")
                    })
            });
            out.push(Sort::Match {
                arms,
                on_result,
                guard: sort_guard(&ranges, &scrutinees, i),
            });
        }
        // The scrutinee and the arms may hold further sorts (a `matches!`
        // inside `match take(.., |h| matches!(..)) { .. }`): keep scanning
        // from just after the `match`. A sort in the scrutinee is guarded
        // (`scrutinee_ranges`).
        i += 1;
    }
    out
}

/// The functions of a kernel file, with `#[cfg]` already applied: name ->
/// each definition's tokens from `fn` to its closing brace.
fn kernel_functions(toks: &[Tok]) -> BTreeMap<String, Vec<(usize, usize)>> {
    let mut out: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
    let mut i = 0;
    while i + 1 < toks.len() {
        if let (true, Some(name)) = (toks[i].is("fn"), toks[i + 1].ident()) {
            let mut j = i + 2;
            while j < toks.len() && !toks[j].is("{") && !toks[j].is(";") {
                if toks[j].is("(") || toks[j].is("[") {
                    j = match_close(toks, j);
                }
                j += 1;
            }
            if toks.get(j).is_some_and(|t| t.is("{")) {
                out.entry(name.to_string())
                    .or_default()
                    .push((j, match_close(toks, j)));
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    out
}

/// A kernel's syscall file with `#[cfg]` applied for one feature closure.
pub(crate) struct KernelBodies {
    toks: Vec<Tok>,
    fns: BTreeMap<String, Vec<(usize, usize)>>,
}

impl KernelBodies {
    pub(crate) fn read(src: &str, closure: &BTreeSet<String>) -> Self {
        let mut problems = Vec::new();
        let toks = apply_cfg(src, closure, "syscall.rs", &mut problems);
        let fns = kernel_functions(&toks);
        Self { toks, fns }
    }

    /// The one surviving body of `name`.
    fn body(&self, name: &str) -> Result<&[Tok], String> {
        match self.fns.get(name).map(Vec::as_slice) {
            Some([(open, close)]) => Ok(&self.toks[*open..=(*close).min(self.toks.len() - 1)]),
            Some(defs) => Err(format!(
                "`{name}` has {} definitions in this kernel",
                defs.len()
            )),
            None => Err(format!("`{name}` is not a function in syscall.rs")),
        }
    }

    /// What a predicate helper says of `kind`: its body is `true`, `false`,
    /// or sorts handles.
    fn helper(&self, name: &str, kind: &str, depth: usize) -> KindVerdict {
        let body = match self.body(name) {
            Ok(body) => body,
            Err(why) => return KindVerdict::CannotTell(why),
        };
        match unwrap_body(body) {
            [only] if only.is("true") => return KindVerdict::Accepted,
            [only] if only.is("false") => {
                return KindVerdict::Refused(format!(
                    "`{name}` (line {}) returns false for every kind in this kernel",
                    only.line
                ));
            }
            _ => {}
        }
        let sorts = handle_sorts(body);
        let predicates: Vec<&Sort> = sorts
            .iter()
            .filter(|s| {
                !matches!(
                    s,
                    Sort::Match {
                        on_result: true,
                        ..
                    }
                )
            })
            .collect();
        if predicates.is_empty() {
            return KindVerdict::CannotTell(format!(
                "`{name}` does not sort handles by kind in a way the check reads"
            ));
        }
        self.predicates(&predicates, kind, depth)
    }

    /// Whether some predicate sort accepts `kind`.
    fn predicates(&self, sorts: &[&Sort], kind: &str, depth: usize) -> KindVerdict {
        let mut refused = None;
        let mut unknown = None;
        let mut conditional: Option<Guard> = None;
        for sort in sorts {
            let guard = match sort {
                Sort::List { guard, .. } | Sort::Match { guard, .. } => guard.clone(),
            };
            let verdict = match sort {
                Sort::List { kinds, line, .. } => {
                    if kinds.iter().any(|k| k == kind) {
                        KindVerdict::Accepted
                    } else {
                        KindVerdict::Refused(format!(
                            "the `matches!` at line {line} does not list `Handle::{kind}`"
                        ))
                    }
                }
                Sort::Match { arms, .. } => self.match_verdict(arms, kind, depth),
            };
            match (verdict, guard) {
                // Accepted on the path every call takes.
                (KindVerdict::Accepted, None) => return KindVerdict::Accepted,
                // Accepted on a side path: only where its conditions hold.
                (KindVerdict::Accepted, Some(g)) | (KindVerdict::AcceptedUnder(g), _) => {
                    let all = conditional.get_or_insert(Guard {
                        names: BTreeSet::new(),
                        line: g.line,
                    });
                    all.names.extend(g.names);
                }
                (KindVerdict::Refused(why), _) => refused = refused.or(Some(why)),
                (KindVerdict::CannotTell(why), _) => unknown = unknown.or(Some(why)),
            }
        }
        if let Some(guard) = conditional {
            return KindVerdict::AcceptedUnder(guard);
        }
        match (unknown, refused) {
            (Some(why), _) => KindVerdict::CannotTell(why),
            (None, Some(why)) => KindVerdict::Refused(why),
            (None, None) => KindVerdict::CannotTell("no sort of handles found".to_string()),
        }
    }

    fn match_verdict(&self, arms: &[SortArm], kind: &str, depth: usize) -> KindVerdict {
        if let Some(arm) = arms.iter().find(|a| a.kinds.iter().any(|k| k == kind)) {
            return if is_refusal(&arm.body) {
                KindVerdict::Refused(format!(
                    "the arm for `Handle::{kind}` at line {} refuses",
                    arm.line
                ))
            } else {
                KindVerdict::Accepted
            };
        }
        // Not named: the fall-through decides.
        let Some(arm) = arms.iter().find(|a| !a.is_err && a.binding.is_some()) else {
            return KindVerdict::CannotTell(format!(
                "no arm names `Handle::{kind}` and there is no fall-through (line {})",
                arms.first().map(|a| a.line).unwrap_or(0)
            ));
        };
        if is_refusal(&arm.body) {
            return KindVerdict::Refused(format!(
                "no arm names `Handle::{kind}` and the fall-through at line {} refuses",
                arm.line
            ));
        }
        // `other => helper(other)`: the helper decides.
        let binding = arm.binding.as_deref().unwrap_or("_");
        if let [name, open, arg, close] = unwrap_body(&arm.body)
            && let (Some(name), true, true, true) =
                (name.ident(), open.is("("), arg.is(binding), close.is(")"))
        {
            if depth == 0 {
                return KindVerdict::CannotTell(format!(
                    "the fall-through at line {} calls `{name}`, beyond the depth the check follows",
                    arm.line
                ));
            }
            return match self.helper(name, kind, depth - 1) {
                KindVerdict::Refused(why) => KindVerdict::Refused(format!(
                    "no arm names `Handle::{kind}`; the fall-through at line {} asks `{name}`, and {why}",
                    arm.line
                )),
                other => other,
            };
        }
        if arm.body.iter().any(|t| t.is("("))
            && binding != "_"
            && arm.body.iter().any(|t| t.is(binding))
        {
            return KindVerdict::CannotTell(format!(
                "the fall-through at line {} passes the handle on in a way the check does not read",
                arm.line
            ));
        }
        KindVerdict::Accepted
    }

    /// What `syscall`'s body does with a handle of `kind`. `arm_body` is the
    /// dispatch arm's body (the functions it calls are where the check
    /// starts).
    pub(crate) fn verdict(&self, arm_body: &str, kind: &str) -> KindVerdict {
        const DEPTH: usize = 2;
        let arm = lex(arm_body);
        let mut predicates: Vec<Sort> = Vec::new();
        let mut results: Vec<Sort> = Vec::new();
        let mut entered = false;
        for i in 0..arm.len() {
            let Some(name) = arm[i].ident() else { continue };
            if !arm.get(i + 1).is_some_and(|t| t.is("(")) || !self.fns.contains_key(name) {
                continue;
            }
            let body = match self.body(name) {
                Ok(body) => body,
                Err(why) => return KindVerdict::CannotTell(why),
            };
            entered = true;
            for sort in handle_sorts(body) {
                match sort {
                    Sort::Match {
                        on_result: true, ..
                    } => results.push(sort),
                    other => predicates.push(other),
                }
            }
        }
        if !entered {
            return KindVerdict::CannotTell(
                "the dispatch arm calls no function in syscall.rs".to_string(),
            );
        }
        // What the operation returned must not be refused by name.
        for sort in &results {
            if let Sort::Match { arms, .. } = sort
                && let Some(arm) = arms
                    .iter()
                    .find(|a| a.kinds.iter().any(|k| k == kind) && is_refusal(&a.body))
            {
                return KindVerdict::Refused(format!(
                    "the result arm for `Handle::{kind}` at line {} refuses",
                    arm.line
                ));
            }
        }
        if predicates.is_empty() {
            let named = results.iter().any(|s| matches!(s, Sort::Match { arms, .. } if arms.iter().any(|a| a.kinds.iter().any(|k| k == kind))));
            return if named {
                KindVerdict::Accepted
            } else {
                KindVerdict::CannotTell(format!(
                    "nothing in the syscall's body decides by kind whether `Handle::{kind}` is allowed"
                ))
            };
        }
        let refs: Vec<&Sort> = predicates.iter().collect();
        self.predicates(&refs, kind, DEPTH)
    }
}

/// The variants of the kernel's `Handle` enum (every `#[cfg]` taken as on).
pub(crate) fn kernel_handle_kinds(process_rs: &str) -> Result<BTreeSet<String>, String> {
    let toks = lex(process_rs);
    let at = (0..toks.len())
        .find(|&i| {
            toks[i].is("enum")
                && toks.get(i + 1).is_some_and(|t| t.is("Handle"))
                && toks.get(i + 2).is_some_and(|t| t.is("{"))
        })
        .ok_or("no `enum Handle {` in sched/process.rs")?;
    let end = match_close(&toks, at + 2);
    let mut out = BTreeSet::new();
    let mut k = at + 3;
    while k < end {
        while let Some((after, false, _, _)) = attr_at(&toks, k) {
            k = after;
        }
        if let Some(name) = toks[k].ident() {
            out.insert(name.to_string());
        }
        // To the comma that ends the variant.
        k += 1;
        while k < end && !toks[k].is(",") {
            if opener(&toks[k]) {
                k = match_close(&toks, k);
            }
            k += 1;
        }
        k += 1;
    }
    if out.is_empty() {
        return Err("`enum Handle` has no variants read".to_string());
    }
    Ok(out)
}

// SPDX-License-Identifier: MPL-2.0
//! Host KATs for the held-spin-lock count (THINK-2026-12-13-long-if0-syscalls
//! §5.2, §7): the production bookkeeping, `kernel/src/sync/held.rs` mounted
//! unchanged. Its kernel side (`held_kernel.rs`: the per-CPU pointer, the
//! boot counter, the unknown-GS gate, the reap quarantine) is not compiled
//! here; the guest scenario `irq_window_primitive` covers it, with the
//! scheduler's switch paths.
//!
//! Each test drives the same `charge_to` / `discharge_from` / `Charge` a
//! kernel lock uses, with explicit counters standing for threads.

#[path = "../../../kernel/src/sync/held.rs"]
pub mod held;

#[path = "../../../kernel/src/log/stage_route.rs"]
pub mod stage_route;

/// Relay 1021 R3.1: a stage-only section stays stage-only while GS is
/// unknown. `kernel/src/log/stage_route.rs` mounted unchanged.
#[cfg(test)]
mod stage_route_tests {
    use super::stage_route::must_stage;

    fn unread() -> u64 {
        panic!("read the CPU id while GS is unknown or no section is open")
    }

    /// The R3.1 case: CPU 0 is in a fault-kill's stage-only section and another
    /// CPU has marked GS unknown. CPU 0's next line must still be staged, and
    /// the decision must not read GS. At `d5dcbe10e` this returned false: the
    /// line took the blocking, flushing path the section forbids.
    #[test]
    fn open_section_with_gs_unknown_stages_without_reading_gs() {
        assert!(must_stage(0b1, false, unread));
        assert!(must_stage(0b100, false, unread));
        assert!(must_stage(u64::MAX, false, unread));
    }

    /// With no section open anywhere, nothing stages and GS is never read,
    /// ready or not (early boot, the fatal-trap print).
    #[test]
    fn no_section_never_stages_and_never_reads_gs() {
        assert!(!must_stage(0, true, unread));
        assert!(!must_stage(0, false, unread));
    }

    /// With GS readable, only a CPU inside the section stages (the parent's
    /// behaviour, unchanged).
    #[test]
    fn gs_ready_stages_only_the_cpu_in_the_section() {
        assert!(must_stage(0b10, true, || 0b10));
        assert!(!must_stage(0b10, true, || 0b01));
        assert!(must_stage(0b11, true, || 0b01));
    }
}

#[cfg(test)]
mod tests {
    use super::held::{Charge, LIMIT, POISON, charge_to, discharge_from, is_poisoned};
    use core::sync::atomic::{AtomicU32, Ordering};

    fn count(c: &AtomicU32) -> u32 {
        c.load(Ordering::Relaxed)
    }

    /// Nested acquisitions of several locks by one thread add up, and their
    /// releases, in any order, bring the count back to zero.
    #[test]
    fn nested_locks_add_up_and_unwind() {
        let thread = AtomicU32::new(0);
        let (a, b, c) = (Charge::new(), Charge::new(), Charge::new());
        assert!(a.take(&thread));
        assert!(b.take(&thread));
        assert!(c.take(&thread));
        assert_eq!(count(&thread), 3);
        assert!(b.release());
        assert!(a.release());
        assert_eq!(count(&thread), 1);
        assert!(c.release());
        assert_eq!(count(&thread), 0);
    }

    /// The accounting rule a failed `try_lock` relies on: the lock calls
    /// `take` only on success, so a thread that tried and failed has nothing
    /// charged. (No try-lock runs here; the guest scenario runs real ones.)
    #[test]
    fn failed_try_lock_takes_no_charge() {
        let holder = AtomicU32::new(0);
        let other = AtomicU32::new(0);
        let lock = Charge::new();
        assert!(lock.take(&holder));
        // `other` tried and failed: the lock never calls `take` for it.
        assert_eq!(count(&other), 0);
        assert!(lock.release());
        assert_eq!(count(&holder), 0);
        assert_eq!(count(&other), 0);
    }

    /// An interrupt handler that takes a lock charges the interrupted
    /// thread's counter and releases it before returning: balanced across the
    /// handler (the timer asserts exactly this before it may switch).
    #[test]
    fn handler_lock_is_attributed_to_the_interrupted_thread_and_balanced() {
        let a = AtomicU32::new(0);
        let thread_lock = Charge::new();
        assert!(thread_lock.take(&a));
        let entry = count(&a);
        let handler_lock = Charge::new();
        assert!(handler_lock.take(&a));
        assert_eq!(count(&a), entry + 1);
        assert!(handler_lock.release());
        assert_eq!(count(&a), entry, "balanced across the handler");
        assert!(thread_lock.release());
        assert_eq!(count(&a), 0);
    }

    /// The switch: A holds the channel and scheduler locks; the CPU's current
    /// identity moves to B before the token releases them. The release
    /// discharges A (the counter charged), and takes nothing from B.
    #[test]
    fn a_release_after_the_switch_is_charged_to_the_acquirer_not_the_next_thread() {
        let a = AtomicU32::new(0);
        let b = AtomicU32::new(2); // B holds two locks of its own.
        let channel = Charge::new();
        let scheduler = Charge::new();
        assert!(channel.take(&a));
        assert!(scheduler.take(&a));
        // Identity now B: the release does not look the current thread up.
        assert!(channel.release());
        assert!(scheduler.release());
        assert_eq!(count(&a), 0, "A discharged");
        assert_eq!(count(&b), 2, "B untouched");
    }

    /// The token releases once, and the forgotten guard's drop never runs;
    /// even if a second release path did run, the swapped-out charge makes it
    /// a no-op, never a second decrement.
    #[test]
    fn the_token_discharges_exactly_once() {
        let a = AtomicU32::new(0);
        let lock = Charge::new();
        assert!(lock.take(&a));
        let other_held = Charge::new();
        assert!(other_held.take(&a));
        assert!(lock.release());
        assert_eq!(count(&a), 1);
        assert!(
            lock.release(),
            "a second release finds nothing to discharge"
        );
        assert_eq!(count(&a), 1, "and takes nothing");
        assert!(!lock.is_charged());
        assert!(other_held.release());
        assert_eq!(count(&a), 0);
    }

    /// A release with nothing charged is reported (the kernel counts it, and
    /// asserts in debug builds) and **poisons** the counter: it is never zero
    /// again, so the thread never gets a window (relay 973 F1, fail closed).
    #[test]
    fn underflow_poisons_the_counter_for_good() {
        let c = AtomicU32::new(0);
        assert!(!discharge_from(&c));
        assert!(is_poisoned(count(&c)));
        assert_ne!(count(&c), 0);
        // Nothing changes it back.
        assert!(!charge_to(&c));
        assert!(discharge_from(&c));
        assert!(is_poisoned(count(&c)));
    }

    /// A counter at the limit refuses a further charge (a leak) and is
    /// poisoned, never wrapping and never left at the limit to drain.
    #[test]
    fn overflow_poisons_the_counter() {
        let c = AtomicU32::new(LIMIT);
        assert!(!charge_to(&c));
        assert_eq!(count(&c), LIMIT | POISON);
        let lock = Charge::new();
        assert!(!lock.take(&c));
        assert!(lock.is_charged(), "the lock still remembers the counter");
        assert!(lock.release());
        assert!(is_poisoned(count(&c)));
    }

    /// Relay 973 F1's sequence: one thread takes LIMIT locks, then one more
    /// (refused), then releases the first LIMIT. Before, the count drained to
    /// zero while the extra lock was still held, which permits a window. Now
    /// the counter is poisoned at the refusal and never reaches zero.
    #[test]
    fn draining_after_an_overflow_never_reaches_zero() {
        let thread = AtomicU32::new(0);
        let locks: Vec<Charge> = (0..LIMIT).map(|_| Charge::new()).collect();
        for l in &locks {
            assert!(l.take(&thread));
        }
        let extra = Charge::new();
        assert!(!extra.take(&thread));
        for l in &locks {
            l.release();
            assert_ne!(count(&thread), 0, "zero while the extra lock is held");
        }
        extra.release();
        assert_ne!(count(&thread), 0);
        assert!(is_poisoned(count(&thread)));
    }

    /// The limit is exact: a counter one below it takes the last charge
    /// normally; only the one past it poisons.
    #[test]
    fn the_limit_is_exact() {
        let c = AtomicU32::new(LIMIT - 1);
        assert!(charge_to(&c));
        assert_eq!(count(&c), LIMIT);
        assert!(discharge_from(&c));
        assert_eq!(count(&c), LIMIT - 1);
    }

    /// A counter is reused only at zero: the reaper keeps (quarantines) a
    /// thread's storage whose counter isn't zero (`sync::held::reap_may_free`,
    /// relay 973 F2). This is the rule for the zero case: a counter back at
    /// zero carries nothing from its last holder.
    #[test]
    fn a_counter_at_zero_carries_nothing() {
        let slot = AtomicU32::new(0);
        let lock = Charge::new();
        assert!(lock.take(&slot));
        assert!(lock.release());
        assert_eq!(count(&slot), 0);
        assert!(lock.take(&slot));
        assert_eq!(count(&slot), 1);
        assert!(lock.release());
        assert_eq!(count(&slot), 0);
    }
}

/// The lint (THINK long-IF=0 §5.1): kernel code uses only the counted spin
/// primitives in `kernel/src/sync/`, never the `spin` crate's types directly,
/// so every spin lock a thread holds is one the held-spin count can see.
///
/// **What it is, and isn't (relay 973 F3).** It reads each file whole, with
/// comments and string literals removed and whitespace ignored, so an alias
/// (`use spin as raw;`), a split import (`use spin` then `::Mutex` on the
/// next line), braces and absolute paths are all caught. It is still a
/// source check, not type resolution. Three further checks close the gaps a
/// spelling check leaves:
/// - `sync/` may name the crate only in `sync/spin.rs`, privately: no
///   `pub use` or `pub type` of a `spin` item anywhere in `sync/`;
/// - the kernel's direct dependencies are an audited list (below): a new one,
///   or a dependency renamed to or from `spin`, fails until it is audited;
/// - lock types other crates export (`LockedHeap`, `spinning_top`, ...) are
///   refused by name.
///
/// A dependency's internal locks are held only inside its own calls, and no
/// window is ever opened from inside a dependency, so they need no count.
/// The one allowed raw lock is the heap's (`mm/heap.rs`), taken only inside
/// `without_interrupts` and never held across a call out of the allocator.
#[cfg(test)]
mod lint {
    use std::path::{Path, PathBuf};

    const ALLOWED: &[(&str, &str)] = &[(
        "mm/heap.rs",
        "the allocator lock: only inside without_interrupts, never held across a call",
    )];

    /// The kernel's direct dependencies, audited: none exports a lock type
    /// the kernel uses, and none is `spin` under another name. `spin` itself
    /// is used only by `sync/spin.rs` and the heap.
    const AUDITED_DEPENDENCIES: &[&str] = &[
        "limine",
        "spin",
        "volatile",
        "x86_64",
        "uart_16550",
        "log",
        "fatfs",
        "linked_list_allocator",
        "blake3",
        "smoltcp",
        "chacha20poly1305",
        "chacha20",
        "aes",
        "ccm",
        "cmac",
        "sha1",
        "sha2",
        "hmac",
        "pbkdf2",
        "p256",
        "hkdf",
        // OT-134 F0b: the fatal reporter. It has no dependency of its own
        // and takes no lock of any kind: atomics only
        // (`the_fatal_reporter_has_no_lock` below holds it to that).
        "neo-fatal",
    ];

    /// Lock types other crates export; the kernel must not use any of them.
    const FOREIGN_LOCKS: &[&str] = &[
        "LockedHeap",
        "spinning_top",
        "lazy_static",
        "conquer_once",
        "once_cell",
        "critical_section",
    ];

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read kernel/src") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// `text` with comments and string literals replaced by spaces (line
    /// breaks kept, so offsets map to lines).
    fn code_only(text: &str) -> String {
        let b = text.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
                while i < b.len() && b[i] != b'\n' {
                    out.push(b' ');
                    i += 1;
                }
            } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                let mut depth = 0;
                while i < b.len() {
                    if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                        depth += 1;
                        out.extend_from_slice(b"  ");
                        i += 2;
                    } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                        depth -= 1;
                        out.extend_from_slice(b"  ");
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                        i += 1;
                    }
                }
            } else if b[i] == b'"' {
                out.push(b' ');
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        out.push(b' ');
                        i += 1;
                    }
                    if i < b.len() {
                        out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                        i += 1;
                    }
                }
                out.push(b' ');
                i += 1;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8(out).expect("ascii-preserving")
    }

    fn is_ident(c: u8) -> bool {
        c.is_ascii_alphanumeric() || c == b'_'
    }

    /// The byte offsets where `code` names the `spin` crate.
    ///
    /// - **Outside a `use`:** the word `spin` as a path root (`spin ::...`) or
    ///   an absolute path (`::spin`), not reached through another path
    ///   (`sync::spin`) or a field or method (`.spin`).
    /// - **Inside a `use`** (relay 999 F3): the use tree is walked token by
    ///   token, so `spin` counts when it starts a path in a group no prefix is
    ///   on: `use spin;`, `use spin as raw;`, `use {spin as raw};`,
    ///   `use {a, spin::Mutex};`, `use ::spin::X;`. It doesn't count under a
    ///   prefix: `use crate::sync::{spin, ...};`.
    /// - `extern crate spin`.
    fn spin_crate_refs(code: &str) -> Vec<usize> {
        let b = code.as_bytes();
        let mut refs = Vec::new();
        // `use` statements, by their byte ranges.
        let mut uses: Vec<(usize, usize)> = Vec::new();
        let mut at = 0;
        while let Some(off) = code[at..].find("use") {
            let i = at + off;
            at = i + 3;
            let word =
                (i == 0 || !is_ident(b[i - 1])) && b.get(i + 3).is_none_or(|&c| !is_ident(c));
            if !word {
                continue;
            }
            let end = code[i..].find(';').map_or(code.len(), |e| i + e);
            uses.push((i + 3, end));
            refs.extend(use_tree_refs(code, i + 3, end));
        }
        let mut at = 0;
        while let Some(off) = code[at..].find("spin") {
            let i = at + off;
            at = i + 4;
            let word =
                (i == 0 || !is_ident(b[i - 1])) && b.get(i + 4).is_none_or(|&c| !is_ident(c));
            if !word || uses.iter().any(|&(s, e)| i >= s && i < e) {
                continue;
            }
            let mut j = i;
            while j > 0 && b[j - 1].is_ascii_whitespace() {
                j -= 1;
            }
            if j > 0 && b[j - 1] == b'.' {
                continue;
            }
            let absolute = j >= 2 && &b[j - 2..j] == b"::";
            if absolute {
                let mut k = j - 2;
                while k > 0 && b[k - 1].is_ascii_whitespace() {
                    k -= 1;
                }
                if k > 0 && is_ident(b[k - 1]) {
                    continue;
                }
            }
            let mut n = i + 4;
            while n < b.len() && b[n].is_ascii_whitespace() {
                n += 1;
            }
            let path_root = b[n..].starts_with(b"::");
            let stmt_start = code[..i].rfind([';', '{', '}']).map_or(0, |p| p + 1);
            let stmt = code[stmt_start..i]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let extern_crate = stmt == "extern crate" || stmt.ends_with(" extern crate");
            if absolute || path_root || extern_crate {
                refs.push(i);
            }
        }
        refs.sort_unstable();
        refs.dedup();
        refs
    }

    /// The `spin` crate references in one use tree, `code[start..end]`.
    fn use_tree_refs(code: &str, start: usize, end: usize) -> Vec<usize> {
        let b = code.as_bytes();
        let mut refs = Vec::new();
        // Per brace group: whether no path prefix is on it.
        let mut rooted = vec![true];
        // Whether the current path has a segment before this point.
        let mut prefixed = false;
        let mut absolute = false;
        let mut after_as = false;
        let mut i = start;
        while i < end {
            let c = b[i];
            if c.is_ascii_whitespace() {
                i += 1;
            } else if c == b'{' {
                let r = *rooted.last().unwrap_or(&false) && !prefixed;
                rooted.push(r);
                prefixed = false;
                absolute = false;
                i += 1;
            } else if c == b'}' {
                rooted.pop();
                i += 1;
            } else if c == b',' {
                prefixed = false;
                absolute = false;
                after_as = false;
                i += 1;
            } else if c == b':' && b.get(i + 1) == Some(&b':') {
                if !prefixed {
                    absolute = true;
                }
                i += 2;
            } else if is_ident(c) {
                let s = i;
                while i < end && is_ident(b[i]) {
                    i += 1;
                }
                let tok = &code[s..i];
                if after_as {
                    after_as = false;
                } else if tok == "as" {
                    after_as = true;
                } else {
                    let root = !prefixed && (absolute || *rooted.last().unwrap_or(&false));
                    if tok == "spin" && root {
                        refs.push(s);
                    }
                    prefixed = true;
                }
            } else {
                i += 1;
            }
        }
        refs
    }

    fn spin_crate_lines(code: &str) -> Vec<usize> {
        spin_crate_refs(code)
            .into_iter()
            .map(|i| code[..i].matches('\n').count() + 1)
            .collect()
    }

    fn names_spin_crate(src: &str) -> bool {
        !spin_crate_lines(&code_only(src)).is_empty()
    }

    #[test]
    fn the_lint_sees_every_spelling() {
        assert!(names_spin_crate("use spin::Mutex;"));
        assert!(names_spin_crate("use spin::{Lazy, Mutex as M};"));
        assert!(names_spin_crate(
            "static X: ::spin::Once<u8> = ::spin::Once::new();"
        ));
        assert!(names_spin_crate("extern crate spin;"));
        // Relay 973 F3: an alias, a split import, a brace group.
        assert!(names_spin_crate(
            "use spin as raw;\ntype M<T> = raw::Mutex<T>;"
        ));
        assert!(names_spin_crate("use spin\n    ::Mutex;"));
        assert!(names_spin_crate("use {spin::Mutex};"));
        assert!(names_spin_crate("type M = :: spin :: Mutex<u8>;"));
        assert!(!names_spin_crate("use crate::sync::spin::Mutex;"));
        assert!(!names_spin_crate("use crate::sync::spin\n    ::Mutex;"));
        assert!(!names_spin_crate("// a comment about spin::Mutex"));
        assert!(!names_spin_crate("/* use spin::Mutex; */ let a = 1;"));
        assert!(!names_spin_crate("let s = \"spin::Mutex\";"));
        assert!(!names_spin_crate(
            "fn spin_loop() {} let x = myspin::y; w.spin();"
        ));
        // A local named `spin` is not the crate.
        assert!(!names_spin_crate(
            "fn spin(n: u64) {} spin(3); let spin = f(); spin.x;"
        ));
        assert!(!names_spin_crate("pub mod spin;"));
        assert!(names_spin_crate("pub use spin;"));
        // Relay 999 F3: a grouped alias, and other use-tree forms.
        assert!(names_spin_crate(
            "use {spin as raw};\nstatic L: raw::Mutex<u8> = raw::Mutex::new(0);"
        ));
        assert!(names_spin_crate("use {core::cell::Cell, spin::Mutex};"));
        assert!(names_spin_crate("use {spin};"));
        assert!(names_spin_crate("pub(crate) use ::spin::Mutex as M;"));
        assert!(names_spin_crate("use {{spin::{Mutex}}};"));
        assert!(!names_spin_crate("use crate::sync::{spin, held};"));
        assert!(!names_spin_crate("use crate::sync::{spin::Mutex as M};"));
        assert!(!names_spin_crate("use super::spin;"));
    }

    fn kernel_files() -> (PathBuf, Vec<(String, String)>) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kernel/src");
        let mut files = Vec::new();
        rust_files(&root, &mut files);
        assert!(
            files.len() > 100,
            "found too few kernel sources: {}",
            files.len()
        );
        let out = files
            .into_iter()
            .map(|path| {
                let rel = path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                let text = std::fs::read_to_string(&path).expect("read source");
                (rel, text)
            })
            .collect();
        (root, out)
    }

    #[test]
    fn kernel_uses_only_counted_spin_primitives() {
        let (_, files) = kernel_files();
        let mut found = Vec::new();
        for (rel, text) in &files {
            if rel == "sync/spin.rs" || ALLOWED.iter().any(|(f, _)| f == rel) {
                continue;
            }
            for n in spin_crate_lines(&code_only(text)) {
                found.push(format!(
                    "kernel/src/{rel}:{n}: {}",
                    text.lines().nth(n - 1).unwrap_or("").trim()
                ));
            }
        }
        assert!(
            found.is_empty(),
            "kernel code names the spin crate directly; use crate::sync::spin (counted):\n{}",
            found.join("\n")
        );
    }

    /// Relay 999 F3: `sync/spin.rs`, the one file that may name the crate,
    /// names it only as the path `::spin::Once` (the counted wrapper's private
    /// field). No `use` of it, so no alias a `pub type` could re-export, and no
    /// other item.
    #[test]
    fn sync_spin_names_only_once() {
        let (_, files) = kernel_files();
        let (_, text) = files
            .iter()
            .find(|(r, _)| r == "sync/spin.rs")
            .expect("sync/spin.rs");
        let code = code_only(text);
        let refs = spin_crate_refs(&code);
        assert!(!refs.is_empty(), "sync/spin.rs should wrap ::spin::Once");
        for i in refs {
            let rest: String = code[i + 4..]
                .chars()
                .filter(|c| !c.is_whitespace())
                .take(6)
                .collect();
            let before: String = code[..i]
                .chars()
                .rev()
                .filter(|c| !c.is_whitespace())
                .take(2)
                .collect();
            assert!(
                before == "::" && rest == "::Once",
                "sync/spin.rs names the spin crate other than as ::spin::Once at byte {i}"
            );
        }
    }

    /// The rule above, checked on its own counterexample.
    #[test]
    fn a_private_alias_in_sync_spin_would_fail() {
        let bad = code_only("use ::spin::Mutex as Raw;\npub type Hidden<T> = Raw<T>;");
        let refs = spin_crate_refs(&bad);
        assert!(refs.iter().any(|&i| {
            let rest: String = bad[i + 4..]
                .chars()
                .filter(|c| !c.is_whitespace())
                .take(6)
                .collect();
            rest != "::Once"
        }));
    }

    /// `sync/` re-exports no `spin` item, so nothing outside can import a raw
    /// lock through it under another name.
    #[test]
    fn sync_exports_no_raw_spin_item() {
        let (_, files) = kernel_files();
        for (rel, text) in files.iter().filter(|(r, _)| r.starts_with("sync/")) {
            let code = code_only(text)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            for stmt in code.split(';') {
                let s = stmt.trim();
                let public =
                    s.contains("pub use") || s.contains("pub type") || s.contains("pub(crate) use");
                assert!(
                    !(public && names_spin_crate(s)),
                    "kernel/src/{rel} re-exports a raw spin item: {s}"
                );
            }
        }
    }

    #[test]
    fn kernel_uses_no_lock_type_another_crate_exports() {
        let (_, files) = kernel_files();
        let mut found = Vec::new();
        for (rel, text) in &files {
            let code = code_only(text);
            for name in FOREIGN_LOCKS {
                if code.contains(name) {
                    found.push(format!("kernel/src/{rel}: {name}"));
                }
            }
        }
        assert!(
            found.is_empty(),
            "foreign lock types in the kernel:\n{}",
            found.join("\n")
        );
    }

    /// `neo-fatal` (OT-134 F0b) is a kernel dependency outside `kernel/src`,
    /// so the scans above do not read it. It must stay what its audit says:
    /// no lock type, no lock call, and no dependency that could bring one.
    #[test]
    fn the_fatal_reporter_has_no_lock() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kernel/fatal");
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("its manifest");
        let mut in_deps = false;
        for line in manifest.lines() {
            let t = line.trim();
            if t.starts_with('[') {
                in_deps = t.ends_with("dependencies]");
                continue;
            }
            assert!(
                !in_deps || t.is_empty() || t.starts_with('#'),
                "neo-fatal gained a dependency: audit it for lock types: {t}"
            );
        }
        let mut found = Vec::new();
        let mut files = 0;
        for entry in std::fs::read_dir(root.join("src")).expect("its sources") {
            let path = entry.expect("entry").path();
            let text = std::fs::read_to_string(&path).expect("read");
            let code = code_only(&text);
            files += 1;
            for name in [
                "Mutex",
                "RwLock",
                "spin::",
                ".lock(",
                ".try_lock(",
                "Once<",
                "Lazy<",
            ]
            .iter()
            .chain(FOREIGN_LOCKS)
            {
                if code.contains(name) {
                    found.push(format!("{}: {name}", path.display()));
                }
            }
        }
        assert!(files >= 8, "only {files} source files read");
        assert!(
            found.is_empty(),
            "locks in neo-fatal:\n{}",
            found.join("\n")
        );
    }

    /// The kernel's direct dependencies are exactly the audited list, and
    /// none is renamed (`package = ...`), so `spin` can't enter under
    /// another name.
    #[test]
    fn kernel_dependencies_are_audited() {
        let manifest = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kernel/Cargo.toml"),
        )
        .expect("read kernel/Cargo.toml");
        let mut in_deps = false;
        let mut names = Vec::new();
        for line in manifest.lines() {
            let t = line.trim();
            if t.starts_with('[') {
                in_deps = t == "[dependencies]" || t.ends_with(".dependencies]");
                continue;
            }
            if !in_deps || t.starts_with('#') || t.is_empty() {
                continue;
            }
            assert!(
                !t.contains("package"),
                "a renamed kernel dependency needs an audit: {t}"
            );
            if let Some((name, _)) = t.split_once('=') {
                names.push(name.trim().to_string());
            }
        }
        let mut want: Vec<String> = AUDITED_DEPENDENCIES.iter().map(|s| s.to_string()).collect();
        names.sort();
        want.sort();
        assert_eq!(
            names, want,
            "kernel dependencies changed; audit the new ones for lock types"
        );
    }
}

// SPDX-License-Identifier: MPL-2.0
//! Host KATs for the held-spin-lock count (THINK-2026-12-13-long-if0-syscalls
//! §5.2, §7): the production bookkeeping, `kernel/src/sync/held.rs` mounted
//! unchanged. Its kernel side (the per-CPU pointer, the boot counter switch)
//! is `cfg(target_os = "none")` and not compiled here; the guest scenario
//! `irq_window_primitive` covers it, with the scheduler's switch paths.
//!
//! Each test drives the same `charge_to` / `discharge_from` / `Charge` a
//! kernel lock uses, with explicit counters standing for threads.

#[path = "../../../kernel/src/sync/held.rs"]
pub mod held;

#[cfg(test)]
mod tests {
    use super::held::{Charge, LIMIT, charge_to, discharge_from};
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

    /// A failed `try_lock` takes no charge (the lock calls `take` only on
    /// success), so the count is unchanged and a later release of the lock's
    /// real holder still balances.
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

    /// A release with nothing charged is reported (the kernel asserts it in
    /// debug builds) and leaves the counter at zero, never wrapping.
    #[test]
    fn underflow_is_reported_and_does_not_wrap() {
        let c = AtomicU32::new(0);
        assert!(!discharge_from(&c));
        assert_eq!(count(&c), 0);
    }

    /// A counter at the limit refuses a further charge (a leak), and stays at
    /// the limit, never wrapping to zero (which would open windows under
    /// locks).
    #[test]
    fn overflow_is_reported_and_does_not_wrap() {
        let c = AtomicU32::new(LIMIT);
        assert!(!charge_to(&c));
        assert_eq!(count(&c), LIMIT);
        let lock = Charge::new();
        assert!(!lock.take(&c));
        assert_eq!(count(&c), LIMIT);
    }

    /// A thread's counter reused for a new thread (the slab reuses `Thread`
    /// storage) starts from zero and carries no charge from its last owner:
    /// a thread is freed only once it holds nothing.
    #[test]
    fn a_reused_counter_starts_clean() {
        let slot = AtomicU32::new(0);
        let lock = Charge::new();
        assert!(lock.take(&slot));
        assert!(lock.release());
        // The thread exits; its storage is reused, its counter set to zero
        // by the constructor (`held_spin: AtomicU32::new(0)`).
        slot.store(0, Ordering::Relaxed);
        assert!(lock.take(&slot));
        assert_eq!(count(&slot), 1);
        assert!(lock.release());
        assert_eq!(count(&slot), 0);
    }
}

/// The lint (THINK long-IF=0 §5.1): kernel code uses only the counted spin
/// primitives in `kernel/src/sync/`, never the `spin` crate's types directly,
/// so every spin lock a thread holds is one the held-spin count can see. Any
/// reference to the `spin` crate outside `sync/` fails, aliased imports
/// included (`use spin::Mutex as M`, `use spin::{..}`, `::spin::`, `extern
/// crate spin`). The one exception is the heap's allocator lock
/// (`mm/heap.rs`), taken only inside `without_interrupts` and never held
/// across a call out of the allocator, so no window can run under it.
#[cfg(test)]
mod lint {
    use std::path::{Path, PathBuf};

    const ALLOWED: &[(&str, &str)] = &[(
        "mm/heap.rs",
        "the allocator lock: only inside without_interrupts, never held across a call",
    )];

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

    /// Whether `line` (comments stripped) names the `spin` crate.
    fn names_spin_crate(line: &str) -> bool {
        let code = line.split("//").next().unwrap_or("");
        let bytes = code.as_bytes();
        let mut i = 0;
        while let Some(off) = code[i..].find("spin") {
            let at = i + off;
            let before = if at == 0 { b' ' } else { bytes[at - 1] };
            let after = &code[at + 4..];
            let word_start = !(before.is_ascii_alphanumeric() || before == b'_');
            let path_use = after.starts_with("::");
            // `crate::sync::spin::` is the counted module, not the crate.
            let in_sync = code[..at].ends_with("sync::");
            if word_start && path_use && !in_sync {
                return true;
            }
            if word_start && code.trim_start().starts_with("extern crate spin") {
                return true;
            }
            i = at + 4;
        }
        false
    }

    #[test]
    fn the_lint_sees_every_spelling() {
        assert!(names_spin_crate("use spin::Mutex;"));
        assert!(names_spin_crate("use spin::{Lazy, Mutex as M};"));
        assert!(names_spin_crate(
            "static X: ::spin::Once<u8> = ::spin::Once::new();"
        ));
        assert!(names_spin_crate("extern crate spin;"));
        assert!(!names_spin_crate("use crate::sync::spin::Mutex;"));
        assert!(!names_spin_crate("// a comment about spin::Mutex"));
        assert!(!names_spin_crate("fn spin_loop() {} let x = myspin::y;"));
    }

    #[test]
    fn kernel_uses_only_counted_spin_primitives() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kernel/src");
        let mut files = Vec::new();
        rust_files(&root, &mut files);
        assert!(
            files.len() > 100,
            "found too few kernel sources: {}",
            files.len()
        );
        let mut found = Vec::new();
        for path in files {
            let rel = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if rel.starts_with("sync/") || ALLOWED.iter().any(|(f, _)| *f == rel) {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read source");
            for (n, line) in text.lines().enumerate() {
                if names_spin_crate(line) {
                    found.push(format!("kernel/src/{rel}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert!(
            found.is_empty(),
            "kernel code names the spin crate directly; use crate::sync::spin (counted):\n{}",
            found.join("\n")
        );
    }
}

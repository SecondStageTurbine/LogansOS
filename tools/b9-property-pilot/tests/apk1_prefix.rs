// SPDX-License-Identifier: MPL-2.0
//! Does a property test find review finding F2? The decoder under test is
//! `APK1` as it stood before the fix (`src/apk1_prefix.rs`, commit
//! `c1333a09`): it accepted a picked path with `..` in it, a relative path,
//! and a path outside `/neofs/`. A reviewer found that by reading.
//!
//! The property is the one the pilot proposes for every format, "every
//! field's bounds hold on whatever decode accepts", with the path's bound
//! written from the THINK's words (absolute, under `/neofs/`, no `.` or `..`
//! component), not from any decoder. It is split in two so the answer for
//! `..` is separate from the answer for a relative path.
//!
//! Three generators, each with both libraries, under a fixed seed:
//!
//! - **any bytes**: what a fuzzer without a corpus starts from;
//! - **a laid-out record with any printable path**: the header written field
//!   by field, always valid;
//! - **a laid-out record with a path built from components** under
//!   `/neofs/`, where a component is a name, `.`, `..` or empty.
//!
//! Each test asserts what happened, so the table in the PR is checked by
//! `cargo test`, and prints it (`cargo test -- --nocapture`).

use std::cell::Cell;
use std::time::Instant;

use b9_property_pilot::apk1_prefix::{Outcome, decode};

const SEED: u64 = 0x4239_2050_494c_4f54;

/// Absolute, under `/neofs/`, and naming something.
fn under_neofs(path: &str) -> bool {
    path.strip_prefix("/neofs/")
        .is_some_and(|rest| !rest.is_empty())
}

/// No `.` or `..` component (a folder's one trailing `/` is allowed).
fn no_dot_components(path: &str) -> bool {
    let path = path.strip_suffix('/').unwrap_or(path);
    path.split('/').all(|c| c != "." && c != "..")
}

/// The picked path `bytes` decodes to, if the decoder accepts it as a pick.
fn accepted_pick(bytes: &[u8]) -> Option<String> {
    match decode(bytes) {
        Ok((_, Outcome::Picked { path, .. })) => Some(path),
        _ => None,
    }
}

/// An `APK1` pick laid out from the format's table: magic, version 1, the
/// mode, outcome 0, standing, reserved 0, the path's length, the path.
fn layout(mode: u8, standing: bool, path: &str) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"APK1");
    b.extend_from_slice(&1u16.to_le_bytes());
    b.push(mode);
    b.push(0);
    b.push(u8::from(standing));
    b.push(0);
    b.extend_from_slice(&(path.len() as u16).to_le_bytes());
    b.extend_from_slice(path.as_bytes());
    b
}

/// The path of a laid-out record (for printing a counterexample).
fn path_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.get(12..).unwrap_or_default()).into_owned()
}

/// What one experiment found.
#[derive(Debug)]
struct Found {
    /// Inputs tried before the first failing one (`None`: no failure).
    first_failure_at: Option<u64>,
    /// How many of the inputs tried the decoder accepted as a pick.
    accepted: u64,
    /// The shrunk counterexample's path.
    shrunk_path: Option<String>,
    millis: u128,
}

fn print(library: &str, generator: &str, property: &str, found: &Found) {
    println!(
        "{library:9} | {generator:28} | {property:18} | first failure at input {:?}, {} accepted, shrunk path {:?}, {} ms",
        found.first_failure_at, found.accepted, found.shrunk_path, found.millis
    );
}

mod with_proptest {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed, TestError, TestRunner};

    pub fn any_bytes() -> impl Strategy<Value = Vec<u8>> {
        proptest::collection::vec(any::<u8>(), 0..64)
    }

    pub fn printable_path() -> impl Strategy<Value = Vec<u8>> {
        (1u8..=3, any::<bool>(), "[ -~]{1,40}")
            .prop_map(|(mode, standing, path)| layout(mode, standing, &path))
    }

    pub fn component_path() -> impl Strategy<Value = Vec<u8>> {
        let component = prop_oneof![
            5 => "[a-z]{1,6}",
            1 => Just(String::from("..")),
            1 => Just(String::from(".")),
            1 => Just(String::new()),
        ];
        (
            1u8..=3,
            any::<bool>(),
            proptest::collection::vec(component, 1..5),
        )
            .prop_map(|(mode, standing, components)| {
                layout(mode, standing, &format!("/neofs/{}", components.join("/")))
            })
    }

    pub fn run(
        strategy: impl Strategy<Value = Vec<u8>>,
        cases: u32,
        holds: impl Fn(&str) -> bool,
    ) -> Found {
        let mut runner = TestRunner::new(Config {
            cases,
            rng_seed: RngSeed::Fixed(SEED),
            failure_persistence: None,
            ..Config::default()
        });
        let (tried, accepted) = (Cell::new(0u64), Cell::new(0u64));
        let first = Cell::new(None);
        let start = Instant::now();
        let result = runner.run(&strategy, |bytes| {
            if let Some(path) = accepted_pick(&bytes) {
                if first.get().is_none() {
                    accepted.set(accepted.get() + 1);
                }
                if !holds(&path) {
                    if first.get().is_none() {
                        first.set(Some(tried.get()));
                    }
                    return Err(TestCaseError::fail("accepted a path outside the bound"));
                }
            }
            tried.set(tried.get() + 1);
            Ok(())
        });
        let shrunk_path = match result {
            Ok(()) => None,
            Err(TestError::Fail(_, bytes)) => Some(path_of(&bytes)),
            Err(e) => panic!("the run aborted: {e}"),
        };
        Found {
            first_failure_at: first.get(),
            accepted: accepted.get(),
            shrunk_path,
            millis: start.elapsed().as_millis(),
        }
    }
}

mod with_ephyra {
    use super::*;
    use ephyra::Status;
    use ephyra::prelude::*;

    pub fn any_bytes(g: &mut Source) -> Vec<u8> {
        let len = g.int(0usize..64);
        (0..len).map(|_| g.int(0u8..=255)).collect()
    }

    fn header(g: &mut Source) -> (u8, bool) {
        (g.int(1u8..=3), g.bool())
    }

    pub fn printable_path(g: &mut Source) -> Vec<u8> {
        let (mode, standing) = header(g);
        let len = g.int(1usize..=40);
        let path: String = (0..len).map(|_| char::from(g.int(0x20u8..0x7f))).collect();
        layout(mode, standing, &path)
    }

    pub fn component_path(g: &mut Source) -> Vec<u8> {
        let (mode, standing) = header(g);
        let count = g.int(1usize..5);
        let components: Vec<String> = (0..count)
            .map(|_| match *g.weighted(&[(5, 0u8), (1, 1), (1, 2), (1, 3)]) {
                0 => {
                    let len = g.int(1usize..=6);
                    (0..len).map(|_| char::from(g.int(b'a'..=b'z'))).collect()
                }
                1 => String::from(".."),
                2 => String::from("."),
                _ => String::new(),
            })
            .collect();
        layout(mode, standing, &format!("/neofs/{}", components.join("/")))
    }

    /// A shrinker for a laid-out record: the same header with a shorter
    /// path (a character dropped, at each position). A closure generator has
    /// no shrinker of its own in ephyra; the library's position is that the
    /// test's author writes one, so this is the one the pilot wrote. It is
    /// deliberately the obvious one, and it leaves the component generator's
    /// support (it can drop the `/neofs/` prefix): see the last test.
    fn shorter_paths(bytes: &[u8]) -> Vec<Vec<u8>> {
        let Some(path) = bytes.get(12..) else {
            return Vec::new();
        };
        let Ok(path) = std::str::from_utf8(path) else {
            return Vec::new();
        };
        (0..path.len())
            .map(|drop| {
                let mut shorter = String::from(&path[..drop]);
                shorter.push_str(&path[drop + 1..]);
                layout(bytes[6], bytes[8] == 1, &shorter)
            })
            .collect()
    }

    pub fn run(
        generator: fn(&mut Source) -> Vec<u8>,
        shrink: bool,
        tests: u64,
        holds: impl Fn(&str) -> bool,
    ) -> Found {
        let config = Config::default().tests(tests).seed(SEED).no_regressions();
        let (tried, accepted) = (Cell::new(0u64), Cell::new(0u64));
        let first = Cell::new(None);
        let start = Instant::now();
        let property = |bytes: Vec<u8>| {
            if let Some(path) = accepted_pick(&bytes) {
                if first.get().is_none() {
                    accepted.set(accepted.get() + 1);
                }
                if !holds(&path) {
                    if first.get().is_none() {
                        first.set(Some(tried.get()));
                    }
                    return false;
                }
            }
            tried.set(tried.get() + 1);
            true
        };
        let report = if shrink {
            let generator = generator.with_shrink(
                |bytes: &Vec<u8>, visit: &mut dyn FnMut(Vec<u8>) -> std::ops::ControlFlow<()>| {
                    for candidate in shorter_paths(bytes) {
                        visit(candidate)?;
                    }
                    std::ops::ControlFlow::Continue(())
                },
            );
            check(&config, generator, property)
        } else {
            check(&config, generator, property)
        };
        let shrunk_path = match report.status {
            Status::Passed => None,
            Status::Failed => {
                let failure = report.failure.as_ref().expect("a failed run has a failure");
                // The report holds the counterexample's `Debug` text.
                let bytes: Vec<u8> = failure
                    .counterexample()
                    .debug
                    .trim_matches(['[', ']'])
                    .split(", ")
                    .map(|n| n.parse().expect("a byte"))
                    .collect();
                Some(path_of(&bytes))
            }
            other => panic!("the run ended {other:?}"),
        };
        Found {
            first_failure_at: first.get(),
            accepted: accepted.get(),
            shrunk_path,
            millis: start.elapsed().as_millis(),
        }
    }
}

fn both(path: &str) -> bool {
    under_neofs(path) && no_dot_components(path)
}

/// Any bytes find nothing: not one of 100,000 inputs gets past the magic, so
/// the property never sees an accepted record. A property over unstructured
/// input says nothing about this decoder, with either library.
#[test]
fn any_bytes_find_nothing() {
    let found = with_proptest::run(with_proptest::any_bytes(), 100_000, both);
    print("proptest", "any bytes", "both bounds", &found);
    assert_eq!((found.first_failure_at, found.accepted), (None, 0));

    let found = with_ephyra::run(with_ephyra::any_bytes, false, 100_000, both);
    print("ephyra", "any bytes", "both bounds", &found);
    assert_eq!((found.first_failure_at, found.accepted), (None, 0));
}

/// A laid-out record with any printable path fails "under `/neofs/`" on its
/// first input: the decoder accepted every printable path. Both libraries
/// shrink it to a one-character path.
#[test]
fn a_printable_path_shows_a_relative_path_at_once() {
    let found = with_proptest::run(with_proptest::printable_path(), 10_000, under_neofs);
    print(
        "proptest",
        "layout, printable path",
        "under /neofs/",
        &found,
    );
    assert_eq!(found.first_failure_at, Some(0));
    assert_eq!(found.shrunk_path.as_deref(), Some("a"));

    let found = with_ephyra::run(with_ephyra::printable_path, true, 10_000, under_neofs);
    print("ephyra", "layout, printable path", "under /neofs/", &found);
    assert_eq!(found.first_failure_at, Some(0));
    assert_eq!(found.shrunk_path.map(|p| p.len()), Some(1));
}

/// The same generator against "no `.` or `..` component" alone: a random
/// printable path rarely has one, so it takes hundreds to thousands of
/// inputs (still milliseconds), and each library shrinks to a bare `..` or
/// `.`. The bug is found; the counterexample isn't the path a reviewer
/// would write.
#[test]
fn a_printable_path_shows_a_dot_component_after_many_inputs() {
    let found = with_proptest::run(with_proptest::printable_path(), 100_000, no_dot_components);
    print("proptest", "layout, printable path", "no . or ..", &found);
    assert!(
        found
            .first_failure_at
            .is_some_and(|n| (100..10_000).contains(&n))
    );
    assert_eq!(found.shrunk_path.as_deref(), Some(".."));

    let found = with_ephyra::run(
        with_ephyra::printable_path,
        true,
        100_000,
        no_dot_components,
    );
    print("ephyra", "layout, printable path", "no . or ..", &found);
    assert!(
        found
            .first_failure_at
            .is_some_and(|n| (100..10_000).contains(&n))
    );
    assert_eq!(found.shrunk_path.as_deref(), Some("."));
}

/// Paths built from components under `/neofs/`: F2 itself, within the first
/// two inputs. proptest shrinks inside the generator and gives `/neofs/..`,
/// the review's own example. ephyra with the pilot's shrinker gives `.`: the
/// shrinker dropped the prefix, so its counterexample is outside what the
/// generator makes (ephyra's `check_shrinker` exists to catch that; the
/// author must run it). Without a shrinker ephyra reports the input as drawn.
#[test]
fn a_component_path_shows_dot_dot_under_neofs_at_once() {
    let found = with_proptest::run(with_proptest::component_path(), 10_000, no_dot_components);
    print("proptest", "layout, component path", "no . or ..", &found);
    assert!(found.first_failure_at.is_some_and(|n| n < 10));
    assert_eq!(found.shrunk_path.as_deref(), Some("/neofs/.."));

    let found = with_ephyra::run(with_ephyra::component_path, true, 10_000, no_dot_components);
    print("ephyra", "layout, component path", "no . or ..", &found);
    assert!(found.first_failure_at.is_some_and(|n| n < 10));
    assert_eq!(found.shrunk_path.as_deref(), Some("."));

    let found = with_ephyra::run(
        with_ephyra::component_path,
        false,
        10_000,
        no_dot_components,
    );
    print(
        "ephyra",
        "component path, no shrinker",
        "no . or ..",
        &found,
    );
    assert!(found.first_failure_at.is_some_and(|n| n < 10));
    let unshrunk = found.shrunk_path.expect("a counterexample");
    assert!(unshrunk.starts_with("/neofs/") && !no_dot_components(&unshrunk));
}

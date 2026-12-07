// SPDX-License-Identifier: MPL-2.0
//! The curve25519-dalek serial-backend pin (OT-129, rung 2b.0).
//!
//! `curve25519-dalek` picks its arithmetic by CPU unless it is built with
//! `--cfg curve25519_dalek_backend="serial"`: a SIMD backend at build time,
//! AVX2 or AVX-512 at run time. Size, stack and timing would then depend on
//! the machine, and the gate runs on one machine. So every image sets the
//! flag, for every target it builds, in its own `.cargo/config.toml`. That
//! file is read by every build started in the image's directory, through
//! xtask or not.
//!
//! `signed-manifest-core` refuses to compile for an image target without the
//! flag. This test covers the images that link curve25519 some other way
//! (TLS's X25519, through `libneo`), and the images that don't link it yet.
//!
//! What it checks, for the kernel and for every userland crate that links a
//! binary or has a cargo config of its own:
//! - the crate has a `.cargo/config.toml` (an image added without one is
//!   reported, not skipped);
//! - the config has at least one `[target.*]` section;
//! - every `[target.*]` section has the pin **inside its `rustflags`
//!   array**. The same text under another key (`rustdocflags`), in a
//!   comment, or in another section does not count.
//!
//! **What it does not cover:** a build started outside the image's directory
//! (`cargo build --manifest-path userland/x/Cargo.toml` from the repository
//! root) does not read the image's config at all. No checked-in build does
//! that; for a crate that links the verifier, `signed-manifest-core`'s
//! compile-time check stops it.

use std::fs;
use std::path::Path;

use super::workspace_root;

/// The pin's two array elements, as each config writes them.
const PIN: [&str; 2] = ["\"--cfg\"", "'curve25519_dalek_backend=\"serial\"'"];
/// The line to add, for the failure message.
const PIN_LINE: &str = r#""--cfg", 'curve25519_dalek_backend="serial"',"#;

/// A section header: `[name]`, not `[[name]]`.
fn section_header(line: &str) -> Option<&str> {
    let line = line.trim();
    (line.starts_with('[') && !line.starts_with("[[") && line.ends_with(']'))
        .then(|| &line[1..line.len() - 1])
}

/// The elements of the `rustflags` array in a section's lines, or `None`
/// when the section has no `rustflags` key. Comment lines are not part of
/// the array. Only the key `rustflags` counts: `rustdocflags` is another key.
fn rustflags(section: &[&str]) -> Option<Vec<String>> {
    let mut lines = section
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.starts_with('#'));
    let after_key = lines.by_ref().find_map(|line| {
        let rest = line.strip_prefix("rustflags")?.trim_start();
        Some(rest.strip_prefix('=')?.trim_start().to_owned())
    })?;
    // The array's text: from its `[` to its `]`, across lines.
    let mut text = after_key.strip_prefix('[')?.to_owned();
    while !text.contains(']') {
        text.push('\n');
        text.push_str(lines.next()?);
    }
    let text = &text[..text.find(']')?];
    Some(
        text.split(',')
            .map(|element| element.trim().to_owned())
            .filter(|element| !element.is_empty())
            .collect(),
    )
}

/// The `[target.*]` sections of a cargo config whose `rustflags` array does
/// not hold the pin (its two elements, adjacent and in order).
fn sections_without_pin(config: &str) -> Vec<String> {
    let lines: Vec<&str> = config.lines().collect();
    let headers: Vec<(usize, &str)> = lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| section_header(line).map(|name| (at, name)))
        .collect();
    let mut missing = Vec::new();
    for (index, &(start, name)) in headers.iter().enumerate() {
        if !name.starts_with("target.") {
            continue;
        }
        let end = headers.get(index + 1).map_or(lines.len(), |&(at, _)| at);
        let pinned = rustflags(&lines[start + 1..end])
            .is_some_and(|flags| flags.windows(2).any(|pair| pair == PIN));
        if !pinned {
            missing.push(format!("[{name}]"));
        }
    }
    missing
}

/// What is wrong with one image's cargo config (`None`: the crate has no
/// `.cargo/config.toml`).
fn config_problems(config: Option<&str>) -> Vec<String> {
    let Some(config) = config else {
        return vec!["no .cargo/config.toml: an image must have one, with the pin".into()];
    };
    if !config
        .lines()
        .filter_map(section_header)
        .any(|name| name.starts_with("target."))
    {
        return vec!["no [target.*] section to carry the pin".into()];
    }
    sections_without_pin(config)
        .into_iter()
        .map(|section| format!("{section} lacks the pin in its rustflags"))
        .collect()
}

/// Is a userland crate an image: does it link a binary, or have a cargo
/// config of its own? A library in the root workspace is neither; it is
/// built as part of an image and takes that image's flags.
fn is_image_crate(has_binary: bool, has_config: bool) -> bool {
    has_binary || has_config
}

/// Does the crate at `dir` declare a binary target?
fn has_binary(dir: &Path) -> bool {
    dir.join("src/main.rs").is_file()
        || dir.join("src/bin").is_dir()
        || fs::read_to_string(dir.join("Cargo.toml"))
            .is_ok_and(|manifest| manifest.lines().any(|line| line.trim() == "[[bin]]"))
}

#[test]
fn every_image_pins_the_serial_backend() {
    let root = workspace_root();
    let mut crates = vec![root.join("kernel")];
    for entry in fs::read_dir(root.join("userland")).expect("userland/ is readable") {
        let dir = entry.expect("a userland entry").path();
        if dir.join("Cargo.toml").is_file() {
            crates.push(dir);
        }
    }
    crates.sort();
    let mut images = 0;
    let mut bad = Vec::new();
    for dir in &crates {
        let config = fs::read_to_string(dir.join(".cargo/config.toml")).ok();
        if !is_image_crate(has_binary(dir), config.is_some()) {
            continue;
        }
        images += 1;
        let name = dir.strip_prefix(&root).unwrap_or(dir).display().to_string();
        for problem in config_problems(config.as_deref()) {
            bad.push(format!("{name}: {problem}"));
        }
    }
    // The kernel and 19 userland images when this was written. A lower
    // count means the walk broke, not that images went away.
    assert!(images >= 20, "found only {images} images");
    assert!(
        bad.is_empty(),
        "add this line to the rustflags array of every [target.*] section of the image's \
         .cargo/config.toml:\n    {PIN_LINE}\n{}",
        bad.join("\n")
    );
}

#[test]
fn a_config_without_the_pin_is_reported() {
    let pin = PIN_LINE;
    let unpinned = "[build]\ntarget = \"x.json\"\n\n[target.x]\nrustflags = [\n    \"-C\", \"link-arg=-static\",\n]\n";
    assert_eq!(sections_without_pin(unpinned), ["[target.x]"]);

    // The pin in one section does not cover another.
    let half = format!("[target.x]\nrustflags = [\n    {pin}\n]\n[target.y]\nrustflags = []\n");
    assert_eq!(sections_without_pin(&half), ["[target.y]"]);

    // A commented-out pin, or another backend, is not the pin.
    let commented = format!("[target.x]\nrustflags = [\n    # {pin}\n]\n");
    assert_eq!(sections_without_pin(&commented), ["[target.x]"]);
    let simd =
        "[target.x]\nrustflags = [\n    \"--cfg\", 'curve25519_dalek_backend=\"simd\"',\n]\n";
    assert_eq!(sections_without_pin(simd), ["[target.x]"]);

    let pinned = format!("[target.x]\nrustflags = [\n    {pin}\n    \"-C\", \"opt-level=2\",\n]\n");
    assert!(sections_without_pin(&pinned).is_empty());
    // On one line, and after other flags.
    let inline = "[target.x]\nrustflags = [\"-C\", \"opt-level=2\", \"--cfg\", 'curve25519_dalek_backend=\"serial\"']\n";
    assert!(sections_without_pin(inline).is_empty());
}

#[test]
fn the_pin_under_another_key_is_not_the_pin() {
    // Relay 775: the pin's text under `rustdocflags`, with `rustflags`
    // empty. A real build gets no pin.
    let rustdoc = "[target.x86_64-neoplutarch-user]\nrustdocflags = [\"--cfg\", 'curve25519_dalek_backend=\"serial\"']\nrustflags = []\n";
    assert_eq!(
        sections_without_pin(rustdoc),
        ["[target.x86_64-neoplutarch-user]"]
    );
    // The same over several lines, and with no `rustflags` key at all.
    let pin = PIN_LINE;
    let spread = format!("[target.x]\nrustdocflags = [\n    {pin}\n]\nrustflags = [\n]\n");
    assert_eq!(sections_without_pin(&spread), ["[target.x]"]);
    let no_key = format!("[target.x]\nrustdocflags = [\n    {pin}\n]\n");
    assert_eq!(sections_without_pin(&no_key), ["[target.x]"]);
    // The pin's text after the array has closed.
    let after = format!("[target.x]\nrustflags = [\n]\nlinker = \"x\" # {pin}\n");
    assert_eq!(sections_without_pin(&after), ["[target.x]"]);
    // The two elements apart, or in the other order, are not the pin.
    let apart =
        "[target.x]\nrustflags = [\"--cfg\", \"other\", 'curve25519_dalek_backend=\"serial\"']\n";
    assert_eq!(sections_without_pin(apart), ["[target.x]"]);
    let swapped = "[target.x]\nrustflags = ['curve25519_dalek_backend=\"serial\"', \"--cfg\"]\n";
    assert_eq!(sections_without_pin(swapped), ["[target.x]"]);
    // A different key that only starts the same way.
    let prefix = format!("[target.x]\nrustflags_extra = [\n    {pin}\n]\n");
    assert_eq!(sections_without_pin(&prefix), ["[target.x]"]);
}

#[test]
fn an_image_without_a_config_is_reported_not_skipped() {
    // Relay 775: a new image with a binary and no `.cargo/config.toml`.
    assert!(is_image_crate(true, false));
    assert_eq!(config_problems(None).len(), 1);
    assert!(config_problems(None)[0].contains("no .cargo/config.toml"));
    // A library of the workspace is not an image; a crate with a config is.
    assert!(!is_image_crate(false, false));
    assert!(is_image_crate(false, true));
    // A config with no target section, and one that is right.
    assert_eq!(
        config_problems(Some("[build]\ntarget = \"x.json\"\n")).len(),
        1
    );
    let pinned = format!("[target.x]\nrustflags = [\n    {PIN_LINE}\n]\n");
    assert!(config_problems(Some(&pinned)).is_empty());

    // On a real tree: a crate with a `src/main.rs` and nothing else.
    let dir = std::env::temp_dir().join(format!("serial-pin-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("a scratch crate");
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").expect("its manifest");
    assert!(!has_binary(&dir));
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").expect("its main");
    assert!(has_binary(&dir));
    fs::remove_file(dir.join("src/main.rs")).expect("remove main");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"x\"\n\n[[bin]]\nname = \"y\"\npath = \"y.rs\"\n",
    )
    .expect("a [[bin]] manifest");
    assert!(has_binary(&dir));
    let _ = fs::remove_dir_all(&dir);
}

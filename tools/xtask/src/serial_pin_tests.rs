// SPDX-License-Identifier: MPL-2.0
//! The curve25519-dalek serial-backend pin (OT-129, rung 2b.0).
//!
//! `curve25519-dalek` picks its arithmetic by CPU unless it is built with
//! `--cfg curve25519_dalek_backend="serial"`: a SIMD backend at build time,
//! AVX2 or AVX-512 at run time. Size, stack and timing would then depend on
//! the machine, and the gate runs on one machine. So every image sets the
//! flag, for every target it builds, in its own `.cargo/config.toml`. That
//! file is read by every build of the image, through xtask or not.
//!
//! `signed-manifest-core` refuses to compile for an image target without the
//! flag. This test covers the images that link curve25519 some other way
//! (TLS's X25519, through `libneo`), and the images that don't link it yet.

use std::fs;
use std::path::{Path, PathBuf};

use super::workspace_root;

/// The pin, exactly as each config writes it (one line of `rustflags`).
const PIN: &str = r#""--cfg", 'curve25519_dalek_backend="serial"',"#;

/// The `[target.*]` sections of a cargo config that lack the pin.
fn sections_without_pin(config: &str) -> Vec<String> {
    let mut missing = Vec::new();
    let mut current: Option<(String, bool)> = None;
    let mut close = |section: Option<(String, bool)>| {
        if let Some((name, false)) = section {
            missing.push(name);
        }
    };
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') && !line.starts_with("[[") && line.ends_with(']') {
            close(current.take());
            if line.starts_with("[target.") {
                current = Some((line.to_owned(), false));
            }
        } else if let Some((_, pinned)) = current.as_mut() {
            *pinned |= line == PIN;
        }
    }
    close(current);
    missing
}

/// Every image's cargo config: the kernel's, and each userland directory's.
fn image_configs(root: &Path) -> Vec<PathBuf> {
    let mut configs = vec![root.join("kernel/.cargo/config.toml")];
    let userland = fs::read_dir(root.join("userland")).expect("userland/ is readable");
    for entry in userland {
        let config = entry
            .expect("a userland entry")
            .path()
            .join(".cargo/config.toml");
        if config.is_file() {
            configs.push(config);
        }
    }
    configs.sort();
    configs
}

#[test]
fn every_image_pins_the_serial_backend() {
    let root = workspace_root();
    let configs = image_configs(&root);
    // 1 kernel + 19 userland images when this was written. A lower count
    // means the walk broke, not that images went away.
    assert!(
        configs.len() >= 20,
        "found only {} image configs",
        configs.len()
    );
    let mut bad = Vec::new();
    for path in &configs {
        let text = fs::read_to_string(path).expect("an image config is readable");
        let name = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .display()
            .to_string();
        if !text.contains("[target.") {
            bad.push(format!("{name}: no [target.*] section to carry the pin"));
        }
        for section in sections_without_pin(&text) {
            bad.push(format!("{name}: {section} lacks the pin"));
        }
    }
    assert!(
        bad.is_empty(),
        "add this line to the section's rustflags:\n    {PIN}\n{}",
        bad.join("\n")
    );
}

#[test]
fn a_config_without_the_pin_is_reported() {
    let unpinned = "[build]\ntarget = \"x.json\"\n\n[target.x]\nrustflags = [\n    \"-C\", \"link-arg=-static\",\n]\n";
    assert_eq!(sections_without_pin(unpinned), ["[target.x]"]);

    // The pin in one section does not cover another.
    let half = format!("[target.x]\nrustflags = [\n    {PIN}\n]\n[target.y]\nrustflags = []\n");
    assert_eq!(sections_without_pin(&half), ["[target.y]"]);

    // A commented-out pin, or another backend, is not the pin.
    let commented = format!("[target.x]\nrustflags = [\n    # {PIN}\n]\n");
    assert_eq!(sections_without_pin(&commented), ["[target.x]"]);
    let simd =
        "[target.x]\nrustflags = [\n    \"--cfg\", 'curve25519_dalek_backend=\"simd\"',\n]\n";
    assert_eq!(sections_without_pin(simd), ["[target.x]"]);

    let pinned = format!("[target.x]\nrustflags = [\n    {PIN}\n    \"-C\", \"opt-level=2\",\n]\n");
    assert!(sections_without_pin(&pinned).is_empty());
}

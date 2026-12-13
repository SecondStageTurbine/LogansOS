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
//! - the config has at least one target table;
//! - every target table has the pin **inside its `rustflags`**. The same
//!   text under another key (`rustdocflags`), in a comment, or in another
//!   table does not count.
//!
//! Configs and manifests are **parsed as TOML** (relay 809): the first two
//! versions matched line text, and a header with a trailing comment hid a
//! table from them.
//!
//! **What it does not cover:** a build started outside the image's directory
//! (`cargo build --manifest-path userland/x/Cargo.toml` from the repository
//! root) does not read the image's config at all. No checked-in build does
//! that; for a crate that links the verifier, `signed-manifest-core`'s
//! compile-time check stops it.

use std::fs;
use std::path::Path;

use super::workspace_root;

/// The pin's two `rustflags` elements, as values (whatever quotes the
/// config writes them in).
const PIN: [&str; 2] = ["--cfg", "curve25519_dalek_backend=\"serial\""];
/// The line to add, for the failure message.
const PIN_LINE: &str = r#""--cfg", 'curve25519_dalek_backend="serial"',"#;

/// A `rustflags` value as cargo reads it: an array of strings, or one
/// string split on spaces. `None` for anything else.
fn rustflags(value: &toml::Value) -> Option<Vec<String>> {
    match value {
        toml::Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect(),
        toml::Value::String(flags) => Some(flags.split_whitespace().map(str::to_owned).collect()),
        _ => None,
    }
}

/// The target tables of a cargo config whose `rustflags` does not hold the
/// pin (its two elements, adjacent and in order), or `Err` when the text is
/// not TOML. The config is parsed, so a table is found however its header
/// is spelled: with a trailing comment, as a dotted key, or inline.
fn sections_without_pin(config: &str) -> Result<Vec<String>, String> {
    let config: toml::Table = config.parse().map_err(|e| format!("not TOML: {e}"))?;
    let Some(targets) = config.get("target") else {
        return Ok(Vec::new());
    };
    let targets = targets
        .as_table()
        .ok_or_else(|| String::from("`target` is not a table"))?;
    let mut missing = Vec::new();
    for (name, target) in targets {
        let pinned = target
            .get("rustflags")
            .and_then(rustflags)
            .is_some_and(|flags| flags.windows(2).any(|pair| pair == PIN));
        if !pinned {
            missing.push(format!("[target.{name}]"));
        }
    }
    Ok(missing)
}

/// How many target tables a config has (0 when it is not TOML).
fn target_count(config: &str) -> usize {
    config
        .parse::<toml::Table>()
        .ok()
        .and_then(|config| config.get("target")?.as_table().map(toml::Table::len))
        .unwrap_or(0)
}

/// What is wrong with one image's cargo config (`None`: the crate has no
/// `.cargo/config.toml`).
fn config_problems(config: Option<&str>) -> Vec<String> {
    let Some(config) = config else {
        return vec!["no .cargo/config.toml: an image must have one, with the pin".into()];
    };
    match sections_without_pin(config) {
        Err(why) => vec![format!(".cargo/config.toml is {why}")],
        Ok(_) if target_count(config) == 0 => {
            vec!["no [target.*] table to carry the pin".into()]
        }
        Ok(missing) => missing
            .into_iter()
            .map(|section| format!("{section} lacks the pin in its rustflags"))
            .collect(),
    }
}

/// Is a userland crate an image: does it link a binary, or have a cargo
/// config of its own? A library in the root workspace is neither; it is
/// built as part of an image and takes that image's flags.
fn is_image_crate(has_binary: bool, has_config: bool) -> bool {
    has_binary || has_config
}

/// Does a manifest declare a binary target (a non-empty `bin` array)? A
/// manifest that is not TOML counts as declaring one, so that it is looked
/// at and not skipped.
fn manifest_declares_binary(manifest: &str) -> bool {
    match manifest.parse::<toml::Table>() {
        Ok(manifest) => manifest
            .get("bin")
            .and_then(toml::Value::as_array)
            .is_some_and(|bins| !bins.is_empty()),
        Err(_) => true,
    }
}

/// Does the crate at `dir` have a binary target: declared in its manifest,
/// or found by cargo at `src/main.rs` or under `src/bin`?
fn has_binary(dir: &Path) -> bool {
    dir.join("src/main.rs").is_file()
        || dir.join("src/bin").is_dir()
        || fs::read_to_string(dir.join("Cargo.toml"))
            .is_ok_and(|manifest| manifest_declares_binary(&manifest))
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

/// The unpinned target tables of a config that must parse.
fn missing(config: &str) -> Vec<String> {
    sections_without_pin(config).expect("the test's config is TOML")
}

#[test]
fn a_config_without_the_pin_is_reported() {
    let pin = PIN_LINE;
    let unpinned = "[build]\ntarget = \"x.json\"\n\n[target.x]\nrustflags = [\n    \"-C\", \"link-arg=-static\",\n]\n";
    assert_eq!(missing(unpinned), ["[target.x]"]);

    // The pin in one section does not cover another.
    let half = format!("[target.x]\nrustflags = [\n    {pin}\n]\n[target.y]\nrustflags = []\n");
    assert_eq!(missing(&half), ["[target.y]"]);

    // A commented-out pin, or another backend, is not the pin.
    let commented = format!("[target.x]\nrustflags = [\n    # {pin}\n]\n");
    assert_eq!(missing(&commented), ["[target.x]"]);
    let simd =
        "[target.x]\nrustflags = [\n    \"--cfg\", 'curve25519_dalek_backend=\"simd\"',\n]\n";
    assert_eq!(missing(simd), ["[target.x]"]);

    let pinned = format!("[target.x]\nrustflags = [\n    {pin}\n    \"-C\", \"opt-level=2\",\n]\n");
    assert!(missing(&pinned).is_empty());
    // On one line, and after other flags.
    let inline = "[target.x]\nrustflags = [\"-C\", \"opt-level=2\", \"--cfg\", 'curve25519_dalek_backend=\"serial\"']\n";
    assert!(missing(inline).is_empty());
}

#[test]
fn the_pin_under_another_key_is_not_the_pin() {
    // Relay 775: the pin's text under `rustdocflags`, with `rustflags`
    // empty. A real build gets no pin.
    let rustdoc = "[target.x86_64-neoplutarch-user]\nrustdocflags = [\"--cfg\", 'curve25519_dalek_backend=\"serial\"']\nrustflags = []\n";
    assert_eq!(missing(rustdoc), ["[target.x86_64-neoplutarch-user]"]);
    // The same over several lines, and with no `rustflags` key at all.
    let pin = PIN_LINE;
    let spread = format!("[target.x]\nrustdocflags = [\n    {pin}\n]\nrustflags = [\n]\n");
    assert_eq!(missing(&spread), ["[target.x]"]);
    let no_key = format!("[target.x]\nrustdocflags = [\n    {pin}\n]\n");
    assert_eq!(missing(&no_key), ["[target.x]"]);
    // The pin's text after the array has closed.
    let after = format!("[target.x]\nrustflags = [\n]\nlinker = \"x\" # {pin}\n");
    assert_eq!(missing(&after), ["[target.x]"]);
    // The two elements apart, or in the other order, are not the pin.
    let apart =
        "[target.x]\nrustflags = [\"--cfg\", \"other\", 'curve25519_dalek_backend=\"serial\"']\n";
    assert_eq!(missing(apart), ["[target.x]"]);
    let swapped = "[target.x]\nrustflags = ['curve25519_dalek_backend=\"serial\"', \"--cfg\"]\n";
    assert_eq!(missing(swapped), ["[target.x]"]);
    // A different key that only starts the same way.
    let prefix = format!("[target.x]\nrustflags_extra = [\n    {pin}\n]\n");
    assert_eq!(missing(&prefix), ["[target.x]"]);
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

#[test]
fn a_table_is_found_however_its_header_is_spelled() {
    // Relay 809, item 1: a header with a trailing comment hid `target.y`
    // from a scan of line text; its lines were read as part of `target.x`.
    let commented_header = "[target.x]\nrustflags = [\"--cfg\", 'curve25519_dalek_backend=\"serial\"']\n[target.y] # valid TOML comment\nrustflags = []\n";
    assert_eq!(missing(commented_header), ["[target.y]"]);
    assert_eq!(config_problems(Some(commented_header)).len(), 1);

    // Other legal spellings of an unpinned table beside a pinned one.
    let pinned_x = "[target.x]\nrustflags = [\"--cfg\", 'curve25519_dalek_backend=\"serial\"']\n";
    for unpinned_y in [
        "[ target . y ]\nrustflags = []\n",
        "[target.\"y\"]\nrustflags = []\n",
        "[target.y]\t# a tab and a comment\nlinker = \"z\"\n",
        "[target.y.env]\nA = \"b\"\n",
    ] {
        let config = format!("{pinned_x}{unpinned_y}");
        assert_eq!(missing(&config), ["[target.y]"], "{unpinned_y:?}");
    }
    // As a dotted key and as an inline table, with no header at all.
    assert_eq!(missing("target.y.rustflags = []\n"), ["[target.y]"]);
    assert_eq!(
        missing("[target]\ny = { rustflags = [] }\n"),
        ["[target.y]"]
    );
    // The same spellings, pinned, pass.
    for pinned in [
        "[target.y] # comment\nrustflags = [\"--cfg\", \"curve25519_dalek_backend=\\\"serial\\\"\"]\n",
        "target.y.rustflags = [\"-C\", \"opt-level=2\", \"--cfg\", 'curve25519_dalek_backend=\"serial\"']\n",
        "[target]\ny = { rustflags = ['--cfg', 'curve25519_dalek_backend=\"serial\"'] }\n",
        // Cargo also takes one string, split on spaces.
        "[target.y]\nrustflags = '--cfg curve25519_dalek_backend=\"serial\" -C opt-level=2'\n",
    ] {
        assert!(missing(pinned).is_empty(), "{pinned:?}");
    }
    // A config that is not TOML is a problem, not a pass.
    assert!(sections_without_pin("[target.y\nrustflags = []\n").is_err());
    let problems = config_problems(Some("[target.y\nrustflags = []\n"));
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("not TOML"));
}

#[test]
fn a_binary_is_found_however_its_manifest_declares_it() {
    // Relay 809, item 2: `[[bin]]` with a trailing comment was not seen.
    let commented = "[package]\nname = \"zz-relay809-commented-bin\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[workspace]\n[[bin]] # valid TOML comment\nname = \"zz-relay809-commented-bin\"\npath = \"image.rs\"\n";
    assert!(manifest_declares_binary(commented));
    for manifest in [
        "[package]\nname = \"x\"\n\n[[bin]]\nname = \"y\"\npath = \"y.rs\"\n",
        "[package]\nname = \"x\"\n[[ bin ]]\nname = \"y\"\n",
        "bin = [{ name = \"y\", path = \"y.rs\" }]\n[package]\nname = \"x\"\n",
        // Not TOML: looked at, not skipped.
        "[package\nname = \"x\"\n",
    ] {
        assert!(manifest_declares_binary(manifest), "{manifest:?}");
    }
    for manifest in [
        "[package]\nname = \"x\"\n",
        "[package]\nname = \"x\"\n[lib]\npath = \"src/lib.rs\"\n",
        "[package]\nname = \"x\"\ndescription = \"mentions [[bin]] in text\"\n",
        "bin = []\n[package]\nname = \"x\"\n",
    ] {
        assert!(!manifest_declares_binary(manifest), "{manifest:?}");
    }

    // On disk: his crate, a manifest and an `image.rs`, no `src/`.
    let dir = std::env::temp_dir().join(format!("serial-pin-bin-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("a scratch crate");
    fs::write(dir.join("Cargo.toml"), commented).expect("its manifest");
    fs::write(dir.join("image.rs"), "fn main() {}\n").expect("its source");
    assert!(has_binary(&dir));
    assert!(is_image_crate(has_binary(&dir), false));
    let _ = fs::remove_dir_all(&dir);
}

// SPDX-License-Identifier: MPL-2.0
//! No product image's userland reaches a test-only feature.
//!
//! `product_features_tests` keeps the kernel's `neo-test*` scenario features
//! out of every product kernel. The userland had no such check, and its
//! test-only features are no milder. Among them are
//! `arthur-actions-revoke-control`, which leaves a lent cap unrevoked,
//! `login-attempts-per-boot-control`, which restores the per-boot wrong-password
//! count, and `files-stale-test`, which renames a folder on the real volume.
//! This test asks xtask itself which features each userland member gets for
//! every product-shaped build ([`crate::user_features_for`]). It walks each
//! member's `[features]` and its path dependencies' (libneo, neo-atrium,
//! settings-core, …), with their `default` and the features a dependency line
//! names. It fails on any reached feature that is test-only by name
//! ([`is_test_only`]).
//!
//! `neo-init`'s `compile_error!` on `lock-switch-test` + `product-integration`
//! stays as well. It holds whatever xtask command builds the WM, where this
//! test holds only for the builds listed in [`PRODUCT_BUILDS`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The product-shaped builds. Each is `(what, user feature, boot_time)`, as
/// `build_user_with_feature` receives them.
const PRODUCT_BUILDS: &[(&str, &str, bool)] = &[
    ("image A (`iso --with-model`)", "desktop-with-model", false),
    ("image A with `--boot-time`", "desktop-with-model", true),
    // `run-desktop`'s WMs (`run_desktop`'s match).
    ("run-desktop --classic", "desktop-session", false),
    ("run-desktop", "desktop-glass", false),
    (
        "run-desktop --reduce-transparency",
        "reduce-transparency",
        false,
    ),
    ("run-desktop --home", "desktop-home", false),
    (
        "run-desktop --home --reduce-transparency",
        "desktop-home-rt",
        false,
    ),
    ("run-desktop --pointer", "desktop-pointer", false),
    ("run-desktop --lens", "desktop-lens", false),
    (
        "run-desktop --lens --pointer",
        "desktop-lens-pointer",
        false,
    ),
    ("run-desktop --resize", "desktop-resize", false),
    ("run-desktop --resize --lens", "desktop-full", false),
    ("run-desktop --intro", "desktop-intro", false),
    // The product-integration image (the shipped userland's integration
    // build; neo-init's `lock-switch-test` belt names it).
    ("product-integration", "product-integration", false),
    (
        "product-integration (bare metal)",
        "product-integration-baremetal",
        false,
    ),
];

/// Test-only feature names that the `-test` / `-control` rule doesn't catch.
/// Each was read from its comment, and none is in a product build today.
const TEST_ONLY_BY_NAME: &[&str] = &[
    // libneo: the fetch broker fixture's pipelined-request TLS server.
    "tls-pipelined-peer",
    // fetch-broker: the fixture's loopback allowance.
    "fixture-loopback",
    // neo-worker's scenario roles.
    "fetch-broker-fixture",
    "probe-app",
];

/// Product features whose names read like a test's, each checked by hand.
const PRODUCT_DESPITE_NAME: &[&str] = &[
    // The kernel's OT-90 shutdown and restart path (image A's power menu).
    "power-control",
];

/// Whether `feature` is test-only by its name: `neo-test` and anything
/// ending `-test` or `-control`; a witness, probe or fixture; or one of
/// [`TEST_ONLY_BY_NAME`]. [`PRODUCT_DESPITE_NAME`] lists the exceptions.
pub(crate) fn is_test_only(feature: &str) -> bool {
    if PRODUCT_DESPITE_NAME.contains(&feature) {
        return false;
    }
    feature.ends_with("-test")
        || feature.ends_with("-control")
        || feature.ends_with("-witness")
        || feature.split('-').any(|w| w == "probe" || w == "fixture")
        || feature.starts_with("probe-app")
        || TEST_ONLY_BY_NAME.contains(&feature)
}

/// One crate's manifest: its features, and its path dependencies by the name
/// its features use, with whether each is optional and the features its
/// dependency line turns on.
struct Manifest {
    features: BTreeMap<String, Vec<String>>,
    deps: BTreeMap<String, PathDep>,
}

struct PathDep {
    dir: PathBuf,
    optional: bool,
    default_features: bool,
    features: Vec<String>,
}

fn manifest(dir: &Path) -> Manifest {
    let path = dir.join("Cargo.toml");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let deps = path_deps(&text, dir).unwrap_or_else(|e| {
        panic!(
            "{}: {e}. The product feature walk can't read this dependency, so it would \
             silently miss what it turns on: write it as one line, \
             `name = {{ path = \"..\", ... }}`, under [dependencies]",
            path.display()
        )
    });
    Manifest {
        features: crate::parse_features(&text),
        deps,
    }
}

/// `[dependencies]`'s entries, read line by line, failing closed (Jarvis,
/// relay 703, item 2): every form the reader can't classify is an error, never
/// a dependency silently left out of the walk. Read: a one-line
/// `name = { ... }` inline table (a path dependency is kept; a registry one,
/// with no `path`, is skipped, as is `name = "1.0"`). Refused:
/// - a `[dependencies.name]` table;
/// - any `[target.….dependencies]` table (target-specific dependencies);
/// - an inline table that spans lines;
/// - `workspace = true`, or any dotted key (`name.workspace = true`);
/// - a line under `[dependencies]` that isn't one of the above.
///
/// `[dev-dependencies]` and `[build-dependencies]` are not read: neither puts
/// code into the shipped binary.
fn path_deps(text: &str, dir: &Path) -> Result<BTreeMap<String, PathDep>, String> {
    let mut out = BTreeMap::new();
    let mut in_deps = false;
    for (n, raw) in text.lines().enumerate() {
        let n = n + 1;
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            let header = line.trim_matches(|c| c == '[' || c == ']');
            if header.starts_with("dependencies.") {
                return Err(format!("line {n}: a `[{header}]` table"));
            }
            if header.starts_with("target.")
                && (header.ends_with("dependencies") || header.contains("dependencies."))
                && !header.ends_with("dev-dependencies")
                && !header.ends_with("build-dependencies")
            {
                return Err(format!(
                    "line {n}: a target-specific dependency table `[{header}]`"
                ));
            }
            in_deps = header == "dependencies";
            continue;
        }
        if !in_deps {
            continue;
        }
        let Some((name, rest)) = line.split_once('=') else {
            return Err(format!("line {n}: `{line}` is not a `name = ...` entry"));
        };
        let name = name.trim();
        if name.contains('.') {
            return Err(format!("line {n}: a dotted key `{name}`"));
        }
        // No whitespace, so `path="x"` and `path = "x"` read alike.
        let compact: String = rest.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.starts_with('"') {
            // `name = "1.0"`: a registry version.
            continue;
        }
        if !compact.starts_with('{') || !compact.ends_with('}') {
            return Err(format!(
                "line {n}: `{name}`'s inline table doesn't end on its line"
            ));
        }
        if compact.contains("workspace=true") {
            return Err(format!("line {n}: `{name}` takes `workspace = true`"));
        }
        let Some(path) = field(&compact, "path") else {
            // A registry dependency (`version = ...`): not ours to walk.
            continue;
        };
        let features = compact
            .find(",features=[")
            .or_else(|| compact.find("{features=["))
            .map(|i| {
                let a = i + compact[i..].find('[').expect("found above") + 1;
                let b = a + compact[a..].find(']').unwrap_or(0);
                compact[a..b]
                    .split('"')
                    .enumerate()
                    .filter(|(i, _)| i % 2 == 1)
                    .map(|(_, v)| v.to_string())
                    .collect()
            })
            .unwrap_or_default();
        out.insert(
            name.to_string(),
            PathDep {
                dir: dir.join(path),
                optional: compact.contains("optional=true"),
                default_features: !compact.contains("default-features=false"),
                features,
            },
        );
    }
    Ok(out)
}

/// The quoted value of `key="…"` in a whitespace-free inline table.
fn field<'a>(table: &'a str, key: &str) -> Option<&'a str> {
    let at = [format!("{{{key}=\""), format!(",{key}=\"")]
        .iter()
        .find_map(|k| table.find(k.as_str()).map(|i| i + k.len()))?;
    let end = table[at..].find('"')?;
    Some(&table[at..at + end])
}

/// Every `(crate directory, feature)` a build of `dir` with `roots` (plus its
/// `default`) turns on, across its path dependencies.
fn reach(dir: &Path, roots: &[&str]) -> BTreeSet<(PathBuf, String)> {
    let mut manifests: BTreeMap<PathBuf, Manifest> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut active_deps: BTreeSet<(PathBuf, String)> = BTreeSet::new();
    let dir = dir.canonicalize().expect("crate dir");
    let mut stack: Vec<(PathBuf, String)> = roots
        .iter()
        .map(|r| (dir.clone(), r.to_string()))
        .chain([(dir.clone(), "default".to_string())])
        .collect();
    // The crate itself is built: its non-optional deps are active.
    let mut crates_built: Vec<PathBuf> = vec![dir.clone()];
    while !stack.is_empty() || !crates_built.is_empty() {
        // A crate that is built turns on its non-optional path deps' lines.
        while let Some(c) = crates_built.pop() {
            let m = manifests.entry(c.clone()).or_insert_with(|| manifest(&c));
            let deps: Vec<(String, bool)> = m
                .deps
                .iter()
                .map(|(n, d)| (n.clone(), d.optional))
                .collect();
            for (name, optional) in deps {
                if !optional {
                    activate(
                        &mut manifests,
                        &c,
                        &name,
                        &mut active_deps,
                        &mut stack,
                        &mut crates_built,
                    );
                }
            }
        }
        let Some((c, f)) = stack.pop() else {
            continue;
        };
        if !seen.insert((c.clone(), f.clone())) {
            continue;
        }
        let m = manifests.entry(c.clone()).or_insert_with(|| manifest(&c));
        let entries = m.features.get(&f).cloned().unwrap_or_default();
        // An optional dependency's implicit feature: its name turns it on.
        if entries.is_empty() && m.deps.contains_key(&f) && !m.features.contains_key(&f) {
            activate(
                &mut manifests,
                &c,
                &f,
                &mut active_deps,
                &mut stack,
                &mut crates_built,
            );
        }
        for e in entries {
            if let Some(dep) = e.strip_prefix("dep:") {
                activate(
                    &mut manifests,
                    &c,
                    dep,
                    &mut active_deps,
                    &mut stack,
                    &mut crates_built,
                );
            } else if let Some((dep, feat)) = e.split_once('/') {
                let weak = dep.ends_with('?');
                let dep = dep.trim_end_matches('?');
                let target = manifests[&c]
                    .deps
                    .get(dep)
                    .map(|d| d.dir.canonicalize().expect("dep dir"));
                if let Some(target) = target {
                    if !weak {
                        activate(
                            &mut manifests,
                            &c,
                            dep,
                            &mut active_deps,
                            &mut stack,
                            &mut crates_built,
                        );
                    }
                    stack.push((target, feat.to_string()));
                }
            } else {
                stack.push((c.clone(), e));
            }
        }
    }
    seen
}

/// Turn on `crate_dir`'s dependency `name`: its line's features, its default
/// (unless `default-features = false`), and its own non-optional deps.
fn activate(
    manifests: &mut BTreeMap<PathBuf, Manifest>,
    crate_dir: &Path,
    name: &str,
    active: &mut BTreeSet<(PathBuf, String)>,
    stack: &mut Vec<(PathBuf, String)>,
    built: &mut Vec<PathBuf>,
) {
    let Some(d) = manifests[crate_dir].deps.get(name) else {
        return;
    };
    if !active.insert((crate_dir.to_path_buf(), name.to_string())) {
        return;
    }
    let target = d.dir.canonicalize().expect("dep dir");
    for f in &d.features {
        stack.push((target.clone(), f.clone()));
    }
    if d.default_features {
        stack.push((target.clone(), "default".to_string()));
    }
    manifests
        .entry(target.clone())
        .or_insert_with(|| manifest(&target));
    built.push(target);
}

fn userland(member: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../userland")
        .join(member)
}

/// The test-only features a product build reaches, as `crate: feature`.
fn test_only_reached(f: &crate::UserFeatures) -> Vec<String> {
    let mut bad = Vec::new();
    for (member, roots) in [
        ("neo-init", &f.init),
        ("neo-worker", &f.worker),
        ("neo-shell", &f.shell),
        ("neo-arthur", &f.arthur),
    ] {
        for (dir, feature) in reach(&userland(member), roots) {
            if is_test_only(&feature) {
                let krate = dir.file_name().map(|n| n.to_string_lossy().into_owned());
                bad.push(format!(
                    "{} (via {member}): {feature}",
                    krate.unwrap_or_default()
                ));
            }
        }
    }
    bad.sort();
    bad.dedup();
    bad
}

#[test]
fn no_product_build_reaches_a_test_only_userland_feature() {
    for &(what, feature, boot_time) in PRODUCT_BUILDS {
        let f = crate::user_features_for(Some(feature), boot_time)
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        // Every root must be a real feature of its member, or the walk
        // starts from nothing.
        for (member, roots) in [
            ("neo-init", &f.init),
            ("neo-worker", &f.worker),
            ("neo-shell", &f.shell),
            ("neo-arthur", &f.arthur),
        ] {
            let m = manifest(&userland(member));
            for r in roots.iter() {
                assert!(
                    m.features.contains_key(*r),
                    "{what}: `{r}` is not a {member} feature (xtask and its Cargo.toml disagree)"
                );
            }
        }
        let bad = test_only_reached(&f);
        assert!(
            bad.is_empty(),
            "{what} reaches test-only userland features {bad:?}: they would ship in a product image"
        );
    }
}

/// The guard bites: image A's WM with one of the dangerous controls added,
/// directly or through a feature that enables it, is caught; so is libneo's
/// `neo-test` reached through a dependency line.
#[test]
fn a_test_only_feature_added_to_image_a_is_caught() {
    let base = crate::user_features_for(Some("desktop-with-model"), false).expect("image A");
    for added in [
        "arthur-actions-revoke-control",
        "login-attempts-per-boot-control",
        "lock-switch-test",
        "files-stale-test",
        // Two steps: `user-copy-fault-test` turns on libneo's `neo-test`.
        "user-copy-fault-test",
    ] {
        let mut f = crate::user_features_for(Some("desktop-with-model"), false).expect("image A");
        f.init.push(added);
        let bad = test_only_reached(&f);
        assert!(
            bad.iter().any(|b| b.ends_with(&format!(": {added}"))),
            "adding {added} to image A's WM was not caught: {bad:?}"
        );
    }
    let mut f = base;
    f.init.push("user-copy-fault-test");
    assert!(
        test_only_reached(&f)
            .iter()
            .any(|b| b == "libneo (via neo-init): neo-test"),
        "libneo's neo-test, reached through neo-init's `libneo/neo-test`, was not caught"
    );
}

#[test]
fn the_name_rule() {
    for f in [
        "neo-test",
        "lock-switch-test",
        "settings-authority-control",
        "desktop-park-witness",
        "record-guard-probe",
        "wallclock-probe",
        "wallclock-probe-fallback",
        "fetch-broker-fixture",
        "probe-app-hang-reply",
        "tls-pipelined-peer",
    ] {
        assert!(is_test_only(f), "{f} must count as test-only");
    }
    for f in [
        "desktop-intro",
        "arthur-actions",
        "login",
        "setup-stub-pages",
        "atrium-settings-store",
        "arthur-contained",
        "desktop-park",
        "power-control",
    ] {
        assert!(!is_test_only(f), "{f} is a product feature");
    }
}

/// The dependency reader on the real manifests: neo-init's libneo is a
/// non-optional path dep, its neo-atrium an optional one, and neo-arthur's
/// neo-text line turns on two features.
#[test]
fn the_dependency_reader_reads_neo_inits_deps() {
    let init = manifest(&userland("neo-init"));
    let libneo = init.deps.get("libneo").expect("neo-init's libneo");
    assert!(!libneo.optional && libneo.default_features);
    assert!(
        init.deps
            .get("neo-atrium")
            .expect("neo-init's neo-atrium")
            .optional
    );
    let arthur = manifest(&userland("neo-arthur"));
    assert_eq!(
        arthur
            .deps
            .get("neo-text")
            .expect("neo-arthur's neo-text")
            .features,
        vec!["inter".to_string(), "plex-mono".to_string()]
    );
}

/// Item 2's fixtures: each form the reader can't classify fails, and the
/// forms it reads give the right dependency.
#[test]
fn the_dependency_reader_fails_closed() {
    let dir = Path::new("/x/crate");
    let refused = [
        (
            "a dependency table",
            "[dependencies.libneo]\npath = \"../libneo\"\n",
        ),
        (
            "a multi-line inline table",
            "[dependencies]\nlibneo = { path = \"../libneo\",\n  features = [\"neo-test\"] }\n",
        ),
        (
            "workspace = true",
            "[dependencies]\nlibneo = { workspace = true }\n",
        ),
        ("a dotted key", "[dependencies]\nlibneo.workspace = true\n"),
        (
            "a dotted path key",
            "[dependencies]\nlibneo.path = \"../libneo\"\n",
        ),
        (
            "a target-specific table",
            "[target.'cfg(target_os = \"none\")'.dependencies]\nlibneo = { path = \"../libneo\" }\n",
        ),
        (
            "a target-specific dependency table",
            "[target.x86_64-unknown-none.dependencies.libneo]\npath = \"../libneo\"\n",
        ),
        ("a stray line", "[dependencies]\nlibneo\n"),
    ];
    for (what, text) in refused {
        assert!(
            path_deps(text, dir).is_err(),
            "{what} must fail the reader, not drop the dependency"
        );
    }

    let read = path_deps(
        "[package]\nname = \"c\"\n\n[dependencies]\n\
         libneo = { path = \"../libneo\" }\n\
         tight={path=\"../tight\",features=[\"a\",\"b\"],optional=true}\n\
         spaced = { version = \"1\", path = \"../spaced\", default-features = false }\n\
         registry = \"1.0\"\n\
         registry-table = { version = \"1\", features = [\"x\"] }\n\n\
         [dev-dependencies]\nfixture = { path = \"../fixture\", features = [\"neo-test\"] }\n\
         [build-dependencies]\ncc = { path = \"../cc\" }\n",
        dir,
    )
    .expect("the one-line forms read");
    assert_eq!(
        read.keys().map(String::as_str).collect::<Vec<_>>(),
        vec!["libneo", "spaced", "tight"]
    );
    let tight = &read["tight"];
    assert!(tight.optional && tight.default_features);
    assert_eq!(tight.features, vec!["a".to_string(), "b".to_string()]);
    assert_eq!(tight.dir, dir.join("../tight"));
    let spaced = &read["spaced"];
    assert!(!spaced.optional && !spaced.default_features && spaced.features.is_empty());
}

/// Every manifest the product walk reaches reads under the fail-closed
/// reader (it panics otherwise), from every member.
#[test]
fn every_reached_manifest_reads() {
    for member in ["neo-init", "neo-worker", "neo-shell", "neo-arthur"] {
        let _ = reach(&userland(member), &[]);
    }
}

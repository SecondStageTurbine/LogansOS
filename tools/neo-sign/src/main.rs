// SPDX-License-Identifier: MPL-2.0
//! `neo-sign`: make and check the signed objects of
//! `userland/signed-manifest-core` on a build host.
//!
//! ```text
//! neo-sign keygen  --out-seed FILE --out-public FILE [--entropy FILE]
//! neo-sign public  --seed FILE --out FILE
//! neo-sign root    --seed FILE --release-public FILE --out FILE
//!                  --root-version N --policy-epoch N
//!                  --release-key-version N --min-release-key-version N
//!                  [--previous-seed FILE]
//! neo-sign release --seed FILE --out FILE --release-key-version N
//!                  --policy-epoch N --kernel-root-version N
//!                  --sequence N --applies-over N
//!                  --product TEXT --platform TEXT --version A.B.C.BUILD
//!                  --created SECONDS [--expires SECONDS]
//!                  --artifact KIND:NAME:FILE ... [--hedged [--entropy FILE]]
//! neo-sign verify  --root FILE [--rotation FILE ...] --manifest FILE
//!                  --product TEXT --platform TEXT
//!                  --installed-key-version N --installed-sequence N
//!                  --policy-epoch N [--now SECONDS]
//!                  [--artifact KIND:NAME:FILE ...]
//! ```
//!
//! A seed file is 64 bytes: the Ed25519 seed, then the ML-DSA-87 seed. It is
//! the private key; this tool writes it readable by its owner only (on Unix;
//! elsewhere the file takes its directory's permissions), never prints it,
//! and wipes every buffer it reads or makes one in before the command ends. A public file is 2624 bytes: the Ed25519 key, then the
//! ML-DSA-87 key. Artifact kinds: `boot-image`, `kernel`, `system-volume`,
//! `app-bundle`, `model`.
//!
//! `root --previous-seed` writes a rotation: the new root metadata signed by
//! the new root pair and then by the previous one. The tool checks the rules
//! a root body must meet on its own, and refuses a rotation to version 1.
//! It cannot check the rules that depend on the root a device already
//! trusts (the version is exactly one higher; the policy epoch and release
//! key versions do not go down; the release pair changes exactly when its
//! version rises): a previous seed does not carry that metadata. Check a
//! rotation with `verify --root OLD --rotation NEW` before publishing it.
//!
//! Signatures are deterministic unless `--hedged` is given, so a release
//! signed twice from the same inputs is the same bytes. Randomness, where it
//! is used, is read from `--entropy` (default `/dev/urandom`); a short read
//! is an error.

use std::io::Read;
use std::process::ExitCode;

use pq_core::mldsa87::{Hedge, STACK_BYTES, StackBounds};
use pq_core::{Entropy, EntropyError, Secret};
use sha2::{Digest, Sha512};
use signed_manifest_core::envelope::{Envelope, Role};
use signed_manifest_core::keys::{PUBLIC_PAIR_LEN, PublicPair};
use signed_manifest_core::release::{Artifact, ArtifactKind, ReleaseManifest, Version, label};
use signed_manifest_core::root::RootMetadata;
use signed_manifest_core::sign::{SigningPair, sign, sign_rotation};
use signed_manifest_core::verify::{Device, TrustedRoot, verify_release};
use zeroize::Zeroizing;

const THREAD_STACK: usize = 4 * STACK_BYTES;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // ML-DSA-87 needs more stack than a main thread is sure to have.
    let outcome = std::thread::Builder::new()
        .stack_size(THREAD_STACK)
        .spawn(move || {
            run(
                &args,
                StackBounds::with_remaining(THREAD_STACK - STACK_BYTES),
            )
        })
        .expect("start the signing thread")
        .join();
    match outcome {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(message)) => {
            eprintln!("neo-sign: {message}");
            ExitCode::FAILURE
        }
        Err(_) => {
            eprintln!("neo-sign: internal error");
            ExitCode::from(2)
        }
    }
}

type Outcome<T> = Result<T, String>;

/// The options after the command, as `--name value` pairs and bare flags.
struct Options<'a> {
    pairs: Vec<(&'a str, &'a str)>,
    flags: Vec<&'a str>,
}

const FLAGS: [&str; 1] = ["--hedged"];

impl<'a> Options<'a> {
    fn parse(args: &'a [String]) -> Outcome<Self> {
        let (mut pairs, mut flags) = (Vec::new(), Vec::new());
        let mut rest = args.iter();
        while let Some(name) = rest.next() {
            if !name.starts_with("--") {
                return Err(format!("expected an option, found `{name}`"));
            }
            if FLAGS.contains(&name.as_str()) {
                flags.push(name.as_str());
            } else {
                let value = rest.next().ok_or_else(|| format!("{name} needs a value"))?;
                pairs.push((name.as_str(), value.as_str()));
            }
        }
        Ok(Self { pairs, flags })
    }

    fn all(&self, name: &str) -> Vec<&'a str> {
        self.pairs
            .iter()
            .filter(|(n, _)| *n == name)
            .map(|(_, v)| *v)
            .collect()
    }

    fn optional(&self, name: &str) -> Outcome<Option<&'a str>> {
        match self.all(name).as_slice() {
            [] => Ok(None),
            [one] => Ok(Some(one)),
            _ => Err(format!("{name} given more than once")),
        }
    }

    fn required(&self, name: &str) -> Outcome<&'a str> {
        self.optional(name)?
            .ok_or_else(|| format!("{name} is required"))
    }

    fn number<T: std::str::FromStr>(&self, name: &str) -> Outcome<T> {
        let text = self.required(name)?;
        text.parse()
            .map_err(|_| format!("{name}: `{text}` is not a valid number"))
    }

    /// Every option given must be one the command knows.
    fn only(&self, known: &[&str]) -> Outcome<()> {
        let given = self
            .pairs
            .iter()
            .map(|(n, _)| *n)
            .chain(self.flags.iter().copied());
        for name in given {
            if !known.contains(&name) {
                return Err(format!("unknown option {name}"));
            }
        }
        Ok(())
    }
}

fn run(args: &[String], stack: StackBounds) -> Outcome<()> {
    let (command, rest) = args
        .split_first()
        .ok_or("no command; see the tool's source header")?;
    let options = Options::parse(rest)?;
    match command.as_str() {
        "keygen" => keygen(&options, stack),
        "public" => public(&options, stack),
        "root" => root(&options, stack),
        "release" => release(&options, stack),
        "verify" => verify(&options, stack),
        other => Err(format!("unknown command `{other}`")),
    }
}

fn read(path: &str) -> Outcome<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn write(path: &str, bytes: &[u8]) -> Outcome<()> {
    std::fs::write(path, bytes).map_err(|e| format!("{path}: {e}"))
}

/// Write a private file: created new, readable by its owner only.
fn write_private(path: &str, bytes: &[u8]) -> Outcome<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| format!("{path}: {e}"))?;
    file.write_all(bytes).map_err(|e| format!("{path}: {e}"))
}

/// Random bytes from a file, normally `/dev/urandom`. A short read fails.
struct FileEntropy(std::fs::File);

impl FileEntropy {
    fn open(options: &Options<'_>) -> Outcome<Self> {
        let path = options.optional("--entropy")?.unwrap_or("/dev/urandom");
        std::fs::File::open(path)
            .map(Self)
            .map_err(|e| format!("{path}: {e}"))
    }
}

impl Entropy for FileEntropy {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        self.0.read_exact(out).map_err(|_| EntropyError)
    }
}

/// Read a seed file: exactly 64 bytes, into a buffer that is wiped when it
/// is dropped, on every path out. The file is never read into a `Vec`.
fn seed_file(path: &str) -> Outcome<Zeroizing<[u8; 64]>> {
    let wrong_length = || format!("{path}: a seed file is exactly 64 bytes");
    let mut file = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let mut seeds = Zeroizing::new([0u8; 64]);
    file.read_exact(seeds.as_mut_slice())
        .map_err(|_| wrong_length())?;
    // One more byte means a longer file; it is refused, and wiped too.
    let mut extra = Zeroizing::new([0u8; 1]);
    match file.read(extra.as_mut_slice()) {
        Ok(0) => Ok(seeds),
        Ok(_) => Err(wrong_length()),
        Err(e) => Err(format!("{path}: {e}")),
    }
}

/// The two secrets a 64-byte seed buffer holds: the Ed25519 seed, then the
/// ML-DSA-87 seed. The caller's buffer stays the caller's to wipe.
fn split_seeds(seeds: &[u8; 64]) -> (Secret<32>, Secret<32>) {
    let (ed25519, mldsa87) = seeds.split_at(32);
    (
        Secret::copy_from(ed25519.try_into().expect("32 bytes")),
        Secret::copy_from(mldsa87.try_into().expect("32 bytes")),
    )
}

fn signing_pair(path: &str, stack: StackBounds) -> Outcome<SigningPair> {
    let seeds = seed_file(path)?;
    let (ed25519, mldsa87) = split_seeds(&seeds);
    SigningPair::from_seeds(ed25519, mldsa87, stack).map_err(|e| format!("{path}: {e:?}"))
}

fn encode_public(pair: &PublicPair) -> Vec<u8> {
    [pair.ed25519.as_slice(), pair.mldsa87.as_slice()].concat()
}

fn public_pair(path: &str) -> Outcome<PublicPair> {
    let bytes = read(path)?;
    if bytes.len() != PUBLIC_PAIR_LEN {
        return Err(format!(
            "{path}: a public file is exactly {PUBLIC_PAIR_LEN} bytes"
        ));
    }
    let (ed25519, mldsa87) = bytes.split_at(32);
    Ok(PublicPair {
        ed25519: ed25519.try_into().expect("32 bytes"),
        mldsa87: Box::new(mldsa87.try_into().expect("2592 bytes")),
    })
}

fn keygen(options: &Options<'_>, stack: StackBounds) -> Outcome<()> {
    options.only(&["--out-seed", "--out-public", "--entropy"])?;
    let mut entropy = FileEntropy::open(options)?;
    let mut seeds = Zeroizing::new([0u8; 64]);
    entropy
        .fill(seeds.as_mut_slice())
        .map_err(|_| "the entropy source gave too few bytes")?;
    let (ed25519, mldsa87) = split_seeds(&seeds);
    let pair = SigningPair::from_seeds(ed25519, mldsa87, stack)
        .map_err(|e| format!("key generation failed: {e:?}"))?;
    write_private(options.required("--out-seed")?, seeds.as_slice())?;
    write(
        options.required("--out-public")?,
        &encode_public(&pair.public()),
    )
}

fn public(options: &Options<'_>, stack: StackBounds) -> Outcome<()> {
    options.only(&["--seed", "--out"])?;
    let pair = signing_pair(options.required("--seed")?, stack)?;
    write(options.required("--out")?, &encode_public(&pair.public()))
}

fn root(options: &Options<'_>, stack: StackBounds) -> Outcome<()> {
    options.only(&[
        "--seed",
        "--release-public",
        "--out",
        "--root-version",
        "--policy-epoch",
        "--release-key-version",
        "--min-release-key-version",
        "--previous-seed",
    ])?;
    // A rotation is applied only at the trusted root's version plus one, and
    // no root has version 0, so a rotation to version 1 could never be used.
    // Refused before any seed is read or anything is signed or written.
    let root_version = options.number("--root-version")?;
    let previous_seed = options.optional("--previous-seed")?;
    if previous_seed.is_some() && root_version < 2 {
        return Err(
            "--previous-seed makes a rotation, and a rotation needs --root-version 2 or higher: \
             a device applies it only at its root version plus one"
                .into(),
        );
    }
    let pair = signing_pair(options.required("--seed")?, stack)?;
    let metadata = RootMetadata {
        root_version,
        policy_epoch: options.number("--policy-epoch")?,
        root: pair.public(),
        release_key_version: options.number("--release-key-version")?,
        release: public_pair(options.required("--release-public")?)?,
        min_release_key_version: options.number("--min-release-key-version")?,
    };
    let body = metadata.encode();
    // Refuse to sign what a verifier would refuse to read.
    RootMetadata::decode(&body).map_err(|e| format!("the root metadata breaks a rule: {e:?}"))?;
    let object = match previous_seed {
        Some(previous) => {
            let previous = signing_pair(previous, stack)?;
            sign_rotation(&body, &pair, &previous, stack)
        }
        None => sign(Role::Root, &body, &pair, Hedge::Deterministic, stack),
    }
    .map_err(|e| format!("signing failed: {e:?}"))?;
    write(options.required("--out")?, &object)
}

fn artifact_kind(text: &str) -> Outcome<ArtifactKind> {
    Ok(match text {
        "boot-image" => ArtifactKind::BootImage,
        "kernel" => ArtifactKind::Kernel,
        "system-volume" => ArtifactKind::SystemVolume,
        "app-bundle" => ArtifactKind::AppBundle,
        "model" => ArtifactKind::Model,
        other => return Err(format!("unknown artifact kind `{other}`")),
    })
}

/// `KIND:NAME:FILE`, split at the first two colons.
fn artifact_spec(spec: &str) -> Outcome<(ArtifactKind, &str, &str)> {
    let mut parts = spec.splitn(3, ':');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(kind), Some(name), Some(path)) => Ok((artifact_kind(kind)?, name, path)),
        _ => Err(format!("--artifact `{spec}`: expected KIND:NAME:FILE")),
    }
}

/// The length and SHA-512 of a file, read in pieces.
fn measure(path: &str) -> Outcome<(u64, [u8; 64])> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let (mut hash, mut length, mut buffer) = (Sha512::new(), 0u64, vec![0u8; 1 << 20]);
    loop {
        let read = file.read(&mut buffer).map_err(|e| format!("{path}: {e}"))?;
        if read == 0 {
            return Ok((length, hash.finalize().into()));
        }
        hash.update(&buffer[..read]);
        length += read as u64;
    }
}

fn version(text: &str) -> Outcome<Version> {
    let bad = || format!("--version `{text}`: expected MAJOR.MINOR.PATCH.BUILD");
    let parts: Vec<&str> = text.split('.').collect();
    let [major, minor, patch, build] = parts.as_slice() else {
        return Err(bad());
    };
    Ok(Version {
        major: major.parse().map_err(|_| bad())?,
        minor: minor.parse().map_err(|_| bad())?,
        patch: patch.parse().map_err(|_| bad())?,
        build: build.parse().map_err(|_| bad())?,
    })
}

fn device_label(options: &Options<'_>, name: &str) -> Outcome<[u8; 16]> {
    let text = options.required(name)?;
    label(text).ok_or_else(|| format!("{name} `{text}`: 1 to 16 characters of a-z 0-9 . _ -"))
}

fn release(options: &Options<'_>, stack: StackBounds) -> Outcome<()> {
    options.only(&[
        "--seed",
        "--out",
        "--release-key-version",
        "--policy-epoch",
        "--kernel-root-version",
        "--sequence",
        "--applies-over",
        "--product",
        "--platform",
        "--version",
        "--created",
        "--expires",
        "--artifact",
        "--hedged",
        "--entropy",
    ])?;
    let pair = signing_pair(options.required("--seed")?, stack)?;
    let mut artifacts = Vec::new();
    for spec in options.all("--artifact") {
        let (kind, name, path) = artifact_spec(spec)?;
        let (length, digest) = measure(path)?;
        artifacts.push(Artifact {
            kind,
            name: name.as_bytes().to_vec(),
            length,
            digest,
        });
    }
    // The manifest lists artifacts in one order; the command line may not.
    artifacts.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    let manifest = ReleaseManifest {
        release_pair_id: pair.public().pair_id(),
        release_key_version: options.number("--release-key-version")?,
        policy_epoch: options.number("--policy-epoch")?,
        // The root metadata version the kernel in this release was built
        // against. Required: there is no safe default, and a wrong one
        // makes the release unbootable on a device (rung 2b).
        kernel_root_version: options.number("--kernel-root-version")?,
        sequence: options.number("--sequence")?,
        min_installed_sequence: options.number("--applies-over")?,
        product: device_label(options, "--product")?,
        platform: device_label(options, "--platform")?,
        version: version(options.required("--version")?)?,
        created: options.number("--created")?,
        expires: match options.optional("--expires")? {
            Some(_) => options.number("--expires")?,
            None => 0,
        },
        artifacts,
    };
    let body = manifest
        .encode()
        .map_err(|e| format!("the manifest breaks a rule: {e:?}"))?;
    let object = if options.flags.contains(&"--hedged") {
        let mut entropy = FileEntropy::open(options)?;
        sign(
            Role::Release,
            &body,
            &pair,
            Hedge::Random(&mut entropy),
            stack,
        )
    } else {
        sign(Role::Release, &body, &pair, Hedge::Deterministic, stack)
    }
    .map_err(|e| format!("signing failed: {e:?}"))?;
    write(options.required("--out")?, &object)
}

fn verify(options: &Options<'_>, stack: StackBounds) -> Outcome<()> {
    options.only(&[
        "--root",
        "--rotation",
        "--manifest",
        "--product",
        "--platform",
        "--installed-key-version",
        "--installed-sequence",
        "--policy-epoch",
        "--now",
        "--artifact",
    ])?;
    let refused = |what: &str, e| format!("{what}: refused ({e:?})");
    let mut root = TrustedRoot::anchor(&read(options.required("--root")?)?, stack)
        .map_err(|e| refused("the root", e))?;
    for rotation in options.all("--rotation") {
        root = root
            .advance(&read(rotation)?, stack)
            .map_err(|e| refused(rotation, e))?;
    }
    let product = device_label(options, "--product")?;
    let platform = device_label(options, "--platform")?;
    let device = Device {
        product: &product,
        platform: &platform,
        installed_release_key_version: options.number("--installed-key-version")?,
        installed_sequence: options.number("--installed-sequence")?,
        policy_epoch: options.number("--policy-epoch")?,
    };
    let now = match options.optional("--now")? {
        Some(_) => Some(options.number("--now")?),
        None => None,
    };
    let object = read(options.required("--manifest")?)?;
    let verified = verify_release(&root, &object, &device, now, stack)
        .map_err(|e| refused("the manifest", e))?;
    for spec in options.all("--artifact") {
        let (kind, name, path) = artifact_spec(spec)?;
        let mut check = verified
            .begin(kind, name.as_bytes())
            .map_err(|e| refused(spec, e))?;
        let mut file = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
        let mut buffer = vec![0u8; 1 << 20];
        loop {
            let read = file.read(&mut buffer).map_err(|e| format!("{path}: {e}"))?;
            if read == 0 {
                break;
            }
            check
                .update(&buffer[..read])
                .map_err(|e| refused(spec, e))?;
        }
        check.finish().map_err(|e| refused(spec, e))?;
    }
    let manifest = verified.manifest();
    let role = Envelope::decode(&object)
        .map(|e| e.role)
        .map_err(|e| refused("the manifest", e))?;
    println!(
        "ok: {role:?} manifest, sequence {}, version {}.{}.{}.{}, {} artifacts, root version {}{}",
        manifest.sequence,
        manifest.version.major,
        manifest.version.minor,
        manifest.version.patch,
        manifest.version.build,
        manifest.artifacts.len(),
        root.metadata().root_version,
        if now.is_none() {
            ", expiry not checked (no --now)"
        } else {
            ""
        }
    );
    Ok(())
}

#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Write stubs/<crate>-<version>/ from a crate's published Cargo.toml.

Usage: gen-stub.py <published crate dir>...

The method of VENDORED.md, "The stubs for other platforms": the published
crate's name, version, licence, repository, [lib] name and [features] table,
and an empty #![no_std] src/lib.rs. No upstream code is copied. Feature
entries that point at dependencies (`dep:x`, `x/feature`, `x?/feature`) are
dropped, since a stub has no dependencies; optional dependencies that were
implicit features are kept as empty features, so every feature a dependent
asks for still exists. The crate's licence files are copied beside it.
"""
import os
import shutil
import sys
import tomllib

here = os.path.dirname(os.path.abspath(__file__))


def quote(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def stub(src):
    with open(os.path.join(src, "Cargo.toml"), "rb") as f:
        m = tomllib.load(f)
    pkg = m["package"]
    name, version = pkg["name"], pkg["version"]
    # SPDX form: "A/B" is the old spelling of "A OR B".
    lic = " OR ".join(x.strip() for x in pkg.get("license", "").split("/"))
    lib = m.get("lib", {}).get("name")

    declared = m.get("features", {})
    # A feature keeps only the entries that name another declared feature.
    features = {k: [x for x in v if x in declared] for k, v in declared.items()}
    # An optional dependency no feature names with `dep:` is an implicit
    # feature of the same name.
    explicit_dep = {x[4:] for v in m.get("features", {}).values() for x in v if x.startswith("dep:")}
    tables = [m.get("dependencies", {}), m.get("build-dependencies", {})]
    tables += [t.get("dependencies", {}) for t in m.get("target", {}).values()]
    implicit = set()
    for t in tables:
        for dep, spec in t.items():
            if isinstance(spec, dict) and spec.get("optional") and dep not in explicit_dep and dep not in declared:
                implicit.add(dep)
    for dep in sorted(implicit):
        features[dep] = []

    out = os.path.join(here, "stubs", f"{name}-{version}")
    os.makedirs(os.path.join(out, "src"), exist_ok=True)
    lines = [
        f"# SPDX-License-Identifier: {lic}",
        "# LogansOS stub, not the published crate (third_party/ot61-browser/VENDORED.md,",
        '# "The stubs for other platforms"). It exists only so Cargo can resolve the',
        "# lockfile: no LogansOS build compiles it (its dependents reach it only under",
        "# other targets' cfgs, or as dev/fuzz tooling), and if one ever did, the empty",
        "# crate would fail to compile rather than build wrong.",
        "[package]",
        f"name = {quote(name)}",
        f"version = {quote(version)}",
        f"edition = {quote(str(pkg.get('edition', '2015')))}",
        f"license = {quote(lic)}",
    ]
    if pkg.get("repository"):
        lines.append(f"repository = {quote(pkg['repository'])}")
    lines += [
        f"description = {quote(f'LogansOS empty stand-in for {name} {version} (never compiled for LogansOS)')}",
        "",
        "[lib]",
    ]
    if lib:
        lines.append(f"name = {quote(lib)}")
    lines += [
        'path = "src/lib.rs"',
    ]
    lines += ["", "[features]"]
    for k, v in features.items():
        lines.append(f"{quote(k)} = [{', '.join(quote(x) for x in v)}]")
    with open(os.path.join(out, "Cargo.toml"), "w") as f:
        f.write("\n".join(lines) + "\n")
    with open(os.path.join(out, "src", "lib.rs"), "w") as f:
        f.write(f"// SPDX-License-Identifier: {lic}\n")
        f.write(f"//! Empty stand-in for `{name}` {version}; see this crate's Cargo.toml.\n")
        f.write("#![no_std]\n")
    for fn in os.listdir(src):
        if fn.upper().startswith(("LICENSE", "LICENCE", "COPYING", "UNLICENSE")) and os.path.isfile(os.path.join(src, fn)):
            shutil.copy(os.path.join(src, fn), out)
    return out


for d in sys.argv[1:]:
    print(stub(d))

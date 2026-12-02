#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Write script-closure-probe's Cargo.toml: Cargo.toml.head plus the
[patch.crates-io] table over every vendored tree.

Usage: gen-patch.py [Cargo.lock]

The table points each crate at its copy in third_party/. Where one name and
version is in several trees, the first in this order wins: ot61-mozjs's
patched mozjs crates (the product build's), ot61-browser's patched/, stubs/
and vendor/, ot61-swgl's patched/ and vendor/, ot61-mozjs's vendor/. With a
Cargo.lock (resolved against the full table first), only the packages in it
are listed, so the build prints no "patch was not used" warnings.

vendor/ wins over stubs/ here, unlike layout-smoke's table: S0 vendored the
real chrono, rustc_version and tempfile because the 0.8.0 graph compiles them
(tempfile also in a build script), where L0's graph did not. The exception is
hyper-util, whose stub is L0's hand-written one (the one type servo-net-traits
names, without the client's sockets).
"""
import os
import sys
import tomllib

here = os.path.dirname(os.path.abspath(__file__))
tp = os.path.normpath(os.path.join(here, "..", "..", "third_party"))
ORDER = [
    "ot61-mozjs/patched",
    "ot61-browser/patched",
    "ot61-browser/vendor",
    "ot61-browser/stubs",
    "ot61-swgl/patched",
    "ot61-swgl/vendor",
    "ot61-mozjs/vendor",
]

STUB_WINS = {"hyper-util"}

keep = None
if len(sys.argv) > 1:
    with open(sys.argv[1], "rb") as f:
        keep = {(p["name"], p["version"]) for p in tomllib.load(f)["package"]}

found = {}
for tree in ORDER:
    root = os.path.join(tp, tree)
    if not os.path.isdir(root):
        continue
    for d in sorted(os.listdir(root)):
        manifest = os.path.join(root, d, "Cargo.toml")
        if not os.path.isfile(manifest):
            continue
        with open(manifest, "rb") as f:
            pkg = tomllib.load(f).get("package")
        if not pkg or not isinstance(pkg.get("version"), str):
            continue
        key = (pkg["name"], pkg["version"])
        if tree == "ot61-browser/stubs" and pkg["name"] in STUB_WINS:
            found[key] = os.path.relpath(os.path.join(root, d), here)
            continue
        if keep is not None and key not in keep:
            continue
        found.setdefault(key, os.path.relpath(os.path.join(root, d), here))

by_name = {}
for (name, version), path in sorted(found.items()):
    by_name.setdefault(name, []).append((version, path))

lines = ["[patch.crates-io]"]
for name in sorted(by_name):
    for i, (version, path) in enumerate(by_name[name]):
        if i == 0:
            lines.append(f'{name} = {{ path = "{path}" }}')
        else:
            k = f"{name}_{version}".replace(".", "_").replace("+", "_").replace("-", "_")
            lines.append(f'{k} = {{ package = "{name}", path = "{path}" }}')

with open(os.path.join(here, "Cargo.toml.head")) as f:
    head = f.read()
with open(os.path.join(here, "Cargo.toml"), "w") as f:
    f.write(head + "\n".join(lines) + "\n")
print(f"{sum(len(v) for v in by_name.values())} entries")

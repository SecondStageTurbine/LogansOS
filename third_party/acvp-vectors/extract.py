#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Copy the ML-KEM-768 and ML-DSA-87 test groups out of the raw NIST ACVP
files, unchanged.

Usage: extract.py RAW_DIR OUT_DIR

RAW_DIR holds the seven files fetched with curl (see README.md), each named
<directory>.json. The script refuses a raw file whose SHA-256 is not the one
pinned below, keeps every field of every selected group and test as it is,
and prints the SHA-256 of each file it writes.

Kept: the groups whose parameterSet is ML-KEM-768 or ML-DSA-87. Left out of
those: the pre-hash (HashML-DSA) and external-mu groups, which pq-core does
not offer.
"""
import hashlib
import json
import pathlib
import sys

RAW_SHA256 = {
    "ML-KEM-keyGen-FIPS203": "1708c2d54d17a53577cd56694c002ef7a6687baaf05d567a077fee770a56d713",
    "ML-KEM-encapDecap-FIPS203": "42d4cf0816c9998fd43259ffd28773944be096a94dff2140346fa3f6de75f055",
    "ML-KEM-encapDecap-FIPS203-tr1": "d27b2713e9080430de259dc7dead23cdbec7debf392f09c0d032d444fe94c87f",
    "ML-DSA-keyGen-FIPS204": "d4f2771fcb883f8cb77503b6e10416b0e2d4f7c20f5cd4998fa387a3b8ac9c8c",
    "ML-DSA-sigGen-FIPS204": "ba88872cab864233a00a440bd8702fc6592ab28c46f556d608c82e36a6b0d3b6",
    "ML-DSA-sigGen-FIPS204-tr1": "b2dc5c6a0659c5550385be95a711fbf324e42707dfc9dd7e048c0c322ad5421e",
    "ML-DSA-sigVer-FIPS204": "4854f7925098fab1a5d934ad9d18c7173588257fded326749977630d5fe9173a",
}
PARAMETER_SETS = {"ML-KEM-768", "ML-DSA-87"}


def keep(group):
    return (
        group.get("parameterSet") in PARAMETER_SETS
        and group.get("preHash", "pure") in ("pure", "none")
        and not group.get("externalMu", False)
    )


def main():
    raw_dir, out_dir = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    for name, want in sorted(RAW_SHA256.items()):
        raw = (raw_dir / f"{name}.json").read_bytes()
        got = hashlib.sha256(raw).hexdigest()
        if got != want:
            sys.exit(f"{name}: raw SHA-256 {got}, expected {want}")
        doc = json.loads(raw)
        doc["testGroups"] = [g for g in doc["testGroups"] if keep(g)]
        cases = sum(len(g["tests"]) for g in doc["testGroups"])
        out = (json.dumps(doc, indent=0, separators=(",", ":")) + "\n").encode()
        (out_dir / f"{name}.json").write_bytes(out)
        digest = hashlib.sha256(out).hexdigest()
        print(f"{digest}  {name}.json  groups={len(doc['testGroups'])} cases={cases}")


if __name__ == "__main__":
    main()

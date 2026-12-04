<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NIST ACVP test vectors for ML-KEM-768 and ML-DSA-87

Test data for `tools/pq-logic-tests` (OT-129 rung 0b). **Tests only: nothing here is linked into, or shipped
in, any image.**

- **Source:** `https://github.com/usnistgov/ACVP-Server`, commit `c719d09ba78c58c8a2083f0967c23fafb2e088bc`
  (2026-12-01), directory `gen-val/json-files/<name>/internalProjection.json`.
- **Licence:** the NIST software notice, kept unchanged in `LICENSE-NIST.md` (it is the "License" section of the
  repository's `README.md`; the repository has no separate licence file). Source acknowledged: the National
  Institute of Standards and Technology.
- **What was changed, and when (2026-12-04):** the seven raw files total 36 MB, so `extract.py` copies out only
  the test groups for the parameter sets ML-KEM-768 and ML-DSA-87, leaving out the pre-hash and external-mu
  groups. Every field of every kept group and case is unchanged; the JSON is re-serialized. Nothing else was
  edited.

## To reproduce

```sh
base=https://raw.githubusercontent.com/usnistgov/ACVP-Server/c719d09ba78c58c8a2083f0967c23fafb2e088bc/gen-val/json-files
mkdir raw
for d in ML-KEM-keyGen-FIPS203 ML-KEM-encapDecap-FIPS203 ML-KEM-encapDecap-FIPS203-tr1 \
         ML-DSA-keyGen-FIPS204 ML-DSA-sigGen-FIPS204 ML-DSA-sigGen-FIPS204-tr1 ML-DSA-sigVer-FIPS204; do
  curl -fsSL -o raw/$d.json $base/$d/internalProjection.json
done
python3 extract.py raw .
```

`extract.py` refuses a raw file whose SHA-256 differs from the one it pins, and prints the SHA-256 of each file
it writes. `tools/pq-logic-tests/src/common.rs` pins those again and checks them before any case runs.

| File | Raw SHA-256 | Extracted SHA-256 | Groups | Cases |
|---|---|---|---:|---:|
| `ML-KEM-keyGen-FIPS203.json` | `1708c2d5…0a56d713` | `e1fe27f1…9ac8f3cb` | 1 | 25 |
| `ML-KEM-encapDecap-FIPS203.json` | `42d4cf08…de75f055` | `b62c14fe…a8d2dd2f` | 4 | 55 |
| `ML-KEM-encapDecap-FIPS203-tr1.json` | `d27b2713…fe94c87f` | `43e3f0c2…4226273f` | 5 | 87 |
| `ML-DSA-keyGen-FIPS204.json` | `d4f2771f…b8ac9c8c` | `9af3ba9b…794140af` | 1 | 25 |
| `ML-DSA-sigGen-FIPS204.json` | `ba88872c…a6b0d3b6` | `bfde6e18…7f253723` | 4 | 60 |
| `ML-DSA-sigGen-FIPS204-tr1.json` | `b2dc5c6a…2ad5421e` | `96019478…09786811` | 8 | 120 |
| `ML-DSA-sigVer-FIPS204.json` | `4854f792…5fe9173a` | `0e25b97c…7e677285` | 2 | 30 |

The full hashes are in `extract.py` and `common.rs`; this table abbreviates them.

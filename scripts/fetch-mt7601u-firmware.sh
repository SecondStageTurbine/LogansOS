#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# fetch-mt7601u-firmware.sh — fetch the MT7601U vendor firmware and its licence
# from linux-firmware at one pinned commit, check both against their pins, and
# leave them where `cargo xtask iso --wifi-dongle` looks for them.
#
# OT-131, the dongle note §1.2 (docs/DESIGN-2026-12-13-mt7601u-lenovo-lease.md).
#
# - Raw bytes over curl, never a summarizing fetch (the byte-oracle rule).
# - On any mismatch, both files are deleted and the script fails.
# - Neither file is ever committed: `*.bin` and the licence path are in
#   .gitignore. An ignore rule doesn't stop `git add -f`; review checks the tree.
# - Until J.c. answers the firmware question, no CI job runs this script and no
#   published artifact may contain the blob. It is for a local build only.
#
# The pins below must equal fw_check_logic::PRODUCT_PIN and LICENCE_PIN
# (kernel/src/drivers/usb/mt7601u/fw_check_logic.rs); a host test in
# tools/ai-ops-tests reads this file and checks they do.
set -euo pipefail

COMMIT=7d1d3d659ed51dc821c846aefa2fff66e988dca2
BASE="https://gitlab.com/kernel-firmware/linux-firmware/-/raw/${COMMIT}"

BLOB_SRC=mediatek/mt7601u.bin
BLOB_LEN=45412
BLOB_SHA256=4511b1d840e22aea2bf5fdca419c91c0d94cbfb291b9ac4f8be6d9100d1a7046

LICENCE_SRC=LICENSES/LICENCE.ralink-a-mediatek-company-firmware
LICENCE_LEN=2100
LICENCE_SHA256=8568352b57f3574f9d5b2753cdb7c6e5eb2b79e82fbb9c9ba6566947467ef508

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="${ROOT}/kernel/assets/firmware/mediatek"
BLOB_DST="${DEST}/mt7601u.bin"
LICENCE_DST="${DEST}/LICENCE.ralink-a-mediatek-company-firmware"

cleanup() {
  rm -f "${BLOB_DST}" "${LICENCE_DST}" "${BLOB_DST}.part" "${LICENCE_DST}.part"
}

# fetch <source path> <destination> <length> <sha256>
fetch() {
  local src="$1" dst="$2" len="$3" sha="$4" got_len got_sha
  curl --fail --silent --show-error --location --proto '=https' \
    --output "${dst}.part" "${BASE}/${src}"
  got_len="$(wc -c < "${dst}.part" | tr -d ' ')"
  got_sha="$(sha256sum "${dst}.part" | cut -d' ' -f1)"
  if [[ "${got_len}" != "${len}" || "${got_sha}" != "${sha}" ]]; then
    echo "fetch-mt7601u-firmware: ${src}: got ${got_len} bytes, sha256 ${got_sha}" >&2
    echo "fetch-mt7601u-firmware: expected ${len} bytes, sha256 ${sha}; deleting both files" >&2
    cleanup
    exit 1
  fi
  mv "${dst}.part" "${dst}"
  echo "fetch-mt7601u-firmware: ${src} ok (${len} bytes, sha256 ${sha})"
}

mkdir -p "${DEST}"
trap 'cleanup' ERR
fetch "${BLOB_SRC}" "${BLOB_DST}" "${BLOB_LEN}" "${BLOB_SHA256}"
fetch "${LICENCE_SRC}" "${LICENCE_DST}" "${LICENCE_LEN}" "${LICENCE_SHA256}"
trap - ERR
echo "fetch-mt7601u-firmware: staged at ${DEST} (linux-firmware ${COMMIT}); not for any CI job or published artifact"

#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# The Lenovo 80E3 run image (OT-123), built inside the dev container by
# .github/workflows/lenovo-run-image.yml, exactly as
# docs/runbook-baremetal-lenovo-80e3.md says: import Arthur's pinned model
# (fetched and licence-checked by the workflow into target/lenovo/model, the
# same way the preview workflow does), then
#
#     cargo xtask iso --with-model <neom> --usb-ehci --evidence-holds
#
# and write RUN-IMAGE.txt beside the ISO: the main commit, the command, the
# kernel build id the screen's `build:` line will show, and the ISO's SHA-256.
#
# Environment: MODEL_FILE MODEL_REPO MODEL_REV SHA REF.
set -euo pipefail

out=target/lenovo
model=$out/model
mkdir -p "$out"

echo "== neomc import (B1-1's tool) =="
cargo build -p neomc --release
target/release/neomc import "$model/$MODEL_FILE" \
    -o "$model/model-qwen2.5-0.5b.neom" \
    --vocab-output "$model/model-qwen2.5-0.5b.vocab"

# Pin the kernel's build id to the commit being built, so the `build:` line on
# the screen names it even if git inside the container can't read the tree.
export NEO_BUILD_ID="$SHA"
command=(cargo xtask iso --with-model "$model/model-qwen2.5-0.5b.neom" --usb-ehci --evidence-holds)
echo "== ${command[*]} =="
# xtask holds the .neom and the vocab to the kernel's own BLAKE3 pins and
# refuses a flag it doesn't know, so a typo fails here.
"${command[@]}"

iso=boot/neoplutarch.iso
cp "$iso" "$out/neoplutarch.iso"
iso_sha=$(sha256sum "$out/neoplutarch.iso" | cut -d' ' -f1)
neom_sha=$(sha256sum "$model/model-qwen2.5-0.5b.neom" | cut -d' ' -f1)
gguf_sha=$(sha256sum "$model/$MODEL_FILE" | cut -d' ' -f1)
cat > "$out/RUN-IMAGE.txt" <<EOF
LogansOS run image for the Lenovo 80E3 (OT-123)
===============================================

main commit:  ${SHA} (${REF})
build id:     ${NEO_BUILD_ID}   (the screen's "build: id=" line)
command:      cargo xtask iso --with-model model-qwen2.5-0.5b.neom --usb-ehci --evidence-holds
ISO:          neoplutarch.iso
ISO SHA-256:  ${iso_sha}
ISO bytes:    $(stat -c %s "$out/neoplutarch.iso")

Model:        ${MODEL_REPO} @ ${MODEL_REV}
              ${MODEL_FILE} SHA-256 ${gguf_sha}
              imported by neomc to model-qwen2.5-0.5b.neom SHA-256 ${neom_sha}
              Licence: Apache License 2.0 (MODEL-LICENSE-Apache-2.0.txt)

Write the ISO to the USB stick as a raw image (Rufus, DD image mode).
Runbook: docs/runbook-baremetal-lenovo-80e3.md
EOF
cp "$model/LICENSE" "$out/MODEL-LICENSE-Apache-2.0.txt"
cat "$out/RUN-IMAGE.txt"

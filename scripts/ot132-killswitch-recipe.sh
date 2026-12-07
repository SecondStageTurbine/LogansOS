#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# OT-132 kill-switch, the binary leg (docs/DESIGN-2026-12-05-ot132-vtd-in-images.md §9):
# build the rollback kernel (image A's feature list minus `vtd`) at a base
# commit and at HEAD, with the same toolchain, profile and NEO_BUILD_ID, and
# compare them. Passes when every .text function's instructions match after
# addresses and immediates are normalised, and .rodata is byte-identical.
#
# Usage: scripts/ot132-killswitch-recipe.sh <base-commit> [work-dir]
set -euo pipefail
base=${1:?usage: $0 <base-commit> [work-dir]}
work=${2:-$(mktemp -d)}
root=$(git rev-parse --show-toplevel)
features=$(python3 - "$root/tools/xtask/src/main.rs" <<'PY'
import re, sys
s = open(sys.argv[1]).read()
a = s.index('const PRODUCT_IMAGE_KERNEL_FEATURES: &[&str] = &[')
b = s.index('];', a)
print(','.join(f for f in re.findall(r'^\s*"([^"]+)",', s[a:b], re.M) if f != 'vtd'))
PY
)
git -C "$root" worktree add -q --detach "$work/base" "$base"
trap 'git -C "$root" worktree remove --force "$work/base"' EXIT
for side in base head; do
  src=$([ "$side" = base ] && echo "$work/base" || echo "$root")
  (cd "$src/kernel" && NEO_BUILD_ID=ot132-recipe cargo build -q --release -Zjson-target-spec \
      --features "$features" --target-dir "$work/target-$side")
done
python3 - "$work/target-base/x86_64-neoplutarch/release/kernel" \
          "$work/target-head/x86_64-neoplutarch/release/kernel" <<'PY'
import hashlib, re, subprocess, sys
def functions(path):
    out = subprocess.run(['objdump', '-d', '--no-show-raw-insn', '-j', '.text', path],
                         capture_output=True, text=True, check=True).stdout
    cur, body = None, {}
    for line in out.splitlines():
        m = re.match(r'^[0-9a-f]+ <(.+)>:$', line)
        if m:
            # LTO's numeric suffixes on local copies differ between builds.
            cur = re.sub(r'\.\d+$', '', m.group(1)); body.setdefault(cur, []); continue
        if cur is None or not line.strip():
            continue
        ins = re.sub(r'^\s*[0-9a-f]+:\s*', '', line)
        ins = re.sub(r'#.*$', '', ins); ins = re.sub(r'0x[0-9a-f]+', 'H', ins)
        ins = re.sub(r'<[^>]*>', '<S>', ins)
        body[cur].append(ins.strip())
    return {k: hashlib.sha256('\n'.join(v).encode()).hexdigest() for k, v in body.items()}
def rodata(path):
    out = subprocess.run(['objcopy', '-O', 'binary', '--only-section=.rodata', path, '/dev/stdout'],
                         capture_output=True, check=True).stdout
    return hashlib.sha256(out).hexdigest()
a, b = functions(sys.argv[1]), functions(sys.argv[2])
differ = sorted(k for k in set(a) | set(b) if a.get(k) != b.get(k))
print(f'functions base={len(a)} head={len(b)} differ={len(differ)}')
for k in differ[:40]:
    print('  differs:', k)
same_ro = rodata(sys.argv[1]) == rodata(sys.argv[2])
print('rodata identical' if same_ro else 'rodata DIFFERS')
sys.exit(0 if not differ and same_ro else 1)
PY

#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# OT-132 kill-switch, the binary leg (docs/DESIGN-2026-12-05-ot132-vtd-in-images.md §9):
# build the rollback kernel (image A's feature list minus `vtd`) at a base
# commit and at HEAD, with image A's own build settings (dev profile,
# opt-level 3, one codegen unit, -Zub-checks=no), the same toolchain and the
# same NEO_BUILD_ID, and compare them.
#
# Passes when .text, .rodata and .requests are byte-identical. .data is
# compared and reported, but a difference there does not fail the recipe:
# it holds panic source locations (file, line, column), which move whenever
# a shared file gains vtd-only lines. If .text differs, the per-function
# diagnostic lists which functions differ; it normalises only symbol
# references and branch/call targets, never immediates (relay 706 F10: the
# old recipe erased every 0x... and called `mov $1` equal to `mov $2`).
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
  # Image A's settings (tools/xtask: PRODUCT_IMAGE_KERNEL_OPT_LEVEL,
  # PRODUCT_IMAGE_KERNEL_CODEGEN_UNITS, PRODUCT_IMAGE_UB_CHECKS_OFF).
  (cd "$src/kernel" && NEO_BUILD_ID=ot132-recipe \
      CARGO_PROFILE_DEV_OPT_LEVEL=3 CARGO_PROFILE_DEV_CODEGEN_UNITS=1 \
      CARGO_TARGET_X86_64_NEOPLUTARCH_RUSTFLAGS=-Zub-checks=no \
      cargo build -q -Zjson-target-spec --features "$features" --target-dir "$work/target-$side")
done
python3 - "$work/target-base/x86_64-neoplutarch/debug/kernel" \
          "$work/target-head/x86_64-neoplutarch/debug/kernel" <<'PY'
import hashlib, re, subprocess, sys

def normalise(line):
    ins = re.sub(r'^\s*[0-9a-f]+:\s*', '', line)
    ins = re.sub(r'#.*$', '', ins)
    ins = re.sub(r'<[^>]*>', '<S>', ins)
    # A branch or call target is an address; an immediate ($0x..) or a
    # displacement is a constant and is kept.
    ins = re.sub(r'^((?:call|jmp|j[a-z]+)\s+)[0-9a-f]+', r'\1T', ins)
    return ins.strip()

# The diagnostic's own check: constants that differ must not compare equal.
assert normalise('  10: mov    $0x1,%eax') != normalise('  10: mov    $0x2,%eax')
assert normalise('  10: mov    0x10(%rdi),%eax') != normalise('  10: mov    0x18(%rdi),%eax')
assert normalise('  10: call   1234 <a>') == normalise('  20: call   5678 <b>')

def section(path, name):
    out = subprocess.run(['objcopy', '-O', 'binary', f'--only-section={name}', path, '/dev/stdout'],
                         capture_output=True, check=True).stdout
    return out

def functions(path):
    out = subprocess.run(['objdump', '-d', '--no-show-raw-insn', '-j', '.text', path],
                         capture_output=True, text=True, check=True).stdout
    cur, body = None, {}
    for line in out.splitlines():
        m = re.match(r'^[0-9a-f]+ <(.+)>:$', line)
        if m:
            cur = re.sub(r'\.\d+$', '', m.group(1)); body.setdefault(cur, []); continue
        if cur is None or not line.strip():
            continue
        body[cur].append(normalise(line))
    return {k: hashlib.sha256('\n'.join(v).encode()).hexdigest() for k, v in body.items()}

base, head = sys.argv[1], sys.argv[2]
ok = True
for name in ['.text', '.rodata', '.requests']:
    a, b = section(base, name), section(head, name)
    same = a == b
    ok &= same
    print(f'{name}: base={len(a)} head={len(b)} sha256={hashlib.sha256(b).hexdigest()} '
          + ('identical' if same else 'DIFFERS'))
a, b = section(base, '.data'), section(head, '.data')
diff = sum(x != y for x, y in zip(a, b)) + abs(len(a) - len(b))
print(f'.data: base={len(a)} head={len(b)} differing bytes={diff} (reported, not a failure: source locations)')
if not ok:
    fa, fb = functions(base), functions(head)
    differ = sorted(k for k in set(fa) | set(fb) if fa.get(k) != fb.get(k))
    print(f'functions base={len(fa)} head={len(fb)} differ={len(differ)}')
    for k in differ[:40]:
        print('  differs:', k)
sys.exit(0 if ok else 1)
PY

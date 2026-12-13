#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# OT-132 kill-switch, the binary leg (docs/DESIGN-2026-12-05-ot132-vtd-in-images.md §9):
# build the rollback kernel (image A's feature list minus `vtd`) at a base
# commit and at HEAD, with image A's own build settings (dev profile,
# opt-level 3, one codegen unit, -Zub-checks=no), the same toolchain and the
# same NEO_BUILD_ID, and compare them.
#
# Passes when .text, .rodata and .requests are byte-identical, the complete
# relocation tables are identical (every entry of every SHT_RELA/SHT_REL
# section: section, offset, type, symbol, addend, in order; relay 788 F10),
# and every .data difference is the line or column of a panic Location record
# (relay 724 F10): a 24-byte {file: &str, line: u32, col: u32} whose file
# pointer (stored, or a RELATIVE relocation's addend) names a `.rs` path in
# .rodata, with every other byte of the record identical. Those move when a
# shared file gains vtd-only lines; any other initialized-data difference
# fails. If .text differs, the per-function diagnostic lists which
# functions differ; it normalises only symbol references and branch/call
# targets, never immediates (relay 706 F10).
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

import struct

def elf(path):
    """Sections {name: (vma, file bytes)}; the complete relocation table, as
    (section, offset, type, symbol, addend) in file order (SHT_REL entries
    have addend None); RELATIVE relocations {vma: addend}; and the offsets of
    every other relocation (relay 788 F10)."""
    raw = open(path, 'rb').read()
    assert raw[:4] == b'\x7fELF' and raw[4] == 2, 'ELF64 only'
    shoff, = struct.unpack_from('<Q', raw, 0x28)
    shentsize, shnum, shstrndx = struct.unpack_from('<HHH', raw, 0x3a)
    heads = [struct.unpack_from('<IIQQQQIIQQ', raw, shoff + i * shentsize) for i in range(shnum)]
    strtab = heads[shstrndx]
    def name(off):
        start = strtab[4] + off
        return raw[start:raw.index(b'\0', start)].decode()
    secs, table, relocs, others = {}, [], {}, set()
    for h in heads:
        n = name(h[0])
        data = b'' if h[1] == 8 else raw[h[4]:h[4] + h[5]]  # SHT_NOBITS
        secs[n] = (h[3], data)
        if h[1] == 4:  # SHT_RELA
            for o in range(0, len(data), 24):
                r_off, r_info, r_add = struct.unpack_from('<QQq', data, o)
                table.append((n, r_off, r_info & 0xffffffff, r_info >> 32, r_add))
                if r_info & 0xffffffff == 8:  # R_X86_64_RELATIVE
                    # The addend is signed; a higher-half address reads
                    # negative, so take it as the unsigned address it is.
                    relocs[r_off] = r_add & 0xffffffffffffffff
                else:
                    others.add(r_off)
        elif h[1] == 9:  # SHT_REL: no addend; never resolved here
            for o in range(0, len(data), 16):
                r_off, r_info = struct.unpack_from('<QQ', data, o)
                table.append((n, r_off, r_info & 0xffffffff, r_info >> 32, None))
                others.add(r_off)
    return secs, table, relocs, others

def same_relocations(ta, tb):
    """Relay 788 F10: the complete tables, entry by entry."""
    return ta == tb

def location_only(da, db, vma, rodata, rodata_vma, relocs, relocs_b=None, others=frozenset()):
    """Every differing 4-byte word of .data is a panic Location's line or
    column, with each side's file pointer resolved through its own
    relocations and equal (relay 760 F10); returns (ok, records, first bad
    offset)."""
    if relocs_b is None:
        relocs_b = relocs
    if len(da) != len(db):
        return False, 0, -1
    words = sorted({o & ~3 for o in range(len(da)) if da[o] != db[o]})
    records = set()
    for w in words:
        good = None
        for r in (w - 16, w - 20):
            if r < 0 or r % 8 or r + 24 > len(da):
                continue
            # A record any non-RELATIVE relocation lands in is not resolved
            # here, so it is never accepted (relay 788 F10).
            if any(vma + r + k in others for k in range(0, 24, 8)):
                continue
            ptr = struct.unpack_from('<Q', da, r)[0] or relocs.get(vma + r, 0)
            ptr_b = struct.unpack_from('<Q', db, r)[0] or relocs_b.get(vma + r, 0)
            if ptr != ptr_b:
                continue
            ln = struct.unpack_from('<Q', da, r + 8)[0]
            if not (rodata_vma <= ptr and ptr + ln <= rodata_vma + len(rodata) and 0 < ln < 1024):
                continue
            path = rodata[ptr - rodata_vma:ptr - rodata_vma + ln]
            if not path.endswith(b'.rs') or not all(32 <= c < 127 for c in path):
                continue
            if da[r:r + 16] != db[r:r + 16]:
                continue
            lines = [struct.unpack_from('<II', d, r + 16) for d in (da, db)]
            if all(l > 0 and c > 0 for l, c in lines):
                good = r
                break
        if good is None:
            return False, len(records), w
        records.add(good)
    return True, len(records), None

# The classifier's own checks (relay 724 F10's counterexample): a changed
# application value fails; a changed Location line passes.
_ro = b'src/x.rs'
_loc = struct.pack('<QQII', 0x1000, len(_ro), 10, 5)
_loc2 = struct.pack('<QQII', 0x1000, len(_ro), 12, 5)
assert location_only(_loc, _loc2, 0x2000, _ro, 0x1000, {})[0]
assert not location_only(_loc + struct.pack('<Q', 1), _loc + struct.pack('<Q', 2), 0x2000, _ro, 0x1000, {})[0]
assert not location_only(struct.pack('<I', 1), struct.pack('<I', 2), 0x2000, _ro, 0x1000, {})[0]
# A relocated (zero-stored) higher-half pointer resolves through its
# RELATIVE addend.
_hi = 0xffffffff80001000
assert location_only(struct.pack('<QQII', 0, len(_ro), 10, 5), struct.pack('<QQII', 0, len(_ro), 11, 5),
                     0xffffffff80002000, _ro, _hi, {0xffffffff80002000: _hi})[0]
# Relay 760 F10: a relocated file pointer retargeted (a.rs -> b.rs) along
# with a line change is not a line move.
_ro2 = b'src/a.rssrc/b.rs'
_z10 = struct.pack('<QQII', 0, 8, 10, 5)
_z12 = struct.pack('<QQII', 0, 8, 12, 5)
assert not location_only(_z10, _z12, 0xffffffff80002000, _ro2, _hi,
                         {0xffffffff80002000: _hi}, {0xffffffff80002000: _hi + 8})[0]
# A changed file pointer is not a line move.
assert not location_only(_loc, struct.pack('<QQII', 0x1001, 7, 10, 5), 0x2000, _ro, 0x1000, {})[0]
# Relay 788 F10 (the reviewer's counterexample): the same .data, and an
# R_X86_64_64 entry at data VMA 0x4000 whose addend is 0x2000 in the base and
# 0x2008 at head. The RELATIVE-only maps agree; the complete tables don't.
_base_t = [('.rela.dyn', 0x4000, 1, 3, 0x2000)]
_head_t = [('.rela.dyn', 0x4000, 1, 3, 0x2008)]
def _relative_only(t):
    return {o: a for (_, o, ty, _, a) in t if ty == 8}
assert _relative_only(_base_t) == _relative_only(_head_t)  # the old check passed
assert not same_relocations(_base_t, _head_t)
# Order, count, type and symbol all count.
_rel = ('.rela.dyn', 0x10, 8, 0, 0x20)
assert same_relocations([_rel, _base_t[0]], [_rel, _base_t[0]])
assert not same_relocations([_rel, _base_t[0]], [_base_t[0], _rel])
assert not same_relocations([_rel], [_rel, _rel])
assert not same_relocations([_rel], [('.rela.dyn', 0x10, 1, 0, 0x20)])
assert not same_relocations([_rel], [('.rela.dyn', 0x10, 8, 1, 0x20)])
# A Location record with a non-RELATIVE relocation in it is not accepted,
# even with identical tables.
assert not location_only(_z10, _z12, 0xffffffff80002000, _ro2, _hi,
                         {}, {}, frozenset({0xffffffff80002000}))[0]

base, head = sys.argv[1], sys.argv[2]
ok = True
for name in ['.text', '.rodata', '.requests']:
    a, b = section(base, name), section(head, name)
    same = a == b
    ok &= same
    print(f'{name}: base={len(a)} head={len(b)} sha256={hashlib.sha256(b).hexdigest()} '
          + ('identical' if same else 'DIFFERS'))
sa, ta, ra, oa = elf(base)
sb, tb, rb, ob = elf(head)
# Relay 788 F10: the complete relocation tables must be the same.
same_relocs = same_relocations(ta, tb)
types = sorted({t[2] for t in ta})
print('relocations: base={} head={} types={} {}'.format(
    len(ta), len(tb), types, 'identical' if same_relocs else 'DIFFER'))
ok &= same_relocs
dvma, da = sa['.data']
_, db = sb['.data']
rvma, rodata = sa['.rodata']
loc_ok, records, bad = location_only(da, db, dvma, rodata, rvma, ra, rb, oa | ob)
diff = sum(x != y for x, y in zip(da, db)) + abs(len(da) - len(db))
if loc_ok:
    print(f'.data: base={len(da)} head={len(db)} differing bytes={diff}, all inside {records} panic Location line/column fields')
else:
    print(f'.data: base={len(da)} head={len(db)} differing bytes={diff}: NOT only panic locations (first at offset {bad})')
ok &= loc_ok
if not ok:
    fa, fb = functions(base), functions(head)
    differ = sorted(k for k in set(fa) | set(fb) if fa.get(k) != fb.get(k))
    print(f'functions base={len(fa)} head={len(fb)} differ={len(differ)}')
    for k in differ[:40]:
        print('  differs:', k)
sys.exit(0 if ok else 1)
PY

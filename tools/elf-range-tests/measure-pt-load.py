# SPDX-License-Identifier: MPL-2.0
"""B-22 evidence (relay 1005): each ELF's highest page-aligned PT_LOAD end,
against the loader's limit (USER_HEAP_BASE, `kernel/src/loader/elf_range.rs`).

Usage: python3 measure-pt-load.py ELF...

Prints one row per ELF: the path, its PT_LOAD count, its highest aligned end
(the value `segment_pages` compares) and the headroom to the limit. Exits 1 if
any ELF reaches the limit, 2 if a file isn't an ELF64 executable.
"""

import struct
import sys

IMAGE_LIMIT = 0x0000_4000_0000_0000
PAGE = 0x1000
PT_LOAD = 1


def highest_end(path):
    with open(path, "rb") as f:
        d = f.read()
    if d[:4] != b"\x7fELF" or d[4] != 2 or d[5] != 1:
        raise ValueError("not a little-endian ELF64")
    (phoff,) = struct.unpack_from("<Q", d, 0x20)
    phentsize, phnum = struct.unpack_from("<HH", d, 0x36)
    count, top = 0, 0
    for i in range(phnum):
        p_type, _flags, _off, vaddr, _paddr, _filesz, memsz, _align = struct.unpack_from(
            "<IIQQQQQQ", d, phoff + i * phentsize
        )
        if p_type != PT_LOAD:
            continue
        count += 1
        end = (vaddr + memsz + PAGE - 1) & ~(PAGE - 1)
        top = max(top, end)
    return count, top


def main():
    worst = 0
    bad = False
    print(f"| ELF | PT_LOADs | highest aligned end | headroom to 0x{IMAGE_LIMIT:x} |")
    print("|---|---|---|---|")
    for path in sys.argv[1:]:
        try:
            count, top = highest_end(path)
        except (OSError, ValueError, struct.error) as e:
            print(f"error: {path}: {e}")
            sys.exit(2)
        worst = max(worst, top)
        if top > IMAGE_LIMIT:
            bad = True
        print(f"| `{path}` | {count} | 0x{top:x} ({top / (1 << 20):.1f} MiB) | {(IMAGE_LIMIT - top) / (1 << 40):.4f} TiB |")
    print(f"\nhighest of all: 0x{worst:x}; limit 0x{IMAGE_LIMIT:x}; {'REACHES THE LIMIT' if bad else 'all below'}")
    sys.exit(1 if bad else 0)


main()

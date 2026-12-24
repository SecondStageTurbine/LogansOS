# SPDX-License-Identifier: MPL-2.0
"""Relay 1021/1033: are two kernels the same loaded image, byte for byte?

Usage: python3 image-compare.py A.elf B.elf

This is the off-mode claim's evidence. It interprets no symbol and no
relocation; it compares exactly what the loader puts in memory:

- the ELF header's type, machine and entry point;
- every PT_LOAD segment, in order: virtual address, file size, memory size,
  flags, alignment, and its file bytes (the bytes loaded; the rest of memsz
  is zero-filled by definition);
- every allocated section (SHF_ALLOC), in order: name, type, flags, address,
  size, and its bytes unless it is NOBITS, so a difference is reported by
  section name.

Not compared, because they are not loaded: symbol tables, string tables,
relocation sections emitted for tools, debug info, and file offsets.

Exit status: 0 if the two images are identical; 1 if they differ (every
difference is printed); 2 on any error, including any malformed, truncated
or out-of-range input.
"""

import struct
import sys

PT_LOAD = 1
SHF_ALLOC = 0x2
SHT_NOBITS = 8


class Bad(Exception):
    pass


def take(data, off, n, what):
    if off < 0 or n < 0 or off + n > len(data):
        raise Bad(f"{what} at {off:#x}+{n:#x} is outside the file ({len(data):#x} bytes)")
    return data[off : off + n]


def parse(path):
    with open(path, "rb") as f:
        d = f.read()
    h = take(d, 0, 64, "ELF header")
    if h[:4] != b"\x7fELF" or h[4] != 2 or h[5] != 1:
        raise Bad("not a little-endian ELF64")
    e_type, e_machine = struct.unpack_from("<HH", h, 16)
    (e_entry, e_phoff, e_shoff) = struct.unpack_from("<QQQ", h, 24)
    e_phentsize, e_phnum, e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHHHH", h, 54)
    if e_phentsize != 56 or e_shentsize != 64:
        raise Bad(f"unexpected header entry sizes {e_phentsize}/{e_shentsize}")
    loads = []
    for i in range(e_phnum):
        p = take(d, e_phoff + i * 56, 56, f"program header {i}")
        typ, flags, off, vaddr, _paddr, filesz, memsz, align = struct.unpack("<IIQQQQQQ", p)
        if typ != PT_LOAD:
            continue
        if filesz > memsz:
            raise Bad(f"PT_LOAD {i}: filesz {filesz:#x} > memsz {memsz:#x}")
        loads.append((vaddr, filesz, memsz, flags, align, take(d, off, filesz, f"PT_LOAD {i} bytes")))
    if not loads:
        raise Bad("no PT_LOAD segment")
    shdrs = [struct.unpack("<IIQQQQIIQQ", take(d, e_shoff + i * 64, 64, f"section header {i}")) for i in range(e_shnum)]
    if not 0 <= e_shstrndx < e_shnum:
        raise Bad(f"section-name table index {e_shstrndx} out of range")
    _n, _t, _f, _a, stroff, strsize, *_ = shdrs[e_shstrndx]
    names = take(d, stroff, strsize, "section-name table")
    sections = []
    for i, (name, typ, flags, addr, off, size, *_rest) in enumerate(shdrs):
        if not flags & SHF_ALLOC:
            continue
        end = names.find(b"\0", name)
        if name >= len(names) or end < 0:
            raise Bad(f"section {i}: name offset {name:#x} out of range")
        body = b"" if typ == SHT_NOBITS else take(d, off, size, f"section {i} bytes")
        sections.append((names[name:end].decode("utf-8", "replace"), typ, flags, addr, size, body))
    return (e_type, e_machine, e_entry), loads, sections


def load(path):
    try:
        return parse(path)
    except Exception as e:  # every failure to read or parse is an error, never a verdict
        print(f"error: {path}: {type(e).__name__}: {e}")
        sys.exit(2)


def main():
    if len(sys.argv) != 3:
        print("error: usage: image-compare.py A.elf B.elf")
        sys.exit(2)
    (ha, la, sa), (hb, lb, sb) = load(sys.argv[1]), load(sys.argv[2])
    diffs = []
    if ha != hb:
        diffs.append(f"ELF header (type, machine, entry): {ha} vs {hb}")
    if len(la) != len(lb):
        diffs.append(f"PT_LOAD count: {len(la)} vs {len(lb)}")
    for i, (a, b) in enumerate(zip(la, lb)):
        if a[:5] != b[:5]:
            diffs.append(f"PT_LOAD {i}: (vaddr, filesz, memsz, flags, align) {tuple(map(hex, a[:5]))} vs {tuple(map(hex, b[:5]))}")
        elif a[5] != b[5]:
            first = next(k for k in range(len(a[5])) if a[5][k] != b[5][k])
            diffs.append(f"PT_LOAD {i}: bytes differ, first at vaddr {a[0] + first:#x}")
    if [s[:5] for s in sa] != [s[:5] for s in sb]:
        diffs.append("allocated section table (name, type, flags, address, size) differs")
    for a, b in zip(sa, sb):
        if a[:5] == b[:5] and a[5] != b[5]:
            diffs.append(f"section {a[0]}: bytes differ")
    total = sum(x[1] for x in la)
    print(f"image: {len(la)} PT_LOAD segment(s), {total} loaded file bytes, {len(sa)} allocated section(s)")
    for line in diffs:
        print(f"differs: {line}")
    if diffs:
        print(f"RESULT: DIFFERENT ({len(diffs)})")
        sys.exit(1)
    print("RESULT: IDENTICAL")


main()

# SPDX-License-Identifier: MPL-2.0
"""Relay 1021/1033/1037: do two kernels give the loader the same input?

Usage: python3 image-compare.py A.elf B.elf

This is the off-mode claim's evidence. It interprets no symbol. It compares
every input the ELF loader (Limine) reads:

- the ELF header's identification, type, machine, version, entry point,
  flags and program-header table location and shape;
- every program header, all fields (type, flags, offset, virtual and physical
  address, file and memory size, alignment), and each segment's file bytes.
  A program-header type it doesn't know is an error;
- the PT_DYNAMIC entries, and every table they point to with a size (RELA,
  REL, RELR, JMPREL, STRTAB), by address, size and bytes. Tables pointed to
  without a size (SYMTAB, HASH, GNU_HASH) must lie in loaded bytes, which are
  already compared. A dynamic tag it doesn't know, a missing DT_NULL, or a
  table outside the loaded bytes is an error;
- every allocated section (SHF_ALLOC), so a difference is reported by name.

What IDENTICAL proves: the two files hand the loader the same headers, the
same bytes for every segment, and the same dynamic relocation tables. A
deterministic loader given the same slide and the same boot inputs therefore
builds the same image after load, relocations applied.

Not covered, and assumed fixed between the two runs: the loader itself, the
firmware, the boot protocol's responses, separately loaded modules, and the
KASLR slide. Not compared because no loader reads them: the section table
and the non-allocated sections (.symtab, .strtab, debug info, the
--emit-relocs records). Allocated .dynsym, .dynstr and .rela.dyn are compared.

Exit status: 0 if identical; 1 if they differ (every difference is printed);
2 on any error, including malformed, truncated, out-of-range or unknown input.
"""

import struct
import sys

PT_LOAD, PT_DYNAMIC = 1, 2
# Program-header types this tool knows. Any other type is an error (exit 2):
# a loader input the tool doesn't understand can't be called equal.
KNOWN_PT = {
    0: "NULL",
    1: "LOAD",
    2: "DYNAMIC",
    4: "NOTE",
    6: "PHDR",
    0x6474E550: "GNU_EH_FRAME",
    0x6474E551: "GNU_STACK",
    0x6474E552: "GNU_RELRO",
}
# Dynamic tags this tool knows: (name, pointer tag's size tag, or None).
# Any other tag is an error, for the same reason.
KNOWN_DT = {
    0: ("NULL", None),
    2: ("PLTRELSZ", None),
    4: ("HASH", None),
    5: ("STRTAB", 10),
    6: ("SYMTAB", None),
    7: ("RELA", 8),
    8: ("RELASZ", None),
    9: ("RELAENT", None),
    10: ("STRSZ", None),
    11: ("SYMENT", None),
    17: ("REL", 18),
    18: ("RELSZ", None),
    19: ("RELENT", None),
    20: ("PLTREL", None),
    21: ("DEBUG", None),
    22: ("TEXTREL", None),
    23: ("JMPREL", 2),
    24: ("BIND_NOW", None),
    30: ("FLAGS", None),
    35: ("RELRSZ", None),
    36: ("RELR", 35),
    37: ("RELRENT", None),
    0x6FFFFEF5: ("GNU_HASH", None),
    0x6FFFFFF9: ("RELACOUNT", None),
    0x6FFFFFFA: ("RELCOUNT", None),
    0x6FFFFFFB: ("FLAGS_1", None),
}
# Pointer tags whose table extent isn't given by a size tag: each must still
# lie in loaded bytes (its bytes are then compared as part of its segment).
POINTER_ONLY = {4, 6, 0x6FFFFEF5}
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
    e_type, e_machine, e_version = struct.unpack_from("<HHI", h, 16)
    e_entry, e_phoff, e_shoff, e_flags = struct.unpack_from("<QQQI", h, 24)
    e_ehsize, e_phentsize, e_phnum, e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHHHHH", h, 52)
    if e_phentsize != 56 or e_shentsize != 64:
        raise Bad(f"unexpected header entry sizes {e_phentsize}/{e_shentsize}")
    # Every ELF-header field a loader reads; the section-table fields are not
    # loader inputs (they are used below only to name sections).
    header = (h[:16], e_type, e_machine, e_version, e_entry, e_flags, e_phoff, e_ehsize, e_phentsize, e_phnum)

    phdrs, segbytes, loads = [], [], []
    for i in range(e_phnum):
        p = take(d, e_phoff + i * 56, 56, f"program header {i}")
        ph = struct.unpack("<IIQQQQQQ", p)
        typ, flags, off, vaddr, paddr, filesz, memsz, align = ph
        if typ not in KNOWN_PT:
            raise Bad(f"program header {i}: type {typ:#x} is not one this tool knows")
        if filesz > memsz:
            raise Bad(f"program header {i}: filesz {filesz:#x} > memsz {memsz:#x}")
        phdrs.append(ph)
        segbytes.append(take(d, off, filesz, f"program header {i} bytes"))
        if typ == PT_LOAD:
            loads.append((vaddr, off, filesz))
    if not loads:
        raise Bad("no PT_LOAD segment")

    def loaded(vaddr, size, what):
        for base, off, filesz in loads:
            if base <= vaddr and vaddr + size <= base + filesz:
                return take(d, off + vaddr - base, size, what)
        raise Bad(f"{what} at {vaddr:#x}+{size:#x} is not in any PT_LOAD file bytes")

    dyns = [k for k, ph in enumerate(phdrs) if ph[0] == PT_DYNAMIC]
    if len(dyns) > 1:
        raise Bad("more than one PT_DYNAMIC")
    dynamic, tables = [], []
    if dyns:
        raw = segbytes[dyns[0]]
        if len(raw) == 0 or len(raw) % 16:
            raise Bad(f"PT_DYNAMIC file size {len(raw):#x} is not a nonzero multiple of 16")
        loaded(phdrs[dyns[0]][3], len(raw), "PT_DYNAMIC")
        for k in range(0, len(raw), 16):
            tag, val = struct.unpack_from("<qQ", raw, k)
            if tag not in KNOWN_DT:
                raise Bad(f"dynamic tag {tag:#x} is not one this tool knows")
            dynamic.append((tag, val))
            if tag == 0:
                break
        else:
            raise Bad("PT_DYNAMIC has no DT_NULL")
        values = dict(dynamic)
        for tag, val in dynamic:
            name, size_tag = KNOWN_DT[tag]
            if size_tag is not None:
                if size_tag not in values:
                    raise Bad(f"DT_{name} without its size tag")
                tables.append((name, val, values[size_tag], loaded(val, values[size_tag], f"DT_{name} table")))
            elif tag in POINTER_ONLY:
                loaded(val, 1, f"DT_{name} table")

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
    return header, phdrs, segbytes, dynamic, tables, sections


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
    (ha, pa, ba, da, ta, sa), (hb, pb, bb, db, tb, sb) = load(sys.argv[1]), load(sys.argv[2])
    diffs = []
    if ha != hb:
        diffs.append("ELF header (ident, type, machine, version, entry, flags, program-header table)")
    if len(pa) != len(pb):
        diffs.append(f"program-header count: {len(pa)} vs {len(pb)}")
    for i, (a, b) in enumerate(zip(pa, pb)):
        kind = KNOWN_PT[a[0]]
        if a != b:
            diffs.append(f"program header {i} ({kind}): {tuple(map(hex, a))} vs {tuple(map(hex, b))}")
        elif ba[i] != bb[i]:
            first = next(k for k in range(len(ba[i])) if ba[i][k] != bb[i][k])
            diffs.append(f"program header {i} ({kind}): bytes differ, first at vaddr {a[3] + first:#x}")
    if da != db:
        diffs.append("dynamic table entries differ")
    if [t[:3] for t in ta] != [t[:3] for t in tb]:
        diffs.append("dynamic-referenced tables (name, address, size) differ")
    for a, b in zip(ta, tb):
        if a[:3] == b[:3] and a[3] != b[3]:
            diffs.append(f"DT_{a[0]} table: bytes differ")
    if [s[:5] for s in sa] != [s[:5] for s in sb]:
        diffs.append("allocated section table (name, type, flags, address, size) differs")
    for a, b in zip(sa, sb):
        if a[:5] == b[:5] and a[5] != b[5]:
            diffs.append(f"section {a[0]}: bytes differ")
    nload = sum(1 for p in pa if p[0] == PT_LOAD)
    total = sum(len(ba[i]) for i, p in enumerate(pa) if p[0] == PT_LOAD)
    print(
        f"image: {len(pa)} program header(s), {nload} PT_LOAD, {total} loaded file bytes, "
        f"{len(da)} dynamic entries, {len(ta)} dynamic-referenced table(s), {len(sa)} allocated section(s)"
    )
    for line in diffs:
        print(f"differs: {line}")
    if diffs:
        print(f"RESULT: DIFFERENT ({len(diffs)})")
        sys.exit(1)
    print("RESULT: IDENTICAL")

main()

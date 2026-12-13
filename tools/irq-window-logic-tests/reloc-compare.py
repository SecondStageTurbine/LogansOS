# SPDX-License-Identifier: MPL-2.0
"""Relay 999: compare two kernels symbol by symbol, by their bytes.

Usage: python3 reloc-compare.py A.elf B.elf

Both kernels must be linked with `--emit-relocs`, so each keeps its link-time
relocation records. For every sized function and data object, the script
compares:

- the symbol's bytes, exactly, except the bytes a relocation record covers.
  Those bytes are the only ones the linker fills in, and they are where the
  layout differs between the two builds;
- the symbol's relocation list, exactly: each record's offset in the symbol, its
  type, and what it refers to.
  - A named target is compared by its name, with the crate hash normalized,
    plus the addend.
  - A section-relative target is resolved to the named symbol covering it,
    plus the offset into that symbol.
  - Anonymous data (an unnamed string or constant) is compared by the 32 bytes
    at the address it refers to.

Symbol names are normalized only for the crate hash (`Cs<hash>_`) and the
legacy `17h<hash>E` suffix. Two symbols that normalize to the same key are an
error, as are a parse failure, an unknown relocation type and an empty symbol
set.

Exit status: 0 only if the two kernels have the same symbols and every one is
equal; 1 on a difference; 2 on an error. It prints every difference.
"""

import re
import struct
import sys

RELOC_SIZE = {
    1: 8,   # R_X86_64_64
    2: 4,   # PC32
    3: 4,   # GOT32
    4: 4,   # PLT32
    8: 8,   # RELATIVE
    9: 4,   # GOTPCREL
    10: 4,  # 32
    11: 4,  # 32S
    12: 2,  # 16
    13: 2,  # PC16
    14: 1,  # 8
    15: 1,  # PC8
    24: 8,  # PC64
    41: 4,  # GOTPCRELX
    42: 4,  # REX_GOTPCRELX
}

STT_OBJECT, STT_FUNC, STT_SECTION = 1, 2, 3
SHT_SYMTAB, SHT_RELA, SHT_NOBITS = 2, 4, 8


def die(msg):
    print(f"error: {msg}")
    sys.exit(2)


def norm(name):
    name = re.sub(r"Cs[0-9A-Za-z]+_", "CsX_", name)
    name = re.sub(r"17h[0-9a-f]{16}E$", "17hXE", name)
    return name


class Elf:
    def __init__(self, path):
        with open(path, "rb") as f:
            self.data = f.read()
        d = self.data
        if d[:4] != b"\x7fELF" or d[4] != 2 or d[5] != 1:
            die(f"{path}: not a little-endian ELF64")
        (shoff,) = struct.unpack_from("<Q", d, 0x28)
        shentsize, shnum, shstrndx = struct.unpack_from("<HHH", d, 0x3A)
        self.sections = []
        for i in range(shnum):
            o = shoff + i * shentsize
            name, typ, flags, addr, off, size, link, info, align, entsize = struct.unpack_from(
                "<IIQQQQIIQQ", d, o
            )
            self.sections.append(dict(name=name, type=typ, addr=addr, off=off, size=size, link=link, info=info))
        strtab = self.sections[shstrndx]
        for s in self.sections:
            s["name"] = self.cstr(strtab["off"] + s["name"])
        self.symbols = []
        symtabs = [s for s in self.sections if s["type"] == SHT_SYMTAB]
        if len(symtabs) != 1:
            die(f"{path}: expected one .symtab, found {len(symtabs)}")
        st = symtabs[0]
        names = self.sections[st["link"]]
        for i in range(st["size"] // 24):
            o = st["off"] + i * 24
            n, info, other, shndx, value, size = struct.unpack_from("<IBBHQQ", d, o)
            self.symbols.append(
                dict(name=self.cstr(names["off"] + n), type=info & 0xF, shndx=shndx, value=value, size=size)
            )
        self.relocs = []
        for s in self.sections:
            if s["type"] != SHT_RELA or s["link"] != self.sections.index(st):
                continue
            for i in range(s["size"] // 24):
                off, info, addend = struct.unpack_from("<QQq", d, s["off"] + i * 24)
                self.relocs.append((off, info & 0xFFFFFFFF, info >> 32, addend))
        if not self.relocs:
            die(f"{path}: no relocation records (link with --emit-relocs)")
        self.relocs.sort()
        self.named = sorted(
            (s for s in self.symbols if s["size"] > 0 and s["type"] in (STT_OBJECT, STT_FUNC) and s["name"]),
            key=lambda s: s["value"],
        )
        self.starts = [s["value"] for s in self.named]

    def cstr(self, off):
        end = self.data.index(b"\0", off)
        return self.data[off:end].decode("utf-8", "replace")

    def bytes_at(self, addr, n):
        for s in self.sections:
            if s["type"] != SHT_NOBITS and s["addr"] <= addr < s["addr"] + s["size"] and s["addr"]:
                o = s["off"] + addr - s["addr"]
                return self.data[o : o + min(n, s["addr"] + s["size"] - addr)]
        return None

    def covering(self, addr):
        import bisect

        i = bisect.bisect_right(self.starts, addr) - 1
        if i >= 0:
            s = self.named[i]
            if s["value"] <= addr < s["value"] + s["size"]:
                return s
        return None

    def target(self, symidx, addend):
        sym = self.symbols[symidx]
        if sym["name"] and sym["type"] != STT_SECTION:
            return ("sym", norm(sym["name"]), addend)
        addr = sym["value"] + addend
        cov = self.covering(addr)
        if cov is None:
            cov = self.covering(addr + 4)  # a PC-relative addend of -4 at a symbol's start
            if cov is not None:
                return ("in", norm(cov["name"]), addr - cov["value"])
            window = self.bytes_at(addr, 32)
            return ("anon", window.hex() if window is not None else "unmapped")
        return ("in", norm(cov["name"]), addr - cov["value"])

    def table(self):
        import bisect

        out = {}
        for s in self.named:
            key = (s["type"], norm(s["name"]))
            if key in out:
                die(f"two symbols normalize to the same key: {key[1]}")
            body = self.bytes_at(s["value"], s["size"])
            if body is None:
                body = b""  # .bss: no bytes, compared by its relocations and size
            body = bytearray(body)
            lo = bisect.bisect_left(self.relocs, (s["value"], -1, -1, -1))
            recs = []
            for off, typ, symidx, addend in self.relocs[lo:]:
                if off >= s["value"] + s["size"]:
                    break
                if typ not in RELOC_SIZE:
                    die(f"unknown relocation type {typ} in {s['name']}")
                rel = off - s["value"]
                for k in range(RELOC_SIZE[typ]):
                    if rel + k < len(body):
                        body[rel + k] = 0
                recs.append((rel, typ, self.target(symidx, addend)))
            out[key] = (s["size"], bytes(body), recs)
        if not out:
            die("no sized symbols")
        return out


def main():
    if len(sys.argv) != 3:
        die("usage: reloc-compare.py A.elf B.elf")
    a = Elf(sys.argv[1]).table()
    b = Elf(sys.argv[2]).table()
    only_a = sorted(k[1] for k in set(a) - set(b))
    only_b = sorted(k[1] for k in set(b) - set(a))
    diff = sorted(k[1] for k in set(a) & set(b) if a[k] != b[k])
    funcs = sum(1 for k in a if k[0] == STT_FUNC)
    objs = sum(1 for k in a if k[0] == STT_OBJECT)
    nbytes = sum(v[0] for v in a.values())
    nrel = sum(len(v[2]) for v in a.values())
    print(f"symbols: {funcs} functions, {objs} objects, {nbytes} bytes, {nrel} relocations")
    for name in only_a:
        print(f"only in A: {name}")
    for name in only_b:
        print(f"only in B: {name}")
    for name in diff:
        print(f"differs: {name}")
    if only_a or only_b or diff:
        print(f"RESULT: DIFFERENT ({len(only_a)} only in A, {len(only_b)} only in B, {len(diff)} differ)")
        sys.exit(1)
    print("RESULT: IDENTICAL")


main()

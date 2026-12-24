# SPDX-License-Identifier: MPL-2.0
"""A DIAGNOSTIC: which functions and objects differ between two kernels.

Usage: python3 reloc-compare.py A.elf B.elf

This is not the off-mode evidence; `image-compare.py` is (relay 1033: the
claim rests on the loaded image being byte-identical). This script answers the
follow-up question when two images do differ: which symbols changed, and how.

Both kernels must be linked with `--emit-relocs`. For every sized function
and data object it compares the size, the bytes outside relocated fields, and
each relocation's offset, type and target:
  - a named, sized function or object: its normalized name plus the addend
    (its contents are its own record);
  - an absolute symbol: name, value and addend;
  - an undefined symbol: name and addend;
  - a named label past its section's end (`__kernel_image_end`): name, addend,
    section, and its distance past the section's end;
  - anything else, named by S + A (never by a guess at the instruction's
    length): when every byte of [S + A, S + A + 8] lies in sized symbols, each
    of those symbols with S + A's offset from its start (their bytes are their
    own records); otherwise the section, the offset into it, and a SHA-256 of
    the whole section. The address reached is S + A + k, k from 0 to 8, fixed
    by the instruction's own (compared) bytes, so it is inside that window.

Symbol names are normalized only for the crate hash (`Cs<hash>_`) and the
legacy `17h<hash>E` suffix. Two symbols that normalize to the same key, an
unknown relocation type, an unmapped target, an empty symbol set and any
malformed, truncated or out-of-range input are errors.

Known limits, as a diagnostic: it reports by symbol, so bytes outside every
sized symbol are seen only through the references to them, and the
whole-section rule reports a reference as different whenever anything else in
that section changed. It can over-report; it is not used to claim equality.

It prints the records that differ in their own bytes or targets first, then
those that differ only through a reference into a section that changed
somewhere. Exit status: 0 if no symbol differs; 1 on a difference; 2 on an
error.
"""

import bisect
import hashlib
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
SHN_UNDEF, SHN_ABS = 0, 0xFFF1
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
        # Relay 1033 R4.2: every table must lie inside the file.
        if shentsize != 64 or shoff + shnum * 64 > len(d) or shstrndx >= shnum:
            die(f"{path}: section table out of range")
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
        self.section_hash = {}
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
        i = bisect.bisect_right(self.starts, addr) - 1
        if i >= 0:
            s = self.named[i]
            if s["value"] <= addr < s["value"] + s["size"]:
                return s
        return None

    def section_of(self, addr):
        """The allocated section holding `addr`, or ending exactly at it."""
        best = None
        for s in self.sections:
            if not s["addr"]:
                continue
            if s["addr"] <= addr < s["addr"] + s["size"]:
                return s
            if addr == s["addr"] + s["size"] and best is None:
                best = s
        return best

    def in_section(self, addr, shndx):
        """A target no single sized symbol holds: its section, its offset
        from the section start, and a SHA-256 of the whole section."""
        sec = None
        if 0 < shndx < len(self.sections) and self.sections[shndx]["addr"]:
            sec = self.sections[shndx]
        if sec is None:
            sec = self.section_of(addr)
        if sec is None:
            die(f"relocation target {addr:#x} is in no section")
        lo, hi = sec["addr"], sec["addr"] + sec["size"]
        if not lo - 16 <= addr <= hi + 16:
            die(f"relocation target {addr:#x} is outside its section {sec['name']}")
        key = sec["name"]
        if key not in self.section_hash:
            if sec["type"] == SHT_NOBITS:
                self.section_hash[key] = ("nobits", sec["size"])
            else:
                blob = self.data[sec["off"] : sec["off"] + sec["size"]]
                if len(blob) != sec["size"]:
                    die(f"section {key} is truncated")
                self.section_hash[key] = (sec["size"], hashlib.sha256(blob).hexdigest())
        return ("section", key, addr - lo, self.section_hash[key])

    def target(self, symidx, addend, typ):
        sym = self.symbols[symidx]
        if sym["shndx"] == SHN_ABS and sym["type"] != STT_SECTION:
            return ("abs", norm(sym["name"]), sym["value"], addend)
        if sym["shndx"] == SHN_UNDEF:
            return ("undef", norm(sym["name"]), addend)
        if sym["name"] and sym["type"] in (STT_OBJECT, STT_FUNC) and sym["size"] > 0:
            return ("sym", norm(sym["name"]), addend)
        if sym["name"] and sym["type"] != STT_SECTION and 0 < sym["shndx"] < len(self.sections):
            sec = self.sections[sym["shndx"]]
            hi = sec["addr"] + sec["size"]
            if sym["value"] > hi:
                # A linker-script marker past its section (`__kernel_image_end`,
                # page-aligned after .bss): by name, addend, section and its
                # distance past the section's end.
                return ("label-past", norm(sym["name"]), addend, sec["name"], sym["value"] - hi)
        # Relay 1033 R4.1: the address an instruction reaches is S + A + k, where
        # k (0 for an absolute field; 4 plus any trailing immediate, so at most
        # 8, for a PC-relative one) is fixed by the instruction's own bytes,
        # which are compared separately. So the target is named by S + A, never
        # by a guess at k: inside one sized symbol if [S + A, S + A + 8] lies
        # wholly in it, otherwise as an offset into its section, with the
        # whole section's bytes hashed.
        base = sym["value"] + addend
        held = []
        a = base
        while a <= base + 8:
            cov = self.covering(a)
            if cov is None:
                return self.in_section(base, sym["shndx"])
            held.append((norm(cov["name"]), base - cov["value"]))
            a = cov["value"] + cov["size"]
        return ("in", tuple(held))

    def table(self):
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
                recs.append((rel, typ, self.target(symidx, addend, typ)))
            out[key] = (s["size"], bytes(body), recs)
        if not out:
            die("no sized symbols")
        return out


def load(path):
    try:
        return Elf(path).table()
    except SystemExit:
        raise
    except Exception as e:  # any failure to read or parse is an error, never a verdict
        die(f"{path}: malformed or truncated ELF ({type(e).__name__}: {e})")


def main():
    if len(sys.argv) != 3:
        die("usage: reloc-compare.py A.elf B.elf")
    a = load(sys.argv[1])
    b = load(sys.argv[2])
    only_a = sorted(k[1] for k in set(a) - set(b))
    only_b = sorted(k[1] for k in set(b) - set(a))
    diff = sorted(k[1] for k in set(a) & set(b) if a[k] != b[k])
    # A record whose only difference is a whole-section reference: it is
    # reported apart, because that section changed somewhere, not
    # necessarily here.
    def via_section(k):
        (sa, ba, ra), (sb, bb, rb) = a[k], b[k]
        if sa != sb or ba != bb or len(ra) != len(rb):
            return False
        for x, y in zip(ra, rb):
            if x == y:
                continue
            if x[:2] != y[:2] or x[2][0] != "section" or y[2][0] != "section" or x[2][:3] != y[2][:3]:
                return False
        return True
    keys = {k[1]: k for k in set(a) & set(b)}
    own = [n for n in diff if not via_section(keys[n])]
    sect = [n for n in diff if via_section(keys[n])]
    funcs = sum(1 for k in a if k[0] == STT_FUNC)
    objs = sum(1 for k in a if k[0] == STT_OBJECT)
    nbytes = sum(v[0] for v in a.values())
    nrel = sum(len(v[2]) for v in a.values())
    print(f"symbols: {funcs} functions, {objs} objects, {nbytes} bytes, {nrel} relocations")
    for name in only_a:
        print(f"only in A: {name}")
    for name in only_b:
        print(f"only in B: {name}")
    for name in own:
        print(f"differs: {name}")
    for name in sect:
        print(f"differs only through a changed section: {name}")
    if only_a or only_b or diff:
        print(
            f"RESULT: DIFFERENT ({len(only_a)} only in A, {len(only_b)} only in B, {len(own)} differ in their own"
            f" bytes or targets, {len(sect)} only through a changed section)"
        )
        sys.exit(1)
    print("RESULT: IDENTICAL")


main()

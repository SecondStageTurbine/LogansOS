#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Compare two kernel ELFs: code function by function, loaded data by content.

    scripts/compare-kernel-functions.py BASE_ELF OTHER_ELF

Two builds of the same code can differ byte for byte because the linker
placed two functions, or two constants, in another order. This says whether
that is all that differs. It is **not** a byte comparison and does not claim
byte identity: it claims the same code bodies and the same data contents.

Code (`.text`). Both are disassembled (`objdump -d -C`) and each function is
compared by its demangled name, with every address and every rip-relative
displacement replaced by the symbol it resolves to. Functions that share a
name are compared as a set. Where two bodies differ only in which place of
the constant pool an operand names, the bytes at the two places are read
from each kernel and must be equal.

Data (`.rodata`, `.data`, `.got`). The kernel is position independent: a
pointer stored in data is a zero in the file and an entry of `.rela.dyn`
(`R_X86_64_RELATIVE`, the link-time address as its addend). Each entry is
applied first, so pointers are compared as the addresses they hold; any
other kind of relocation fails. The sections must have the same size, and
every byte that differs must be explained by one of:
  - a pointer to a function that moved: the 8-byte word names the same
    function, at the same offset, in each kernel;
  - a pointer to data that moved: the word points into the same section in
    each kernel, and the 16 bytes it points at are equal;
  - constants in another order: the 16-byte blocks that differ are the same
    blocks, as a multiset, in each kernel;
  - a source position: the word is the line and column of a panic location
    (`core::panic::Location`: a pointer to a file name, its length, then
    line and column), and the file name is the same `.rs` path in each
    kernel. These are counted per file and printed: they differ whenever the
    two trees' source files have the same code at other lines or columns;
  - a type-identity constant: a 16-byte value loaded by a function named
    `<T as core::any::Any>::type_id`, which is the compiler's hash of the
    type and of the crate's identity (it changes with the crate's feature
    set). Each is printed with its type. The constant pool is ordered by
    value, so one such value changing also moves its neighbours: the blocks
    that differ must be the same multiset once these values are set aside.
Anything else is listed and fails.

The last two are real differences in content, not in placement. They are
allowed and **named in the result**, never hidden: the result line says how
many of each there are.

Exit 0: the same functions with the same bodies, and the same data contents
but for the named source positions and type-identity constants.
Exit 1: a function is only in one kernel, a body differs, a section's size
differs, or a data byte differs with none of the explanations above.

To repeat the F0b comparison: build the product image's kernel on the
baseline and on the branch with `fatal-report-via-panic`, each as
`cargo xtask image-kernel-build` builds it, and pass the two ELFs.
"""

import bisect
import collections
import re
import struct
import subprocess
import sys

FUNC = re.compile(r"^[0-9a-f]{16} <(.*)>:$")
RIP = re.compile(r"-?0x[0-9a-f]+\(%rip\)")
COMMENT_ADDR = re.compile(r"# ([0-9a-f]{16}) ")
TARGET_ADDR = re.compile(r"\b[0-9a-f]{16} <")
# An operand's resolved symbol, as objdump prints it after the address.
RESOLVED = re.compile(r"# <[^>]*>$")
DATA_SECTIONS = (".rodata", ".data", ".got")
WINDOW = 16


def run(*args):
    return subprocess.run(args, capture_output=True, text=True, check=True).stdout


class Kernel:
    def __init__(self, path):
        self.path = path
        self.bytes = bytearray(open(path, "rb").read())
        # name -> (address, file offset, size)
        self.sections = {}
        for line in run("readelf", "-SW", path).split("\n"):
            m = re.match(
                r"\s*\[\s*\d+\]\s+(\S+)\s+\S+\s+([0-9a-f]{16})\s+([0-9a-f]+)\s+([0-9a-f]+)",
                line,
            )
            if m:
                self.sections[m.group(1)] = (
                    int(m.group(2), 16),
                    int(m.group(3), 16),
                    int(m.group(4), 16),
                )
        # Apply the relative relocations: a stored pointer is its addend.
        self.relocations = 0
        self.other_relocations = []
        for line in run("readelf", "-rW", path).split("\n"):
            parts = line.split()
            if len(parts) < 4 or not re.fullmatch(r"[0-9a-f]{16}", parts[0]):
                continue
            if parts[2] != "R_X86_64_RELATIVE":
                self.other_relocations.append(line.strip())
                continue
            where, addend = int(parts[0], 16), int(parts[3], 16)
            if parts[3].startswith("-"):
                addend = -int(parts[3][1:], 16)
            name = self.section_of(where)
            if name is None:
                self.other_relocations.append(line.strip())
                continue
            start, offset, _ = self.sections[name]
            at = offset + (where - start)
            self.bytes[at : at + 8] = struct.pack("<Q", addend & 0xFFFF_FFFF_FFFF_FFFF)
            self.relocations += 1
        # Function symbols of `.text`, by address, for naming a code pointer.
        self.symbols = []
        for line in run("nm", "-C", "-n", "--defined-only", path).split("\n"):
            parts = line.split(" ", 2)
            if len(parts) == 3 and parts[1] in "tT":
                self.symbols.append((int(parts[0], 16), parts[2]))
        self.symbol_addresses = [a for a, _ in self.symbols]
        self.functions, self.pool = functions(path)

    def section_of(self, address):
        for name, (start, _, size) in self.sections.items():
            if size and start <= address < start + size:
                return name
        return None

    def read(self, address, length):
        """`length` bytes at a virtual address, cut at its section's end."""
        name = self.section_of(address)
        if name is None:
            return None
        start, offset, size = self.sections[name]
        at = offset + (address - start)
        end = min(at + length, offset + size)
        return bytes(self.bytes[at:end])

    def section_bytes(self, name):
        _, offset, size = self.sections[name]
        return bytes(self.bytes[offset : offset + size])

    def code_name(self, address):
        """(function, offset) for an address in `.text`."""
        i = bisect.bisect_right(self.symbol_addresses, address) - 1
        if i < 0:
            return None
        start, name = self.symbols[i]
        return (name, address - start)


def functions(elf):
    """name -> list of bodies (one per function of that name), and for each
    body line that resolves an operand, the address it resolves to."""
    out = run("objdump", "-d", "-C", "--no-show-raw-insn", "-j", ".text", elf)
    found = collections.OrderedDict()
    body = None
    for line in out.split("\n"):
        m = FUNC.match(line)
        if m:
            body = []
            found.setdefault(m.group(1), []).append(body)
            continue
        if body is None or "\t" not in line:
            continue
        text = line.split("\t", 1)[1]
        resolved = COMMENT_ADDR.search(text)
        address = int(resolved.group(1), 16) if resolved else None
        text = RIP.sub("D(%rip)", text)
        text = COMMENT_ADDR.sub("# ", text)
        text = TARGET_ADDR.sub("<", text)
        body.append((text.rstrip(), address))
    return found, None


def compare_code(base, other, type_ids):
    failed = False
    moved = 0
    print(f"functions: {sum(map(len, base.functions.values()))} and {sum(map(len, other.functions.values()))}")
    for label, a, b in (("the first", base, other), ("the second", other, base)):
        only = [n for n in a.functions if n not in b.functions]
        if only:
            failed = True
            print(f"only in {label}: {len(only)}")
            for n in only[:20]:
                print(f"  {n}")
    for name, mine in base.functions.items():
        theirs = other.functions.get(name)
        if theirs is None:
            continue
        if len(mine) != len(theirs):
            failed = True
            print(f"DIFFERS (count {len(mine)} and {len(theirs)}): {name}")
            continue
        # Functions that share a name: as a set, by text.
        key = lambda body: [text for text, _ in body]
        mine = sorted(mine, key=lambda body: [RESOLVED.sub("", t) for t, _ in body])
        theirs = sorted(theirs, key=lambda body: [RESOLVED.sub("", t) for t, _ in body])
        for x, y in zip(mine, theirs):
            if key(x) == key(y):
                continue
            if len(x) != len(y):
                failed = True
                print(f"DIFFERS (length {len(x)} and {len(y)}): {name}")
                continue
            for (tx, ax), (ty, ay) in zip(x, y):
                if tx == ty:
                    continue
                if RESOLVED.sub("", tx) != RESOLVED.sub("", ty) or ax is None or ay is None:
                    failed = True
                    print(f"DIFFERS: {name}\n  {tx}\n  {ty}")
                    continue
                # The same instruction naming another place: by value.
                vx, vy = base.read(ax, WINDOW), other.read(ay, WINDOW)
                if (
                    name.endswith(" as core::any::Any>::type_id")
                    and vx is not None
                    and vy is not None
                    and vx != vy
                    and base.section_of(ax) == other.section_of(ay)
                ):
                    type_ids.append((name, vx, vy))
                    print(f"type-identity constant: {name}: {vx.hex()} and {vy.hex()}")
                elif vx is None or vy is None or vx != vy or base.section_of(ax) != other.section_of(ay):
                    failed = True
                    print(f"DIFFERS (the operand's data): {name}\n  {tx}\n  {ty}")
                else:
                    moved += 1
    order_a = [n for n in base.functions if n in other.functions]
    order_b = [n for n in other.functions if n in base.functions]
    exchanged = [(p, q) for p, q in zip(order_a, order_b) if p != q]
    print(f"positions where the order of functions differs: {len(exchanged)}")
    for p, q in exchanged[:20]:
        print(f"  {p[:100]}  |  {q[:100]}")
    print(f"operands that name another place, with equal bytes there: {moved}")
    return failed


def location_file(kernel, section, at):
    """The file name of the panic location whose line-and-column word is at
    `at` in `section`, or None."""
    if at < 16:
        return None
    pointer, length = struct.unpack_from("<QQ", section, at - 16)
    if not 4 <= length <= 512:
        return None
    name = kernel.read(pointer, length)
    if name is None or len(name) != length or not name.endswith(b".rs"):
        return None
    return name


def compare_data(base, other, type_ids):
    failed = False
    lines = collections.Counter()
    print(f"relative relocations applied: {base.relocations} and {other.relocations}")
    for kernel in (base, other):
        if kernel.other_relocations:
            failed = True
            print(f"{kernel.path}: relocations this check does not model:")
            for line in kernel.other_relocations[:8]:
                print(f"  {line}")
    for name in DATA_SECTIONS:
        if (name in base.sections) != (name in other.sections):
            print(f"{name}: in only one kernel")
            failed = True
            continue
        if name not in base.sections:
            continue
        a, b = base.section_bytes(name), other.section_bytes(name)
        if len(a) != len(b):
            print(f"{name}: sizes differ ({len(a)} and {len(b)} bytes)")
            failed = True
            continue
        differing = [i for i in range(len(a)) if a[i] != b[i]]
        explained = set()
        code_pointers = data_pointers = 0
        # Pointers: aligned 8-byte words.
        for word in sorted({i // 8 for i in differing}):
            at = word * 8
            if at + 8 > len(a):
                continue
            va, vb = struct.unpack_from("<Q", a, at)[0], struct.unpack_from("<Q", b, at)[0]
            sa, sb = base.section_of(va), other.section_of(vb)
            if sa is None and sb is None:
                # Line (low half) and column (high half) of a panic location.
                fa, fb = location_file(base, a, at), location_file(other, b, at)
                if fa is not None and fa == fb:
                    lines[fa.decode("utf-8", "replace")] += 1
                    explained.update(range(at, at + 8))
                continue
            if sa is None or sa != sb:
                continue
            if sa == ".text":
                if base.code_name(va) == other.code_name(vb) and base.code_name(va) is not None:
                    code_pointers += 1
                    explained.update(range(at, at + 8))
            elif base.read(va, WINDOW) == other.read(vb, WINDOW):
                data_pointers += 1
                explained.update(range(at, at + 8))
        # Constants in another order: aligned 16-byte blocks, as a multiset.
        rest = [i for i in differing if i not in explained]
        blocks = sorted({i // WINDOW for i in rest})
        mine = collections.Counter(a[k * WINDOW : (k + 1) * WINDOW] for k in blocks)
        theirs = collections.Counter(b[k * WINDOW : (k + 1) * WINDOW] for k in blocks)
        # A type-identity constant has another value in each kernel: set
        # the two values aside, once each, where the blocks hold them.
        for _, old, new in type_ids:
            if mine[old] > 0 and theirs[new] > 0:
                mine[old] -= 1
                theirs[new] -= 1
        mine, theirs = +mine, +theirs
        reordered = 0
        if blocks and mine == theirs:
            reordered = len(blocks)
            rest = []
        print(
            f"{name}: {len(a)} bytes, {len(differing)} differ: "
            f"{code_pointers} pointer(s) to a moved function, {data_pointers} to moved data, "
            f"{reordered} constant block(s) in another order (type-identity constants set aside), "
            f"{len(rest)} byte(s) unexplained"
        )
        if rest:
            failed = True
            start, _, _ = base.sections[name]
            for i in rest[:16]:
                print(f"  unexplained at {name}+{i:#x} ({start + i:#x}): {a[i]:02x} and {b[i]:02x}")
    for file, count in sorted(lines.items()):
        print(f"source positions that differ: {count} in {file}")
    return failed, sum(lines.values())


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    base, other = Kernel(sys.argv[1]), Kernel(sys.argv[2])
    type_ids = []
    code = compare_code(base, other, type_ids)
    data, line_numbers = compare_data(base, other, type_ids)
    named = f", but for {line_numbers} source position(s) of panic locations and {len(type_ids)} type-identity constant(s)"
    print(
        "RESULT: "
        + ("the kernels differ in code" if code else "the same functions, bodies identical")
        + "; "
        + (
            "the data sections differ in content"
            if data
            else "the same data contents" + (named if line_numbers or type_ids else "")
        )
    )
    sys.exit(1 if code or data else 0)


if __name__ == "__main__":
    main()

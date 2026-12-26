#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Compare two kernel ELFs function by function (OT-134 F0b's kill switch).

    scripts/compare-kernel-functions.py BASE_ELF OTHER_ELF

Two builds of the same code can differ byte for byte because the linker
placed two functions, or two constants, in another order. This says whether
that is all that differs. It disassembles `.text` of both (`objdump -d -C`)
and compares each function by its demangled name, with every address and
every rip-relative displacement replaced by the symbol it resolves to.

Exit 0: the same functions, and every body identical except for operands
that name a place in the constant pool (those are listed, and counted).
Exit 1: a function is only in one kernel, or a body differs in anything
else. Functions placed in another order are listed either way.

To repeat the F0b comparison: build the product image's kernel on the
baseline and on the branch with `fatal-report-via-panic`, each as
`cargo xtask image-kernel-build` builds it, and pass the two ELFs.
"""

import collections
import re
import subprocess
import sys

FUNC = re.compile(r"^[0-9a-f]{16} <(.*)>:$")
RIP = re.compile(r"-?0x[0-9a-f]+\(%rip\)")
COMMENT_ADDR = re.compile(r"# [0-9a-f]{16} ")
TARGET_ADDR = re.compile(r"\b[0-9a-f]{16} <")
# An operand's resolved symbol, as objdump prints it after the address.
RESOLVED = re.compile(r"# <[^>]*>$")


def functions(elf):
    out = subprocess.run(
        ["objdump", "-d", "-C", "--no-show-raw-insn", "-j", ".text", elf],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    found = collections.OrderedDict()
    name = None
    for line in out.split("\n"):
        m = FUNC.match(line)
        if m:
            name = m.group(1)
            n = 0
            while name in found:
                n += 1
                name = f"{m.group(1)}#{n}"
            found[name] = []
            continue
        if name is None or "\t" not in line:
            continue
        body = line.split("\t", 1)[1]
        body = RIP.sub("D(%rip)", body)
        body = COMMENT_ADDR.sub("# ", body)
        body = TARGET_ADDR.sub("<", body)
        found[name].append(body.rstrip())
    return found


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    base, other = functions(sys.argv[1]), functions(sys.argv[2])
    print(f"functions: {len(base)} and {len(other)}")
    failed = False
    for label, a, b in (("the first", base, other), ("the second", other, base)):
        only = [n for n in a if n not in b]
        if only:
            failed = True
            print(f"only in {label}: {len(only)}")
            for n in only[:20]:
                print(f"  {n}")
    pool = 0
    for name, body in base.items():
        if name not in other or body == other[name]:
            continue
        theirs = other[name]
        if len(body) != len(theirs):
            failed = True
            print(f"DIFFERS (length {len(body)} and {len(theirs)}): {name}")
            continue
        for mine, yours in zip(body, theirs):
            if mine == yours:
                continue
            if RESOLVED.sub("", mine) == RESOLVED.sub("", yours):
                pool += 1
                print(f"constant moved: {name}: {mine.split('#')[-1].strip()} -> {yours.split('#')[-1].strip()}")
            else:
                failed = True
                print(f"DIFFERS: {name}\n  {mine}\n  {yours}")
    order_a = [n for n in base if n in other]
    order_b = [n for n in other if n in base]
    moved = [(p, q) for p, q in zip(order_a, order_b) if p != q]
    print(f"positions where the order differs: {len(moved)}")
    for p, q in moved[:20]:
        print(f"  {p}  |  {q}")
    print(f"operands that name another place in the constant pool: {pool}")
    print("RESULT: " + ("the kernels differ in code" if failed else "the same functions, bodies identical"))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()

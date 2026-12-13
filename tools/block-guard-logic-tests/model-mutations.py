#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Mutation controls for the write-guard model (guard_model.rs).

Each entry removes or weakens one rule of the model or of its walk by an
exact text replacement, runs the model's tests, and restores the file. A
control is CAUGHT when at least one test fails. Run from the repo root:

    python3 tools/block-guard-logic-tests/model-mutations.py

Exit status 0 when every control is caught. The file is restored after
every control, including on interrupt.
"""
import subprocess
import sys

FILE = "tools/block-guard-logic-tests/src/guard_model.rs"
TEST = ["cargo", "test", "-p", "block-guard-logic-tests", "model_"]

# (name, exact text, replacement). Each text must occur exactly once.
MUTATIONS = [
    # ---- the model's rules -------------------------------------------
    ("V: witness not required",
     "    let witness = witness?;\n    if !copies.contains(&witness.superblock) || witness.blocks.iter().any(|b| b * BLOCK >= bytes) {\n        return None;\n    }\n",
     "    let empty = Witness { superblock: primary, blocks: BTreeSet::new() };\n    let witness = witness.unwrap_or(&empty);\n"),
    ("V: witness need not be a counted copy",
     "!copies.contains(&witness.superblock) || ", ""),
    ("V: witness blocks may lie outside the volume",
     " || witness.blocks.iter().any(|b| b * BLOCK >= bytes)", ""),
    ("V: copy count not required",
     "    if copies.len() < present.min(2) {\n        return None;\n    }\n", ""),
    ("V: disagreeing copy skipped",
     "            if neofs_volume_bytes(&sb) != Some(bytes) {\n                return None;\n            }\n            copies.push(sb);",
     "            if neofs_volume_bytes(&sb) == Some(bytes) {\n                copies.push(sb);\n            }"),
    ("V: block 0 remainder not checked",
     "if !disk.read(base + 512, &mut rest) || rest.iter().any(|&b| b != 0) {",
     "if !disk.read(base + 512, &mut rest) {"),
    ("X: what is left not examined",
     "    (read_table(&left) == Table::None && !md_at_end(&left)).then_some(bytes)",
     "    let _ = left;\n    Some(bytes)"),
    ("X: md not looked for in what is left",
     "(read_table(&left) == Table::None && !md_at_end(&left))",
     "(read_table(&left) == Table::None)"),
    ("X: witnessed blocks not blanked",
     "            if at < 512 || self.blocks.contains(&(at / BLOCK)) {",
     "            if at < 512 {"),
    ("P: hybrid MBR not checked",
     "!hybrid.iter().any(|m| m.overlaps(&e))", "true"),
    ("S: sink beside a primary",
     "WriteMarker::LogSink => !primary_sealed && !md,",
     "WriteMarker::LogSink => !md,"),
    ("S: scratch beside our magic",
     "WriteMarker::Scratch => !our_magic_anywhere && !md,",
     "WriteMarker::Scratch => !md,"),
    ("M: md at the end ignored for sink and scratch",
     "    let md = tableless && md_at_end(disk);", "    let md = false;"),
    # ---- the walk: hashes ---------------------------------------------
    ("walk: content hash not checked",
     "if seal(hashed) != inode[104..136] || !all_zero(slack) {",
     "if !all_zero(slack) {"),
    ("walk: inode checksum not checked",
     "if &inode[..8] != b\"NEOFSINO\" || seal(&inode[..224]) != inode[224..] || !all_zero(padding) {",
     "if &inode[..8] != b\"NEOFSINO\" || !all_zero(padding) {"),
    ("walk: free map hash not checked",
     "        if seal(&map) != sb[104..136] {\n            return None;\n        }\n", ""),
    ("walk: root hash not checked",
     "    if seal(&walk.block(root)?[..256]) != sb[48..80] {\n        return None;\n    }\n", ""),
    # ---- the walk: the zero rule --------------------------------------
    ("walk: file slack not required zero",
     "if seal(hashed) != inode[104..136] || !all_zero(slack) {",
     "if seal(hashed) != inode[104..136] {"),
    ("walk: inode padding not required zero",
     "if &inode[..8] != b\"NEOFSINO\" || seal(&inode[..224]) != inode[224..] || !all_zero(padding) {",
     "if &inode[..8] != b\"NEOFSINO\" || seal(&inode[..224]) != inode[224..] {"),
    ("walk: a copy slot witnessed whatever it holds",
     "            if all_zero(&bytes[512..]) && (sealed(copy) || all_zero(copy)) {",
     "            if true {"),
    ("walk: a copy slot witnessed with bytes after the copy",
     "            if all_zero(&bytes[512..]) && (sealed(copy) || all_zero(copy)) {",
     "            if sealed(copy) || all_zero(copy) {"),
    ("walk: an unsealed copy sector witnessed",
     "            if all_zero(&bytes[512..]) && (sealed(copy) || all_zero(copy)) {",
     "            if all_zero(&bytes[512..]) {"),
    # ---- the walk: structure ------------------------------------------
    ("walk: a copy slot may be a tree block",
     "(index < self.total && !self.slots.contains(&index) && self.blocks.insert(index))",
     "(index < self.total && self.blocks.insert(index))"),
    ("walk: reachable block may be free",
     "            if free && (ours || index >= next_free) {",
     "            if free && index >= next_free {"),
    ("walk: free bit past the high-water mark",
     "            if free && (ours || index >= next_free) {",
     "            if free && ours {"),
    ("walk: newest copy only",
     "    copies.into_iter().find_map(|superblock| {",
     "    copies.into_iter().take(1).find_map(|superblock| {"),
    # ---- the walk: the kernel parser's field rules --------------------
    ("fields: superblock generation zero", "        && generation != 0\n", ""),
    ("fields: superblock reserved flags", "    all_zero(&sb[13..16])\n        && ", "    "),
    ("fields: inode size", "        && u32::from_le_bytes(sb[80..84].try_into().unwrap()) == 256\n", ""),
    ("fields: high-water mark in range", "        && next_free <= total\n", "        && true\n"),
    ("fields: inode type version", "        if inode[9] != 1\n            || inode[10..12]", "        if inode[10..12]"),
    ("fields: inode flags", "            || inode[10..12] != [0, 0]\n", ""),
    ("fields: inode reserved", "            || !all_zero(&inode[160..224])\n", ""),
    ("fields: inode generation zero", "            || inode[12..16] == [0; 4]\n", ""),
    ("fields: entry reserved bytes", "                    || !all_zero(&entry[57..64])\n", ""),
    ("fields: bytes after a name", "                if !all_zero(&entry[end + 1..48])\n                    || ", "                if "),
    # ---- the pointer exception's structural rules ----------------------
    ("pointer: an unused slot may hold bytes",
     "                } else if pointer != 0 {\n                    return None;\n                }\n",
     "                }\n"),
    ("pointer: a block may have two owners",
     "&& self.blocks.insert(index))",
     "&& (self.blocks.insert(index) || true))"),
    ("fields: legacy volume without a map refused",
     "    let map = if all_zero(&sb[88..480]) {\n        None\n    } else {",
     "    let map = if false {\n        None\n    } else {"),
]


# Two of the kernel parser's rules are kept in the walk and have no control
# here, because removing either changes no verdict: a root block of zero is
# then refused as a block already accounted for (block 0 is the primary's),
# and a root block past the end is refused when it is read.
# A third: dropping the range check where a block is accounted for changes
# nothing either, because a block past the end is refused when it is read.
EQUIVALENT = ["fields: root block zero", "fields: root block in range",
              "pointer: a target outside the volume"]


def main() -> int:
    original = open(FILE).read()
    survived = []
    try:
        for name, text, replacement in MUTATIONS:
            if original.count(text) != 1:
                print(f"ANCHOR  {name}: found {original.count(text)} times")
                survived.append(name)
                continue
            open(FILE, "w").write(original.replace(text, replacement))
            run = subprocess.run(TEST, capture_output=True, text=True)
            out = run.stdout + run.stderr
            failed = [line.split()[1].replace("guard_model::model_", "")
                      for line in out.splitlines()
                      if line.startswith("test ") and line.endswith("FAILED")]
            if failed:
                print(f"CAUGHT   {name}: {', '.join(failed[:3])}")
            elif "error" in out and "test result" not in out:
                print(f"BUILD    {name}: did not compile")
                survived.append(name)
            else:
                print(f"SURVIVED {name}")
                survived.append(name)
            sys.stdout.flush()
    finally:
        open(FILE, "w").write(original)
    print(f"{len(MUTATIONS) - len(survived)} of {len(MUTATIONS)} caught")
    return 1 if survived else 0


if __name__ == "__main__":
    sys.exit(main())

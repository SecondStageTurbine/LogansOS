#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Relay 999/1021/1033: known-answer fixtures for image-compare.py (the
# off-mode evidence) and reloc-compare.py (the per-symbol diagnostic). Each pair is two
# tiny ELFs linked with --emit-relocs; the expected exit status is 0 (equal),
# 1 (different) or 2 (error). Needs GNU as and ld.
set -u
here=$(cd "$(dirname "$0")" && pwd)
cmp="$here/reloc-compare.py"
img="$here/image-compare.py"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fails=0

# build NAME 'assembly' [extra ld args...]
build() {
  local name=$1 src=$2
  shift 2
  # Every fixture carries one relocation (g calls f), as a kernel always does.
  printf '%s\n' "$src" '.text' '.globl g' '.type g,@function' 'g: call f' '   ret' '.size g, .-g' > "$work/$name.s"
  as --64 -o "$work/$name.o" "$work/$name.s" || exit 2
  ld -m elf_x86_64 --emit-relocs -e f -o "$work/$name.elf" "$work/$name.o" "$@" || exit 2
}

# expect STATUS LABEL A B [tool]
expect() {
  local want=$1 label=$2 out got tool=${5:-$cmp}
  out=$(python3 -I "$tool" "$work/$3.elf" "$work/$4.elf" 2>&1)
  got=$?
  if [ "$got" = "$want" ]; then
    echo "ok   $label (exit $got)"
  else
    echo "FAIL $label: want exit $want, got $got"
    echo "$out" | sed 's/^/     /'
    fails=$((fails + 1))
  fi
}

fn='.text
.globl f
.type f,@function'

build base "$fn
f: mov \$1, %eax
   ret
.size f, .-f"
expect 0 "same ELF against itself" base base

build imm "$fn
f: mov \$2, %eax
   ret
.size f, .-f"
expect 1 "immediate 1 -> 2" base imm

build ld8 "$fn
f: mov 8(%rdi), %eax
   ret
.size f, .-f"
build ld16 "$fn
f: mov 16(%rdi), %eax
   ret
.size f, .-f"
expect 1 "displacement 8 -> 16" ld8 ld16

calls='.globl a
.type a,@function
a: ret
.size a, .-a
.globl b
.type b,@function
b: ret
.size b, .-b'
build calla "$fn
f: call a
   ret
.size f, .-f
$calls"
build callb "$fn
f: call b
   ret
.size f, .-f
$calls"
expect 1 "call a -> call b" calla callb

absf="$fn
f: movabs \$target, %rax
   ret
.size f, .-f"
build abs1 "$absf" --defsym=target=1
build abs2 "$absf" --defsym=target=2
expect 1 "relay 1021: absolute symbol value 1 -> 2" abs1 abs2
expect 0 "absolute symbol, same value" abs1 abs1

anon() {
  printf '%s\n' "$fn" \
    'f: lea .Lblob(%rip), %rax' \
    '   movzbl 40(%rax), %eax' \
    '   ret' \
    '.size f, .-f' \
    '.section .rodata' \
    '.Lblob: .fill 40, 1, 7' \
    "   .byte $1" \
    '   .fill 23, 1, 7'
}
build anon1 "$(anon 1)"
build anon2 "$(anon 2)"
expect 1 "relay 1021: anonymous data, byte 40 1 -> 2" anon1 anon2
expect 0 "anonymous data, same bytes" anon1 anon1

head -c 100 "$work/base.elf" > "$work/trunc.elf"
expect 2 "truncated ELF" base trunc
printf 'not an elf' > "$work/junk.elf"
expect 2 "not an ELF" junk base

# Relay 1033 R4.1: a PC-relative field followed by an immediate. The load
# reaches .Lblob (S + A + 5), past the sized `prefix` at S + A.
cmpimm() {
  printf '%s\n' "$fn" \
    'f: cmpb $7, .Lblob(%rip)' \
    '   sete %al' \
    '   movzbl %al, %eax' \
    '   ret' \
    '.size f, .-f' \
    '.section .rodata' \
    '.globl prefix' \
    '.type prefix,@object' \
    'prefix: .byte 42' \
    '.size prefix, .-prefix' \
    ".Lblob: .byte $1"
}
build cmpimm7 "$(cmpimm 7)"
build cmpimm8 "$(cmpimm 8)"
expect 1 "relay 1033 R4.1: trailing immediate, referenced byte 7 -> 8" cmpimm7 cmpimm8
expect 0 "trailing immediate, same byte" cmpimm7 cmpimm7

# Relay 1033 R4.2: e_shoff = 0xffffffffffffffff.
cp "$work/base.elf" "$work/bigshoff.elf"
printf '\xff\xff\xff\xff\xff\xff\xff\xff' | dd of="$work/bigshoff.elf" bs=1 seek=40 conv=notrunc status=none
expect 2 "relay 1033 R4.2: e_shoff out of range" base bigshoff

# image-compare.py: the loaded image, byte for byte.
expect 0 "image: same ELF" base base "$img"
expect 0 "image: same trailing-immediate image" cmpimm7 cmpimm7 "$img"
expect 1 "image: immediate 1 -> 2" base imm "$img"
expect 1 "image: absolute value 1 -> 2" abs1 abs2 "$img"
expect 1 "image: anonymous byte 40" anon1 anon2 "$img"
expect 1 "image: trailing-immediate referenced byte" cmpimm7 cmpimm8 "$img"
expect 2 "image: truncated ELF" base trunc "$img"
expect 2 "image: not an ELF" junk base "$img"
expect 2 "image: e_shoff out of range" base bigshoff "$img"
cp "$work/base.elf" "$work/bigphoff.elf"
printf '\xff\xff\xff\xff\xff\xff\xff\x7f' | dd of="$work/bigphoff.elf" bs=1 seek=32 conv=notrunc status=none
expect 2 "image: e_phoff out of range" base bigphoff "$img"

if [ "$fails" -ne 0 ]; then
  echo "$fails fixture(s) failed"
  exit 1
fi
echo "all fixtures pass"

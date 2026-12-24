#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Relay 999/1021: known-answer fixtures for reloc-compare.py. Each pair is two
# tiny ELFs linked with --emit-relocs; the expected exit status is 0 (equal),
# 1 (different) or 2 (error). Needs GNU as and ld.
set -u
here=$(cd "$(dirname "$0")" && pwd)
cmp="$here/reloc-compare.py"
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

# expect STATUS LABEL A B
expect() {
  local want=$1 label=$2 out got
  out=$(python3 -I "$cmp" "$work/$3.elf" "$work/$4.elf" 2>&1)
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

if [ "$fails" -ne 0 ]; then
  echo "$fails fixture(s) failed"
  exit 1
fi
echo "all fixtures pass"

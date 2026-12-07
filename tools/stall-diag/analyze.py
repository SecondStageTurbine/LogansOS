#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Per ack gap over 1 s: raises, and the vCPU thread's utime/stime and the
host's compact_stall over the gap (sample_vcpu.sh's log)."""
import re, sys
GAP_S = 1.0
def load_trace(path):
    raises, acks = [], []
    pat = re.compile(r"^\d+@(\d+)\.(\d+):(\S+) (.*)$")
    for line in open(path, errors="replace"):
        m = pat.match(line)
        if not m: continue
        t = int(m.group(1)) + int(m.group(2)) / 1e6
        if m.group(3) == "pic_set_irq" and " irq 0 level 1" in m.group(4): raises.append(t)
        elif m.group(3) == "pic_interrupt" and m.group(4).startswith("irq 0 "): acks.append(t)
    return raises, acks
def load_samples(path):
    vcpu, vm = [], []
    for line in open(path):
        p = line.split()
        if p[0] == "T" and p[3] == "CPU_0/TCG" and len(p) == 8:
            vcpu.append((int(p[1]) / 1e9, int(p[6]), int(p[7])))
        elif p[0] == "V" and len(p) >= 5:
            vm.append((int(p[1]) / 1e9, int(p[3]), int(p[4]), int(p[2])))  # (t, compact_stall, thp_fault_alloc, pgmajfault)
    return vcpu, vm
def around(series, a, b):
    before = [s for s in series if s[0] <= a]; after = [s for s in series if s[0] >= b]
    return (before[-1], after[0]) if before and after else None
raises, acks = load_trace(sys.argv[1]); vcpu, vm = load_samples(sys.argv[2])
gaps = [(a, b) for a, b in zip(acks, acks[1:]) if b - a > GAP_S]
print(f"acks={len(acks)} gaps over {GAP_S}s: {len(gaps)}")
for a, b in gaps:
    nr = sum(1 for t in raises if a < t < b)
    v = around(vcpu, a, b); w = around(vm, a, b)
    ut = st = cs = None
    if v: ut, st = (v[1][1] - v[0][1]) / 100, (v[1][2] - v[0][2]) / 100
    if w: cs = w[1][1] - w[0][1]
    print(f"gap {b-a:6.2f}s raises {nr:4d} vCPU utime {ut}s stime {st}s compact_stall +{cs}")

#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# 10 Hz, while a QEMU whose command line contains $1 runs. Per thread:
#   T host_ns tid comm run_ns wait_ns utime_ticks stime_ticks
# and per sample: V host_ns compact_stall thp_fault_alloc pgmajfault
match="$1"; out="$2"; : > "$out"; pid=""
until [ -n "$pid" ]; do pid=$(pgrep -f "qemu-system-x86_64.*$match" | head -1); sleep 0.2; done
echo "# pid $pid" >> "$out"
while kill -0 "$pid" 2>/dev/null; do
  now=$(date +%s%N)
  for t in /proc/"$pid"/task/*; do
    tid=${t##*/}
    comm=$(tr ' ' '_' < "$t/comm" 2>/dev/null) || continue
    read -r run wait _ < "$t/schedstat" 2>/dev/null || continue
    # utime and stime are fields 14 and 15. comm (field 2, in parentheses)
    # can hold spaces ("CPU 0/TCG"), so split only what follows its ')':
    # field 3 is then index 0, so utime is index 11 and stime index 12.
    st=$(cat "$t/stat" 2>/dev/null) || continue
    read -r -a f <<< "${st##*) }"
    echo "T $now $tid $comm $run $wait ${f[11]} ${f[12]}"
  done
  echo "V $now $(awk '/^compact_stall |^thp_fault_alloc |^pgmajfault /{printf "%s ", $2}' /proc/vmstat)"
  sleep 0.1
done >> "$out"
echo "# exited" >> "$out"

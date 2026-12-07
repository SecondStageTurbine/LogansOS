#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# 10 Hz: host_ns steal_ticks loadavg1. A gap in host_ns over 0.5 s means
# this whole VM (or the watcher) did not run; steal jumps mean the hypervisor
# ran something else.
out="$1"
while :; do
  read -r _ u n s i w q sq st _ < /proc/stat
  read -r l1 _ < /proc/loadavg
  echo "$(date +%s%N) $st $l1"
  sleep 0.1
done >> "$out"

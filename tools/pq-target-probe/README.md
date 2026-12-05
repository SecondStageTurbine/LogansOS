<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# pq-target-probe

Links every `pq-core` operation into a freestanding executable for the two userland targets, so the target
build is a real link and the code size can be read. It is never run and no image carries it.

```sh
cd tools/pq-target-probe
for t in x86_64-neoplutarch-user x86_64-unknown-neoplutarch; do
  for f in "" "--no-default-features" "--no-default-features --features kem" "--no-default-features --features dsa"; do
    cargo build --release -Zjson-target-spec -Zbuild-std=core,alloc \
      -Zbuild-std-features=compiler-builtins-mem --target ../../userland/$t.json $f
    llvm-size target/$t/release/pq-target-probe
  done
done
```

Sizes on `nightly-2026-04-16`, release, LTO (text and read-only data; the 1 MiB of `bss` is the probe's own
arena). They are the same on both targets.

| Linked | Bytes |
|---|---:|
| Nothing (the scaffolding) | 150 |
| ML-KEM-768 only | 35,725 |
| ML-DSA-87 only | 72,511 |
| Both | 104,861 |

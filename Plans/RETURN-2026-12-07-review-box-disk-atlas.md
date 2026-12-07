# Relay 798 — review-box disk housekeeping

Inventory paths below are relative to `workers/`, `tmp/`, or the redacted `home-cache/` root. No source code was reviewed.

## Part A — before reclaim

### Writable mounted filesystems (`df -h`)

| mount | size | used | avail | use |
|---|---:|---:|---:|---:|
| `/run` | 1.6G | 1.4M | 1.6G | 1% |
| `/sys/firmware/efi/efivars` | 256K | 57K | 195K | 23% |
| `/` | 227G | 216G | 854M | 100% |
| `/dev/shm` | 7.8G | 0 | 7.8G | 0% |
| `/run/lock` | 5.0M | 0 | 5.0M | 0% |
| `/boot` | 2.0G | 202M | 1.6G | 12% |
| `/boot/efi` | 256M | 6.2M | 250M | 3% |

### Largest directories (`du`, depth 3)

Workers: `workers/` 33G; `workers/dexter` 13G; `workers/dexter/target` 11G; `workers/dexter/target/debug` 9.2G; `workers/chad` 6.2G; `workers/chad/target` 4.2G; `workers/jarvis` 4.1G; `workers/janus` 3.0G; `workers/atlas` 2.5G; `workers/jarvis/target` 2.3G; `workers/depak` 1.7G; `workers/chad/target/debug` 1.7G; `workers/jarvis/target/debug` 1.6G; `workers/relay-runner-repo` 1.4G; `workers/chad/target/x86_64-neoplutarch` 1.3G; `workers/dexter-ccp-code` 1.2G; `workers/janus/target` 1.1G; `workers/chad/target/x86_64-neoplutarch-user` 984M; `workers/dexter/target/x86_64-neoplutarch-user` 913M; `workers/janus/target/debug` 881M; `workers/jarvis/third_party` 871M; `workers/janus/third_party` 871M; `workers/dexter/third_party` 871M; `workers/dexter-ccp-code/third_party` 871M; `workers/depak/third_party` 871M.

Temp: `tmp/janus-a1b-wiring-step1` 4.5G; its `target` 3.4G; `tmp/janus-arthur-570` 3.7G; `tmp/janus-relay664` 3.3G; `tmp/atlas-fxsave-recheck-700` 3.3G; `tmp/atlas-fxsave-review` 3.2G; `tmp/janus-park-latch-base` 2.6G; `tmp/chad-editor-catalog-review` 2.6G; `tmp/janus-files-core-review` 2.5G; `tmp/ehci-timeout-halt-review` 2.2G; `tmp/janus-ot132-7495b9063` 2.1G; `tmp/ot132-review-janus` 1.9G; `tmp/janus-c0-r749` 1.9G; `tmp/janus-c0-d6e5c3d2c` 1.9G; `tmp/chad-relay641` 1.9G; `tmp/chad-gdn-review` 1.8G; `tmp/ot132-relay788` 1.8G; `tmp/jarvis-pq2a-review-c6fc6c0a2` 1.7G; `tmp/janus-c0-r769` 1.7G; `tmp/janus-park-latch-base/target` 1.6G; `tmp/janus-audio-r3-review` 1.5G; `tmp/janus-ot132-760` 1.5G; `tmp/janus-pr191-ee4d2fe8c` 1.2G; `tmp/janus-pr191-review-375e36b93` 1.2G; `tmp/janus-relay607` 1.2G.

Home caches (not touched): `home-cache/.cache/huggingface/hub/blobs` 2.8G; `home-cache/.cache/huggingface/hub` 2.8G; `home-cache/.cache/huggingface` 2.8G; `home-cache/.rustup/toolchains` 2.3G; `home-cache/.rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu` 1.3G; `home-cache/.cache/huggingface/hub/blobs/35` 1.2G; `home-cache/.rustup/toolchains/nightly-2026-04-16-x86_64-unknown-linux-gnu` 1014M; `home-cache/.cache/huggingface/hub/blobs/ae` 943M; `home-cache/.rustup/toolchains/nightly-2026-04-16-x86_64-unknown-linux-gnu/lib` 913M; `home-cache/.cargo/registry` 722M; `home-cache/.rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu/share` 716M; `home-cache/.rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu/share/doc` 715M; `home-cache/.cache/pip/http-v2` 654M; `home-cache/.cache/pip` 654M; `home-cache/.cache/huggingface/hub/blobs/4a` 645M; `home-cache/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f` 606M; `home-cache/.cargo/registry/src` 606M; `home-cache/.rustup/toolchains/nightly-2026-04-16-x86_64-unknown-linux-gnu/lib/rustlib` 578M; `home-cache/.rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu/lib` 487M; `home-cache/.cache/pip/http-v2/6` 221M; `home-cache/.cache/pip/http-v2/9` 205M; `home-cache/.cache/pip/http-v2/6/7` 200M; `home-cache/.cache/pip/http-v2/9/7` 176M; `home-cache/.rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu/lib/rustlib` 172M; `home-cache/.rustup/toolchains/nightly-2026-04-16-x86_64-unknown-linux-gnu/bin` 85M.

### Checkout/worktree inventory

Fields are `path | branch | checkout size | target size | uncommitted files | commits not on remotes`.

```text
workers/atlas | codex/netdial-holder-rule-think-atlas | 2.5G | 826M | 1 | 0
tmp/atlas-app-hues-recheck.VNoIcG | detached | 946M | 0 | 0 | 0
tmp/atlas-app-hues-recheck.o3Fhtn | detached | 1.1G | 110M | 1 | 0
tmp/atlas-c2-recheck-598 | detached | 1.4G | 395M | 0 | 0
tmp/atlas-fxsave-recheck-700 | detached | 3.3G | 2.2G | 0 | 0
tmp/atlas-fxsave-review | detached | 3.2G | 2.1G | 0 | 0
tmp/atlas-g1-r2-review | detached | 969M | 12M | 0 | 0
tmp/atlas-g1-r3 | detached | 969M | 12M | 0 | 0
tmp/atlas-irq-r2-review | detached | 957M | 0 | 0 | 0
tmp/atlas-irq-review | detached | 957M | 0 | 0 | 0
tmp/atlas-r4a-review | detached | 977M | 20M | 0 | 0
tmp/atlas-relay672-review | detached | 1.2G | 281M | 0 | 0
tmp/atlas-relay673-review | detached | 1.2G | 197M | 0 | 0
tmp/atlas-relay771 | detached | 975M | 18M | 0 | 0
tmp/atlas-workfield-review.JCfuxQ | detached | 1.1G | 132M | 1 | 0
tmp/ehci-timeout-halt-review | detached | 2.2G | 1.3G | 0 | 0
workers/chad | codex/relay-queue-lint-recheck-chad | 6.2G | 4.2G | 2 | 0
tmp/chad-627-review | detached | 1.4G | 404M | 0 | 0
tmp/chad-editor-catalog-review | detached | 2.6G | 1.6G | 0 | 0
tmp/chad-gdn-671 | detached | 980M | 33M | 0 | 0
tmp/chad-gdn-review | detached | 1.8G | 879M | 0 | 0
tmp/chad-relay613-review | detached | 1.2G | 191M | 0 | 0
tmp/chad-relay639-tree | detached | 946M | 0 | 0 | 0
tmp/chad-relay641 | detached | 1.9G | 919M | 7 | 0
tmp/chad-relay644 | detached | 947M | 0 | 1 | 0
tmp/chad-relay658-build | detached | 1.2G | 278M | 0 | 0
tmp/chad-sparse-kv-recheck-693 | detached | 1.2G | 229M | 0 | 0
tmp/chad-sparse-kv-review | detached | 1.3G | 330M | 0 | 0
tmp/relay786-a.9SdXOo | detached | 1.2G | 199M | 0 | 0
tmp/relay786-b.swEZ5H | detached | 1.2G | 200M | 0 | 0
workers/depak | deepseek/ot132-vtd-recheck3-depak | 1.4G | 0 | 0 | 0
workers/janus | codex/ot126-r3b-janus | 1.7G | 0 | 0 | 0
tmp/janus-a1b-recheck | detached | 1.1G | 141M | 1 | 0
tmp/janus-a1b-wiring-step1 | detached | 4.5G | 3.4G | 1 | 0
workers/jarvis | codex/ot129-2b0-2b1-recheck-jarvis | 4.0G | 2.3G | 1 | 0
tmp/jarvis-675-review | detached | 948M | 0 | 0 | 0
tmp/jarvis-750-c5edbbf3b | detached | 1.5G | 478M | 0 | 0
tmp/jarvis-ccp-r747 | detached | 164M | 133M | 0 | 0
tmp/jarvis-confirm-base | detached | 1.1G | 117M | 0 | 0
tmp/jarvis-confirm-recheck | detached | 1.1G | 156M | 1 | 0
tmp/jarvis-confirm-rt | detached | 1.1G | 118M | 0 | 0
tmp/jarvis-ehci-e11-review | detached | 1.9G | 928M | 0 | 0
tmp/jarvis-grants-base | detached | 1.1G | 117M | 0 | 0
tmp/jarvis-grants-recheck | detached | 1.1G | 157M | 1 | 0
tmp/jarvis-grants-rt | detached | 1.1G | 118M | 0 | 0
tmp/jarvis-grants-scrim-check | detached | 1.1G | 119M | 0 | 0
tmp/jarvis-picker-rt-95d640f7d | detached | 1.1G | 174M | 0 | 0
tmp/jarvis-pointer-recheck | detached | 1.2G | 200M | 0 | 0
tmp/jarvis-pq2a-recheck-074d05783 | detached | 1.2G | 257M | 0 | 0
tmp/jarvis-pq2a-review-c6fc6c0a2 | detached | 1.7G | 426M | 1 | 0
tmp/jarvis-pq2b1-worktree | detached | 1.3G | 278M | 0 | 0
tmp/jarvis-pr115-review | detached | 1.3G | 338M | 0 | 0
tmp/jarvis-pr183-c82512856 | detached | 1.2G | 215M | 0 | 0
workers/dexter | deepseek/ot129-2b1-trust-record-design-dexter | 13G | 11G | 1 | 0
workers/dexter-ccp-code | detached | 957M | 0 | 0 | 0
workers/dexter/pr59-review | dexter/pr59-recheck | 675M | 508M | 0 | 0
workers/relay-runner-repo | detached | 1.4G | 0 | 1 | 0
```

Dirty contents: `workers/atlas`, `workers/chad`, `workers/jarvis`, and `workers/relay-runner-repo` each had an untracked external cache directory (redacted); `workers/chad` also had `tools/b9-property-pilot/`; `workers/dexter` had untracked `pr59-review/`; `tmp/atlas-app-hues-recheck.o3Fhtn` had untracked `out/`; `tmp/atlas-workfield-review.JCfuxQ` modified `userland/neo-atrium/src/workfield_tests.rs`; `tmp/chad-relay641` had seven untracked probe/log files; `tmp/chad-relay644` modified `kernel/src/main.rs`; `tmp/janus-a1b-recheck` modified `userland/neo-atrium/src/windows.rs`; `tmp/janus-a1b-wiring-step1` had untracked `windows-two-preview.png`; `tmp/jarvis-confirm-recheck` modified `userland/neo-atrium/src/confirm_panel_tests.rs`; `tmp/jarvis-grants-recheck` modified `userland/neo-atrium/src/grants_panel_tests.rs`; `tmp/jarvis-pq2a-review-c6fc6c0a2` had untracked `target-serial/`. No checkout had commits missing from remotes.

## Part B — reclaim

Removed by `cargo clean` (worker folders retained): `workers/depak/target` (316.4MiB), `workers/janus/target` (1.2GiB), and `workers/dexter-ccp-code/target` (224.7MiB).

Removed with `git worktree remove`, followed by `git worktree prune` in each parent: `tmp/a0b2-check4`, `tmp/audio-r3-review`, `tmp/fxsave-review`, `tmp/ot132-r3`, `tmp/janus-762-review`, `tmp/janus-a1-recheck`, `tmp/janus-a1b-compose-review`, `tmp/janus-a1b-frost-check`, `tmp/janus-a1b-wiring-step1-base`, `tmp/janus-arthur-570`, `tmp/janus-audio-r3-review`, `tmp/janus-c0-d6e5c3d2c`, `tmp/janus-c0-r749`, `tmp/janus-c0-r769`, `tmp/janus-files-core-review`, `tmp/janus-ot132-7495b9063`, `tmp/janus-ot132-760`, `tmp/janus-park-latch-base`, `tmp/janus-pr191-ee4d2fe8c`, `tmp/janus-pr191-review-375e36b93`, `tmp/janus-r3-781`, `tmp/janus-r741`, `tmp/janus-relay602-review`, `tmp/janus-relay607`, `tmp/janus-relay617-review`, `tmp/janus-relay664`, `tmp/janus-t0b-review-f257f2b18`, `tmp/ot132-product-off-base-janus`, `tmp/ot132-relay788`, and `tmp/ot132-review-janus`.

Skipped: every atlas, chad, and jarvis checkout/worktree because `.relay-runner/lock-atlas`, `.relay-runner/lock-chad`, or `.relay-runner/lock-jarvis` was present; the dirty janus trees `tmp/janus-a1b-recheck` and `tmp/janus-a1b-wiring-step1`; all other dirty paths listed above; the dirty `workers/dexter` checkout; all home caches; and non-checkout temp directories such as `tmp/tmp.SDU32WWXtx`, because the rule permits only plainly identified Cargo `target` output with no checkout ownership. No unpushed commits were found.

## Part C — after reclaim

| mount | size | used | avail | use |
|---|---:|---:|---:|---:|
| `/run` | 1.6G | 1.4M | 1.6G | 1% |
| `/sys/firmware/efi/efivars` | 256K | 57K | 195K | 23% |
| `/` | 227G | 170G | 47G | 79% |
| `/dev/shm` | 7.8G | 0 | 7.8G | 0% |
| `/run/lock` | 5.0M | 0 | 5.0M | 0% |
| `/boot` | 2.0G | 202M | 1.6G | 12% |
| `/boot/efi` | 256M | 6.2M | 250M | 3% |

Fastest disk filler: Cargo `target` build directories in detached review worktrees and worker checkouts; the runner should automatically clean eligible unlocked, clean targets/worktrees first.

Removed: 3 eligible worker targets and 29 eligible detached temp worktrees; no home cache or unrelated file was removed.

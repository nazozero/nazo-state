# Session C: independent full-feature TCP framing study

This study continues the completed d87 harness and measures only adjacent RESP framing in `send_large_array`. Tracking, header and SmallVec candidates are not rerun or combined. Their existing results remain separate. This directory contains preparation, not performance results.

## Frozen products and full builds

Baseline `3207c15d75d926846fde6d3e368d4de81a4dca3d` has tree `c91a238e945668baa3a291efc6ee47609bcacc4b`. Shared tests `c9b32086124474ee09d6bef354cb697ca807c9c9` have tree `3e65b6c35f62cbe898ab0d46e539f7cb6eab3db5`. Independent production `63b30d939eba0785aacdc25cd98dbc58a2dced35` has tree `62fd3e91b93d263c03bdb7a80892e618d9a52e2c`. The latter two trees match local d3d13e4 and cc16f2c; only publication commit identity differs. Exact ancestry and changed paths are checked before every build.

Only `crates/nazo-state-server/src/lib.rs` and the incremental source manifest differ. Production retains two Vec directories and borrowed payloads; dense iovecs change from 3n+1 to 2n+2. No SmallVec, tracking, owner or clock change is included.

One isolated runner builds both sources sequentially at the same absolute source/target path. A new private baseline target and forced fresh candidate core/server artifacts retain the original reviewed B builder, actual Cargo feature checks, complete dependency closure, independent immutable ELF copies and clean-source evidence. Rust/Cargo 1.100.0, O3/LTO-off/debug0/all-CGU128/jobs2 remain fixed. Core features are fixed-clock/json/key-watch/persistence/probabilistic/search/timeseries/vector; server features are default/probabilistic/sentinel/timeseries/vector. All functionality of frozen 3207 remains built. This is not final default-ThinLTO release-performance acceptance.

`inheritance-d87.json` records nineteen original files. Changed/superseded originals remain in `inherited-d87/`. The B builder, `ci_panel.py`, wire builder, adapters, original correctness suites and vendored execution helper are byte-identical. The runner measurement/cleanup functions are unchanged.

## The sole driver extension: preparation guards

Native atomic reads permit 64 distinct keys. Every case keeps KEYS=64. Wide MGET uses the existing `(start + j + offset) % n` construction, repeating those keys across 340–512 ordered reply positions. The original byte-for-byte expected-reply comparison still checks every position. Every MGET counts as one command.

Only three Rust preparation guards and two Python preparation guards change from width<=key-count to the declared width<=512. No new mode, per-request branch, mapping, hot loop, barrier, response checker or estimator is added. All cases and both server arms use the same new client ELF. Exact diffs and old/new hashes are in `driver-geometry-delta.json`. New driver SHA256: 1bf3f852fb777d2ad052482cc7b5bfad8602b427981f099f79e93811952cd2ec. The original e2 driver remains archived and unchanged.

The allocation formula still charges n*width work/metadata, final checks, receiving buffers, fourfold Vec growth allowance and 1MiB fixed allowance. Final verification still GETs all 64 keys and performs a legal 64-key MGET; its header bound uses the wider declared width, which is conservative. Static validation compares 8,448 original legal geometries exactly. Largest declared aggregate driver estimate is 64,583,424 B (61.592MiB, four clients), below the unchanged 256 MiB budget. Width 512 requires approximately 29.357 MiB for one client. These are allocation guards, not measured RSS/peaks.

## Fixed panel

| Case | Mode / clients / P | RESP | Keys / reply positions | Value B | Reply B |
|---|---|---:|---:|---:|---:|
| mget-n1-wire32768-resp2 | memory / 1 / 1 | 2 | 64 / 1 | 32754 | 32768 |
| mget-n4-wire32768-resp2 | memory / 1 / 1 | 2 | 64 / 4 | 8182 | 32768 |
| mget-n8-wire32768-resp2 | memory / 1 / 1 | 2 | 64 / 8 | 4087 | 32772 |
| mget-n16-wire32768-resp2 | memory / 1 / 1 | 2 | 64 / 16 | 2039 | 32773 |
| mget-n340-value128-resp2 | memory / 1 / 1 | 2 | 64 / 340 | 128 | 46246 |
| mget-n341-value128-resp2 | memory / 1 / 1 | 2 | 64 / 341 | 128 | 46382 |
| mget-n342-value128-resp2 | memory / 1 / 1 | 2 | 64 / 342 | 128 | 46518 |
| mget-n511-value128-resp2 | memory / 1 / 1 | 2 | 64 / 511 | 128 | 69502 |
| mget-n512-value128-resp2 | memory / 1 / 1 | 2 | 64 / 512 | 128 | 69638 |
| mget-n8-wire65536-resp3 | memory / 1 / 1 | 3 | 64 / 8 | 8183 | 65540 |
| mget-n512-value128-resp3 | memory / 1 / 1 | 3 | 64 / 512 | 128 | 69638 |
| mget-n8-p16-wire32768 | memory / 1 / 16 | 2 | 64 / 8 | 4087 | 32772 |
| tcp4-mget-n8-wire32768 | memory / 4 / 1 | 2 | 64 / 8 | 4087 | 32772 |
| tcp4-mget-n16-wire32768 | memory / 4 / 1 | 2 | 64 / 16 | 2039 | 32773 |
| mget-n8-below-entry-32764 | memory / 1 / 1 | 2 | 64 / 8 | 4086 | 32764 |
| get-p1-resp2 | memory / 1 / 1 | 2 | 64 / scalar | 32 | — |
| get-p16-resp2 | memory / 1 / 16 | 2 | 64 / scalar | 32 | — |
| set-p16-resp2 | memory / 1 / 16 | 2 | 64 / scalar | 32 | — |
| mixed50-p16-resp3 | memory / 1 / 16 | 3 | 64 / scalar | 32 | — |
| write-mget-n8-wire32768 | write / 1 / 1 | 2 | 64 / 8 | 4087 | 32772 |
| sync-mget-n8-wire32768 | sync / 1 / 1 | 2 | 64 / 8 | 4087 | 32772 |

n340/341/342 surround the old 1024-iovec boundary; n511/512 surround the new boundary. These are geometry/source facts, not measured syscall counts. Direct send also requires Memory, trailing request and empty output. P16 does not guarantee bypass: receive segmentation and reactor-turn flushes may change trailing/output state. The P16 case is a buffer/pipeline control. Write/Sync and below 32 KiB are static direct-path exclusions; positive branch-hit claims require actual evidence.

Each of 21 cases has six same-ELF A/A pairs then six A/B pairs, first roles ABBAAB. That gives 252 AA + 252 AB = 504 measured rows and 1512 minimum timed seconds (25.2min), before construction/setup/check/cleanup. Three one-batch/1 ms smokes run twice per product, giving 12 functional-only rows.

Every measured client must reach 3000 ms and 1000 batches. Loop budget 12000 ms is checked between batches, not a hard deadline inside a blocking batch. Batch cap remains 10 million. A/A failure never removes A/B: all declared pairs remain, affected cells are diagnostic and the job non-green. There is no subtraction, trimming, changed bounds, cross-run pooling or automatic candidate acceptance. Original AA bounds remain [0.95,1.05] for throughput and server/client/totalCPU, [0.85,1.15] for batch P99. P16 P99 is whole-batch closed-loop latency. Total CPU excludes Python and unmeasured host work; RSS/PSS are endpoint samples, not peaks.

Persistent cases time MGET reads after setup. Their timed WAL estimate is zero, avoiding the prior tracking-write batch-cap issue. The 512 MiB WAL bound and mandatory inherited final-state/ACK-reopen checks remain. Successful storage is hashed before cleanup; failed attempts keep raw bytes. Workflow retains perf-storage/** and original artifacts.

## Correctness, topology and evidence

Per full-source ELF, original network 101 and tracking 45 execute unchanged. The driver retains its three exact wire tests. Added `framing_wire_cases.py` exercises Memory/Write/Sync × RESP2/3 × six named normal-flow cases: 36 cases, 786 commands, 276 exchanges. All five wide reply counts, binary payloads, empty/missing values, subsequent PING/GET and pipeline ordering retain raw attempted requests, received and expected replies plus hashes. This additional fixture has no crash/reopen or performance claim. Exact-source product CI supplies full unit gates; the historical extracted common framing tests already passed 4/4 per source and are not rerun as new mechanism evidence.

Only `isolated` topology is declared: one server logical CPU and one client logical CPU from different observed physical sibling groups; TCP4 shares its client CPU. Missing topology is unsupported, with no fallback. Unchanged outside-interval collectors preserve actual TID/comm/affinity/stat ticks and smaps fields. Single-reactor mode expects no named nazo-io workers, and proves no multi-reactor scaling. A positive tick does not assign a particular command to a thread.

## Bounded execution and static preparation

Workflow timeout 90 min, global study budget 4800 s, per-build 1500 s and per-panel 1800 s leave an external upload margin. Remaining global time bounds commands. No timeout permits shortening samples or dropping cells. The expected timed minimum is 25.2 min, with roughly 40–65 min total depending on builds/setup; this estimate is not an execution claim.

`validate_plan.py --output NEW_DIRECTORY` checks source identity, guard-only diffs, schedules, pure memory bounds and a labelled schema fixture. It compiles nothing and starts no service. `ci_study.py --plan-only` checks the actual host topology and freezes the harness. This workspace's real plan-only result is unsupported_topology because thread_siblings_list is unavailable; retained schema fixtures are not used as a runtime fallback. Static checks are not product/performance acceptance.

The upload includes source/build manifests, logs and measured raw records, but excludes the actual frozen service ELF and dependency bytes. Runtime hashing establishes same-run identity; a downloaded artifact does not enable an independent ELF-byte rehash. This evidence boundary is retained from d87.

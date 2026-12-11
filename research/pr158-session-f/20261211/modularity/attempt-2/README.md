# Independent review: F modularity attempt 2

This review executes no database, compiler or benchmark. It reads the original
ZIP, recomputes every measured cell and summary, and hashes original Git blobs.
The review script does not import the study's analyzer functions.

## Identity and complete check

- Product: `b266f875110e982443b9a03512973e52739253b2` in both arms.
- Study: `c952d6644c62ab1b317c27859aa894448fc99dc4`.
- Run: `48788762120`, attempt **2**, original artifact `16527475275`.
- ZIP: 33,777,879 bytes; SHA256
  `38986ab000f333c8a3356586519f66dededd1728ea920461b3d9a6c5aa12d31a`.
- **12,201 checks, zero errors** in `report.json`. All 1,507 included ZIP
  members passed streamed CRC/read, size and applicable digest checks; all 529
  product source blobs match the actual pinned Git source. Twelve archived
  harness inputs match published study bytes. Original Cargo JSON confirms
  the exact three production artifacts and actual feature sets in both arms.
- All 96 measured cells, 240 client processes, ready/measured/final-result
  ordering, original CPU endpoints, 240 client histograms and 96 pooled
  histograms, capacity observations, balanced case order, arm ELF identities,
  six-pair signs and all summary fields are independently checked.

The 48 AA cells use identical full server ELF bytes. All twelve case/metric
**median** AA gates pass their original bounds; seven individual metric pairs
are outside those bounds and remain in the report. AA is complete and its
gate recorded before the first of 48 AB cells. Each client actually measured
1.0000009–1.000096003 seconds and 11,149–46,498 batches; per-cell pooled counts
range 38,073–74,161. These samples meet the existing protocol, without cap or
sample-minimum failure.

## AB results, reduced / full

Ratios below are medians of six paired ratios, not ratios of arm medians.

| Workload | Throughput | Server CPU/command | Batch P99 | RSS | PSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| GET C1 | 1.034579 | 0.965689 | 0.985017 | 0.920094 | 0.906658 |
| GET C4 | 1.095516 | 0.913211 | 0.916237 | 0.978708 | 0.977549 |
| MIX50 C1 | 1.060539 | 0.953863 | 0.930462 | 0.920292 | 0.908090 |
| MIX50 C4 | 1.094282 | 0.914688 | 0.913708 | 0.915848 | 0.904143 |

All six C4 throughput and CPU pairs favor reduced. C1 throughput favors
reduced in only four GET pairs and five MIX50 pairs. GET C1 has one adverse
CPU pair. Final values were checked by the frozen original Rust driver's
normal exact reply and final-state assertions in every cell.

### Adverse observations remain material

- GET C1 P99 is worse in three of six pairs: **30.399→76.287 µs (2.509523×)**,
  **30.159→136.063 µs (4.511522×)** and 30.335→30.367 µs. The first two occur
  with opposite arm order, so a single order-only explanation is unsupported.
- MIX50 C1 has two worse P99 pairs, 1.107308× and 1.418140×. MIX50 C4 has one
  worse P99 pair, **109.631→177.151 µs (1.615884×)**.
- GET C4 RSS and PSS each increase in three of six pairs; PSS increases reach
  **1.099772×**. Lower medians do not mean universally lower memory.
- Original attempt 1's AA failure (MIX50 C4 P99 median 1.3240636, zero AB)
  is a separate failed experiment. Its archive is not re-read by this script.
  This successful attempt does not overwrite or pool with it, and no AA drift
  correction is applied to any AB result.

These facts support an observed inactive distributed-capability cost in this
restricted study. They do not establish a universal Pareto improvement or
stable tail-latency benefit.

## Attribution and evidence boundaries

Both products preserve core fixed-clock, JSON, key-watch, persistence,
probabilistic, Search, TimeSeries and Vector. Only core replication and service
Replication/Cluster/Sentinel (plus the default feature marker) differ. Lua
remains present. Every product source byte, compiler receipt, source/target
path and non-core/server dependency feature/profile/digest receipt matches.
The shared client sends exactly 41 request bytes/command for GET and 60.5 for
MIX50; this does not substitute for measured response/network bytes or client
CPU.

The included two server ELFs and wire ELF were actually rehashed. Server ELF
sizes are 75,785,976→71,452,120 bytes; this is distinct from runtime memory.
The uploader intentionally excludes 276 dependency binaries totaling
854,962,216 bytes; their receipts are consistent, including 136 identical
non-core/server dependency entries per arm, but those omitted bytes cannot be
rehash-verified offline from this ZIP.

Actual Cargo JSON proves O3, debug=0, assertions/overflow checks off, test=false,
edition 2024 and actual features. LTO=off and CGU128 are recorded requested
environment values in the controlled builder; the nonverbose build logs do
not separately retain the full production rustc invocation. The direct wire
rustc command includes both flags.

Scope is standalone native Memory TCP, P16, 32-byte values, 64 private keys per
client, C1/C4 on this runner. There is no Embedded, Write/Sync, active cluster
or replica throughput, main→PR nonregression or durability performance result.
P99 is whole-batch closed-loop latency including reply checks, with no
coordinated-omission correction. CPU is server-only; RSS/PSS are measured-end
endpoints. C4 clients share one physical SMT core; affinity does not reserve
host cores. Six pairs remain descriptive, without statistical-confidence or
production-tail guarantees.

## Reproduce this audit

The supplied Git checkout must contain the two immutable commits above. The
script only reads Git and original archive bytes; it writes the named report.

```bash
python3 -B review.py raw/original.zip /existing/output/attempt2-review.json /path/to/nazo-state
```

`checker-correction.json` records an error in the first independent checker:
numeric driver `phase` is a rotating work cursor, not the string protocol
barrier. The corrected predicate is `(4 + measured_batches) % work_len`, where
work_len is 8 for GET and 16 for MIX50. All 219 first-version false failures,
that script and its outputs remain unchanged in the `*-v1-phase-assumption.*`
files. No original experiment, raw result, statistic or acceptance threshold
changed.

## Native Git preservation of the original archive

The preservation job downloads exact artifact `16527475275` directly to
`raw/original.zip` in the same runner that verifies it and commits it using
native Git. It checks 33,777,879 bytes, SHA-256
`38986ab000f333c8a3356586519f66dededd1728ea920461b3d9a6c5aa12d31a`,
all 1,507 unique members and all CRCs. The two server ELFs and shared wire ELF
remain inside the unchanged original ZIP. No old archive parts are read or
reassembled and no archived executable is run.

The original job log is fetched by job ID `150007476256`, with a separate
raw-byte download receipt. Historical reports and the first checker's 219
false failures are retained. The new run's read-only review writes into
`../native-preservation/run-...-attempt-.../attempt-2/audit-replay/`, and must
match the historical report after removing only the archive's local pathname.
The original archive is considered saved in this branch only after the
preservation workflow's successful native commit and remote verification.

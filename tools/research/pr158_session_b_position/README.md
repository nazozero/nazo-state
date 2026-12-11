# Session B: independent Head::position study

This study declares a direct comparison of the original `9282` pop head
with a candidate changing only the general remainder calculation in
`Head::position`, based independently on `9282`. It does not continue the
skip/inline/skip_many production chain and does not treat another study's
observations as position results.

The study checkout starts from published research commit
`542bec419ba203ead1d05ee1b0a5f81ee7bce981`, tree
`3bc8b7046e1f7584bed21e106b36e84138bd0c56`, solely to inherit its measurement
configuration. The CI builder checks out the two separately declared
product refs into its owned source directory; it does not benchmark the
study checkout's product source as an implicit candidate.

## Immutable product refs

| Role | Commit | Tree |
|---|---|---|
| baseline | `9282c53e288455277cdcaee80ec9246690f9c3bf` | `314b4dba5aea00605f5f5cb8b1f57aa0572b0999` |
| position | `030bf898872f7a13059aa744416d4c419a1af903` | `9eaae57fa776248a78718111c731334860275876` |

The candidate's sole parent is the baseline commit above. The production
delta changes only `Head::position` and its source-manifest receipt; it does
not contain later `record_bounds`, `skip`, inline or `skip_many` changes.
Published product identity is separate from validation results: no product
CI or performance outcome is assumed by this declaration.

## Unchanged measurement contract

The seven files `build.py`, `run_native.py`, `native_probe.rs`, `run_tcp.py`,
`tcp_probe.py`, `wire_probe.rs` and `wire_measure.py` are copied byte for byte
from the published batch-study harness, which inherits the first/read/
follow-up payload. The entire blueprint function and all execution,
measurement, source/ELF/feature fencing, receipt and failure-retention code
are also unchanged. Only the study's identity, product-ref bindings,
paths and declaration text change.

The declared matrix remains 42 performance cases, AA4 followed by AB6,
two arms per pair, seed 158, 800 ms per performance cell. Native batches
contain one workload cycle; TCP batches contain sixteen cycles, retaining
the original per-workload command accounting.

| Base panel ID | Existing catalog selection | Cases |
|---|---|---:|
| `position-native-list` | range, range-skip-left/right, lindex-front/back/middle | 16 |
| `position-native-control` | queue8, get, set, mixed50 | 4 |
| `position-tcp-memory-list` | complete Memory list catalog | 10 |
| `position-tcp-memory-lindex` | Memory lindex_front/back/middle | 6 |
| `position-tcp-write-list` | Write list_range | 1 |
| `position-tcp-write-lindex` | Write lindex_front/back | 2 |
| `position-tcp-sync-list` | Sync list_range | 1 |
| `position-tcp-sync-lindex` | Sync lindex_front/back | 2 |

These are **20 Native + 22 TCP cases**, hence **840 performance cells**
across sixteen AA/AB panel runs. Every TCP panel ID includes both mode and
suite; the unchanged blueprint rejects duplicate IDs.

The independent allocation diagnostic selects the same six entries from
the original allocation catalog: range-k128, lindex-middle-k128,
lindex-front-k8, lindex-back-k8, range-skip-left-k128 with a 512 KiB skipped
value, and lindex-skip-right-k128 with a 512 KiB skipped value. It uses one
pair per case at 200 ms, yielding **12 allocation cells**. Those diagnostic
timings are not merged into performance summaries.

The declared total is therefore **852 cells, seventeen panel runs and
674.4 seconds of requested intervals**. These are measurement-plan counts,
not observed results or proof of an elapsed runtime.

## Why these controls matter for position arithmetic

- Ordinary range and middle-index cases exercise traversal and result
  addressing without relying on large skipped payloads.
- Wrapped cases retain both directions, k8/k128, and 32 KiB/512 KiB skipped
  values. They preserve the existing layout, byte/order and full-state
  oracles across the physical ring boundary.
- Front/back LINDEX cases exercise endpoints with no discarded prefix or
  suffix before the selected record. They remain useful for detecting
  added overhead when there is no skip loop to amortize it; this study
  introduces no skip_many implementation into the measured product refs.
- Queue8 exercises ordinary ring mutation and head movement. GET, SET and
  mixed50 provide the unchanged controls for broader codegen, process CPU
  or memory effects. They are not removed if target cases improve.
- Write and Sync retain the same ordinary range and endpoint reads after
  acknowledged setup. Their complete-state and SIGKILL/reopen checks cover
  durability of the setup, not timed write throughput or power-loss recovery.

The unchanged protocol correctness run executes once per candidate in
Memory, Write and Sync, with RESP2/RESP3, LRANGE/LINDEX/LTRIM, pop, WATCH,
metadata and transaction checks. Two of those three observations include
durable reopen. LTRIM is correctness coverage here, not a new timed case.

## Build, timing and interpretation

The plan retains two product builds, one absolute owned source path, a
private target, Rust/Cargo 1.100.0, O3, LTO off, debug 0, CGU128 and two
build jobs. Exact core/service features and compiled-source identities
remain checked by the original code. Native warmup stays eight cycles;
TCP stays P16, two warmup batches, max_batches=100000, 128 MiB WAL budget,
connection limit 64, and distinct allowed server/client CPUs.

The workflow keeps `$RUNNER_TEMP/pr158-session-b-study` as its output root,
52-minute monotonic budget, 55-minute job timeout, 660-second build timeout
and 480-second panel timeout, with its own concurrency group. It retains
JSON/JSONL, command stdout/stderr, logs and frozen harness sources on both
success and failure. No earlier study directory or result is overwritten.

A/A bounds remain throughput/CPU `[0.95, 1.05]` and P99 `[0.85, 1.15]`.
Limited samples, reached caps, unmet duration and out-of-bounds A/A remain
visible; A/B continues under the original rules. There is no A/A
subtraction, outlier removal, cross-study pooling or automatic adoption.

P99 remains a closed-loop whole-batch histogram upper bound, not open-loop
or per-command TCP latency. RSS before/after and per-cell growth remain
material even if the row layout and allocation counts do not change.
Ordinary, wrapped, endpoint, control and durable outcomes must be considered
together. A single allocation pair does not establish repeatability.

The currently running batch study is independent context. It does not
establish a result, correctness pass, codegen cause or performance gain for
the Head::position candidate. No intermediate-head median
products or inherited performance claims will be used.

## Preparation state

Working directory: `nazo-state-b-position-study`.

Branch: `research/pr158-session-b-position-benchmark-20261211`.

Workflow: `session-b-position-study.yml`, with an identical copy beside
this README. Exact candidate refs and actual plan-only validation precede
the source freeze for independent review. That review precedes an
incremental update of the complete source manifest and a local commit.
No local cargo or benchmark runs are part of this preparation.

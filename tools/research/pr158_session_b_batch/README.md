# Session B: direct pre-skip to final batch-skip study

This study directly compares the pre-skip pop head with the final generic
`View::skip_many(count, left)` candidate. Earlier independent studies found
ordinary Native range-k128 regressions for `9282 -> ab91`, then Native gains
but a TCP ordinary-k128 regression and higher Native process RSS for the
one-line inline candidate. Those observations remain intact. This study does
not measure an intermediate head or multiply earlier stage medians.

## Immutable comparison

| Role | Commit | Tree |
|---|---|---|
| baseline | `9282c53e288455277cdcaee80ec9246690f9c3bf` | `314b4dba5aea00605f5f5cb8b1f57aa0572b0999` |
| batch | `48e830519de85b59f5e3f1c3fbb5b8ba4ba84441` | `73387b64dc93229beae9a8b949a0db06d509388b` |

The batch commit has sole parent
`3da253a6f352051182f43bd6b0ebd0c2ad52830b`. Its additional change moves the
existing four skip loops in `visit_lrange` and `ltrim` into a nongeneric
`View::skip_many`. It retains the existing `skip` inline attribute and the
same per-record validation, direction, state transitions and error order.
There is no Native/TCP implementation fork or new `inline(always/never)`.
Correctness and actual code generation must be validated independently;
this plan does not predeclare product CI or performance success.

The seven builder, driver and runner files are byte-identical to the first,
read and follow-up study payloads:

| File | SHA256 |
|---|---|
| `build.py` | `d0d59c88a354dcf9017b60fe6651a5b4b965b540e684487b84947b406455cbfd` |
| `run_native.py` | `5db3425fe8af22e86c8c1cc758025fcb32c673a9537dcbc791d4851f26630614` |
| `native_probe.rs` | `d9a6b5e55ba1f2dedaa87197c7fb02a7411de176c4a3e7b3742d137c5627c9f4` |
| `run_tcp.py` | `ccd2586beff220c094b6cac56ec85c105e37a9ea882a49c358a5c6bee0c27053` |
| `tcp_probe.py` | `5c9f21c2eef2d3925da496286ea85f066fb530c8647756e2301eabd47e31c8df` |
| `wire_probe.rs` | `b515c880f57dc13e93b4938fb814faaa26cef417967f6071a7d46b80190ee047` |
| `wire_measure.py` | `592ed6a8f9d72c2d64bd5e0eb74b71787580ce6b0b707e43df2e0dd0959fae17` |

Only the new CI configuration, workflow and this declaration differ. Timers,
operation accounting, fixtures, validation, histograms, source/ELF fences,
feature checks, raw JSONL and frozen summaries remain unchanged.

## Declared matrix

Each performance case runs four same-ELF A/A pairs, immediately followed by
six A/B pairs, with both arms and the original seed 158. All performance
cells request **800 ms**. Native batches contain one workload cycle; TCP
batches contain sixteen cycles. Existing per-workload command accounting
is retained, including ordinary controls.

| Base panel ID | Unchanged catalog and selection | Cases |
|---|---|---:|
| `batch-native-list` | `list`: range, range-skip-left/right, lindex-front/back/middle | 16 |
| `batch-native-control` | complete control catalog: queue8, get, set, mixed50 | 4 |
| `batch-tcp-memory-list` | complete Memory list catalog | 10 |
| `batch-tcp-memory-lindex` | Memory lindex_front/back/middle | 6 |
| `batch-tcp-write-list` | Write list_range | 1 |
| `batch-tcp-write-lindex` | Write lindex_front/back | 2 |
| `batch-tcp-sync-list` | Sync list_range | 1 |
| `batch-tcp-sync-lindex` | Sync lindex_front/back | 2 |

Native list retains ordinary k8/k128 and wrapped range k8/k128 with 32 KiB
and 512 KiB skipped values. Its ordinary LINDEX endpoints and middle retain
both cardinalities. TCP Memory uses the same ordinary and wrapped list
coverage plus six ordinary LINDEX cases. Write and Sync retain the frozen
k128 catalog entries. Selectors preserve catalog order; neither data nor
case definitions are rewritten.

Including mode and suite in every TCP panel ID prevents list and LINDEX
panels from overwriting each other. The plan rejects duplicate IDs.

There are **20 Native + 22 TCP = 42 performance cases**, hence
**42 x (4 + 6) x 2 = 840 performance cells** and sixteen AA/AB panel runs.

The separate allocation panel selects exactly these six entries from the
original allocation catalog:

- `range-k128-large32768`
- `lindex-middle-k128-large32768`
- `lindex-front-k8-large32768`
- `lindex-back-k8-large32768`
- `range-skip-left-k128-large524288`
- `lindex-skip-right-k128-large524288`

It runs one pair per case, with **200 ms per cell**: **12 allocation cells**.
The allocation ELF and results remain separate from throughput/P99 evidence.
The full study therefore expects **852 cells across seventeen panel runs**.
Requested intervals total **672 s performance + 2.4 s allocation = 674.4 s**;
this is not a prediction of job wall time or proof of realized duration.

## Build and correctness contract

Exactly two immutable product source refs are built sequentially using one
owned source path and a private target. Rust/Cargo 1.100.0, O3, LTO off,
debug 0, CGU128 and two build jobs match the previous bounded profile. Core
features remain exactly fixed-clock, json, key-watch, persistence,
probabilistic, search, timeseries and vector; service features remain
default, probabilistic, sentinel, timeseries and vector.

The workflow retains the previous absolute output root
`$RUNNER_TEMP/pr158-session-b-study`, private source/target isolation, full
commit/tree and source snapshots, immutable copied artifacts, compiled
source anchoring and feature/profile receipts. It uses its own workflow
concurrency group and does not alter an earlier study.

Candidate correctness runs once each in Memory, Write and Sync using the
unchanged RESP2/RESP3 protocol oracle, including pop/list, order, WATCH,
metadata and transaction behavior. Write/Sync retain acknowledged
SIGKILL/reopen checks. There are **three correctness observations**, with
two durable reopen observations. Timed TCP list/LINDEX calls are reads;
the 120 Write/Sync performance cells check setup persistence and reopen,
not durable-write throughput or power-loss recovery.

Native warmup remains eight cycles. TCP retains two warmup batches, P16,
max_batches=100000, 128 MiB WAL budget, connection limit 64, one server CPU
and a different allowed client CPU. Any duration/cap/sample limitations
remain explicit in every raw cell and summary.

## Interpretation and retention

A/A median bounds remain throughput/CPU `[0.95, 1.05]` and P99
`[0.85, 1.15]`. A/A outside these bounds or limited tail samples marks the
corresponding evidence inconclusive; it does not stop A/B, delete cells,
subtract bias or automatically accept a change. Integrity/execution errors
stop with failure evidence intact.

Read Native and TCP outcomes together. Ordinary/endpoint cases, controls,
RSS before/after and CPU remain material even if wrapped throughput rises.
P99 is a closed-loop whole-batch histogram upper bound, not open-loop or
per-command TCP tail latency. Process RSS is not resident-row memory, and
an unchanged row layout does not negate an observed process RSS increase.
No codegen cause or global Pareto gain follows from a single ratio.

The two earlier studies remain separate evidence:

- First run `48764764701`, commit `842b5bf006f5b744da26f079663ae3074ea21950`,
  ZIP SHA256 `0cde5a7b117900dc3f583f10f2dcc16dd8b16a77cbb9bd3d65d62dbefdd792ea`.
- Follow-up run `48772362987`, commit `20c84cc2d37a79ba98bc3c1a597b71eb709da833`,
  ZIP SHA256 `b86ea7aab34f3fc952e9a7719ff6caebebe5884535adfff4ee2c45374c2a934d`.

The study retains the 52-minute monotonic budget and 55-minute job timeout,
660-second build timeout and 480-second panel timeout. The always-run
artifact step preserves JSON/JSONL, logs, command stdout/stderr and frozen
harness sources on success or failure. Successful disposable stores follow
the unchanged probe policy; failed stores/logs remain available. Omitted
ELF/dependency/product-source bodies cannot later be rehashed from a text
artifact and must not be described as verified bodies.

## Static plan

From this checkout, the following command prints the exact catalog-based
plan without creating output, building products or starting measurements:

```sh
python3 tools/research/pr158_session_b_batch/ci_study.py \
  --repo . --output /tmp/session-b-batch-plan-only --plan-only
```

The execution workflow is `session-b-skip-batch-study.yml`, branch
`research/pr158-session-b-skip-batch-benchmark-20261211`. Its identical copy
is stored beside this README. Local preparation performs source/AST/plan
checks only; no product CI result or benchmark observation is invented.

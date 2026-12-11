# Session A: preregistered full-feature owner study

This infrastructure has not produced a performance result. It provides one Linux
GitHub Actions job, triggered only by a push to `work/pr158-a-study-20261211`.
There is no PR trigger or manual-dispatch trigger. Other repository workflows
may independently run on that push; this study does not edit their gates.

## Immutable source and build contract

| Arm | Exact source | Purpose |
| --- | --- | --- |
| parent | `3207c15d75d926846fde6d3e368d4de81a4dca3d` | Original complete parent |
| neutral | `256f8cabf863a2a7dc38b1aaa0d19b3c15014f04` | Three neutral ownership relocations |
| view | `65b93f999e632c67441a6aae459b8aa79e144e9a` | Shared borrowed persistent Engine implementation |

The profile is named **`full-o3-off-cgu128`**: Rust 1.100.0, O3, LTO off,
debug information off, incremental off, two Cargo jobs, CGU128 for every compiled
package including release build overrides. The precompiled standard library
belongs to the pinned toolchain. This is not the checked-in ThinLTO release and
not the older bounded/CGU256/MIR-wrapper profile. No rustc wrapper, feature removal,
alternate storage implementation, or changed persistence mode is used.

The checkout's object database is validated with `git cat-file -e SHA^{tree}`
before a **single detached measured worktree** is created. Every source is checked
out at that same path. A second shared clone is intentionally avoided: another
session's remote experiment exposed missing-tree failures despite the top-level
checkout knowing the commit. The parent starts with an empty target directory.
Before the next source, only `nazo-state` and `nazo-state-server` release artifacts
are removed; dependency artifacts remain. No two source builds overlap.

Each arm makes one Cargo request for the default service library and executable:

```text
cargo build --release --locked --verbose --jobs 2 \
  --message-format=json-render-diagnostics [recorded profile --config arguments] \
  -p nazo-state-server --lib --bin nazo-state-server
```

The actual JSON must contain the full service features
`default,sentinel,vector,timeseries,probabilistic`, and core's full service union
`fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`.
All actual dependency features are retained, not inferred from a label. The
three drivers use this **same invocation's** unique `nazo_state` and
`nazo_state_server` rlibs. There is no preliminary partial Native build.
Native links the full core union, commands links that union and the service,
and wire uses its independent `wire_only` cfg. Its identical ELF hash is checked
across arms, then one parent wire binary is used for every TCP observation.

The actual core/service rustc commands must show O3/CGU128. `rustup which rustc`
resolves the real compiler ELF, whose path/hash/size are recorded; Cargo and
driver compilation use that exact compiler, not an unidentified rustup shim.
Cargo JSON, stderr,
all argv and compiler environment overrides are saved even on failure. Binaries
are copied out of mutable Cargo target files before changing source and rehashed
before/after measurement. Full ELF hashes, sizes, `.text` hashes and compressed
symbol lists are retained. Binaries remain in isolated paths for the job's life;
large ELF/rlib files are not uploaded. No subsequent process uses a removed rlib.

The existing `sync_group_recovery.rs` oracle is compiled directly once and run
against each already-built parent, neutral and view server: 48 isolated real TCP ACK/NZSYNC, same-key/
independent-key, eligible/out-of-range value, SIGKILL/reopen controls. Its actual
service artifact features are passed as Rust cfgs, and test list, source/binary
hashes and all output are recorded. This does not rebuild the service, prove
coalescing, or establish power-loss durability.

## Panel fixed before measurement

All cells use the existing checked `mixed50` schedule and final/reopen oracle.
Each cell has an explicit ID containing surface, mode and width. Sizes cannot
be accidentally merged under the old `(surface, mode, workload)` summary key.

| Surface | Memory | Write | Sync |
| --- | --- | --- | --- |
| commands | 32 B | 32 B | 32 B |
| request | 32 B | 4 KiB | 64 KiB |
| TCP, one client | 32 B | 4 KiB | 32 B |
| TCP, four clients | 32 B | 64 KiB | 32 B |

There are 12 cells when at least four logical CPUs are allowed, otherwise nine
with TCP4 excluded **before data collection**. Server/client masks are disjoint;
whole physical-core groups are separated where the exposed topology permits it.
Logical IDs, physical package/core/sibling topology, selected masks and this
limitation are recorded. Four clients may share fewer than four client cores.
The controller stays on the client mask during measurement. The connection
limit is `max(8, clients + 1, len(server_cpus))`, independently of affinity.

64 KiB cells use pipeline 1 and 16 keys per client. All others use pipeline 16
and 64 keys per client. TCP4 dimensions are explicitly set; old defaults cannot
substitute 1024 keys or 64-byte values. Every run targets **one second and at
least 1,000 batches per client**, with an eight-second driver ceiling and the
existing conservative WAL-derived batch cap. The TCP4 Write/64 KiB/P1 cell has a
preregistered **4 GiB WAL budget** because the bound charges a write to every
batch even though mixed50 alternates reads/writes; the default 1 GiB cap can end
this fast cell before its one-second target. Every other cell retains 1 GiB.
Actual free space must cover the selected budget plus 64 MiB before a persistent
run; insufficiency is an explicit failed stage, not permission to lower a floor.
Setup and four warmup batches
precede timing. Cap hits and time/sample shortfalls remain in raw rows.

`plan.json` contains the entire deterministic schedule before any sampling.
Within every cell, four blocks have two AB and two BA orders, with balanced
ABBA/BAAB placement and reproducible cell order. All arms run sequentially.

1. **AA:** two role names refer to the identical parent manifest and binaries.
2. **Parent → neutral:** evaluates the cumulative neutral relocations.
3. **Neutral → view:** evaluates the shared borrowed Engine implementation.

All three phases use the same panel. No cross-phase ratio multiplication is
reported as a directly measured parent → view result. No cross-machine absolute
comparison is made. Twelve cells yield 96 observations per phase, 288 total;
this is a targeted owner-risk panel, not a full Cartesian product or long soak.

## Preregistered interpretation

Every cell must retain all four pairs, correct replies/final state/reopen,
its requested time target and at least 1,000 observations for **each client**.
Fewer observations are insufficient, not a weaker passing test.

| AA metric | Maximum absolute paired-median displacement | Maximum displacement of any pair |
| --- | ---: | ---: |
| Throughput | 5% | 20% |
| CPU per command | 7.5% | 25% |
| Batch P99 | 15% | 35% |

Every RSS/PSS AA pair must be within `max(5%, 4 MiB)` of its actual baseline.
Peak RSS is separately reported and can include setup. If any required AA cell
fails these conditions, the entire study is `inconclusive-aa`, A/B sampling is
not started, and all AA observations remain. No drift is subtracted, tolerance
changed, or adverse row removed after seeing measurements.

A/B summaries retain all four ratios, both arm medians, paired medians and
direction counts. Throughput down more than 5%, CPU up more than 7.5%, batch P99
up more than 15%, or median RSS/PSS growth above `max(5%, 1 MiB)` creates a
**review alert**. These thresholds are descriptive and do not establish
statistical significance, an acceptable regression budget, or final acceptance.
Four pairs and one hosted runner cannot establish global Pareto optimality.
Passing AA does not automatically accept a candidate.

The runner has a 52-minute internal deadline inside a 60-minute Actions job.
It kills its own active build process group on timeout and preserves stage
receipts. Slow or incomplete panels are explicitly inconclusive; dimensions and
sample floors are not reduced to finish within budget. `always()` uploads compact
output after success, AA failure, partial measurement or build failure. The
remaining time is reserved for cleanup and upload rather than waiting for the
external job timeout.

## Evidence and accounting boundaries

For every successful or failed cell, the optional `run.py --retain-raw` path
keeps driver/server/reopen stdout and stderr, commands, relevant environment,
affinity, ready/measured/final output, raw histograms, CPU samples, wall time,
sample/time floors, WAL bounds, and final result. The archive encloses the whole
cell, including startup and reopen failures. Initial and reopened service logs
are separate. Storage payloads are not uploaded; their exact SHA-256, logical
length and allocated length are recorded before temporary storage is removed.

The histogram reports whole-batch closed-loop latency including reply checks,
not individual-command P99 or coordinated-omission-corrected arrival latency.
TCP4 pools the actual histograms. Native/commands/request CPU and memory include
the driver; TCP covers only the service. CPU uses Linux process clocks around
ready/measured, RSS/PSS is sampled before final verification, and peak RSS can
include startup/setup. WAL length is not physical device traffic. The final
data/oracle checks and raw hashing are outside the measured interval.

## Optional independent parent arm

`--extra-parent-arm clock=<complete-40-character-SHA>` adds a separately named
source with an upfront tree/ancestry check. It is built only after complete,
valid owner measurements, and only with at least 1,200 seconds remaining. It
uses the same measured path and contract, a separate identical-parent AA, and a
parent-versus-clock phase reusing frozen parent binaries. It never changes the
three owner source IDs or attributes clock effects to owner/view changes. It
must be an actual descendant of the parent and preserve the same full feature
contract. The workflow explicitly enables the clock arm at
`2b6909b6942e676e6f8538bd3007794dc4deb1fd`; its additional
build/time cost can make the optional arm inconclusive; completed owner results
remain separately recorded. The clock preset uses eight 32-byte cells: Native
Memory GET; commands Memory mixed50; request Memory GET; TCP Memory GET/P1;
TCP4 Memory GET; TCP4 Sync mixed50; commands Write mixed50; request Sync mixed50.
All other pipelines are 16 and each client has 64 keys. The two TCP4 cells are
excluded upfront when fewer than four allowed logical CPUs exist. Embedded
cells use one connection and do not establish a shared-runtime concurrency gain.
Other explicitly named extras use the owner panel. The 48-case recovery oracle is
also run against its already-built server.

## Infrastructure validation

```sh
python3 -m unittest discover -s research/pr158-session-a/owner-study-20261211 -p test_study.py
```

These checks exercise scheduling, conservative AA decisions and evidence retention
using temporary files, synthetic observations, a tiny Python process-group
cleanup probe and mocked client failures. They do not compile Nazo,
start a service or provide product/performance evidence. Any remote result must
be reviewed under its own exact source, toolchain and binary identity.

## First execution and parser correction

Run `48768248956` completed the real parent Cargo build successfully in
380.140 seconds. Before compiling a driver, the next identity check rejected
the colored verbose log: Cargo inserted an ANSI reset between `Running` and
the command, so the parser found no first-party command lines. No oracle,
neutral/view/clock build or performance sample ran. The 70-file original
artifact is retained unchanged in `first-run.zip`, with its GitHub identity and
SHA256 in `first-run-receipt.json`.

The parser now removes terminal color codes only from its parsing view; raw
stderr is still retained. The same three-command O3/CGU128 evidence requirement
remains in force. A real-log regression check accepts the recorded commands and
rejects a wrong CGU, wrong optimization level, missing command or duplicate
command. Future Cargo logs explicitly request no color. No measured source,
profile, schedule, sample floor or interpretation threshold changes.

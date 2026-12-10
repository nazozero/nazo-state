# PR #158 performance regression experiment

This is a reproducible successor to the 2026-12-10 `08721678` comparison. It
preserves the original per-response and final-state oracles, alternating-value
GET/SET schedule, reset-and-push LPUSH workload, and bounded queue workloads.
It adds explicit build identities, sufficient-sample reporting, PSS, parameterized
storage/CPU paths, a shared wire driver, four clients, and limited sensitivity
controls. It does not modify the service, global allocator, persistence mode, or
feature semantics.

## Build two immutable revisions

Use Rust 1.100.0, Linux, and the same toolchain for both roles. `CARGO_HOME` may
point to a populated offline dependency cache. Put output and target directories
outside the measured repository. Do not compile or run other benchmarks while
sampling. Set CPU masks to match the host; the defaults choose separate physical
cores if eight are available.

```sh
python3 tools/redis_compat/pr158_performance/build.py \
  --repo /absolute/main-checkout --output /absolute/main-build \
  --target-dir /absolute/main-target
python3 tools/redis_compat/pr158_performance/build.py \
  --repo /absolute/candidate-checkout --output /absolute/candidate-build \
  --target-dir /absolute/candidate-target
```

The default uses the checked-in release profile, including ThinLTO and one
codegen unit when configured by the repository. The script removes inherited
release-profile and rustc flag overrides for this mode. It records the SHA,
HEAD tree, dirty-patch hash, untracked file hashes, toolchain, exact commands,
Cargo artifact feature sets, wrapper hash, and final binary SHA-256 hashes.
Source changes during compilation fail the build. Before compiling a source
revision, the script removes only the core/server package artifacts with
`cargo clean --release -p nazo-state -p nazo-state-server`. This prevents Cargo's
mtime freshness check from accepting another worktree's first-party artifacts.
Third-party dependency artifacts are retained. The target directory is locked
against another invocation of this script; no other Cargo process may use that
target directory during the build. A dirty candidate requires
`--allow-dirty`; `source.patch` and the manifest identify what was actually built.
Only a successful complete build produces `manifest.json`.

`--profile ci-release` reproduces the repository's release-correctness CI build:
the checked-in ThinLTO/debug/core settings, with only the server package changed
to 128 codegen units. It uses no rustc wrapper. The package override is recorded
in the manifest and every Cargo command. Compare it only with another
`ci-release` arm; it does not establish performance for the default single-unit
server build.

`--profile bounded` reproduces the earlier resource-bounded research contract:
O3, no LTO/debug information, core CGU 128, server CGU 256, and the same server
MIR/backend wrapper on both sides. It is **not** the default release build.
Use it to iterate when the default compiler needs more memory, and retain its
separate identity. A result under this profile cannot establish default-release
performance. It must not be compared to a release-profile arm.

The Native library is compiled separately with `fixed-clock` (which includes
persistence), so enabling the server's optional features does not silently change
that surface. The manifest retains Cargo's actual per-artifact feature list.
The wire driver has no Nazo dependency and is used unchanged for all TCP arms.

Use `--native-only` to build only the Native library and driver. This supports
an independent main/previous-PR/candidate comparison with the checked-in release
profile while the service build is being investigated. It omits both the server
and wire driver, and cannot be combined with `--embedded-commands`. The manifest's
`available_surfaces` records `['native']`; pass `--surfaces native` to `run.py`.
Build all compared revisions with the same driver source, profile and feature
contract. Omitting this option preserves the complete build above.

The new driver has more controls than the historical driver. Rebuild it for
**both** revisions. Do not combine new-driver rows with the old absolute results.

## Core regression panel

```sh
python3 tools/redis_compat/pr158_performance/run.py \
  --role main=/absolute/main-build/manifest.json \
  --role candidate=/absolute/candidate-build/manifest.json \
  --output /absolute/results/core --storage /absolute/ext4-test-data \
  --server-cpus 0-3 --client-cpus 4-7 --blocks 3
```

This starts each service independently, randomizes paired role order within each
block, checks every response, checks the final state, and reopens persistent
stores. It compares ordinary native WAL contracts; it does not enable Redis AOF.
TCP clients use disjoint CPU masks from the service. Native runs use the service
CPU mask. The manifest, filesystem, affinity, seed, actual per-client sample
counts, and all raw results are recorded.

The default 32 cells are:

| Surface | Workloads | Persistence |
|---|---|---|
| Native and one TCP client | LPUSH batch, mixed20, mixed50, queue8 | Memory, Write, per-command Sync |
| Native and one TCP client | queue8192 | Memory |
| Four TCP clients | mixed20, mixed50 | Memory, Write-group, Sync-group |

- LPUSH: one DEL followed by 32 LPUSH calls, each adding 32 values. Reset costs
  are included; throughput counts the 32 LPUSH calls. A batch carries 33 wire
  commands. Each batch ends at 1,024 list elements.
- Mixed: 16 GET/SET commands per batch, 64 active keys and 32-byte values by
  default. Writes rotate across keys and change the stored value. Four-client
  cells use 1,024 private keys per client and 64-byte values, matching the earlier
  concurrency control.
- Queue: 32 pairs of one-element LPUSH/RPOP, keeping length 8 or 8,192. All
  returned bytes and the complete final list are checked.
- Setup, four warm-up batches, and final/reopen checks are outside the timed
  interval. Inputs and expected replies are prepared before timing.

The target is one second **and** at least 1,000 batches per client. A 15-second
hard duration and a conservative WAL budget prevent an unbounded experiment.
Both `minimum_batches_met` and `time_target_met` are recorded. Do not silently
drop runs that hit a limit. At least 1,000 observations is a reporting prerequisite,
not a claim that the 99th percentile has high statistical precision.

The persistent LPUSH cap is derived from a conservative whole-value WAL bound
for the old engine. It is not based on the candidate's smaller patch records.
This avoids filling the disk while giving Write more samples than the historical
256-batch cap. A fast candidate can hit this cap before the requested duration;
that limitation remains visible. Increase `--max-wal-mib` only with enough free
disk space, or use more independent paired blocks. The same cap applies to both
arms. `wal_file_bytes` is logical WAL length; it is not physical device traffic.
`storage_bytes` additionally includes temporary driver histograms and logs.

For the exact original 18-cell scope:

```sh
python3 tools/redis_compat/pr158_performance/run.py \
  --role main=/absolute/main-build/manifest.json \
  --role candidate=/absolute/candidate-build/manifest.json \
  --output /absolute/results/original18 --storage /absolute/ext4-test-data \
  --surfaces native tcp --workloads push mixed20 mixed50 --blocks 3
```

## Targeted additional controls

Use the same `--role`, `--storage`, and fresh `--output` options with each command.
Keep these separate from the core panel instead of building an unrestricted
cross product.

| Concrete risk | Additional arguments |
|---|---|
| Single-verb vs alternating dispatch | `--surfaces native tcp --modes memory --workloads get set mixed50 nx_fail hash50` |
| Long ASCII keys trigger metadata work | `--surfaces tcp --modes memory --workloads mixed50 nx_fail --key-bytes 4096` |
| 4 KiB copying and condition failure | `--surfaces native tcp --modes memory write --workloads set nx_fail hash50 --value-bytes 4096` |
| Large scalar lifecycle | `--surfaces native tcp --modes memory --workloads get set nx_fail --value-bytes 524288 --keys 16 --pipeline 1` |
| Resident million-key memory/layout | `--surfaces native tcp --modes memory --workloads mixed50 nx_fail --resident-keys 1048576` |
| Shared readable keys with four clients | `--surfaces tcp4 --modes memory --workloads get --shared-reads` |

`hash50` alternates HSET/HGET on a pre-existing field and validates HSET's added
count as well as returned bytes. `nx_fail` prepopulates every target and validates
SET NX failure plus the unchanged final value. Pure SET alternates values, so
same-value elision cannot inflate it.

`--resident-keys` streams extra setup and readback without retaining a million
request frames. It measures a hot active subset in a larger resident store; it is
**not** a uniform million-key access distribution. This control is restricted to
Memory scalar workloads. `--key-bytes` is a minimum key width; the client/key
identity can make the actual key longer.

Large input buffers and the histogram belong to the embedded driver and are
included in its RSS/PSS. Compare the same surface and workload across revisions;
do not treat embedded-vs-TCP process memory as the same accounting boundary.
Shared-read setup is safe because every client writes the same initial bytes
before all clients pass the ready barrier. Concurrent shared-key mutation needs
a different linearizability oracle and is not represented by this control.

## Embedded command API

Main `6b95449d` has no EmbeddedCommands. Compare the original PR head with the
candidate for this surface; compare main through the common Native and TCP APIs.
Pass `--embedded-commands` to `build.py` for revisions containing that API.
Its separate Cargo artifact list records the server feature union.

```sh
python3 tools/redis_compat/pr158_performance/run.py \
  --role original=/absolute/pr-original-build/manifest.json \
  --role candidate=/absolute/candidate-build/manifest.json \
  --output /absolute/results/embedded-command --storage /absolute/ext4-test-data \
  --surfaces commands request --workloads mixed50 nx_fail hash50 push
```

`commands` calls `EmbeddedConnection::command`; `request` uses individually
prebuilt RESP request frames. Both compare every returned response. Arguments
are copied to stable driver storage before timing, and the argv reference array
uses a bounded stack array during each call; there is no timed driver heap
allocation for argv. The APIs allocate their own replies as their public contract
requires. The driver does not count frame preparation as storage execution.

## Read the results

`runs.jsonl` retains every pair and each client's observed samples. `summary.json`
and `paired.csv` report separate arm medians **and** the median of per-block
candidate/baseline ratios. The reported percentage is always the latter. They
also retain each ratio and the number of improved pairs; adverse evidence is not
removed. Recreate the summaries with:

```sh
python3 tools/redis_compat/pr158_performance/summary.py /absolute/results/core
```

P99 is nearest-rank latency of the **complete batch**, including response
verification. The fixed histogram has less than 0.1% quantization error. It is
not a single-command P99 and it does not correct coordinated omission: this is
a closed-loop service-capacity experiment, not a fixed-arrival-rate latency
claim. The four-client P99 combines the actual histograms, not four percentiles.

CPU uses Linux process CPU clocks around the ready/measured barriers, excluding
setup and final verification. Native and EmbeddedCommands include the driver;
TCP includes the service only. RSS/PSS are sampled at the end of timing, before
final verification. Peak RSS can include startup/setup. The histogram itself is
512 KiB per driver, touched before the initial measurement barrier.

Persistent TCP verification kills and restarts the service after all replies and
final-state checks. Native/EmbeddedCommands verification reopens after normal
driver exit. Neither establishes sudden-power-loss correctness; reuse the
repository's explicit WAL fault/publication tests for that guarantee. The
experiment does not establish long-term stability, exhaustive compatibility,
Windows/macOS performance, or global Pareto optimality by itself.

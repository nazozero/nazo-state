# Exact current-head normal service build, revision 1

## Purpose and source boundary

This is an artifact-only build helper for product commit
`7b434a55b2d6718453ed5857234efed7c9eda8cb`, tree
`a3c943e2e5a95b24196718f14f611f824f8caddf`.
It rejects every other product head/tree and dirty or subsequently changed source.
It makes one normal Cargo invocation for the full service library and server
binary, then links unchanged ordinary and Lua drivers against that exact normal
library closure. It does not edit the product, run tests, start a server, or run a
workload. This packet has only been inspected statically; all actual build and
execution results remain pending.

The predecessor is the restored and separately reviewed
`lua-workload-reconstruction-r4-reset2-r1` bundle. Only `PLAN.md`, `build.py`, and
`common.py` differ. The eleven other members of its fourteen-file source set are
byte-identical, including all Rust/script/workload code. The helper retains the
existing Rust driver protocol version; its new build identity is
`single-normal-cargo-current-7b434-r1`.

## The exact full-service closure

The source Cargo files define these sorted first-party normal artifact features:

| Producer | Required actual Cargo features |
| --- | --- |
| `nazo_state_server` | cluster, default, json, lua, probabilistic, replication, search, sentinel, timeseries, vector |
| `nazo_state` | fixed-clock, json, key-watch, persistence, probabilistic, replication, search, timeseries, vector |

The service depends on Native with `default-features = false`; the core has no
`default` marker in this build. This is the actual service feature union, not a
standalone Native `--all-features` or Native-default diagnostic. Cargo artifacts,
not a source inference alone, must prove these arrays during the actual build.

The reader accepts only this exact current source and this exact helper source
set. It does not normalize away Lua, Cluster, Replication, Search or any other
feature marker. Every dependency target/profile/feature variant and its
multiplicity remains in the comparison contract. The previous R3/R4 whitelist
for older product sources is deliberately absent. Reusing an older reference
requires its own reader/manifest and an explicit comparison boundary.

## Compiler and build contract

The helper checks the actual rustc version contains compiler commit
`0ef1bc386059596dada8fb65b50425aab2ea637a` (Rust 1.100).
The exact source release profile is `debug = 1`, `lto = "thin"`,
`codegen-units = 1`. The one normal invocation is:

```text
cargo build --release --offline --locked --message-format=json-render-diagnostics
  -p nazo-state-server --lib --bin nazo-state-server
  --config profile.release.package.nazo-state-server.codegen-units=128
```

The service CGU128 override is explicit. Core and other ordinary packages retain
the checked-in CGU1 profile. This is not a measurement of the default service
CGU1 publication build cost. No `target-cpu`, instruction-set specialization,
profile relaxation, LTO relaxation, or test-library substitution is introduced.
Driver links retain O3, ThinLTO, debug1, CGU1, edition2024.

All repository-local packages found in actual locked Cargo metadata are cleaned
before the one normal build. Every resulting local artifact must report
`fresh = false`. Registry cache reuse remains allowed and recorded. The helper
checks source paths, normal/non-test profiles, selected library/bin cardinality,
features, server provenance, and source cleanliness. It captures every normal
`.rlib`/`.so` path with SHA256 and size before linking and rechecks the whole
closure before and after each driver link. Distinct dependency variants are not
collapsed by a coarse producer key.

## Frozen inputs and outputs

`--frozen-harness` must point to the restored original performance harness. All
five files in `frozen-originals.json` must match, including original driver SHA256
`3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6`.
The current product's tools directory must not be presumed equivalent.

The unchanged Lua driver SHA256 is
`9ec8f36dd7d9a2afc2b126ee5a8bb0745189a5ec392c2033f5c82e7afbb93f66`.
Its scripts and cases remain unchanged. Five direct driver links are made:

| Output | Driver source and dependency |
| --- | --- |
| control-native-driver | original ordinary driver; exact normal Native rlib |
| control-wire-driver | original ordinary driver; wire-only client |
| control-commands-driver | original ordinary driver; exact normal Native/service rlibs |
| wire-driver | unchanged Lua driver; wire-only client |
| commands-driver | unchanged Lua driver; exact normal Native/service rlibs |

`server` is a verified copy of the actual Cargo server executable.
`normal-build.json` preserves the normal closure and actual compiler/Cargo data;
`controls-manifest.json` describes the ordinary Native/TCP/TCP4/Commands/request
artifacts; `manifest.json` describes Lua artifacts; `preclean.json`,
`execution.json`, and all actual stdout/stderr streams preserve provenance and
failures. A failure cannot turn an incomplete build into an accepted bundle.

An example root-controlled invocation after dependency preparation is:

```text
python3 recovery/current-service-build-r1/build.py
  --repo /path/to/exact-current-product
  --target-dir /path/to/owned-normal-target
  --output /path/to/fresh-build-evidence
  --frozen-harness /path/to/restored-original-pr158-performance
  --jobs 1 --timeout 3600
```

The target and evidence paths must be outside the product source and disjoint
from each other. The target lock is retained. Optional `--compile-cpus` changes
only scheduling and is recorded. Compiler environment sanitization is inherited
from R4. The caller prepares the exact toolchain/dependencies; this packet does
not acquire credentials, download arbitrary product code, or install packages.

## Owned processes and artifact collection

Each actual stage has its own process group, is recorded before spawn, and is
waited. The small safety delta to R4 never signals an already-reaped leader's old
PID/group number. Only an unreaped owned child may receive the cleanup signal;
after wait the helper only checks group absence. Unknown quiescence fails the
stage and stops all subsequent artifact hashing/copying. The absence helpers are
byte-identical to the reviewed bootstrap CI R2 supervisor.

The outer CI artifact wrapper must account for these nested stage groups. If the
helper is forcibly killed or any stage has unknown PID/wait/quiescence state, it
must retain only its top-level failure receipt, not hash/tar possibly active
build outputs. A successful compile followed by a validation failure remains a
failure with its original logs. This packet does not claim adversarial PID
namespace guarantees or global host quiescence.

## Measurement and reuse boundaries

The copied `run.py` is retained only to preserve the existing fourteen-file
source identity. Its inherited server launcher has the old connection-budget
limitation. **Do not use that runner to launch current TCP measurements.** Use a
separately versioned, reviewed measurement adapter with explicit
`max(client_count + 1, len(server_cpus))` connection limit and full exit/cleanup
records. The existing `unified-measure-r1` ordinary adapter is such a distinct
source artifact; any new Lua adapter must recognize this new exact build schema
without weakening its identity/feature checks.

Current source confirms that the positional second server argument is
`CONNECTION_LIMIT`, not worker count. Admission independently chooses
`min(available_parallelism, limit)` workers. Four measured clients plus a
readiness connection require the explicit budget; CPU masks and concurrency
must not be silently changed to manufacture success.

Main commit `6b95449d493b72690265a5ec23ec0c7dcad1bf8e` has no matching Lua or
EmbeddedCommands capability. A previously verified main ordinary artifact can
be reused only with its original source/build/host/path provenance explicitly
retained. Such reuse is not a fresh same-path source-only contrast. Main has no
invented Lua comparison. This current build does not inherit any ff77-era
performance, old rejected candidates, or lost raw results.

Future runs must retain actual raw histograms and process samples, use matched
Memory/Write/Sync acknowledgment contracts, preserve all negative controls and
adverse results, and describe P99 as batch latency. None of those runs, or any
performance acceptance, has occurred as part of preparing this source packet.

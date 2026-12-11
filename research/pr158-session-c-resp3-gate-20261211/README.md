# Session C: RESP3 correctness and allocation gate

This is an exact-source mechanism gate, not a TCP or performance experiment.
Product is `3226f1cd42d45da09893312179d9f5096c01143a`, tree
`34deb721fd539a0c54bb236e97d85bad09725465`; parent is
`3207c15d75d926846fde6d3e368d4de81a4dca3d`, tree
`c91a238e945668baa3a291efc6ee47609bcacc4b`.
The research checkout may differ from the product only in this research directory
and its dedicated workflow. It is not added to PR #158's integration branch.

## Frozen source and scope

`frozen-cross-v2/` preserves the five complete candidate product modules, the
complete original parent codec, complete cross-source tests, allocation probe,
analyzer and harness, byte for byte from the reviewed local cross-v2 preparation.
The inherited JSON manifests are provenance only; their old absolute paths and
old core build are not runtime inputs. `frozen-manifest.json` fixes every byte.

At runtime the five actual checkout modules must equal those snapshots. The
four unchanged shared modules also must equal their complete parent sources.
The original codec comes from `git show` of the fixed parent and must match its
frozen snapshot. Compiled modules and the entire tracked product input set are
hashed before and after execution. No public helper is stubbed or extracted.

## Build and execution

A single isolated `ubuntu-24.04` runner has a 20-minute job timeout. The runner
itself has a 960-second budget, with a 720-second core build cap, leaving room
for setup and artifact upload. Timeouts fail; no test, case or ledger row is
shortened or removed. Each command has its own argv, timestamps, exit status,
stdout and stderr receipts. Failed and incomplete outputs remain uploaded.

The real `nazo-state` core is freshly built using Cargo 1.100.0, `--locked --lib
--no-default-features`, and precisely fixed-clock/json/key-watch/persistence/
probabilistic/search/timeseries/vector. Core uses dev O0/debug0/LTO-off/CGU128,
debug assertions on, no incremental compilation, two jobs and a new target
directory. The actual Cargo JSON feature list and profile are checked. The full
observed Cargo artifact list and dependency file hashes are retained. This core
profile differs from the historical local O3 core; no performance comparison is
made between them.

Dependency locations come only from actual Cargo `compiler-artifact.filenames`.
Every rlib/rmeta/shared/static library must be inside the newly created target
directory. Those files are copied into a private frozen dependency directory;
equal filenames are permitted only for identical bytes, otherwise the gate
fails. Rustc receives that directory through its recorded `-L dependency`, while
`--extern nazo_state` names the exact Cargo-reported core rlib. Both original and
frozen files are hashed before and after. No `debug/deps` layout is inferred;
the observed Cargo 1.100 per-crate `build/.../out` layout is supported.

The first unexecuted runner draft inferred a dependency directory and was rejected
in static review. Its exact bytes and the review are retained in `preflight/`;
that harness issue is not a product result.

The complete module cross-source harness uses O0/debug0/LTO-off/CGU128 and the
real freshly built core rlib. All listed tests execute individually with
`--exact --test-threads=1 --nocapture`, including all five required cross-source
tests and the complete candidate, parent codec, ordinary parser and inline tests.
The product's separate full CI remains the gate for the complete service.

The separate probe uses O3/debug0/LTO-off/CGU128 with the same real O0 core. Its
allocator is confined to that executable, not the product or module tests.
The original 22 cases, including all three larger payload cases, execute with
both full input and prefix-fed input, both arms and all three lifetime stages:
264 ledger rows and 44 paired paths. The unchanged analyzer checks byte balances,
outputs, errors, argument hashes, release-to-zero and every declared row.

Any positive candidate peak requested-layout-byte delta is kept as a
`completed_counterexample`, with exit status 2. An absence of positive deltas
produces `completed_mechanism_gate`, not adoption. Correctness/ledger failure is
separate. Peak is live requested layout bytes, not RSS, allocator usable sizes
or internal overlap during realloc. Ordinary GET is only an API-call control:
ordinary service GET does not enter this fallback.

Artifacts contain complete source snapshots, all commands and raw observations,
core/dependency/binary hashes and identities. Actual ELF, rlib and dependency
bytes live in a separate work directory and are excluded from upload. The
downloaded artifact cannot independently rehash those excluded binary bytes.
The gate does not compile Connection, run a service, change topology, or measure
throughput, P99, CPU or service memory.

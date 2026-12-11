# Session F: independent UPDATE CI review

The published UPDATE candidate passed CI run [48789728251](https://github.com/nazozero/nazo-state/actions/runs/48789728251). The independent review reads the actual completed job logs and archived source blobs; it does not compile or run the database locally.

## Identity

| Item | Value |
| --- | --- |
| Branch | `research/pr158-session-f-cluster-update-20261211` |
| Product commit | `23ccd1dd589059f5f020e56721539234f8448af0` |
| Product tree | `e31fa42bba84e1b2ccdf7e52014a44d02f0cd57b` |
| Sole parent | `4b416d3c74691510a3a2bec69d119de93d9d2979` |
| Trigger | push |
| Run created | 2026-12-11 13:12:28 UTC (21:12:28 Asia/Shanghai) |
| Final run update | 2026-12-11 13:25:32 UTC (21:25:32 Asia/Shanghai) |
| correctness job | `149999279615`, success |
| release-correctness job | `149999280095`, success |
| Frozen source check | 2,487 files, passed in both executed jobs |

`native-service` and `optimized-correctness` were skipped. They are excluded from the passing scope.

## Actual test and build scope

The workspace all-features run executes all ten declarations in `cluster::bus::update_tests` exactly once with `ok`. The complete server library summary is **174 passed, 0 failed, 1 ignored, 0 filtered** from 175 announced tests. The ignored case is `native_io::linux::ring::tests::readiness_rearm_cancel_and_slot_reuse`, which requires an io_uring-enabled Linux kernel. Six nested subprocess summaries with nonzero filtering are excluded from the whole-library count. `receipt.json` records the exact ten names and result line numbers in the retained log.

The completed correctness job includes:

- `cargo +1.100.0 fmt --all -- --check`.
- `cargo +1.100.0 clippy --workspace --all-targets --all-features --locked -- -D warnings`.
- Core tests with `--no-default-features`, core tests with `--features persistence`, and workspace tests with `--all-features`.
- Pure Rust dependency audit, disabled Sentinel/Vector/TimeSeries/Probabilistic controls, the combined reduced-capability boundary, and acceptance-tool checks.

The release job invokes `python3 tools/release_observe.py cargo +1.100.0 build --release --workspace --locked --config "$SERVICE_CGU"`, completes the optimized release profile, and records command return code 0. The unchanged source profile is `lto = "thin"`, `debug = 1`, and global `codegen-units = 1`. The logged server-package override is `codegen-units = 128`, with `CARGO_BUILD_JOBS=2` and `CARGO_INCREMENTAL=0`. No LTO or Rustflags override appears in that build step. This checks configuration and execution evidence; it makes no ELF-disassembly claim.

The release job also reports 27 Linux admission controls and successful existing pipeline, write-contract, directory-sync, and durable-batch gates. Its native `write_contract` and `owned_many_durable` executables are built by `cargo test --no-run` without `--release`; those native test executables use the debug profile. The ten new UPDATE cases are part of the dev/test workspace suite, not the release service executable.

## Portable replay

Requires Python 3.11 or newer and only its standard library. This command parses the retained evidence without Git, network access, Cargo, a service, or database execution:

```sh
python3 review.py --output portable-receipt.json
```

An optional read-only cross-check against any clone retaining the two commits also verifies archived bytes, tree and parent identities, the complete changed-file boundary, and the exact patch:

```sh
python3 review.py --repo /path/to/nazo-state --output receipt.json
```

`receipt.json` records the Git-backed review; `portable-receipt.json` records the archive-only review. Both retain the individual check names. `evidence-files.sha256` covers the packaged files and can be checked with `sha256sum -c evidence-files.sha256` from this directory.

## Retained evidence

- `correctness.log.xz` and `release-correctness.log.xz`: complete connector-decoded UTF-8 job logs compressed losslessly. Original timestamps, ANSI escapes, test output, and unrelated job output are retained. These are decoded job-log bytes rather than a GitHub ZIP archive.
- `log-hashes.json`: raw and XZ byte counts and SHA-256 hashes for both logs.
- `run.json` and `jobs.json`: final remote run and job responses.
- `source-blobs.json.xz`: base/head source, new tests, profile, workflow, release wrapper, source manifest, and original static checkpoint, with SHA-256 and Git blob identities.
- `source-review.json` and `source-delta.patch`: parent/tree boundary, complete changed-file list, archive identity, and exact product/test delta.
- `review.py`: independent read-only checker. Timestamps and ANSI sequences are removed only in its in-memory parsing; retained log bytes are unchanged.

The archived product static checkpoint truthfully states that it was not compiled or tested locally. This later CI receipt supplements that checkpoint without rewriting it.

## Limits

This candidate contains the final UPDATE successor/role correction and its controls. The independent admission/fencing transition change is absent, so this result does not validate a composition of the two changes. It establishes the exercised live role, reopened saved configuration, and configured upstream observations. It does not establish performance, full replication synchronization, every intermediate-save crash window, or unrestricted cluster-wide consistency. No local database test, fault reproduction, service, compilation, or performance execution was used for this review.

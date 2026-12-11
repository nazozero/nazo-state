# Session B skip-many product CI audit

Actual audit clock: 2026-12-11T20:30:23+08:00 (Asia/Shanghai). The exact UTC tool response is retained in `clock-audit.json`.

## Outcome and source identity

Run [48780696552](https://github.com/nazozero/nazo-state/actions/runs/48780696552) completed successfully for commit `48e830519de85b59f5e3f1c3fbb5b8ba4ba84441`, tree `73387b64dc93229beae9a8b949a0db06d509388b`, attempt 1, event `push`. Run updated/completed at 2026-12-11 20:27:09 Asia/Shanghai.

The first status check at 20:27:07 observed correctness in final checkout cleanup and release-correctness already complete. After saving and checking the completed release log, one further status check at 20:28:03 confirmed the run completed. There was no polling loop. Both observations are retained.

| Job | Actual ID | Result | Evidence |
|---|---:|---|---|
| correctness | 149968019195 | completed / success | 21 successful steps, complete raw log |
| release-correctness | 149968018949 | completed / success | 15 successful steps, complete raw log |
| optimized-correctness | 149968021507 | skipped | Not counted as passed |
| native-service | 149968021771 | skipped | Not counted as passed |

## Actual correctness execution

The raw log and final job metadata agree on source-manifest verification, the declared pure-Rust dependency target audit, fmt, workspace/all-targets/all-features clippy with `-D warnings`, the three test configurations, five reduced capability groups, and acceptance-tool checks. No GitHub error annotation or failing Rust test-result record was found.

| Configuration | Pass total from result lines | Ignored total | Filtered total | Native list tests | Native sorted-set tests |
|---|---:|---:|---:|---:|---:|
| no-default-features | 169 | 0 | 0 | 10 | 6 |
| persistence | 282 | 8 | 0 | 12 | 7 |
| workspace all-features | 674 | 11 | 36 | 12 | 8 |

Totals sum emitted result lines and may include recursively invoked test processes; they are not a count of distinct tests. Ignored and filtered tests remain separate. Exact ignored test names, results and line positions are preserved in `audit.json` and `correctness-gates.json`.

All-features executes all four ring skip oracles, all three single-read boundary/error/callback/wrapped-payload oracles, list mutation/publication/recovery tests, sorted pop byte/order/complete-validation oracles, lifecycle/WATCH and durable-reopen checks. All 12 native list and 8 native sorted-set entries report `ok`. The tests themselves were inherited unchanged by the candidate; no direct skip_many mirror test was added.

Reduced capability pass totals are Sentinel 3, Vector 4, TimeSeries 3, Probabilistic 4, and combined reduced 14. Acceptance-tool result lines report 19 passed, 3 ignored. The dependency audit is limited to its declared targets; its own WASI limitation is retained and must not be converted into a universal all-platform claim.

## Actual release and fault execution

The build emits `release-observe command-returncode=0 shell-status=0` and `Finished `release` profile [optimized + debuginfo] target(s) in 6m 11s`. Exact-ref Cargo.toml declares ThinLTO, debug=1 and default codegen-units=1; the logged command overrides server-package codegen-units to 128. The source manifest and workflow copies are retained.

- 27 Linux admission controls pass.
- Ordered pipeline checks execute Sync/Write success paths, POST_EIO/CUT prefixes, compact PERSIST prefixes, and read-before-sync publication while dependent NX/writer wait.
- 21 named Write-contract fault cases explicitly report passed.
- All five service modes report passed; the durable modes reopen. The Write sync-fault record confirms publication before failure, suppressed pipeline suffix and a frozen other connection.
- Directory-sync failure/retry returns passed=true and error=null.
- Twelve bounded durable put/delete fault cases retain before/after byte-length, SHA256, complete-frame and tail-byte observations.

The Write-contract and owned-many helper executables are compiled by `cargo test` without `--release`; those helpers are not release-profile tests. Admission, ordered-pipeline and service-contract checks use the release server. The skipped optimized-correctness job means this evidence is not a full optimized workspace test pass. These are correctness and fault checks, not a throughput/P99/RSS study or a power-loss experiment.

## Raw log completeness

| Raw log | UTF-8 bytes | Lines | SHA256 |
|---|---:|---:|---|
| `skip-batch-48780696552-correctness-149968019195.log` | 366579 | 4439 | `09766b031660e1521df5712016953d41335ee16eea50883e25b909c9f3546f5f` |
| `skip-batch-48780696552-release-correctness-149968018949.log` | 144628 | 953 | `e6892a77ce50ec0f967979bc3af34b38fd7fcde87d06003c2845f0302d802347` |

Both logs are complete decoded UTF-8 strings supplied by the job-log connector, not original HTTP response byte streams. They were stored before any display. Saved UTF-16 lengths and LF/CR counts match the acquired strings, both contain post-job cleanup, and no provider truncation marker was found. The raw log bodies were not displayed through a limited terminal buffer, so no truncated displayed body was substituted for the evidence.

## Files and limits

`audit.json` is the detailed entry point; `acquisition.json` records sizes, digests and API source; `run-final.json` and `jobs-final.json` retain final identity/step metadata. Initial run/job observations and three actual clock observations are retained. `SHA256SUMS` covers every file in this directory except itself.

No local cargo, product execution or performance workload was run; no product or source manifest was modified; no push or comment was issued. This review confirms the completed remote CI evidence for this exact candidate tree and does not establish a performance improvement.

## Publication package and extraction

This publication directory contains exactly `README.md`, `evidence-index.json`, and `evidence.tar.xz`. The README above preserves the complete original audit explanation. The archive preserves all 16 original files byte for byte under `ci-skip-batch-v1/` and adds `SHA256-MANIFEST.json` at its root: 17 regular-file members, with no extra directory, symlink, or hardlink members.

Extract the archive into a separate review directory:

```sh
mkdir -p extracted
tar -xJf evidence.tar.xz -C extracted
```

Read `extracted/ci-skip-batch-v1/SUMMARY.md` and `extracted/ci-skip-batch-v1/audit.json`. The original checksum file can be verified from its own directory:

```sh
cd extracted/ci-skip-batch-v1
sha256sum -c SHA256SUMS
```

`extracted/SHA256-MANIFEST.json` binds all 16 source members, including the original `SHA256SUMS`, by byte length, SHA256, and Git SHA1 blob identity. The external `evidence-index.json` binds this manifest and the complete archive, and records the exact run, commit, tree, actual job IDs and skipped-job status.

The raw job logs are decoded UTF-8 strings supplied by the GitHub connector, not original HTTP response byte streams. Ignored and filtered tests remain separate from passes. `optimized-correctness` and `native-service` remain skipped. The Write-contract and owned-many helper binaries use `cargo test` without `--release`; the release server checks do not establish a full optimized workspace test pass.

Packaging uses a streaming USTAR/XZ pipeline, XZ preset 4 with CRC64, and process nice level 19. All 17 members were streamed back read-only and checked by byte length and SHA256, without extracting or modifying source files. Packaging did not fetch CI again, compile, run product tests or benchmarks, change product/source manifests or evidence git worktrees, commit, push or comment. This package contains CI correctness evidence only and adds no performance conclusion.

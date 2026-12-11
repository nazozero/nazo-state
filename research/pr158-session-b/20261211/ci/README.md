# Session B product CI evidence audit

Recorded: 2026-12-11T19:43:37.284650+08:00. Read-only review of completed GitHub Actions jobs; no compilation, test or performance workload was launched for this audit.

## Outcome

The three requested correctness jobs and three release-correctness jobs have successful job/step metadata and matching raw execution evidence. TTL common and candidate each execute all three added public read oracles in each of the no-default-features, persistence and workspace-all-features invocations. Skip-inline predates those three shared tests and is not credited with running them.

The push-only `optimized-correctness` and `native-service` jobs are skipped on all three runs. They are not passes. Existing ignored tests are retained as ignored in `audit.json`.

## Exact run identity

| Role | Run | Commit | Tree | Correctness job | Release job |
|---|---:|---|---|---:|---:|
| ttl-common | 48769730995 | `9ee80777607ba48f176e9b6efa218a2a758fbed9` | `6b2a3b48ae625b79ca028c907ebabbf6a640fa4e` | 149930473681 | 149930473335 |
| ttl-candidate | 48769806696 | `6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf` | `e0bb422153085b7fe16f3daf103a7b6a64ab8051` | 149930724389 | 149930724742 |
| skip-inline | 48771335907 | `3da253a6f352051182f43bd6b0ebd0c2ad52830b` | `d811cc7dec0a89437407ce9816f756152e1d8d67` | 149935947566 | 149935947011 |

## Executed correctness evidence

Each run executed source-manifest validation, the pure-Rust dependency audit for its declared target matrix, fmt, clippy over workspace/all-targets/all-features with `-D warnings`, three Rust test configurations, the five reduced capability groups, and acceptance-tool checks. The raw dependency audit explicitly excludes validation of WASI; this receipt does not expand its platform scope.

| Role | No-default result-line pass total | Persistence result-line pass total | All-features result-line pass total | List unit tests in all-features | Sorted-set unit tests in all-features |
|---|---:|---:|---:|---:|---:|
| ttl-common | 172 | 285 | 677 | 12 | 8 |
| ttl-candidate | 172 | 285 | 677 | 12 | 8 |
| skip-inline | 169 | 282 | 674 | 12 | 8 |

These totals sum the emitted `test result` lines, including any recursively invoked test process. They are not distinct-test counts. Every observed result line reports zero failed. Persistence has 8 ignored and all-features has 11 ignored in this result-line accounting; they are not counted as passed. The reduced groups report Sentinel 3, Vector 4, TimeSeries 3, Probabilistic 4 and combined reduced 14 passes per run.

The three common TTL oracles are:

- `byte_memory::read_tests::empty_values_and_expired_reads_preserve_all_physical_layouts`
- `byte_memory::read_tests::live_deadline_before_missing_keeps_a_shared_snapshot`
- `byte_memory::read_tests::mixed_compact_and_heap_reads_reclaim_only_the_observed_key`

Each TTL oracle has 3 explicit `... ok` lines per TTL source tree, across the 3 configurations; 18 observed passes across both trees. List coverage includes all 4 ring skip validation/model oracles, 3 single-read boundary/error/callback oracles, ring mutation/publication/recovery tests; sorted-set coverage includes the original-pop byte/order/complete-validation oracles and lifecycle/WATCH/durable-reopen checks. Exact names and log line locations are in `audit.json`.

## Release build and fault gates

All 3 release logs record `release-observe command-returncode=0 shell-status=0`. Their exact-ref Cargo manifests declare ThinLTO and default codegen-units=1; the executed build overrides only the server package codegen-units to 128. This is a ThinLTO workspace build with that server override, not a claim that every optimized workspace test ran.

| Role | Admission controls | Explicit Write-contract fault cases | Bounded durable put/delete fault cases | Service contract modes |
|---|---:|---:|---:|---:|
| ttl-common | 27 | 21 | 12 | 5 |
| ttl-candidate | 27 | 21 | 12 | 5 |
| skip-inline | 27 | 21 | 12 | 5 |

Every run also contains ordered pipeline checks for Sync/Write success, POST_EIO/CUT prefixes, compact PERSIST prefixes and publication timing (read before sync while dependent NX/writer wait), plus a successful directory-sync failure/retry receipt. The five service-mode records all have `passed: true`; durable modes report reopen, and the Write sync-fault record confirms published-before-failure, suppressed pipeline suffix and another frozen connection.

The Write-contract and bounded-owned-many helper executables are built by `cargo test` without `--release`. The admission, ordered pipeline and service checks use the built release server. This distinction is retained in the audit and skipped optimized jobs are not promoted to passes.

## PR production-path overlap

`ff77e624151ad976ce7ef4440fe2a95b3e96c507` has one parent, `957537d372674d093e4de7215e989daa2dd28013`. Compare is ahead 1 / behind 0 and has a complete 18-file list. All four B production paths are unchanged:

- `src/byte_memory/read.rs`
- `src/native/list.rs`
- `src/native/list/ring.rs`
- `src/native/sorted_set.rs`

This establishes no file overlap from this PR increment with those four paths. It does not certify a later cherry-pick or perform integration testing.

## Retained evidence and completeness

All 6 decoded raw log bodies are saved (1,593,045 UTF-8 bytes), together with run metadata, job/step metadata, exact-ref manifests, PR commit/compare metadata, `acquisition.json` and `audit.json`.

The decoded log connector supplied full strings. Saved UTF-16 lengths, LF counts and CR counts match the acquired strings, and all logs include post-job cleanup; no provider truncation marker was detected. Some terminal display excerpts were truncated, but the saved raw logs were written from the complete strings before display. Original HTTP byte streams are outside the decoded-log connector interface.

`SHA256SUMS` covers every retained file other than itself.

## Publication package and extraction

This directory contains exactly three publication files: `README.md`, `evidence-index.json`, and `evidence.tar.xz`. This README preserves the audit summary above and adds only these packaging instructions. The archive retains all 22 original files byte for byte under `ci-final-b/`, including the original `SUMMARY.md`, and adds `SHA256-MANIFEST.json` at its root. The archive has 23 regular-file members and no extra directory, symlink, or hardlink members.

Extract beside these publication files and open the retained audit entry point:

```sh
mkdir -p extracted
tar -xJf evidence.tar.xz -C extracted
```

Read `extracted/ci-final-b/SUMMARY.md` and `extracted/ci-final-b/audit.json`. The original manifest can be checked from its extraction directory:

```sh
cd extracted/ci-final-b
sha256sum -c SHA256SUMS
```

`extracted/SHA256-MANIFEST.json` also binds all 22 original members, including the original `SHA256SUMS`, by byte length, SHA256, and Git SHA1 blob identity. `evidence-index.json` binds the archive, its member count, the six reviewed jobs and their three exact run/commit/tree identities. It records the skipped jobs separately.

The six logs are complete decoded UTF-8 strings returned by the GitHub job-log connector. They are not claimed to be the original HTTP response byte streams. Terminal display truncation does not affect the retained log bodies. This packaging step performs only archive-integrity verification; it does not fetch CI data again, run product tests, build, benchmark, or alter repository history.

Compression: streaming USTAR into XZ with preset 4 and CRC64, at process nice level 19. Archive headers use normalized metadata; the contents of every original evidence file remain unchanged.

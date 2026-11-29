# Recovery — round 7 R2, completed evidence and decisions

## Status and controlling objective

All declared experiments and evidence audits are complete. No benchmark is
running or queued. Continue only from a concrete remaining cost gap; do not
repeat Q6 or this round as unfinished work.

Under equivalent semantics, correctness and durability, the final project must
beat Kevy Embedded, Redis and Valkey on complete-path throughput, CPU, memory
and P95/P99/P99.9. This component/single-thread Store API package is not that
final comparison. Remove unnecessary work and structures first. No originality
or theoretical-unification requirement remains.

Branch: `research/34-minimum-storage-round7`; draft
[PR #47](https://github.com/nazozero/nazo-state/pull/47), based on Q6's branch.
No production changes or main merge are included.

## Fixed sources

| Role | Exact commit |
|---|---|
| Baseline/main | `306d40af3cbf2fa591ddc7735064078ce2000903` |
| Restored Q6 R3 | `dcd79a70eea2dbd3939fddb242e87d7d79342efc` |
| Inherited F final | `564a15be867ba8c7c8d2f621bf1d637641317dce` |
| Original measured source | `d8d6a885664d5447c167e8bba61d02aa0d710bfa` |
| Public byte-identical source | `1d5ba7a773ef1c4c690d31e2d2380175165bccb1` |

The last two commits share complete tree
`6aeb2e3571dfea22f5c47644bb9f7c50caebcc9b`. Authenticated publication through
the GitHub Git-data interface changed author/committer metadata and the commit
message terminal newline, without changing the source tree. Historical
measurement source SHAs were not relabeled. See `SOURCE_MAPPING.json`.

On a new public clone, restore the original exact Git object before audits:

```sh
git hash-object -t commit -w research/minimum-storage-round7/measurement/LOCAL_SOURCE_COMMIT.txt
```

The output must be `d8d6a885664d5447c167e8bba61d02aa0d710bfa`.
Its parent and tree already exist in the public history. Do not treat the
later data/report commit as the measured implementation.

## Accepted evidence

- `results/c1-storage-and-engine/`: 29 declared jobs, 403 serial balanced
  processes, 6,316 rows, 1,264 summary cells, 32,505,856 exact histogram samples
  including clock controls. All 806 stdout/stderr members are retained.
- `results/c2-logical-and-allocation/`: 31 independent count processes,
  311 rows, 62 stdout/stderr members. All lifetime counts balance.
- Four control tests / 140,000 differential operations, 17 Baseline-filter
  tests including 14 inherited semantic tests, model/census unit tests,
  strict all-target Clippy/fmt, 32 full-state timing-harness smokes and seven
  census smokes. Smoke times are not accepted performance observations.
- Actual ELF/DWARF review, independent C1 raw/trace/geometry/histogram/summary
  audit, C2 author review and separate non-author audit all passed.
- JSON whitespace was compacted without changing values; raw archives remain
  unchanged, and the final C1/C2 receipts bind the final JSON bytes.

Audit C1 without requiring the original transient ELF files:

```sh
python3 research/minimum-storage-round7/review/audit_results.py \
  research/minimum-storage-round7/results/c1-storage-and-engine \
  --output /tmp/nazo-q7-c1-reaudit.json
```

Adding `--binary-dir` verifies available original ELF bytes as well. The
recorded original binary SHA-256s remain in `measurement/BUILD.json` and each
manifest. A rebuild on a different toolchain/host is not presumed bit-identical.
Audit C2 with the same distinction between evidence and available original ELF:

```sh
python3 research/minimum-storage-round7/review/audit_census.py \
  --output /tmp/nazo-q7-c2-reaudit.json
```

Add `--binary /path/to/original/storage-census` to verify actual original ELF
bytes. The recorded acceptance receipt used that option. Without it, the
portable audit explicitly records `binary_verified: false` and still verifies
all source bindings, raw counters, allocation balances and mechanism counts.

## Decisions to preserve

1. Keep mature inline SwissTable/native ownership and Baseline's existing
   cached resident hash. Same-layout reuse deletes resident rehash work, but
   eight additional bytes per bucket and strong lean/direct controls remain
   relevant. No universal key-length threshold is established.
2. Do not adopt the six-predicate full-hash-filter patch as a default: long-key
   misses improve in these paired runs, while mixed writes, transactions and
   short-key P99.9 include regressions. Keep all adverse rounds.
3. Preserve Baseline's absent-only lazy insertion. Mature Entry can reserve
   before an occupied lookup; fewer API calls do not guarantee less work.
4. Ordinary non-Clone values need not have permanent stable addresses. Keep
   inline owners by default, but retain Box as a fair large-value control and
   charge its payload, allocations, dependency and lifecycle costs.
5. Reuse existing PreparedRead only for genuinely repeated stable queries.
   This round's prepared/ordinary phase order is confounded; no causal speedup
   factor or new global query cache is accepted.
6. Stop colored routes, implicit permutations and complex certificate
   maintenance. No new container, automatic strategy or unsafe locator is
   justified by this evidence.

Read `REPORT.zh_CN.md`, `HANDOFF_TO_F.md`, the final report/design reviews and
`FINAL_INTEGRITY.json`. F retains its own exact inherited conclusions; no forced
integration or production patch is handed off.

## Remaining boundary, not a running task

The host reports Xeon Platinum 8573C and 64B cache lines; CPU0 affinity is
logical affinity in a shared guest. #35 physical-isolation/PMU gate remains
open. Process CPU cost is not multicore CPU utilization at a fixed service
rate. Single-thread closed-loop API histograms include timer cost and are not
durable service-tail guarantees. No Kevy/Redis/Valkey acceptance is claimed.

A new hypothesis may examine measured capacity retention/growth, large native
movement, or F's sparse-TTL tradeoff. It must pay the entire lifecycle and
preserve concurrency/durability semantics. If a new run is justified, use exact
Rust 1.100.0 / Edition 2024, freeze its source first, use a new campaign name,
and preserve every result. Never overwrite or selectively replay accepted runs.

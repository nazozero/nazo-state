# Minimum necessary storage work — Q, round 7

Tracking issue: #34. Parent Q6 R3:
`dcd79a70eea2dbd3939fddb242e87d7d79342efc`.
Baseline/main: `306d40af3cbf2fa591ddc7735064078ce2000903`.
F's inherited final package: `564a15be867ba8c7c8d2f621bf1d637641317dce`.

The ultimate project goal is equivalent semantics, correctness and durability
with higher throughput, lower CPU and memory use, and more stable P95/P99/P99.9
than Kevy Embedded, Redis and Valkey. Originality, mathematical complexity and
unification are not acceptance criteria. Remove work and structures first.
This Q package studies specific storage costs; it does not claim that a bare
dictionary result establishes an end-to-end engine or durable-system win.

## Completed decisions

All 403 timing processes and 31 independent count processes are complete and
audited. Read [the Chinese report](REPORT.zh_CN.md), [the F handoff](HANDOFF_TO_F.md)
and [the recovery checkpoint](RESUME.md) before continuing. Keep mature inline
SwissTable, cached resident hashes and Baseline's lazy absent-only mutation.
The six-predicate full-hash-filter candidate is not adopted as a default:
conditional miss savings do not dominate mixed-write/transaction/tail results.
No new structure or production patch is justified by this evidence.

## Questions isolated by this round

1. Separate resident-hash reuse during rebuild from full-hash filtering and
   record footprint. Use the same HashTable API and identical cached layout.
2. Check mature fast hashing and the standard default hash algorithm. Previous
   synthetic hash timings cannot establish the universal long-key boundary.
3. Measure 50% and about 85% physical occupancy, new-key churn and capacity
   evolution; fixed live count is not fixed physical capacity.
4. Preserve Baseline's delayed structural work. HashTable::entry reserves before
   finding an occupied key, so it is not a free replacement for lazy mutation.
5. Test any candidate on unchanged complete Baseline operation semantics,
   including ordinary reads, updates, removal, transactions and real native
   ownership. Batch throughput, process CPU, OS memory and separately timed
   individual operations have distinct measurement contracts.

No colored arenas, implicit permutations, owner certificates, locator, new
allocator, new concurrent algorithm or new persistence protocol are introduced.
Root production source and previous research artifacts remain unchanged.

## Source layout

- `controls/`: direct HashMap, minimal HashTable, same-layout hash ablations and
  delayed-insertion control. Native values are inline and non-Clone.
- `baseline-filter/`: generated exact six-predicate delta against unmodified
  Baseline; no additional per-record state, locks or timing metadata.
- `harness/`: plain uninstrumented operation timing and complete engine traces.
- `census/`: separate logical and allocator counting, never used as timings.
- `measurement/`: declared serial balanced plans and exact source/ELF binding.
- `review/`: independent source, semantics and evidence review.

Use Rust 1.100.0 / Edition 2024. Preserve all accepted runs and reversals in
compact raw aggregates. Shared guest measurements are real observations, but
CPU pinning is not physical isolation and no PMU traffic is inferred. The
formal hardware gate in #35 remains applicable.

## Recovery

The current branch is `research/34-minimum-storage-round7`, based exactly on
Q6 R3. Q6's completed C1/C2 matrices are not pending work. See `RESUME.md` for
the latest measured source, run status and decisions. Do not merge main as
part of this research package.

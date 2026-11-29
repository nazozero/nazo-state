# C2 logical/allocation evidence review

## Scope and authorship

**Result: passed.** This review recomputed the formal C2 evidence from the
archived stdout bytes, without invoking the census executable, timing tools,
campaign runner, or smoke validator. The reviewer authored the census
instrumentation. This is a separate evidence recomputation with disclosed
author participation, not a non-author or external independent review.

Source: `d8d6a885664d5447c167e8bba61d02aa0d710bfa`.
Evidence: `results/c2-logical-and-allocation/`.
Exact derived numbers and artifact identities: `C2_CENSUS_REVIEW.json`.

## Integrity and complete-trace checks

- All **36** bound source files match both their current working-tree bytes and
  the fixed Git source objects. The existing ELF matches the manifest SHA-256:
  `f3c64f63f00e4f75b185d6186effae9c81882d677ccd880439ea25496d872970`.
- The raw archive matches
  `84c1164ab99143c6bd7cfa84bf887fae8def51e418b23b32ada25fbee7c38aab`.
  All **62** members match the per-run stdout/stderr hashes. Every process
  exited zero with empty stderr. Parsing the archived outputs reconstructs
  `observations.json` exactly, including contexts and ordering.
- Expanding the declared plan gives exactly **31 unique processes / 311
  observations**. There are no extra, missing, duplicate or reordered cases.
  Every phase's operation count, resident count, support flag and Key/Value
  object size agrees with the declared trace.
- Every snapshot satisfies `Hash calls == finish calls`, the exact hash-input
  byte and writer-call formulas, `allocated - freed == live`, and `peak >= live`.
  All cumulative counters except current live bytes are monotone. For every
  available sequential-table geometry snapshot, independently recomputed live
  requested bytes equal table allocation plus live Key/Value heap requests.
- Every final requested-live count is zero. Across all runs, **362,656 native
  values were created and destroyed**, and **322,259 allocations were matched
  by deallocations**. No run performed a realloc. Final creation counts equal
  the trace's expected `4n`, or `2n` for full-capacity replacements.
- Baseline and Baseline-filter report no reserve/shrink/capacity support. Their
  unavailable geometry is `null`; skipped phases are zero operations. Their
  allocation, requested-byte and native-lifetime counters match at every phase.

These allocation checks concern requests forwarded to System and owned
lifetimes. A deallocation does not prove that the allocator returned pages to
the operating system.

## 1. Resident hash reuse removes rehashing, not fresh-query hashing

The primary pair is `Cached<true,true>` versus `Cached<false,true>`: identical
record layout, stored field, full-hash filtering and table API. Eq counts,
capacities, table bytes, allocation counters, requested peaks and native
lifetimes match at **every phase**. Only the resident rehash callback differs.

For n=4,096, all three Key types produce these exact per-phase Hash calls:

| Phase | Reuse resident hash | Recompute resident hash |
|---|---:|---:|
| Build from empty | 4,096 | 11,260 |
| 4,096 hits | 4,096 | 4,096 |
| 4,096 misses | 4,096 | 4,096 |
| 2,048 delete/reinsert pairs | 4,096 | 4,096 |
| Reserve another 4,096 | 0 | 4,096 |
| Add 12,288 entries, reaching 16,384 | 12,288 | 26,624 |
| Delete to 512 entries | 15,872 | 15,872 |
| Shrink to fit | 0 | 512 |
| Clear remaining 512 | 512 | 512 |
| **Complete trace** | **45,056** | **71,164** |

Reusing the resident hash removes **26,108** resident hashes in this trace.
The corresponding avoided Hasher-interface input is **208,864 bytes** for u64,
**1,879,776 bytes** for 64B keys, and **6,892,512 bytes** for 256B keys. Byte-key
figures include their 8-byte length prefix. These are logical interface inputs,
not observed memory traffic or a measured CPU saving.

The ordinary-hit and ordinary-miss rows are decisive boundaries: a record's
cached hash does not eliminate hashing a fresh query. Prepared-query reuse is a
separate API/trace and is not measured by this census.

## 2. Full-hash filtering removes only false Key comparisons

The existing cached field is present on both sides. The prefilter changes no
record size. Exact per-phase Eq counts are:

| Key | Phase | Without full-hash filter | With full-hash filter |
|---|---|---:|---:|
| u64 | 4,096 hits | 4,118 | 4,096 |
| u64 | 4,096 misses | 268 | 0 |
| u64 | 2,048 delete/reinsert pairs | 2,183 | 2,048 |
| bytes64 | 4,096 hits | 4,116 | 4,096 |
| bytes64 | 4,096 misses | 250 | 0 |
| bytes64 | 2,048 delete/reinsert pairs | 2,214 | 2,048 |

For bytes64, build Eq calls are 387→0 and the later 12,288 insertions are
964→0. The filter preserves one exact Key comparison per real positive match.
It adds a full-hash check to each candidate; deleting 250 logical Eq calls over
4,096 misses does not by itself establish a throughput or latency improvement.

Complete-hash-collision cases preserve the opposite boundary. With 128 initial
keys, Direct, Cached-eq and Cached-filter have exactly the same Eq counts:

| Phase | Eq calls in each control |
|---|---:|
| Build 128 keys | 8,128 = 128×127/2 |
| Read all 128 keys | 8,256 = 128×129/2 |
| 128 misses | 16,384 = 128² |
| 64 delete/reinsert pairs | 10,976 |
| Insert keys 128 through 511 | 122,688 = 128 + … + 511 |

The first, second, third and fifth counts were independently checked against
these closed-form identities. A full-hash match remains a candidate filter;
it cannot replace exact Key identity.

## 3. Full-capacity hit replacement can trigger structural work

The fixed experiment has 56 live keys at nominal capacity 56. The first
replacement preserves all 56 keys and returns the correct previous value.

| Control | Capacity before → after | Hash calls for first replacement | Table requested bytes before → after |
|---|---:|---:|---:|
| Direct HashMap | 56 → 112 | 57 | 2,128 → 4,240 |
| Lean HashTable | 56 → 112 | 57 | 2,128 → 4,240 |
| Cached-eq | 56 → 112 | 1 | 2,640 → 5,264 |
| Cached-filter | 56 → 112 | 1 | 2,640 → 5,264 |
| Recompute-filter | 56 → 112 | 57 | 2,640 → 5,264 |
| Lazy cached | 56 → 56 | 1 | 2,640 → 2,640 |

All six perform one exact Key comparison for the replacement. Direct and Lean
pay one query hash plus 56 resident hashes. Cached variants still grow the
table even when they reuse resident hashes. Lazy performs only the incoming
64B Key allocation/deallocation, with no net live-byte increase. Eager controls
also allocate a new table and release the old one.

This confirms the corrected source interpretation: in the pinned hashbrown
version, Direct HashMap insertion is also eager at this boundary. It is not a
lazy-insertion control. The initial smoke validator's opposite assumption is
retained in `census/verification/INITIAL_FAILURE.md`. This is a concrete reason
to preserve Baseline's existing conditional mutation path; it is not a proof
that lazy insertion wins every absent-insertion or churn workload.

## 4. Allocation tradeoffs remain workload and representation dependent

For bytes64 keys and owned64 values, owner sizes are 24B and 32B, with 64B heap
storage owned by each. These owner sizes and contents match the timing harness;
this census nevertheless uses its own sequential trace.

The following are **live requested bytes**, excluding query/report buffers:

| State | Direct | Cached-filter | Baseline / Baseline-filter |
|---|---:|---:|---:|
| 4,096 live entries after build | 991,248 | 1,056,784 | 1,187,984 |
| 16,384 live entries after growth | 3,964,944 | 4,227,088 | 4,751,504 |
| Delete down to 512, before shrink | 1,933,328 | 2,195,472 | 2,719,888 |
| After requested shrink | 123,920 | 132,112 | 2,719,888 (unsupported) |
| After all entries removed, table retained | 58,384 | 66,576 | 2,654,352 |
| After store destruction | 0 | 0 | 0 |
| **Maximum over complete trace** | **4,636,832** | **5,030,048** | **5,816,608** |

The cached record's extra field costs 65,536 table bytes at the first live
population and 262,144 at the larger one. Its resident-hash savings must be
weighed against that footprint. Baseline's larger record and lack of a public
shrink operation are explicit contracts; the bare map difference does not
justify removing its TTL, lock or transaction semantics. Baseline-filter has
identical allocation counters, so its comparison filter adds no allocation or
retained-memory cost.

Large native values also keep Box as a necessary strong comparison. With u64
keys and 256B values, reaching 16,384 entries gives:

| Control / value representation | Live requested bytes at 16,384 | Maximum requested bytes over trace | Total allocation calls |
|---|---:|---:|---:|
| Direct / inline256 | 8,683,536 | 13,025,312 | 15 |
| Direct / boxed256 | 4,751,376 | 4,751,376 | 16,399 |
| Cached-filter / inline256 | 8,945,680 | 13,418,528 | 15 |
| Cached-filter / boxed256 | 5,013,520 | 5,013,520 | 16,399 |

Box avoids reserving a full 256B value in every unused bucket and reduces this
trace's table-movement overlap, but it creates **16,384 additional native heap
allocations** and a dependent payload access. The census does not price those
costs in CPU time or tails. It supports retaining both representations where
value size and capacity evolution materially change the cost; it does not
support a blanket Box or inline policy.

## Handoff boundary

The validated minimal mechanisms are resident-hash reuse for capacity changes,
a candidate full-hash prefilter using an existing field, and conditional
insertion that avoids a structural change on a hit. Each remains subject to
the complete timing evidence and its contract. No new directory, locator,
certificate, generation or per-query allocation is motivated by these counts.

Requested-byte counters are not RSS/PSS, allocator usable bytes, page retention
or PMU events. This sequential census cannot reconstruct the shuffled timing
trace's Eq counts or latency. It provides no direct Kevy/Redis/Valkey comparison,
concurrent-engine or persistence conclusion. All final-source and raw-evidence
checks passed without running new workloads.

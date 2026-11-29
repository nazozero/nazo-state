# R2 decision: keep the direct path; stop colored-route expansion

Controlling objective: minimum necessary cost and strongest actual performance.
No originality requirement. No production change or main merge.

## Evidence bound to source

C1 source: `fb36243217146078742078e290151b63f491d231`.
The underlying Rust implementation is the same as R1
`81c3335db42287880aedf10ca2daa792a4142ed7`; R1a corrected only the offline
metadata launcher's host filter. There was no discarded timing campaign.
C1 completed 300 processes, 5,580 aggregate rows, 10 balanced rounds per
control at n=256/16,384/262,144. All 558 summary cells retain all rounds and
ranges. Separate census completed 32 snapshots. Independent measurement and
source/ELF reviews are in `review/`; cross-review is not external peer review.

## Complete-path result at n=262,144

u64 keys, 32-byte non-Clone values, common deterministic FastBuild hasher.
Numbers below are medians of complete-run averages in ns/operation. Churn is a
delete/new-key insert pair, not one operation. These are shared-guest exploratory
measurements, not single-request percentiles or PMU counters.

| Implementation | Reserved build | Hit | Miss | Dependent hit | Churn pair | Natural growth |
|---|---:|---:|---:|---:|---:|---:|
| Direct inline HashMap | 67.614 | 21.154 | 10.139 | 128.084 | 47.198 | 96.075 |
| Inline Swiss + cached hash | 76.298 | 24.347 | 11.255 | 131.471 | 51.161 | 104.460 |
| Address route + colored arena | 82.876 | 35.613 | 13.563 | 189.510 | 70.874 | 75.851 |
| Same-layout explicit + colored arena | 77.272 | 31.589 | 13.984 | 194.007 | 82.459 | 76.000 |
| Same colored arena + native hash | 72.904 | 33.075 | 14.426 | 191.679 | 70.106 | 70.126 |
| Single-free-list arena + native hash | 65.982 | 31.749 | 13.396 | 192.644 | 74.855 | 70.859 |
| Lean boxed native Swiss | 79.743 | 29.790 | 15.366 | 189.726 | 93.028 | 59.871 |
| Matched boxed native Swiss | 81.808 | 30.384 | 15.052 | 207.717 | 90.712 | 64.107 |
| Baseline inline (one shard) | 124.005 | 60.412 | 28.568 | 151.102 | 99.695 | 161.245 |
| Baseline boxed (one shard) | 159.897 | 57.116 | 25.901 | 220.256 | 133.841 | 132.872 |

The direct HashMap is the strongest necessary-contract read/churn control in
this large u64 case. It does not dominate every operation: boxed Swiss has
faster natural growth and smaller pointer-directory expansions; uniform slab
has a small-table churn advantage. The result is a workload tradeoff, not a
proof that HashMap is universally optimal or that indirection can never help.

Baseline retains its actual lock/TTL/engine API. Its bare-map difference is not
permission to remove required concurrency, TTL, transactions or persistence.
The synthetic FastBuild is a shared comparison hasher, not a HashDoS guarantee
or a production default recommendation.

## What the candidate really removed, and what it did not

At reserved n=262,144, there are 261,903 main owners and 241 spills. The first
address-mode reserve routes those 261,903 main owners without reading native
hashes; the next reserve routes all 262,144 that way. The same-layout explicit
control removes the same reads. The separate census checks these exact deltas.
Static ELF review confirms the eligible paths and the native-hash fallback.
This is a logical-read/access-path result, not a measured cache-miss count.

First reserve medians: address 4.979 ms; same-layout explicit 4.483 ms;
same-colored native-hash 7.398 ms; lean boxed Swiss 4.579 ms. Thus a real local
saving is preserved, but it does not establish a unique or general advantage.
Natural growth from empty uses the fixed initial address-color window for only
180 of 393,204 routing events. Its remaining 393,024 use native hashes. This
limitation is a concrete reason not to extrapolate the pre-reserved split gain.

In the independent 512-key complete-hash-collision fixture, colored allocation
requires 16 slabs / 524,288 raw bytes; single-free-list allocation requires one
slab / 32,768 bytes. After removal down to one survivor, this prototype retains
all those slabs. Directory shrink is not native-memory reclamation. These
numbers exclude allocator headers/bookkeeping and do not measure RSS/PSS.

## Decision

- Stop extending pointer permutations, address coloring and mandatory native
  stable-address allocation for the ordinary sequential dictionary contract.
- Use the simplest mature inline structure as the default comparison and
  implementation starting point when that contract is sufficient.
- Preserve the scoped read-elimination result and counterexamples; they do not
  justify including a colored allocator in the engine.
- Preserve stable-address and large-value/resize options as explicit workload
  choices, rather than silently charging every native value for them.
- Do not remove cached hash solely from this u64 experiment. A single focused
  follow-up will compare direct HashMap, cached-hash inline Swiss and Baseline
  for 64-byte keys and a small full-hash-collision fixture. This resolves an
  actual remaining key-cost decision without continuing the colored design.

## Evidence storage

Every original aggregate stdout and stderr stream is preserved byte-for-byte
inside `results/c1-minimum-cost/raw-runs.tar.gz`: 600 members, 90,609 bytes
compressed. `ARCHIVE.json` and the original manifest retain hashes. No result
row or outlier was discarded; compiled executables and per-operation traces
are not committed. The measurement audit reads the archive without extraction.

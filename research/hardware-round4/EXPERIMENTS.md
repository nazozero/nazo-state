# Reproducible experiment contract v1

This contract belongs to Issue #32. Other fourth-round researchers can cite its
fixed commit. It imposes no changes on their independent branches.

## Semantic units

Each kernel declares its complete measured operation and assumptions in its JSON
record. A point replacement, a remove/reinsert pair, a three-operation capacity
cycle, a finite group commit, and a full dictionary operation are different units.
Never compare their throughput without an explicit reduction. Query/planning,
validation, address discovery, full-key checks, allocation and required reclamation
must be charged to the appropriate unit. Stage-only finder timings are labeled and
are never a full insertion result.

- #25 controls: fixed indexed u16 values, exact SC publication, finite generation,
  one writer where specified. No arbitrary-key/non-Clone/TTL claim.
- #26 controls: exact `(u64 residue, home bit)` identity, fixed capacity, native
  non-Clone owning representation, sequential updates. Ordered composition is
  not inherited from the unordered product. Both full lookup and transition
  planning remain in the timing interval.
- #28 controls: exact full variable-length keys, fixed finite class count,
  stable boxed non-Clone payloads; dense witness metadata and scratch allocation
  are charged. Stage finder and full key-scan/planner are separate cases.
- Native controls: standard Mutex/HashMap, exact keys and borrowed native values;
  TTL observes the monotonic clock after protection; a two-key mutation holds one
  lock throughout. These are calibration controls, not original engine results.
- No persistence result is claimed. No asynchronous acknowledgment can stand in
  for the baseline synchronous durable publication contract.

## Measurement vector

Preserve a vector, not a universal weighted score:

| Dimension | Evidence | Interpretation |
|---|---|---|
| Total ns, throughput, per-operation P50/P95/P99/P99.9 | `Instant`, interval and sample count | Elapsed service time, including descheduling |
| Cycles, instructions, branches, branch misses | Per-thread user-space Linux perf event groups | Actual counters only, raw plus enabled/running times |
| Generic cache references/misses | Supported generic hardware events | Hardware-dependent event meaning, not L1/L2/LLC decomposition |
| TLB, RFO/HITM, ownership transfers, stall cycles | Host-specific named PMU events with documented encoding | Optional hardware follow-up; null until collected |
| Atomic loads/stores/RMW at source | Code counters and exact operation traces | Distinct from retired instructions; SC stores may lower to RMW |
| Changed logical words and distinct written address lines | Exact support reconstruction at observed addresses | Not cache misses, writebacks, RFO count or bus bytes |
| Survivor transfers and representation bytes | Executed move trace times `size_of` | Not heap-payload movement or total compiler memory traffic |
| Allocation calls and requested bytes | Separate thread-local allocator census | Actual allocator calls, not RSS or physical memory traffic |
| Full footprint, scratch and metadata | `size_of`, allocation sizes, manifests | Include immutable tables, directories, boxed payloads and scratch |

The latency pass uses randomized hash-selected operations (or every operation),
nearest-rank quantiles and a separate timer-control kernel. It includes timer
overhead; none is silently subtracted. Throughput uses `sample_every=0`. Allocation
census is a separate pass and must not be used for speed claims. Keep per-run
percentiles rather than pooling incompatible samples. Fewer than 100,000 samples
cannot support a stable P99.9 claim; larger samples still need uncertainty and
independent repetitions. These are closed-loop service times, not fixed-arrival
or queueing tails. Report worker progress and separate read/write tails.

## Physical admission

Before formal measurement record and verify:

1. Exact source commit, complete harness source hashes, binary hash, Rust/LLVM,
   target flags, OS/kernel, allocator, seeds and scenario manifest.
2. Physical CPU model/topology, cache sharing, SMT siblings, NUMA nodes, CPU and
   memory affinity, isolation partition/reservation, IRQ/housekeeping policy,
   frequency/turbo policy and an actual exclusive-host/resource allocation receipt.
3. No unintended sibling or competing tenant shares the reserved physical cores.
   A container cpuset, successful affinity or a virtual CPU model alone is not proof.
4. PMU support and event identity on this host. Retain raw counts and
   `time_enabled/time_running`; multiplexed counts are estimates if scaled and are
   not silently promoted to precise counts. A group that never ran is unavailable.
5. During-run interference evidence: migrations, context switches, page faults,
   throttling, steal time and worker CPU placement; preserve anomalies rather than
   deleting outliers.

If physical exclusivity/topology or hardware counters are unavailable, formal
measurement is blocked. Continue scoped exploratory runs and executable tools.
No sudo, permission bypass or guessed counter values are part of this harness.

## Sampling and matrix discipline

Use identical generated request sequences within each semantic comparison group.
Randomize variant order per repetition and save that order. Separate warmup from
measured work, initialize/prefault state outside the interval, and charge live
update allocations inside it. Always validate complete expected effects outside
timing. A small checksum only prevents optimization; it does not prove correctness.

Required axes, applied only where the prototype supports them: footprint from a
few KiB through cache-spanning and memory-spanning sizes; 8/32/128/1024-byte exact
keys; inline versus owning-handle value representation with 8/64/1024-byte payloads;
uniform/hot/miss traces; 1/2/4/8 workers; read/continuous update; TTL, renewal and
expired observations; declared two-key transactions. Explicitly mark unsupported
candidate/axis combinations. Changing an ownership model or silently substituting
Clone values invalidates a comparison.

Cache-level labels require measured topology and residency evidence. A data size
called “L3” by assumption is not an L3 experiment. NUMA needs an actual node
topology and verified memory placement. SIMD is a code-generation/data-layout
question until emitted instructions and counters support a claim.

## Model calibration and feedback

Represent each execution by its dependency DAG and resource work vector. A useful
lower-envelope model is the maximum of critical-path latency and resource work
divided by sustainable service rate, with separately measured waiting/coordination.
Do not sum overlapping stall, cache and arithmetic costs as independent penalties.
Calibrate pointer-chain versus independent-stream accesses, size sweeps, packed
versus separated disjoint atomics, key comparisons, allocation and clock costs.
Use held-out scenarios to falsify a proposed model. Without PMU/host admission,
coefficients and causal hardware attribution remain uncalibrated hypotheses.

Feed failures back into explicit questions: can a legal representation change
reduce the union of physical supports; which low-dimensional update spaces admit
one-block repair; can lookup avoid discovering unrelated blocks; can publication
and identity/lifetime be composed without hidden information? Parameter tuning
alone does not close those questions.

## Supplemental fixed-predecessor screen

The C3 `supplemental/` driver exports #24/#27/#29 exact pinned modules and appends
thin private-API wrappers. It follows the same semantic-unit, source-hash,
unavailable-counter and independent-oracle rules, with a smaller explicit timing
profile: sequential whole-trace throughput, no per-operation latency sampling,
no warmup, and a separate allocator census with null timings. Each process
inherits a verified single-logical-CPU mask; physical isolation remains unverified.
Its independent rustc build uses opt-level=3, codegen-units=1 and LTO off, recorded
in provenance. The main harness instead uses its frozen Cargo release profile.
Compare variants within one driver/build; do not pool their absolute times across
those profiles. Constructors and final disposal are separate; ongoing history
growth, decoder planning and temporary allocation are inside measured operations.
The supplemental runner rechecks source and binary bindings after its matrix.


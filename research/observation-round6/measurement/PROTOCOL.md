# Source-bound benchmark protocol

`runner.py` starts no experiment on import. The root researcher selects and
commits the final plan after the candidate API and correctness gates exist.
The runner's CLI is:

```
python3 research/observation-round6/measurement/runner.py \
  --source FULL_COMMIT_SHA --plan PATH_TO_COMMITTED_PLAN \
  --name NEW_CAMPAIGN_NAME --target native --cpu 0
```

A plan selects one Rust `binary` and Cargo `manifest`, but the benchmark's
argument spelling is unrestricted. `arguments` is an array of strings with
Python-format substitutions from each job plus `map`, `round`, `position`,
and `job_index`. Arguments are passed directly to `subprocess`, never through
a shell. A job uses the same seed for all controls and rounds unless a later
explicit protocol revision changes the trace contract.

Each selected map/round runs in a fresh process. The complete process produces
one JSON object per phase on stdout and diagnostics only on stderr. A row has:

```json
{
  "kind": "timing", "map": "candidate", "key": "u64", "n": 1024,
  "scenario": "hit", "unit": "lookup", "ops": 8192,
  "elapsed_ns": 196608, "checksum": 1234, "expected": 1234, "len": 1024
}
```

This object illustrates the schema; its numbers are not measurements.
Optional `ns_per_op` must equal elapsed/ops to six decimal places. Optional
`main_records` and `overflow_records` must sum to `len`. No fabricated
footprint or unobservable PMU fields are needed to satisfy the protocol.
The benchmark must derive `expected` independently from the operation trace;
setting it from the observed checksum would defeat that check. Final exact-set
and native-lifetime assertions remain in the benchmark/correctness suite.

A minimal plan shape is:

```json
{
  "schema": 1,
  "manifest": "research/observation-round6/prototype/Cargo.toml",
  "binary": "bench",
  "maps": ["candidate", "explicit", "swiss_native", "baseline"],
  "arguments": ["--map", "{map}", "--key", "{key}", "--n", "{n}",
                "--ops", "{ops}", "--seed", "{seed}"],
  "jobs": [{"key": "u64", "n": 1024, "ops": 8192, "seed": 7}],
  "phases": {
    "hit": {"unit": "lookup", "ops": "ops", "len": "n"},
    "reserve": {"unit": "reserve_call", "ops": 1, "len": "n"}
  },
  "map_phases": {
    "default": ["hit", "reserve"],
    "baseline": ["hit"]
  },
  "extra_sources": []
}
```

This is a protocol example, not the final campaign matrix. Phase `ops` and
`len` are either literal nonnegative integers or names of job fields. Precompute
counts such as complete read passes or post-shrink length in the job; the runner
does not execute arithmetic strings. `rounds` defaults to the number of controls
and must be a positive multiple of it. Per-job `maps` may select a declared
subset. Every selected control occupies every ordinal position equally often.

Baseline's absent reserve/shrink API is expressed through `map_phases`, so it
cannot be recorded as a zero-cost event. A benchmark accepting an explicit
`--phases` option can use a job argument template or its own map capability
selection. The plan must name exactly what the executable will measure.

The source binding uses Cargo metadata to include every local path dependency's
manifest, lockfile, source tree and target entry points; the runner and plan
are included. Add any `include!`/generated controller inputs outside those
source trees or custom `build.rs` data to `extra_sources`. Registry dependency
versions/checksums are bound through Cargo.lock. This does not claim to archive
the compiler/sysroot or every external system library. Rust 1.100.0's full
version, flags and actual executable hash are separately recorded.

Timing rows are uninstrumented. If logical work counters are wanted, run a
separate census executable/process after the timing campaign and preserve its
source identity and exact trace. They are not hardware event counts. The
runner currently accepts only `kind=timing` rows, so diagnostics cannot
accidentally enter latency summaries.

The destination name cannot already exist. Failed runs, partial stdout, stderr,
exit codes and timeouts remain in that campaign with `accepted=false`. A
successful summary retains every round and reports median/minimum/maximum of
complete-run elapsed/operation ratios. No row is dropped as an outlier.

## Implemented first campaign

The committed `plan.json` selects ten controls at u64 live sizes 256, 16,384,
and 262,144. It rotates ten rounds per case. Ordinary-native controls are
`swiss_hashmap` (no cached full hash), `swiss_inline` (cached full hash), and
`baseline_inline`; their objects may move when not borrowed. Stable-address
controls are the four candidate modes, `swiss_lean`, `swiss_matched`, and
`baseline_native`. Every row has a `stable_address` boolean. A performance
ordering across the two tiers is informative about the cost of the optional
address contract; it is not a causal comparison of just the route rule.

The 32-byte value has no `Clone` implementation. Reads observe its identity,
successor and both payload words. The dependent cycle visits every record.
The declared `ops` is rounded up to a complete pass; churn always performs at
least two full replacement passes with previously unused keys. The build
phases include initial reservation when requested and all node/slab allocation.
Incoming owned key/value construction is staged outside the clock; node
allocation/free inside a dictionary operation remains charged.

After the initial read/churn map, a separate map grows from empty and receives
all three read workloads. A third preallocated map performs sequential total
capacity requests of `2*n` and `4*n`, with complete read workloads after each.
Then the first `floor(n/2)` identities are removed, the map is shrunk, and reads
check the surviving set and exact absence of those removed identities. The
post-shrink miss universe is deliberately formerly resident keys. Dependent
reads are not run after half the cycle's members have been removed.

The Baseline controls omit the entire reserve/shrink workflow because no such
public API exists. All other controls have 21 phases and each baseline has
9. Thus the first plan expects `3 * 10 * (8 * 21 + 2 * 9) = 5,580` timing rows.
This count is the compact record count, not the number of individual operations.
Only complete-run averages and small footprint snapshots are retained.

Candidate `arena_bytes` includes allocated slab capacity, including vacant
cells retained after deletion/shrink. Boxed Swiss `arena_bytes` is the sum of
requested live native-node object sizes, excluding allocator overhead.
Inline Swiss's native records reside in `directory_bytes`; its `arena_bytes`
is zero. Baseline does not expose its internal table allocation, so
`directory_bytes` is null; its boxed payload bytes are reported separately.
No summed-field claim can recover that missing baseline directory size.

`bench.rs` also implements bytes64 and forced-full-hash-collision keys; the
first timing plan deliberately selects only u64. Four untimed unit tests
cover long keys, complete collisions, repeated churn, native stability where
promised, candidate adapter semantics, and exact-once destruction in both
Swiss Box controls. This preserves correctness coverage while the first
campaign identifies the simplest useful performance direction.

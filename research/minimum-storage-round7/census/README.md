# Separate logical and allocation census

This binary has no clocks, throughput output, latency samples or PMU counters.
Its atomic instrumentation is deliberately absent from the timing executable.
It records exact source-level work and requested `System` allocation bytes for
the mature storage controls and the two Baseline implementations.

## CLI

```sh
storage-census --mode cached-filter --key bytes64 --value owned64 \
  --scenario lifecycle --n 4096
```

- Modes: `direct`, `lean`, `cached-eq`, `cached-filter`, `recompute-filter`,
  `lazy`, `baseline`, `baseline-filter`.
- Keys: `u64`, `bytes64`, `bytes256`.
- Values: `u64`, `owned64`, `inline256`, `boxed256`.
- Scenarios: `lifecycle`, `collision`, `full-capacity`.
- `n` is the initial population, from 8 through 65,536.

The primary resident-hash ablation is `cached-filter` versus `recompute-filter`:
both keep the field live through the identical full-hash predicate and use the
same record layout/API. `cached-eq` versus `cached-filter` changes only the
prefilter. `lazy` uses the unfiltered cached layout and the existing conditional
insertion path. Direct HashMap and Lean HashTable remain separate controls.

The two Baselines use one shard with the identical seeded hasher. They expose
neither reserve/shrink nor table capacity. Those phases therefore report
`supported:false`, zero operations, and unavailable geometry as JSON `null`.
`full-capacity` is only defined for the six sequential controls. This is an
in-memory storage census, not a concurrent or durable engine benchmark.

## Trace and ownership

`lifecycle` starts empty, builds n entries, performs n hits and n misses,
deletes/reinserts n/2 values by owned transfer, reserves another n entries,
grows to 4n, deletes down to max(n/8,1), shrinks, removes the remainder, then
destroys the empty table. Every returned value and every observed payload is
checked. Native values are neither Clone nor Copy. Churn reuses each extracted
value, while reconstructing the owned key, so it separates ownership transfer
from new value allocation. The common trace is identical for every mode;
unsupported Baseline reserve/shrink operations remain explicitly absent.

`collision` performs the same trace but returns complete hash zero. It is a
correctness/candidate-comparison census, not an adversarial performance result.

`full-capacity` fills exactly the capacity reported by a fresh table. It records
the first replacement separately, then replaces the remaining keys and clears
the table. All replacements must preserve the same key set. This exposes
structural work on a hit without confusing it with an absent insertion.

Queries and the preallocated reporting buffer are created before allocation
tracking starts, and remain alive until after it ends. Map construction, all
owned resident keys and values, replacements, table changes, extraction, Drop
and final table destruction are inside the counted interval. No serialization
or printing occurs while tracking is enabled. The process is single-threaded.

## Meaning of counters

Each line is a cumulative snapshot, so phase-local work is the difference from
the preceding line. `key_hash_calls` counts entry to the key's `Hash` method;
`hasher_finish_calls` counts completed wrapper calls. `hash_input_bytes` counts
bytes presented to the Hasher interface, including the slice length prefix;
it is not a measured count of CPU loads or cache traffic. Typed writes delegate
to the matching foldhash 0.2.0 method so the hash stream is unchanged. The
fixed seed is 7. `key_eq_calls` counts logical full-key equality invocations,
not compared bytes or memcmp instructions.

The transparent key counter adds no per-key field. Byte keys own `Vec<u8>`
(24-byte owner on this target), with the same `0x91` common prefix and trailing
mixed 64-bit identity as the timing harness. The u64 key also uses that same
mixed identity. Owned64 uses the harness's 32-byte owner and identical bytes
(56 repeated id bytes followed by the mixed identity). Values are:

| Label | Native object | Additional heap |
|---|---:|---:|
| u64 | 8-byte non-Clone Drop-counted wrapper | 0 |
| owned64 | 32-byte owner on this 64-bit target | 64-byte allocation |
| inline256 | actual 256-byte native value | 0 |
| boxed256 | native Box pointer | actual 256-byte allocation |

The inline256 census payload is `id + [u8;248]`; the timing payload is
`id + [u64;31]`. Both have the same 256-byte size/alignment but different checked
content. The census's sequential trace is distinct from the shuffled timing
trace, and its cumulative Eq counts or requested peaks cannot reconstruct the
timed trace's Eq counts, RSS/PSS or latency. It audits representation/allocation
mechanisms under its own fully specified trace.

The global allocator forwards all operations unchanged to `System`. It counts
successful alloc/alloc_zeroed, realloc and dealloc calls, requested allocated
and freed bytes, live requested bytes and their observed maximum. Realloc
records the old request as freed and the new request as allocated, while
incrementing only its separate realloc call counter. Internal allocator
transients, metadata, size-class rounding, fragmentation and page retention
are not visible. These values are not RSS/PSS or GNU usable-byte measurements.
Separate table allocations that coexist during a resize are counted together.

Every complete run asserts `requested_live_bytes == 0`,
`values_created == values_destroyed`, and equal Hash/finish call counts. Table
geometry is the control's actual public allocation/capacity result; no geometry
is inferred from allocator totals. `record_bytes` reports actual `size_of` for
the sequential controls, including the real extra cached-hash field.

`PLAN.json` contains focused cases; it is not a Cartesian performance campaign.
Run only after the source is frozen. The one unit test confirms instrumented
and uninstrumented foldhash values agree for all supported key forms. The
constructor/source generation for Baseline-filter also consumes repository
`src/store.rs`; source binding must include that file and local dependencies.

## Pre-freeze verification

Native-target rustfmt, strict all-target Clippy, the hash-preservation unit test
and release build passed under Rust 1.100.0. Seven small CLI smoke cases (62
rows) passed the independent counter/layout/allocation assertions in
`verify_smoke.py`; raw output and the source/binary receipt are in
`verification/native-aligned-smoke/`. These are correctness checks, not the
31-process fixed campaign. `verification/INITIAL_FAILURE.md` retains the
earlier validator's incorrect assumption that Direct HashMap insertion was lazy
at full capacity, and its correction.

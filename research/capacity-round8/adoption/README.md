# Independent production patches for F

The delivery separates an explicit maintenance capability from a retirement
candidate that has not passed the complete-path default-adoption gate:

| Patch | Added lines including docs | Role |
|---|---:|---|
| `explicit-capacity.patch` | 24 | Independent opt-in capacity maintenance; no automatic invocation |
| `retirement-candidate.patch` | 1 | Experimental retirement-work deletion; retain F7 default pending a net-benefit gate |
| `minimal-storage.patch` | 25 | Original combined measured source, retained for exact reproduction; not a recommendation to adopt the bundle |

All three apply cleanly to fixed F7. Exact patch hashes and resulting production
source hashes are in `PATCHES.json`. The actual timing ELF contains the combined
candidate. A same-Q8 retain/shrink comparison isolates whether that explicit
API is invoked; these numbers must not be relabelled as measurements of a
separate maintenance-only ELF.

The maintenance-only source has its own successful correctness/lint CI:
[`46293064512`](https://github.com/nazozero/nazo-state/actions/runs/46293064512).
It applies only the24-line patch to F7, checks both production hashes, appends
the existing private capacity tests, and runs fmt, strict Clippy and the full
debug/release suite (62 tests plus2 doctests per profile). It does not benchmark.
See `../audit/API_ONLY_CI.json`.

First copy or download `explicit-capacity.patch` from this delivery to a path
outside the target checkout. A clean F7 checkout does not itself contain the
new Q8 research directory. Then, from that clean F7 checkout:

```sh
git apply --check /absolute/path/to/explicit-capacity.patch
git apply /absolute/path/to/explicit-capacity.patch
```

F's newer active branches require their own context check; this handoff does
not modify them. A separately pinned F8 context check is recorded in
`../audit/F_CURRENT_CONTEXT.md`; it is source applicability, not a new test or
benchmark result for that head.

## Combined measured delta

`minimal-storage.patch` is a plain unified patch against F7
`ac8f72426d1563c524b933df5c50b9980f461033`. It contains only the production
changes: 14 added lines in `src/store.rs` and 11 in `src/durable.rs`, including
documentation. No existing line is deleted. Tests and research tooling are
separate from this patch so F can inspect the actual implementation cost.

The combined change is preserved at measured commit
`77c844da8009131f89fba02628f563c28c0d0503`. The final delivery head removes its
single retirement line and contains only the24-line API production delta.
See `../audit/DELIVERY_SOURCE.json`. SHA-256 of the combined reproduction patch:
`5e6ec8b08507a371475c6646f1eb0c9c048a9450561e91625d220dcb42853938`.
The non-author reviewer applied it in an isolated copy of the fixed F7 files
and confirmed the output matches Q8's production implementation byte for
byte, excluding the separately appended test module.

## The two changes

1. Sweep still extracts every expired record and publishes the same next-expiry
   summary. If neither K nor V needs Drop, it need not retain a retirement
   vector. Otherwise it retains `(K,V)` and drops it after unlocking, Key then
   Value, synchronously before returning. Cached hash and deadline do not need
   retirement. Record currently has no custom Drop.
2. Explicit `Store::shrink_to_fit` locks one shard at a time and calls the
   existing HashTable algorithm with the resident cached hash. Its DurableStore
   wrapper uses the existing healthy check. There is no automatic invocation,
   new policy, field, counter, queue, or ordinary read/write branch. It neither
   sweeps expired entries nor writes a WAL record. Regrowth and blocking costs
   remain the caller's maintenance tradeoff.

## Semantic validation to carry with the change

- `tests/storage_reclaim.rs`: three tests cover key-only Drop, synchronous
  destruction outside the shard lock, Key-before-Value order, exact once-only
  destruction, and no-Drop large-inline values with complete hash collisions.
- `src/store.rs::capacity_tests`: three private tests observe physical table
  requests, empty shrink/regrowth, non-Clone 4KiB/256-aligned values, complete
  collisions, cached hashing, PreparedRead, and unchanged TTL metadata.
- `tests/storage_capacity.rs`: two durability tests cover unchanged complete
  WAL bytes, subsequent transactions and regrowth/reopen, and rejection after
  a poisoned journal.

The full debug/release gates, measured-binary smokes and actual measured ELF
review are documented in `../audit/`. Collection stopped at253/342 archived
observations: all190 throughput,63/114 latency and0/38 census. The unchanged
full gate rejects the incomplete matrix; the separate partial gate verifies
the retained evidence. A patch's clean application and unchanged ordinary source do not by
themselves prove zero timing regression. F should use the report's positive
and negative complete-path results, not an isolated sweep ratio.

This is a research handoff, not a main merge. The existing F7 improvements,
Inline SwissTable, native ownership, resident hash and lazy insertion remain
the base. No new data structure or universal value-boxing threshold is proposed.

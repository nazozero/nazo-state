# Sequential component experiment

This crate implements the falsifiable part of candidate B from issue #5. It is
an experiment, not a replacement for nazo-state. It uses Rust **1.100.0** and
contains no unsafe Rust or external dependencies.

## Exact contract

Keys and values are `u64`. A read returns a reference to the original resident
value, with no value clone. `None` means no deadline; `Some(u64::MAX)` is finite.
Reads and renewals use the explicit observation instant supplied by the caller.
Renew succeeds only for a currently live key. It may shorten the deadline to
the past, immediately invalidating the record. Remove is physical, including
expired residents. Sweep removes **every** record due at its supplied instant.
There are no background threads, wall-clock calls, concurrent accesses,
transactions, or persistence in these components.

All implementations support the same metadata-only renewal operation. The fixed
production baseline does not expose this operation, so none of these timings
is presented as a direct production-versus-candidate speedup.

## Compared representations

| Name | Record placement | Expiration discovery | Main limitation |
| --- | --- | --- | --- |
| scan | HashMap in each spatial cell | Scan every cell | Work proportional to all table capacities |
| flat | The same cell/HashMap layout | One conservative minimum per cell | Checks every cell summary; due cells are scanned |
| global | The same cell/HashMap layout | Flat summaries plus one conservative global minimum | Constant no-due shortcut; scans flat summaries when global bound is due |
| tree | The same cell/HashMap layout | Binary minimum tree over conservative cell summaries | Earlier deadlines propagate; stale due cells still need scans |
| heap | One key-to-slot HashMap plus reusable arena | Indexed binary heap of finite deadlines | Exact maintenance on renewal; extra arena indirection |

After the initial measured round, independent review required two stronger
comparators. GlobalFlatStore tests whether a hierarchy is needed to obtain the
no-due shortcut at all. HeapStore no longer orders equal deadlines by key: the
API does not require that ordering, and it exaggerated initial equal-deadline
cleanup costs. The initial results retain the original source SHA and are a
diagnostic record, not the final comparative evidence.

**Tree versus flat is the same-layout index ablation.** Heap is a complete
alternative representation, not merely a swapped timer index. Its read/update
times include different placement and indirection costs. Flat follows the
baseline's conservative-minimum design, but its sidecar summary array and std
HashMap are not the production shard/hashbrown/RwLock layout.

The deterministic keyed mixer is shared by the components, only for repeatable
experiments. It is not an adversarial-key security claim. Concentrated placement
forces all keys into one cell but leaves hash-table hashes distributed. Colliding
placement forces all table hashes to the same value and is a correctness test.

## Invariants and actual cost

A leaf certificate is no later than the minimum finite deadline currently in
that cell. An internal certificate is the exact minimum of its child
certificates, with `None` interpreted as infinity. Extending/removing a deadline
can leave an early certificate. Inserting/shortening lowers it before returning.
Sweep repairs a leaf by checking actual records and recomputes ancestors on the
return traversal. These rules preserve exact read visibility and complete sweep.

Unlike the bounded-page hypothesis in `../model.md`, an implemented cell has no
hard occupancy limit. For a selected set of cells `D`, actual cleanup work is

`O(visited tree nodes + sum(HashMap capacity[j] for j in D))`.

Hash concentration can put all `n` records in one cell. Repeated extension of a
cell's minimum can force `Theta(n)` record visits per cleanup with zero removals.
A tree cannot remove that cost without changing the leaf representation or
retaining more exact information. A future bounded-page structure would require
its own overflow/split/movement implementation and measurements.

## What the counters mean

- `examined`: resident records passed to cell filtering; for heap, expired roots
  removed. It does not count empty buckets or all records inspected by heap repair.
- `cell_visits`: flat/scan cells considered, tree due leaves scanned, zero for
  heap. It is not a common count of scanned records.
- `summary_reads`: eligibility probes only, excluding repair loads.
- `summary_writes`: logical auxiliary slots changed, not CPU stores/cache lines.
- `summary_nodes`: counts entries of different types; do not convert to common
  bytes without accounting for types and capacity. `Option<u64>` and `usize`
  need not have the same size.
- `table_capacity`: the sum of `HashMap::capacity()`, not raw buckets or bytes.
- `process_high_water_kib`: whole-process high-water RSS when `/proc` exposes it,
  including the harness's keys/order vectors and runtime. It is not index size.

## Workloads and interpretation

Read cases preserve the value-access checksum. Renewal-only cases isolate the
API cost and do **not** include later reclamation. `renew_extend_lifecycle` adds
two complete sweeps: at the original deadline and after the largest renewed
deadline, removing all records. `renew_min_sweep` repeatedly extends one minimum
per occupied cell immediately before its old deadline, then sweeps: it exposes
deferred-maintenance debt with zero actual expiration. Other cases cover one due
record, sparse due records, all due records, and no due records.

Every implementation uses the same generated keys, operation sequence and
logical observation times for a given trial. Setup and a common warm-read pass
are outside timings. One process runs at a time, pinned to one available vCPU;
case order is deterministically shuffled and each case has five trials by
default. No individual-operation P99 is inferred from aggregate operation time.
Short sweep samples are reported with their repeat-to-repeat spread.

## Reproduction

From the repository root:

```sh
cargo +1.100.0 test --manifest-path research/spacetime/prototype/Cargo.toml --locked
cargo +1.100.0 clippy --manifest-path research/spacetime/prototype/Cargo.toml --all-targets --locked -- -D warnings
python3 research/spacetime/run.py --smoke --trials 1 --out research/spacetime/work/smoke
# Commit and publish the source checkpoint before the full run.
python3 research/spacetime/run.py --trials 5 --out research/spacetime/results/components
```

The runner refuses to time an uncommitted implementation except in smoke mode.
It retains the source commit, executable digest, environment, seeds, case order
and every compact per-trial aggregate. It does not retain generated key arrays,
build products, raw operation traces or profiler dumps.

## Candidate C: fixed shared lifetime domains

`cohort.rs` additionally compares two equivalent implementations for **known,
static, nonoverlapping groups whose members share exactly one lease**. Both use
the same key-to-slot map. SharedDomain stores the deadline and generation in the
group and follows that reference on a read. MaterializedDomain stores a deadline
and validity bit per member and uses a reverse member list when updating a group.
Members are laid out contiguously by group, giving materialized group updates
spatial locality. Setup costs are measured separately.

Both reject renewal of an expired group, treat MAX as finite, reject generation
overflow, and never revive old members after invalidate-then-renew. Both retain
all physical records after invalidation. Neither supports arbitrary overlapping
subsets, dynamic rebinding, concurrent publication or durable recovery. Shared
leases and generations are known mechanisms, not a novel algorithm claim.

`groups == records` is a required countercase: no group contains multiple members
whose updates could be shared. The experiment records the extra group read and
member-update counts as well as elapsed phases. Allocation byte counters cover
known Vec storage, not HashMap internals, allocator overhead, or total RSS.

```sh
python3 research/spacetime/run_cohorts.py --smoke --trials 1 --out research/spacetime/work/cohort-smoke
python3 research/spacetime/run_cohorts.py --trials 5 --out research/spacetime/results/cohorts
```

## Stronger follow-up experiment

`singleton.rs` supplies a minimal comparator only for one fixed member per
group. Its key index points directly to a record containing value, deadline and
generation. The group and member are the same object: there is no second group
read, copied deadline, captured generation, validity bit or reverse member list.
Each physical lifecycle assignment is counted once. This separates costs of the
initial materialized representation from benefits of actual multi-member sharing.

```sh
python3 research/spacetime/run.py --suite strengthened --smoke --trials 1 --out research/spacetime/work/strengthened-smoke
python3 research/spacetime/run_cohorts.py --suite strengthened --smoke --trials 1 --out research/spacetime/work/strengthened-cohort-smoke
# After publishing the source checkpoint:
python3 research/spacetime/run.py --suite strengthened --trials 5 --out research/spacetime/results/strengthened
python3 research/spacetime/summarize.py research/spacetime/results/strengthened
python3 research/spacetime/run_cohorts.py --suite strengthened --trials 5 --out research/spacetime/results/strengthened-cohorts
```

### Final shared-domain simplification

Because this experiment never adds or rebinds members, every member was born in
generation zero. The per-member captured-generation field was therefore removed;
SharedDomain checks the current group generation against zero. Its remaining
member fields are only the value and group identifier. A final 50-trial domain
run validates this smaller representation against the same materialized and
direct-singleton comparators. Earlier domain data remains a labeled diagnostic
record. Expiry code was unchanged, so its 520-trial strengthened matrix need not
be repeated.

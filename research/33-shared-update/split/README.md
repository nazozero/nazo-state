# Identical-key shard-placement crossover

Four guest CPUs 2–5, parent CPU 0, default secure RandomState. Each process opens two 256-shard Nazo stores with capacity 1,024. It selects two 16-key sets followed by 48 filler keys. Both stores receive exactly the same 80 literal keys in the same insertion order. Every occupied shard in each store has four resident keys, with exactly 20 occupied shards. All keys are eight-byte little-endian integers; values are i64 counters. No resizing, TTL, persistence or maintenance is requested in the workload.

The first 16-key set maps to four routes on store A and sixteen on store B. The second maps to sixteen on A and four on B. Both tables therefore play both roles in every process. Within each set the actual key bytes, worker-to-key sequence, native public update callback, per-worker work and per-key final counts are identical at both widths. In the private arm each worker repeatedly visits four distinct keys and four distinct physical shards at either width. With four shards those routes are shared between callers. With sixteen, each caller keeps its four routes to itself. In the separate shared arm all callers increment all sixteen counters on either assignment. Treatment pair order alternates. Seeds logged in rows govern schedule, order and sample position; RandomState securely chooses its own hash seed. Actual keys, routes, lock addresses, value addresses and residency are recorded for each process.

Both arms call Store::update and return the incremented integer. Each quantitative row checks the terminal count and triangular sum of all returned values per key. The separate audit reconstructs and verifies every returned counter value and its writer, including each caller's own per-key order. Six closed plain processes and six independent sampling processes each execute two reciprocal sets × two access modes × two placements. Each row has 4 × 524,288 calls. The audit adds one 8-row process at 4 × 32,768 calls per row. This gives 104 rows in 13 processes. The twelve paired ratios in each quantitative comparison come from six process blocks with two reciprocal sets per process. Samples comprise one randomly located invocation out of each 16 for each lane (131,072 per row).

Plain throughput uses fixed work and wall time to the final worker finish. CPU covers the gated interval and all threads. Sampled API P95/P99/P99.9 are nearest-rank. RSS/PSS readings from smaps_rollup follow warmup, worker allocation and reset. Both stores coexist in all measurements, so their absolute memory cannot be charged separately. This is a closed-loop follow-up; matched offered-load data are available in the first routing panel.

## Evidence boundaries

The application-controlled route placement changes which callers need the same shard guard and which keys may share lines within the resident table. It also changes hash/bucket placement across separately seeded stores. Both reciprocal sets, matched resident counts, identical literal keys, fixed four distinct routes per caller in private mode, and actual address observations constrain the interpretation. In the packed private arm the sixteen i64 addresses occupy 12–14 distinct 64-byte virtual-address lines in this run; all sixteen occupy distinct lines in the split arm. Lock handoff, cache transfers, bucket locality, physical topology and instruction timing have no separate percentage estimate. Selecting keys conditional on placement measures a causal diagnostic treatment. A production implementation accepting arbitrary keys still needs an independent candidate with full safety/borrowing/atomicity and native/durable path comparisons before adoption.

## Reproduction

The measured Nazo rlib is the matching unchanged hot path with only the out-of-band research_lock_address observer appended, from af3f425c13d345e168eddb91dec60ee53baee237 and the preceding routing panel. The direct build uses its exact cached dependencies and LLVM flags, with Rust 1.100.0, Edition 2024. Set R33_BUILD_ROOT and R33_RUST_BIN for another layout (see the routing panel’s compiler-receipt.json); then run from this directory:

```sh
./build.sh
flock -x /tmp/nazo-state-round5-timing.lock taskset -c 0 python3 run.py /dev/shm/n33-panel/direct/r33-split
```

An ordinary source build on a separate disposable af3f425 worktree uses the same public API and one setup-only observer:

```sh
cat observer.rs >> "$base/src/store.rs"
cp main.rs "$base/acceptance/r33-split.rs"
cat >> "$base/acceptance/Cargo.toml" <<'TOML'

[[bin]]
name = "r33-split"
path = "r33-split.rs"
TOML
cargo +1.100.0 build --release --locked --manifest-path "$base/acceptance/Cargo.toml" --bin r33-split
flock -x /tmp/nazo-state-round5-timing.lock taskset -c 0 python3 run.py "$base/acceptance/target/release/r33-split"
```

Measured executable SHA-256 ed88903f5d29787cedb5fea037613ac4597fc1fc355e148d32b4c85b93534a8d; measured main.rs SHA-256 f39daecf4caf4244f1f796417f251495fbcc724dcf0f56d52d847f433114e8fc. Raw JSONL and exact argv are included. results.csv contains row-level metrics; summary.csv and paired.csv give medians and same-key ratios.

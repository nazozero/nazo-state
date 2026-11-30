# Complete-path ablation benchmark

Generate source packages before building:

```sh
python3 research/persistence-regression/generate_variants.py
cargo build --release --manifest-path research/persistence-regression/bench/Cargo.toml
```

All five Nazo variants and all three external controls live in the same executable.
The candidate is a generated copy of the current production source; regeneration
is required after editing production. `generated/sources.json` records every input
and transformed source SHA-256. Capture that file together with the executable
hash before measurement. Generated packages are reproducible, ignored intermediates.

| Engine argument | Source |
|---|---|
| `baseline` | `306d40af3cbf2fa591ddc7735064078ce2000903` |
| `lazy` | Baseline, with only `durable.rs` from the prior candidate |
| `writev` | Baseline, with only `journal.rs` from the prior candidate |
| `prior` | `fea801e0e62a8936300f9520768d37836c7986ab` |
| `candidate` | Current working-tree `src` at generation time |
| `kevy` | Fixed `kevy-embedded = 7.0.0`; `Always`, manual TTL reaper |
| `redis`, `valkey` | Explicit `--server` executable; owned child, AOF `always` |

The previous public-operation harness is retained: single writes, atomic two-key
writes, mixed50, complete payload comparisons, exact cardinality and reopened
state, CPU, endpoint RSS/PSS, complete HDR counts, every worker's finish time,
and separate checkpoint/recovery intervals. Tx2 for Kevy requires one shard;
audited external failure-contract differences remain explicit in the output.

Default builds retain production `RandomState`. Every Nazo run records the full
key-to-shard mapping before measurement and again after reopen. Independently
randomized process mappings are not a controlled comparison of contention.

For the separate deterministic-topology diagnostic, build with `--features
fixed-hash`. This substitutes `BuildHasherDefault<DefaultHasher>` in generated
Nazo sources only. It uses the same fixed hasher across all five variants, while
preserving exact key equality, shard count, storage and persistence paths. It
does not modify production hashing, and diagnostic results do not establish
performance for production random mappings. Keep the default and fixed builds'
receipts and results separate; output identifies the hash mode.

`NAZO_PHASE_MARKERS=1` emits warmup, measurement and recovery boundaries to stderr
without adding per-operation work. These markers bracket the whole phase;
precise service measurements remain the existing per-call timestamps. Profilers
must exclude setup and recovery when making steady-state write claims.

For the separately built `diagnostic` feature, run the companion instrumentation
script after generating packages. It supplies each package's `__research_take`
function. The benchmark clears that thread-local state before each worker reaches
the ready barrier and collects it after each service timestamp. It reserves joint
sample storage before the phase and retains all 13-column samples grouped by
worker, with column names in the JSON. Inclusive totals overlap other fields;
they must not be added as if they were independent stages. Instrumentation alters
costs and batching, so diagnostic executions cannot replace ordinary timing runs.
All per-operation diagnostic code and storage compile out of normal builds.

CPU output retains the original whole-client-plus-server `/proc` tick accounting
and supplements it with `CLOCK_PROCESS_CPUTIME_ID` deltas at phase boundaries.
The latter covers the benchmark process and all embedded engine threads only;
it does not include an external RESP server. The two observations are labeled
separately so that their scopes are not confused.

The harness does not acquire the shared timing lock itself. The campaign runner
must hold `/tmp/nazo-state-round5-timing.lock` across setup, measurement and
teardown, and use a real filesystem directory when testing persistence costs.

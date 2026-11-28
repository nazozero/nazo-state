# Reproducible state-engine benchmarks

This is an independent Cargo workspace. It compares `nazo-state`, Kevy
Embedded 7.0.0 and a real Valkey server, and emits raw JSONL. Keep memory,
synchronous durability, byte workloads, typed integer workloads and TCP
pipelining as separate results.

## Build and run

The retained reference is Valkey 9.2.1, built with its default jemalloc allocator
and `BUILD_TLS=no`. A C toolchain and `make` are needed only for this reference,
not for the Rust engine. Build the pinned source archive outside the engine tree:

```sh
curl --fail --location https://github.com/valkey-io/valkey/archive/refs/tags/9.2.1.tar.gz -o valkey-9.2.1.tar.gz
echo 'fec5d34ac6f5c7f35cddcaae368734d8a789f1af2f7c29853e790f093d848d71  valkey-9.2.1.tar.gz' | sha256sum --check
tar -xzf valkey-9.2.1.tar.gz
make -C valkey-9.2.1 -j6 BUILD_TLS=no
```

```sh
cargo build --release --locked --manifest-path benchmarks/Cargo.toml
export VALKEY_SERVER=/absolute/path/to/valkey-server
benchmarks/target/release/nazo-state-bench \
  --engine nazo --workload mixed50 --threads 8 --shards 256 \
  --keys 65536 --payload 64 --warmup 1 --seconds 3 --repetitions 3 \
  > mixed50.jsonl
python3 benchmarks/scripts/summarize.py mixed50.jsonl > mixed50.csv
python3 benchmarks/scripts/summarize.py --medians mixed50.jsonl > mixed50-medians.json
```

`--help` lists all options. The binary starts and stops its own Valkey
process on a dynamically selected loopback port, in the same process tree
as the load workers. This also works in sandboxes where separate tool
commands cannot share a loopback namespace. It never connects to an
existing user database. Each repetition has a fresh engine and an owned
data directory that is removed when it finishes.

An explicit matrix runner preserves each repetition without collapsing
the raw data:

```sh
python3 benchmarks/scripts/run_matrix.py \
  --engines nazo,kevy,valkey --workloads read,mixed50,write \
  --threads 1,2,4,8 --shards 64,256,1024 \
  --seconds 3 --warmup 1 --repetitions 3 \
  --valkey-server "$VALKEY_SERVER" --output matrix.jsonl
```

Use `--cpus 0-7` on the matrix runner only when those CPUs are available;
the CPU affinity applies to the complete process tree, including Valkey.
Tune shard counts for **both** embedded engines. Valkey does not use this
option; `--io-threads` controls its I/O workers instead. Record the complete
host, filesystem, affinity, compiler and server version beside results.

### Interleaved study and supplementary shard comparisons

`scripts/study.py` interleaves engines and shuffles scenarios between
rounds. Its default is a **fixed 1,024 shards for both embedded engines**;
omit `--shard-config` for that study. Supplement it with `read-best`
(Nazo 256 / Kevy 64 shards, 1/2/4/8 workers) and `txn-tuning` (Kevy
1/64/1,024 shards, 1/8 workers). The latter checks whether all-shard
transaction costs are dominated by the selected shard count. These
separate phases do not replace the fixed-configuration results.

```sh
python3 benchmarks/scripts/study.py --phase core \
  --valkey-server "$VALKEY_SERVER" --output benchmarks/results/core.jsonl
python3 benchmarks/scripts/study.py --phase read-best \
  --valkey-server "$VALKEY_SERVER" --output benchmarks/results/read-best.jsonl
python3 benchmarks/scripts/study.py --phase txn-tuning \
  --valkey-server "$VALKEY_SERVER" --output benchmarks/results/txn-tuning.jsonl
```

Defaults are three rounds, 3 s measurement and 1 s warm-up. Add
`--plan-only` to write the `.commands.json` manifest without starting a
benchmark or creating its raw-results file. Each manifest records the
source/binary/script fingerprints, full supplied shard configuration,
resolved per-command options and exact invocation. Every measured row
also retains the executable's actual configuration.

The original comprehensive study used `scripts/full_study.sh`: three rounds of
2 s measurement and 0.5 s warm-up (5 s for synchronous durability), followed
by ten 30 s windows on each retained engine and a 60 s concurrent checkpoint
observation. The `pipeline` phase crosses depths 1/32/128 with Valkey I/O
thread counts 1/4/8. It therefore includes a fresh reference tuning study.
The independent `inline` phase compares the existing native `[u8; 64]` layout
with the reference engines on the same logical 16-byte keys and 64-byte values;
the canonical `core` phase continues to use `Vec<u8>` for Nazo. The special
`nazo-inline` benchmark adapter accepts only memory read/mixed50/write with
64-byte values. This does not restrict the production generic store's features.
Run the entire sequence with no concurrent local benchmark or build load:

```sh
study_dir=benchmarks/reproduction
bash benchmarks/scripts/full_study.sh "$VALKEY_SERVER" "$study_dir"
python3 benchmarks/scripts/confirm_variance.py \
  --reference "$study_dir/core.commands.json" \
  --freeze "$study_dir/full-study-freeze.json" \
  --output "$study_dir/variance-confirmation.jsonl" \
  --cpus "${STUDY_CPUS:-0-7}"
python3 benchmarks/scripts/report.py \
  --results-dir "$study_dir" --output-dir "$study_dir" --plots
python3 benchmarks/scripts/report.py "$study_dir/variance-confirmation.jsonl" \
  --expected-repetitions 5 --output-dir "$study_dir/variance-confirmation"
python3 benchmarks/scripts/summarize_stability.py --results-dir "$study_dir"
```

Choose an unused study directory. Raw samples, generated reports and plots
are local outputs, ignored by Git. The five-round confirmation supplements
the short-run matrix; it does not overwrite the original results. Plots require
Matplotlib; validators and CSV/Markdown summaries use Python's standard library.

For the serial-versus-grouped WAL A/B, build the current release benchmark
and run the historical source-only baseline with the same current harness:

```sh
python3 benchmarks/scripts/group_commit_ab.py --output "$study_dir/group-commit-ab.jsonl"
python3 benchmarks/scripts/summarize_group_commit.py --input "$study_dir/group-commit-ab.jsonl"
```

The independent thirty-minute observation can be rerun through the manual
`Extended retained-state observations` Actions workflow or
`scripts/stability_ci.py`. Download the generated artifacts if running its
summary script. See [key results and limitations](../docs/results.md).

The default CPU budget is 0–7; set `STUDY_CPUS` for another machine. The script
records binary/script/server hashes and every phase writes its command manifest.
It captures the source and Git HEAD before build, verifies them again after
build, and checks source/executable hashes at every phase and soak boundary.
Do not edit those inputs, replace executables or commit during measurement.
Documentation and analysis scripts are outside the frozen input set. Boundary
checks do not detect an input changed and restored inside one phase. An existing
freeze manifest is never overwritten: choose a new output directory for a rerun.
`soak-*.jsonl` retain one engine between windows but restart load/maintenance
threads between them. `checkpoint-soak.jsonl` records live concurrent writes,
checkpoint duration and WAL sizes, then verifies every value after clean reopen.
These finite observations must not be described as days of stability or as
hardware power-loss testing.

For a separately labelled preset study, `--shard-config PATH` reads JSON
of the form `engine -> workload -> shard count`, or maps worker counts to
shards. [`shard-config.example.json`](shard-config.example.json) shows both.
A worker-specific key such as `"8"` overrides `"*"`; a missing mapping
falls back to `--nazo-shards` / `--kevy-shards`. Counts must be powers of
two from 1 through 65,536. The two diagnostic phases deliberately fix
their advertised shard counts, overriding these defaults and presets.
`txn-tuning` samples every transaction; ordinary embedded phases retain
the normal sampling probability. Diagnostic phase rows remain separate
in the report rather than being silently combined with `core`.

## Operations and their meaning

All byte workloads use pre-generated 16-byte keys and one payload template
(64 bytes by default). Each overwrite owns a fresh payload copy in both
embedded engines. Reads borrow and consume length plus the first and last
byte; Kevy uses `get_with`, not an owned-copy API. Nazo hashing retains its
randomized default; Kevy retains its upstream hashing. No
application-specific data is used.

| Workload | One reported logical operation |
| --- | --- |
| `read` | A required byte-value hit |
| `mixed50` | Independently random 50% hit reads / 50% overwrites |
| `write` | Overwrite an existing byte value |
| `ttl_read` | A required hit with an active deadline; a one-hour margin avoids setup-dependent misses |
| `churn` | GETDEL followed by a TTL SET; this pair is deliberately not described as a transaction |
| `nx` | An atomic nonexpiring absent-only claim; only its winner releases with GETDEL; a rejected claim is a valid result |
| `incr` | Signed integer increment; native `i64` in nazo and numeric-command semantics in references |
| `txn` | Isolated +1/-1 across two distinct, existing integer keys |

`nx` reports won and rejected claims separately because contention changes
the amount of successful work. A successful claim is two primitive
operations; a rejected claim is one. `churn` reports pairs per second.
Neither may be relabelled as a primitive GET/SET rate. `txn` verifies total
conservation after measurement; `incr` verifies that the counter sum grew
by exactly the successful operation count. Read misses and malformed or
error replies are counted as errors and make the command fail.

`txn` is a successful-path memory comparison on valid integers:
nazo uses its affected-shard transaction, Kevy uses `atomic()` with one
shard and `atomic_all_shards` with multiple shards, and Valkey uses a
preloaded Lua script. Kevy's `atomic()` routes to shard zero, so it is
used only where every key belongs there. This does not equate their behavior on arbitrary callback,
command, or storage failures. Durable cross-shard `txn` comparisons are
rejected because equivalent crash atomicity has not been established.

For TTL workloads, a host thread invokes nazo `sweep(all shards)` and
Kevy `tick()` every `--maintenance-ms` (100 by default). Harness version 3
also drains Kevy's expired-key correctness queue through the public
`for_each_shard` / `take_expired_keys` APIs. The complete Kevy server uses this
queue for WATCH/derived-index invalidation; the state-only benchmark enables
neither feature. Its AOF logging and absolute TTL replay use independent paths.
Discarding the consumed keys is valid only for this configured contract, not
a general substitute for those consumers. All locking and destruction remain
inside measured maintenance. See the
[source audit](../docs/kevy-expiry-notifications.md).
Valkey's own
active-expiry cycle is configured to the corresponding `hz`. Algorithms
perform different amounts of work per cycle; their cost is part of the
measurement. Durable nazo also sweeps expired records from memory. Reclaiming
old journal bytes uses checkpointing, separate from memory reclamation.

## Durability

Use `--mode durable --keys 1024` for short sync tests. Nazo uses its
synchronous journal, Kevy uses `AppendFsync::Always`, and Valkey uses AOF
with `appendfsync always` and `no-appendfsync-on-rewrite no`. Dataset
initialization and warm-up are not included in timed throughput. No
EverySec/no-sync result is presented as a synchronous write result.

The storage device and filesystem matter. A process kill is not a power
failure, and a temporary or sandbox-backed filesystem is not evidence of
the behavior of a production SSD. Keep `tests/crash.rs` correctness results
separate from these timing results. The engine's durability promise rests
on the operating system and device honoring sync calls.

## Timing, sampling and resources

Every repetition starts from a fresh dataset and has its own untimed
warm-up. Workers rendezvous before the start timestamp. The denominator
is at least the requested window and extends to the last worker's actual
finish time, including operations that finish after the window. Saturation is a closed-loop
test: each worker waits for its operation before issuing the next one.

Key selection, read/write selection and latency sampling use independent
SplitMix64 streams. Sampling probability is `1 / --sample-every`, rather
than a periodic counter that could alias with an engine's reclamation
cycle. HDR histograms use three significant digits, and memory is bounded
by the representable duration range rather than the number of samples.
Every row retains the sample count and P50/P95/P99/P99.9. A low sample
count cannot establish a stable P99.9; increase duration or sample more.

Harness version 2 mixes each worker's initial seed before advancing
SplitMix64. Earlier worker seeds were short offsets of the same key stream;
their comparative timings are superseded and are not included in the retained results. New rows explicitly record
`harness_version >= 2`; do not merge them with old rows lacking the field.

Harness version 3 additionally fixes the reference maintenance omission above.
The initial version-2 formal run was stopped after finding unconsumed Kevy
expiry events. Its results are superseded; the final matrix was rerun with
version 3. See the [source investigation](../docs/kevy-expiry-notifications.md).
The earlier non-expiring shard tuning and Nazo-only group-commit A/B did not
exercise that missing consumer and remain useful within their own scope.

`--target-rate` schedules a fixed arrival grid across a bounded number of
workers. Rows include service time, latency measured from scheduled
arrival, scheduling lateness, offered arrivals and arrivals that could not
be issued before the end. This is a **paced bounded-worker experiment**;
it is not an unlimited independent arrival generator. In overload,
unissued arrivals must be shown beside latency. A small service P99 does
not mean the target rate was sustained. For low rates use
`--sample-every 1`.

`--pipeline 32` supports Valkey read/write saturation as a separately
labelled scenario. It reports command throughput and sampled **batch
completion** latency, not individual request P99. The request buffer is
reused, and every reply is checked. This lets Valkey amortize TCP costs;
its result must not be mixed with depth-one request latency.

CPU time is user plus system time from `/proc/<pid>/stat`, using the
actual `CLK_TCK`. Mean cores divide that delta by the measured interval.
RSS and PSS are sampled every 100 ms for the load process and Valkey
server, with both separate and combined values. Peak RSS from `/proc`
is labelled **lifetime** and includes initialization. Sampled measurement
peaks are separate. Null metrics mean the operating system did not expose
them. Client resources include the common key generator and histograms;
Valkey server resources are never omitted from total comparisons.

`--engine generator` performs no state lookup or mutation. It measures the
common key generator, scheduling, clock sampling and checksum path. Use it
to diagnose a load-generator ceiling when embedded reads approach this
rate. Its rows have `storage_comparison: false` and must not appear in an
engine ranking. NX rows also include accepted and rejected claims per
second, so contention-induced rejection cannot masquerade as useful work.

## Profiling

The non-timing reference characterization is reproducible with
`cargo run --manifest-path benchmarks/Cargo.toml --bin kevy_characterize`.
It prints normal `Err` rollback, caught-panic behavior, and routing of
`atomic` versus `atomic_all_shards` with eight shards. Its intentional
panic prints through Rust's panic hook and is caught by the experiment.

Builds retain release debug symbols. On a machine permitting hardware
performance events, profile one scenario at a time:

```sh
perf stat -e cycles,instructions,cache-misses,context-switches \
  benchmarks/target/release/nazo-state-bench --engine nazo \
  --workload mixed50 --threads 8 --seconds 10 --repetitions 1
perf record -g --call-graph dwarf -- \
  benchmarks/target/release/nazo-state-bench --engine nazo \
  --workload churn --threads 8 --seconds 10 --repetitions 1
```

Profiled runs are diagnostic runs, not timing samples in the comparison
table. Preserve denied/unsupported profiling outcomes rather than
inventing hardware-counter or flamegraph evidence.

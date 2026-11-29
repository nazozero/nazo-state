# Hardware observation and external byte-operation screen

The host-admission gate remains blocked; see `../hardware-review.md` and
`admission.json`. All timing on this guest is exploratory.

## Admission and one-process receipt

From the repository root:

```sh
python3 research/round5-integrated/hardware/admission.py \
  --output /tmp/round5-admission.json
```

The tool performs nonprivileged per-thread perf-event access probes and a
temporary affinity check, restores the original mask, and preserves exact errors.
It never supplies a fake physical-reservation receipt.

`run_observed.py` launches an executable after `--`, records resource observations
and enforces a cooperating-campaign lock. Give `--source` for each desired source
file when using it directly. A completed short process may have too few memory
samples; this is recorded rather than inferred from unrelated runs.

## Reference screen

`external/` uses Rust 1.100.0 / Edition 2024 and direct source references to the
baseline adapters. It supports volatile ordinary byte reads, 50/50 mixed access,
overwrites and live-TTL reads. Root semantic tests and the specialized native
driver cover exact misses, expiry, native ownership, transactions and recovery.

The driver accepts the baseline CLI. `ROUND5_VARIANT=joint`, `joint-cached`,
`route-cached`, `single`, `packed`, `inline-eager`, `inline-lazy`, `side-eager`, or
`side-lazy` with `--engine nazo` selects a candidate. Single and Packed select
the one-owner witness and compact explicit witness controls. The four gate modes
use the same 48-bit fingerprint/anchor family, with inline or side `u64` storage
and eager or lazy maintenance. Their HORIZON flags are 1, 2, 3 and 4 respectively;
all pre-gate modes keep HORIZON=0. Otherwise `--engine
nazo|kevy|valkey|generator` chooses the reference. Four environment arguments make
the finite screen explicit:

- `ROUND5_OPS`: measured operations per worker.
- `ROUND5_WARMUP_OPS`: separate warmup operations per worker.
- `ROUND5_LATENCY=0`: throughput pass without operation timers.
- `ROUND5_LATENCY=1`: separate pass timing every operation.

The inherited CLI's `seconds`, `warmup`, `repetitions`, and `sample_every` do not
control the finite screen. They are listed as unused in every output. Repetition
and randomized order belong to `external_matrix.py`.

The matrix requires a clean committed source tree for the measured files. It
builds exact Rust 1.100.0 offline, binds source and binaries before/after, and
never overwrites nonempty result directories. Supply an available Cargo cache
and an actual Valkey binary; no machine-specific cache path is hard-coded into
the Cargo dependency manifest.

An initial discriminator after committing the source is:

```sh
python3 research/round5-integrated/hardware/external_matrix.py \
  --output research/round5-integrated/hardware/results/c1-candidates \
  --scratch /tmp/round5-c1-candidates \
  --cpus 0 --threads 1 \
  --engines joint,joint-cached,route-cached \
  --workloads read,mixed50,ttl_read --keys 4096 --shards 16 --payload 64 \
  --repetitions 3 --ops 200000 --warmup-ops 20000 \
  --cargo-home /path/to/available/cargo-cache \
  --valkey /path/to/valkey-server
```

Use a separate empty output/scratch directory with
`--engines baseline,kevy,valkey --workloads read,mixed50` for the common byte
reference tier. Add `--latency` for a separate all-operation latency campaign;
never mix its throughput with the no-timer campaign.

The later matrix supports `--valkey-ops` so the slower deployment tier can use a
declared shorter request-stream prefix while remaining interleaved with native
engines. A targeted throughput pass can use `--ops 5000000 --valkey-ops 200000`
and `--threads 1,4 --cpus 0,1,2,3`. For each case, the first N listed logical CPUs
are allowed for N workers. The Valkey server and its clients share that same
budget; there is no extra server CPU. Individual workers are free to migrate
within the mask. This does not establish physical-core count or host reservation.
Every compact row records its actual operation count and allowed mask. A separate
latency pass uses at least 100,000 operations per worker for every engine; it
retains per-worker and pooled within-run tails without pooling repetitions.

The final engine set is chosen after the native witness/TTL discriminators and
correctness review. Adding a supported adapter does not imply it has passed that
selection. C1 used an enum-dispatch Baseline wrapper; the revised driver uses the
same monomorphic wrapper shape as the candidate. That benchmark change prevents
interpreting absolute C1/later differences as algorithm gains.

The same seed yields the same request stream prefix per worker across engines.
Native randomized hash secrets are separate construction choices; exact cell
geometry is controlled only in the specialized within-process ablation. Every
matrix row retains actual operation count, worker progress, timing, sampling,
resource and error evidence. On this guest the generic wrapper's descendant
discovery is incomplete; use the driver's explicitly known client/server endpoint
RSS/PSS, not wrapper fields as total-process peaks. The compact rows are the
retained data; raw wrapper receipts remain in scratch. C1's defect and its exact
scope are preserved in `C1_RESULTS.md` and `results/c1-resource-corrections.json`.

Only one cooperating timing campaign may run at a time. Other agents must pause
compilation, exhaustive checking and their own benchmarks during a retained run.
That coordination reduces local interference but cannot establish host exclusivity.

`summarize_external.py MATRIX_DIR... --output-prefix OUTPUT` derives JSON/CSV
summaries only from complete unchanged-binding matrices. It checks operation
errors, worker progress, all-operation sample counts and equal-prefix checksums.
Separate binaries and throughput/latency modes stay separate. Latency summaries
are medians/ranges of each run's quantiles, never quantiles of pooled repetitions.
Memory is recomputed from the explicit client/server endpoints; generic wrapper
memory is excluded. The script reproduced all 15 C1 timing and endpoint-resource
summary configurations from the preserved raw rows, without a new timing run.

## Existing validation

`external-smoke.json` contains 18 adapter-only smoke cases: six engines/variants,
read/mixed50/live-TTL, two workers, 64 keys. The 2,304 operations had zero errors
and matching checksums. All smoke timing was discarded. This receipt does not
replace the prototype's full-state correctness tests.

`external-smoke-c4.json` adds 12 cases for the four gate modes and the
monomorphic Baseline/Packed controls, ordinary read/mixed50, two workers and
64 keys. Its 3,072 operations and 768 warmup operations completed with zero
errors and matching workload checksums. It binds the actual debug executable
and current pre-freeze source hashes; all timing was discarded. The optimized
retained campaign must bind its own later frozen source and release executable.

## Retained C4 results

`C4_RESULTS.md` covers 294 native throughput rows and 84 separate native latency
rows at source `095bd6835349a3b89d384cc74752695ceefed2ff`. Compact side gates
strongly reduce the complete expiry-cycle cost in this build, while ordinary
scalar throughput still favors Baseline. Lazy repair helps strictly extending
renewals but loses some expiry-observation comparisons to eager maintenance.

`C4_EXTERNAL_RESULTS.md` covers the predeclared 72 throughput and 72 separate
latency rows from `C4_EXTERNAL_PLAN.md`, all at that same source checkpoint.
All 774 million measured operations and 7.2 million warmup operations completed
with zero operation errors. Both passes share exact source and executable
bindings. `results/c4-external-summary.json` and `.csv` retain all 48 configuration
summaries and ranges; `results/c4-external-validation.json` independently checks
totals, masks and sample counts. Kevy has the best ordinary read-throughput
medians, Baseline the best mixed medians. No general external advantage is
established. Actual optimized native/external execution paths are retained in
`codegen-c4-internal.json` and `codegen-c4-external.json`.

## Retained C5 results

`C5_RESULTS.md` covers 240 native throughput and 60 native latency rows at
`a1d8df5bbb353763d6b5a298525d4c63bb06053f`, with matched boxed/arena inline and
side gates. The arena coordinate helps the prepared workload; ordinary scalar
access remains slower than Baseline. The current prepared comparison also
changes handle-array stride from 48 to 40 bytes, so it does not isolate directory
bypass alone. A future 32-byte matched-handle control and direct ordinary-read
control are explicitly unimplemented. The deterministic prepared trace's cold
resolution counts are retained separately from hardware event claims.

`C5_EXTERNAL_RESULTS.md` covers the fixed 60 throughput and 60 separate latency
rows from `C5_EXTERNAL_PLAN.md`: 621 million measured operations and six million
warmup operations, zero operation errors. Both passes share all 49 source-file
bindings and the same actual executable. Their 36 checksum accounting groups
contain 24 multi-engine comparisons and 12 Valkey-only shorter-prefix singleton
groups. Complete raw rows, all 40 configuration summaries and independent
validation remain under `results/c5-external-*`. Arena ordinary-byte throughput
does not beat its boxed control or provide a general advantage over Baseline
and Kevy. Actual optimized paths are retained in `codegen-c5-internal.json` and
`codegen-c5-external.json`; physical admission remains blocked.

# Open/recovery and checkpoint: separate cold-path protocol

**Status: executed and independently audited.** The fixed serial baseline and
S3 were built with actual Rust 1.100.0. `results/cold-final/` retains all 16
successful preparations and 144 successful measurement processes, including
full-value oracles, exact ACK counts, paired repetitions, file inventories and
raw memory samples. The independent audit parsed metadata and samples only;
it did not scan database images or rerun workloads. See
[AUDIT_COLD.md](../parallel-batched/AUDIT_COLD.md) and its machine-readable
[audit](../parallel-batched/audit/cold-independent.json).

A separate, bounded checkpoint-memory addendum reused the two prepared
4,096-ACK snapshot cases (64 B and 4 KiB), the same ELF files and three fresh
processes per engine: all 12 passed. See
[AUDIT_CHECKPOINT_MEMORY.md](../parallel-batched/AUDIT_CHECKPOINT_MEMORY.md)
and [its audit](../parallel-batched/audit/checkpoint-memory-independent.json).
That addition quantifies one statically confirmed snapshot-copy concern; it is
not mixed into the original 144 processes or the hot throughput comparison.
The executed cold matrix compares baseline and the fixed 48-byte S3 format;
it does not measure a pre-format-fix version.

The questions are quantitative and separate from the hot-operation screen:

1. How does a fixed amount of acknowledged WAL history change open time and
   peak process memory for the serial baseline and two-log candidate?
2. Does recovery memory track the live keyspace, the largest record, or the
   entire historical log? Use two history lengths with the same live key count.
3. What extra wall time, files, logical bytes, and allocated blocks does an
   explicit checkpoint require? Does a checkpointed image reopen differently?
4. Did the format-integrity fix change any of these costs? A build from before
   that fix and a build from after it may be added as separate variants.

The old experimental lane header was 40 bytes; the fixed header is 48 bytes.
These two experimental formats are **not mutually readable**; no migration is
implemented. The old header is rejected by the fixed decoder, and the old
decoder rejects the longer header.
Each source variant prepares **its own format** from the same logical history.
Do not feed an older experimental image to a newer constructor and call an
expected format refusal a recovery-performance result.

## Workload and fixed semantics

| Dimension | Default | Purpose |
|---|---|---|
| Payload | 64 B / 4 KiB | Match the two primary durable-write sizes |
| Successful ACKs | 4,096 / 32,768 | Grow history while keeping live state fixed |
| Live keys | 1,024 | Separate replay history from resident keyspace |
| Callers | 4 | Populate independently scheduled lanes; identical per-key histories |
| Shards | 256 | Same setting for every source/engine variant |
| Image | WAL history / completed checkpoint | Test both recovery routes |
| Repeats | 3 fresh processes per pass | Retain each result; compare paired medians |
| Cache policy | Explicit preread of every engine file | Warm file cache; isolate parsing, validation, reconstruction and required syncs |

Each caller owns a disjoint fixed key subset and cycles through it in order.
Every update changes the complete deterministic payload. Every API call must
return success before preparation can finish; there are exactly the requested
number of ACKs and no in-flight tail. All callers join before any image is used.

All variants therefore have the same key identities, per-key update sequence,
final values, ACK count and live key count despite different independent-log
interleavings. Preparation and every observation verify **all bytes** of every
value. The emitted FNV digest is a convenient comparison token after that exact
oracle; it does not replace the full-byte verification with a hash assumption.

Preparation is not a benchmark. Its elapsed time is deliberately not used as a
hot throughput, open-time or checkpoint-time result.

## Measurement boundary

| Pass | Measured interval | Excluded work |
|---|---|---|
| `open/time` | `open_with_shards` or `open_parallel_with_shards`, including their actual verification, replay, repair checks and required file/directory syncs | Spawn, arguments, handshake, file preread, final full-value oracle, Drop |
| `open/memory` | Same constructor, externally observed through `/proc/PID/smaps_rollup` and `status`; the store remains resident at the end | Oracle allocations and later destruction |
| `checkpoint/time` | One public `checkpoint()` call, including serialization, replacement, directory syncs and lane clearing | Image copying, prerequisite open/recovery, handshake and final oracle |

Every observation runs in a newly spawned process. There is no retained heap
from the data-generation process. Every checkpoint observation starts from its
own private copy of the same prepared image, so the first checkpoint does not
shrink the input for later repetitions. The copy and its prerequisite open are
outside the checkpoint timer.

Primary wall-time comparisons use **the unobserved time passes**. Polling
`smaps_rollup` can perturb a process, so memory-pass wall times are retained as
diagnostics but must not be substituted into the timing comparison. Checkpoint
wall time is never mixed into the durable-write throughput matrix.

### What “peak memory” means here

- `rss_kernel_hwm_after_kib`: kernel `VmHWM`, the process's observed RSS high
  water. A fresh process limits history to startup plus this open; the reported
  pre-open `VmHWM` makes that boundary explicit. It is not claimed to be a
  resettable phase-only RSS counter.
- `pss_peak_sampled_kib`: maximum observed PSS during the open interval, with a
  nominal 1 ms sampling interval. **PSS has no exact peak counter in this
  protocol.** This is a sampled lower bound; a short transient can be missed.
- Raw samples, sample count, requested interval and maximum actual sample gap
  are retained. Pre-open and resident post-open RSS/PSS are also reported.
- The full-value oracle starts only after the sampler stops, so its expected
  value allocations do not create an apparent recovery peak.

“Cold path” denotes lifecycle work, not cold physical media. The default has an
explicitly warmed file cache, and `--cache uncontrolled` records the absence of
that conditioning. No global `drop_caches`, filesystem remount or durability
relaxation is used. A true storage-cold study would be a distinct experiment.

## Reproducing the isolated builds

This is an isolated research binary. It links the **same actual library** via a
path dependency, and compiles in release mode with ThinLTO, one codegen unit and
Rust **1.100.0**. `parallel` is a harness feature so the identical probe can also
compile against the fixed baseline, which has no parallel constructor.

Set `CARGO_HOME`, `RUSTUP_HOME` and `PATH` to the available cached Rust toolchain.
`--cargo` expects the rustup Cargo proxy, as used by the primary harness. Then:

```bash
python3 research/parallel-cold/build.py --source /absolute/path/baseline
python3 research/parallel-cold/build.py --source /absolute/path/candidate --parallel
```

An optional pre-format-fix checkout is built the same way with `--parallel` and
its own `--target`. The builder copies only the three isolated harness inputs
into the requested source checkout; it does not modify production code.

Each build receipt fixes the compiler, feature set, Git head, hashes of all
library inputs and probe inputs, build flags, and resulting executable hash.
A `RUSTC` override inherited from the shell cannot silently select a different
compiler: the builder resolves the 1.100.0 toolchain and passes its exact
`bin/rustc` to Cargo. Compiler wrappers must be unset; both the inherited and
effective compiler settings are recorded.
A source change during compilation prevents receipt publication. `Cargo.lock`
versions/checksums were inherited from the fixed primary harness; no new
third-party dependency family is introduced. Both fixed builds subsequently completed successfully; their receipts record
the actual compiler and ELF identities used for the completed matrix.

The static review also checked the public constructor/read/checkpoint APIs and
the per-key expected-version arithmetic. It added early rejection of invalid
shard counts, duplicate cases and unsupported engine names, and preserves the
original `/proc` error if sampling fails before the sampler thread starts.
The review was the initial preparation stage. Successful builds and completed
measurements are now recorded separately in the receipts and audits above.

## Plan first; execution is explicit

Without `--execute`, this command only prints a plan and creates no data:

```bash
python3 research/parallel-cold/run.py \
  --variant baseline /absolute/path/baseline/target/parallel-cold/build.json serial \
  --variant candidate /absolute/path/candidate/target/parallel-cold/build.json parallel \
  --out /absolute/path/cold-results
```

Add `--execute` only after the main hot-path measurements have finished. Both
builder and runner acquire `/tmp/nazo-state-round5-timing.lock`. The output
folder must be new; existing datasets/results are never overwritten.

For a smaller first check, use `--acknowledged 4096 --rounds 1`. To compare the
format fix, add a third `--variant before_fix BUILD_JSON parallel` built from a
frozen pre-fix source. To detect general constructor dispatch overhead, the
candidate's `serial` mode can also be named as a separate variant.

Optional `--cpus 24,25,26,27` must name CPUs allowed in the current environment.
The child affinity, environment, filesystem, warm/uncontrolled cache policy,
source fingerprints and every exact command are retained. Variant order is
reproducibly shuffled within each round; results are never run concurrently.

## Outputs and acceptance interpretation

- `observations.json`: every independent process, its phase wall time, raw
  receipt path, file count, directories, logical bytes and allocated bytes.
- Per-observation `receipt.json`: handshake, measured result, full-value oracle,
  timestamps, exit status, before/after file inventory and memory statistics.
- `memory_samples.jsonl`: every raw RSS/PSS observation.
- Prepared image receipts: exact ACK count, final-value oracle and file inventory.
- `summary.json`: per-variant/per-case median open wall time, checkpoint wall
  time, RSS high water and sampled PSS peak. All individual repetitions remain.

Report absolute values and paired candidate/baseline ratios for each payload,
ACK count and image shape. File counts and allocated blocks are part of the
cold-path cost, even when they are not large enough to move the wall timer.
Three repetitions do not justify P99/P99.9 claims. A sampled PSS maximum must be
labelled as sampled, and the separate memory-pass timing must remain separate.

A useful falsifiable check is whether increasing history 8× at fixed live state
causes proportional additional recovery RSS/PSS. That would contradict the
intended streaming merge memory behavior and warrants inspection. Increased
open time alone is expected when the two-log implementation validates logs in
one pass and merges them in a second; measure that price explicitly rather than
hiding it in, or treating it as, a hot-write throughput result.

## Bounded checkpoint-memory addendum

The original matrix samples memory during `open`, and measures checkpoint time
in separate processes without a sampler. It therefore cannot exclude an
additional transient during checkpoint. Static review found the live keyspace
and the `durable.rs` encoded snapshot still resident when
`ParallelJournal::encode_control` allocates and copies another complete encoded
snapshot (40 bytes of control header plus the payload).

`CHECKPOINT_MEMORY_PLAN.md` and `checkpoint-memory-plan.json` were saved before
the bounded addendum executed. `checkpoint_memory.py` reused only the prepared
`p64-n4096-snapshot` and `p4096-n4096-snapshot` inputs. Every observation used its
own copied input, a warm file cache, the original full-value oracle, and the
original cold ELF. All 12 processes ran sequentially under the timing lock.
There were no Rust or production-source changes and no re-preparation.

The phase is explicitly `checkpoint`. Derived `after_phase` fields refer to the
end of checkpoint; the helper's older raw `after_open` field names are preserved
as historical schema names only. Pre-phase `VmHWM` already includes startup and
prerequisite open. PSS remains a sampled lower bound; all 152 samples are
retained, with maximum actual gap 3.096025 ms.

For the 4 KiB input, S3 minus serial sampled PSS peaks were +32, +80 and +64 KiB.
This observed relative process peak does **not** disprove the additional full
snapshot buffer of roughly 4 MiB plus metadata. Allocation lifetimes and a
process's sampled peak are different quantities; the experiment does not
attribute the difference to a particular allocator mechanism or set a peak
memory upper bound. Its wall times are diagnostic only. The complete values,
source locations and limitations are in the checkpoint-memory audit above.

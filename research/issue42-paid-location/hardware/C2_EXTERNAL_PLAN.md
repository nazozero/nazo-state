# C2 external byte-path discriminator

New source and new trace; do not combine these observations with the C5
all-`x` payload campaign. No C1/C5 matrix is replayed to select favorable runs.
The objective is the lowest complete execution cost under equal byte-operation
semantics. Established implementations are controls and may be preferred.

## Implementations and semantics

One optimized Rust **1.100.0 / Edition 2024** executable contains Baseline,
boxed H4 with `read_direct`, arena H4 with `read_direct`, direct native H4,
a grouped native Swiss control with target group occupancy 64,
and pinned **Kevy Embedded 7.0.0** with its shortest public borrowed-read and
owned-write paths. All native variants have the same 16-shard default.
Kevy uses manual maintenance; no background expiry reaper is started.

The public workload is borrowed bytes or overwrite existing bytes. This does
not establish equivalent non-Clone native ownership, cross-key transactions,
expiry removal, recovery or synchronous persistence for Kevy. Native semantic
contracts are independently checked in their crate tests.

- 65,536 exact 16-byte keys; 64-byte payloads.
- `read`, `mixed50`, `write`, `ttl_read`; `ttl_read` means live TTL checks, with
  a lifetime exceeding one hour. No deadline intentionally becomes due.
- 1 and 4 workers, on respectively the first 1/4 declared logical CPUs.
- Uniform distribution, and the inherited Config hot distribution: 90% of
  selections use the first 64 keys; 10% select from all 65,536 keys. Both
  choices still consume the existing Config RNG sequence.
- Each configuration: three shuffled repeats, seed `20261129 + repetition`.
- Throughput: 3,000,000 operations/worker, without per-operation timers.
- Tails: separate 100,000 operations/worker, timing every operation. Report
  P95/P99/P99.9, sample count and maximum per run/worker and within-run pooled
  workers. Never pool separate repeats or use throughput reciprocal as latency.
- Warmup: 20,000 operations/worker with separate seed offset `0xabcdef`.

The phase wall interval includes start/finish barriers. RNG key/operation
selection is included in throughput and precedes the per-operation timer.
Key/payload-table address selection and the actual engine operation are inside
the timer. Tail observations are closed-loop operation durations, with no
arrival-process or general service-latency claim and no timer subtraction.

## Deterministic trace and complete-state oracle

Payload targets are prebuilt in one contiguous input table:

Start with `byte(key_index, offset) = (131*key_index + 17*offset + (key_index>>8)) mod 256`,
then overwrite bytes `2..10` with the full eight-byte little-endian key index.
The targets are therefore injective in the key index. The original periodic
byte family alone was not injective; its author smoke is retained as historical
validation, and the corrected source receives a final complete semantic smoke.

Every initial payload differs from its target at byte 1 by XOR 128. Reads
consume length/first/last byte, whose values do not change when any writer
stores the target. Payload width is at least 11, so the unique identity bytes exclude both read
endpoints and the byte-1 mutation marker. Each overwrite copies the
complete target for its requested key. Concurrent overwrite order therefore
cannot change the expected endpoint checksum or the final logical contents.

An untimed shadow traversal separately recreates every worker's selected keys
and operation choices. It derives read/write counts, endpoint checksums and
trace digests. Warmup and measured phases contribute to one expected written-key
bitmap. After all workers finish, every key is read and **every payload byte**
is compared with its exact expected target/initial state; total resident count
must also equal the key count. This detects missing/no-op writes and incorrect
final key/value state, rather than only checking aggregate lengths. Read
checksums alone do not prove arbitrary correctness; separate native/collision
and Kevy semantic tests remain necessary.

All implementations pay the same trace/key/payload address work. Target-input
construction, engine initialization and native destruction are reported
separately. A typed byte API's `Vec` allocation and Kevy's internal byte copy
are charged inside writes. Setup/validation are outside the phase CPU interval.

## Resources, source admission and retention

Before any retained run: commit all measured source; bind root Cargo/lockfiles,
root `src` (including imported journal), reused benchmark Config/resources/Kevy
reference source, all four experimental native crates, shared lifecycle source, executable
source, runner, plan, and actual ELF SHA-256. Inspect actual optimized paths.
The runner rejects an uncommitted source, nonempty output, mismatched actual
binary, wrong configuration, nonzero error, failed shadow oracle or a final
state differing between matched engines. It stores a failing observation
before stopping. Every successful per-run aggregate remains in compact JSONL.

CPU uses CLOCK_PROCESS_CPUTIME_ID immediately around the measured barriers,
with procfs memory bookkeeping outside that clock interval. The coarser procfs
CPU delta remains a separately labelled enclosing observation. RSS/PSS endpoints and whole-process sampled/high-water
observations have different scope; neither is allocator live bytes. The
single-process engines have no Valkey server/descendant census ambiguity.
Retain setup/drop observations and validation duration separately. Do not
infer allocation bytes from Rust type sizes or endpoint RSS.

The #35 physical reservation/topology and PMU gate remains unresolved. All
results are exploratory shared-guest observations. Native elapsed performance
and conditional byte-path ranking are not an instruction/cache/coherence count
or a hardware-isolated universal claim.

## Reproduction

Use `external_matrix.py --output <empty> --scratch <scratch> --cargo-home
/workspace/scratch/f24e11454917/toolchain/cargo` with the defaults for throughput.
Use a new empty output plus `--latency --ops 100000` for tails. The recorded
manifest is authoritative for any intentionally selected smaller submatrix.
The build uses the exact compiler, `--offline --locked --release`, LTO thin and
one codegen unit. Smoke validation runs are separate and retain no timing.

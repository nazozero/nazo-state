# Non-author source review: C2 external byte paths

Date: 2026-11-29. Reviewer: theory/source agent, not the external harness
author. The reviewer participated in the grouped Swiss design discussion and
reported the two validation/CPU-boundary corrections below. This is an internal
non-author source review; it is neither an external independent performance
certification nor an execution receipt. No timing matrix was run by this
reviewer.

Scope: `hardware/external`, its adapters, `external_matrix.py`,
`external_smoke.py`, `C2_EXTERNAL_PLAN.md`, the imported Config/resource/Kevy
reference paths, and the relevant pinned Kevy 7.0.0 implementation paths.
Native engine invariants are reviewed separately in the C1, direct-native and
grouped Swiss source reviews.

## 1. What is actually comparable

The measured operation is a borrowed byte read or an overwrite from a borrowed
byte slice into owned engine storage. Baseline and the four research variants
store `Vec<u8>` and pay `payload.to_vec()` inside the measured adapter call.
The ignored old Vec returned by native insert is also destroyed before that
adapter returns. Kevy's public `set` takes a borrowed slice, copies it to an
owned Vec inside the shard write guard, and uses its owned native set path.
Allocation placement relative to the lock differs; that is part of the actual
public path being compared, not work to remove from one engine's accounting.

All five native variants receive the same configured shard count. Baseline
uses its existing ordinary `read`; Box/Arena use the newly strengthened
`read_direct`; direct-native and grouped Swiss use their own direct read paths.
`run<B: ByteEngine>` is generic and dispatches once on engine selection. There
is no trait object or prepared query in the operation loop. Source-level
monomorphization is not a substitute for inspecting the final linked ELF.

The pinned Kevy source confirms `get_with` takes the shared shard lane under
default no-eviction configuration and calls `get_shared_with` under that guard.
Its string/ArcBulk branches lend the bytes directly to the callback. The harness
does not select `get`, which would materialize an owned read result. Manual TTL
maintenance returns no reaper thread. Nonexpiring reads need no cached clock;
live TTL reads use the uncached expiry path. These checks concern this exact
7.0.0 dependency and selected features, not a claim about later releases.

The admitted TTL workload only reads entries whose lifetime exceeds an hour;
no deadline is intentionally reached. Thus differences in finite deadline
representation or reclamation policy do not alter the expected results of this
screen. It does not establish equivalent precise expiry/removal behavior,
non-Clone native ownership, declared-key transactions, recovery, or synchronous
persistence for Kevy. Those remain distinct contracts and experiments.

## 2. Trace, observable state and concurrency

Each worker has a key RNG and a separate operation-choice RNG. Both the measured
and shadow traversals initialize them with the same wrapped seed arithmetic,
including worker and warmup offsets. Every iteration consumes an operation coin
even in an all-read or all-write workload. The inherited hot selector consumes
one additional RNG draw, selects its hot range on 90% of choices, and otherwise
selects the whole key space. The Rust shadow and separate Python smoke oracle
match those details rather than accidentally defining a different hot trace.

For key i let T_i be its prebuilt target and I_i its initial payload. The only
difference between I_i and T_i is byte 1 XOR 128. Every write to i stores T_i.
Consequently, after any interleaving of successful guarded operations,

    final(i) = T_i if any warmup or measured operation writes i; otherwise I_i.

This endpoint is independent of writer order. The timed read observes length,
first byte and last byte; all three are equal in I_i and T_i. Its expected result
is therefore also independent of a concurrent writer's linearization point.
This supplies an exact deterministic oracle for the admitted observations
without serializing the workers or maintaining a shadow engine inside timing.

After both phases, the harness reconstructs the written-key bitmap and compares
every byte at every exact key with that endpoint, then checks resident count.
The reported state digest is computed only after the full comparison succeeds;
it is not used as a probabilistic substitute for the comparison. The runner also
matches complete shadow summaries and final-state fields across corresponding
engine runs, excluding only validation duration.

The oracle has deliberate limits. The timed read's endpoint checksum is not a
proof of every interior byte observed at every intermediate instant. Repeated
writes of an already installed target are observationally idempotent. A skipped
redundant write can leave the permitted final state unchanged. Full final-state
validation and separate engine semantic tests jointly support this screen;
neither is described as a general linearizability checker or exhaustive engine
proof. The trace digest comes from the untimed shadow, not an instrumented log
of every operation actually performed.

## 3. Corrections raised during this review

**Payload identity.** The first proposed target formula
`(131*i + 17*j + (i>>8)) mod 256` produces only 256 distinct full-row patterns.
For example, indices 0 and 32001 have identical targets at every offset. Full
final-byte comparison was still performed correctly, but such equal payloads
weakened detection of wrong-key substitutions. The accepted correction embeds
the little-endian u64 key index at bytes 2 through 9 during setup and requires
payload width at least 11. Those bytes avoid the marker and both observed
endpoints. The default 65,536-key input therefore has pairwise distinct targets,
with no extra per-operation generation or decoding cost. Both shadow-oracle
implementations must use the same final payload definition.

**CPU boundary.** The initial code used the difference between two
`resources::usage` CPU fields. That helper reads `/proc/pid/stat` before reading
status and smaps. Its first memory sample was therefore included in the CPU
delta but excluded from the wall interval. The accepted correction uses
`CLOCK_PROCESS_CPUTIME_ID` immediately around the measured barriers, outside
procfs memory sampling. The coarse enclosing procfs delta remains separately
named. Process CPU time counts scheduled user/system work, not elapsed blocking
time, hardware instructions, cycles or cache traffic.

## 4. Throughput and tail boundaries

Workers initialize RNGs and reserve sample capacity before the ready barrier.
The phase begins after all workers are ready and includes start/finish barriers.
Its operation-count denominator is the sum of per-worker attempts minus reported
errors. RNG generation, choice and ordinary loop bookkeeping are paid in the
throughput interval. Input-table generation, engine initialization, shadow
replay, validation, quantile sorting and engine destruction are outside it and
have separately named observations where applicable.

The tail pass timestamps every operation. RNG/operation selection precedes its
timer; key and target-table address selection and the complete engine call are
inside it. Appending the resulting duration and checksum bookkeeping follow the
ending timestamp. Quantiles use nearest rank with no timer subtraction. Each
worker and the within-run pooled worker set have explicit sample counts; P99.9
is emitted only with at least 100,000 samples. Separate repeats remain separate.
These are closed-loop operation durations under the stated harness, not
arrival-process response times or reciprocal-throughput latency estimates.

CPU endpoints use the process CPU clock and bracket the barriers; they do not
include setup/validation/drop. The separate procfs delta encloses additional
endpoint bookkeeping and retains its tick resolution. Endpoint RSS/PSS,
whole-process sampled RSS/PSS and the process high-water observation have
different scopes. None is allocator live bytes or an exact allocation census.
The whole process also retains input tables, worker sample buffers and other
harness state. Tail and throughput memory observations therefore cannot be
silently substituted for one another.

## 5. Admission, retention and interpretation

The matrix runner source-binds root Cargo/lockfiles and source, imported
benchmark paths, all four research native crates, the external crate, its plan
and runner, and the observer. It refuses dirty measured source, builds with the
exact Rust 1.100.0 release toolchain and locked offline dependencies, records the
actual ELF digest, and checks it before/after every observed run and at campaign
completion. Final optimized-code inspection remains an explicit pre-timing
gate; this source review does not manufacture that receipt.

Each of the three repeats has a predetermined shuffled order. A matched group
is indexed by repeat, worker count, workload and distribution. The runner checks
configuration, success counts, shadow agreement, final-state agreement and tail
sample counts before admitting a row. It writes and flushes every aggregate row
before stopping on a rejected observation. Prior retained outputs are not
overwritten. Use a dedicated scratch receipt directory per campaign so a
wrapper failure before writing its receipt cannot be confused with an older
receipt of the same numbered name. The parent/source admission and actual
binary binding remain required even when a smoke check passes.

Native RandomState placement seeds are independently generated by each process;
equal operation traces do not mean identical hash placement or contention.
Kevy also uses its own native hash/router and lock implementation. These are
whole public byte-path comparisons, not isolated causal measurements of one
gate arithmetic instruction. Existing #35 physical reservation/topology and
PMU admission remain unresolved. Every resulting time/resource observation is
exploratory on the shared guest; this review does not promote it to a universal
ranking or a hardware-event claim.

## 6. Execution evidence boundary

The earlier author receipts contain 80 original-engine smoke cases and 16
grouped-Swiss cases, each passing against a separate Python trace/state oracle.
They bind different earlier ELF digests and remain historical evidence. They
are not relabeled as this reviewer's tests, and they do not validate a later
binary by implication. The refreshed `hardware/external-smoke-final.json`
contains all 96 cases for the corrected source, all passed. It binds the debug
ELF `69da5f4374aae487521beb9add51e74ab4f2aadcc79bf1fa661518c690a6e1c6`
and 69 source files, with unchanged before/after bindings. This reviewer checked
all 69 file hashes against the current files and checked the debug ELF digest;
no mismatch was found. That is a verification of the author's receipt binding,
not a new reviewer execution of its tests. A later release ELF still needs its
own build, optimized-code inspection and timing-source binding.

At the reviewed algorithmic level, no remaining blocker was found for the
stated byte-path contract. Final source binding and smoke status are recorded
in the accompanying review receipt; throughput, tail and hardware-ranking
claims require their separate admitted observations.

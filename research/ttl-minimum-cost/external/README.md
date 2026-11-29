# Public byte TTL controls

This independent research workspace compares complete in-memory TTL calls, with
one application thread and 256 shards in each engine. It does not change any
production source. It supplies the competitor control for live renewal,
cancellation and remaining-TTL queries; the sibling `controls/` experiment addresses expiration-index
components, and `bench/` addresses the other complete-store workloads.

## Compared paths

| Engine | Renewal of a live finite key | Cancellation of that key | Remaining TTL query |
| --- | --- | --- | --- |
| F7, `ac8f72426d1563c524b933df5c50b9980f461033` | `Instant::now() + duration`, then the existing `update` API and `Change::until(entry.value.clone(), deadline)` | `update` and `Change::set(entry.value.clone())` | Existing public `update(Change::Keep)` callback, with `Instant::now()` and saturating remaining milliseconds |
| Candidate, workspace source bound by the runner | `set_expiration(key, Some(Instant::now() + duration))` | `set_expiration(key, None)` | The same existing public `update(Change::Keep)` query |
| Kevy embedded 7.0.0 | Public `Store::expire(key, duration)` | Public `Store::persist(key)` | Public `Store::ttl_ms(key)` |

F7 is included verbatim from `../f7_store.rs`; the runner checks those bytes
against the pinned Git object before building. Nazo stores native `Vec<u8>`
payloads, and Kevy stores the same arbitrary byte sequences through its public
embedded API. Every engine uses its ordinary hashing and storage representation;
they are part of the complete API cost. F7 has no metadata-only TTL API, so its
existing `update` path copies and replaces the native value. Both native engines
pay the relative-duration-to-absolute-deadline clock conversion inside each
measured renewal. No engine receives a precomputed absolute deadline.

Kevy is opened with `Config::default().with_shards(256)` and
`with_ttl_reaper_manual()`, with no persistence directory. Its `core` and
`persist` features are compiled, but no AOF is active. The real public renewal
path still constructs the absolute deadline frame and reaches `commit_write`;
the benchmark does not bypass this work through a core-store escape hatch.
There is no cross-engine durability comparison here.

Relevant pinned Kevy sources are
[embedded TTL APIs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs),
[commit path](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_glue.rs), and
[core keyspace semantics](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/keyspace.rs).
Their local crate sources and Cargo checksums are pinned by `Cargo.lock`.

## Exact workload and endpoints

Each fresh process creates 8,192 deterministic, distinct 16-byte keys with a
one-hour TTL and either 64-byte or 4,096-byte key-specific payloads. The trace
uses the same fixed xorshift seed in every engine. There are 8,192 unmeasured
warmup actions, followed by the requested number of complete actions:

- `renew`: one public renewal call, which must return `true`.
- `cancel-rearm`: cancel a finite key and immediately renew it for one hour.
  Both public calls must return `true`. The latency unit is the complete pair;
  it is never divided by two or described as single-call latency.
- `ttl-query`: return the actual remaining whole milliseconds through the
  existing public paths. Native `update(Change::Keep)` takes its usual write
  lock and checks liveness, then the callback reads a second `Instant::now()`
  and computes `deadline.saturating_duration_since(now).as_millis()`. Kevy uses
  its real public `ttl_ms` query. The complete locks, clock reads, arithmetic and
  return validation are charged. No new production query API is introduced.

`ttl-query` is a remaining-time query; it is distinct from a TTL-enabled
visibility read. Each returned value must be in `(0, 3,600,000]` milliseconds.
Engines set up and execute their own live monotonic deadlines, so the oracle
does not pretend that their exact remaining millisecond values must be equal.

Kevy returns `false` when `persist` finds an already permanent key. Native
`set_expiration(None)` returns whether the key is live. Every cancellation
therefore starts from a finite key, and every pair restores a finite TTL. This
matches the observable boolean contract without changing either implementation.

The final oracle checks all resident keys, every payload byte, a live finite TTL
in `(0, 1 hour]` before conversion to whole milliseconds, all measured booleans
or finite query returns,
and an empty expiration-event queue. For Kevy, its public `ttl_ms` distinguishes
absent (`-2`), permanent (`-1`), and finite TTLs. The payload check uses borrowed
`get_with`, and the native oracle uses `update(Change::Keep)`. Oracle work is
outside the timed action loop. Unit correctness checks also inspect the
intermediate permanent state after cancellation, then verify rearming. A
60-second shortening followed by a one-hour extension detects a no-op renewal;
query correctness also checks finite, permanent (`-1`), and absent (`-2`) cases.

Setup and final destruction have separate wall-time fields. The timed F7 action
includes destruction of the replaced native `Vec`; the candidate retains it.
Kevy's final `Store` drop can defer release of native entries, so final teardown
first calls public `flushall`, drains every shard's expiration events, and then
drops the store. This includes synchronous native payload destruction. Empty
table metadata may still be released asynchronously; immediate post-drop RSS or
PSS must not be called complete allocator reclamation. The teardown methods are
explicitly different and their isolated timings are diagnostic.

A small **correctness-only** sparse-expiration case uses five zero-duration
renewals among 17 keys. It loops native full sweeps or Kevy manual `tick()` until
the physical resident count reaches 12, then drains all shard event queues and
checks the surviving payloads. Kevy's core `dbsize` is physical `map.len()`;
`expire_pending_count()` counts only live finite keys and would be an invalid
completion condition. No fixed number of sampling ticks is treated as complete
reclamation. This case is not a sparse/burst performance result.

## Measurement and runner

The executable accepts:

```text
nazo-ttl-external f7|candidate|kevy renew|cancel-rearm|ttl-query KEYS PAYLOAD_BYTES OPS throughput|latency
```

Throughput uses one enclosing wall timer and process CPU timer. The separate
latency pass records every complete action with no timer subtraction, retains
the exact integer-nanosecond histogram, and reports nearest-rank P50/P95/P99.
P99.9 is null below 100,000 samples. Process RSS, PSS and lifetime VmHWM are
captured before setup, after warmup, after the action loop, and after destruction.
These include the executable and common trace/sampling buffers. Reported API
counts distinguish measured calls, relative-TTL calls, caller clock reads,
warmup calls and setup calls; internal engine operations remain inside their
public call's measured cost.

`runner.py` defaults to 108 fresh serial processes: three engines, two payload
sizes, three workloads, throughput and latency phases, and three repeats. The
throughput pass uses 400,000 actions and the latency pass uses 100,000. The
configuration order is randomized with a fixed seed inside each repeat. Every
build and process runs under `/tmp/nazo-state-round5-timing.lock`; the parent
research task chooses when to start the campaign. Nothing starts automatically.

```sh
python3 research/ttl-minimum-cost/external/runner.py \
  --output research/ttl-minimum-cost/results/external-chosen-source
```

The runner uses exact Rust 1.100.0, locked offline dependencies, a local target
directory, and CPU affinity selected by `--cpus`. It binds root production
source, the F7 fixture, harness source, manifests and lockfiles before and after
building, then checks the measured ELF hash and those sources before each
process. All successful rows and exact histograms remain in deterministic
`runs.jsonl.gz`, alongside `manifest.json`, `build-receipt.json`, `receipt.json`,
`summary.csv` and build logs. Histograms, quantiles, counts and oracle fields are
independently validated by the runner. Any failure is preserved with partial
results and is not retried; an existing output directory is never overwritten.

The three repeats are an exploratory control, not a fixed-arrival latency SLO,
hardware certification, contention study, or a claim about durable storage.
No performance conclusion is recorded in this workspace before the parent
research task runs and audits the selected-source campaign.

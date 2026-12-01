# Exact public acceptance follow-up build

The two builds copy **unmodified** tracked source from af3f425 and lazy-transaction-clock `352140a095a9ea7e0bea85356b6a6bca3704480e`. Each has the same 25 acceptance files, identical root and acceptance lockfiles and manifest/profile; only `src/store.rs` differs. No harness logic or paths required rewriting. `BUILD.json` records all input SHA-256 values and final ELF identities. The source trees remain in `acceptance-final-baseline` and `acceptance-final-tiny` under the scratch parent recorded there.

Both were built offline with Rust 1.100.0, `--release --locked --bin acceptance-closed`, the exact acceptance profile (`debug=2`, thin LTO, one codegen unit), and the same cached dependency inputs. Source and lock digests were rechecked after building. No performance run was executed during this build task.

## Executables

| Role | Path |
|---|---|
| Baseline / fixed reference driver | `/workspace/scratch/47458dd4d978/acceptance-final-baseline/target/release/acceptance-closed` |
| Tiny candidate driver | `/workspace/scratch/47458dd4d978/acceptance-final-tiny/target/release/acceptance-closed` |
| Redis 8.12.0 | `/workspace/scratch/aa65c106dd42/redis-8.12.0/src/redis-server` |
| Valkey 9.2.1 | `/workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server` |

`REFERENCES.json` retains current binary hashes and version strings. Redis reports source `215f2e33:0`; its current git HEAD is fixed in that receipt. Valkey reports `sha=00000000:1`; this is retained verbatim. Its inherited official tag/archive provenance is recorded, and the existing archive's digest was rechecked, but this task did not rebuild the server or independently reproduce the link. No server was downloaded or compiled.

Kevy Embedded is the exact registry `7.0.0` package selected by the unchanged acceptance lockfile, with defaults disabled and `core,persist` enabled. All 15 `kevy-*` cached crate archives match their lockfile checksums, and 607 extracted source files were compared to those archive members without differences. `kevy-embedded` package checksum is `577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4`; package VCS commit is `e756b61f68c90f889757914eed4ebe608e1ea0dd`. No private routing patch is used.

## Correct CLI

Use the relevant driver path with these common flags; keep seeds, shard/key counts, durations, affinity and pass equal within each planned comparison:

```bash
/path/to/acceptance-closed --engine nazo --workload read \
  --mode memory --pass throughput --threads 4 --shards 256 --keys 65536 \
  --payload 64 --seconds 2 --warmup 0.25 --seed 42 \
  --pipeline 1 --io-threads 1 --directory /path/to/fresh-run-parent
```

For the ordinary Vec panel use `read`, `changing_write`, `mixed50`; keep `--engine nazo` for both baseline and tiny drivers. The unchanged harness allocates/copies each byte-write input with `to_vec()`; this is part of its complete public operation cost.

For the two-key counter panel use `--workload tx2`, with `--pass throughput` and separately `--pass latency`. `--engine kevy` uses the fixed baseline driver. For server references use that same baseline driver with `--engine redis --server /path/to/redis-server` or `--engine valkey --server /path/to/valkey-server`. The harness owns a fresh server process and ephemeral TCP port, validates its PID and effective settings, and charges server plus client resources. `--mode memory` disables AOF/snapshot persistence. No server needs to be started manually.

The planned 80 invocations are 2 Nazo versions × 3 ordinary workloads × 5 repetitions = 30, plus 5 engine identities × tx2 × 2 passes × 5 repetitions = 50. This build task does not execute that plan.

## Payload, oracle and interpretation boundaries

- **tx2 is two integer counters, not a 64B transaction.** Nazo uses native `i64`; Kevy and RESP servers use their integer representation. The `--payload 64` option still affects the common Data allocation but does not enlarge counter values. Label these cases as two-key +1/−1 counters.
- Every tx2 run validates each key's exact accumulated delta, including warmup and measured calls. A zero sum alone is not accepted. This is successful, prevalidated atomic counter behavior; it does not establish equivalence for arbitrary fallible callbacks, rollback, durable transactions or crash recovery.
- Kevy's shortest public multishard atomic wrapper is `atomic_all_shards`; at 256 shards it protects the entire store. Nazo declares only the two participating keys. Redis/Valkey use one `EVALSHA` call over TCP. These are complete published API comparisons, not isolated comparisons of the same internal algorithm or transport.
- `changing_write` alternates two payload versions on worker-owned keys. `mixed50` uses a repeatable mix of reads and writes of version one; after the first write, a key may receive the same value again. Do not relabel it as a changing-value mixed workload.
- Normal read checks use length/key/version fingerprints. The full final oracle checks every byte and exact expected version for every key in each run. `--pass verify` additionally checks full bytes on every read; it is a different instrumented mode and is outside the planned 80 runs.
- Throughput has no per-request timer; latency times every request in a separate pass. Do not pool their rankings. Aggregate and per-worker P99.9 are qualified only where that particular histogram has at least 100,000 samples. Preserve null/unqualified results; do not merge repetitions to manufacture a qualified percentile.
- `result.measurement.total_cpu_ns_per_operation` includes the client and managed server, where present. Worker, process and server clock windows are separately reported. RSS/PSS include common data, workers, runtime and server; these are complete harness costs, not intrinsic storage-only footprints.
- Request seed does not fix RandomState, allocator layout or process scheduling. Repetitions cannot be described as identical physical topology. Any process affinity applied to this unchanged harness restricts a shared CPU set; it does not individually pin workers and is not evidence of physical isolation.

## Rebuild

```bash
python research/42-cost-isolation/acceptance-control/build.py \
  --destination-parent /new/empty/parent \
  --rust-bin /path/to/1.100.0/bin \
  --cargo-home /path/to/existing/cargo-cache
```

The destination build folders must be empty. Missing offline dependencies fail explicitly rather than downloading or modifying the locked source.

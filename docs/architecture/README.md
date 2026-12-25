# Architecture map

Follow the state owner from [public API](../../README.md) to the [data contract](../integration/data-contract.md).
The [virtual workspace](../../Cargo.toml) builds the [storage crate](../../crates/nazo-state/) by default.
The core builds independently of the server. Package-relative test paths follow the
[test ownership rules](testing.md). Keep test bodies outside production sources.

See [Rust conventions](rust.md) for module boundaries, feature gates and error handling.

## Optional features

Keep optional dependencies out of builds that do not request them. Within a
capable binary, select transports and backends when the worker starts. Allocate
feature state only for its owners. An idle capability must not add lock traffic,
per-command allocation or fields to the ordinary connection or storage layout.

Check both the feature-free build and the capable binary running with the
feature disabled against the same baseline. Compare structure sizes, throughput,
CPU, tail latency and anonymous and file-backed PSS separately. A smaller heap
does not establish that more executable pages stayed cold.

## Code owners

- [Resident values](../../crates/nazo-state/src/byte_memory/table/resident/) own container layout, expiry, edits and transaction views.
- [Durability](../../crates/nazo-state/src/durable/) owns persisted operations, recovery and checkpoint integration.
- [Engine](../../crates/nazo-state-server/src/engine/) defines backend views and command dispatch for TCP and embedded callers.
- [Startup](../../crates/nazo-state-server/src/startup.rs) assembles the service. [Connection state](../../crates/nazo-state-server/src/connection.rs) and [request processing](../../crates/nazo-state-server/src/connection/) own each socket's lifetime, command budget and replies.

| Boundary | Owner and invariant |
| --- | --- |
| Service | [Server](../../crates/nazo-state-server/src/) owns sockets, RESP, sessions and admission. TCP and embedded commands share execution semantics. Select the backend outside the memory loop. |
| Memory | [Byte storage](../../crates/nazo-state/src/byte_memory/) owns key identity, shard locks, deadlines, watches and accounting. Typed accessors and native collections share this key space. Compact and resident values are representations of the same logical key. |
| Transactions | Validate and publish under the appropriate shard ordering. Preserve observation and retirement boundaries across replacements. Avoid materializing the full collection for a local edit. |
| Persistence | [Durable store](../../crates/nazo-state/src/durable/) and [commit pipeline](../../crates/nazo-state/src/commit/) order WAL tickets before releasing shard locks. Workers own their SPSC channels. Reclaim returned buffers on the producer. Advance only contiguous prefixes. Large ordinary WALs (`>= 16 MiB`) use on-demand parallel recovery over bounded 4 MiB slabs and release all worker threads before `open` returns. Legacy per-shard persistence (`nazo-shard-journal`, `nazo-shard-persistence`, `sharded-bytes`) has been removed; legacy sharded data directories are not supported. |

Consult [reliability](../operations/reliability.md) for recovery and failure rules. Publication, append
and durable acknowledgement are distinct events. Keep the server's `appendfsync` and
`ack-after-write` decisions separate from embedded API guarantees. Storage failures
must fence subsequent operations. The memory backend must incur no WAL coordination.

## Performance and verification

The immutable pre-governance comparison is `c74fcfe28c3c84032e2f72c8090cd001834d8146`.
For each hot module move compare against both this revision and the immediate parent on
the same host. Use the same features, toolchain, CPU affinity, workload and durability policy.
Run six interleaved pairs with an identical-binary control. Report absolute medians and
paired throughput, CPU/op, P99, P99.9, anonymous and file PSS. Investigate changes beyond
control noise before moving the next module.

Keep default Cargo builds independent of the [optimized release](../../tools/pgo/release.py).
Run `python3 -B tools/pgo/release.py` for the PGO and LLD comparison. Record actual layout
and fallback mode. Keep generated profiles and symbol orders out of Git.

See [test ownership](testing.md), acceptance (`nazozero/benchmarks`, `nazo-state/`) and
[contributing](../../CONTRIBUTING.md). Historical experiments remain addressable at
[the frozen revision](https://github.com/nazozero/nazo-state/tree/c74fcfe28c3c84032e2f72c8090cd001834d8146/research).

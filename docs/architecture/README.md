# Architecture map

Follow the state owner from [public API](../../README.md) to the [data contract](../DATA_CONTRACT.md).
The root package owns storage. It must build without the server.

| Boundary | Owner and invariant |
| --- | --- |
| Service | [Server](../../crates/nazo-state-server/src/) owns sockets, RESP, sessions and admission. TCP and embedded commands share execution semantics. Select the backend outside the memory loop. |
| Memory | [Byte storage](../../src/byte_memory/) owns key identity, shard locks, deadlines, watches and accounting. Typed accessors and native collections share this key space. Compact and resident values are representations of the same logical key. |
| Transactions | Validate and publish under the appropriate shard ordering. Preserve observation and retirement boundaries across replacements. Avoid materializing the full collection for a local edit. |
| Persistence | [Durable store](../../src/durable.rs) and [commit pipeline](../../src/commit/) order WAL tickets before releasing shard locks. Workers own their SPSC channels. Reclaim returned buffers on the producer. Advance only contiguous prefixes. |
| Optional shard persistence | [Shard persistence](../../crates/nazo-shard-persistence/README.md) has a separate checkpoint boundary. Do not infer a global atomic cut from independent shard snapshots. |

Consult [reliability](../RELIABILITY.md) for recovery and failure rules. Publication, append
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

See [test ownership](testing.md), [acceptance](../../acceptance/README.md) and
[contributing](../../CONTRIBUTING.md). Historical experiments remain addressable at
[the frozen revision](https://github.com/nazozero/nazo-state/tree/c74fcfe28c3c84032e2f72c8090cd001834d8146/research).

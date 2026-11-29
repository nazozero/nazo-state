# Baseline full-hash filter ablation

This experiment exports the ordinary Baseline `Store`, `Change`, `EntryRef`,
`PreparedRead`, `DuplicateKey`, and `SweepStats` API as `baseline_hash_filter`.
It is not a replacement production store or a new container.

`build.rs` reads the unchanged repository `src/store.rs` and adds a complete-hash
comparison to exactly six existing equality predicates: prepared/ordinary read,
remove, single-key mutation, transaction observation, transaction deletion and
transaction replacement. Exact source-pattern counts are asserted at build time.
The readable complete source delta is `baseline-filter.patch`.

Frozen Baseline source SHA-256:
`802e96bfd78dec73ecac30f5ab4984721fe6d3fad225a05a4766ab3f65a3dfd4`.
Inherited Q6 checkpoint: `dcd79a70eea2dbd3939fddb242e87d7d79342efc`;
production Baseline commit: `306d40af3cbf2fa591ddc7735064078ce2000903`.

The record already contains its full hash. This ablation adds no metadata,
allocation, prepared-query state, or hash computation. Record layout, Swiss
control bytes, sharding, locks, deadlines, callbacks, publication staging,
native ownership and destruction order remain the inherited source.

The package exposes the ordinary in-memory `Store` API only. It preserves the
source's pre-publication hooks but does not instantiate the journal or durable
wrapper; these tests are not evidence for a newly integrated durable engine.

Correctness relies on the existing Rust `Hash`/`Eq` and `Borrow` contracts:
equal keys have equal hashes under the same store's hasher, and resident keys
retain their hash identity. A differing full hash therefore excludes equality.
An equal full hash still invokes full key equality; it never establishes key
identity. Query and resident hash caching remain separate operations.

## Verification

Rust 1.100.0 / Edition 2024. `cargo test --offline` passed 17 tests: the 14
unchanged upstream state-semantic tests included directly, plus three focused
tests. Strict all-target Clippy with `-D warnings` and rustfmt also passed.
The latter tests force identical Swiss tags and starting buckets with differing
full hashes, force complete hash collisions, and use a borrowed long `str`
prepared query through growth, deletion and reinsertion. The comparison census
verifies that all six miss predicates skip `Eq`, while positive matches still
invoke it. Existing tests cover exact TTL, non-Clone extraction, destruction after
unlock, callback panic staging, two-key transactions and concurrent claim/update.

Doctests are disabled for this experimental wrapper because inherited examples
refer to the original `nazo_state` crate; the production crate retains its own
compile-fail lifetime check. No benchmark is run by building or testing this
package. Timing and performance decisions belong to the parent experiment.

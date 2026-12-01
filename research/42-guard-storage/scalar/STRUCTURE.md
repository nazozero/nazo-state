# Two-key guard storage

Starting at af3f425, `guards.patch` changes only `src/store.rs`. The experimental implementation needs the same Cargo manifest and lockfile as the production baseline. The two-key case computes the minimum and maximum participating shard IDs. It locks the minimum shard first and takes the maximum shard only when distinct. For each declared key the comparison with the lower ID directly yields slot 0 or 1. The owner is an array with two optional guard slots. The first is always initialized. Both key positions can address the same initialized slot. The transaction keeps the complete owner through observation, callback execution, the pre-publication hook and successful publication. The original explicit drop point precedes retirement of replaced values and removed records on successful publication.

For every other arity, the original general algorithm sorts the shard IDs, collapses consecutive equal IDs as guards are acquired, stores the shard ID alongside each guard in a Vec, and binary-searches the IDs to get positions. Both paths use the same lookup, callback and publication body. The enum that selects their representation has a constant arity branch after monomorphization. Exact assembly and target measurements determine its realized cost. Duplicate-key detection, stable TTL observation, invalidation of saved bucket indices after structural changes and the independent deletion retirement Vec retain their original implementation.

## Reproduction

Apply `guards.patch` to a clean worktree of af3f425c13d345e168eddb91dec60ee53baee237. The resulting `src/store.rs` SHA-256 is `bacdc25ff3f26b81cfabc3b9359e7dcaae1f1bd2ed6223fbbfb7cc46269d26ac`. For the additional array-boundary regression apply `../boundary-test.patch` from this enclosing research checkout. The allocator probe reuses `../allocation/count.rs`. For a reproduction in a disposable copy of the candidate tree:

```bash
git apply "$RESEARCH/research/42-guard-storage/boundary-test.patch"
mkdir -p examples
cp "$RESEARCH/research/42-guard-storage/allocation/count.rs" examples/count.rs
export CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
cargo +1.100.0 test --locked --offline --all-features
cargo +1.100.0 test --locked --offline --no-default-features
cargo +1.100.0 clippy --locked --offline --all-features --all-targets -- -D warnings
cargo +1.100.0 build --locked --offline --release --example count
"$CARGO_TARGET_DIR/release/examples/count"
cargo +1.100.0 fmt --check
```

Set CARGO_TARGET_DIR to an absolute temporary build directory. All diagnostic and test builds in this round used the common benchmark flock. The code-only patch contains no driver, test or artifact changes.

## Verified scope

Tests with all features passed 82 cases (5 declared ignored entries); the memory-only configuration passed 43. Formatting and strict all-target Clippy passed. The augmented boundary tests and probes are tied to file hashes in `checks.json`.

On prefilled i64 values, 1,024 same-shard two-key Put transactions and 1,024 distinct-shard Put transactions requested no allocations. Keep2 also requested none. Delete2 still allocates one 80-byte retirement buffer per transaction in this build. One-, three- and 64-key calls retain their original guard storage (16, 48, and 1,024 requested bytes per tested call respectively). Independent complete-process verification used the actual timed public ELF with a malloc-callsite observer. The attributed baseline guard site was called exactly once per transaction across 903,104 single-caller and 1,247,040 four-caller transactions, including warmups. Scalar executed 930,048 and 2,108,608 transactions respectively, with only 41 and 54 malloc(32) calls in the entire processes. Each matched a passing final oracle. These instrumented runs measure allocation presence, never performance.

The public worker symbol (all workloads) shrank from 12,022 to 11,573 bytes and the stack prologue immediate from 1,672 to 1,624 bytes. These static quantities are reproducible with `../allocation/inspect_elf.py BASE_ELF SCALAR_ELF`; the dynamic observer is `../allocation/trace_public.py BASE_ELF SCALAR_ELF OUT.json`. They do not measure instructions retired, cache misses, actual maximum stack depth or per-transaction savings.

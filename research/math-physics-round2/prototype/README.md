# Fixed-slot expiry coordination laboratory

Rust **1.100.0**, Edition **2024**, std-only, `unsafe` forbidden. These are
research controls with known precedents, not production storage engines.

| Control | Writer metadata work | Maintenance / restriction |
| --- | --- | --- |
| Scan | none | checks every leaf |
| Global-flat | one root gate on crossing a leaf bound | quiet root shortcut; due traversal scans all leaf summaries |
| Binary tree | all ancestor gates on a bound crossing | prunes safe subtrees; stale certificates still cost work |
| Eager indexed heap | one maintenance lock and exact heap update | all writers serialize; no dirty bitmap |
| Deferred heap / inbox | one dirty bit per leaf, coalesced under that leaf's lock | scans bitmap words and repairs private heap; actual state rechecked |
| Adaptive eager heap | same exact eager update | after a bounded repair prefix, full refresh plus linear heapify |
| Adaptive deferred heap | same dirty-inventory update | same dense fallback, preserving new notifications on refreshed leaves |

Every control has fixed stable slot keys, generic owned V, optional integer
deadline, borrowed reads, replacement/removal ownership, metadata-only renewal,
single-call update callbacks and explicit-cutoff cleanup. A finite deadline must
be below `u64::MAX`; that word is reserved for infinity. `now=u64::MAX` is valid.
Callbacks must not reenter the same store. User-owned payload allocations remain
owned by V; no Clone bound or serialization is imposed.

Successful retired values are destroyed outside all store locks. Callback
temporaries and invalid-input panic unwinding are separate from that guarantee.
The supported callback-panic case runs before mutation. No arbitrary-point
failure recovery or weaker-memory proof is claimed.

These controls do **not** implement arbitrary-key hashing, directory growth,
multi-slot transactions, baseline real-time clock sampling, WAL or persistence.
Comparing them with a complete engine would require a matched implementation of
the chosen common contract. Direct-address reads cannot establish a breakthrough
over Baseline, Valkey or Kevy.

## Verify

```sh
cargo +1.100.0 test --manifest-path research/math-physics-round2/prototype/Cargo.toml --locked
cargo +1.100.0 test --manifest-path research/math-physics-round2/prototype/Cargo.toml --release --locked
cargo +1.100.0 clippy --manifest-path research/math-physics-round2/prototype/Cargo.toml --all-targets --locked -- -D warnings
python3 research/math-physics-round2/models/repair_interleavings.py
```

The deterministic model's raw counterexamples and written induction are outside
this crate in `../models/` and `../results/model-checks.json`. Native tests cover
finite expiry boundaries, renewal/delete/reuse, non-Clone ownership, pointer
preservation, panic-before-publication, concurrent callbacks and controlled
dirty-clear interleavings. They do not establish a complete Rust memory-model
proof or a global sweep snapshot.

## Diagnostic measurements

```sh
cargo +1.100.0 build --release --manifest-path research/math-physics-round2/prototype/Cargo.toml --bin measure --locked
python3 research/math-physics-round2/run_diagnostics.py --suite initial --out results/initial
python3 research/math-physics-round2/run_diagnostics.py --suite strengthened --out results/strengthened --variants scan,flat,tree,heap,inbox,inbox_bulk,heap_bulk
```

Set PATH to the exact toolchain for the Python runner. It rejects a different
`rustc -vV`, records source/executable hashes, fixes total foreground operations
across thread counts and runs one child at a time with recorded affinity. Raw
samples and complete small per-trial data are retained. The runner explicitly
labels results **shared-host diagnostics**; affinity is not physical isolation.
Output directories must be new; existing evidence is never overwritten. The
strengthened suite targets dense/stale work, quiet/sparse regression and shared
hot keys. All seven variants must be requested explicitly as shown.

Foreground cost excludes barriers/joins but retains their enclosing duration.
Afterward a notification sweep and common terminal expiry are separately timed
and included in lifecycle cost. Maintenance cases charge debt-producing writes
and stale-certificate preparation; excluded inter-round resets are recorded.
Sampling is every 128th foreground operation, with exact raw nanoseconds; tail
quantiles are descriptive sampled diagnostics, not service-level estimates.
Whole-process CPU/RSS includes population, validation, resets and output and is
not the hot-path instruction count or per-store PSS.

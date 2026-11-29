# Native lifetime and allocation census

Author: `lookup_controls`, also author of the strengthened Box/Arena lookup APIs.
This diagnostic harness has separate authorship from the new direct-native and
grouped-swiss engines. Its own smoke checks are author validation, not an
independent source review. It does not start a campaign automatically.

Exact Rust **1.100.0**, Edition **2024**. One executable selects Baseline,
strengthened Box, strengthened Arena, direct-native, or grouped-swiss (target 64). The driver
uses static generic dispatch; no engine implementation changes are required.
Add another `Table<P>` implementation and selector arm for a later control.

## Two separate binaries

The default build explicitly uses `std::alloc::System` without GlobalAlloc
tracking. Feature `counted` interposes atomic counters around that same System
allocator. Feature `glibc-usable` additionally queries GNU allocation usable
sizes and implies `counted`. Build them into separate target directories so
their ELF identities and instrumentation cannot be confused:

```sh
CARGO_HOME=/workspace/scratch/f24e11454917/toolchain/cargo \
/home/agent/.cargo/bin/cargo +1.100.0 build --release --offline --locked \
  --manifest-path research/issue42-paid-location/hardware/census/Cargo.toml \
  --target-dir research/issue42-paid-location/hardware/census/target/plain

CARGO_HOME=/workspace/scratch/f24e11454917/toolchain/cargo \
/home/agent/.cargo/bin/cargo +1.100.0 build --release --offline --locked \
  --manifest-path research/issue42-paid-location/hardware/census/Cargo.toml \
  --target-dir research/issue42-paid-location/hardware/census/target/counted \
  --features glibc-usable
```

Invocation is `paid-location-census KIND SHAPE N SHARDS`:

- `KIND`: `baseline`, `box`, `arena`, `direct`, `grouped-swiss`;
- `SHAPE`: `scalar` (`u64`), `owned64` (`Vec<u8>` containing 64 initialized bytes),
  or `inline4096` (`[u8;4096]` initialized in full);
- intended `N`: 4,096 and 65,536; inline values limit initial N to 4,096;
- use the same shard count for all comparisons.

Every payload is inside the same non-Clone `Native<P>` wrapper with one `u64`
identity and a real Drop implementation. Actual wrapper size and payload type
size are printed separately. Lifetime atomics remain in **both** binaries, so
the plain-System version removes allocator-counter overhead, not this semantic
instrumentation. Do not compare its timings to an unwrapped scalar benchmark.

## Complete lifetime trace

Each process executes six phases and emits one JSON object only after they end:

| Phase | Operations | Live user objects afterward |
| --- | ---: | ---: |
| No-store process baseline | 0 | 0 |
| Construct Store with requested capacity zero | 1 | 0 |
| Insert N distinct native objects | N | N |
| Insert another N distinct native objects | N | 2N |
| Remove every key and destroy each returned native value | 2N | 0 |
| Drop the empty Store and its retained allocations | 1 | 0 |

Initialization, second-batch capacity growth, deletion and final capacity release
are separate paid intervals. At both insertion endpoints, five declared keys
undergo full payload verification and one negative query. Removal checks the
exact returned identity for every key, consumes a complete native-object
black-box barrier and sums identities, then drops that object. It does not hide
a full 4,096-byte validation traversal inside every removal. The independent
engine semantic suites cover full payload movement more broadly.

For successful completion, exact births must be `2N`, no object may be destroyed
during either insert phase, and exact native drops must reach `2N` in the removal
phase. Destruction includes owned buffer release. The final empty Store drop
then releases only retained table/control allocations. Native lifetime counts
and the removal checksum are explicit in the output.

## Counter and timer boundaries

The six phase records occupy a fixed stack array; they do not require dynamic
log storage. Procfs endpoint observation occurs before the starting counters and
after the ending counters/timer. Full sample validation, capacity observation
and JSON allocation/serialization also occur outside the recorded intervals.
The phase action alone is bracketed by wall/process CPU clocks. Fixed clock
bracketing overhead is retained; no counter/timer subtraction is attempted.

Each allocator snapshot records separate alloc, zeroed-alloc, dealloc and realloc
call counts, failures, cumulative requested acquisition/release, current requested
live bytes and that interval's requested live peak. Successful realloc counts
release of the old requested size and acquisition of the new requested size;
failure leaves the original block live. The before/after delta is exactly
checkable. A counted `alloc` counter does not also include `alloc_zeroed` calls;
sum the two when counting allocation entrypoints, and report realloc separately.

These are observations of **actual Rust GlobalAlloc calls**, not allocations
inferred from `size_of` or RSS. The live/peak definition is the set of blocks
visible at this interface. A System realloc may internally hold old and new
storage briefly; that hidden overlap and direct libc allocations are not visible
to this wrapper and are not claimed as measured allocator-internal peaks.
The harness is single-threaded; its multiple atomic fields are a quiescent
snapshot, not a concurrent coherent census API.

The no-store baseline includes existing process/runtime/argument allocations;
it does not mean absolute allocator live bytes are zero. Subtract that baseline
when interpreting store-attributable retention, and report any residual after
Store drop instead of silently deleting it. The 24-case author smoke currently
observes exact requested/usable balance back to the no-store baseline.

The direct-native Store exposes a physical capacity API. Its
recorded fields are Vec capacities times Rust element layout, explicitly separate
from requested/usable allocation counters. Grouped-swiss reuses those field names:
`physical_cells` counts logical groups, `cell_capacity` sums HashTable insertion
capacities, `cell_stride_bytes` is the Rust Record size, and `cell_capacity_bytes`
sums `HashTable::allocation_size()` requested table bytes (including bucket/control
layout). It is not `cell_capacity * cell_stride_bytes`. Its auxiliary bytes cover
the group/deadline Vec capacities. Deletion can change insertion capacity through
tombstones while retaining the allocation; the smoke checks retained byte counts.
Neither API includes shard/control allocations or allocator slack. Other engines emit null capacity
fields; their after-removal **actual tracked live allocations** still expose
retention without inventing a physical slot count. RSS/PSS endpoints and lifetime
RSS high water are separate OS observations and may include allocator-retained
freed pages, shared mappings, page residency and unrelated runtime storage.

## GNU usable-size premise

`glibc-usable` is compiled only on Linux GNU targets and records the linked
runtime `gnu_get_libc_version()` (this guest reports glibc 2.41). The harness
rejects an explicit LD_PRELOAD allocator interposer before constructing a Store
and probes both ordinary and 128-byte-aligned System allocations. Its declared
premise is the un-interposed GNU System allocator; it is not a portable allocator
introspection API.

The inspected Rust Unix System source delegates to malloc/calloc/posix_memalign,
realloc and free. The usable query receives only live allocation **base pointers**
returned by that allocator, and queries before deallocation and before/after a
successful realloc. It never accesses excess usable bytes. The GNU diagnostic
may report more than the requested Layout size; that extra capacity is observed
only and is never used by the engines.

Primary references inspected 2026-11-29:

- Rust [`std/sys/alloc/unix.rs`](https://doc.rust-lang.org/src/std/sys/alloc/unix.rs.html).
  This live source documents the allocator family. Exact tag-1.100.0 raw retrieval
  was unavailable; actual builds still require and record compiler 1.100.0.
- Linux man-pages project,
  [`malloc_usable_size(3)`](https://www.man7.org/linux/man-pages/man3/malloc_usable_size.3.html),
  for the live malloc-family pointer contract and diagnostic-only scope.

## Validation and measurement separation

`semantic_smoke.py` runs both debug binaries on all four engines and three value
shapes with N=17, two shards. It checks lifetime counts, per-phase states,
requested-byte conservation, usable/requested inequalities, peak endpoints,
direct-native retained capacity and final allocator balance. All wall/CPU timing
fields are discarded. `semantic-smoke.json` binds the 24 passed cases to source
and actual debug binaries. This is a short semantic/accounting test, not a
performance matrix. The original receipt and script remain unchanged after adding
the fifth engine. `grouped_semantic_smoke.py` checks only the six new grouped-swiss
combinations against the two release binaries and writes a separate
`grouped-semantic-smoke.json`, binding current source/ELFs and the prior receipt
hash. These historical 24 cases and new six cases are separate source snapshots;
they are not represented as 30 reruns of the final source.

A separately declared campaign must freeze source and each actual release ELF,
bind feature/build commands, serialize timing, keep both binaries' data and all
observations, and arrange independent source/arithmetic review. Counted-build
timings are diagnostic and cannot establish engine speed. Plain-System lifetime
timings retain the same wrapper and validation-barrier costs. #35's physical
host/PMU gate remains unresolved.

# Allocation census: const transaction guard storage

This is a single-thread allocation-call census, not a timing benchmark.
It compares the actual production Baseline with the separately derived
`controls::stack` implementation. Both keep inline native records, the same
parking_lot 0.13.0 lock, TTL, FnOnce callback and synchronous ownership semantics.
The stack control replaces only the bounded transaction guard Vec with an
array of optional guards; retirement Vecs remain unchanged.

The global allocator forwards every request to `System`, counting only inside
explicit enabled windows. All counters are static atomics; they do not allocate.
No worker thread is created. Reporting and setup happen outside the windows.
Results describe allocator **calls and requested sizes**, not usable allocation
sizes, actual heap residency, RSS/PSS, page faults or performance.

## Complete result

Each operation was completed 64 times. The table gives calls and requested bytes
per completed operation. Zeroed allocations and reallocations were zero in all
conditions.

| Operation | Baseline alloc/dealloc | Stack alloc/dealloc | Baseline requested B | Stack requested B |
|---|---:|---:|---:|---:|
| Ordinary read | 0 / 0 | 0 / 0 | 0 | 0 |
| Ordinary update Keep | 0 / 0 | 0 / 0 | 0 | 0 |
| Transaction Keep, N=0 | 0 / 0 | 0 / 0 | 0 | 0 |
| Transaction Keep, N=1 | 1 / 1 | 0 / 0 | 16 | 0 |
| Transaction Keep, N=2 | 1 / 1 | 0 / 0 | 32 | 0 |
| Transaction Keep, N=8 | 1 / 1 | 0 / 0 | 128 | 0 |
| Transaction replace two native values | 3 / 7 | 2 / 6 | 320 | 288 |
| Transaction delete two native values | 3 / 7 | 2 / 6 | 320 | 288 |

The result confirms deletion of exactly one guard-container allocation and its
matching deallocation for N>0. It does not assert a latency or throughput gain.
The remaining two allocations on a changing transaction are the unchanged
retirement containers; no claim is made that native payload operations allocate
nothing.

## Native ownership accounting

`Native` is deliberately non-Clone and owns a filled `Vec<u8>` of length 4,096
and a `String` of length 37. Every object gets a unique monotonically allocated
integer ID. Full contents are checked during reads and destruction; per-ID
atomic counters reject duplicate Drop. Keys 0–7 map to distinct shards under
the explicit test hasher, with enough initial table capacity to avoid growth.

Incoming pairs are constructed **before the measured Store call**, in their
own separately reported windows. Each pair requires four allocation calls and
8,266 requested bytes. Subsequent point insertion for delete setup is outside
the deletion window. Replacement/deletion windows include destruction and
deallocation of both old native payloads, plus the internal containers.

Each backend created and finally destroyed 264 distinct objects; all 528
per-ID counters were exactly one and final live count was zero. Final Store
destruction is also recorded separately (29 deallocations / 49,886 requested
bytes per backend); it includes retained table allocations and the remaining
six native payloads. The allocator may retain pages after these frees.

## Replay and audit

Use exact Rust **1.100.0**, Edition **2024**. Supply the available compiler and
dependency cache through the normal Cargo environment. The measured executable
was built with the release profile in Cargo.toml (thin LTO, one codegen unit).

```sh
cargo build --release --offline
./target/release/minimum-coordination-census > results/raw.jsonl
python3 audit.py
```

`results/raw.jsonl` is the full small stdout, `results/audit.json` recomputes the
per-operation figures and expected deltas, and `results/receipt.json` binds the
compiler, local source and executable. The independent protocol review of the
separate parked control is in `../review/PARKED_PROTOCOL.md`.

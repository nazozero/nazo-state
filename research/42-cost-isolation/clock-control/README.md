# Deadline encoding component control

This caller isolates one identified operation: unnecessary wall/monotonic clock
reads before serializing an untimed persistence change. It is **not** a complete
engine benchmark, a durability comparison or evidence for production adoption.

## Exact sources and wrappers

`prepare.py` extracts complete committed source modules, without text edits:

- A/C: `af3f425c13d345e168eddb91dec60ee53baee237` `src/durable.rs`, defined twice.
- B: `feccef1ebca029e18aee2b2c4c70ad1b46bfc88f` `src/durable.rs`.
- Shared native Store/Committer/Journal modules are read from baseline and
  asserted byte-identical to the candidate before generation.

The full source modules are included in one executable. Research-only wrapper
files are appended in their module scope so they can call the real private
encoders; their bytes and source bytes have separate SHA-256 identities in
`source-manifest.json`. The baseline transaction wrapper reproduces the original
prepublication encoding loop; the candidate calls its actual extracted helper.
The native Store, journal and commit machinery compile to satisfy original module
dependencies, but are **not executed by this component**.

The baseline wrapper really calls `SystemTime::now()` and `Instant::now()` before
encoding; there is no fabricated timestamp, removal of those calls, or
subtraction of a separately timed clock estimate. The candidate calls the actual
lazy helper. Both then run the original Postcard slice serialization. Wrappers
are `inline(never)` and the same measured loop uses an opaque function pointer
and black-box input/output to prevent hoisting or deleting repeated encoding.
This extra caller boundary is common to A/B/C and is part of the measured cost;
it is not the exact inlining context of the full engine.

## Cells, controls and accounting

Cells are untimed Put, Delete, two-key untimed transaction (`tx2`), and one timed
Put (`ttl`). Native inputs are fixed `Vec<u8>` of 64 bytes or an explicitly
selected 4096 bytes, preallocated outside measurements and reused by reference.
Each encoding still allocates and destroys its real output; transactions retain
their operation-description Vec cost. No Store lock/hash/callback/native
mutation, I/O, sync, ACK, admission rejection or background worker is included.

Each round contains two four-run blocks with identical work counts:

- Even rounds: A/C A/A control `ACCA`, then A/B comparison `ABBA`.
- Odd rounds: A/B reverse `BAAB`, then A/C reverse `CAAC`.

One frame is one completed serialization, including both mutations for `tx2`.
The timer and `CLOCK_THREAD_CPUTIME_ID` are read only at block-run endpoints.
There is no per-operation clock, histogram or tail-latency claim. A fixed 1024
encodings per alias warm up each cell outside all recorded windows. Every
measurement reports raw wall and thread CPU nanoseconds, frame count, encoded
byte count, checksum and whether CPU time reaches 50 ms. There is no adaptive
run-length, seed or compiler-layout search. Function addresses are metadata;
compiler aliasing of equal A/C wrappers is allowed and visible.

Before and after a cell, all three implementations' untimed encoding bytes are
compared exactly and independently decoded. For timed Put, actual clock samples
intentionally differ: keys/value/expiration presence and future expiry are
checked, while exact deadline bytes are not claimed equal. Every untimed timed
run must also return identical fixed-work byte and checksum totals. These checks
occur outside measurement windows. The final completion record states run and
frame counts; a failed process must not be treated as a completed observation.

## Build and finite execution

Use the pinned Rust 1.100.0 toolchain and installed cache. The package has its own
workspace and locks exact production dependency versions, plus libc/serde_json
for measurement and machine-readable output.

```sh
python prepare.py --candidate-repo /path/to/checkout-containing-feccef1
cargo build --offline --release
```

`target/release/clock-control` is the regular Cargo entry point. A toolchain may
also report its actual executable under `target/release/build/.../out/`; retain
the resolved executable SHA-256. The implementation task compiled only; it did
not run this control or choose a performance-winning parameter set.

```sh
# Untimed structural validation only, no measurements:
target/release/clock-control --check-only --bytes 64

# Example fixed workload; caller must preregister the chosen count/order:
target/release/clock-control --ops 3000000 --rounds 3 --bytes 64 --cell all

# Optional large-value component, separately recorded:
target/release/clock-control --ops 250000 --rounds 3 --bytes 4096 --cell put
```

The executable does not obtain the project's shared timing lock or choose CPU
affinity; the coordinating runner must hold the agreed lock, pin its CPU and
record environment/cgroup/compiler/executable receipts. Do not run it alongside
other benchmarks or builds. Retain all fixed observations, including low-CPU
windows and adverse TTL/A-A comparisons. Component gains must subsequently pass
the complete DurableStore path before supporting an adoption decision.

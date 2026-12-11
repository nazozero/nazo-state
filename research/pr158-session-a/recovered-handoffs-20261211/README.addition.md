`list_read_alloc.rs` is a separate Native allocation probe. Link the same probe
source to each revision's identity-verified `nazo_state` rlib with the same
compiler flags and feature union. It does not replace a failed timing
calibration and emits no throughput or latency measurements. Invoke it as
`list-read-alloc [OPERATIONS [WARMUP]]`; defaults are 256 operations per cell and
16 warmup operations. Its 96 JSONL rows cover four-element lists with 0, 32,
4096 and 524288-byte elements, fresh RPUSH and one real LPOP/RPUSH rotation,
owned LINDEX and borrowed singleton visits at both ends, missing keys and both
out-of-range boundaries. Every response and each cell's complete final list
are checked; a zero-byte hit remains distinct from a missing element.

Only the probe executable wraps Rust's System allocator. It records alloc,
alloc_zeroed, realloc and dealloc separately, including requested layout bytes
and realloc's old/new sizes. These are allocator requests, not retained heap
size or RSS. Warmup, fixture construction, final checks and JSON formatting are
outside each counting window; owned replies are dropped inside the window.
The rotation is reported as rotated with `wrap_verified:false`, meaning that
the probe did not inspect the private ring format to prove payload wrapping.
No expected allocation count is embedded in its correctness assertions.


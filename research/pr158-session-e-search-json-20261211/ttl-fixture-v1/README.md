# TTL borrow fixture recovery

## Observed failure

The Search/public-JSON independence source `0de7232c79afeb8c8674bb2071d3c1ac1d22a296`
(tree `be86405f5bf75802b62ba227eb3baf278c2d20e3`) ran in Actions
[48776479220](https://github.com/nazozero/nazo-state/actions/runs/48776479220).
Its correctness job `149953545884` passed the source/dependency checks,
formatting, full workspace/all-targets/all-features Clippy, core no-default
suite, and core persistence suite. The later workspace/all-features suite
failed in the existing `tests/ttl.rs` test
`expiration_setter_waits_for_a_borrow_and_checks_liveness_after_admission`.
The reader's first assertion at line 113 found `None` instead of `Some([118])`;
the following `acquired.recv()` failed because that reader had panicked.
The TTL target reported three passed and one failed.

The original fixture arms a 100 ms deadline before spawning the reader.
`ByteStore::read` samples wall time after acquiring the read guard. If the
reader first runs after the deadline, it correctly sees no live value and
cannot reach the concurrency assertions. This result does not demonstrate
a Search/public-JSON product regression. It also does not validate the new
capability closure: every reduced-capability step after that workspace
failure was skipped, including Search-on/public-JSON-off and feature-union.

The default ThinLTO `release-correctness` job `149953546365` completed all its
listed build and fault gates. The native-service and optimized-correctness
jobs were skipped for this branch push and are not counted as passed.

## Fixture-only correction

Capture the fixed observation used to construct the same 100 ms deadline
and obtain the held borrow through the existing public `read_entry_at` API.
That API is unconditional in `src/byte_memory/mod.rs`; it requires neither
`fixed-clock` nor any other Cargo feature and holds the same shard read
guard for its callback. It evaluates entry liveness at the supplied command
observation, so thread startup delay cannot invalidate the initial borrow.

The writer still calls the real `expire(k, None)` implementation. The
attempt/acquired channels, real deadline wait, borrowed value assertions,
`completed == 0` while held, `completed == 2` after release, and final key
absence assertions are unchanged. No TTL extension, retry, feature gate,
production edit, or weakened assertion is introduced. This is a snapshot
borrow test; it does not prove that the writer was scheduled before expiry,
which the prior channel order also did not prove.

## Evidence and validation boundary

`original-correctness.log.gz` is the exact UTF-8 decoded job log returned by
the GitHub connector, compressed with `mtime=0`. `receipt.json` records raw
and gzip lengths and SHA-256 hashes. The original failure is retained.

Local validation is limited to direct installed Rustfmt (`--edition 2024
--check tests/ttl.rs`), Git diff whitespace checks, source/API inspection,
and the frozen-source manifest. No local Rust build, test, service, or
benchmark was run. The corrected source needs its own actual CI result;
this evidence does not mark any skipped capability test as completed.


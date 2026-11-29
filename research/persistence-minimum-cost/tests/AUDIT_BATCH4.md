# Four-frame writes and lazy TTL clocks: independent review

This supplements the earlier single-frame vectored-write review. Exact source
hashes and results are in [`BATCH4_RESULTS.json`](BATCH4_RESULTS.json) and
[`batch4-clocks-correctness.json`](../evidence/batch4-clocks-correctness.json).
The reviewed journal SHA-256 is
`a97efbdc2cc0d28c26200a2e370df617564e155f42b6fe01eb79117ee7b680b1`;
the durable wrapper SHA-256 is
`e816b144fc6b5f91a2462bd50fc6d5e2e123ebcdd1c56467851469186aceb91f`.

## Results

The root crate passed no-default-feature tests, all-feature debug and release
tests, formatting, and strict all-target/all-feature Clippy. The fault harness
passed strict Clippy and **22/22 syscall-fault scenarios**. Tests used real WAL
files under the workspace filesystem; Cargo build artifacts were under `/tmp`.
All execution occurred while holding the shared timing lock.

The original 18 public-API cases passed against this candidate. Four additional
cases include the actual private `src/journal.rs` through a `#[path]` module:

| Injected boundary across six independent frames | Outcome |
| --- | --- |
| Short write at the first frame boundary | Retry succeeds; all six frames replay |
| Short write after two frames, inside the third payload | Retry succeeds; all six frames replay |
| The same partial write followed by `EIO` | No acknowledgement; exactly the first two frames replay |
| First four-frame write succeeds, second chunk returns `EIO` | No acknowledgement; exactly the first four frames replay |

The second and sixth frames have empty payloads. Every case preserves a preceding
acknowledged frame and verifies an additional successful append after reopening.
The failure cases retain journal poison and directory ownership. The prefix
counts refer to distinct transactions, not partially recovered writes inside one
transaction. A failed batch may leave complete unacknowledged transactions.

## Source review

The chunk loop preserves the original iterator stopping rule. The first `None`
ends the iteration, including for a non-fused iterator: an empty chunk exits
immediately, and a nonempty short chunk exits after its write. A full chunk makes
one subsequent attempt to read the next element. No element after a returned
`None` is consumed.

Each transaction retains its own length, inverse length and CRC. The only batch
sync remains after all chunks; a partial write or later-chunk error reaches the
existing poison path without advancing the coordinator's durable watermark.
Recovery may therefore keep complete frame prefixes while discarding an
incomplete final frame. The experiment above exercises both a cut within a frame
and an error after a complete four-frame chunk.

Headers, payload references and iovecs live on the stack until that chunk's
`write_slices` finishes. The change adds no heap allocation or payload copy.
Its four-header/eight-iovec setup also runs for a one-frame batch, so source
inspection alone does not establish a performance improvement on ordinary writes.

Lazy clock capture is scoped to one call's encoding pass. The first expiring Put
captures one wall/monotonic pair, reused for every later TTL change in the same
transaction. Keep, Delete and nonexpiring Put need no mapping. Empty and all-Keep
transactions return in the core before the commit hook. A deadline already past
the captured monotonic instant is still encoded as Delete, preventing revival of
an earlier value. The clock pair is captured later than in the original code,
but that only changes how an already expired new value is represented; it does
not make an expired value visible. Serialization and deadline-range errors still
precede queue entry and publication.

No blocking correctness defect was found. This is finite test evidence and a
source review; it is not a physical power-loss test or a proof of all concurrent
schedules. The benchmark build receipt is separate: an initial combined run
correctly rejected source attribution after the independent benchmark metrics
file changed during its build. Its temporary frozen binary was removed; final
benchmark attribution requires a fresh stable-source build receipt.

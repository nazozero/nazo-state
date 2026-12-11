# Session G: direct HYLL single-key count candidate

## Identity and current status

- Exact parent: `3207c15d75d926846fde6d3e368d4de81a4dca3d`.
- Independent branch: `research/pr158-session-g-hll-stream-20261211`.
- This is a new unvalidated candidate. No local compiler, product service,
  correctness test or performance experiment was run while the main Native
  protocol study held the shared heavy-resource lock.
- The prior `e87f0f6` and `ba452da` candidates remain rejected by their stable
  EmbeddedCommands refresh counterexample. This source does not replace that
  evidence or relabel those candidates as accepted.

## Necessary work removed

The existing real `hll-refresh` driver uses one element, asserts sparse
encoding and times DEL + PFADD + PFCOUNT. A dense-only improvement cannot
address that counterexample. This candidate changes the single-key PFCOUNT
callback to read an immutable borrowed HYLL view, keeping the existing
`Native::edit` mutation, expiry, observation and persistence path.

The old public `decode`, `encoded`, `estimate`, `add`, `merge`, PFADD,
`dense`, `sparse_description`, hash function, sigma and tau bodies are unchanged.
Multi-key PFCOUNT/PFMERGE still use their original decoder and estimator. A
private arithmetic tail in `count.rs` matches the original estimator's exact
operation order and calls the same sigma/tau. This avoids moving or changing
machine-code inputs in those unrelated method bodies; it does not establish
that the resulting linked binary has identical layout or performance.

| Input | New single-key action |
|---|---|
| Missing | Existing edit callback returns Keep and zero |
| Valid cached dense | Header/size check, original cached count, Keep |
| Valid cached sparse | Complete run validation, original cached count, Keep |
| Invalid cached dense | Three packed bytes produce four histogram entries; copy original body and write the new cache |
| Invalid cached sparse | First checked run pass computes histogram and canonical length; second checked pass writes the selected canonical representation |

The sparse path coalesces adjacent equal-valued runs independently of their
original opcode boundaries. It uses the parent's total canonical threshold:
3,000 bytes including the header remains sparse; 3,001 promotes to dense.
The final representation is allocated after complete first-pass validation.
No 16,384-byte register array, run array or discarded sparse output is kept.
A dense promotion writes directly into the final zeroed packed body.

All six-bit dense values 0..63 remain accepted. The estimator still uses its
original bins, loop order, constants, rounding and integer conversion. A
result whose high cache bit remains set is written in full and causes the
same later Put decision; no independent invalid-bit clearing is introduced.

## Exact semantics retained

- Cache-valid nonminimal sparse bytes are never normalized or promoted.
- Cache-invalid sparse bytes are normalized even if the original input is
  much larger than its canonical representation.
- Existing dense input stays dense, with every body bit preserved on refresh.
- Reserved header bytes survive. Header/type errors retain their priority
  over sparse-content errors; all sparse input and exact register coverage
  must validate, including on cache hits.
- Every invalid-cache success returns Put, even when the resulting bytes are
  identical. Keep/error paths and missing-key behavior remain in the same
  storage callback. The shared edit layer retains absolute TTL and WAL policy.
- This is pure Rust and changes no public API, Cargo feature, dependency,
  persistent format, allocator, cross-key resource or shared execution state.

## Frozen oracle and pending correctness gates

The test-only `parent_3207.rs` is restored byte-for-byte from the original e87
research branch. It records the exact original HLL source SHA-256
`2116393c4d98a532afe081fade9fc3f59f5179b92fac5a01f04aae41f672c8ee`.
Its own copied test-oracle file SHA-256 is
`386962216273176db34db712dfaf68f160dde7e1bb005e8a98af2f8567c20507`.
No candidate implementation supplies the oracle's expected registers, estimate,
encoding or cache decision.

Five inherited common tests cover noncanonical representations, all sparse
opcode classes, complete error precedence, cache flags, full Native bytes,
allocation identity for Keep/error paths, absolute TTL and Write/Sync reopening.
Five added tests cover:

1. Canonical totals 2,999 / 3,000 / 3,001, both compact and split-zero source
   representations, and cache-valid Keep above the threshold.
2. Equal runs crossing short/long-zero and nonzero opcode boundaries, including
   group-of-four remainders; each such input must be accepted by the parent.
3. Every rank 0..63, all four six-bit alignments at both ends of the dense body,
   and 32 deterministic arbitrary packed bodies.
4. Each of the 16 header byte positions with six boundary values, inherited
   exhaustive cache-flag coverage, and repeated high-bit count Put decisions.
5. Write -> Sync -> Write reopen for the sparse/dense threshold and high-rank
   cases, complete stored bytes, deadlines, cache-hit WAL stability and repeated
   invalid-cache writes.

These are source-level test additions, not passing runtime results. Rustfmt
parsing/checking used the available 1.100.1 toolchain's rustfmt 1.11.0; the local
1.100.0 toolchain has no rustfmt component. Research compilation and hosted CI
must still use their separately recorded exact Rust 1.100.0 contract.

## Next action and acceptance boundary

Publish this independent committed candidate and run its exact SHA's isolated
CI correctness gates. Keep baseline and candidate source identities separate;
no e87/ba452 patch overlay belongs in either arm. Only after actual correctness
passes, reuse the frozen 33-cell G research contract against exact 3207:
Native/EmbeddedCommands/TCP full-feature surfaces, six pairs, original A/A
conditions, original sparse refresh driver and all unfavorable results.

The primary remaining risk is real Commands sparse-refresh throughput/CPU,
not the existence of a theoretical smaller working set. Dense histograms,
canonicalization, code layout and the new call boundary need measurement.
Do not claim an allocator, tail-latency, RSS, TCP or global Pareto improvement
from this source change or from static review. No production adoption is
requested by this checkpoint.

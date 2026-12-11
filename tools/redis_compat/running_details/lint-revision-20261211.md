# Test helper revision after real CI observation

Remote head `fa9ce4de3935ce5ad2e5dd93a234f67c9244214e` completed the specialized
five-positive/two-negative lifecycle gate in run `48782790201`. Its original
raw artifact and test-source identity remain retained. The companion normal
CI `48782789933` stopped at Clippy job `149975308741`: the RESP2 test-only field
helper used `chunks_exact(2)`, rejected by `clippy::chunks_exact_to_as_chunks`.
It did not reach the workspace runtime test step.

This revision uses `as_chunks::<2>().0.iter()` in that helper. Both forms iterate
complete adjacent pairs and ignore any final incomplete pair. Assertions,
inputs, production code, deterministic interleaving hook and both production
rollback patches remain unchanged. The frozen protocol updates only the test
file hash/length and the exact panic-line coordinates shifted by two source
lines; original coordinates and hash remain in the preceding Git object and
raw evidence. The marker, exact test name, exit and restored-source gates are
not weakened. The new complete source must pass both the specialized gate and
normal CI; no local Rust test or benchmark was run to produce this revision.

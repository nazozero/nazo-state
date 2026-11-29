# Complete-path decision after 450 new observations

Measured source: `0c3f24eae79a6b86b495834d4e7562ad46414f57`.
The existing expiry-summary change removes work, and the new complete-path
campaign confirms its conditional maintenance benefit. It does **not** establish
a general replacement win, a no-regression default, or the final objective of
beating Kevy Embedded, Redis and Valkey on all required metrics.

At 65,536 native u64 keys and the existing default 256 shards, the median
complete sparse-expiry cycle falls from 6,162.175 ns to 1,626.675 ns. The full
no-due sweep falls from 5,244.054 ns to 230.599 ns. Actual linked code confirms
that unready shard positions bypass read-lock acquisition/release. Due shards
still scan their records. At 16 shards, scanning dominates and the sparse cycle
does not improve materially (20,138.093 vs 19,820.069 ns).

The adverse results are binding. Native ordinary read is 34.987 vs 38.982 ns;
churn P99.9 is 480 vs 586 ns; tx2 P99.9 is 517 vs 564 ns. Four-worker byte read
is 16.427 vs 14.059 M/s, while Kevy reaches 18.682 M/s. Four-worker mixed50 is
7.702 vs 6.285 M/s, while Kevy reaches 7.266 M/s. Memory is similar, not a
demonstrated material reduction. Large-inline lifetime and individual bad tails
also remain. Wide run ranges are not an excuse to discard unfavorable evidence.

The transaction-only control has a lower tx2 median (191.388 vs 203.969 ns),
but this is not a blanket transaction or tail guarantee. Temporary per-call
indices have a cost, and arbitrary large declared sets were not timed.

Therefore the PR remains a reviewable candidate on an independent branch.
Main is not merged and no extra timer tree, routing layer, participant protocol
or adaptive policy is added to rescue the result. The next acceptance work must
resolve the ordinary-path/resource regressions under a defensible hardware
budget before promotion. Physical-host/PMU gate #35 remains unresolved.

The 450 observations, all regressions and source-bound receipts are preserved.
`results/complete-paths/runs.jsonl.gz` is a lossless compact archive; decompress
it to `runs.jsonl` before reproducing checks that use the original filename.
The original uncompressed SHA-256 remains in `receipt.json`. No per-operation
latency vector was retained; exact raw quantiles cannot be reconstructed later.

The separate 108-process external plan is a bounded deployment and configured
synchronous-ack diagnostic using the pre-existing adapter. Its weaker checksum
oracle, transport costs, batch-vs-operation tails and storage limitations are
explicit. It cannot override this full-path no-promotion decision.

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

The separate 108-process external diagnostic is also complete (72 memory,
12 pipeline32, 24 configured synchronous-ack observations). Four-worker Nazo
read is 10.059 M/s versus Kevy's 12.547 M/s; mixed50 is 6.072 versus 7.100 M/s.
Configured synchronous-ack write is 1,475.4 / 3,576.2 operations/s with one/four
workers; every durable run has insufficient samples to admit P99.9. Its weaker
checksum oracle, transport costs, batch-vs-operation tails and virtual-storage
limitations are explicit. This evidence reinforces rather than overrides the
full-path no-promotion decision. See `REPORT.zh_CN.md` and
`audit/DEPLOYMENT_REVIEW.md` for all four products and the exact boundaries.

Latest P/Q fixed evidence is tracked separately in `audit/PQ_REFRESH.md`.
P's completed R2 rejects the guard array as a default despite one fewer
allocation: hot-pair throughput and CPU regress. Its sole recommended patch
moves rejected candidate Drop outside the existing lock using the callback
result. That narrow follow-on and Q's absent-only lazy-insertion constraint
are concrete continuation inputs. They do not authorize new coordination or
routing modes, or retrospective performance claims for code absent from the
measured source. P's initial experimental bundle must not be integrated.

Q's final R2 (`934fb464`) has now completed 403 timing and 31 census processes.
It rejects the six-predicate full-hash prefilter as a default despite long-key
miss wins, and confirms retaining cached hash, inline ownership and absent-only
lazy insertion. No new production patch is requested by Q.

After publishing all 558 observations at `57f07a0`, the current source adopts
only P's final two-method rejected-candidate Drop patch (8 additions, 4
deletions). Four inherited targeted tests pass in debug and release on this
combined engine, along with fmt and strict Clippy. This is a separate
post-measurement source: no old throughput/CPU/memory/tail result is attributed
to it. The no-promotion decision remains. See `POST_MEASUREMENT.md`.

The follow-up ordinary-read ELF audit successfully locates the timed u64/u64
action: normal hash/admission/probe/Eq/TTL/value/unlock instruction structure
matches across the three controls; only a cold panic-source pointer differs.
Caller stack slots/frame size and code positions do differ. This excludes a
direct extra gate/origin load in that action, but neither explains the retained
regression nor proves equal total cost. See `audit/ORDINARY_READ_CODEGEN.md`.

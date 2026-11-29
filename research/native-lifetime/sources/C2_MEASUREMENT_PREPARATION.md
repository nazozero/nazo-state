# C2 measurement preparation and bounded executable review

The C1 evidence remains immutable. This follow-up distinguishes certificate
ordering from the complete publication/reclamation path; it does not use a
detached atomic probe to infer native-object performance. The benchmark author
performed this assembly and boundary audit, so it is not a second-author
benchmark verification. Core ownership and ordering review is separate.

## Frozen-executable evidence before the full run

Both release binaries use Rust 1.100.0, Edition 2024. Default SC binary SHA-256:
`18afc829b8d0b4bf1cb4fdbd2c4d6e8187be6ecd3b3bf252816504cfd36c47fa`.
The same source with feature `release-narrowing` has SHA-256:
`4eae7a76bacbb4045f732ab195abdb55897b7e8b3d9342b7c1a4607b0ea29050`.

`results/c2-assembly-audit.json` records exact source/binary identities,
selected instructions and hashes of the inspected function bodies. The
actual point call and the inlined whole-snapshot path retain native byte and
version accesses. The successful SC point path has three memory `xchg`
operations; the Release variant has one, with ordinary stores for narrowing
and guard return. The actual successful snapshot path changes from two
`xchg` operations to one. Root validation remains. These counts exclude
retries and do not describe retired instruction counts or measured coherence
traffic. The two compiled layouts need not otherwise be instruction-identical.

Writer code checks the successful-operation counter modulo 64, calls the
actual candidate collector, and only then obtains that operation's latency
end timestamp. Every successful write is sampled in the separate latency
process; the previous periodic 1/4 sample would alias with batch 64. Point
read sampling remains 1/64 and whole-snapshot sampling remains 1/1.

The corrected completion clock starts immediately before the coordinator
waits at the common start barrier. This conservatively charges any remaining
worker setup/barrier wait. It cannot omit worker execution if the coordinator
is scheduled late after release. Its endpoint includes final collection,
final logical-state verification and destruction of the domain/current native
objects. Domain-drop and final-drain times are separately recorded. This is
not a hardware-global service-arrival timestamp; per-worker intervals and
whole-process CPU/wall time are also retained.

Twenty-four short smoke processes produced 72 role rows with successful
affinity and logical-state checks. Additional checks establish that the phase
interval covers every worker interval, the lifecycle covers phase plus domain
drop, every latency-pass write was sampled, and inline collection passes equal
the number of complete 64-write batches. Candidate reclaimed views/objects
equal successful writes, final pending views are zero, and final retained
native owners are exactly N-1 reachable unchanged objects. These are smoke
and accounting results, **not comparative timing conclusions**. Exact commands
and rows are in `results/followup-smoke/`.

## Interpretation constraints for the full run

The ordered-certificate comparison keeps the same native path and uses the
same source checkpoint. Read-only cases can expose the cost of unnecessary
SC stores in this implementation. Mixed saturated cases must retain achieved
write rates, since a faster writer also changes reader pressure. The 100k/s
pacer never catches up after a pause; its target is not a guarantee that all
backends achieved equal load. Skipped periods and actual rates remain evidence.

The 4096-byte placement comparison changes both collection placement and
batching. It can test whether the C1 cost is invariant under these choices;
it cannot isolate allocator locality from batching, scanning and scheduling.
Inline64 moves collection cost into the 64th write, so all-write P99/P99.9 and
lifecycle-inclusive completion rate must accompany throughput. The background
policy still charges final drain and domain destruction. Neither policy may
hide deferred work outside the reported complete interval.

Observed retention maxima are collector observations. They exclude uncut
chains growing between scans and are not continuous live-allocation, RSS or
PSS peaks. No hardware PMU, physical isolation or NUMA claim is available on
this shared guest. Preserve all repeats and reverse results. The full matrix
and exact budget are specified in `EXPERIMENTS.md` and
`scripts/run_followup.py`; the full follow-up has not been run for this review.

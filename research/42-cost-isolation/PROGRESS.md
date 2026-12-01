# Checkpoint after the first finite controls

2026-12-01. Production stays af3f425. No main merge or candidate promotion.

## Source fixed independently

- Lazy durable deadline conversion: local `feccef1ebca029e18aee2b2c4c70ad1b46bfc88f`.
- Guarded durable reader reservation: local `333cf679e4797ab92d63154ae1ae3319a92d9460`.
- Lazy ordinary-transaction TTL snapshot: local `352140a095a9ea7e0bea85356b6a6bca3704480e`.

Portable patches and their SHA-256s are in `candidates/`. Each applies directly
to af3f425; they are independent, not a combined architecture. Local commit IDs
are source identities and do not by themselves claim remote object availability.

## First controls completed, 04:42:15–04:47:56 UTC

1. Memory v2: 2 independent processes, 288 measured phases, each with a separate
   warmup. A=baseline, B=P2, C=duplicate baseline, D=reader reservation's ordinary
   Exclusive path. Full native64 state and returned-value oracles passed.
2. Deadline encoding: 96 64B and 24 4KiB fixed component runs completed, with
   baseline duplicate A/A controls. 64B Put/Delete/tx2 candidate/baseline paired
   CPU medians are 0.789063/0.417714/0.842287. TTL is 0.988278. These are encoding
   results, not whole-engine savings. 4KiB Put is 0.984591 with an adverse repeat.
3. Full durable path: 90 fresh processes, three rounds, five cells, separate
   throughput/latency passes, three implementations. All final-byte and clean
   reopen checks passed. This is not SIGKILL or physical power-loss validation.

The reader candidate's four-writer 4KiB throughput ratio is 0.8969 and CPU/write
1.1492 in the untimed pass. Its ordinary four-caller tx2 diagnostic is 0.8769
throughput / 1.1536 CPU/op. The A/A controls also have material variation.
These results block a general no-regression or adoption claim; identical source
or statically absent dispatch does not establish identical dynamic cost.

The closed-loop no-TTL mixed reader can perform far more reads with reservation
while the writer is in real sync. CPU per durable write then includes this extra
work, so it is not an equal-work CPU comparison. Writer throughput, reader
population and qualified tails must stay separate. TTL fallback does not obtain
the same reader benefit. Independent numeric review is in progress.

## Next finite question

The ordinary baseline `transact` unconditionally samples Instant even for no-TTL,
missing-only and N=0 transactions. The third, much smaller candidate lazily takes
one shared time only on the first TTL resident. All declared write guards remain
held, so the later common observation point is legal; every timed record still
uses the same snapshot. This is existing baseline work, not P2's added cost.

The third candidate's all-features 83/no-default 44 tests and strict Clippy pass.
It has not yet been measured at this checkpoint. A separate same-PID control
will use five independent processes per caller count, explicit guest worker
pinning, unchanged real RandomState, ABBA/BAAB and A/A. Actual clock-call counting
will be a separate non-performance mechanism check. Earlier results remain fixed.

Root checkout: `/workspace/scratch/47458dd4d978/nazo-state`.
First-control immutable receipts: `execution/`, `memory-control/results/fixed-v2/`,
and `full-path/results/fixed-001/`. Source/ELF hashes are bound in their plans.
Do not rerun these completed controls during recovery.

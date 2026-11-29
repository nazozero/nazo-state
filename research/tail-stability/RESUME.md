# Tail stability research — #51

Date: 2026-11-30, Asia/Shanghai. Branch: `research/tail-stability-20261130`.
Fixed parent: F7 `ac8f72426d1563c524b933df5c50b9980f461033`. Main is unchanged.

## Result and actual completion

**Keep the F baseline; leave draft PR #56 unadopted.** The upgradable checkpoint
read guard preserves reader progress and checkpoint serialization in real-engine
tests, but the complete 30-run checkpoint matrix fails CPU, writer-tail,
throughput and repeat-stability acceptance. Pure-read CP CPU/op rises about
19.5% in all three repeats; split traffic has worse writer P99, CPU and drained
throughput in every repeat. All adverse controls remain in the data.

Saved formal results: **86/93 runs, 15,090,000 measured requests, 904 arrival
windows**, comprising checkpoint 30/30, comparators 51/51, durability 5/12.
All 86 saved runs exit successfully and pass their payload checks. There are
**seven missing receipts**, not seven measured failures. The raw process/server
CPU gate is false for 85 runs and true only for `sync-nazo-durable-r0`.

The comparator matrix does not show stable universal leadership over Kevy,
Redis or Valkey. Native API and TCP deployment costs remain separate. See
[REPORT.zh_CN.md](REPORT.zh_CN.md), [HANDOFF_TO_F.md](HANDOFF_TO_F.md),
[FINAL_DATA_REVIEW.md](review/FINAL_DATA_REVIEW.md) and
[COMPARATOR_DATA_REVIEW.md](review/COMPARATOR_DATA_REVIEW.md).

## Control-session loss: do not start a duplicate campaign

After UTC 18:51 on 2026-11-29, executor session 61723 stopped being addressable
(`Unknown process id`). The durability ledger last appended at UTC 18:50:41,
through `sync-kevy-durable-r1`. The next Redis-r1 temporary directory and server
log exist, but no completed worker receipt is available. The shared timing lock
remains held; separate new PID namespaces cannot identify its holder or prove
whether the old controller exited. No guessed PID was signalled, lock replaced,
duplicate controller started, or synthetic measurement row added.

`results/control-session-loss.json` and the independent review retain this
uncertainty. Exactly seven planned rows remain missing in `summary.csv`.
`summarize.py` returns 1 for that incomplete inventory; the two complete phases
can be checked separately and have zero audit issues. Frozen plan/ELF identities
are unchanged. Recovery first requires verifying old controller/child state and
resolving the uncertain Redis-r1 attempt. Do not silently rerun it as a first
attempt or repeat terminal rows for better results. A later evidence commit is
not automatically an accepted measured source; restore the recorded source
identity explicitly when a verified recovery is possible.

Two fixed-ELF software profiles were planned only after the formal campaign.
`profile_checkpoint.py` has passed AST and static ownership/timeout review,
**but has not been run**. It does not supply samples, callchains or cleanup
runtime evidence. See `review/CPU_DIAGNOSTIC_PLAN.md`.

## Frozen source and test evidence

The first five formal rows used local `45b2c475…` / published `e412862b…` with
the polling-lock runner. The remaining saved rows used published
`224a684d4eb7e19c7e1a13038c6eb4f74d943d16` with blocking lock acquisition.
The first five rows were retained byte-for-byte; only pre-setup lock acquisition
changed. Details: `results/lock-acquisition-correction.json`.

- Harness SHA-256: `de4c05062fd252d0f06613a975704fb87d64eca23168b7ef26e79d5c5ca683b6`.
- Parent ELF: `a35b63fd2946fab186f7d0c8bfe19095b396ca9ea473cee3eaab5678c208c4d8`.
- Candidate ELF: `54d037ea11ab3ad0009bb0869167ec2b1774991c2c628dc0b65c15abda93f212`.
- Exact compiled inputs and toolchain: `results/build.json`; independent Git byte checks cover 24/24 variant inputs.
- Debug/release: each 57 unit/integration plus 2 documentation tests passed. Original write guards and naive read guards fail the targeted negative controls. Fmt and strict Clippy passed. The initial ENOSPC build failure and same-source retry are retained.

Six initial runs without the existing timing lock are quarantined in
`results/uncoordinated-prefix.jsonl.gz`; an interrupted seventh invocation is
recorded in `results/coordination-correction.json`. Eight smoke runs remain
preflight only. None is promoted into accepted formal timing.

Formal raw stdout ledgers are stored losslessly as `.jsonl.gz`. The summarizer
accepts these archives directly when plain active ledgers are absent. The
snapshot manifest binds stored and decoded bytes; it does not turn missing
rows into completed experiments.

## Ownership and hardware limits

P #33 owns transaction retirement, Q #34 capacity, D #49 journal/sync cost,
TTL #50 expiration. F #42 receives the minimal hunk handoff and coordination
status. Do not overwrite their newer durable/store files with this branch.
The two-file patch passed a read-only apply check on the observed F tree;
that is not a new integrated build/test on F's later head.

The guest reports Xeon Platinum 8573C and CPUs 0–8; actual WAL storage is
`/workspace` on `/dev/vdb` ext4. Hardware cycles/instructions, physical
exclusivity, cache-coherence attribution and power-loss proof are unavailable.
The shared flock coordinates participating workloads only. #35 remains open;
no successful software profile or long-term stable-tail claim is made here.

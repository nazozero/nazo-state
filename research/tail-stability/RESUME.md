# Tail stability research — #51

Branch: `research/tail-stability-20261130`. Fixed parent F `ac8f72426d1563c524b933df5c50b9980f461033`. Main is not changed.

## In progress

Hypothesis: checkpoint holds all shard write guards while only reading/serializing live records and syncing replacement WAL. Upgradable read guards can preserve writer exclusion and single-checkpoint serialization while allowing ordinary reads. Plain read guards are rejected because simultaneous checkpoints can race for the journal.

No performance claim yet. Formal physical exclusivity/PMU gate #35 is still unavailable. This workspace reports Xeon Platinum 8573C, CPUs 0–8; The root filesystem is tmpfs; actual WAL runs use the separately mounted `/workspace` filesystem (see environment receipt). Filesystem sync calls are not physical power-loss evidence.

P owns transaction retirement reuse (#33); Q owns capacity (#34); #49 owns journal cost; #50 owns TTL. Ownership notice has been posted to each and F #42.

Next: run progress/serialization/recovery tests, freeze source and build identities, measure matched absolute-arrival schedules plus no-op calibration, report all favorable and adverse reader/writer/checkpoint results. Do not rerun previous rounds.

## Final formal-source freeze

Formal plans: 30 checkpoint + 51 comparator + 12 synchronous-ack runs = 93. No formal run completed at this freeze. Exact source inputs/ELFs: `results/build.json`; old eight-run preflight identities: `results/preflight-build.json`. Final harness SHA-256 `de4c05062fd252d0f06613a975704fb87d64eca23168b7ef26e79d5c5ca683b6`; parent ELF `a35b63fd2946fab186f7d0c8bfe19095b396ca9ea473cee3eaab5678c208c4d8`; candidate ELF `54d037ea11ab3ad0009bb0869167ec2b1774991c2c628dc0b65c15abda93f212`. Native caller/background CPU scopes and sampling brackets were fixed before formal timing.

Local runner supports exact-plan resume; never repeat terminal rows to pick favorable results. The source diff is reviewed in PR #56. Whole debug/release suites: 59 passed each; two invalid locking variants fail the targeted controls. No main merge.

## Coordination correction before accepted timing

Six initial complete rows are quarantined in `results/uncoordinated-prefix.jsonl`: the original runner did not acquire the existing shared timing lock. A seventh incomplete call was interrupted via the executor (exit130); no owned workload remains from that session. Full details/times/hashes are in `results/coordination-correction.json`. All outcomes remain preserved and are not accepted timing evidence.

The runner now acquires `/tmp/nazo-state-round5-timing.lock` per complete run and waits for 256MiB free workspace capacity. It uses the same previously frozen ELFs and plans; only orchestration changed. A subsequent whole 93-row campaign is a separate corrected-protocol dataset, never a selective favorable retry. Shared space filled during bookkeeping after interruption; only owned derived targets were cleared, keeping all final ELF copies and evidence.

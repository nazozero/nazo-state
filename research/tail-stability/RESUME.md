# Tail stability research — #51

Branch: `research/tail-stability-20261130`. Fixed parent F `ac8f72426d1563c524b933df5c50b9980f461033`. Main is not changed.

## In progress

Hypothesis: checkpoint holds all shard write guards while only reading/serializing live records and syncing replacement WAL. Upgradable read guards can preserve writer exclusion and single-checkpoint serialization while allowing ordinary reads. Plain read guards are rejected because simultaneous checkpoints can race for the journal.

No performance claim yet. Formal physical exclusivity/PMU gate #35 is still unavailable. This workspace reports Xeon Platinum 8573C, CPUs 0–8; The root filesystem is tmpfs; actual WAL runs use the separately mounted `/workspace` filesystem (see environment receipt). Filesystem sync calls are not physical power-loss evidence.

P owns transaction retirement reuse (#33); Q owns capacity (#34); #49 owns journal cost; #50 owns TTL. Ownership notice has been posted to each and F #42.

Next: run progress/serialization/recovery tests, freeze source and build identities, measure matched absolute-arrival schedules plus no-op calibration, report all favorable and adverse reader/writer/checkpoint results. Do not rerun previous rounds.

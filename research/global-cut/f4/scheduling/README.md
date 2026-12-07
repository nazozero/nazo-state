# Parallel copy controls on the local Linux volume

The 36-run F3 experiment in scheduling.zip applies cold-copy-f3.patch to the F3 engine at a71b8e24. Each run includes all foreground work, scheduled saves, the final save and a separate correctness check. There are four paired repetitions in each workload. On this volume the four-caller 4 KiB rotation case rose from 22,159 to 37,579 ops/s after scheduling independent shard copies concurrently. The single-caller small case stayed below Kevy. The JSONL records the executable digest in each row.

The 60-run follow-up used an intermediate sealed engine. It predates the missing-shard initialization fix. The archive retains that exact Rust workspace, its control inputs, the scheduling change, and the raw unfavorable observations. Use ../bench for the final three-container results. No executable is distributed.

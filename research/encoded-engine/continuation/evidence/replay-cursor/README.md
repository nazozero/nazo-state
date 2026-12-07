# Validated cursor versus operation descriptors

Both arms start at e51fb83d with the private-replay.patch from the continuation directory. Apply cursor.patch only to the second arm. Build the fixed-clock feature of each tree in its own release target, then link the continuation reopen.rs harness using the existing persistence/compile_bench.py helper and that arm's exact rlib. The benchmark uses a fresh process per sample and checks all live bytes after timing. Set an allowed CPU and supply an ext4 scratch directory with sufficient space for the WAL.

```sh
python3 run.py /absolute/descriptor-binary /absolute/cursor-binary /ext4/scratch measurements.csv 2
```

The control retains decoded descriptors until structural validation finishes. The cursor keeps the first decoded operation, validates the immutable suffix, and walks only that suffix a second time. Both verify the frame CRC and its exact end before changing the private table. The spanning-value workload stays on the streaming path in both binaries.

Eight alternating pairs on the local shared host produced cursor/control median elapsed ratios of 0.952 for singletons, 0.971 for 32-operation batches, 0.989 for 16 KiB overwrites, 1.031 for spanning values and 0.860 for dense deletes. On the dense case the ratio of per-process high-water RSS was 0.504. The wide-frame control demonstrates variation even where source routing is unchanged. The CSV records all data and identical WAL hashes. The local and hosted panels used distinct builds.

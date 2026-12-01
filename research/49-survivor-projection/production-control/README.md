# Production WAL and explicit checkpoint

Source commit `af3f425c13d345e168eddb91dec60ee53baee237`. The driver uses the production persistence feature and public API under Rust 1.100.0, Edition 2024. The build adds one example to a fresh git archive. The production source and lockfile are preserved.

Both arms use a fresh tmpfs directory, 16 shards, three transactions of 21 keys each with 4 KiB values, and 256 replacements of a separate 32 B value. Both close and reopen after the 128th and 256th updates and verify all 64 final values. The checkpoint arm calls the production checkpoint every 16 updates. The reference has 16 maintenance calls. The research fold driver separately accounts for two final drain calls.

| One completed lifecycle | Keep WAL | Checkpoint every 16 |
| --- | ---: | ---: |
| Successful reads from data files, B | 538,826 | 516,926 |
| Successful writes to data files, B | 273,061 | 4,408,469 |
| Bytes written by 16 checkpoints | 0 | 4,135,408 |
| File / directory syncs, including opens | 262 / 15 | 278 / 31 |
| WAL bytes read on middle reopen | 265,765 | 258,463 |
| WAL bytes read on final reopen | 273,061 | 258,463 |
| Final allocated regular-file bytes | 274,432 | 262,144 |
| Peak allocated regular-file bytes | 274,432 | 524,288 |
| Median whole-process CPU, ms (6 per arm) | 4.334 | 11.037 |

Production writes 57 B per hot transaction for these keys and values, including the changed value and its frame. The raw eight-byte-key research encoding writes 64 B. Each production checkpoint serializes resident state and needs zero input-file read bytes. The old WAL and new checkpoint file coexist while the new file is synchronized. Opening this path synchronizes four ancestor directories, the database directory, and the WAL. Counts change with path depth.

Build from a checkout containing the fixed commit, provide an empty destination name, and run on Linux with tmpfs mounted at /dev/shm. Cargo must have the locked dependency sources available offline. The counter needs a C compiler. Timing processes run without the counter.

```sh
sh production-control/build.sh /path/to/nazo-state /tmp/nazo49-prod
python3 production-control/measure.py /tmp/nazo49-prod/target/release/examples/control production-control/evidence.json
```

The counting run forwards libc read, write, fsync and fdatasync to their Linux syscalls. It classifies descriptors by backing file and type. The read totals at each reopen agree with independently observed WAL lengths. The successful checkpoint write totals agree with the sizes of the 16 replacements. Resource timings come from six pairs of entirely separate, uninstrumented processes in alternating order. They include initialization, the driver's phase reporting, verification, and process exit. TMPFS gives software-path evidence. The source layouts, open contracts, memory access and measurement overhead differ from the research driver.

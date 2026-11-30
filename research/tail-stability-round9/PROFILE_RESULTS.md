# U9 fixed-ELF profiles: actual zero-sample captures

## Result

Both planned fixed-ELF profiles were executed. **Neither produced a recorded
sample. This is a collection failure, not a sample-line parser mismatch.** The
original runner's `no_parsed_samples` states remain unchanged, and its overall
exit status was 1. The independent review classifies both containers as
`zero_recorded_samples`: two attempts, zero usable profiles.

The workloads themselves completed and passed semantic checks. That establishes
target execution, not functioning sampling. No new record or benchmark run,
event fallback, security-setting change or correction to the executed
`profile.py` was made during this review.

Sources: [original manifest](results/profiles/manifest.json),
[parent receipt](results/profiles/parent/receipt.json),
[candidate receipt](results/profiles/candidate/receipt.json), and
[independent container/decode review](results/profiles/independent-decode/review.json).

## Exact cohort and identities

The requested event was `task-clock` at 199 Hz with `dwarf,4096` call graphs.
Each target used 8,192 keys, 256-byte values, 256 shards, four workers configured
on CPUs 0–3, checkpoint CPU 4, read-only arrivals at 50,000/s, 1 s warmup plus
6 s measurement, and checkpoints scheduled every 100 ms. The profiler was
pinned to CPU 8; the target launcher allowed CPUs 0–7. The shared lock covered
each complete profile execution and decode.

| Item | SHA-256 |
|---|---|
| Parent ELF | `84da695368d0fc3d4ace097d1eb0bebb10c0f11850ac7c071326e996ff49aa1c` |
| Candidate ELF | `268493467668f7fc47e4cf33827cae1a79477a83e00f270732f8a736ec4f93d3` |
| Executed and unchanged profile.py | `be119e34348234fad4ef9637bc436de52f8b1a12d21d311d5ae31a361e8460df` |
| perf executable | `fdf634552d1421dea9d77c0dd3bbec368999c9c374a76e5d96789b8e86560428` |
| Original profile manifest | `061788ade7475eba9368a42e3384de65891a11d87c9390d94e8f7482148627c1` |
| Independent decoder | `ddd31c53b923fc467886f1111e55ef079ab4979b012dc2296fad9660ce152496` |

Original receipts show stable before/after target and perf hashes, no timeout or
cancellation, and owned process groups gone at completion. `perf record` exited
0 for both; that exit code alone did not establish a usable profile.

## Proof that samples are absent

The entire raw containers are small enough to retain in Git. The copies below
match the original captured hashes exactly.

| Container | Bytes | SHA-256 |
|---|---:|---|
| [Parent empty.perf.data](results/profiles/parent/empty.perf.data) | 4,352 | `93829f1039d9be1e0076730c273e186a8d4b83818bc005c5f1b9280bd8d82bcd` |
| [Candidate empty.perf.data](results/profiles/candidate/empty.perf.data) | 4,352 | `e4932bd995b7c604f5c452ee3325372ebba97a951d5e62fde34ea96bcfdd0b89` |

An independent binary walk validates each file's section boundaries and consumes
all 96 bytes of the data section. A separate `perf report --stdio -D` decode
agrees with that walk:

| Recorded item | Parent | Candidate |
|---|---:|---:|
| Event attribute section bytes | 0 | 0 |
| Data section bytes | 96 | 96 |
| `PERF_RECORD_THREAD_MAP` | 1 | 1 |
| `PERF_RECORD_CPU_MAP` | 1 | 1 |
| `PERF_RECORD_COMM` | 1 | 1 |
| `PERF_RECORD_FINISHED_INIT` | 1 | 1 |
| `PERF_RECORD_SAMPLE` | **0** | **0** |
| `PERF_RECORD_LOST` / `PERF_RECORD_LOST_SAMPLES` | 0 / 0 | 0 / 0 |

Both original `perf script` outputs are zero-byte files. Thus the original
sample parser had no lines to parse; changing its regular expression cannot
recover samples from these containers. Both original `perf report` stderr
files explicitly report that the data has no samples. Both original and
independent verbose `perf evlist` outputs are empty.

The independent evlist and raw-report commands all exited 0, without timeout,
cancellation or leftover owned processes. Their complete outputs and command
receipts are retained for
[parent](results/profiles/independent-decode/parent/review.json) and
[candidate](results/profiles/independent-decode/candidate/review.json).

## What is and is not observable

**Actual event attributes are unavailable.** The manifest and command establish
the requested `task-clock` event, frequency and call-graph format. The files
contain no event attributes, so neither the actual event name nor
`exclude_kernel`, `exclude_user`, effective frequency or a `:u` modifier can be
verified. An earlier `perf stat` event displayed elsewhere does not establish
the event attributes used by these `perf record` attempts.

**There is no sample denominator.** Sample parse coverage and unresolved-symbol
fractions are undefined, not 100% and 0%. All four non-sample records were
walked successfully. The absence of lost-event records establishes only that
none were stored; with collection not established, it does not prove zero
dropped samples or functioning loss accounting.

**Benchmark thread roles cannot be attributed.** The original observer's
binary-matched benchmark thread inventory is empty. The raw bootstrap records
contain `perf-exec` with PID/TID 6/6 for parent and 16/16 for candidate, and a
CPU-map placeholder of -1. These records do not provide worker/background TIDs,
their names or observed affinities. CPU 0–3 worker and CPU 4 checkpoint settings
are target configuration evidence, not recorded perf attribution. No
main/preload, worker or checkpoint hotspot percentages can be reported.

The target stdout confirms 300,000/300,000 measured reads and 60 measured
checkpoint events for each variant, with semantic checks passing. Both target
CPU-window flags are false because their foreground warmup backlogs are
38,658 ns and 42,628 ns respectively. Their process snapshots are 47,491 ns and
67,956 ns late. These diagnostic attempts remain separate from formal
performance-adoption rows; their observed CPU or latency values are not a
substitute performance comparison.

## Failure diagnosis and remaining scope

Both `perf record` stderr files contain the same collection diagnostics:
failure to read the maximum CPU count followed by a 4,096-CPU fallback,
`nr_mmaps 0 vs 1`, lack of `sample_id_all` support, and a reported capture of
0.000 MB. The report header identifies perf 6.12.118 and kernel 6.18.57, with
nine CPUs online and no available PMU mappings. These observations locate the
failure before usable sample production. They do not identify a particular
kernel restriction, permission denial, virtualization component or version
interaction as its cause; no explicit permission-denied error was recorded.

There is therefore no local fixed-ELF CPU-profile evidence for serialization,
allocation, journal work, futex activity or scheduler cost. Even a successful
software on-CPU profile would not directly measure off-CPU sync/lock waits or
cache-coherence traffic. The correctness I/O gates and formal timing panels
retain their separate evidentiary roles.

These two U9 attempts do not complete the old U8 exact-ELF profiles. Any
separately reviewed CI profile at another source/build identity, including the
03d81 cohort, must retain its own identity and cannot replace these failed
captures. The missing execution receipts are now explicit; the local
fixed-ELF sample evidence remains unavailable.

## Reproduce the review without rerunning the workload

The retained containers support independent decoding. This command acquires the
same shared lock, pins analysis to CPU 8, walks the container records, and only
invokes `perf evlist` and `perf report -D`. Use a new output directory:

```sh
python3 research/tail-stability-round9/decode_profile.py \
  --profiles research/tail-stability-round9/results/profiles \
  --output-dir /path/to/new-profile-review \
  --perf /workspace/scratch/f24e11454917/toolchain/packages/usr/bin/perf \
  --perf-libs /workspace/scratch/f24e11454917/toolchain/packages/usr/lib/x86_64-linux-gnu
```

The decoder verifies captured SHA-256 identities and never invokes `record` or
the benchmark. Original profile receipts, statuses and executed script remain
unchanged.

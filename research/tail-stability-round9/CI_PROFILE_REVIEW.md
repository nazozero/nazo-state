# Review of the existing U9 CI CPU profiles

## Conclusion

GitHub Actions run [46329626956](https://github.com/nazozero/nazo-state/actions/runs/46329626956)
contains **8,828 real userspace CPU samples across eight cases**, with decoded
callchains. An offline reader independently checked the raw sample records,
the decoded leaf-address multisets, and the saved reports' event-period totals.
This is more evidence than the workflow's success flag or its own `sampled`
status. All eight reports also carry an event-header metadata warning, retained
below rather than silently discarded.

These are **independent CI memory profiles of read/write/churn/txn**. They are
not mixed20 profiles, do not run checkpoint or persistence, and do not use the
two locally frozen benchmark ELFs. They do not replace the two local empty
profiles, establish a local tail-latency attribution, or prove that the CP
candidate meets the CPU/throughput performance gate.

This review only downloaded and decoded existing results. It did not dispatch
or rerun CI, build a binary, start `perf`, or run a benchmark.

## Source and binary binding

| Identity | Evidence |
|---|---|
| Workflow run / attempt | `46329626956` / `1`, PR event, completed successfully |
| Job | `141556194472`, Software CPU callstacks (independent CI host) |
| U9 head | `03d81b36cfb2a50a06f1203fb84f7b0faf3116e4` |
| Actual checkout | PR merge `07fd285d4eb523777f9f6b5bb09caf25dc3c7a8e` |
| Checkout and U9 head tree | Both `7643a2f8544d35993d8c3ae958a69ac5a4fe2759` |
| Merge parents | F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5` and the U9 head above |
| CI ELF SHA256 | `e98fb0fe65ac62042ffc8535bc864c1a499c51cb5e31edada00dd9279c0c5be8` |
| CI ELF build ID | `2545c2249e9ffc4ac1cf3f3e62b87de936e267ff` |
| Artifact | `15336963870`, `cpu-profiles-46329626956-1`, 742,229 compressed bytes |
| Downloaded ZIP SHA256 | `052096d80546d4b3c061797f92d8bb6a2d348dc54b350d9760c646b4bf5122ca` |
| Original artifact expiration | `2026-12-14T00:36:03Z` |

The run API's head SHA alone is insufficient: checkout actually used the PR
merge commit. Its Git tree identity matches the U9 head, which establishes
source equivalence here without borrowing an unrelated version's profile.
All eight benchmark records report the merge revision and `source_dirty=false`.
The downloaded ZIP's independently calculated digest matches both the artifact
API and the job log. Raw API captures, log excerpts and source-file hashes are
retained in the [review bundle](results/ci-profile-review-46329626956/source-binding.json).

The ELF hash and build ID come from CI's `sha256sum` and `readelf` output.
**The artifact does not contain the ELF**, so this review does not claim an
independent rehash of its bytes. The saved reports were symbolized on the CI
runner while its executable was present. The perf headers list `BUILD_ID` among
missing features; reproducing symbolization elsewhere is therefore not as
strongly supported as retaining the original text reports and their hashes.

The exact [workflow](https://github.com/nazozero/nazo-state/blob/03d81b36cfb2a50a06f1203fb84f7b0faf3116e4/.github/workflows/profile.yml)
runs the [existing profiling script](https://github.com/nazozero/nazo-state/blob/03d81b36cfb2a50a06f1203fb84f7b0faf3116e4/benchmarks/scripts/profile.sh).
The script uses a separate `target/profile-build` directory, release mode,
`CARGO_PROFILE_RELEASE_DEBUG=2`, and
`RUSTFLAGS=-C force-frame-pointers=yes -C debuginfo=2` with the locked benchmark
manifest. This is a distinct profiling build, not either local fixed ELF.

## Environment, workload and phases

The recorded environment is a GitHub-hosted AWS/KVM runner in `us-east-1`,
Ubuntu 26.04.1, image `ubuntu-26.04` version `20261122.9.1`, kernel
`7.0.0-1018-aws`, and four visible logical CPUs on an Intel Xeon 6975P-C.
The effective repository toolchain was Rust/Cargo 1.100.0, LLVM 23.1.5, and
perf 7.0.14. The separate `stable` installation step does not override the
effective versions recorded beside the build. This environment is distinct
from the local formal runs; no host equivalence or CPU isolation is assumed.

Every case used the following command shape, with only engine/workload and
the private result directory changing:

```text
sudo -n env PERF_CONFIG=/dev/null /usr/bin/perf record
  --event cpu-clock:u --freq 99 --call-graph fp --no-buildid-cache
  --output <case>/perf.data -- <CI-profile-ELF>
  --engine {nazo,kevy} --workload {read,write,churn,txn} --mode memory
  --threads 2 --shards 256 --keys 65536 --payload 64
  --warmup 1 --seconds 5 --repetitions 1 --sample-every 64
  --ttl-ms 20 --maintenance-ms 100 --directory <case>/work
```

The benchmark JSON confirms `target_rate=null` and
`latency_kind=closed_loop_service_time`. There is one successful case per
engine/workload, not a repeated performance experiment. The four workloads are
borrowed hit reads, existing-key overwrites, TTL churn, and successful two-key
integer transactions. The CLI passes the TTL/maintenance options to every
case; the runner starts maintenance only when the workload uses TTL.

Recording starts with process launch and covers setup, preload, warmup,
measurement and teardown, including the benchmark's own auxiliary threads.
It is not limited to the five measured seconds. Saved `samples.txt` omits
PID/TID/time/period fields, but the raw record layout retains them; this review
extracts TID counts and sample timestamp ranges without assigning them to
warmup, measurement, worker or maintenance roles. There is no operation-level
arrival/service trace joined to these samples and no local run timeline.

`perf_event_paranoid` was recorded as 4. All eight initial unprivileged
attempts failed to open the event and produced zero-byte perf files. The
already-existing workflow then used its explicit sudo fallback for the newly
spawned benchmark process. Both attempts remain in the downloaded artifact;
the review retains their status and input hashes. No current environment
setting or permission was changed for this review.

## Independent evidence that samples exist

| Case | Raw `perf.data` bytes | Raw samples | Decoded samples with at least two frames |
|---|---:|---:|---:|
| Nazo read | 143,888 | 1,181 | 1,181 |
| Nazo write | 141,112 | 1,182 | 1,182 |
| Nazo churn | 147,888 | 1,189 | 1,189 |
| Nazo txn | 138,456 | 1,183 | 1,183 |
| Kevy read | 133,968 | 1,186 | 1,186 |
| Kevy write | 142,488 | 1,186 | 1,186 |
| Kevy churn | 145,272 | 1,082 | 1,082 |
| Kevy txn | 79,544 | 639 | 639 |
| **Total** | | **8,828** | **8,828** |

The [offline review script](results/ci-profile-review-46329626956/review_artifact.py)
accepts only this artifact's observed little-endian layout. It verifies the
single event attribute (`type=1`, `config=0`, frequency 99, sample mask 295),
the flags allowing user samples and excluding kernel samples, and every
sample record's userspace mode and length. Mask 295 contains IP, PID/TID,
timestamp, callchain and event period. It then checks, for each case:

- Raw `PERF_RECORD_SAMPLE` count equals the decoded event count and saved status.
- The raw sample-IP multiset equals the saved decoder's first-frame addresses.
- Every sample has at least two non-context callchain addresses.
- The sum of raw periods equals the saved report's approximate event count.
- The benchmark's source, memory mode, zero errors and successful invariant
  result agree with the expected run.

There are no recorded `LOST`/`LOST_SAMPLES` records, and the saved reports say
zero lost samples. This does not certify complete callchain unwinding or prove
that no sample was ever missed. Unknown frames remain visible in the retained
examples. All eight selected attempts have record/script/report/annotate exit
code zero.

All eight `report.stderr` files nevertheless contain:

```text
Invalid HEADER_EVENT_DESC: nre=1 sz=144 (min 64)
```

The report headers also say the event-description feature is unavailable.
This is a real metadata limitation. The raw attribute and sample records are
present and independently readable, and their counts, IPs and period totals
agree with the saved decoded data. Thus the proper result is **samples and
callchains available, with an event-header metadata warning**. It is neither
an unqualified clean decode nor the local empty-profile outcome. Some saved
report header time fields are zero; raw records contain timestamps, and the
review uses those raw fields only for its unassigned TID ranges.

## What the CPU observations can establish

The saved exclusive symbol rows identify plausible CPU investigation targets
for these particular CI workloads. For example:

| Case | Selected exclusive row | Reported share |
|---|---|---:|
| Nazo read | `Bytes::read` implementation for `Store<[u8;16], Vec<u8>>` | 87.04% |
| Nazo write | `Store::mutate` instantiated by insert | 64.55% |
| Nazo write | libc `cfree` | 21.32% |
| Nazo churn | `Store::remove` | 45.25% |
| Nazo txn | `NazoWorker::apply` | 70.50% |
| Nazo txn | Drop glue for the vector of shard write guards | 8.03% |
| Nazo txn | `RawRwLock::lock_exclusive_slow` | 1.27% |

These are sample-period shares in the saved **exclusive** report, over the
whole recorded process lifetime. Inlining can place substantial engine work
inside a wrapper symbol, so `NazoWorker::apply` must not be labeled pure
harness overhead. Nor is guard drop's share a measurement of elapsed lock
blocking. Nested callgraph percentages are not added to exclusive percentages.
The original selected rows and illustrative callchains are preserved in
[report excerpts](results/ci-profile-review-46329626956/report-excerpts.txt) and
[sample excerpts](results/ci-profile-review-46329626956/sample-excerpts.txt).

Userspace on-CPU sampling does not observe time spent descheduled or parked,
kernel work, runqueue delay, or a writer's fsync wait. A frequent function in
this CI profile cannot be assigned responsibility for the local 0.372–44.204ms
mixed20 P99 range. There is no CP workload or candidate-versus-F8 CPU pair here,
so this evidence cannot establish the CP fix's contribution or cost. P's
transaction changes are a separate source identity; these observations refer
to U9's unchanged F8 transaction implementation only.

## Preserved evidence and local-profile boundary

The small [review bundle](results/ci-profile-review-46329626956/independent-validation.json)
retains original status/environment/build-command text, raw benchmark JSON,
all eight case commands, API metadata, selected log/report/sample excerpts,
an offline validation script, and hashes of the raw inputs. It is approximately
171 KB before this narrative. The ZIP, full reports/annotations and raw perf
files remain at `/workspace/scratch/73045e703372/u9-work/ci-profile-46329626956/`;
no perf file or ELF from this CI run is added to git.

The two local fixed-ELF profiles keep their original `no_parsed_samples` states
and independently reviewed zero-recorded-samples outcome. Their 4,352-byte files have no event
attributes or sample records; this CI review does not revise those files,
statuses or denominators. See the separate local evidence under
`results/profiles/independent-decode/`. CI proves that this same source tree
has an existing usable CPU-sampling cohort on another host. Local mixed20 and
checkpoint root-cause conclusions must still come from their own fixed inputs,
causal controls, timelines and repeated experiments.

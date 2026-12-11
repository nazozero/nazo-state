# Session G — HLL stream: independent artifact review

The exact-source study is complete and passes its predeclared eligibility gates. This is eligible for independent integration review, not automatic product acceptance or a claim about the current combined PR head.

- Baseline: `3207c15d75d926846fde6d3e368d4de81a4dca3d`; candidate: `7ad07880cfc1fae6214840613ccb15e5967c8adf`.
- Study: `5826c8c92c02d48efec8c3772d17a08d15bd251d`; run `48820270151`, job `150106892809`, attempt 1. Run/job completed successfully; independent data checks are separate below.
- Original artifact `16545976003`, 8,053,180 bytes; SHA256 `6237217f923b5e7e0e786c7f057b10d302bc1721b26f7612a692ba07dcebfc10`. Kept at its original CI artifact location; no archive was created or re-uploaded.
- Frozen verifier `197708cb0eae7e167070661499f60abc1dc0d99a6089d87c2a8b367d6e071115`: **27,784 assertions**, first actual invocation exit 0, no schema/data/gate correction. Full report and first log remain separate.

## Completeness and identity

- 33 AA cells / 396 rows, 33 AB cells / 396 rows, and 24 smoke cells / 48 rows. Six balanced pairs per measured cell; AA 1 s, AB 3 s, at least 1,000 samples, 15 s cap. Complete raw histograms and denominators were recomputed without deleting samples.
- All 33 AA gates passed. All 33 AB cells are valid. Zero unknown/skipped/uncompleted cells, zero source/integrity/functional/command failures, and zero AB regressions beyond the frozen tolerance.
- 288 persistent measurement rows independently matched 288 final-checksum WAL reopens in 24 groups. An additional 12 generic durability controls passed: Native/Commands normal exit and reopen, TCP server SIGKILL and reopen. This does not prove physical power-loss survival.
- The complete original source manifests match native Git: 2,415 baseline entries and 2,420 candidate entries. Exact original commits/trees, clean before/after build receipts, full Cargo closure and unchanged storage/WAL proof dependencies were checked. Both arms built at the same absolute `.../pr158-session-g-full-hll-stream/source` path; subsequent source directory moves were explicitly recorded and original build manifests were not rewritten.
- Rust 1.100.0 (`0ef1bc386`, LLVM 23.1.5), O3, LTO off, debug 0, 128 codegen units. Core actual features: `fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`. Server actual features: `default,probabilistic,sentinel,timeseries,vector`. These are the frozen full production default-union profiles, not every possible feature combination.

## All AB paired medians

Ratios are candidate / baseline. Throughput above 1 is beneficial; CPU, P99, RSS and PSS below 1 are beneficial. Ratio-of-pairs medians need not equal the ratio of the two absolute medians. Predeclared eligibility limits: throughput ≥0.95, CPU/RSS/PSS ≤1.05, P99 ≤1.15. Ordinary-path adverse directions remain in the table even where within tolerance.

| Surface | Mode | Workload | Throughput | CPU / command | P99 | RSS | PSS |
|---|---|---|---:|---:|---:|---:|---:|
| commands | memory | hll-cached-dense | 12.735805 | 0.078519 | 0.057128 | 1.002339 | 1.003768 |
| commands | memory | hll-cached-sparse | 1.255126 | 0.796737 | 0.789762 | 1.014420 | 1.020673 |
| commands | memory | hll-missing | 1.073396 | 0.931668 | 0.925889 | 0.999968 | 0.999300 |
| commands | memory | hll-pfadd-existing | 0.997485 | 1.002521 | 0.998879 | 1.002316 | 1.002255 |
| commands | memory | hll-refresh | 2.017249 | 0.495727 | 0.516563 | 0.999715 | 1.001220 |
| commands | memory | kv-get | 1.022546 | 0.977404 | 0.978261 | 0.980362 | 0.978483 |
| commands | memory | kv-set | 0.993103 | 1.006949 | 1.023829 | 0.996380 | 0.996675 |
| commands | sync | hll-refresh | 1.029784 | 0.853323 | 0.885652 | 0.978228 | 0.972960 |
| commands | sync | kv-set | 0.994211 | 1.008384 | 1.034850 | 0.970688 | 0.965921 |
| commands | write | hll-refresh | 1.683681 | 0.593940 | 0.678350 | 0.978698 | 0.973141 |
| commands | write | kv-set | 0.999698 | 1.000312 | 1.001841 | 0.964373 | 0.959962 |
| native | memory | hll-cached-dense | 80.016898 | 0.012497 | 0.004725 | 0.987947 | 0.980300 |
| native | memory | hll-cached-sparse | 2.614519 | 0.382280 | 0.322866 | 1.004170 | 1.008966 |
| native | memory | hll-missing | 1.609358 | 0.621174 | 0.440994 | 0.976713 | 0.964657 |
| native | memory | hll-pfadd-existing | 1.003671 | 0.996337 | 0.997203 | 0.994130 | 0.994698 |
| native | memory | hll-refresh | 2.826023 | 0.354107 | 0.240995 | 0.995866 | 1.000516 |
| native | memory | kv-get | 0.992689 | 1.007361 | 1.000000 | 1.003550 | 1.009170 |
| native | memory | kv-set | 0.986919 | 1.013242 | 1.000000 | 0.989220 | 0.980424 |
| native | sync | hll-refresh | 1.014997 | 0.854350 | 0.987872 | 1.019964 | 1.033605 |
| native | sync | kv-set | 0.999920 | 1.007288 | 1.014720 | 0.991229 | 0.995311 |
| native | write | hll-refresh | 2.050686 | 0.487638 | 0.495344 | 1.022816 | 1.026726 |
| native | write | kv-set | 1.005097 | 0.994936 | 0.998604 | 0.998377 | 0.993648 |
| tcp | memory | hll-cached-dense | 1.828353 | 0.553706 | 0.537102 | 1.020117 | 1.024795 |
| tcp | memory | hll-cached-sparse | 1.028107 | 0.976501 | 0.977528 | 1.025502 | 1.026586 |
| tcp | memory | hll-missing | 1.001280 | 0.997738 | 1.002736 | 1.023411 | 1.026160 |
| tcp | memory | hll-pfadd-existing | 1.005393 | 0.996060 | 1.006899 | 1.021991 | 1.025134 |
| tcp | memory | hll-refresh | 1.159483 | 0.862423 | 0.861909 | 1.014293 | 1.015544 |
| tcp | memory | kv-get | 1.001864 | 0.997754 | 1.000391 | 1.005215 | 1.006807 |
| tcp | memory | kv-set | 0.989799 | 1.009061 | 1.013977 | 1.022486 | 1.025010 |
| tcp | sync | hll-refresh | 1.013265 | 0.926740 | 0.980028 | 1.019438 | 1.022061 |
| tcp | sync | kv-set | 1.001796 | 1.001620 | 0.989865 | 1.012019 | 1.015534 |
| tcp | write | hll-refresh | 1.124084 | 0.845103 | 0.885482 | 1.020350 | 1.022536 |
| tcp | write | kv-set | 1.000345 | 1.001497 | 1.001733 | 1.018108 | 1.017616 |

## Interpretation and retained limits

- The five primary wins selected by the frozen policy are Native cached dense and sparse, Commands cached dense and sparse, and TCP cached dense. Their throughput ratios are 80.016898, 2.614519, 12.735805, 1.255126 and 1.828353 respectively. All nine refresh cells have beneficial throughput and CPU directions; Sync is dominated by its persistent write costs.
- No valid counterexample crossed a predeclared regression limit. The least favorable throughput median is Native Memory KV SET, 0.986919; the largest CPU ratio is that same cell, 1.013242. The largest P99 ratio is Commands Sync KV SET, 1.034850. Maximum RSS is TCP Memory cached sparse, 1.025502; maximum PSS is Native Sync refresh, 1.033605. These are retained observations, not erased as noise or promoted to evidence of improvement.
- Raw P99 is the complete-batch nearest-rank histogram upper bound. TCP CPU is server-process CPU only; client CPU is not measured. One hosted runner and serial scheduling do not prove physical host exclusivity.
- **No ELF body is included in this artifact: 0 of 8 bodies are available for independent offline rehash.** All 8 original link/hash receipts were checked, and the shared wire-driver hash is identical between arms. Source is independently addressable in exact Git commits and manifest receipts; the artifact is not a full source/ELF archival replacement.
- The exact-candidate correctness receipt is job-scoped and root independently observed all 10 HLL differential/persistence tests as passing. This offline verifier checks that frozen receipt; it does not independently make a second online request for its log.
- The old restored and exact-zero candidates remain held by their earlier counterexamples. This result belongs only to new source 7ad07880, not to ba452/e87, an overlay, a new feature configuration, or A's eventual integrated build.

## Evidence files

- `hll-stream-review-v1.json`: full 293 KB independent report with every cell/raw-source hash and all checks.
- `hll-stream-review-v1.log`: preserved first actual invocation.
- `hll-stream-review-summary-v1.json`: compact machine-readable conclusions, all 33 AB medians and all adverse directions.
- `hll-stream-preparation/study-completed-observation.json`: independently read exact GitHub run/job/artifact metadata.
- `hll-stream-preparation/stream_verify.py`: frozen executable verifier; `verifier-preparation.json` records synthetic self-checks and the second read-only code review.

The original ZIP remains a CI artifact. No old artifact was loaded, no experiment was rerun, and no measurement or semantic gate was changed.

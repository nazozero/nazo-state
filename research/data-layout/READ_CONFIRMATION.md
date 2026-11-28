# Longer and larger read confirmation

The predeclared 60-trial follow-up completed with complete coverage and every
checksum, presence count, final length, payload and absent-key check passing.
It compares the same exact single-threaded `u64 -> u64` contract using the same
binary as the first matrix. This is a separate configuration and is not pooled
with the first matrix. Source freeze:
`4282ab1429a7881bde9cec80fc1c1e56ab9e3963`; binary SHA-256:
`7d73f6037da3c41c23117a5b77c2015e484136c9f586b57d4e8423deddacfb9a`.

## Measurements

Median aggregate ns/API call over five seeded layouts; brackets give the
minimum and maximum **trial mean**, not request percentiles. Each trial uses
one warmup pass and at least 8,000,000 timed lookups or two complete passes,
whichever is larger. All trials run sequentially on CPU 0 in randomized order.

| Keys | Scenario | hashbrown 0.17.2 | Word page | Word paired |
|---:|---|---:|---:|---:|
| 1,048,576 | Independent hit | 14.789 [14.653, 16.388] | 28.412 [27.758, 30.247] | 29.072 [28.288, 29.627] |
| 1,048,576 | Dependent hit | 137.194 [118.887, 312.066] | 77.952 [76.606, 96.077] | 81.402 [71.468, 90.034] |
| 8,388,608 | Independent hit | 35.262 [34.538, 35.822] | 50.061 [47.321, 64.424] | 47.518 [46.660, 75.581] |
| 8,388,608 | Dependent hit | 295.883 [278.779, 323.442] | 210.808 [200.136, 214.185] | 202.505 [193.331, 206.546] |

At 8,388,608 keys, word-paired's dependent-hit median is 31.56% lower than
hashbrown's (ratio of medians 1.4611). Its independent-hit median is 34.76%
higher. The corresponding word-page differences are 28.75% lower and 41.97%
higher. These are observed aggregate workload differences, not hardware load
latencies or confidence bounds for a population of machines.

Matched-seed hashbrown/candidate ratios make the direction visible without
discarding any trial:

| Keys | Scenario | Word: minimum / median / maximum ratio | Paired: minimum / median / maximum ratio |
|---:|---|---:|---:|
| 1,048,576 | Independent hit | 0.5028 / 0.5167 / 0.5904 | 0.5087 / 0.5161 / 0.5532 |
| 1,048,576 | Dependent hit | 1.4463 / 1.6289 / 4.0033 | 1.5105 / 1.6776 / 4.3665 |
| 8,388,608 | Independent hit | 0.5560 / 0.7008 / 0.7299 | 0.4570 / 0.7472 / 0.7638 |
| 8,388,608 | Dependent hit | 1.3224 / 1.3947 / 1.5855 | 1.4004 / 1.4676 / 1.5972 |

Both word forms win every matched-seed dependent-hit comparison and lose every
matched-seed independent-hit comparison in this follow-up. The 1M hashbrown
dependent-hit outlier remains in the raw data and all summaries. Trials with
the same seed were separate executions, not simultaneous paired observations.
Five seeds and randomized order do not establish IID noise, host exclusivity or
cross-machine portability. The differing independent-hit rates between the
first and confirmation runs also warn against mixing timing configurations.

## Space and access interpretation

At 8,388,608 keys, median requested container storage is 285,212,720 bytes for
hashbrown, 277,348,432 for word and 270,663,760 for word-paired. Median overflow
counts are 314,744 and 70,426. Both word forms have the same 268,435,456-byte
primary allocation; the difference is overflow capacity. These are fresh-fill
read tests and do not undo the first matrix's adverse churn findings.

The reported LLC is 260 MiB (272,629,760 bytes), and cache sharing and actual
availability are unknown. The paired container is approximately 258.125 MiB,
below that reported capacity. The permanent workload arrays additionally own
64 bytes per key, but dependent-hit obtains its next key from the current
payload and does not traverse all those arrays inside the timer. Total allocated
bytes exceeding LLC therefore does not prove that every active read working set
exceeds LLC, or that any trial is DRAM-bound. No cache-miss or instruction
counters were available. `PHYSICAL_MODEL.md` distinguishes source dependency
paths, allocated capacity, active accesses and conditional traffic models.

## Disposition and reproduction

Retain the word-page dependency-path question for further work. Reject a broad
throughput-win claim or a new-algorithm claim: quotienting, bucket grouping and
explicit ownership are known mechanisms. This prototype has no engine TTL,
concurrency, transaction or persistence contract. Its results cannot demonstrate
an engine-level win over Nazo, Kevy Embedded or Valkey.

The exact command and identities are in
`results/read-confirmation.csv.manifest.json`. Raw aggregates are
`results/read-confirmation.csv`; checked summaries and configuration are in
`results/read-confirmation-summary.csv` and its manifest. Recompute with:

```sh
python research/data-layout/scripts/summarize.py \
  research/data-layout/results/read-confirmation.csv \
  --output research/data-layout/results/read-confirmation-summary.csv
```

Next: separately measure the unchanged complete engines, then finish the
finite origin/movement search and independent stage review. A future routing
experiment should include an ordinary eight-slot bucket control before
attributing paired results to a distinct ownership policy.

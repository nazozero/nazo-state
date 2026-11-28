# First matrix: accepted measurements, incomplete performance conclusion

All 1,200 predeclared trials completed, with all per-trial checksums, presence
counts, lengths, final payloads and absent-key checks passing. The summarizer
accepted complete and equal coverage. Inputs are frozen at commit
`4282ab1429a7881bde9cec80fc1c1e56ab9e3963`, binary SHA-256
`7d73f6037da3c41c23117a5b77c2015e484136c9f586b57d4e8423deddacfb9a`.
`results/dictionary.csv` retains every aggregate; its manifest records commands,
source fingerprints and actual Rust1.100.0 identity. The full summary is
`results/dictionary-summary.csv`.

## Exact dictionary screen, 1,048,576 live integer keys

Median ns/API call over five seeded layouts; churn and rotate count **two**
API calls per pair. These are aggregate timings, not request percentiles.

| Layout | Independent hit | Dependent hit | Miss | Same-key churn | Rotate keys | Post-construction growth |
|---|---:|---:|---:|---:|---:|---:|
| hashbrown | 23.170 | 127.401 | 8.879 | 26.459 | 27.380 | 72.423 |
| Packed page | 54.781 | 93.746 | 58.938 | 52.400 | 49.576 | 102.645 |
| Packed paired | 48.383 | 94.579 | 48.806 | 68.360 | 52.622 | 121.244 |
| Word page | 32.696 | 82.556 | 14.525 | 27.287 | 55.619 | 109.590 |
| Word paired | 40.479 | 79.757 | 19.746 | 47.490 | 53.335 | 106.001 |
| Rank layout | 53.235 | 206.483 | 37.771 | 142.831 | 187.738 | 222.444 |

The word layouts warrant a targeted dependent-read follow-up; the same table
already rules out a broad performance win in this screen. Variation is material:
hashbrown dependent-hit trials range 106.802–433.658 ns and word-paired
77.630–375.558 ns. Do not describe the median ratio alone as a stable hardware
speedup. A larger-footprint / longer-duration confirmation is predeclared next.

## Space and churn evidence

At 1,048,576 keys after initial fill, hashbrown reserves 35,651,632 bytes,
word page 34,668,624, word paired 33,833,040 and rank 29,676,320 (medians).
These are requested container storage including capacities, not process RSS.
After rotating to disjoint twins, word page grows to 38,010,960 bytes,
word paired to 34,668,624 and rank to 37,532,704. Overflow medians rise from
39,387 to 101,217 keys for unpaired pages and from 8,827 to 32,198 for paired
pages. Static Poisson predictions do not describe this churn state.

At the 786,432-key setting, hashbrown's observed reserved storage doubles from
17,825,840 to 35,651,632 bytes under rotation; its implementation can grow in
response to its insertion/deletion state. Word-paired instead changes from
17,891,408 to 21,233,744. This is a configuration-specific space/time tradeoff,
not proof that either layout always uses less memory. Every retained capacity
is included; the result must not be calculated only from occupied payloads.

## Stage decisions still pending confirmation

- H1/H2/H3 are existing mechanism families; no originality claim.
- Reject treating seven-byte packing or bitmap/rank density as automatic access
  improvements. The exact full-word ablation is materially faster in multiple
  cases at identical primary page size, but both representations have different
  field order and instruction generation.
- Word-page dependent access remains a specific empirical lead, not an engine
  replacement. No TTL, transactions, synchronization or persistence was added
  to these prototypes.
- A follow-up will compare word/word-paired/hashbrown hit and dependent-hit at
  1,048,576 and 8,388,608 keys, five seeds, at least 8,000,000 iterations or two
passes, with the same frozen binary and distinct manifest. Total container and
  workload allocation exceeds the reported LLC; this does not establish that
  the active dependent-read working set exceeds it. Cache ownership and miss
  counts remain unverified. Results are now in `READ_CONFIRMATION.md`.
- Full-engine Nazo/Kevy/Valkey context still needs its separate run.

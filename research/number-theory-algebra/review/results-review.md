# Independent numerical review of diagnostic-01

Review date: **2026-11-29**. Data source: `nazo-state/research/number-theory-algebra/results/diagnostic-01`, produced from source checkpoint `974df0170de3a79ea8e5baac74979a7ceb2394f1`.

## Decision

**Reject the current C1 and C2 prototypes for engine integration.** The independently reconstructed results fail the preregistered practical-advantage gate across the complete tested matrix. C1 has no strict median win in 128 phase cells, and C2 has none in its 128 phase cells. Both lose all 16 whole-lifecycle cells against a consistent matched control.

This is a scoped research decision based on a **nonexclusive diagnostic run**, not a theorem that polynomial directories can never be useful. It is sufficient evidence not to expand these particular losing kernels into a production engine. Retain the algebra, correct finite-domain certificate, implementation, adverse cases and raw data, then choose a materially different mathematical discriminator. The broader independent research goal remains open.

No new benchmark, compiler invocation, frozen-harness modification, raw-data modification, or Git action was performed by this reviewer. The reviewer independently recomputed the existing data with the accompanying `results_review.py`; the machine-readable findings are in `results_review.json`. Only this independent checker was subsequently revised to support portable command-line paths and explicit partial-provenance reporting, as described in Section 8.

## 1. Integrity and independent arithmetic checks

The independent checker does not invoke or import the production summarizer. It constructs the expected Cartesian matrix from the seven variants, five preregistered seeds, two page populations, four occupancies and two modes. It then reads raw integer nanoseconds and counts, computes rates and medians using exact rational arithmetic, and only afterwards compares the stored derived CSVs.

All performed checks passed. In the completed original audit and the portable rerun, the historical binary was available and its bytes matched. A future replay without that binary explicitly reports `binary_hash_check=not_replayed` and does not claim to have replayed the binary provenance:

| Check | Independent result |
|---|---:|
| Scheduled/executed case identities | 560, complete and unique |
| Successful child process records | 560 |
| Raw phase rows | 4480, complete and unique |
| Reconstructed phase summary cells | 896 |
| Reconstructed strongest-control phase comparisons | 256 |
| Whole-lifecycle trial rows | 560 |
| Whole-lifecycle summary cells | 112 |
| Whole-lifecycle candidate comparisons | 32 |
| Digest rows matched to a separately computed trace oracle | 4480 |
| Stored operation denominators and floating rate columns | All consistent with integer inputs |
| Source files in the build manifest | All 11 hashes matched the inspected files |
| Binary hash | Matched the binary and both manifests |

The checksum oracle uses complete-cycle sums for initial reads and independently replays value updates in Python integers. It does not trust a majority vote among implementations. The original key generator is bijective on the used ID range, and the present/miss/rotation ranges are disjoint; the prior harness review records that argument. All backend checksums match the independent oracle, not merely one another.

The stored `summary.csv`, `comparisons.csv`, `lifecycle.csv`, `lifecycle_summary.csv` and `lifecycle_comparisons.csv` all agree with the independent reconstruction, including selected controls, paired win counts, medians, minima, maxima and MADs.

Key evidence hashes:

| Artifact | SHA-256 |
|---|---|
| `trials.csv` | `3a76bf1a5c7d2d938d179aac7a497f497828b9523b5ad92a5ce15dbb0f325d16` |
| `processes.csv` | `3704f60d9f891ce85df7aef2c02b4b1567822f90fdfd880fd1f6876ce25e7bb1` |
| `environment.json` | `6a22f02eb539668231c69fd94ed4e7803989ac2948f57fa41a371cd31928452f` |
| Frozen binary | `0f58d7eb29e3ce52d8a95e219981f64ea533234ebba56764a9766d111f0294ff` |

The manifest records Rust 1.100.0, Edition 2024 in the source, no diagnostic features, `-C target-cpu=native`, and `x86_64-unknown-linux-gnu`. The reported CPU is an Intel Xeon Platinum 8573C, with a 2300 MHz snapshot. This is environment metadata; it does not establish frequency constancy or exclusive physical hardware.

## 2. Timeline and operation-count plausibility

The process timings are internally consistent with serial execution:

| Quantity | Independently computed value |
|---|---:|
| Displayed UTC start/end difference | 47 seconds |
| Duration interval allowed by second-resolution endpoints | Approximately 46–48 seconds |
| Sum of child-process wall time | 42.936129852 seconds |
| Sum of all eight measured phases over all cases | 33.773980829 seconds |
| Child wall time outside measured phases | 9.162149023 seconds |
| Remaining controller/output interval | Approximately 3.063870148–5.063870148 seconds |

Every case's measured phase sum is no greater than that case's process wall time. No serial-overlap or impossible-duration contradiction was found. The untimed child interval includes trace/expected-output generation, invariant checks, preflight, process startup and other work outside the timers. The controller remainder is consistent with launching processes and parsing/writing/fsyncing their output; it is not a measured decomposition of that overhead.

Each of the four read phases has exactly **1,048,576 calls per case**, for **587,202,560 calls per phase across 560 cases**, or **2,348,810,240 read calls in total**. The independently checked totals for other phases are:

| Phase | Total recorded operations |
|---|---:|
| Construction | 4,301,850 inserts |
| Overwrite | 36,700,160 replacements |
| Rotation | 2,293,760 API calls, equivalent to 1,146,880 remove/insert pairs |
| Drop | 4,301,850 formerly live entries as the amortization denominator |

The rotation denominator is **two calls per pair**. It must not be interpreted as pair latency. Construction and drop numbers are population costs amortized over entries.

## 3. Complete candidate outcome

Ratios below are candidate elapsed time divided by the chosen control's elapsed time. A ratio above one means the candidate took longer. They are descriptive results of this run, not confidence bounds.

| Criterion | C1 `polynomial` | C2 `selected_polynomial` |
|---|---:|---:|
| Strict phase-cell median wins | 0/128 | 0/128 |
| Phase-cell median ties | 1/128 | 0/128 |
| Strict lifecycle median wins | 0/16 | 0/16 |
| Lifecycle ratio range | 1.3987–6.5890 | 1.5799–10.9518 |
| Cells with no individual seed-paired phase win | 107/128 | 113/128 |
| Lifecycle cells losing all five seed pairs | 15/16 | 15/16 |

The lone C1 median tie is destruction of a two-entry, one-page, residue-collision case. Its paired ratio median is approximately 0.9897 with three winning seed pairs, but the ratio of medians is exactly 1.0. This tiny destructor result does not show a dictionary-operation advantage and is especially sensitive to short-duration timing variability.

The one lifecycle cell with an individual winning seed pair, for both C1 and C2, is the one-entry/one-page normal-mode case. The favorable pair uses seed 71, where the scalar control had conspicuously slow read samples. It does not survive the five-layout median. Reporting only that pair would be selective.

### Per-operation range against the strongest matched control

Each row covers all 16 occupancy/page/mode cells. There are no median wins hidden in the ranges.

| Phase | C1/control range | C2/control range |
|---|---:|---:|
| Construction | 1.1877–4.4415 | 1.3537–477.7797 |
| Hit | 1.6762–8.8987 | 2.3234–10.4177 |
| Miss | 1.6355–10.2135 | 2.1862–12.7552 |
| Mixed | 1.8333–9.5875 | 2.0627–11.5618 |
| Dependent hit | 1.1399–4.7603 | 1.2771–5.6471 |
| Value overwrite | 1.4080–7.2071 | 2.1841–7.6751 |
| Remove/insert rotation, per API call | 1.9824–20.2121 | 2.8660–3035.1122 |

These ranges must not be combined into a global speed score: they cover different workloads. The broad direction is nevertheless consistent, including misses and dependent reads as well as updates.

### All lifecycle cells

The comparator is one consistent implementation across all eight phases, chosen from whole-lifecycle medians. The table includes every cell, with no filtering of unfavorable modes or occupancies.

| Occupancy | Pages | Mode | Consistent control | C1/control | C2/control |
|---:|---:|---|---|---:|---:|
| 1 | 1 | uniform | scalar | 1.4386 | 2.2468 |
| 1 | 1 | residue_collision | scalar | 1.4785 | 2.3270 |
| 1 | 4096 | uniform | scalar | 1.3987 | 1.6865 |
| 1 | 4096 | residue_collision | scalar | 1.4081 | 1.8449 |
| 2 | 1 | uniform | scalar | 1.9983 | 2.0230 |
| 2 | 1 | residue_collision | scalar | 1.6394 | 2.5442 |
| 2 | 4096 | uniform | scalar | 1.7328 | 1.5799 |
| 2 | 4096 | residue_collision | scalar | 1.6682 | 1.9988 |
| 4 | 1 | uniform | swar | 3.2918 | 5.1873 |
| 4 | 1 | residue_collision | swar | 1.8610 | 2.6274 |
| 4 | 4096 | uniform | swar | 2.1890 | 3.6017 |
| 4 | 4096 | residue_collision | swar | 1.7514 | 2.2937 |
| 8 | 1 | uniform | swar | 6.5890 | 10.9518 |
| 8 | 1 | residue_collision | swar | 2.6056 | 3.6585 |
| 8 | 4096 | uniform | swar | 3.2733 | 7.1611 |
| 8 | 4096 | residue_collision | swar | 2.0054 | 2.3551 |

The guarded C1 ablation also loses all 16 lifecycle medians to non-algebra controls, with ratios 1.3813–6.7728. The failure is therefore not rescued by adding the selected-lane residue guard.

## 4. Concrete full-page results and the cost of tuning

The following normal-mode, eight-entry page cases are structural endpoints of the matrix, not selected favorable cases. Values are five-seed medians in nanoseconds per API call, rounded for presentation; raw integer times remain available.

| Pages | Phase | C1 | Guarded C1 | C2 | Strongest control |
|---:|---|---:|---:|---:|---|
| 1 | Hit | 22.219 | 23.535 | 26.011 | SWAR 2.497 |
| 1 | Miss | 18.257 | 18.650 | 22.800 | SWAR 1.788 |
| 1 | Mixed | 20.380 | 21.447 | 24.577 | SWAR 2.126 |
| 1 | Dependent hit | 45.989 | 47.749 | 54.556 | SWAR 9.661 |
| 1 | Rotation | 83.020 | 74.150 | 12,466.486 | Residue SWAR 4.107 |
| 4096 | Hit | 46.729 | 48.861 | 50.924 | SWAR 8.793 |
| 4096 | Miss | 34.752 | 33.458 | 41.601 | SWAR 3.718 |
| 4096 | Mixed | 49.564 | 51.275 | 56.149 | SWAR 8.443 |
| 4096 | Dependent hit | 90.875 | 93.167 | 100.368 | SWAR 46.196 |
| 4096 | Rotation | 100.221 | 99.008 | 11,695.120 | SWAR 10.628 |

The largest C2 rotation ratio is not a single giant timing spike. For the eight-entry/one-page normal case, its five values range from **11,834.619 to 13,553.045 ns per API call**, while the residue-SWAR control ranges from **3.947 to 4.492 ns**. The ratio of their medians is approximately **3035.11**. This indicates the charged tuning computation dominates this particular small-page update workload; it is not a claim that a whole storage engine would be 3035 times slower.

C2 is faster than unguarded C1 in only six of the 64 read-phase medians. All six are normal-mode occupancy-two cases. For two distinct residues, C2 chooses the already optimal `c=0` affine locator and performs no full histogram search; these relative improvements do not validate the expensive higher-degree selector. Layout/code-generation differences, degree handling and measurement variability remain possible contributors. Every one of those cases still loses to a simpler matched control.

The data therefore support the practical failure explanation already suggested by the cost model: serial field evaluation and metadata work fail to repay the few small key comparisons being avoided, while general C2 retuning imposes a large update cost. This explanation is consistent with the experiments; no hardware-counter measurement isolates its exact instruction/cache decomposition.

## 5. Resident-byte audit

Every row reports the same per-page requested bytes for a backend, independent of seed, occupancy, phase and page population. The 4096-page rows equal exactly 4096 times the one-page value. No hidden growth/shrink discrepancy appears in the recorded allocation metric.

| Backend | Requested bytes/page | Requested bytes at 4096 pages |
|---|---:|---:|
| Scalar | 264 | 1,081,344 |
| High-byte SWAR | 272 | 1,114,112 |
| Residue SWAR | 272 | 1,114,112 |
| C1 | 296 | 1,212,416 |
| Guarded C1 | 296 | 1,212,416 |
| C2 | 312 | 1,277,952 |
| Capped hashbrown page | 448 | 1,835,008 |

The fixed-layout numbers agree with the inspected types: eight keys, eight stored hashes, eight `Option<u64>` values, occupancy and alignment give the 264-byte scalar page; the tag word adds eight bytes; polynomial metadata increases C1 to 296 bytes; C2's extra locator/certificate metadata increases it to 312 bytes.

For hashbrown 0.17.2, the original installed `raw.rs` and SSE2 group source were inspected. Reserving eight entries selects 16 buckets. With 24-byte stored entries, 16-byte control-group width, the allocation formula gives `16*24 + 16 + 16 = 416` requested bytes. Its four-word table object adds 32 bytes, giving **448**. This independently explains the observed metric; no timing or recompiled size probe was required.

C1 uses **8.82% more page storage than SWAR**; C2 uses **14.71% more**. Their smaller footprint than this capped, separately allocated hashbrown page does not meet a memory-advantage gate when simpler SWAR pages are both smaller and faster. It also does not show an advantage over a normal monolithic hashbrown map, whose allocation/layout economics differ.

These are requested page/table bytes, **not RSS or peak memory**. The metric excludes allocator overhead, query/trace buffers, native-value-owned allocations, shared code/read-only storage, the shared 251-byte inverse table and C2's 502-byte temporary histogram. It is valid to compare the stated page footprint; it is invalid to report these values as complete process memory.

## 6. Variation, outliers and selective-comparison risks

All samples were retained. There are substantial variations that rule out treating small differences as precise measurements:

| Example | Spread in the five-seed cell |
|---|---|
| Scalar, one entry/one page, normal misses | 1.711–8.660 ns/op; maximum/minimum 5.06 |
| C1, two entries/4096 pages, collision-mode dependent hits | 29.028–108.985 ns/op; maximum/minimum 3.75 |
| Hashbrown, two entries/one page, normal rotation | 13.067–115.833 ns/op; maximum/minimum 8.86 |
| Guarded C1, eight entries/one page, collision construction | 133.5–16,265.625 ns per inserted entry; maximum/minimum 121.84 |

The tiny construction/drop phases are particularly noisy. The five seeds also vary data/layout, so this spread is not purely a measured noise distribution. It is inappropriate to silently remove the slow points or to claim a confidence interval from these five heterogeneous observations.

Process CPU-to-wall ratios range from **0.7536 to 0.9995**, with median approximately **0.9920**; **18 of 560** processes are below 0.95. These ratios include startup and other untimed work and do not attribute any individual phase slowdown to scheduling. They are further evidence against pretending the run had exclusive, constant-condition hardware.

Nevertheless, the negative integration decision does not rest on an isolated slight difference. There are no strict phase median wins and no lifecycle median wins, failures occur across both page populations and hash modes, and C2's large update cost persists across all five samples in its worst structural case. Preserving broad negative evidence is reasonable even though these timings cannot certify fine performance ratios on an isolated machine.

Do not headline C2's six relative wins over C1, its smaller footprint than per-page hashbrown, the single favorable lifecycle seed, or a destructor tie while omitting the strong controls and full matrix. None satisfies the stated advancement criterion.

## 7. Limits and research disposition

The run uses one affinity-pinned vCPU under a cooperative lock. The manifest explicitly states that physical-core exclusivity and exclusive-vCPU reservation are **not established**. The source/binary and observed affinity checks make the run reproducible as a diagnostic record; they do not convert it into the requested isolated formal experiment.

Read timings describe freshly constructed pages. The fixed rotation trace is not a steady-state churn, resize, recovery or mixed concurrency experiment. At the largest population it changes 2048 of 32768 logical entries, whereas tiny populations repeatedly rotate the same slots. The lifecycle is the harness's artificial mix of four long read loops plus construction, overwrites, rotations and drop. It includes measured preparation/repair costs but excludes untimed input/oracle generation; it is not an application workload forecast.

The experiment supplies prehashes, uses fixed `u64` keys/values, and has separate key/value arrays. It does not measure arbitrary-length key hashing or large-payload avoidance. It has no TTL, transactional isolation, persistence or concurrent state protocol. Accordingly **no Baseline/Valkey/Kevy engine-level speedup or equivalence conclusion is available**.

The correct next disposition is:

1. Mark C1, guarded C1 and C2 as failed practical candidates **for engine integration under this evidence and scope**.
2. Preserve the elementary interpolation/update proofs, C2's finite count certificate, guarded exact-residue rejection fact, the source freeze and all raw results.
3. Do not invest in TTL/concurrency/persistence integration merely to enlarge a losing primitive.
4. Continue the independent research with a different, explicitly costed mathematical construction. Revisit these candidates only if a concrete new representation, workload requirement or hardware argument changes the cost inequality; a renamed theorem or selective workload does not suffice.

The proof that a chosen polynomial rejects many residues remains correct. This diagnostic record shows that its present computation and maintenance costs do not translate into the sought practical improvement.

## 8. Portable recovery and checker revision

The independent checker now accepts `--repo`, `--binary` and `--output`. Without `--repo`, it searches the checker file's ancestors and then the current directory's ancestors for the study's saved evidence and committed `review/harness-review-hashes.json`. It no longer depends on a scratch-directory hash file or a fixed checkout path. Without `--output`, it emits the complete JSON on stdout; it creates no implicit output file.

Once retained as `research/number-theory-algebra/review/results-review.py`, it can be run from the repository root:

```sh
python3 research/number-theory-algebra/review/results-review.py --output /tmp/nazo-results-review.json
```

An external copy can instead name the checkout explicitly and emit JSON on stdout:

```sh
python3 /path/to/results_review.py --repo /path/to/nazo-state
```

To check an available copy of the measured binary at a different location:

```sh
python3 /path/to/results_review.py --repo /path/to/nazo-state --binary /path/to/frozen/page_screen --output /tmp/nazo-results-review.json
```

The `--binary` argument hashes the supplied file; it never executes it. When no override is supplied, the checker attempts the historical path in `environment.json`. If that file is absent, it continues the raw-data, source-file, manifest and numerical checks with `binary_hash_check=not_replayed` and an explicit statement that the binary's bytes were not verified. A present binary with a different hash fails the check. An explicitly supplied nonexistent `--binary` path is a command-line error. Run Python without `-O`; the checker rejects disabled assertions.

The JSON uses `all_performed_checks_passed`, `numerical_checks_passed`, `source_and_manifest_hash_checks`, and `binary_hash_check` instead of one ambiguous blanket success flag. Even `binary_hash_check=matched` means only that available binary bytes match the recorded hash; no compiler execution, independent rebuild or repeated hardware measurement is claimed.

After these path/CLI changes, the entire original numeric logic was run once on the present frozen binary. All **21 shared top-level JSON fields** were exactly equal to the pre-portability result, including every numerical array, raw-file digest, count, comparison and research decision. Only explicit status/provenance fields were added and the old blanket `all_checks_passed` flag was replaced. The inspected frozen source/build/raw files were not changed.

| Checker artifact | SHA-256 |
|---|---|
| Original independent checker | `462b44233e70164c373292917807229e327ad6cb9f75a6ec6595604e89195a66` |
| Portable independent checker | `d96b87194d9ecdd2c8f06e159c61539c27bd1d9462e7d6477e999c22f146a0b0` |
| Original checked JSON | `b08256ce620aef7a71066c525b16ba4a4c908b1eef6be10f7f688baf501f873c` |
| Portable rerun JSON | `2c443e2676de6e45497be8789a88deb9ca4829c6273d913d155e793c9587606a` |

This rerun observed `binary_hash_check=matched`. The missing-binary path is an explicit recovery behavior in the inspected checker; this host did not lose the historical binary during the review. Nothing in this revision upgrades the experiment's nonexclusive diagnostic classification.

## 9. Cross-check of the research results document

Read-only review of `research/number-theory-algebra/RESULTS.md`, SHA-256 `e2866bd950517230b16c21e7a1ba67254417b755e46095398e9d6774ba2dce7d`, found **no mismatched experimental numerical statement** against the independent audit.

In particular, all 16 lifecycle rows and their 32 rounded candidate/control ratios, all 42 rounded medians in the seven-backend populated-page slice, the cited rotation minima/maxima/MADs, the largest phase ratio, operation denominators/totals, timing sums, requested-byte values and candidate win/tie counts agree. The guarded candidate's zero lifecycle wins also agree. The 47-second UTC interval converts correctly to the stated Asia/Shanghai interval. The approximate 9.7 GiB memory description agrees with the saved `MemTotal: 10206468 kB` metadata; it is not an exclusivity certificate.

The document accurately scopes the ratios to diagnostic component measurements and acknowledges the artificial lifecycle mix, five distinct layouts/traces, omitted engine semantics and lack of exclusive-resource evidence. The raw correctness-test log independently supports the stated diagnostics test totals of 2 unit, 17 shared integration and 7 selector tests. The default and baseline test totals are separate test/CI claims, not deductions from the timing data; this numeric rerun did not execute or independently re-audit those suites. No edit to `RESULTS.md` was made by this reviewer.

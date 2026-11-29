# Independent benchmark-harness methodology review

Review date: **2026-11-29**, before the source freeze and before any timing run by this reviewer. Scope: static review of the bounded-page driver, build/measurement/summarization scripts, relevant page-control methods, and experiment plan. Python files were parsed for syntax but not executed. No benchmark, controlled build, hardware measurement, or repository/Git mutation was performed by this reviewer.

## Verdict

**The final reviewed version is suitable for the expressly scoped diagnostic screen.** The material timing-boundary, matrix-integrity, source/binary-provenance, and control-matching issues identified during review were corrected and reread. No remaining operation-denominator, key-stability, missing-retuning, or lifecycle-aggregation blocker was found in the final version below.

This is a methodology review, not a result. It establishes neither a speedup nor correctness of every future execution. The run must remain **diagnostic** because host/physical-core exclusivity has not been established. A serialized process pinned to a vCPU does not satisfy the user's separate isolated formal-hardware requirement.

The seven variants are `scalar`, `swar`, `residue_swar`, `hashbrown`, `polynomial`, `guarded_polynomial`, and `selected_polynomial`. Their shared contract is an exact, sequential, at-most-eight-entry page over native `u64` keys and values, supplied stable prehashes, and borrowed reads. It is not an engine-level comparison with TTL, transaction isolation, concurrency, persistence, arbitrary keys, or a general global hash table.

## 1. Exact source snapshot reviewed

Paths below are relative to `/workspace/scratch/277547d165cf/nazo-state/research/number-theory-algebra/`. The companion machine-readable record is `/workspace/scratch/277547d165cf/harness_review_hashes.json`.

| Source | SHA-256 |
|---|---|
| `kernel/src/bin/page_screen.rs` | `9ade57ef0c80141a58872f67dcb52cff6f84dc562b8bc867f1ba9164a7600789` |
| `run_screen.py` | `3f0a9e6e978d0721d21143bd3a6832f638b33c808b7ff9cc231c99bf78543e4e` |
| `summarize_screen.py` | `6c5c562c22102f434605e5151a812eeb1dc0cea104f29da030d5cc9860f38461` |
| `build_screen.py` | `504ca1cd8436e92038bd0edb6bf0a0bf1cec1622ddb76b02866b7f3faa8ca630` |
| `kernel/src/lib.rs` | `84f7fd34042f887bf938dfcb5b3e4b2e5c3df9129045d89323551d4dc600925f` |
| `kernel/Cargo.toml` | `1c1f71bf7e3a2d8c0f44a5ddacf631671dfc95dda0beee248de42d337d692f0f` |
| `kernel/Cargo.lock` | `3b0f1fbf5ed564ccda57003212ffa16430151a41c745e812f7f946b482372fc4` |
| `EXPERIMENT_PLAN.md` | `f88e53355e85076f38a0bbf75f2464760c834c35cbd9c78e2448cc9c30e82505` |

The hashes identify the reviewed files, not an executed binary. The controlled builder and runner must produce/check the binary provenance after the research agent commits the source freeze. A later source change requires distinguishing the new version from this review.

## 2. Issues found during review and their disposition

| Initial issue | Why it mattered | Final reviewed disposition |
|---|---|---|
| Timed mutation loops consumed their input `Vec` | `IntoIter` deallocated the trace buffer before `start.elapsed()`, charging harness cleanup to page mutations | Fixed: loops borrow/copy entries; explicit trace drops occur after the timer |
| Final oracle checked present keys but not deleted-key absence | A mutation-dependent false-positive defect could survive final positive checks | Fixed: overwrite-phase values and original misses are checked; final removed keys and original misses are checked |
| Summarizer accepted whatever groups were present and required exactly five entries | A whole absent case could disappear silently; custom seed lists contradicted the validator | Fixed: full identities, trial mapping, counts, declared seeds and all eight workloads are checked against the run manifest |
| Binary hash was not tied to source/toolchain/features | A stale or diagnostics-enabled binary could be described as the intended build | Fixed for the specified build path: controlled build records source/script/lockfile hashes, compiler, Cargo, target, flags, features and binary hash; runner compares them |
| Build could honor an ambient target while hashing a different stale output path | `CARGO_BUILD_TARGET` could redirect the real executable | Fixed: explicit host target, matching target output path, and relevant ambient overrides removed |
| SWAR used a different hash projection from the polynomial | Collision cases attacked `%251` while high-byte tags remained dispersed | Fixed by adding `residue_swar` while retaining the original strong high-byte control |
| C2 lacked the selected-lane residue-guarded algebraic comparison | A simpler use of retained metadata could remove the alleged filtering advantage | Fixed: `guarded_polynomial` is in the driver/runner and strongest-control set |
| Lifecycle totals were absent despite the plan requiring them | Read rows could be promoted without construction/repair cost | Fixed: per-trial sum of all eight timed phases and consistent-backend lifecycle comparisons now exist |
| Raw CSV hashes were recorded but not checked by the summarizer | Modified data could be summarized under the old manifest | Fixed: both trial and process CSV hashes are checked first |

The plan's refinement section accurately records these changes and the remaining measurement scope. This report does not treat an issue as unresolved merely because it existed in the first review iteration.

## 3. Keys, prehashes and query traces

### 3.1 Key uniqueness

The `mix` function is a composition of right-xor shifts and multiplication by odd `u64` constants. Each operation is bijective modulo `2^64`; adding a fixed seed-derived offset is also bijective. Distinct IDs therefore produce distinct keys within the configured ranges.

For `N=occupancy*pages`, construction keys use IDs `[0,N)`, initial miss keys use `[N,2N)`, and rotation insertions use `[2N,2N+rotate_ops)`. These ranges are disjoint for the planned small counts. A deleted rotation key is never reintroduced. The final negative pass over every removed key is therefore valid, including when a logical entry position is rotated multiple times.

The key proof is stronger than hoping random sampling creates no duplicates. The deterministic mixer should nevertheless be described as the experiment's input generator, not as a fully random oracle or a secure hash theorem.

### 3.2 Prehash stability

In normal mode the prehash depends only on key and seed. In `residue_collision` mode it also depends on the page, but each live key remains on the same page for its entire lifetime. Hence repeated calls for that key use the same prehash. This is adequate for the scoped page experiment; it would need revisiting if keys were relocated between pages.

For collision mode,

`hash = (raw >> 8)*251 + (mix(page xor seed) % 251)`.

The maximum is `251*2^56-1`, below `2^64`, so the multiplication/addition does not overflow. Every key assigned to a page, including its absent probes, has that page's same mod-251 residue. This is an intentional adversary against the residue-based methods. It does not force identical full hashes or identical high-byte tags, which are separate correctness adversaries handled by the test suite rather than this timing matrix.

### 3.3 Trace selection and dependence

`occupancy` is in `{1,2,4,8}` and `pages` is a positive power of two, so `N` is a power of two. Except for the trivial one-element case, an odd stride visits every index before repeating. The mixed trace has length `2N`; its odd stride alternates parity, and therefore hit/miss type. The planned even read count produces a 50/50 mix.

The dependent-hit loop is a real returned-value dependency: the actual stored value becomes the next index. The values initially form an odd-stride cycle through the entries. It also reads the next query descriptor before calling the page, so its number is dependent **harness-plus-page** latency, not a pure hardware-cache-miss measurement.

All variants receive the same IDs, values, query order and prehashes for a matched seed/case. Hash generation and routing into the page array are outside the page API's claimed functionality; prehash construction is not timed. This exclusion is explicit and common to all variants.

## 4. Timing regions and operation denominators

| Row | Timed work | Correct denominator and interpretation |
|---|---|---|
| `construction` | Page vector allocation/default construction and `N` successful inserts, including any C2 retuning | `N`; amortized construction cost per inserted entry, including page allocation |
| `hit` | `read_ops` page gets from known-present queries | `read_ops` API calls |
| `miss` | `read_ops` page gets from known-absent queries | `read_ops` API calls |
| `mixed` | `read_ops` alternating hit/miss queries | `read_ops` API calls, not `2*read_ops` |
| `dependent_hit` | `read_ops` returned-value-dependent gets | `read_ops` API calls |
| `overwrite` | `min(read_ops,65536)` successful replacements, with old-value checks | Number of replacements |
| `rotate` | `rotate_ops` successful removal/insertion pairs, including required retuning on both operations | `2*rotate_ops`; per API call, **not per pair** |
| `drop` | Destruction of the complete page population and its table allocations | `N`; amortized destruction cost per formerly live entry |

No denominator mismatch was found. Construction/drop are amortized population measurements and should not be mislabeled individual allocator latency. The tiny one-page rows may have timer/loop overhead comparable to the measured work; they remain useful hot-case diagnostics but should not support precise low-nanosecond claims without inspecting raw spread.

Key/hash/value trace generation, expected-result computation, invariant scans and preflight are outside the timers. Output formatting is also outside each timer. Assertions checking successful mutation return values are **inside** the mutation/construction timers and are common to all implementations. Report these as validated operation-loop timings; do not imply the numbers contain only the page's machine instructions.

Read loops consume results through a digest and use `black_box` on page references and supplied inputs. The expected digest is computed independently from query expectations. This prevents obvious dead-code removal. Static review cannot prove the exact generated assembly or establish a performance result.

### C2 preparation and update cost

The dynamic C2 implementation invokes tuning when roots or representative labels change; this work remains inside construction/remove/insert timing. Ordinary value replacement does not tune. The final source uses the correct direct optima for one root (`c=1`) and two distinct roots (`c=0`), avoiding unnecessary histogram search in these elementary cases. Larger cases pay the full histogram work. This prevents a manufactured update disadvantage from an avoidably expensive trivial-case implementation.

The screen is not an optimal static bulk-build study: it measures incremental construction of the dynamic page. It also does not time reads after a long churn history. All four read phases precede overwrites/rotations; the plan now makes that scope explicit.

## 5. Correctness oracle and its limits

The harness independently generates entry and query expectations, checks every supplied query before timing, checks timed result digests, verifies every mutation's returned prior value, and checks final positive/negative state. Final state expectations come from trace generation, not from candidate metadata.

The important repaired negative checks cover original misses after overwrites and rotations, and every removed rotation key after all rotations. Invariant checking adds representation-specific consistency checks. A checksum alone is not a mathematical exactness proof because different wrong outputs can cancel, but this harness also performs direct untimed per-query/state comparisons. For these deterministic, sequential, non-mutating read implementations that is an appropriate screen oracle.

The constant `errors=0` field means the process reached the row's emission point after its assertions. It is not an empirical error probability or an exhaustive proof. If the process later fails, the runner retains failure output and rejects the entire case rather than accepting its partial rows as a successful trial.

The timing trace does not itself cover every API corner case. Capacity failures, arbitrary holes, equal full hashes, native non-Clone values/destruction, root deletion and representative replacement require the existing correctness tests and code proofs. This methodology review inspected their presence but did not rerun the test suite or certify all implementation paths.

## 6. Comparator fairness

### Seven variants and their distinct roles

`scalar`, `swar`, `residue_swar`, and the algebraic pages share the fixed-slot structure-of-arrays record representation. High-byte SWAR remains a realistic strong control; the residue SWAR additionally isolates the same `%251` projection used by the algebra. The wrappers preserve layout, and the residue transformation is applied to every keyed call.

`guarded_polynomial` checks the predicted representative's already stored residue before loading its full key. It has the same underlying metadata and mutation implementation as C1, making it a useful read-path ablation. Its inclusion is essential when attributing a gain to C2's tuning. The summary considers it among the controls.

The `hashbrown` comparator is a raw-hash table preallocated for an eight-entry cap, one table per page. This matches the public page operation contract but has its own layout/allocation policy. It is **not** a claim about the best monolithic hashbrown map at the same global key count, nor an engine baseline. The full-engine Baseline/Valkey/Kevy comparison remains a later semantic-equivalence gate.

### SWAR candidate-mask caveat

The fast subtract-and-mask zero-byte detector can overmark a neighboring lane through borrow. Full-key verification keeps the resulting map exact. However, the ideal cardinality of the stored tag set is not automatically the number of implemented full-key loads. For example, a vacant zero-tag lane can propagate a borrow into a later occupied tag-one lane when querying tag zero. Initial packed occupancy avoids some such patterns, but general hole states do not.

It is therefore correct to retain this implementation as a fast candidate-generating control, and incorrect to claim its actual key-load count is exactly `m/251` without a lane-tag check or an exact equality mask. The plan now states this distinction. The guarded algebraic gate does have the exact off-root rejection property under its invariant.

### What is actually being avoided

The keys and values are stored separately. A miss in these fixed pages usually avoids native **value** loading already; the relevant ablation concerns key-array loads/comparisons, tag/metadata work and branches. Avoid language implying every rejected scalar/SWAR candidate would otherwise dereference a large native payload. Only `u64` values are timed here, so broad large-payload or variable-key conclusions would exceed the experiment.

## 7. Memory accounting

For fixed pages, `resident_bytes()` is the page object size. For hashbrown it is object size plus the table's requested allocation size. The driver sums these and adds unused outer-vector capacity. This correctly counts requested page storage and alignment within those objects.

The field is **not RSS or peak memory**. It excludes allocator bookkeeping, query/trace buffers, vector headers outside the pages, allocations internal to arbitrary values, the process's shared code/read-only tables, and temporary tuning scratch. In particular, the C2 histogram is `251*u16 = 502` temporary bytes, and the inverse table is a shared 251-byte table rather than 251 bytes per page. The plan now documents these exclusions.

A lifecycle storage claim must not silently turn this page-footprint metric into a peak-process-memory claim. No such broader measurement has been performed. Query arrays and oracle generation also influence cache state; a 4096-page case should not be labeled a DRAM-scale experiment merely from its page count.

## 8. Matrix integrity, statistics and lifecycle aggregation

With the planned defaults there are **560 scheduled processes and 4480 raw rows**: five seeds, two page populations, four occupancies, two hash modes, seven variants, eight workloads. These are planned counts, not observed results. The expected per-workload summary has 896 cells; two candidate variants yield 256 strongest-control comparison cells. Lifecycle aggregation has 560 trial rows, 112 summary cells and 32 candidate comparison cells.

The final summarizer checks raw-file hashes, completed-case/row counts, every expected identity, trial-to-configuration consistency, process exit records, workload-specific operation denominators, seed coverage, duplicate identities and cross-backend digests. It recomputes `ns_per_op` from integer nanoseconds and operation counts. Missing whole groups no longer disappear silently.

The five seeds vary layouts and traces, with one timed sample of each. The median, minimum, maximum and MAD are descriptive variation across those cases; they are not a confidence interval or five independent repetitions of a fixed trace. Query timing means are not request P95/P99. The deterministic shuffled process order and retained raw rows help limit selection bias, but do not turn the experiment into an isolated inferential trial.

Per-workload comparisons select the control with the smallest median for that workload and use the same control's seed-matched ratios. This is a conservative screening reference chosen from the observed control set, not a pre-specified hypothesis test. All control summaries remain available; retain the whole matrix when describing any favorable cell.

### Lifecycle delta rereview

The final `summarize_screen.py` adds `lifecycle.csv`, `lifecycle_summary.csv`, and `lifecycle_comparisons.csv`. For each seed/backend case it sums the **integer elapsed times of exactly eight phases**. It then compares the candidate to one consistent backend chosen by median whole-lifecycle time, and computes paired ratios against that backend's same-seed total. It does not add different per-phase winners or sum per-phase medians as if they came from the same trial.

This implementation closes the earlier lifecycle gap. Its interpretation is correctly limited to the harness's fixed artificial mixture: one construction, four long read loops, overwrites, rotations and drop. Untimed input/oracle generation is excluded. It is not an application workload forecast and cannot by itself establish a universal break-even query count or justify arbitrary read/write reweighting.

At the largest default population, 2048 rotation pairs update only 2048 of 32768 logical entry positions because the stride does not repeat that early. At tiny populations it rotates the same positions many times. Cases are still fairly matched across backends, but the update phase is not a common steady-state churn exposure across population sizes. The plan explicitly treats it as a diagnostic trace.

## 9. Build provenance and hardware isolation

The controlled builder requests Rust/Cargo 1.100.0, checks the compiler's release and host, uses an explicit host target, `--locked`, `--release`, no default features, and `-C target-cpu=native`. Relevant ambient Rust/Cargo overrides are removed. It hashes tracked kernel sources, Cargo files and experiment scripts before/after building, then hashes the target-specific executable. The runner verifies this provenance before the case matrix. The source hashes rely on the frozen tracked source set; this review does not certify unknown external build configuration as part of the manifest.

Each child runs under `taskset`, reports its observed `Cpus_allowed_list`, and the runner checks that it is the requested one CPU. A cooperative nonblocking file lock serializes cooperating screen processes. The manifest records controller affinity, CPU/memory/cgroup information, toolchain, order, commands, binary and source identities, and per-process wall/user/system time.

These measures establish what they state: serialized cooperating processes with checked affinity. They do **not** establish an exclusive physical core, an unused SMT sibling, an exclusive vCPU reservation, absence of host contention, frequency stability, or thermal conditions. The runner, manifest and plan correctly say physical/exclusive-vCPU isolation is unestablished. Keep that qualification on all local results. A formal experiment needs separate evidence of the actual hardware reservation; it is not obtained by renaming this diagnostic run.

The runner preserves completed rows with flush/fsync before proceeding and retains nonzero-exit failure output. No source compilation or other benchmark should overlap the planned run. This reviewer has completed CPU-active checks before returning the review and has not launched a timing process.

## 10. Use of the subsequent results

The next independent numerical review should recompute the full matrix and whole-lifecycle comparisons from raw integer rows, check the source/binary/environment manifests against this freeze, and assess complete workload reversals rather than isolated favorable cases. Do not infer novel mathematics, an asymptotic improvement, an engine-level result, or general workload behavior from a bounded-page win.

If C1/C2 lose against the strong matched controls, preserve that result and the relevant cost decomposition. The guarded C1 comparison is especially informative about whether scalar tuning buys anything beyond a cheap retained-residue check. A negative diagnostic result can refute this candidate's practical hypothesis while leaving the broader independent research program open.

**Final disposition:** no remaining identified blocker to freezing the reviewed source for a diagnostic run. No approval of a formal isolated benchmark, merge, deployment, or performance claim is implied. No timing data are contained in this review.

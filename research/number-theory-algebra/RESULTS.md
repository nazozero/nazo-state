# Diagnostic results and research decisions

Research cutoff: **2026-11-29, Asia/Shanghai**. Issue [#18](https://github.com/nazozero/nazo-state/issues/18).

## Finding

**The measured C1 and C2 prototypes do not merit engine integration.** Neither
has a strict median win in any of its 128 phase/configuration comparisons
against the strongest matched control. Both lose every one of the 16 complete,
consistent-backend lifecycle comparisons. Their exact algebra is valid within
the proved model; the proposed performance advantage did not materialize.

This is a negative result for the implemented bounded-page algorithms and the
specified experiments, not an impossibility theorem for polynomial data
structures. In particular, the C2 wrapper retains both canonical and selected
coefficients; the proof permits a more compact representation. The measured
312-byte layout is not an inherent lower bound. No significant original
state-engine breakthrough, full semantic equivalence, or superiority to
Baseline, Kevy Embedded or Valkey is established by this checkpoint.

The overall research program remains open. Production code is unchanged and
the research branch has not been merged.

## 1. Evidence identity

| Item | Recorded identity |
|---|---|
| Baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` |
| Frozen measured source | `974df0170de3a79ea8e5baac74979a7ceb2394f1` |
| Raw-data checkpoint | `2883536630477af36352270a7a7d886127958a9f` |
| Rust | `rustc 1.100.0 (0ef1bc386 2026-11-09)`, Edition 2024 |
| Cargo / LLVM | `1.100.0 (3acc79c0c 2026-11-05)` / `23.1.5` |
| Target / flags | `x86_64-unknown-linux-gnu`, `-C target-cpu=native`, release, no default features |
| Binary SHA-256 | `0f58d7eb29e3ce52d8a95e219981f64ea533234ebba56764a9766d111f0294ff` |
| Trials SHA-256 | `3a76bf1a5c7d2d938d179aac7a497f497828b9523b5ad92a5ce15dbb0f325d16` |
| Process ledger SHA-256 | `3704f60d9f891ce85df7aef2c02b4b1567822f90fdfd880fd1f6876ce25e7bb1` |
| Observed host | Linux x86-64, exposed Intel Xeon Platinum 8573C, 9 vCPUs, about 9.7 GiB RAM |
| Run interval | 2026-11-29 09:50:17–09:51:04, Asia/Shanghai; source manifest stores UTC |
| Resource control | serialized child processes, cooperative lock, each child confirmed affinity to vCPU 4 |
| Evidence classification | **diagnostic; exclusive physical CPU or vCPU reservation not established** |

The environment does not expose `/sys` or a useful exclusive CPU reservation
certificate. Pinning a process and holding a cooperative lock cannot establish
absence of hypervisor contention. This run therefore does not satisfy the
user's formal isolated-hardware gate. No other local compile, finite enumeration
or benchmark was intentionally launched by this research team during the run.

All source/build hashes, scheduling order, compiler output and resource notes
are preserved in [environment.json](results/diagnostic-01/environment.json).
Raw measurements are [trials.csv](results/diagnostic-01/trials.csv) and
[processes.csv](results/diagnostic-01/processes.csv).

## 2. Exactly what was compared

All seven implementations provide the same component operations: an exact
dictionary page with capacity eight, arbitrary full `u64` keys, supplied stable
prehashes and native values; borrowed lookup; value overwrite; remove; and
failed-full insertion returning the unchanged input value. Residue and full
hash collisions are permitted. Full key equality remains decisive.

| Backend | Mechanism | Requested bytes per page in the measured u64 payload build |
|---|---|---:|
| scalar | direct full-key scan | 264 |
| swar | packed high-byte tags, full-key verification | 272 |
| residue_swar | same mod251 projection as the algebra candidates | 272 |
| hashbrown | hashbrown 0.17.2 raw HashTable, capped at eight entries | 448 |
| polynomial / C1 | interpolation polynomial gives representative slot | 296 |
| guarded_polynomial | C1 plus exact selected-slot residue guard | 296 |
| selected_polynomial / C2 | choose a residual multiple to reject off-root residues | 312 |

These bytes include page-object and requested table allocations, including
unused vector capacity. They exclude allocator metadata, query/trace buffers,
value-owned heap allocations, the shared 251-byte inverse table, and the C2
temporary 502-byte histogram. They are neither RSS nor peak memory. The raw
HashTable control is a small table per page, not a tuned monolithic hash map.

The implementation reads native values without cloning or serializing them.
Its own Rust library and benchmark forbid unsafe code; this is not an assertion
that all upstream dependencies internally avoid unsafe. Ownership, non-Clone
payloads, destructor counts, collisions, representative changes and full-page
errors have separate correctness tests. All mutation calls require exclusive
access to a page. The prototype has no TTL, concurrency, transaction, growth or
durability implementation and cannot stand in for a complete engine.

### Matrix and denominators

Seven backends × four occupancies (1,2,4,8) × two page populations (1,4096) ×
two hash modes (uniform,residue_collision) × five seeds (11,23,37,53,71) gives
**560 processes**. Each produces eight phase rows, giving **4,480 rows**.
The exact shuffled case order was fixed before timing and retained.

| Phase | Operations per process | Boundary |
|---|---:|---|
| construction | pages × initial occupancy | page allocation/initialization and all inserts/tuning included |
| hit | 1,048,576 | precomputed successful queries |
| miss | 1,048,576 | precomputed absent queries |
| mixed | 1,048,576 | alternating hit/miss |
| dependent_hit | 1,048,576 | next query index comes from the actual previous payload |
| overwrite | 65,536 | value replacement, old result checked |
| rotate | 4,096 API calls | 2,048 remove/insert pairs, all required retunes included |
| drop | pages × initial occupancy | page collection destruction, normalized per initial entry |

Query and mutation trace construction/destruction is outside the corresponding
operation timers. Initial exact oracles run before measurement; final live keys,
removed keys, initial misses and structural invariants are checked afterward.
Every completed row is flushed and synced. No failed case, outlier or slow
sample was removed or selectively rerun.

The four read phases total **2,348,810,240 calls** across the matrix. Integer
phase durations sum to **33.773980829 s**; child wall times sum to
**42.9361298519966 s**. Each child's phase total is no larger than its wall time.
The 47-second endpoint interval has one-second resolution, consistent with
these durations and controller/flush overhead. This is an arithmetic and
provenance plausibility check, not a calibration of hardware timing accuracy.

## 3. Comparison rule and full results

A cell below fixes occupancy, page population, hash mode and phase, then takes
the median of the five seed-specific aggregate ns/op values. The denominator
is the lowest control median in that same cell. Controls were fixed before
timing: scalar, swar, residue_swar, hashbrown and guarded_polynomial. A ratio
above one is slower. Choosing the observed best control is a descriptive
screening rule, not a statistical estimate of a universal best implementation.

| Candidate | Strict phase-median wins | Lifecycle-median wins | Lifecycle ratio range |
|---|---:|---:|---:|
| C1 | 0 / 128 | 0 / 16 | 1.3987–6.5890× |
| C2 | 0 / 128 | 0 / 16 | 1.5799–10.9518× |

C1 has one exact median tie in a tiny drop cell. Individual seed-specific wins
also occur; the complete paired counts are retained. These are five distinct
layouts/traces, not five repetitions of an identical experiment. The reported
range and median absolute deviation are descriptive spread, not confidence
intervals. No significance test or P95/P99 latency is claimed.

### Every lifecycle cell

A lifecycle is the sum of the eight actual timed phase durations of one case.
Each comparator is a **single implementation for all phases**. Summing a
different winning backend for each phase would invent a nonexistent control.
The fixed lifecycle mix is artificial and is not a production workload forecast.

| Occupancy | Pages | Hash mode | Best consistent control | C1 ratio | C2 ratio |
|---:|---:|---|---|---:|---:|
| 1 | 1 | residue_collision | scalar | 1.4785 | 2.3270 |
| 1 | 1 | uniform | scalar | 1.4386 | 2.2468 |
| 1 | 4096 | residue_collision | scalar | 1.4081 | 1.8449 |
| 1 | 4096 | uniform | scalar | 1.3987 | 1.6865 |
| 2 | 1 | residue_collision | scalar | 1.6394 | 2.5442 |
| 2 | 1 | uniform | scalar | 1.9983 | 2.0230 |
| 2 | 4096 | residue_collision | scalar | 1.6682 | 1.9988 |
| 2 | 4096 | uniform | scalar | 1.7328 | 1.5799 |
| 4 | 1 | residue_collision | swar | 1.8610 | 2.6274 |
| 4 | 1 | uniform | swar | 3.2918 | 5.1873 |
| 4 | 4096 | residue_collision | swar | 1.7514 | 2.2937 |
| 4 | 4096 | uniform | swar | 2.1890 | 3.6017 |
| 8 | 1 | residue_collision | swar | 2.6056 | 3.6585 |
| 8 | 1 | uniform | swar | 6.5890 | 10.9518 |
| 8 | 4096 | residue_collision | swar | 2.0054 | 2.3551 |
| 8 | 4096 | uniform | swar | 3.2733 | 7.1611 |

Guarded C1 also loses all sixteen lifecycle cells to the best non-algebra
control. Merely adding an exact residue guard does not rescue the measured
interpolation arithmetic. Full values and matched-seed ratios are in
[lifecycle_comparisons.csv](results/diagnostic-01/lifecycle_comparisons.csv).

### A concrete populated-page slice

The following is one explicitly selected explanatory slice: **4,096 pages,
eight entries/page, uniform mode**. Values are medians in ns/API operation.
It illustrates costs; the decision above uses the complete matrix.

| Backend | Hit | Miss | Mixed | Dependent hit | Overwrite | Remove/insert call |
|---|---:|---:|---:|---:|---:|---:|
| scalar | 11.44 | 13.89 | 16.23 | 47.17 | 9.45 | 13.14 |
| swar | 8.79 | 3.72 | 8.44 | 46.20 | 8.37 | 10.63 |
| residue_swar | 10.08 | 4.50 | 10.57 | 47.62 | 10.13 | 10.91 |
| hashbrown | 10.38 | 5.09 | 9.29 | 66.80 | 13.36 | 22.02 |
| C1 | 46.73 | 34.75 | 49.56 | 90.87 | 34.35 | 100.22 |
| guarded C1 | 48.86 | 33.46 | 51.28 | 93.17 | 29.90 | 99.01 |
| C2 | 50.92 | 41.60 | 56.15 | 100.37 | 36.63 | 11,695.12 |

For this slice, C2 rotation ranges from 11,386.69 to 11,977.40 ns/call across
seeds (MAD 244.02); swar ranges from 10.49 to 17.53 ns/call (MAD 0.13).
Thus this large update gap is not produced by reporting only one isolated
slow sample. It is still scoped to the fully retuned selected-polynomial
implementation and this diagnostic host.

The largest ratio in the complete phase matrix is C2 uniform rotation at eight
entries on one hot page: 12,466.49 ns/call median versus residue_swar at
4.1074 ns/call, about 3,035.11×. The respective ranges are 11,834.62–13,553.04
and 3.9468–4.4922. This extreme hot-page denominator is not an engine-level
slowdown claim. Full ranges, including noisy construction/drop observations,
remain in [summary.csv](results/diagnostic-01/summary.csv).

## 4. Why the mathematical improvement did not become a speedup

For distinct projected roots R, C1 retains a characteristic polynomial P and
an interpolation polynomial Q mapping each root to an actual representative
slot. Exact full-key checks and collision-group scans repair the loss of
information from the mod251 projection. A read costs O(B) field operations;
mutations cost O(B), for fixed page bound B=8. These are exact costs in a bounded
component, not an O(1) dynamic-dictionary construction over arbitrary size.

C2 reads H=Q+cP. Since P vanishes on every root, all existing representative
labels are preserved. For an off-root x, multiplication by P(x) is invertible,
so c maps bijectively to H(x). If L is the set of m representative labels,

\[
\sum_{c\in\mathbb F_{251}}F(c)=(251-m)m,
\qquad\min_cF(c)\le m-1\quad(1\le m\le8).
\]

The selected polynomial therefore triggers at most 2m−1 field-residue classes,
including the m present residues. This is a bound on accepted residue classes,
not a false-positive probability for arbitrary queries. An absent full key may
share a present residue. Moreover, an exact tag test already rejects every
off-root residue, and guarded C1 does so at its selected slot. C2 does not
improve that logical filtering boundary.

The real proposal was to replace lane identification/key loads with direct
slot arithmetic. In the measured implementation, polynomial evaluation plus
field reduction costs more than the strong scan/tag controls. For m≥3, the
251-bin selector also pays O(251m) field work after relevant keyset or
representative changes. All such retunes were timed. Proven m=1 and m=2
first-optimal choices were specialized before measurement, avoiding unnecessary
histogram work in those easy cases.

C2 also trims actual leading zero coefficients, whereas C1 evaluates the
prefix determined by the root count. Its few read wins over C1 occur only at
occupancy two in uniform mode and still lose to simple controls. They cannot
be attributed to the general histogram selector. The implementation author's
[claim audit](review/author-claims-review.md) separates these representation
details from the mathematical bounds and discloses its author role.

The direct cost equation is useful. For any fixed matched read phase, total
cost difference after R reads and U keyset mutations is

\[
\Delta T=R\Delta t_{read}+U\Delta t_{update}+\Delta t_{build}.
\]

A favorable read/update break-even requires a negative read difference against
the actual chosen control. No such median read win against the strongest
matched control appears in this matrix. There is no measured break-even to
report. Assembly instruction attribution was not measured, so the arithmetic
explanation remains a code-supported cost account rather than a hardware
performance-counter finding.

Interpolation retrieval is established prior art; see the original
[OKVS paper](https://eprint.iacr.org/2021/883). Prescribed member functions with
nonmember filtering also have [Bloomier](https://www.ee.technion.ac.il/~ayellet/Ps/nelson.pdf)
precedents. The finite selector certificate derived here does not establish
priority or turn those primitives into a new general engine. Details and exact
update identities are in [INTERPOLATION_PROOF.md](INTERPOLATION_PROOF.md).

## 5. Correctness and independent checks

- New default test configuration: 2 unit +17 shared integration +6 selector
  tests passed. Diagnostics: 2+17+7 passed. Tests include a nonlinear selector
  fixture so the hard m≥3 path is exercised.
- Baseline on Rust1.100.0: 43 runtime and 2 doc tests passed; ignored subprocess
  entrypoints are invoked by parent tests and are not counted as failures.
- Exact C3 research correctness CI and ordinary baseline CI both passed;
  [observed records](review/ci-c3.json) link their runs.
- The independent finite checker uses different interpolation, matching and
  elimination algorithms and reproduced the original finite-model output.
- Raw-data review separately recomputes hashes, full Cartesian coverage,
  denominators, all answers/digests, stored summaries and lifecycle arithmetic.
  Its [portable checker](review/results-review.py), [output](review/results-review.json)
  and [report](review/results-review.md) are retained; the audit is independent
  of the production summarizer's arithmetic. The reviewer also cross-checked
  every presented numerical table in this report.

The kernel/harness/finite/data reviewers are separate supporting subtasks of
this same independent research track. They did not read another contemporary
Nazo-State researcher's candidates. This is not a claim of external journal
peer review. The implementation author's claim audit is labeled as such.

## 6. Scope limits that constrain the conclusion

1. No exclusive-resource certificate: these are diagnostic observations.
2. u64 keys/payloads, bounded pages and supplied prehashes: no conclusion about
   long strings, large native objects, hash computation, or whole-table routing.
3. The largest page population is 4,096; this is not a multi-gigabyte memory
   bandwidth, NUMA or out-of-cache experiment.
4. Read phases run after initial construction. Rotation touches only 2,048
   selected keys, not a complete steady-state churn workload at high occupancy.
5. The dependent chain includes a query-descriptor load as well as the actual
   payload dependency. It is not a pure engine pointer-chasing latency.
6. Five distinct seeds measure layout/trace variation and host noise together;
   they do not isolate those sources or justify a statistical confidence level.
7. Tiny construction/drop timings have large relative timer/noise sensitivity.
   They are retained but do not carry the main rejection argument.
8. No raw request latency percentiles, energy, cache-miss counters, allocator
   metadata or peak RSS were measured.
9. C1/C2 exactness does not imply borrowed concurrent lifetimes, atomic
   transactions, TTL decisions after protection, or stable-before-publication
   persistence. Those remain baseline obligations.
10. Baseline/Kevy/Valkey performance was not run in this phase. Reusing older
    numbers or comparing a weaker page API to their complete APIs would not
    meet the equivalence requirement.

## 7. Reproduction and next decision

Validate the saved complete evidence from the repository root:

```sh
python3 research/number-theory-algebra/summarize_screen.py research/number-theory-algebra/results/diagnostic-01
python3 research/number-theory-algebra/review/results-review.py --output /tmp/nazo-results-review.json
```

For new timing, use a separate clean checkout of the measured commit, verify
Rust1.100.0, and retain a distinct output directory. Never overwrite this run.
The build script records all source/binary hashes and the runner rejects a
mismatched build. The full commands are in [RESUME.md](RESUME.md).

The independent checker can validate the saved numbers in a fresh clone even
if the original uncommitted executable is unavailable. In that case it reports
`binary_hash_check=not_replayed`; it does not claim to have verified bytes it
has not seen. Supply `--binary <path>` to check a retained original executable.
A present but mismatched binary fails verification.

Do not spend integration effort on these measured kernels. Preserve the valid
finite proofs and use the separate sparse-encoding boundary to constrain the
next search. Any continuation must identify a new computable lemma that
actually removes a measured memory/probe/repair cost, prove its exact-key and
native-value semantics, and beat direct storage plus strong tag/retrieval
controls before adding engine semantics. Existing techniques should remain
controls unless a distinct result and a prior-art audit justify a novelty claim.

Formal experiments require an independently documented exclusive execution
resource. Complete-engine comparison requires a surviving candidate with
matching TTL, concurrency, transaction, panic and persistence behavior. Neither
gate is discharged by this negative diagnostic screen, and Issue #18 remains
open with concrete recovery and research actions.

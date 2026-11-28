# Recovery status

## Current decision

**Phase 1 is complete on evidence; the original-algorithm research program is
still open.** Read [RESULTS.md](RESULTS.md) before starting another experiment.
The stronger controls reject an across-the-board replacement claim for the two
tested SC scalar candidates. They retain a restricted read-side hypothesis worth
testing against generic ownership and reclamation costs. No original general
algorithm or complete-engine performance win has been established.

Both hardware matrices and their independent reviews are complete. There is no
pending benchmark or active experimental process. Do not repeat the scalar
matrix as the next action: it cannot resolve the remaining ownership or durable
publication obligations.

## Fixed context and published checkpoints

- Parent issue: <https://github.com/nazozero/nazo-state/issues/2> (open).
- Draft PR: <https://github.com/nazozero/nazo-state/pull/9> (unmerged).
- Branch: `research/concurrency-transactions-20261129`.
- Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
- Toolchain: Rust `1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5.
- Production `src/`, root dependencies and the baseline semantic contract are unchanged.
- No main merge without independent review. The PR remains draft.
- First-round external parallel candidate outputs were not read. The independent
  baseline, theory and model reviewers worked within this concurrency study.

| Checkpoint | Published commit | Evidence |
|---|---|---|
| 0 | `f44b7effd762804c10d841fc4be78a4e438c83f1` | Fixed baseline and falsifiable plan |
| 1 | `5d528e253c2dadcbf8b9e0cce5af437ea788c868` | Source/theory findings and packed kernel |
| 2 | `76764af88a0266097c6f69be996580025c3b6fdf` | AR rejection, models and reviewed measurement plan; matrix 1 source |
| 3 | `087b3227e839d79943a42fedcbf7c4706c5dc147` | Matrix 1 results, split and pair-lock controls; matrix 2 source |
| 4 | This final phase-evidence checkpoint; exact SHA is recorded in issue #2 | Both matrices, numeric/claim reviews, final decision and next-phase gates |

Research CI and the existing CI passed checkpoint 3 on both push and PR events.
Final published-head CI results and their run links are recorded in issue #2
and PR #9; verify the exact head when resuming rather than treating an older
green result as verification of later changes.

## Accepted, rejected and unresolved findings

The independent [baseline audit](baseline-audit.md) found no established baseline
defect. Its borrowed `&V` reads, owned old-value return and exactly-once `FnOnce`
callbacks are binding constraints. Transparent callback retries violate that
contract. An active borrower prevents immediate transfer of the same arbitrary
old value to a caller who may destroy, mutate or move it; deferred freeing alone
does not solve this ownership problem.

The [theory report](theory.md) derives costs and counterexamples, credits prior
art, and keeps hypotheses separate from results. The [reference-source audit](reference-source.md)
traces pinned parking_lot, Papaya/Seize and scc/sdd/saa implementations. Reused
reader guards move lifetime costs to session boundaries; those costs and retained
memory are not free.

The isolated [kernel](kernel/README.md) implements two SC fixed-scalar references:
packed value/generation/lock words and separate stamp/payload cells. Ordered full
footprint reservation permits once-only callbacks. Validated reads avoid shared
synchronization writes, while still paying loads, SC ordering, validation and
possible retries. [Independent proof review](kernel-review.md) covers global SC
order, partial publication, aborts, overlap and nonwrapping generations. These
are blocking algorithms, with no starvation-freedom claim.

**Acquire/Release is rejected.** Two independent writers and two readers can
produce opposite validated IRIW snapshots, requiring a cyclic serialization
order. The [models](models/README.md) retain the fixed axiomatic witness and the
unsuccessful capped Loom searches. Pair/conservation passes did not prove global
linearizability. No AR hardware speedup is reported.

Generation exhaustion is rejected before callback invocation. The packed
31-bit budget is about 35.8 minutes at one million updates/second on one cell.
Split's 63-bit stamp extends the budget without proving safe reuse. Neither
reference handles generic lifetimes, dynamic keys, TTL or durable publication.

The [claim review](claim-review.md) requires complete atomic effects and the
necessary recovery evidence to be stable before **publication**, preserving the
baseline's sync-before-publication contract. Durable acknowledgment closure
alone is insufficient. No new durability mechanism has been implemented.

## Completed experiments and verification

- Baseline Rust 1.100.0 all-feature tests: **43 runtime + 2 documentation tests
  passed**. Three ignored subprocess entry points are invoked by crash-test parents.
- Kernel: **8 unit + 2 history-checker tests passed**, including 200 concurrent
  overlapping SC histories checked against the sequential specification and a
  known-bad history rejected by the checker. Formatting and Clippy `-D warnings`
  passed.
- Models: **18 ordinary/expected-failure tests and 2 ignored diagnostics**. Exact
  bounds, counts, failures and model-to-kernel limitations are in the model README.
  The two final split SC additions explored 715 and 17 executions at preemption
  bound 2 without a counterexample or hitting their caps. Finite searches
  supplement the scoped proof; they do not establish unbounded correctness.
- [Matrix 1](results/matrix-1/README.md): **216 runs**, three backends, eight
  scenarios, 1/4/8 workers, three repetitions, 200 ms warmup + 750 ms measurement.
- [Matrix 2](results/matrix-2/README.md): **120 runs**, five backends, four targeted
  scenarios, 1/8 workers, three repetitions, 200 ms warmup + 2 s measurement.
- Across **336 runs**, all observed pair-equality checks and final aggregate
  effect checks passed. The two CSVs and environment manifests total **67,060
  bytes**. No per-operation trace, generated binary or profiler dump is committed.
- Independent [first-matrix](results-review.md), [second-matrix](results-matrix-2-review.md)
  and final [claim](kernel-review.md#final-phase-conclusion-audit) reviews are
  complete. Their requested wording and recovery-status corrections are applied.

Eight-worker matrix 2 medians against the better fixed-pair lock in each row:
packed/split are 68.23x/58.31x for pure hot reads, 2.03x/1.275x for 95%-read,
0.228x/0.210x for hot writes and 0.508x/0.358x for disjoint writes. The write
regressions invalidate the large initial write-speedup headline from weaker
two-lock controls. Full tables retain ranges, CPU occupancy, latency sample
counts and worker imbalance. These single-host scalar results are not a
full-engine comparison, a proof of lower CPU cost or a fairness guarantee.

The guest reported Xeon Platinum 8573C, nine CPUs and about 9.7 GiB RAM. Process
command affinity was guest CPUs 0-7; workers were not individually pinned and
exclusive physical cores/NUMA topology were not established. No PMU or power-loss
experiment was run. The [instruction inspection](assembly-notes.md) is not a
measured cache-coherence attribution.

## Exact next phase

1. Resume [owned-value lifetime coordination #6](https://github.com/nazozero/nazo-state/issues/6).
   Write the complete borrowed-read/owned-extraction history contract before code.
   Construct a minimal non-`Clone` value experiment with a reader paused while
   borrowing, a replacing writer and a recipient that immediately drops or mutates
   the old value. Classify which operations must wait; do not hide this cost in
   guard creation or claim that deferred deallocation permits moving a borrowed
   value. Compare a concrete candidate with pinned epoch/hazard/RCU/lock paths,
   including reader entry/exit, retained memory and stalled-reader behavior.
2. For any surviving ownership candidate, derive a global linearizability proof
   under the selected Rust memory model before broad benchmarks. Include two
   independent writers/two readers, overlapping footprints, ABA/reuse, callback
   panic and once-only invocation. A local conservation model is insufficient.
   If generation reset is proposed, force tiny counters and model the reset.
3. Independently resume [durable publication #7](https://github.com/nazozero/nazo-state/issues/7).
   Specify the recovery record/certificate format, dependency relation and exact
   stable-before-publication gate. Enumerate crash boundaries, partial records,
   missing stream suffixes and dense dependency graphs before implementation.
   Count flushes, bytes, publication delay and recovery traversal against the
   current caller-group-commit baseline and credited dependency-logging work.
4. Only after those semantic gates survive adversarial review, integrate the
   smallest correct candidate into an isolated full-engine comparison with
   dynamic keys, non-`Copy` values, TTL and equivalent persistence. Preserve
   checkpoints and update the parent/linked issues before expensive work.

## Reproduction and local conveniences

The checkout used for this phase is
`/workspace/scratch/94e00fda01e3/nazo-state`. Toolchain binaries are under
`/workspace/scratch/f24e11454917/toolchain/cargo/bin`, with matching `CARGO_HOME`
and `RUSTUP_HOME` under that `toolchain` directory. These paths are conveniences,
not recovery prerequisites: a new machine can install Rust 1.100.0 using rustup.

```sh
cargo +1.100.0 test --all-features --locked
cargo +1.100.0 test --manifest-path research/concurrency/kernel/Cargo.toml --locked
cargo +1.100.0 test --manifest-path research/concurrency/models/Cargo.toml --locked -- --test-threads=1
python3 research/concurrency/summarize.py research/concurrency/results/matrix-1
python3 research/concurrency/summarize.py research/concurrency/results/matrix-2
```

Use each matrix's recorded source commit to reproduce that matrix exactly.
Later source additions can alter compiler layout even without changing an
earlier backend. The checked-in runner, lockfiles, source/toolchain/binary hashes
and per-run aggregates contain the necessary reproduction inputs.

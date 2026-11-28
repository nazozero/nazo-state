# Space–time state storage: stage 1 findings

Date: 2026-11-29 (Asia/Shanghai). Research issue: [#5](https://github.com/nazozero/nazo-state/issues/5).
Research record: [draft PR #10](https://github.com/nazozero/nazo-state/pull/10).

## Decision

**A common validity model is useful, but this stage does not establish a new
general storage algorithm.** The experiments identify restricted opportunities
for sharing information and explicit counterexamples to universal improvement.
No production architecture change is justified by these component results alone.

The completed evidence consists of independent first-round hypotheses, a
fixed-baseline source audit, 12 groups of primary related work, written invariants
and counterexamples, eight minimal representations, independent model/code/data
reviews, and **1,150 measured trials**. All planned measurements and correctness
gates completed. This is a completed falsification/measurement stage; the broader
research question remains open in #5.

The supported findings are:

1. Independent visibility/lifetime coordinates cannot all be exact threshold
   prefixes of one total scalar order. This is a restricted representation
   result, not an impossibility theorem for all unification.
2. A global conservative minimum already supplies the constant-work shortcut
   when the observation time is before that bound. A tree must justify itself
   by sparse discovery after the bound becomes due.
3. A hierarchy can improve very sparse discovery, while earlier-deadline updates
   cost more and stale minima still trigger scans of unrelated live records.
4. A genuinely shared lease can replace repeated member metadata writes with one
   group update. Independent lifetimes do not acquire that benefit merely by
   being called a group. A singleton can fuse group and member into one record.
5. Exact TTL, outstanding-reference safety, atomic publication and durable
   acknowledgement retain separate proof obligations. Sharing their vocabulary
   does not remove the necessary events or coordination.

These findings are deliberately narrower than a claim of originality. Priority
search trees, conservative summaries, interval reclamation, temporal relations
and shared generations already have direct prior art. See [prior-art.md](prior-art.md).

## Fixed sources and evidence

| Role | Commit / evidence |
| --- | --- |
| Production baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` |
| First independent candidate freeze | `2a4129a8ad4ea5f6fc4ef43926f5f1fe01d2d842` |
| Initial measurement source | `beb66218b8b0ede5d3619b82b5ab6bbf7d27964a` |
| Final expiry measurement source | `36367bb76f39c442255c6cd2c212ca1cd66927bc` |
| Final shared-domain measurement source | `7ae9493afe1af0db9b8464ea41007cb502fcfdd2` |
| Compiler | Rust **1.100.0**, commit `0ef1bc386059596dada8fb65b50425aab2ea637a` |
| Host reported by the execution environment | Intel Xeon Platinum 8573C, x86_64 Linux; affinity exposed CPUs 0–8; measurements pinned to CPU 0 |
| Repeats | Five trials per measured case; deterministic randomized order; one measured process at a time |
| Retained data | About 250 KB of result/provenance files, plus deterministic generators and source; no large generated dataset or raw operation trace |

The first round did not read candidate outcomes from other parallel nazo-state
research tracks. Internal contributors separately audited baseline code, primary
literature, mathematical models, implementations and results.

The host is a virtualized execution environment. Neither dedicated-host
isolation nor fixed frequency is established. Per-trial ranges are retained.
No hardware PMU counters were available, and logical counters are not reported
as cache misses, memory bandwidth or CPU instructions.

The applicable final measurements are:

- [520 strengthened expiry trials](results/strengthened/trials.csv),
  [summary with all ranges](results/strengthened/summary.md),
  [source/executable/environment manifest](results/strengthened/manifest.json).
- [50 minimal shared-domain trials](results/minimal-cohorts/trials.csv),
  [summary](results/minimal-cohorts/summary.md),
  [manifest](results/minimal-cohorts/manifest.json).

The remaining 580 trials are retained as diagnostic evidence in
`results/components/`, `results/cohorts/` and `results/strengthened-cohorts/`.
They document why the comparators were strengthened rather than hiding
unfavorable or misleading intermediate results.

## Baseline facts that constrain the research

The baseline already stores the deadline inside each owned record and keeps a
conservative earliest-expiry bound per shard. Extending a deadline does not add
another timer node. A due shard is scanned; a stale bound can cause a scan that
removes nothing. Comparing only with an append-only timer heap would therefore
misrepresent the actual baseline.

Reads borrow the native value under a shard read lock. A read can hold that
borrow across the deadline; expiry does not revoke it. Physical unlinking waits
for the write lock, and destructors are executed after locks are released. The
existing lock thus supplies part of the lifetime proof already.

The public mutation API has Keep/Put/Delete, with no metadata-only TTL renewal.
The research components give **every comparator** the same renewal capability.
Their renewal timings do not claim a direct production speedup from avoiding
construction or serialization of a replacement value. That independent API
question is [#11](https://github.com/nazozero/nazo-state/issues/11).

The durable path serializes complete operation lists, uses a synchronous journal
and waits for its commit ticket to be covered by the durable completed prefix
before publishing the in-memory changes. The public call returns afterward. Its
commit ticket is not a TTL clock or a general MVCC snapshot coordinate. None of
the measured alternative structures implements this durable path. Full source
evidence and fixed-SHA locations are in [baseline-audit.md](baseline-audit.md).

## Mathematical model and its boundaries

A useful specification for a version is an observation region:

`committed AND born <= snapshot < retired AND time < deadline`

`AND captured_generation == group_generation`.

This is a selected semantic policy. Historical snapshot TTL, immediate revocation
and current-state TTL need not use the same observation time or generation view.
One must choose the policy before comparing implementations. An expired newest
version must not reveal an older version with a longer deadline.

### Why one scalar threshold is insufficient

Take independent coordinate points `a=(1,0)` and `b=(0,1)`. Product-order cuts
can select `{a}` or `{b}` separately. Prefixes of one total order are nested;
those two sets are not. No common scalar ordering with only a prefix threshold
expresses both cuts exactly.

This does not prohibit packed tuples, multiple filters, multidimensional indexes
or a conservative scalar followed by validation. The `n!` possible assignments
of deadlines to distinct keys also represent information that must exist
somewhere, not a proof that a second `n log n`-bit index is mandatory.

### When lifetime information can be factored

If the API guarantees that all members of a known group share future lease
updates, a member predicate can factor into a group lease and its incarnation
test. At sequential operation boundaries, substitution proves equivalence to
materializing the lease in each member. Concurrent implementations additionally
need equivalent atomic publication and isolation.

Equal deadlines at the current instant do not establish that future-update
contract. A later independent member update requires a split, override, movement
or extra state. An adaptive grouping algorithm must pay and measure that cost.

### A concrete limit of concurrent repair

A stale global bound is `3`; a cleaner computes a new minimum `100`. A writer
publishes deadline `5`, but `atomic_min(3,5)` leaves the scalar unchanged. A
cleaner CAS from `3` to `100` can then succeed and skip the due record.

This counterexample assumes no writer exclusion, version/dirty witness or
additional validation around the cleaner's scan and value-only CAS. It already
works under sequential consistency. It concerns expiry discovery; a get that
checks the record's deadline can still reject the value correctly. It does not
rule out all scalar or CAS algorithms. A safe, low-cost concurrent repair
protocol is tracked in [#12](https://github.com/nazozero/nazo-state/issues/12).

Full derivations are in [model.md](model.md) and
[factorization.md](factorization.md), with executable bounded witnesses in
[model_checks.py](model_checks.py) and a separate
[mathematical review](factorization-review.md).

## Candidate disposition

| Initial candidate | Evidence obtained | Stage disposition |
| --- | --- | --- |
| A: one spatial/temporal total order | Crossing coordinate cuts and arbitrary key/deadline permutations | Reject the exact common-prefix form; general multidimensional unification remains open |
| B: spatial cells with conservative certificates | Flat, global-flat and tree prototypes; indexed heap/scan references; oracle tests and adversarial measurements | Conditional discovery benefit; no universal improvement and no demonstrated novelty |
| C: shared lifetime domains | Shared/materialized/direct-singleton prototypes with exact equivalent group semantics | Valid under explicit shared-update contract; independent members favor different representations |
| D: one event relation and derived views | Temporal/dataflow/recovery prior art; retained-event, materialized-index and progress obligations | No new physical mechanism established; general event-based models are not disproved |

The eight implemented representations are scan, flat, global-flat, tree,
indexed heap, materialized domains, shared domains and direct singleton domains.
They deliberately remain small sequential experiments, not a new framework.

## Expiry results: useful discovery is not free maintenance

The following rows use **262,144 records and 4,096 spatial cells**, uniform
placement, from source `36367bb`. Every number is a five-trial median. Units and
timed work differ by row and are stated explicitly.

| Work unit | Flat | Global-flat | Tree | Indexed heap |
| --- | ---: | ---: | ---: | ---: |
| Non-TTL read, ns/read | 36.56 | 36.69 | 36.75 | 39.74 |
| Exact-TTL read, ns/read | 40.91 | 39.70 | 40.68 | 44.29 |
| Deadline extension, ns/renewal | 45.43 | 45.57 | 46.41 | 194.58 |
| Globally decreasing deadlines, ns/renewal | 48.28 | 50.39 | 184.07 | 469.42 |
| Extension sequence plus two complete sweeps, ns/timed API operation | 50.24 | 48.74 | 51.28 | 340.05 |
| Bound proves nothing due, ns/complete sweep | 5,189.91 | 12.60 | 11.10 | 12.88 |
| One record due, microseconds/complete sweep | 5.879 | 10.272 | 1.620 | 1.302 |
| 256 records due, microseconds/complete sweep | 73.829 | 75.920 | 83.619 | 24.340 |
| All records due, milliseconds/complete sweep | 2.948 | 2.923 | 2.952 | 16.188 |

The same-layout flat/global/tree read times are close; these structures do not
offer a demonstrated point-read breakthrough. The indexed heap also changes
record placement to a key-to-slot map and arena, so its read cost is not a pure
expiration-index comparison.

### The global shortcut explains the apparent no-due breakthrough

In 1,024 sweeps with a future global bound, flat probes 4,194,304 cell summaries;
global-flat and tree each probe 1,024 summaries. Both supply constant work per
sweep. The hierarchy is unnecessary for that shortcut. Its approximately
1.5-nanosecond median difference from global-flat is not a general superiority
claim.

### A genuine but restricted sparse-discovery advantage remains

With exactly one due record, tree takes 1.620 microseconds versus flat's 5.879
and global-flat's 10.272. That is about **3.63 times less time than flat**, or
**6.34 times less than global-flat**, for this case. Global-flat is slower than
flat here because it also rebuilds the global minimum; reporting only the larger
ratio would exaggerate the comparison.

At 256 due records, the same tree is slower than flat and global-flat. All three
inspect a median 16,200 resident records to remove 256; the tree changes how due
cells are discovered, not which records share those cells. At 1,048,576 records,
the one-due case still benefits, while the 1,024-due case has overlapping ranges
and no established broad tree advantage. Full ranges remain in the linked data.

### Shortening deadlines pays for the hierarchy

The globally decreasing deadline workload intentionally makes every update the
new minimum. Across one million renewals, flat changes one million summary
slots, global-flat two million, and the 4,096-leaf tree thirteen million. The
tree's median is 184.07 ns versus 50.39 ns for global-flat, about **3.65 times
more time**. This is an adversarial update pattern with a clear structural
explanation, not a claim that every workload incurs that ratio.

These are logical auxiliary-slot assignments. They are not hardware store
instructions, coherence events or cache-line counts.

### Lazy certificates retain cleanup debt

The repeated-minimum-renewal workload renews one minimum per occupied cell just
before its old deadline, then sweeps. No record expires. Over 16 cycles, flat,
global-flat and tree each inspect exactly **4,194,304 resident records = 16n**.
The tree additionally traverses and repairs its summary hierarchy. It does not
eliminate stale-leaf work.

Concentrating all keys in one cell makes even a single due item require scanning
that cell's entire resident set. The implementation has unbounded HashMap cells;
its cleanup bound includes selected table capacities, not an assumed fixed leaf
size. A future bounded-page proposal must implement and account for splitting,
overflow, movement and address/borrow stability before claiming a better bound.

### Why the initial heap comparison was revised

The initial heap ordered equal deadlines by key, although the API promises no
such order. That added unnecessary swaps in the all-equal-deadline case.
Independent review removed the tie-break. At `n=262,144`, final cleanup changes
exactly `4n-2 = 1,048,574` auxiliary slots, compared with roughly 17.16 million in
the initial implementation. This is direct structural evidence of removed work.

Initial and later read timings also shifted by roughly a factor of two across
several unchanged paths. Consequently this report does **not** attribute an
old-to-new wall-time ratio to that one edit. All final comparison ratios above
are within the strengthened round. The remaining heap/cell difference also
does not establish a lower bound against unordered filtering/rebuild or other
unimplemented expiry algorithms.

## Lifetime domains: shared updates and fused singletons

These final figures use source `7ae9493`. Every group is static and nonoverlapping,
all its members share the same lease, and members are contiguous by group in both
representations. Values and invalidated records remain physically resident.

### 262,144 records, 256 shared groups

| Metric | Materialized member deadlines | Minimal shared deadline |
| --- | ---: | ---: |
| Read, ns/operation | 23.46 | 24.43 |
| Renew group, ns/operation | 1,682.63 | 2.23 |
| Invalidate group, ns/operation | 2,653.25 | 1.79 |
| Member deadline writes during 2,000 renewals | 2,048,000 | 0 |
| Group deadline writes during those renewals | 2,000 | 2,000 |

The large renewal difference corresponds to a real API property: 1,024 members
must change together. It is the established shared-lease optimization, not a
new arbitrary-key or transaction algorithm. The sub-nanosecond-scale difference
between the read medians is not treated as a robust penalty or an exact workload
break-even threshold; the trial ranges and layout effects matter.

An application with this contract can compare the frequency of shared updates
against per-member reads and membership changes. An application with independent
deadlines cannot silently receive the same group-renewal semantics.

### 262,144 independent singleton groups

| Metric | Minimal shared domain | Direct fused singleton |
| --- | ---: | ---: |
| Read, ns/operation | 38.18 | 25.26 |
| Renew, ns/operation | 6.29 | 5.25 |
| Invalidate, ns/operation | 1.36 | 1.59 |

The direct representation improves the measured read and renewal paths, while
the shared representation remains slightly faster for contiguous invalidation.
Neither dominates every operation. The direct representation shows why adding a
shared-domain layer to independent objects has no automatic benefit.

The final shared representation also removes its originally redundant captured
generation: this API creates all members in generation zero and never rebinds
them. Its resident member holds only value and group identity. Dynamic membership
would need a new incarnation representation and proof; the simplification is
not silently generalized to that different API.

Known Vec capacity bytes are reported for these exact layouts. They exclude
HashMap internal storage and allocator overhead. Neither the 40-bytes-per-member
singleton-group total of this shared layout nor the 32-byte fused record is a
universal memory lower bound.

## Correctness and independent review

- Baseline on Rust 1.100.0: **45 tests passed**, including the repository's
  concurrent-history and process-kill recovery tests; three ignored functions
  are subprocess entrypoints used by parent tests.
- Final research implementation: **22 unit tests and four independent
  differential tests**, debug/release checks, all-target Clippy with warnings
  denied, and CI smoke coverage.
- Independent full-scan BTreeMap oracle: **112,344 exhaustive short histories**
  and **36,864 random mixed steps**, plus growth/drain/reuse sequences, across
  normal, concentrated and fully colliding placement. All five expiry
  implementations are included.
- Direct singleton model: **12,288 random lifecycle steps**, exact TTL/None/MAX
  boundaries, invalidation followed by renewal, generation overflow and arbitrary
  input order.
- Every timed invocation validates its checksum, successful renewals, deletion
  count or retained state outside the timing interval. All measured invocations
  passed.

The reviews are preserved in [review.md](review.md),
[results-review.md](results-review.md),
[final-results-review.md](final-results-review.md), and
[factorization-review.md](factorization-review.md). They resulted in stronger
comparators and narrower claims, not merely a passing label.

Bounded exploration is evidence against many implementation errors, not a formal
proof for every possible execution. The written invariants separately state the
sequential correctness argument. No new concurrent or durable algorithm was
implemented, so this work does not claim its proof or performance.

## Scope of the measurements

The prototypes use `u64` keys/values and explicit `u64` observation instants.
They borrow the resident value on reads. No value is cloned during read/renew.
They do not include production `Instant::now()`, lock acquisition, transaction
coordination, WAL encoding/sync, generic destructor work or reader reclamation.
The baseline audit and its existing tests establish those separate contracts;
these numbers cannot simply be multiplied into an expected production speedup.

`examined` counts records passed to cell filtering or expired heap roots removed;
it excludes empty buckets and heap-repair reads. `summary_reads/writes` are
logical instrumentation counters. Whole-process high-water RSS includes the
harness. No individual-operation P99 or hardware-memory-traffic conclusion is
derived from aggregate elapsed time.

## Reproduce or resume

Read [STATUS.md](STATUS.md) first. Use clean checkouts of the source SHA in each
manifest. Install exactly Rust 1.100.0, then run:

```sh
cargo +1.100.0 test --manifest-path research/spacetime/prototype/Cargo.toml --locked
cargo +1.100.0 clippy --manifest-path research/spacetime/prototype/Cargo.toml --all-targets --locked -- -D warnings
python3 research/spacetime/model_checks.py
```

At expiry source `36367bb`:

```sh
python3 research/spacetime/run.py --suite strengthened --trials 5 --out research/spacetime/work/reproduce-expiry
python3 research/spacetime/summarize.py research/spacetime/work/reproduce-expiry
```

At lifetime source `7ae9493`:

```sh
python3 research/spacetime/run_cohorts.py --suite strengthened --trials 5 --out research/spacetime/work/reproduce-cohorts
```

The manifests retain compiler/host details, source commit, executable digest,
seeds, shuffle seed, affinity and commands. Generated inputs are reconstructed,
not committed. The earlier rounds remain reproducible from their own source
commits; later code must not be used to explain their counters or timings.

## Subsequent research, without assuming a winner

The present stage ends because its hypotheses now have checked positive and
negative evidence, not because a partial prototype exists. The remaining
questions are explicit:

1. **Concurrent repair (#12):** can a certificate be raised without missing a
   concurrent earlier deadline and without a global shared write on every
   independent mutation? Prove the protocol before timing it.
2. **Bounded spatial work (continuation of #5):** can a physical record layout
   bound stale-leaf scan work while retaining arbitrary keys, exact TTL and
   cheap extension? Count split/overflow/movement and metadata work; compare
   with the global-flat and improved heap baselines.
3. **Renewal API and recovery (#11):** preserve an arbitrary native V during a
   TTL-only mutation, and determine the minimal durable replay representation
   without losing the value before a renewal delta is applied.
4. **Dynamic shared lifetimes:** measure split/override/rebinding costs when
   currently equal lifetimes later diverge. A static shared-lease result does
   not answer this question.

No main-branch merge has been made. No source-level production replacement or
novelty claim should be promoted from this stage without the additional proofs,
equivalent full-engine experiments and independent review appropriate to it.

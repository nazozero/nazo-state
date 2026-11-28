# Phase 1: fixed-scalar reads avoid shared writes; tested candidates lose on writes

**Decision:** retain the read-side hypothesis for further generic-lifetime research,
reject the Acquire/Release candidate, and do not replace the engine with either
SC scalar kernel. A competent fixed-pair lock beats both kernels on writes.
No original general algorithm or whole-engine win has been established.

Tracking: [issue #2](https://github.com/nazozero/nazo-state/issues/2),
[draft PR #9](https://github.com/nazozero/nazo-state/pull/9).
Fixed baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
All research builds and local experiments use **Rust 1.100.0**.
Production `src/` and its semantic contract are unchanged.

## 1. What was actually established

1. The baseline's borrowed reads pay shared lock-state RMWs. For permanent atomic
   scalar cells, SC publication plus validated snapshots can remove those
   read-side writes without needing a global writable commit clock. The proof
   and target instruction check support that restricted statement.
2. Removing the global SC ordering guarantee is not free. Acquire/Release double
   collection admits an IRIW history with two readers accepting contradictory
   orders of independent writers. It is rejected before performance comparisons.
3. The read-heavy signal survives a stronger comparison against one lock per
   fixed pair and a separate 63-bit stamp. The read-only result is large on this
   host; the mostly-read result is smaller and uses more CPU.
4. The write-heavy result reverses once the lock control matches the actual
   fixed-pair workload. Both SC candidates lose decisively to pair Mutex/RwLock.
5. Generic borrowed values, owned old-value return, TTL and sync-before-publication
   add obligations absent from these kernels. They cannot be removed from an
   engine comparison or treated as already solved.

These are supported phase conclusions, not evidence that the overall original
algorithm research objective is complete. Independent follow-ups remain open.

## 2. Stronger comparison: second matrix

The second matrix directly addresses two weaknesses discovered by review of the
first: the packed representation's short generation budget and the two-lock
baseline's unnecessary cost for always-paired accesses.

All five implementations perform the same measured fixed-pair operations.
Packed, split and per-cell locks occupy 64 bytes/cell; pair locks occupy 128
bytes/pair. Each array therefore occupies 262,144 bytes. Pair locks exploit
known pair boundaries; they do not implement arbitrary overlapping index sets.
That capability difference is explicit, and does not invalidate their role as
competent controls for this benchmark's actual workload.

Eight workers; 200 ms warmup; 2 s common timed window; three repetitions.
Values are **millions of operations/second**, median [minimum, maximum].
The ranges are observations, not confidence intervals.

| Workload | Packed SC, 31-bit stamp | Split SC, 63-bit stamp | Per-cell RwLock | One RwLock/pair | One Mutex/pair |
|---|---:|---:|---:|---:|---:|
| Hot pair, reads only | 654.132 [602.419, 714.377] | 559.019 [529.973, 584.708] | 3.178 [2.827, 3.750] | 9.322 [9.234, 9.510] | 9.588 [9.282, 9.647] |
| Hot pair, 95% reads | 19.180 [17.353, 19.407] | 12.046 [11.946, 12.233] | 0.268 [0.231, 0.473] | 7.329 [6.890, 7.651] | 9.448 [9.290, 10.729] |
| Hot pair, writes only | 2.084 [1.957, 2.116] | 1.922 [1.799, 2.338] | 0.411 [0.261, 1.238] | 9.152 [8.265, 12.594] | 8.627 [8.017, 12.557] |
| Disjoint pairs, writes only | 100.260 [99.836, 102.887] | 70.585 [70.513, 75.825] | 110.918 [108.277, 111.799] | 190.823 [188.473, 196.730] | 197.431 [150.086, 209.901] |

Compared with the better pair-lock median in each row, packed SC is 68.23x for
read-only, 2.03x for 95%-read, **0.228x** for hot writes and **0.508x** for disjoint
writes. Split SC is respectively 58.31x, 1.275x, **0.210x** and **0.358x**.
These are ratios for this host and scalar workload, not portable engine ratios.
The write regressions are also visible at one worker: pair Mutex reaches
44.999 Mops/s on hot writes, versus packed 25.688 and split 19.806 Mops/s.

The extra stamp/payload accesses have a visible cost in the eight-worker rows.
They do not imply a universal instruction-to-time conversion: the one-worker
read medians sometimes favor split and several ranges overlap. Compiler layout,
scheduling and other physical costs were not isolated by this experiment.

Full per-run evidence and one-worker tables:
[matrix 2](results/matrix-2/README.md),
[CSV](results/matrix-2/runs.csv),
[environment and source hashes](results/matrix-2/environment.json).

## 3. Why the first headline would have been wrong

The first matrix compared direct packed cells with direct per-cell RwLocks and
the baseline Store as context. It completed 216 runs. At eight workers its hot
write medians were 2.924 versus 0.087 Mops/s, a 33.76x ratio. But every transaction
used one fixed pair, and the lock control acquired two separate locks. The
independent result review required a single-lock pair control before accepting
that ratio as meaningful algorithm superiority.

The second matrix shows why that was necessary: one pair lock handles hot writes
several times faster than the atomic candidates. Likewise, the first matrix's
1.17x disjoint-write median had overlapping ranges; the second does not support
a reliable write advantage even against the per-cell lock.

No run was deleted. First-matrix tables and exact aggregates remain in
[matrix 1](results/matrix-1/README.md), and the adversarial analysis is in
[results-review.md](results-review.md). Full Store rows are contextual because
they include hashing, table probes, allocations and its exclusive all-`Keep`
transaction API. They are not mixed into the mechanism comparison.

## 4. CPU, fairness, latency and memory

The recorded CPU occupancy is whole-process CPU seconds divided by whole-process
wall time, including warmup, initialization, validation and sample sorting.
It is not precise timed-operation CPU cost.

| Eight-worker workload | Packed SC CPU occupancy | Split SC CPU occupancy | Pair RwLock | Pair Mutex |
|---|---:|---:|---:|---:|
| Read-only hot pair | 6.35 | 6.12 | 6.30 | 4.59 |
| 95%-read hot pair | 6.05 | 6.02 | 4.64 | 4.48 |
| Write-only hot pair | 5.79 | 5.94 | 4.54 | 4.72 |
| Write-only disjoint pairs | 6.29 | 6.23 | 6.17 | 6.18 |

Thus the mostly-read throughput gain is not evidence of universally lower CPU
occupancy. In hot writes, the SC candidates both consume more occupancy and
deliver less throughput than pair locks. The sources use spin/yield for the
atomic candidates and parking-capable locks for the controls; no PMU, futex or
context-switch trace establishes a more precise hardware attribution.

Worker progress is unequal. In matrix 2 hot writes, the median fastest/slowest
worker count ratio is 5.47 for packed, 13.25 for split, 2.23 for pair RwLock and
1.60 for pair Mutex. All workers completing some work in a short run does not
prove starvation freedom. The algorithms remain blocking, and readers may retry.

Latency is sampled closed-loop call latency, including clock overhead. CSVs
retain pooled p50/p95/p99/p99.9, maximum sampled latency, separate read/write p99
and their sample counts. Some slow mixed cases have only a handful of sampled
writes: matrix 1 per-cell RwLock hot 95%-read has 4/11/14. Those write p99 values
are simply the maximum sampled write. No stable write-tail or p99.9 superiority
claim is accepted. A fixed-arrival or class-stratified experiment would be a
different next study if tail service becomes the decision criterion.

Peak RSS includes thread/runtime costs and the throughput-dependent sampler;
it is not the memory occupied by stored state. The matched cell arrays have
equal allocated layout size by construction, so this phase establishes no
storage-memory advantage.

## 5. Correctness and rejection evidence

### Accepted reference: explicitly scoped SC proof

For packed cells, the first new-word publication is the transaction's abstract
linearization point. Every other footprint cell remains reserved until its new
word is published. Readers reject reservations; later writers cannot consume
an old value from a still-reserved cell. Nonreused generations make equal full
collections a valid common logical snapshot. Abort can create a physical
lock/unlock ABA, but cannot change the logical value/version.

For split cells, all payloads are stored while every stamp remains reserved.
The first unlocked stamp publication is the abstract commit. The accepted
stamp-all/payload-all/stamp-all interval contains every payload read and no
successful intervening change. Both arguments rely on SC and never-wrapped
generations. They allow arbitrary overlapping fixed-cell footprints, not only
the pairs used for throughput.

See the independent [kernel review](kernel-review.md) for assumptions, partial
publication, repeated indices, empty footprints, callback unwind and exhaustion.

### Rejected candidate: Acquire/Release plus double collection

Two writers independently publish x=1 and y=1. Reader R1 can double-collect
`(x=1,y=0)`, while R2 double-collects `(x=0,y=1)`. Both validations succeed but
the required order is cyclic: `Wx < R1 < Wy < R2 < Wx`.

The fixed 16-event axiomatic witness checks the relevant RA-fragment constraints.
Independent review found no missing release-sequence or SC/fence constraint
that invalidates this particular execution. It is not a generic C++20 verifier.
The capped Loom searches did not find this known witness; that unsuccessful
search is retained, not misrepresented as evidence of correctness. This is a
portable-memory-model rejection, not a hardware failure observed on this x86 host.

### Other preserved negative results

- Independent word publications can expose partial transactions.
- Value/address comparison without identity protection admits ABA.
- A sequence retry does not legalize a Rust non-atomic payload data race.
- A loaded pointer without lifetime protection can outlive its allocation.
- Reading prepared old versions with ordinary OCC validation can create a
  T1/T2/T3 serialization cycle if read dependencies are not reserved.
- Sync-after-publication violates the fixed baseline even if acknowledgment waits.
- Snapshot isolation alone admits write skew; TTL also needs one observation time.

The [models](models/README.md) separate executable traces, bounded Loom searches,
the fixed axiomatic witness and unexecuted/general proof obligations. New split
SC finite models supplement its proof. Native tests check callback counts,
panic rollback, exhaustion, blocked-footprint visibility, overlapping histories
and a deliberately illegal history rejected by the checker. Baseline tests also
exercise real-file process-kill recovery; those do not imply hardware power-loss
validation of a new durability algorithm.

## 6. Prior art and the remaining research questions

Ordered 2PL, packed atomic state, stamped validation, double collection, guard
batching, descriptor commits and dependency logging are established techniques.
Silo already eliminates shared writes for read-only records; BRAVO distributes
reader indicators; MCAS uses descriptors; Taurus studies dependency-aware
parallel logs. The [theory report](theory.md) and [reference-source audit](reference-source.md)
identify the relevant works and exact implementation versions. This phase has
not produced a field-first algorithm, and none of these ingredients is renamed
as one.

The following are still substantive open questions:

1. **Generic ownership and read-side coordination (#6).** Can per-read shared
   writes be reduced without changing borrowed `&V`, owned old-`V` return and
   once-only callbacks? A reader holding the old value forces owned extraction
   to wait or change its contract. Session entry/exit, retained memory and
   stopped readers must be counted, not placed outside the benchmark.
2. **Durable publication (#7).** Define the log format and recovery dependency
   relation first. Stable acknowledgment closure is insufficient: publication
   itself must wait for the complete atomic effect and required recovery evidence.
   Compare any certificate representation with existing dependency compression,
   including dense graphs, missing stream suffixes and recovery traversal cost.
3. **Generation reuse.** Moving from 31 to 63 bits extends an operating budget;
   it does not prove safe reuse. At one million advances/second on one cell,
   31 bits last about 35.8 minutes. Tiny forced-generation tests are required for
   any proposed reset/reuse protocol. Current kernels reject exhaustion safely.
4. **Full semantic integration.** Only after those gates should a candidate enter
   dynamic-key, non-`Copy`, TTL and synchronous durable engine benchmarks against
   the fixed baseline and leading implementations. Scalar results cannot answer
   that comparison.

The next phase should pursue the ownership/reclamation boundary and its cost
directly. More repetitions of this scalar matrix would not resolve it. The
universal replacement hypothesis for these two scalar candidates is rejected,
while the read-side hypothesis has sufficient evidence to justify that harder
next experiment.

## Reproduction and evidence size

Two matrices: 216 + 120 = **336 runs**, all observed pair-equality checks and
final aggregate effect checks passed.
They ran in a Linux x86_64 guest reporting Intel Xeon Platinum 8573C, nine visible
CPUs and about 9.7 GiB RAM. The process affinity set was guest CPUs 0–7; individual
workers were not pinned. No exclusive physical-core or NUMA topology guarantee
was available. Source/binary/toolchain hashes and every aggregate run remain
available; no per-operation dump, profiler blob or generated binary is committed.

```sh
cargo +1.100.0 test --manifest-path research/concurrency/kernel/Cargo.toml --locked
cargo +1.100.0 test --manifest-path research/concurrency/models/Cargo.toml --locked -- --test-threads=1
python3 research/concurrency/summarize.py research/concurrency/results/matrix-1
python3 research/concurrency/summarize.py research/concurrency/results/matrix-2
```

Use the research commit recorded in each matrix manifest to reproduce its exact
benchmark source; later added controls can change compiler layout. Run commands
are in [kernel/README.md](kernel/README.md). The full evidence is recoverable from
[STATUS.md](STATUS.md), the tracking issue and this branch.

# Independent C3 measurement-source review

**Source-level verdict:** no remaining semantic or measurement-boundary blocker
was found in the reviewed native harnesses. Acceptance is for the declared
instrumented experiments and complete-completion metrics below. No benchmark,
smoke timing, PMU probe, or disassembly was run by this reviewer; this document
does not certify future binaries or accept an unexecuted campaign.

The root process must still bind the final source and optimized binaries,
inspect the actual acquisition/publication/collection paths, run the declared
matrix, and audit its receipts. `black_box` in source is not evidence that the
compiler retained every intended atomic operation in an executed loop.

## 1. Reviewed source binding

| Artifact | SHA-256 reviewed |
| --- | --- |
| `prototype/src/lib.rs` | `7435062d7a81a78229844fdbdeca1b062db295d5153b904fd8835e43003a372d` |
| `prototype/src/bin/edge.rs` | `3cd14f7200a7c4eb9d7ca06ac8eff8c17d32faf54e7df8cbfb054aa7df95b93c` |
| `scripts/run_edge.py` | `12e5ea010fd2c7bf8d81bc8a4c1f60549cfd4be40bed7e1372523b7aae1a9ede` |
| `prototype/src/bin/bench.rs` | `e37dd9ac953b8ca9a7e7e5ccc5920ab55209742323dd82a912c357f8eab63b48` |
| `scripts/run_followup.py` | `da2f5bfb00b0bf888a2352b07ee3fb8898fc47a0b0d3aab91a32255869fca0ef` |

The algorithm's independent safety and feature tests are in `EDGE_REVIEW.md`.
This separate audit concerns workload identity, control fairness, timing
endpoints, diagnostic counters and evidence handling. Later source changes
need a follow-up binding; earlier C2 measurements cannot be relabeled C3.

## 2. Fixed-count native experiment

`edge.rs` executes the real Domain/Participant/Guard/Collector API with one
mutator and a continuously held initial Root or Entry guard. Each value owns
an actual byte allocation, has a unique creation identity and version, and
has no Clone implementation or payload Arc. The diagnostic ledger is borrowed
from a common `Counts` object and is not the reclamation protocol.

The two feature builds execute the same lookup, allocation, transaction,
guard-check and collection schedule. Both enable Release narrowing; only one
enables edge support. Sparse operations call the existing `try_replace`; full
operations construct a real multi-key `Vec<Change>` and call `commit`, including
the current implementation's staging and private-owner filtering costs. There
is no direct-directory replacement shortcut in the benchmark.

The default runner defines twelve conditions: normal-hash sparse operations
at 64, 1,024 and 16,384 keys; constant-hash sparse operations at 1,024 and
16,384 keys; and full replacement at 64 keys. Every condition has both held
Root and held Entry forms. Payloads are 4,096 bytes, collection occurs every
64 commits, sparse cases perform 2,048 commits, and full cases perform 64.
Three repetitions of both feature builds produce 72 processes when complete.

Sparse keys use an odd-stride permutation of the power-of-two key universe.
An entire N-operation period visits every key exactly once. At 16,384 keys,
2,048 commits cover a dispersed subset, not the whole universe. This prevents
the constant-hash case from intentionally looking only at a short initial
directory prefix. Full-replacement throughput counts commits separately from
native mutations; dividing by the number of changed entries gives amortized
transaction work, not the latency of an independent point operation.

### Identity and destruction checks

Every commit is followed by a current lookup checked against the expected
native identity and version. The initial held Root additionally checks that
its returned native identity equals the queried initial key; the initial
Entry guard checks identity zero. Final iteration consumes each expected
identity once and verifies complete coverage, preventing a duplicated correct
row from hiding an absent key. Values also check selected payload bytes and
their final byte against the expected version.

These last two identity conditions were tightened following this independent
review. Merely checking initial version-zero bytes would not distinguish two
wrongly associated initial values; merely checking final length and each
visited row would not reject a duplicate/missing-key pair.

The harness checks the expected live objects while the initial guard remains,
releases that guard, performs a final collection, verifies all current native
identities, drops the Domain, and requires every created identity's destructor
ledger to equal exactly one. Created/dropped totals, reclaimed native counts,
and detached/reclaimed View counts must match the prescribed operation count.
It does not force allocator address reuse or prove the absence of arbitrary
undefined behavior; those remain algorithm-review and separate-test questions.

The checksum is deterministic for a given condition despite hash-directory
iteration order, because its final combination is an associative wrapping
sum. The reviewed runner records it but does not itself compare all feature/
repetition checksums. The campaign audit should check that cross-run equality
in addition to the stronger in-process identity assertions.

## 3. Fixed-count timing boundaries

| Field or derived rate | Included endpoint |
| --- | --- |
| `operation_wall_ns`, `operation_commits_per_s` | Commit loop, native allocation, current/held checks, periodic collection, and a last partial collection batch; ends while the initial guard remains held |
| `final_drain_ns` | Collection after releasing the initial guard; excludes the guard-clear operation itself |
| `domain_drop_ns` | Actual Domain destruction, including remaining current/native ownership |
| `post_setup_wall_ns`, `post_setup_completed_commits_per_s` | Everything after measured initial setup through guard release, final drain, final map validation, Domain drop and per-identity destructor verification |
| `lifecycle_wall_ns`, `lifecycle_commits_per_s` | The preceding complete endpoint plus native payload/Domain construction and initial guard acquisition |
| Process CPU/wall | Also includes process startup, affinity setup and diagnostic fixture allocation |

The operation-window rate alone is not a rate including all cleanup. The
post-setup and lifecycle rates provide the requested complete endpoints and
must accompany any collection-speed comparison. The runner checks their
arithmetic relationship and requires the process wall time to cover the
reported lifecycle.

Initialization includes the current `Domain::new` duplicate-key validation,
which performs quadratic comparisons. It can dominate a large-map lifecycle
without describing the cost of a later sparse update. Separately reporting
setup and the complete post-setup interval preserves both observations.

The diagnostic ledger and expected-state vectors are allocated before the
native lifecycle clock. Native creation/drop atomic counters, exact per-object
drop checks, current/held reads, expected-state updates and final verification
are included where the code executes them. These are instrumented complete
paths, not uninstrumented production-throughput claims. Root-held checks also
perform historical dictionary lookup while Entry-held checks dereference an
already projected value; a Root-versus-Entry difference is not solely a GC cost.

## 4. Meaning of collection and retention counters

`marked_objects` is the sum of per-pass unique support-set cardinalities in
the tracing variant, not every descriptor visit or machine load. In the edge
variant, `historical_queries` counts candidate/Root membership queries; it
does not count every pointer examined in a colliding hash fibre. Neither is
a cache-miss, coherence-transaction or retired-instruction counter.

The indexed-owner counts are derived consistently from cumulative incoming
birth Owners minus reclaimed objects. This harness never extracts ownership
through `try_recover`, so no additional index-exit term is missing. The
before-deaths maximum includes this pass's owner arrivals before removals,
matching the collector's actual phase order. The corresponding trace fields
are zero because that index does not exist, not because tracing retains no
native ownership.

Pending/retained maxima are declared observation counts. They do not measure
HashMap or Vec capacity, allocator overhead, peak descriptor bytes, RSS/PSS,
or traffic. `max_live_before_collection` samples native live counts after each
commit in this sequential schedule; there are no failed or superseded private
births in this workload. The separate lifecycle/RSS experiment remains a
different evidence source and must retain its own source binding.

## 5. Concurrent follow-up matrix

The `run_followup.py --edge-matrix` change adds six declared conditions and
compares `cut_release`, `cut_edge_release`, `arc_swap` and `rwlock_arc`.
The two single-writer conditions use matched inline-every-64 collection for
the two cut variants; the other cut conditions use the same background
collection policy. Arc controls retain their own reference-count reclamation
path. All controls perform conditional immutable-view updates, full native
payload construction, sorted-hash lookup and unchanged descriptor inheritance.

This harness's writers all update key zero. Its one-key mutation width and
same-key conflicts are a separate question from `edge.rs`'s rotating sparse
keys and full multi-key transactions. Both are real native paths, but the
workloads must not be described interchangeably or used to infer disjoint-key
writer scalability.

Failed proposals and their private allocations are paid inside update attempts.
The end-state sum of versions must equal the initial sum plus successful
operations. The concurrent harness does not have `edge.rs`'s per-identity drop
ledger; its correctness evidence is the existing native safety suite plus
its payload/version checks and completed Domain teardown.

**The throughput distinction is material:** raw writer `ops_per_s` uses the
writer loop's elapsed time and excludes its final drain. The runner's
`completed_writes_per_lifecycle_s` divides successful writes by the collector
row's interval beginning before release of the common start barrier and ending
after all worker joins, final collection, end-state validation and Domain drop.
That derived rate includes final cleanup. Reader loop rates remain reader-loop
rates; they are not a second measurement of the complete lifecycle.

Warmup updates/reads and initial backend construction precede that interval;
process CPU/wall includes them. Remaining barrier/setup waits are included
conservatively. Collection cost, final drain, Domain teardown and process CPU
are separately retained so moving work to a collector thread cannot be
presented as eliminating it. The background collector is pinned separately
from workers; all controls retain that declared resource arrangement.

The expected `cut_edge_release` label is checked against the binary's actual
JSON output. A source label does not substitute for the root process's build
receipt or actual optimized-path inspection.

## 6. Evidence handling and remaining run conditions

`run_edge.py` rejects an existing receipt, rotates feature order, records
source/feature/binary identities, keeps each child invocation and result hash,
checks row parameters and completion assertions, verifies repetition counts,
retains raw rows and min/median/max summaries, and rejects changed source or
binaries before marking the campaign complete. Its three repetitions provide
a 2:1 order split within each condition, not perfect per-condition balancing;
aggregate first positions are balanced across the declared matrix.

The reviewed `run_followup.py` still permits an existing output directory and
can overwrite its receipt/CSV files. The root process was notified: use a
fresh, explicitly named C3 output directory or add a refusal before running.
The default prior `results/followup` directory must not be reused to overwrite
earlier evidence. Both runners leave completion false if they stop early;
partial rows are not an accepted completed matrix.

Hash order comes from the existing per-Domain RandomState and is not paired
between processes; shared-host timing and allocation differences remain in
the observed round variability. Report all retained rounds/ranges and retain
the existing hardware-admission limits. None of the logical counter reductions,
finite correctness assertions, or source-level black boxes proves a hardware
advantage before the declared optimized binaries are inspected and measured.

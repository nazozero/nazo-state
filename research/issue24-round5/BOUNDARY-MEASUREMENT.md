# Fixed-tree native matrix: new geometry, same explicit semantics

R7 source `cdefaf1f82780aa6892b69ba09dd98c8b94c2ef9` passed the
three new tests, formatting, strict all-target Clippy and release build.
`evidence/boundary-checks.json` records all commands and unchanged source.
The only eligible release executable has SHA-256
`9c3badceb8ddff56ae7ca52eaddc378cc66a48f0e77ae7daefeb351d6ba0bcdc`.

This finite matrix may execute only after the separate published boundary
source passes `BOUNDARY-EXECUTION.md` and its receipt binds the exact new
binary. The successful gate and actual ELF review are required evidence,
not assumptions supplied by this document. Source/binary identity will be
checked again by the runner before and after its one execution.

```sh
python3 research/issue24-round5/scripts/run_boundary_matrix.py
```

All configurations use **128 rows and 128 columns**, a new shape. The
variants are `boundary-eager`, `boundary-reference` and `boundary-tree`.
Both controls come from the unchanged dynamic library; their actual
optimized code in this new executable still needs inspection. The tree
candidate always uses the same fixed heap tree and has no basis selection,
reference reset, sparse/dense threshold or dense fallback.

The seven throughput configurations are `(family,parameter,point%,churn%)`:

| Family | Parameter | Point % | Churn % | Initial incidence discriminator |
| --- | ---: | ---: | ---: | --- |
| grid | 0 | 20 | 30 | All-one H, one root boundary per column |
| grid | 128 | 20 | 30 | Zero H with two full native grids, zero boundaries |
| subtree | 1 | 20 | 30 | One supplied subtree, one boundary per column |
| interval | 64 | 20 | 30 | Cyclic label intervals, not aligned to the heap tree |
| irregular | 50 | 20 | 30 | Deterministic pseudorandom parity, no small-support promise |
| grid | 0 | 100 | 0 | Pure point assignments with key/column reads |
| subtree | 1 | 20 | 70 | Frequent native topology changes |

Every family contains at least one exact key at every cell, and arbitrary
full-word numeric metadata. Extra keys encode parity; zero H does not erase
the real objects. Churn uses the disclosed bounded pool and anchors of the
shared trace. Initial shape is not a promise of permanent boundary degree.
Actual request counts and initial/maximum/final incidence and derivative
counts are computed from separate raw H bits outside the timed path.

**105 throughput rows** use seven configurations, three variants and seeds
11,23,37,51,79, each with 16,384 measured units. **36 latency rows** use the
zero-grid, subtree20/30, irregular20/30 and pure-point cases, three variants
and seeds11,23,37, each with 65,536 observations. Total: **141 rows**, **47
matched triples**, **33 summary groups**, and **2,359,296 latency observations**.
The order is deterministically randomized within each mode/seed. Each
process runs serially with a 60-second limit; no other benchmark runs at the
same time. No old matrix is replayed and no outlier is discarded.

Each unit includes its native mutation, one key read and one column read.
Feedback itself first reads its source column. Allocation and removal/drop,
full-key equality, boundary or exception searches/updates and all ancestor
writes are inside timing. Pure-point units are not isolated raw stores.
All variants use the same payload type, record field types, Box ownership
model and deterministic hash policy; their private Entry types are distinct.

The candidate was checked against an independent literal-key oracle in its
new tests. The measured harness uses the previously source-validated eager
peer outside timing, then checks every final key, label, numeric value,
payload ID and column. The runner verifies all matched observation/final
digests, five mutation counts, current incidence/boundary statistics and
entry counts. Representation-specific parity counts are not equated across
variants: their indexed objects and directions are different.

Source files of both the new crate and unchanged dependency, the gate
helper and matrix runner are hashed. The successful gate's executable hash
must match before execution. Logical affinity is recorded and checked; this
does not establish physical exclusivity. The earlier actual failed PMU
probe is explicitly attributed by receipt/hash, with no new counters claimed.

Throughput and timer-heavy latency passes stay separate. Quantile summaries
are medians/ranges of per-run quantiles, not pooled percentiles. Clock cost
is included. Setup constructs the real native states from an existing input
list; input generation and complete destruction are excluded. Expected
state, trace, inputs and topology arrays remain resident. Reported type sizes,
vector capacity and map/index counts exclude unknown allocator and BTree
overhead and are not RSS/PSS or full memory-reduction evidence.

The runner refuses to overwrite its JSONL, provenance or summary. It saves
exceptions/partial completion and all stderr on a failed process. Do not
change source during execution or repeat completed measurements to obtain
preferred timing. These results address a fixed transform on declared
native-key workloads, not general arbitrary matrices, concurrent/durable
transactions, TTL discovery or cost-free basis migration.
